//! The SFTP browser's **worker** — a thread of its own.
//!
//! ## Why a thread and not a task on the event loop
//!
//! The listing is a **network round trip**, and the window must not wait for
//! one: The pane asks the worker for a listing and goes on drawing — it says
//! *"listing…"* and the frames keep coming.
//!
//! ## The shape is the rotation's shape
//!
//! *"A background worker that reports to the window through a channel is an
//! established shape: the rotation runs on its own thread and the event loop
//! drains it"*. So this is two `std::sync::mpsc` channels — one for the
//! requests, one for the answers — and the window **drains** the answers. The
//! worker never touches the window and the window never touches the worker.
//!
//! ## The fault is **named**, not a sentence
//!
//! The worker hands back the [`SftpFault`] the client gave it, and the fault
//! carries the **window that ran out**. The pane turns it into a sentence in
//! **one** place, and the answer to "the server stopped answering" is not a
//! string the worker matched against.

use std::sync::mpsc::{channel, Receiver, Sender};

use emuterra_core::sftp::{RemoteEntry, RemoteFiles, SftpFault};
use emuterra_core::sync::{Folder, RemoteSync, SyncError, SyncOptions, SyncReport};
use emuterra_core::transfer::{SftpStream, TransferRunner};
use emuterra_transfer::compare::SyncPlan;
use emuterra_transfer::textdiff::{self, DiffOutcome, DiffSettings};
use emuterra_transfer::verify::ChecksumAlgo;

/// What the pane asks the worker for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SftpRequest {
    /// List the directory at this path.
    ///
    /// The path is the **server's** own — `/srv/log` — and never a local one.
    List {
        /// The directory to list.
        path: String,
    },
    /// Make a directory — the window's *new folder* panel.
    Mkdir {
        /// The directory to make.
        path: String,
    },
    /// Make an empty file — the browser's *New file*.
    CreateFile {
        /// The file to make.
        path: String,
    },
    /// Move a file or a directory — the window's *rename* panel.
    Rename {
        /// The path the entry is at now.
        old: String,
        /// The path it is to be at.
        new: String,
    },
    /// Copy one **file** on the server — the browser's *Duplicate*.
    Copy {
        /// The file to copy.
        src: String,
        /// The path of the copy.
        dst: String,
    },
    /// Remove the originals of a move that arrived in full; the answer comes
    /// through [`SftpWorker::drain_moves`].
    RemoveMoved {
        /// The originals.
        originals: Vec<String>,
        /// What was copied, by path.
        copied: emuterra_core::sftp::Copied,
    },
    /// Remove a file or a directory — the window's *delete* panel.
    Remove {
        /// The path to remove.
        path: String,
        /// Whether it is a directory — the server has two operations for it.
        directory: bool,
    },
    /// Set the permissions — the window's *permission editor*.
    SetPermissions {
        /// The path whose permissions change.
        path: String,
        /// The **permission** bits — the low twelve.
        permissions: u32,
    },
    /// The attributes of one entry — the window's *properties* panel.
    Stat {
        /// The path to ask about.
        path: String,
    },
    /// The **folders** of a directory, for the path box's `Tab`. It is a
    /// listing like [`SftpRequest::List`], but its answer is not the pane's
    /// listing and never replaces it.
    Complete {
        /// The directory whose folders are wanted.
        parent: String,
    },
}

/// Which operation the worker performed.
///
/// The name is the **promise**: the window says "the rename did not work" and
/// not "the operation did not work" — and the operation is the one the person
/// asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SftpOperation {
    /// A directory was made.
    Mkdir,
    /// An empty file was made.
    CreateFile,
    /// An entry was moved.
    Rename,
    /// A file was copied on the server.
    Copy,
    /// An entry was removed.
    Remove,
    /// The permissions of an entry were set.
    SetPermissions,
}

impl SftpOperation {
    /// The name of the operation, as a person reads it.
    ///
    /// The words are the **catalogue's**, because a person reads them in the
    /// note the window shows.
    pub fn name(self) -> String {
        match self {
            SftpOperation::Mkdir => emuterra_session::tr!("file-ops.operation.mkdir"),
            SftpOperation::CreateFile => emuterra_session::tr!("file-ops.operation.create-file"),
            SftpOperation::Rename => emuterra_session::tr!("file-ops.operation.rename"),
            SftpOperation::Copy => emuterra_session::tr!("file-ops.operation.copy"),
            SftpOperation::Remove => emuterra_session::tr!("file-ops.operation.remove"),
            SftpOperation::SetPermissions => {
                emuterra_session::tr!("file-ops.operation.permissions")
            }
        }
    }
}

/// What the worker answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SftpEvent {
    /// The listing of a directory.
    Listing {
        /// The directory that was listed — the answer names **which** request
        /// it belongs to, because a pane that asked for two directories in a
        /// row must be able to tell the two answers apart.
        path: String,
        /// The children, in the order the server sent them.
        entries: Vec<RemoteEntry>,
        /// Whether the listing was cut at `transfer.file_list_limit`.
        truncated: bool,
    },
    /// The listing failed.
    Failed {
        /// The directory that could not be listed.
        path: String,
        /// **Why** — the named fault, not a sentence.
        fault: SftpFault,
    },
    /// An operation **worked**.
    Done {
        /// Which operation it was.
        operation: SftpOperation,
        /// The path it was about.
        path: String,
    },
    /// A file was **copied** — and which way the bytes went.
    Copied {
        /// The path of the copy.
        path: String,
        /// On the server (`copy-data`) or through this machine.
        way: emuterra_core::sftp::CopyWay,
    },
    /// An operation **did not** work.
    Refused {
        /// Which operation it was.
        operation: SftpOperation,
        /// The path it was about.
        path: String,
        /// **Why** — the named fault, not a sentence.
        fault: SftpFault,
    },
    /// A **delete** removed part of what it was asked to and could not
    /// remove the rest: how many entries went, and every one that stayed
    /// with the step that failed and the server's reason.
    RemoveIncomplete {
        /// The path the delete was about.
        path: String,
        /// How many entries were removed.
        removed: usize,
        /// The entries that were not removed, in the order the walk met them.
        failures: Vec<emuterra_core::sftp::RemoveFailure>,
    },
    /// The attributes of one entry.
    Stat {
        /// The path the attributes are about.
        path: String,
        /// The entry itself.
        entry: RemoteEntry,
    },
    /// The folder names of a directory asked for by `Tab` in a path box;
    /// `None` when it could not be listed (the typed path stays as it is).
    Completed {
        /// The directory that was asked about.
        parent: String,
        /// Its folders' names.
        folders: Option<Vec<String>>,
    },
    /// The attributes could not be read.
    StatFailed {
        /// The path the attributes were asked about.
        path: String,
        /// **Why** — the named fault, not a sentence.
        fault: SftpFault,
    },
}

/// The worker: the handle the window holds.
///
/// ## What it does **not** do
///
/// It does not draw, it does not decide, and it does not keep state: the pane
/// holds the listing, and the worker only carries the bytes between the
/// server and the pane.
pub struct SftpWorker {
    /// The requests, towards the thread.
    requests: Sender<SftpRequest>,
    /// The answers, back from the thread.
    events: Receiver<SftpEvent>,
    /// What a move's originals left behind, apart from the listing's answers
    /// so that a browser that is not showing can be asked for it.
    moves: Receiver<Vec<emuterra_core::sftp::MoveLeft>>,
    /// The thread handle. Shutdown drops it without joining so an unanswered
    /// request cannot block the window's event loop.
    thread: Option<std::thread::JoinHandle<()>>,
    /// Cancels a network request in progress before shutdown.
    cancel: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
}

impl std::fmt::Debug for SftpWorker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SftpWorker").finish_non_exhaustive()
    }
}

impl SftpWorker {
    /// Starts the worker with a lister.
    ///
    /// The lister is anything that can list a directory — the SFTP client over
    /// the terminal's own connection in the product, and a **scripted** one in
    /// a test. That is the seam that makes these three sentences
    /// testable without a server: a slow server, a server that stops answering
    /// and a listing that was cut are three facts a scripted lister can
    /// produce.
    pub fn start<L>(lister: L) -> SftpWorker
    where
        L: RemoteFiles + 'static,
    {
        let cancel = lister.cancellation_handle();
        let (requests, to_worker) = channel::<SftpRequest>();
        let (from_worker, events) = channel::<SftpEvent>();
        let (moved, moves) = channel();
        let thread = std::thread::Builder::new()
            .name("emuterra-sftp".to_string())
            .spawn(move || {
                let mut lister = lister;
                while let Ok(request) = to_worker.recv() {
                    match request {
                        SftpRequest::List { path } => {
                            let event = match lister.list(&path) {
                                Ok(listing) => SftpEvent::Listing {
                                    path,
                                    entries: listing.entries,
                                    truncated: listing.truncated,
                                },
                                Err(fault) => SftpEvent::Failed { path, fault },
                            };
                            if from_worker.send(event).is_err() {
                                break;
                            }
                        }
                        SftpRequest::Mkdir { path } => {
                            let event = match lister.mkdir(&path) {
                                Ok(()) => SftpEvent::Done {
                                    operation: SftpOperation::Mkdir,
                                    path,
                                },
                                Err(fault) => SftpEvent::Refused {
                                    operation: SftpOperation::Mkdir,
                                    path,
                                    fault,
                                },
                            };
                            if from_worker.send(event).is_err() {
                                break;
                            }
                        }
                        SftpRequest::CreateFile { path } => {
                            let event = match lister.create_file(&path) {
                                Ok(()) => SftpEvent::Done {
                                    operation: SftpOperation::CreateFile,
                                    path,
                                },
                                Err(fault) => SftpEvent::Refused {
                                    operation: SftpOperation::CreateFile,
                                    path,
                                    fault,
                                },
                            };
                            if from_worker.send(event).is_err() {
                                break;
                            }
                        }
                        SftpRequest::Rename { old, new } => {
                            let event = match lister.rename(&old, &new) {
                                Ok(()) => SftpEvent::Done {
                                    operation: SftpOperation::Rename,
                                    path: new,
                                },
                                Err(fault) => SftpEvent::Refused {
                                    operation: SftpOperation::Rename,
                                    path: old,
                                    fault,
                                },
                            };
                            if from_worker.send(event).is_err() {
                                break;
                            }
                        }
                        SftpRequest::Copy { src, dst } => {
                            let event = match lister.copy_file(&src, &dst) {
                                Ok(way) => SftpEvent::Copied { path: dst, way },
                                Err(fault) => SftpEvent::Refused {
                                    operation: SftpOperation::Copy,
                                    path: src,
                                    fault,
                                },
                            };
                            if from_worker.send(event).is_err() {
                                break;
                            }
                        }
                        SftpRequest::RemoveMoved { originals, copied } => {
                            let left = originals
                                .iter()
                                .flat_map(|path| {
                                    emuterra_core::sftp::remove_moved(&mut lister, path, &copied)
                                })
                                .collect();
                            if moved.send(left).is_err() {
                                break;
                            }
                        }
                        SftpRequest::Remove { path, directory } => {
                            // A folder goes with everything in it: SFTP has no
                            // recursive remove, so the walk is the core's.
                            let report =
                                emuterra_core::sftp::remove_tree(&mut lister, &path, directory);
                            let event = if report.is_complete() {
                                SftpEvent::Done {
                                    operation: SftpOperation::Remove,
                                    path,
                                }
                            } else {
                                SftpEvent::RemoveIncomplete {
                                    path,
                                    removed: report.removed,
                                    failures: report.failures,
                                }
                            };
                            if from_worker.send(event).is_err() {
                                break;
                            }
                        }
                        SftpRequest::SetPermissions { path, permissions } => {
                            let event = match lister.set_permissions(&path, permissions) {
                                Ok(()) => SftpEvent::Done {
                                    operation: SftpOperation::SetPermissions,
                                    path,
                                },
                                Err(fault) => SftpEvent::Refused {
                                    operation: SftpOperation::SetPermissions,
                                    path,
                                    fault,
                                },
                            };
                            if from_worker.send(event).is_err() {
                                break;
                            }
                        }
                        SftpRequest::Complete { parent } => {
                            let folders = lister.list(&parent).ok().map(|listing| {
                                listing
                                    .entries
                                    .into_iter()
                                    .filter(|entry| {
                                        entry.kind
                                            == emuterra_core::sftp::RemoteEntryKind::Directory
                                    })
                                    .map(|entry| entry.name)
                                    .collect::<Vec<String>>()
                            });
                            if from_worker
                                .send(SftpEvent::Completed { parent, folders })
                                .is_err()
                            {
                                break;
                            }
                        }
                        SftpRequest::Stat { path } => {
                            let event = match lister.stat(&path) {
                                Ok(entry) => SftpEvent::Stat { path, entry },
                                Err(fault) => SftpEvent::StatFailed { path, fault },
                            };
                            // The pane may have gone away; the answer is then
                            // simply dropped, and the thread ends when the
                            // request channel is closed.
                            if from_worker.send(event).is_err() {
                                break;
                            }
                        }
                    }
                }
            })
            .ok();
        SftpWorker {
            requests,
            events,
            moves,
            thread,
            cancel,
        }
    }

    /// Asks for a listing.
    ///
    /// The call **does not block**: the channel is unbounded and the worker
    /// does the waiting.
    ///
    /// `false` when the worker is gone — the thread died, or the pane dropped
    /// it — and the caller says so instead of waiting for an answer that will
    /// never come.
    pub fn list(&self, path: &str) -> bool {
        self.requests
            .send(SftpRequest::List {
                path: path.to_string(),
            })
            .is_ok()
    }

    /// Makes a directory on the server.
    ///
    /// The call **does not block** — the worker does the waiting, and the
    /// window is told when it is done.
    pub fn mkdir(&self, path: &str) -> bool {
        self.requests
            .send(SftpRequest::Mkdir {
                path: path.to_string(),
            })
            .is_ok()
    }

    /// Makes an empty file on the server.
    pub fn create_file(&self, path: &str) -> bool {
        self.requests
            .send(SftpRequest::CreateFile {
                path: path.to_string(),
            })
            .is_ok()
    }

    /// Moves an entry on the server.
    pub fn rename(&self, old: &str, new: &str) -> bool {
        self.requests
            .send(SftpRequest::Rename {
                old: old.to_string(),
                new: new.to_string(),
            })
            .is_ok()
    }

    /// Copies a file on the server.
    pub fn copy(&self, src: &str, dst: &str) -> bool {
        self.requests
            .send(SftpRequest::Copy {
                src: src.to_string(),
                dst: dst.to_string(),
            })
            .is_ok()
    }

    /// Removes an entry on the server.
    pub fn remove_moved(
        &self,
        originals: Vec<String>,
        copied: emuterra_core::sftp::Copied,
    ) -> bool {
        self.requests
            .send(SftpRequest::RemoveMoved { originals, copied })
            .is_ok()
    }

    /// Asks for the removal of a file or a folder.
    pub fn remove(&self, path: &str, directory: bool) -> bool {
        self.requests
            .send(SftpRequest::Remove {
                path: path.to_string(),
                directory,
            })
            .is_ok()
    }

    /// Sets the permissions of an entry on the server.
    pub fn set_permissions(&self, path: &str, permissions: u32) -> bool {
        self.requests
            .send(SftpRequest::SetPermissions {
                path: path.to_string(),
                permissions,
            })
            .is_ok()
    }

    /// Asks for the attributes of one entry.
    pub fn stat(&self, path: &str) -> bool {
        self.requests
            .send(SftpRequest::Stat {
                path: path.to_string(),
            })
            .is_ok()
    }

    /// Asks for the folders of `parent`, for `Tab` in a path box. The pane's
    /// own listing is not touched.
    pub fn complete(&self, parent: &str) -> bool {
        self.requests
            .send(SftpRequest::Complete {
                parent: parent.to_string(),
            })
            .is_ok()
    }

    /// Takes **every** answer that has arrived.
    ///
    /// The window drains the channel each frame, so a listing that arrived
    /// while the window was drawing is applied to the next frame — and the
    /// drain is **not** a wait: a frame must never block on a network.
    pub fn drain_moves(&mut self) -> Vec<Vec<emuterra_core::sftp::MoveLeft>> {
        self.moves.try_iter().collect()
    }

    /// Takes every answer that has arrived.
    pub fn drain(&mut self) -> Vec<SftpEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            events.push(event);
        }
        events
    }

    /// Stops the worker without waiting on a possibly unanswered request.
    ///
    /// The remote-side cancellation handle is signalled first, then the
    /// request channel is dropped. The SFTP client wakes in-flight requests
    /// even when its configured deadlines are disabled.
    pub fn stop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel();
        }
        self.requests = channel().0;
        // Dropping the handle detaches the thread. Network shutdown has its
        // own cancellation signal; the event loop must never join it.
        drop(self.thread.take());
    }
}

impl Drop for SftpWorker {
    fn drop(&mut self) {
        self.stop();
    }
}

// ── The sync worker ──────────────────────────────────────

/// What the window asks the **sync worker** for.
///
/// ## Why these are the questions
///
/// They are the three the **server** answers: what differs between the two
/// folders, what the plan does when it runs, and what one pair of files says
/// when they are compared as text. Each of them is a **network round trip**
/// (or several), and each of them is asked on the worker's thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncRequest {
    /// Compare the two folders and answer with the plan.
    Compare {
        /// The **source** — the truth.
        source: Folder,
        /// The **destination** — what is made to match.
        destination: Folder,
        /// Compare the content, and not only the size and the time.
        checksum: bool,
        /// Whether the removals are in the plan.
        delete: bool,
    },
    /// Carry the plan out.
    Run {
        /// The **source** — the truth.
        source: Folder,
        /// The **destination** — what is made to match.
        destination: Folder,
        /// What the run may do.
        options: SyncOptions,
    },
    /// Compare one pair of files as text.
    Text {
        /// The left-hand side — a folder of this machine or of the server.
        left: Folder,
        /// The right-hand side.
        right: Folder,
        /// The name of the file **inside** both folders.
        name: Vec<u8>,
        /// The bound of the comparison.
        settings: DiffSettings,
    },
}

/// What the **sync worker** answered.
#[derive(Debug)]
pub enum SyncEvent {
    /// The **plan** — the comparison, and nothing written.
    Compared {
        /// The plan the comparison found.
        plan: SyncPlan,
    },
    /// The run **finished**.
    Ran {
        /// What the run did.
        report: SyncReport,
    },
    /// The **text diff** of the pair.
    Text {
        /// The diff — or the refusal that replaced it.
        outcome: DiffOutcome,
        /// The left-hand side, as a person reads it.
        left: String,
        /// The right-hand side, as a person reads it.
        right: String,
    },
    /// The work did not happen.
    Failed {
        /// **Why** — the named fault and not a sentence of the worker's own.
        reason: String,
    },
}

/// The **sync worker**: the comparison, the run and the text diff of a pair
/// whose one side is on the server.
///
/// ## Why it is a worker and not a call
///
/// Because the work is **the network's**: the comparison walks two trees and
/// the run moves bytes, and a frame that waits for either of them is a frozen
/// window. The worker owns the **runner** — the engine, the chunking, the
/// verification and the atomic replace that `emt put` uses — and the
/// window asks it questions and reads the answers on the next frame.
///
/// ## Where the connection comes from
///
/// The **session's own connection**: the worker opens one channel on it, and
/// the bytes ride the same runner the command line's `emt sync` rides.
pub struct SyncWorker {
    /// The requests, towards the thread.
    requests: Sender<SyncRequest>,
    /// The answers, back from the thread.
    events: Receiver<SyncEvent>,
    /// The thread itself, so that it can be **joined** when the window is
    /// dropped.
    thread: Option<std::thread::JoinHandle<()>>,
}

impl std::fmt::Debug for SyncWorker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncWorker").finish_non_exhaustive()
    }
}

impl SyncWorker {
    /// Starts the worker over the **session's own connection**.
    ///
    /// The channel is opened **on the worker's thread**: opening a channel
    /// waits for the driver, and the event loop must never wait for a driver.
    pub fn start(
        channels: std::sync::Arc<emuterra_sshcore::sync_session::SessionChannels>,
        subsystem: bool,
        settings: emuterra_session::Settings,
        algo: ChecksumAlgo,
    ) -> SyncWorker {
        let (requests, to_worker) = channel::<SyncRequest>();
        let (from_worker, events) = channel::<SyncEvent>();
        let thread = std::thread::Builder::new()
            .name("emuterra-sync".to_string())
            .spawn(move || {
                let stream: SftpStream =
                    match emuterra_core::sftp::open_sftp_stream_over(&channels, subsystem) {
                        Ok(stream) => Box::new(stream),
                        Err(error) => {
                            let _ = from_worker.send(SyncEvent::Failed {
                                reason: error.to_string(),
                            });
                            return;
                        }
                    };
                drive(stream, settings, algo, to_worker, from_worker);
            })
            .ok();
        SyncWorker {
            requests,
            events,
            thread,
        }
    }

    /// Starts the worker over a **channel the caller has**.
    ///
    /// The door a test walks through: the in-process SFTP server over an
    /// in-memory channel is a stream like any other, and the worker must not
    /// know whether the channel came from a server or from a fixture.
    pub fn start_over(
        stream: SftpStream,
        settings: emuterra_session::Settings,
        algo: ChecksumAlgo,
    ) -> SyncWorker {
        let (requests, to_worker) = channel::<SyncRequest>();
        let (from_worker, events) = channel::<SyncEvent>();
        let thread = std::thread::Builder::new()
            .name("emuterra-sync".to_string())
            .spawn(move || drive(stream, settings, algo, to_worker, from_worker))
            .ok();
        SyncWorker {
            requests,
            events,
            thread,
        }
    }

    /// Asks the worker a question.
    ///
    /// The call **does not block**: the channel is unbounded and the worker
    /// does the waiting.
    ///
    /// `false` when the worker is gone — the thread died, or the window
    /// dropped it — and the caller says so instead of waiting for an answer
    /// that will never come.
    pub fn send(&self, request: SyncRequest) -> bool {
        self.requests.send(request).is_ok()
    }

    /// Takes **every** answer that has arrived.
    ///
    /// The window drains the channel each frame, so an answer that arrived
    /// while the window was drawing is applied to the next frame — and the
    /// drain is **not** a wait: a frame must never block on a network.
    pub fn drain(&mut self) -> Vec<SyncEvent> {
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

impl Drop for SyncWorker {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The worker's loop — the questions, one at a time.
fn drive(
    stream: SftpStream,
    settings: emuterra_session::Settings,
    algo: ChecksumAlgo,
    to_worker: Receiver<SyncRequest>,
    from_worker: Sender<SyncEvent>,
) {
    let runner = match TransferRunner::new(&settings, stream) {
        Ok(runner) => runner,
        Err(error) => {
            let _ = from_worker.send(SyncEvent::Failed {
                reason: error.to_string(),
            });
            return;
        }
    };
    let mut remote = RemoteSync::new(runner, algo);
    while let Ok(request) = to_worker.recv() {
        let event = match request {
            SyncRequest::Compare {
                source,
                destination,
                checksum,
                delete,
            } => match remote.compare_plan(&source, &destination, checksum, delete) {
                Ok(plan) => SyncEvent::Compared { plan },
                Err(error) => SyncEvent::Failed {
                    reason: error.to_string(),
                },
            },
            SyncRequest::Run {
                source,
                destination,
                options,
            } => match remote.run(&source, &destination, &options) {
                Ok(report) => SyncEvent::Ran { report },
                Err(error) => SyncEvent::Failed {
                    reason: error.to_string(),
                },
            },
            SyncRequest::Text {
                left,
                right,
                name,
                settings: diff_settings,
            } => match read_pair(&remote, &left, &right, &name, diff_settings.max_text_bytes) {
                // The outcome is forwarded **as it is**, on purpose: `DiffOutcome::TooDifferent`
                // and `DiffOutcome::TooLarge` are **answers**, not faults, and the window's
                // `diff_panel` turns each into the sentence the person reads. A refusal here
                // must stay an answer: turning it into `SyncEvent::Failed` would lose the cap
                // and the sizes it carries.
                Ok((left_bytes, right_bytes)) => SyncEvent::Text {
                    outcome: textdiff::diff_bytes(&left_bytes, &right_bytes, &diff_settings),
                    left: left.display(),
                    right: right.display(),
                },
                Err(reason) => SyncEvent::Failed { reason },
            },
        };
        if from_worker.send(event).is_err() {
            break;
        }
    }
}

/// The bytes of the two files of a pair — and **not more than the limit**.
///
/// The bound is applied **while the files are read**: a file that is above it
/// is refused **without being read**, and the refusal is the one the
/// comparison itself would have given — the same sentence the window's local
/// diff gives.
fn read_pair(
    remote: &RemoteSync,
    left: &Folder,
    right: &Folder,
    name: &[u8],
    limit: u64,
) -> Result<(Vec<u8>, Vec<u8>), String> {
    let left_bytes = read_one(remote, left, name, limit)?;
    let right_bytes = read_one(remote, right, name, limit)?;
    Ok((left_bytes, right_bytes))
}

/// The bytes of one file of a pair.
fn read_one(
    remote: &RemoteSync,
    folder: &Folder,
    name: &[u8],
    limit: u64,
) -> Result<Vec<u8>, String> {
    match remote.read(folder, name, limit) {
        Ok(bytes) => Ok(bytes),
        Err(SyncError::TooLarge { size, limit }) => Err(textdiff::too_large_note(size, limit)),
        Err(error) => Err(error.to_string()),
    }
}
