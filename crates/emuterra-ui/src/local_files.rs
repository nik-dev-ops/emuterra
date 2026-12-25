//! The **local file operations that can take long**, on a thread of their own
//! (CODE-A-9).
//!
//! A move across devices copies every file of the folder and then removes the
//! source (`emuterra_fsutil::move_path`); on a network share even one
//! `rename` or one folder listing can wait for the server. Done on the
//! event-loop thread, the window stops drawing and answering until it ends.
//!
//! The shape is the one of [`crate::sftp_worker`]: the window **asks** (a
//! request into a channel) and **drains the answers every frame**
//! (`TerminalApp::drain_local_files`). The file system itself is a seam, the
//! [`LocalFs`] trait, so a test can make an operation slow and watch the
//! window stay free.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use crate::file_pane::Entry;

/// The file-system operations the worker runs.
///
/// A fake overrides only the operation it holds; the rest keep the real file
/// system's behaviour, so a test that slows a listing does not have to write
/// a move of its own.
pub trait LocalFs: Send + Sync {
    /// Moves `from` to `to`, across devices too.
    fn move_path(&self, from: &Path, to: &Path) -> io::Result<()> {
        emuterra_fsutil::move_path::move_path(from, to)
    }

    /// Whether `path` is there, without following a symlink — the check a
    /// local rename makes before it replaces what the person did not see.
    fn symlink_metadata(&self, path: &Path) -> io::Result<()> {
        std::fs::symlink_metadata(path).map(|_| ())
    }

    /// Renames `from` to `to` on this machine.
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        std::fs::rename(from, to)
    }

    /// Reads the entries of a local folder.
    fn list(&self, path: &Path) -> io::Result<Vec<Entry>> {
        crate::transfer_queue::local_listing(path)
    }
}

/// The real file system.
#[derive(Debug, Default, Clone, Copy)]
pub struct RealFs;

impl LocalFs for RealFs {
    fn move_path(&self, from: &Path, to: &Path) -> io::Result<()> {
        emuterra_fsutil::move_path::move_path(from, to)
    }
}

/// What the window asks of the worker.
enum Request {
    Move {
        from: PathBuf,
        to: PathBuf,
    },
    Rename {
        from: PathBuf,
        to: PathBuf,
        name: String,
    },
    List {
        request: u64,
        path: PathBuf,
    },
}

/// Why a local rename did not happen.
#[derive(Debug)]
pub enum RenameFault {
    /// The destination is already there: the listing was stale, and this
    /// machine's `rename` would have replaced it.
    AlreadyExists,
    /// Anything else, as the system's own words.
    Failed(String),
}

/// What the worker answers.
#[derive(Debug)]
pub enum LocalEvent {
    /// A move ended: `to` is where it went, and `result` is the fault's text
    /// when it failed.
    Moved {
        /// The destination the move named.
        to: String,
        /// `Ok` or the fault's text.
        result: Result<(), String>,
    },
    /// A rename ended: `to` is the destination and `result` says whether it
    /// happened, the target was already there, or why it failed.
    Renamed {
        /// The folder the entry was in, for reopening the panel.
        directory: String,
        /// The name the entry had before the rename.
        current: String,
        /// The destination the rename named.
        to: String,
        /// The new name, for the refusal's sentence.
        name: String,
        /// `Ok`, the target being there, or the fault's text.
        result: Result<(), RenameFault>,
    },
    /// A listing ended: `request` is the id the window gave the ask, so an
    /// answer for a folder the person already left can be dropped.
    Listed {
        /// The request id the window was given when it asked.
        request: u64,
        /// The folder that was read.
        path: PathBuf,
        /// The entries, or the reason the folder could not be read.
        result: Result<Vec<Entry>, String>,
    },
}

/// The worker: one thread, answers in order.
pub struct LocalFilesWorker {
    requests: Sender<Request>,
    events: Receiver<LocalEvent>,
}

impl LocalFilesWorker {
    /// Starts the thread over `fs`.
    pub fn start(fs: Arc<dyn LocalFs>) -> LocalFilesWorker {
        let (requests, request_rx) = channel::<Request>();
        let (event_tx, events) = channel::<LocalEvent>();
        std::thread::spawn(move || {
            // The loop ends when the window (the sender) is gone.
            while let Ok(request) = request_rx.recv() {
                match request {
                    Request::Move { from, to } => {
                        let result = fs.move_path(&from, &to).map_err(|e| e.to_string());
                        let to = to.to_string_lossy().into_owned();
                        if event_tx.send(LocalEvent::Moved { to, result }).is_err() {
                            break;
                        }
                    }
                    Request::Rename { from, to, name } => {
                        let result = if fs.symlink_metadata(&to).is_ok() {
                            Err(RenameFault::AlreadyExists)
                        } else {
                            fs.rename(&from, &to)
                                .map_err(|e| RenameFault::Failed(e.to_string()))
                        };
                        let directory = from
                            .parent()
                            .map(|parent| parent.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let current = from
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let to = to.to_string_lossy().into_owned();
                        if event_tx
                            .send(LocalEvent::Renamed {
                                directory,
                                current,
                                to,
                                name,
                                result,
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Request::List { request, path } => {
                        let result = fs.list(&path).map_err(|e| e.to_string());
                        if event_tx
                            .send(LocalEvent::Listed {
                                request,
                                path,
                                result,
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            }
        });
        LocalFilesWorker { requests, events }
    }

    /// Asks for a move; `false` when the worker is gone.
    pub fn move_path(&self, from: PathBuf, to: PathBuf) -> bool {
        self.requests.send(Request::Move { from, to }).is_ok()
    }

    /// Asks for a rename; `false` when the worker is gone.
    pub fn rename(&self, from: PathBuf, to: PathBuf, name: String) -> bool {
        self.requests
            .send(Request::Rename { from, to, name })
            .is_ok()
    }

    /// Asks for a listing under `request`; `false` when the worker is gone.
    pub fn list(&self, request: u64, path: PathBuf) -> bool {
        self.requests.send(Request::List { request, path }).is_ok()
    }

    /// The next answer, if one is ready.
    pub fn drain(&self) -> Option<LocalEvent> {
        self.events.try_recv().ok()
    }
}

/// What the window keeps: the file-system seam and the worker, started on the
/// first request.
pub struct LocalFiles {
    fs: Arc<dyn LocalFs>,
    worker: Option<LocalFilesWorker>,
    next_listing: u64,
}

impl Default for LocalFiles {
    fn default() -> Self {
        LocalFiles {
            fs: Arc::new(RealFs),
            worker: None,
            next_listing: 0,
        }
    }
}

impl LocalFiles {
    /// Uses `fs` from now on (a test's slow one); the worker is started anew.
    pub fn set_fs(&mut self, fs: Arc<dyn LocalFs>) {
        self.fs = fs;
        self.worker = None;
    }

    /// Asks the worker (starting it when needed) for a move.
    pub fn move_path(&mut self, from: PathBuf, to: PathBuf) -> bool {
        let fs = Arc::clone(&self.fs);
        self.worker
            .get_or_insert_with(|| LocalFilesWorker::start(fs))
            .move_path(from, to)
    }

    /// Asks the worker (starting it when needed) for a rename.
    pub fn rename(&mut self, from: PathBuf, to: PathBuf, name: String) -> bool {
        let fs = Arc::clone(&self.fs);
        self.worker
            .get_or_insert_with(|| LocalFilesWorker::start(fs))
            .rename(from, to, name)
    }

    /// Asks the worker (starting it when needed) for a listing, and hands
    /// back the request id the answer will carry.
    pub fn list(&mut self, path: PathBuf) -> Option<u64> {
        self.next_listing = self.next_listing.wrapping_add(1).max(1);
        let request = self.next_listing;
        let fs = Arc::clone(&self.fs);
        self.worker
            .get_or_insert_with(|| LocalFilesWorker::start(fs))
            .list(request, path)
            .then_some(request)
    }

    /// The next answer, if one is ready.
    pub fn drain(&self) -> Option<LocalEvent> {
        self.worker.as_ref().and_then(LocalFilesWorker::drain)
    }
}
