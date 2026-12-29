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
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use emuterra_core::edit::{
    ConflictChoice, EditFault, EditOpener, EditProcess, EditRemote, EditSession, RunnerRemote,
    SaveOutcome,
};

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
        /// The file the answer is about.
        remote: String,
        /// The answer.
        choice: ConflictChoice,
    },
    /// Every edit is **over**.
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
    /// A save did not reach the server; the copy is kept.
    SaveFailed {
        /// The private copy that holds the change.
        copy: PathBuf,
        /// Why the save failed.
        reason: String,
    },
    /// The edit is over and the server does not have the copy's content.
    Kept {
        /// The file on the server.
        remote: String,
        /// The private copy that holds the change.
        copy: PathBuf,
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
    /// The thread itself, until it is told to end.
    thread: Option<std::thread::JoinHandle<()>>,
    /// Whether the thread has ended and been drained.
    over: bool,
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
        edit: emuterra_core::edit::EditSettings,
        root: PathBuf,
        files: crate::urls::SharedFileOpener,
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
                let (program, poll_ms) = (edit.editor, edit.poll_ms);
                drive(
                    stream,
                    settings,
                    session,
                    program,
                    Duration::from_millis(poll_ms),
                    &root,
                    to_worker,
                    from_worker,
                    files,
                );
            })
            .ok();
        EditWorker {
            requests,
            events,
            thread,
            over: false,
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
        loop {
            match self.events.try_recv() {
                Ok(event) => events.push(event),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.over = true;
                    break;
                }
            }
        }
        events
    }

    /// Whether the worker has ended and every answer has been taken.
    pub fn is_over(&self) -> bool {
        self.over
    }

    /// Tells the worker to end — the last saves and the removal of the copies —
    /// **without waiting** for it. [`wait_for_ending`] is for the process
    /// that is about to exit.
    pub fn end(&mut self) {
        self.requests = channel().0;
        if let Some(thread) = self.thread.take() {
            if let Ok(mut ending) = ENDING.lock() {
                ending.retain(|thread| !thread.is_finished());
                ending.push(thread);
            }
        }
    }
}

impl Drop for EditWorker {
    fn drop(&mut self) {
        self.end();
    }
}

/// The workers that were told to end and may still be saving.
static ENDING: Mutex<Vec<std::thread::JoinHandle<()>>> = Mutex::new(Vec::new());

/// Waits, for at most `limit`, until the workers that were told to end have
/// ended: a process that exits sooner would cut their last saves off.
pub fn wait_for_ending(limit: Duration) {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline
        && ENDING
            .lock()
            .is_ok_and(|ending| ending.iter().any(|thread| !thread.is_finished()))
    {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The worker's loop.
#[allow(
    clippy::too_many_arguments,
    reason = "everything the thread is started with"
)]
fn drive(
    stream: emuterra_core::transfer::SftpStream,
    settings: emuterra_session::Settings,
    session: String,
    program: String,
    poll: Duration,
    root: &Path,
    to_worker: Receiver<EditRequest>,
    from_worker: Sender<EditEvent>,
    files: crate::urls::SharedFileOpener,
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
    let mut opener = ProgramOpener { files };
    run_loop(
        &mut remote,
        &mut opener,
        &program,
        root,
        poll,
        &to_worker,
        &from_worker,
    );
}

/// How many failed saves in a row are **reported** after the first one.
const FAILURE_CAP: u32 = 5;

/// The loop itself — over any remote and any opener, so that it can be tested.
#[allow(clippy::too_many_arguments, reason = "the seams a test replaces")]
fn run_loop<R: EditRemote>(
    remote: &mut R,
    opener: &mut dyn EditOpener,
    program: &str,
    root: &Path,
    poll: Duration,
    to_worker: &Receiver<EditRequest>,
    from_worker: &Sender<EditEvent>,
) {
    // The edits that are open, one per file.
    let mut edits: Vec<OpenEdit> = Vec::new();
    // A window that is gone hears nothing: a failed send changes nothing here.
    let say = |event: EditEvent| {
        let _ = from_worker.send(event);
    };

    loop {
        match to_worker.recv_timeout(poll) {
            Ok(EditRequest::Fetch {
                remote: path,
                local,
            }) => say(match remote.download(&path, &local) {
                Ok(()) => EditEvent::Fetched {
                    remote: path,
                    local,
                },
                Err(error) => EditEvent::Failed {
                    reason: fault_sentence(&error),
                },
            }),
            Ok(EditRequest::Edit { remote: path }) => {
                let found = edits.iter_mut().find(|open| open.remote == path);
                let opened = match found {
                    Some(open) => again(remote, opener, program, open),
                    None => begin(remote, opener, program, root, &path).map(|open| {
                        let copy = open.copy.clone();
                        edits.push(open);
                        copy
                    }),
                };
                say(match opened {
                    Ok(copy) => EditEvent::Editing { remote: path, copy },
                    Err(error) => EditEvent::Failed {
                        reason: fault_sentence(&error),
                    },
                });
            }
            Ok(EditRequest::Resolve {
                remote: path,
                choice,
            }) => {
                let Some(open) = edits.iter_mut().find(|open| open.remote == path) else {
                    continue;
                };
                open.conflicted = false;
                match open.session.resolve(remote, &choice) {
                    Ok(SaveOutcome::Uploaded) => say(EditEvent::Uploaded { remote: path }),
                    Ok(SaveOutcome::SavedAs { path: written }) => say(EditEvent::SavedAs {
                        remote: path,
                        path: written,
                    }),
                    Ok(SaveOutcome::Discarded) => say(EditEvent::Discarded { remote: path }),
                    // Nothing to upload: nothing is reported.
                    Ok(SaveOutcome::Nothing) => {}
                    // The file changed again in the meantime: asked once more.
                    Ok(SaveOutcome::Conflict { .. }) => {
                        open.conflicted = true;
                        say(EditEvent::Conflict { remote: path });
                    }
                    Err(error) => say(EditEvent::SaveFailed {
                        copy: open.copy.clone(),
                        reason: fault_sentence(&error),
                    }),
                }
            }
            Ok(EditRequest::Stop) => break,
            Err(RecvTimeoutError::Timeout) => {
                // The **poll**: every copy is looked at, and a save is uploaded.
                let mut index = 0;
                while index < edits.len() {
                    if poll_one(remote, &mut edits[index], &say) {
                        let open = edits.remove(index);
                        let _ = open.session.finish();
                        say(EditEvent::Finished {
                            remote: open.remote,
                        });
                    } else {
                        index += 1;
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    // The pane or the window is gone: every copy gets one last look.
    for open in edits {
        end_edit(remote, open, &say);
    }
}

/// The last save of an edit. A copy the server has all of is removed; any
/// other stays on this machine, and its path is logged and told.
fn end_edit<R: EditRemote>(remote: &mut R, mut open: OpenEdit, say: &dyn Fn(EditEvent)) {
    if !matches!(open.session.has_save(), Ok(false)) {
        // Said before the upload: a process that ends while the server does
        // not answer has still told where the change is.
        tracing::info!(copy = %open.copy.display(), "uploading an edited copy one last time");
        match open.session.save(remote) {
            Ok(SaveOutcome::Uploaded) => say(EditEvent::Uploaded {
                remote: open.remote.clone(),
            }),
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(error = %fault_sentence(&error), "the last save failed");
            }
        }
    }
    if matches!(open.session.has_save(), Ok(false)) {
        let _ = open.session.finish();
        say(EditEvent::Finished {
            remote: open.remote,
        });
    } else {
        tracing::warn!(copy = %open.copy.display(), "an unsaved copy is kept");
        say(EditEvent::Kept {
            remote: open.remote,
            copy: open.copy,
        });
    }
}

/// One look at one edit. `true` when it is over: the editor ended and the
/// server has everything.
fn poll_one<R: EditRemote>(remote: &mut R, open: &mut OpenEdit, say: &dyn Fn(EditEvent)) -> bool {
    // A question that is not answered yet is not asked a second time.
    if open.conflicted {
        return false;
    }
    // Asked **before** the save, so a change the editor made as it ended is
    // seen by it.
    let ended = open.process.finished();
    match open.session.save(remote) {
        // The server's file changed: the person is asked, and the copy stays
        // until the answer comes.
        Ok(SaveOutcome::Conflict { .. }) => {
            open.conflicted = true;
            say(EditEvent::Conflict {
                remote: open.remote.clone(),
            });
            false
        }
        Ok(outcome) => {
            open.failures = 0;
            if outcome == SaveOutcome::Uploaded {
                say(EditEvent::Uploaded {
                    remote: open.remote.clone(),
                });
            }
            ended
        }
        Err(error) => {
            // The edit **stays open**: the save is tried again on the next
            // poll, whether the editor still runs or not — the copy holds the
            // only version of the change. Only the first failure and the
            // capped one are reported.
            open.failures += 1;
            if open.failures == 1 || open.failures == FAILURE_CAP {
                say(EditEvent::SaveFailed {
                    copy: open.copy.clone(),
                    reason: fault_sentence(&error),
                });
            }
            false
        }
    }
}

/// *Edit* on a file that is **already open**: a copy with no unsaved change is
/// fetched again, and the editor is opened on it again.
fn again<R: EditRemote>(
    remote: &mut R,
    opener: &mut dyn EditOpener,
    program: &str,
    open: &mut OpenEdit,
) -> Result<PathBuf, EditFault> {
    if !open.session.has_save()? {
        open.session.fetch_again(remote)?;
    }
    open.process = opener.open(program, open.session.path())?;
    open.conflicted = false;
    open.failures = 0;
    Ok(open.copy.clone())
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
    /// Whether the person has been asked about a change on the server.
    conflicted: bool,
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
    let process = match opener.open(program, session.path()) {
        Ok(process) => process,
        Err(error) => {
            // Nothing was edited: the copy goes.
            let _ = session.finish();
            return Err(error);
        }
    };
    Ok(OpenEdit {
        session,
        remote: path.to_string(),
        process,
        copy,
        failures: 0,
        conflicted: false,
    })
}

/// The **editor** — the program of this machine.
///
/// ## The empty program
///
/// The empty program is the operating system's own opener, and it is the
/// platform's own program that opens a file: `xdg-open`, `open` and
/// `ShellExecuteW` all take a **path**. The window's own file opener is used
/// here — the same door the program's own files are opened with.
struct ProgramOpener {
    /// The window's door to the system, for the empty program.
    files: crate::urls::SharedFileOpener,
}

impl EditOpener for ProgramOpener {
    fn open(&mut self, program: &str, file: &Path) -> Result<Box<dyn EditProcess>, EditFault> {
        if program.is_empty() {
            emuterra_core::edit::refuse_launcher_for_system_opener(file)?;
            // The operating system's own opener **has its own sentence** — the
            // one the `urls` module reads out of the catalogue — and the fault
            // carries it as it is.
            self.files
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
        rig_with(Box::new(NeverEnds), fail_uploads, files)
    }

    /// An opener whose editor saves a change and ends at once.
    struct SavesAndQuits;
    impl EditOpener for SavesAndQuits {
        fn open(&mut self, _: &str, file: &Path) -> Result<Box<dyn EditProcess>, EditFault> {
            std::fs::write(file, b"first\nchanged by the editor\n").expect("save");
            Ok(Box::new(Ended))
        }
    }
    struct Ended;
    impl EditProcess for Ended {
        fn finished(&mut self) -> bool {
            true
        }
    }

    fn slow_rig(fail_uploads: u32, files: &[&str]) -> Rig {
        let hour = Duration::from_secs(3600);
        rig_polling(Box::new(NeverEnds), fail_uploads, files, hour)
    }

    fn rig_with(opener: Box<dyn EditOpener + Send>, fail_uploads: u32, files: &[&str]) -> Rig {
        rig_polling(opener, fail_uploads, files, Duration::from_millis(10))
    }

    fn rig_polling(
        mut opener: Box<dyn EditOpener + Send>,
        fail_uploads: u32,
        files: &[&str],
        poll: Duration,
    ) -> Rig {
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
                opener.as_mut(),
                "editor",
                &cache,
                poll,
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
        /// Drops the request channel, as a window does, and waits.
        fn close(&mut self) {
            self.requests = channel().0;
            self.thread.take().expect("thread").join().expect("join");
        }
        fn stop(&mut self) {
            self.requests.send(EditRequest::Stop).expect("stop");
            self.thread.take().expect("thread").join().expect("join");
        }
    }

    /// A failed save does not forget the edit — the next poll retries.
    #[test]
    fn a_failed_save_is_retried() {
        let mut rig = rig(1, &["/srv/a.txt"]);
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
        assert!(matches!(rig.next(), EditEvent::SaveFailed { .. }));
        assert_eq!(
            rig.next(),
            EditEvent::Uploaded {
                remote: "/srv/a.txt".to_string()
            }
        );
        rig.stop();
    }

    /// The editor ended and the upload failed: the copy holds the only
    /// version of the change, so it stays and the message says where.
    #[test]
    fn a_failed_last_save_keeps_the_copy() {
        let mut rig = rig_with(Box::new(SavesAndQuits), u32::MAX, &["/srv/a.txt"]);
        rig.requests
            .send(EditRequest::Edit {
                remote: "/srv/a.txt".to_string(),
            })
            .expect("send");
        let copy = match rig.next() {
            EditEvent::Editing { copy, .. } => copy,
            other => panic!("{other:?}"),
        };
        let failure = format!("{:?}", rig.next());
        rig.stop();
        assert!(copy.exists(), "the unsaved copy is gone: {failure}");
        assert!(
            failure.contains(&format!("{:?}", copy.display().to_string()).replace('"', "")),
            "the failure does not name the copy: {failure}"
        );
    }

    impl Rig {
        fn edit(&self, path: &str) -> PathBuf {
            self.requests
                .send(EditRequest::Edit {
                    remote: path.to_string(),
                })
                .expect("send");
            match self.next() {
                EditEvent::Editing { copy, .. } => copy,
                other => panic!("{other:?}"),
            }
        }
    }

    /// Several files are edited at once, and each uploads its own saves.
    #[test]
    fn a_second_file_opens_beside_the_first() {
        let mut rig = rig(0, &["/srv/a.txt", "/srv/b.txt"]);
        let first = rig.edit("/srv/a.txt");
        let second = rig.edit("/srv/b.txt");
        for (copy, path) in [(second, "/srv/b.txt"), (first, "/srv/a.txt")] {
            std::fs::write(&copy, b"first\nedited\n").expect("save");
            assert_eq!(
                rig.next(),
                EditEvent::Uploaded {
                    remote: path.to_string()
                }
            );
        }
        rig.stop();
    }

    /// *Edit* on an open file with no unsaved change takes the server's
    /// present content into the same copy.
    #[test]
    fn editing_an_open_file_again_fetches_it_again() {
        let mut rig = rig(0, &["/srv/a.txt"]);
        let copy = rig.edit("/srv/a.txt");
        std::fs::write(
            rig._temp.path().join("server/srv/a.txt"),
            b"changed there\n",
        )
        .expect("server change");
        assert_eq!(rig.edit("/srv/a.txt"), copy);
        assert_eq!(std::fs::read(&copy).expect("copy"), b"changed there\n");
        std::fs::write(&copy, b"changed there\nand here\n").expect("save");
        assert!(matches!(rig.next(), EditEvent::Uploaded { .. }));
        rig.stop();
    }

    /// *Edit* on an open file with an unsaved change keeps that change.
    #[test]
    fn editing_an_unsaved_file_again_keeps_the_change() {
        let mut rig = rig(u32::MAX, &["/srv/a.txt"]);
        let copy = rig.edit("/srv/a.txt");
        std::fs::write(&copy, b"first\nmine\n").expect("save");
        assert!(matches!(rig.next(), EditEvent::SaveFailed { .. }));
        rig.requests
            .send(EditRequest::Edit {
                remote: "/srv/a.txt".to_string(),
            })
            .expect("send");
        while !matches!(rig.next(), EditEvent::Editing { .. }) {}
        assert_eq!(std::fs::read(&copy).expect("copy"), b"first\nmine\n");
        rig.stop();
    }

    /// The window is gone: a change made since the last look is still
    /// uploaded, and the copies go.
    #[test]
    fn the_end_of_the_worker_saves_once_more_and_removes_the_copies() {
        let mut rig = slow_rig(0, &["/srv/a.txt", "/srv/b.txt"]);
        let changed = rig.edit("/srv/a.txt");
        let unchanged = rig.edit("/srv/b.txt");
        std::fs::write(&changed, b"first\nlast words\n").expect("save");
        rig.close();
        assert_eq!(
            std::fs::read(rig._temp.path().join("server/srv/a.txt")).expect("server"),
            b"first\nlast words\n"
        );
        assert!(!changed.exists() && !unchanged.exists());
    }

    /// The last save failed: the copy stays and is named.
    #[test]
    fn the_end_of_the_worker_keeps_a_copy_it_cannot_save() {
        let mut rig = slow_rig(u32::MAX, &["/srv/a.txt"]);
        let copy = rig.edit("/srv/a.txt");
        std::fs::write(&copy, b"first\nlast words\n").expect("save");
        rig.close();
        assert!(copy.exists());
        assert!(rig
            .events
            .try_iter()
            .any(|event| matches!(event, EditEvent::Kept { copy: kept, .. } if kept == copy)));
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
            let mut rig = rig(0, &["/srv/a.txt"]);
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
                .send(EditRequest::Resolve {
                    remote: "/srv/a.txt".to_string(),
                    choice,
                })
                .expect("send");
            assert_eq!(rig.next(), expected);
            rig.stop();
        }
    }
}
