//! The **edit worker** — the thread that edits a remote file.
//!
//! ## Why a thread
//!
//! Because the edit is the **network's**: the file is fetched, every save is
//! uploaded, and a frame that waits for either of them is a frozen window.
//!
//! ## What it owns
//!
//! * the **private copy** — a directory of mode `0700` under the cache
//!   directory, removed when the edit ends;
//! * the **editor** — the program of `sftp.editor`, or the operating
//!   system's own opener when the setting is empty;
//! * the **conflict check** — the server's file is asked about before every
//!   upload, and a file that changed is **never** overwritten silently.
//!
//! ## Where the rules live
//!
//! In [`emuterra_core::edit`]: the worker is the **door**, and the rules —
//! the private copy, the conflict check, the double click — are the core's.
//! The command line's `emt edit` rides the same rules.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use emuterra_core::edit::{
    ConflictChoice, EditFault, EditOpener, EditProcess, EditRemote, EditSession, RunnerRemote,
    SaveOutcome,
};

use crate::urls::FileOpener;

/// What the window asks the **edit worker** for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditRequest {
    /// **Fetch** a file from the server — the *download* of the double click.
    Fetch {
        /// The file on the server.
        remote: String,
        /// Where it lands on this machine.
        local: PathBuf,
    },
    /// **Edit** a file: the private copy, the editor and the saves.
    Edit {
        /// The file on the server.
        remote: String,
    },
    /// The person's **answer** to the conflict.
    Resolve {
        /// The answer.
        choice: ConflictChoice,
    },
    /// The edit is **over** — the private copy goes away.
    Stop,
}

/// What the **edit worker** answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditEvent {
    /// The file was fetched.
    Fetched {
        /// The file on the server.
        remote: String,
        /// Where it landed on this machine.
        local: PathBuf,
    },
    /// The edit **started**: the copy is here and the editor is open.
    Editing {
        /// The file on the server.
        remote: String,
        /// The private copy — the path is **shown** and never the bytes.
        copy: PathBuf,
    },
    /// A **save** was uploaded.
    Uploaded {
        /// The file on the server.
        remote: String,
    },
    /// The save was written to **another** path on the server.
    SavedAs {
        /// The file on the server that was edited.
        remote: String,
        /// Where the save was written.
        path: String,
    },
    /// The save was **discarded** — nothing was uploaded.
    Discarded {
        /// The file on the server.
        remote: String,
    },
    /// The server's file **changed** — the person is asked.
    Conflict {
        /// The file on the server.
        remote: String,
    },
    /// The edit is **over** and the private copy is gone.
    Finished {
        /// The file on the server.
        remote: String,
    },
    /// Something did not work.
    Failed {
        /// **Why** — the reason, not a sentence of the worker's own.
        reason: String,
    },
}

/// The **edit worker**: the handle the window holds.
pub struct EditWorker {
    /// The requests, towards the thread.
    requests: Sender<EditRequest>,
    /// The answers, back from the thread.
    events: Receiver<EditEvent>,
    /// The thread itself, so that it can be **joined**.
    thread: Option<std::thread::JoinHandle<()>>,
}

impl std::fmt::Debug for EditWorker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditWorker").finish_non_exhaustive()
    }
}

impl EditWorker {
    /// Starts the worker over the **session's own connection**.
    ///
    /// The channel is opened **on the worker's thread**: opening a channel
    /// waits for the driver, and the event loop must never wait for a driver.
    pub fn start(
        channels: std::sync::Arc<emuterra_sshcore::sync_session::SessionChannels>,
        subsystem: bool,
        settings: emuterra_session::Settings,
        session: String,
        program: String,
        poll_ms: u64,
    ) -> EditWorker {
        let (requests, to_worker) = channel::<EditRequest>();
        let (from_worker, events) = channel::<EditEvent>();
        let thread = std::thread::Builder::new()
            .name("emuterra-edit".to_string())
            .spawn(move || {
                let stream: emuterra_core::transfer::SftpStream =
                    match emuterra_core::sftp::open_sftp_stream_over(&channels, subsystem) {
                        Ok(stream) => Box::new(stream),
                        Err(error) => {
                            let _ = from_worker.send(EditEvent::Failed {
                                reason: error.to_string(),
                            });
                            return;
                        }
                    };
                drive(
                    stream,
                    settings,
                    session,
                    program,
                    Duration::from_millis(poll_ms),
                    to_worker,
                    from_worker,
                );
            })
            .ok();
        EditWorker {
            requests,
            events,
            thread,
        }
    }

    /// Asks the worker a question.
    ///
    /// The call **does not block**: the channel is unbounded and the worker
    /// does the waiting.
    pub fn send(&self, request: EditRequest) -> bool {
        self.requests.send(request).is_ok()
    }

    /// Takes **every** answer that has arrived.
    ///
    /// The drain is **not** a wait: a frame must never block on a network.
    pub fn drain(&mut self) -> Vec<EditEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            events.push(event);
        }
        events
    }

    /// Stops the worker and **waits** for it.
    pub fn stop(&mut self) {
        self.requests = channel().0;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for EditWorker {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The worker's loop.
fn drive(
    stream: emuterra_core::transfer::SftpStream,
    settings: emuterra_session::Settings,
    session: String,
    program: String,
    poll: Duration,
    to_worker: Receiver<EditRequest>,
    from_worker: Sender<EditEvent>,
) {
    let runner = match emuterra_core::transfer::TransferRunner::new(&settings, stream) {
        Ok(runner) => runner,
        Err(error) => {
            let _ = from_worker.send(EditEvent::Failed {
                reason: error.to_string(),
            });
            return;
        }
    };
    let mut remote = RunnerRemote::new(runner, &session, &session);
    let mut opener = ProgramOpener;
    let root = emuterra_session::Paths::resolve().cache.join("edit");
    run_loop(
        &mut remote,
        &mut opener,
        &program,
        &root,
        &session,
        poll,
        &to_worker,
        &from_worker,
    );
}

/// How many failed saves in a row are **reported** after the first one.
const FAILURE_CAP: u32 = 5;

/// The loop itself — over any remote and any opener, so that it can be tested.
#[allow(clippy::too_many_arguments)]
fn run_loop<R: EditRemote>(
    remote: &mut R,
    opener: &mut dyn EditOpener,
    program: &str,
    root: &Path,
    session: &str,
    poll: Duration,
    to_worker: &Receiver<EditRequest>,
    from_worker: &Sender<EditEvent>,
) {
    // The **edit** that is open, if there is one.
    let mut edit: Option<OpenEdit> = None;
    // Whether the worker is **waiting for the person's answer** — the answer
    // is the only thing that may happen while it waits.
    let mut waiting = false;

    loop {
        let request = if waiting {
            // The answer is the only thing that matters now: a poll that ran
            // again would ask the same question twice.
            match to_worker.recv() {
                Ok(request) => Some(request),
                Err(_) => break,
            }
        } else {
            match to_worker.recv_timeout(poll) {
                Ok(request) => Some(request),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        };

        if let Some(request) = request {
            match request {
                EditRequest::Fetch {
                    remote: path,
                    local,
                } => {
                    let event = match remote.download(&path, &local) {
                        Ok(()) => EditEvent::Fetched {
                            remote: path,
                            local,
                        },
                        Err(error) => EditEvent::Failed {
                            reason: fault_sentence(&error),
                        },
                    };
                    if from_worker.send(event).is_err() {
                        break;
                    }
                }
                EditRequest::Edit { remote: path } => {
                    if edit.is_some() {
                        // The open edit is **not** replaced: its changes would
                        // never be uploaded and its copy would be leaked.
                        let reason = emuterra_session::i18n::translate("edit.already-open");
                        if from_worker.send(EditEvent::Failed { reason }).is_err() {
                            break;
                        }
                        continue;
                    }
                    match begin(remote, opener, program, root, &path) {
                        Ok(open) => {
                            let copy = open.copy.clone();
                            edit = Some(open);
                            waiting = false;
                            if from_worker
                                .send(EditEvent::Editing { remote: path, copy })
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(error) => {
                            if from_worker
                                .send(EditEvent::Failed {
                                    reason: fault_sentence(&error),
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                    }
                }
                EditRequest::Resolve { choice } => {
                    waiting = false;
                    let Some(mut open) = edit.take() else {
                        continue;
                    };
                    let event = match open.session.resolve(remote, &choice) {
                        Ok(SaveOutcome::Uploaded) => EditEvent::Uploaded {
                            remote: open.remote.clone(),
                        },
                        Ok(SaveOutcome::SavedAs { path }) => EditEvent::SavedAs {
                            remote: open.remote.clone(),
                            path,
                        },
                        Ok(SaveOutcome::Discarded) => EditEvent::Discarded {
                            remote: open.remote.clone(),
                        },
                        // Nothing to upload: nothing is reported.
                        Ok(SaveOutcome::Nothing) => {
                            edit = Some(open);
                            continue;
                        }
                        // The **conflict** answers the conflict, and the file
                        // changed again in the meantime: the person is asked
                        // once more.
                        Ok(SaveOutcome::Conflict { .. }) => {
                            waiting = true;
                            EditEvent::Conflict {
                                remote: open.remote.clone(),
                            }
                        }
                        Err(error) => EditEvent::Failed {
                            reason: fault_sentence(&error),
                        },
                    };
                    edit = Some(open);
                    if from_worker.send(event).is_err() {
                        break;
                    }
                }
                EditRequest::Stop => {
                    if let Some(open) = edit.take() {
                        let _ = open.session.finish();
                    }
                    let _ = from_worker.send(EditEvent::Finished {
                        remote: session.to_string(),
                    });
                    break;
                }
            }
            continue;
        }

        // The **poll**: the copy is looked at, and a save is uploaded.
        let Some(mut open) = edit.take() else {
            continue;
        };
        if open.process.finished() {
            // The editor ended: the last save goes up, and the copy goes away.
            let name = open.remote.clone();
            let outcome = open.session.save(remote);
            match outcome {
                Ok(SaveOutcome::Conflict { .. }) => {
                    // The server's file changed: the person is asked, and the
                    // copy stays until the answer comes.
                    waiting = true;
                    edit = Some(open);
                    let _ = from_worker.send(EditEvent::Conflict { remote: name });
                }
                Ok(_) => {
                    let _ = from_worker.send(EditEvent::Uploaded {
                        remote: name.clone(),
                    });
                    let _ = open.session.finish();
                    let _ = from_worker.send(EditEvent::Finished { remote: name });
                }
                Err(error) => {
                    let _ = from_worker.send(EditEvent::Failed {
                        reason: fault_sentence(&error),
                    });
                    let _ = open.session.finish();
                    let _ = from_worker.send(EditEvent::Finished { remote: name });
                }
            }
            continue;
        }
        match open.session.save(remote) {
            Ok(SaveOutcome::Uploaded) => {
                open.failures = 0;
                let event = EditEvent::Uploaded {
                    remote: open.remote.clone(),
                };
                edit = Some(open);
                if from_worker.send(event).is_err() {
                    break;
                }
            }
            Ok(SaveOutcome::Conflict { .. }) => {
                waiting = true;
                let event = EditEvent::Conflict {
                    remote: open.remote.clone(),
                };
                edit = Some(open);
                if from_worker.send(event).is_err() {
                    break;
                }
            }
            Ok(_) => {
                edit = Some(open);
            }
            Err(error) => {
                // The edit **stays open**: the save is tried again on the next
                // poll. Only the first failure and the capped one are reported.
                open.failures += 1;
                let report = open.failures == 1 || open.failures == FAILURE_CAP;
                edit = Some(open);
                if report {
                    let event = EditEvent::Failed {
                        reason: fault_sentence(&error),
                    };
                    if from_worker.send(event).is_err() {
                        break;
                    }
                }
            }
        }
    }
}

/// The **sentence** a fault is drawn as — the catalogue's.
///
/// The core's fault says **what** happened and carries the data — the path,
/// the system's own words, the number of failures — and the window says it in
/// the person's language. The command line says the same fault in the same
/// words; the two cannot disagree about the *fact*,
/// because there is one implementation of the edit, one kind of fault and
/// **one** catalogue row per kind (`EditFault::sentence`).
pub fn fault_sentence(fault: &EditFault) -> String {
    match fault.sentence() {
        Some((key, arguments)) => {
            let arguments: Vec<(&str, &str)> = arguments
                .iter()
                .map(|(name, value)| (*name, value.as_str()))
                .collect();
            emuterra_session::i18n::translate_with(key, &arguments)
        }
        // The front end's own sentence — already the catalogue's.
        None => fault.to_string(),
    }
}

/// An **edit** that is open.
struct OpenEdit {
    /// The edit itself — the private copy and the rules.
    session: EditSession,
    /// The file on the server.
    remote: String,
    /// The **editor** — the process that holds the copy.
    process: Box<dyn EditProcess>,
    /// The private copy's path — shown to the person.
    copy: PathBuf,
    /// The saves that failed in a row.
    failures: u32,
}

/// **Begins** an edit: the private copy, the download and the editor.
fn begin<R: EditRemote>(
    remote: &mut R,
    opener: &mut dyn EditOpener,
    program: &str,
    root: &Path,
    path: &str,
) -> Result<OpenEdit, EditFault> {
    std::fs::create_dir_all(root).map_err(|error| EditFault::CacheDirectory {
        path: root.to_path_buf(),
        error: error.to_string(),
    })?;
    let session = EditSession::begin(remote, path, root)?;
    let copy = session.path().to_path_buf();
    let process = opener.open(program, session.path())?;
    Ok(OpenEdit {
        session,
        remote: path.to_string(),
        process,
        copy,
        failures: 0,
    })
}

/// The **editor** — the program of this machine.
///
/// ## The empty program
///
/// The empty program is the operating system's own opener, and it is the
/// platform's own program that opens a file: `xdg-open`, `open` and
/// `ShellExecuteW` all take a **path**. The window's own door is
/// [`crate::urls::SystemFileOpener`], and it is used here — the same door the
/// program's own files are opened with.
struct ProgramOpener;

impl EditOpener for ProgramOpener {
    fn open(&mut self, program: &str, file: &Path) -> Result<Box<dyn EditProcess>, EditFault> {
        if program.is_empty() {
            emuterra_core::edit::refuse_launcher_for_system_opener(file)?;
            // The operating system's own opener **has its own sentence** — the
            // one the `urls` module reads out of the catalogue — and the fault
            // carries it as it is.
            crate::urls::SystemFileOpener
                .open_file(file)
                .map_err(|reason| EditFault::FrontEnd { reason })?;
            // The operating system's opener **ends at once** — the program it
            // starts is not the editor. The edit therefore stays open until
            // the window says that it is over, and the private copy stays
            // until then.
            return Ok(Box::new(OpenEnded));
        }
        // The configured editor is intentionally launched as-is: console editors are user-visible
        // editing tools, while GUI editors are already windowed applications.
        let child = std::process::Command::new(program)
            .arg(file)
            .spawn()
            .map_err(|error| EditFault::Editor {
                program: program.to_string(),
                error: error.to_string(),
            })?;
        Ok(Box::new(Process { child: Some(child) }))
    }
}

/// An editor that **never** ends — the operating system's own opener.
struct OpenEnded;

impl EditProcess for OpenEnded {
    fn finished(&mut self) -> bool {
        false
    }
}

/// The **process** of the editor.
struct Process {
    /// The child — `None` once it has been waited for.
    child: Option<std::process::Child>,
}

impl EditProcess for Process {
    fn finished(&mut self) -> bool {
        let Some(child) = self.child.as_mut() else {
            return true;
        };
        match child.try_wait() {
            Ok(Some(_)) => {
                self.child = None;
                true
            }
            Ok(None) => false,
            Err(_) => {
                self.child = None;
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use emuterra_core::edit::FileStamp;

    /// A remote that is a directory, whose uploads can be made to fail.
    struct DirRemote {
        root: PathBuf,
        fail_uploads: u32,
    }

    impl DirRemote {
        fn local(&self, path: &str) -> PathBuf {
            self.root.join(path.trim_start_matches('/'))
        }
    }

    impl EditRemote for DirRemote {
        fn stat(&mut self, path: &str) -> Result<FileStamp, EditFault> {
            FileStamp::of(&self.local(path))
        }
        fn download(&mut self, path: &str, local: &Path) -> Result<(), EditFault> {
            std::fs::copy(self.local(path), local).map_err(|error| EditFault::Remote {
                detail: error.to_string(),
            })?;
            Ok(())
        }
        fn upload(&mut self, local: &Path, path: &str) -> Result<(), EditFault> {
            if self.fail_uploads > 0 {
                self.fail_uploads -= 1;
                return Err(EditFault::Remote {
                    detail: "network down".to_string(),
                });
            }
            let target = self.local(path);
            std::fs::create_dir_all(target.parent().expect("parent")).expect("dir");
            std::fs::copy(local, target).map_err(|error| EditFault::Remote {
                detail: error.to_string(),
            })?;
            Ok(())
        }
    }

    /// An opener whose editor never ends.
    struct NeverEnds;
    impl EditOpener for NeverEnds {
        fn open(&mut self, _: &str, _: &Path) -> Result<Box<dyn EditProcess>, EditFault> {
            Ok(Box::new(OpenEnded))
        }
    }

    struct Rig {
        requests: Sender<EditRequest>,
        events: Receiver<EditEvent>,
        thread: Option<std::thread::JoinHandle<()>>,
        _temp: tempfile::TempDir,
    }

    fn rig(fail_uploads: u32, files: &[&str]) -> Rig {
        let temp = tempfile::tempdir().expect("temp");
        let server = temp.path().join("server");
        for file in files {
            let path = server.join(file.trim_start_matches('/'));
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
            std::fs::write(&path, b"first\n").expect("file");
        }
        let cache = temp.path().join("cache");
        let (requests, to_worker) = channel::<EditRequest>();
        let (from_worker, events) = channel::<EditEvent>();
        let thread = std::thread::spawn(move || {
            let mut remote = DirRemote {
                root: server,
                fail_uploads,
            };
            run_loop(
                &mut remote,
                &mut NeverEnds,
                "editor",
                &cache,
                "s",
                Duration::from_millis(10),
                &to_worker,
                &from_worker,
            );
        });
        Rig {
            requests,
            events,
            thread: Some(thread),
            _temp: temp,
        }
    }

    impl Rig {
        fn next(&self) -> EditEvent {
            self.events
                .recv_timeout(Duration::from_secs(10))
                .expect("an event")
        }
        fn stop(mut self) {
            self.requests.send(EditRequest::Stop).expect("stop");
            self.thread.take().expect("thread").join().expect("join");
        }
    }

    /// A failed save does not forget the edit — the next poll retries.
    #[test]
    fn a_failed_save_is_retried() {
        let rig = rig(1, &["/srv/a.txt"]);
        rig.requests
            .send(EditRequest::Edit {
                remote: "/srv/a.txt".to_string(),
            })
            .expect("send");
        let copy = match rig.next() {
            EditEvent::Editing { copy, .. } => copy,
            other => panic!("{other:?}"),
        };
        std::fs::write(&copy, b"first\nedited\n").expect("save");
        assert!(matches!(rig.next(), EditEvent::Failed { .. }));
        assert_eq!(
            rig.next(),
            EditEvent::Uploaded {
                remote: "/srv/a.txt".to_string()
            }
        );
        rig.stop();
    }

    /// A second Edit does not replace the open edit.
    #[test]
    fn a_second_edit_is_refused_while_one_is_open() {
        let rig = rig(0, &["/srv/a.txt", "/srv/b.txt"]);
        for name in ["/srv/a.txt", "/srv/b.txt"] {
            rig.requests
                .send(EditRequest::Edit {
                    remote: name.to_string(),
                })
                .expect("send");
        }
        let copy = match rig.next() {
            EditEvent::Editing { copy, .. } => copy,
            other => panic!("{other:?}"),
        };
        assert!(matches!(rig.next(), EditEvent::Failed { .. }));
        // The first edit still uploads its saves.
        std::fs::write(&copy, b"first\nedited\n").expect("save");
        assert_eq!(
            rig.next(),
            EditEvent::Uploaded {
                remote: "/srv/a.txt".to_string()
            }
        );
        rig.stop();
    }

    /// Discard and Save as are told apart from an upload.
    #[test]
    fn discard_and_save_as_have_their_own_events() {
        for (choice, expected) in [
            (
                ConflictChoice::Discard,
                EditEvent::Discarded {
                    remote: "/srv/a.txt".to_string(),
                },
            ),
            (
                ConflictChoice::SaveAs("b.txt".to_string()),
                EditEvent::SavedAs {
                    remote: "/srv/a.txt".to_string(),
                    path: "/srv/b.txt".to_string(),
                },
            ),
        ] {
            let rig = rig(0, &["/srv/a.txt"]);
            rig.requests
                .send(EditRequest::Edit {
                    remote: "/srv/a.txt".to_string(),
                })
                .expect("send");
            let copy = match rig.next() {
                EditEvent::Editing { copy, .. } => copy,
                other => panic!("{other:?}"),
            };
            // The server's file changes, then the person saves: a conflict.
            //
            // No wall-clock sleep: the conflict rule compares the **stamp**
            // of the server's file with the one taken when it was
            // downloaded, and the size is part of the stamp — the server's
            // file is a different length, so it is a different file without
            // waiting for the clock to tick over.
            std::fs::write(
                rig._temp.path().join("server/srv/a.txt"),
                b"theirs, longer\n",
            )
            .expect("server change");
            std::fs::write(&copy, b"first\nmine\n").expect("save");
            assert!(matches!(rig.next(), EditEvent::Conflict { .. }));
            rig.requests
                .send(EditRequest::Resolve { choice })
                .expect("send");
            assert_eq!(rig.next(), expected);
            rig.stop();
        }
    }
}
