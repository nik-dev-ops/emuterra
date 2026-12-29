//! The **drop worker** — the thread that uploads a dropped file.
//!
//! ## Why a thread
//!
//! Because the upload is the **network's**: the bytes go to the server, and a
//! frame that waits for them is a frozen window. The worker owns the
//! **runner** — the transfer engine, with its journal and its verification —
//! and the window asks it questions and reads the answers on the next frame.
//!
//! ## The **queue**, and not a batch
//!
//! The upload goes through the engine's **own** queue: the request is
//! enqueued, the engine's tasks are driven one round at a time, and the rows
//! the window shows are a **projection** of the engine's own tasks
//! (`crate::transfer_queue::rows_from_views`). A window that kept a second
//! copy of "how far along is this file" would have two answers to one
//! question.
//!
//! ## **No byte** reaches the shell
//!
//! The worker talks to the server over the **SFTP channel** and to nothing
//! else: it never writes to the session's pty, and the name of a dropped file
//! is never put into a command line (see [`crate::drop_upload`]).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_core::transfer::TransferRunner;
use emuterra_session::Settings;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::transfer_queue::QueueRow;

/// What the window asks the worker to upload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropUpload {
    /// The file on this machine.
    pub local: PathBuf,
    /// The path on the server — the directory and the sanitised name.
    pub remote: String,
    /// The name the queue's row shows.
    pub name: String,
    /// The size of the file, in bytes.
    pub size: u64,
    /// The modification time of the file, in seconds since the epoch.
    pub mtime: u64,
}

/// What the worker answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropEvent {
    /// The bytes are moving.
    Progress {
        /// How many bytes are there.
        done: u64,
        /// How many bytes there are.
        total: u64,
    },
    /// The engine's own rows — the queue's rows.
    Rows(Vec<QueueRow>),
    /// The file is on the server.
    Finished {
        /// The path on the server.
        remote: String,
    },
    /// It did not work, and this is why.
    Failed {
        /// The reason — the server's or the engine's own words.
        reason: String,
    },
    /// Something the person should know that is **not** a failure of the
    /// upload — a lane that could not be opened, said the same way the
    /// command line's transfer front end says it.
    Note {
        /// The sentence.
        text: String,
    },
}

/// The worker: the handle the window holds.
pub struct DropWorker {
    /// The requests, towards the thread.
    requests: Sender<DropUpload>,
    /// The answers, back from the thread.
    events: Receiver<DropEvent>,
    /// The thread itself, so that it can be **joined**.
    thread: Option<std::thread::JoinHandle<()>>,
    /// Set by [`DropWorker::stop`]: the worker cancels its queue and ends.
    stopping: Arc<AtomicBool>,
}

impl std::fmt::Debug for DropWorker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DropWorker").finish_non_exhaustive()
    }
}

impl DropWorker {
    /// Starts the worker over the **session's own connection**.
    ///
    /// The SFTP channel is opened **on the worker's thread**: opening a
    /// channel waits for the driver, and the event loop must never wait for a
    /// driver.
    pub fn start(
        channels: std::sync::Arc<emuterra_sshcore::sync_session::SessionChannels>,
        subsystem: bool,
        settings: Settings,
        session: String,
        target: String,
    ) -> DropWorker {
        // The **lanes**: one channel per file that may be in flight, all of
        // them on the session's own connection.
        let count = emuterra_core::transfer::channel_count(&settings);
        Self::spawn(settings, session, target, move || {
            let mut streams = Vec::with_capacity(count);
            for _ in 0..count {
                match emuterra_core::sftp::open_sftp_stream_over(&channels, subsystem) {
                    Ok(stream) => streams.push(stream),
                    Err(error) => {
                        if streams.is_empty() {
                            return Err(error.to_string());
                        }
                        break;
                    }
                }
            }
            Ok(streams)
        })
    }

    /// Starts the worker over the session's connection with the **sudo** way:
    /// one channel that runs the SFTP server under `sudo` (the host's *Use
    /// sudo* is on), opened on the worker's thread like the plain lanes.
    ///
    /// The password is asked through `sudo.asker`, sent once, never logged and
    /// kept only when the person ticked *Remember*. A root channel is not
    /// multiplied, so there are no extra lanes.
    pub fn start_with_sudo(
        channels: std::sync::Arc<emuterra_sshcore::sync_session::SessionChannels>,
        settings: Settings,
        session: String,
        target: String,
        sudo: crate::queue_worker::SudoOpen,
    ) -> DropWorker {
        let open_settings = settings.clone();
        Self::spawn(settings, session, target, move || {
            crate::queue_worker::open_sudo_streams(&channels, &open_settings, &sudo)
        })
    }

    /// Starts the worker over a stream the caller has.
    ///
    /// The **test's** door: the in-process SFTP server of `emuterra-sshfs`
    /// speaks over an in-memory channel, and the worker over that channel is
    /// the product's worker — no host and no network.
    pub fn start_over<S>(
        stream: S,
        settings: Settings,
        session: String,
        target: String,
    ) -> DropWorker
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        Self::spawn(settings, session, target, move || Ok(vec![stream]))
    }

    /// Starts the worker over **several** streams the caller has — the first
    /// is the runner's own channel, the rest are the lanes.
    ///
    /// The **test's** door, like [`Self::start_over`]: a lane whose channel
    /// has no server on the other end is a lane that cannot be opened, and
    /// the worker has to say so.
    pub fn start_over_lanes<S>(
        streams: Vec<S>,
        settings: Settings,
        session: String,
        target: String,
    ) -> DropWorker
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        Self::spawn(settings, session, target, move || Ok(streams))
    }

    /// Starts the thread and hands back the handle.
    fn spawn<S, F>(settings: Settings, session: String, target: String, open: F) -> DropWorker
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
        F: FnOnce() -> Result<Vec<S>, String> + Send + 'static,
    {
        let (requests, to_worker) = channel::<DropUpload>();
        let (from_worker, events) = channel::<DropEvent>();
        let stopping = Arc::new(AtomicBool::new(false));
        let worker_stopping = Arc::clone(&stopping);
        let thread = std::thread::Builder::new()
            .name("emuterra-drop".to_string())
            .spawn(move || {
                let streams = match open() {
                    Ok(streams) => streams,
                    Err(reason) => {
                        let _ = from_worker.send(DropEvent::Failed { reason });
                        return;
                    }
                };
                drive(
                    streams,
                    settings,
                    session,
                    target,
                    to_worker,
                    from_worker,
                    &worker_stopping,
                );
            })
            .ok();
        DropWorker {
            requests,
            events,
            thread,
            stopping,
        }
    }

    /// Asks the worker a question.
    ///
    /// The call **does not block**: the channel is unbounded and the worker
    /// does the waiting.
    pub fn send(&self, upload: DropUpload) -> bool {
        self.requests.send(upload).is_ok()
    }

    /// Takes **every** answer that has arrived.
    ///
    /// The drain is **not** a wait: a frame must never block on a network.
    pub fn drain(&mut self) -> Vec<DropEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            events.push(event);
        }
        events
    }

    /// Stops the worker **without waiting** for it.
    ///
    /// The queue is cancelled and the thread ends on its own; the caller is
    /// the UI thread and must never wait for a network.
    pub fn stop(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
        self.requests = channel().0;
        // The handle is dropped: the thread is detached.
        self.thread.take();
    }
}

impl Drop for DropWorker {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The worker's loop.
fn drive<S>(
    streams: Vec<S>,
    settings: Settings,
    session: String,
    target: String,
    to_worker: Receiver<DropUpload>,
    from_worker: Sender<DropEvent>,
    stopping: &AtomicBool,
) where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let journal = crate::queue_worker::configured_journal(&settings);
    let mut streams = streams.into_iter();
    let Some(first) = streams.next() else {
        let _ = from_worker.send(DropEvent::Failed {
            reason: "the SFTP channel could not be opened".to_string(),
        });
        return;
    };
    let mut runner = match TransferRunner::new(&settings, first) {
        Ok(runner) => runner,
        Err(error) => {
            let _ = from_worker.send(DropEvent::Failed {
                reason: error.to_string(),
            });
            return;
        }
    };
    // The **lanes**: the other channels, one thread each. A lane that could
    // not be opened is **said out loud** — the same sentence the command
    // line's transfer front end uses — and the upload goes on with the lanes
    // that opened.
    for stream in streams {
        if let Err(error) = runner.add_lane(stream) {
            let _ = from_worker.send(DropEvent::Note {
                text: format!("the lane could not be opened: {error}"),
            });
            break;
        }
    }
    let mut runner = match &journal {
        Some(journal) => runner.with_journal(journal),
        None => runner,
    };
    // The **progress**: the bytes that move, as they move.
    let progress_sender = from_worker.clone();
    runner.set_progress(Box::new(move |event| match event {
        emuterra_core::transfer::Progress::Started { total, .. } => {
            let _ = progress_sender.send(DropEvent::Progress { done: 0, total });
        }
        emuterra_core::transfer::Progress::Advanced { done, total, .. } => {
            let _ = progress_sender.send(DropEvent::Progress { done, total });
        }
        emuterra_core::transfer::Progress::Finished { .. } => {}
    }));

    loop {
        if stopping.load(Ordering::SeqCst) {
            return;
        }
        let upload = match to_worker.recv_timeout(Duration::from_millis(50)) {
            Ok(upload) => upload,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let request = emuterra_core::transfer::upload_request(
            &session,
            &target,
            upload.local.clone(),
            &upload.remote,
            upload.size,
            upload.mtime,
            &settings,
        );
        let ids = runner.enqueue(&request);
        let mut outcome;
        // The **queue** is driven one round at a time, and the rows the window
        // shows are the engine's own.
        loop {
            if stopping.load(Ordering::SeqCst) {
                runner.cancel_all_tasks();
                return;
            }
            let busy = runner.step(Instant::now());
            let views: Vec<emuterra_transfer::engine::TaskView> = runner
                .snapshot()
                .into_iter()
                .filter(|view| ids.contains(&view.id))
                .collect();
            outcome = outcome_of(views.iter().map(|view| &view.state));
            let rows: Vec<QueueRow> = crate::transfer_queue::rows_from_views(&views);
            let _ = from_worker.send(DropEvent::Rows(rows));
            if !busy {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        match outcome {
            Outcome::Finished => {
                let _ = from_worker.send(DropEvent::Finished {
                    remote: upload.remote.clone(),
                });
            }
            Outcome::Failed(reason) => {
                let _ = from_worker.send(DropEvent::Failed { reason });
            }
        }
    }
}

/// How one upload ended.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    /// Every task is done.
    Finished,
    /// Something stopped it, and this is why.
    Failed(String),
}

/// The **truth** about an upload from its tasks' states: only `Done` is
/// finished; failed, paused and cancelled uploads are never reported as
/// finished.
fn outcome_of<'a>(
    states: impl Iterator<Item = &'a emuterra_transfer::engine::FileState>,
) -> Outcome {
    use emuterra_transfer::engine::FileState;
    let mut result = Outcome::Finished;
    for state in states {
        match state {
            FileState::Done { .. } => {}
            FileState::Failed { last_error, .. } => return Outcome::Failed(last_error.to_string()),
            FileState::Paused { reason, .. } => {
                result = Outcome::Failed(format!("the upload is paused: {reason}"));
            }
            FileState::Cancelled => {
                if result == Outcome::Finished {
                    result = Outcome::Failed("the upload was cancelled".to_string());
                }
            }
            _ => {
                if result == Outcome::Finished {
                    result = Outcome::Failed("the upload did not finish".to_string());
                }
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use emuterra_transfer::engine::FileState;

    #[test]
    fn only_done_tasks_are_finished() {
        let done = FileState::Done {
            elapsed: Duration::ZERO,
            bytes: 1,
        };
        assert_eq!(outcome_of([&done].into_iter()), Outcome::Finished);
    }

    #[test]
    fn paused_and_cancelled_uploads_are_not_finished() {
        let paused = FileState::Paused {
            done: 0,
            reason: "by the person".to_string(),
        };
        assert!(matches!(
            outcome_of([&paused].into_iter()),
            Outcome::Failed(_)
        ));
        assert!(matches!(
            outcome_of([&FileState::Cancelled].into_iter()),
            Outcome::Failed(_)
        ));
    }

    /// A worker whose server never answers must not block `stop`.
    #[test]
    fn stop_returns_promptly_while_the_server_is_silent() {
        let (client, _silent_server) = tokio::io::duplex(1024);
        let mut worker = DropWorker::start_over(
            client,
            Settings::default(),
            "s".to_string(),
            "s".to_string(),
        );
        let (done, wait) = channel();
        std::thread::spawn(move || {
            worker.stop();
            let _ = done.send(());
        });
        assert!(
            wait.recv_timeout(Duration::from_secs(3)).is_ok(),
            "stop blocked on the worker"
        );
    }
}
