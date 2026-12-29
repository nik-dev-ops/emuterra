//! The **queue worker** — the thread that moves the Files tab's queued bytes.
//!
//! ## Why a thread
//!
//! Because the transfer is the **network's**: the runner blocks while the SFTP backend
//! moves the bytes, and a frame that waited for them would be a frozen window. The worker
//! owns the runner — the engine, the journal and the verification — and the window asks
//! it questions and reads the answers on the next frame.
//!
//! ## The engine's queue, and not a batch
//!
//! The plan is **enqueued** and the engine is driven **one action at a time**: a row can
//! be paused, resumed or cancelled while the others are moving, and the rows the window
//! draws are a **projection** of the engine's own tasks
//! ([`crate::transfer_queue::rows_from_views`]). A window that kept a second copy of "how
//! far along is this file" would have two answers to one question.
//!
//! ## One engine per host, one budget for the window
//!
//! The window keeps **one queue worker per session**: the Files tab's plan for host A and
//! a dropped file for host B are two engines' work, and queueing B does not stop A — each
//! worker rides its own session's channels and dies with that session alone. Two things
//! make the two engines one queue:
//!
//! * **globally unique ids.** Each worker owns a slice of the queue-id
//!   space ([`WORKER_ID_SPAN`] per worker, [`ID_SLOTS`] slices below
//!   `PLANNED_ID_BASE`); its rows carry `base + engine id` and a request
//!   aimed at a number outside the slice is dropped rather than handed to
//!   a stranger's task.
//! * **one shared account.** The ceiling of files in flight
//!   (`transfer.global_max_files`) and the ceiling of buffered bytes
//!   (`transfer.max_memory_mb`) are the *window's*, not each engine's:
//!   every worker draws from the same [`QueueShared`], so the hosts
//!   between them never move more than the person allowed. A file the
//!   budget refuses stays **queued**, never cancelled.
//!
//! The journal is written the same way: each engine's snapshot replaces
//! the tasks that carry *its* host's target and keeps the others, so two
//! hosts never erase one another's record. [`DropWorker`](crate::drop_worker::DropWorker)
//! is the **shape** this module follows and the proof of a drop's upload;
//! the window sends a drop to the active session's worker as a one-file
//! plan.
//!
//! ## A failure is a row's sentence
//!
//! A refused channel, a source that is not there, a verification that did not
//! match: the engine's task stops, its `last_error` is the row's note, and the
//! window draws it. Nothing panics and nothing is swallowed.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering as AtomicOrdering};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use emuterra_core::transfer::{
    queued_request, Direction, QueuedTransfer, TransferRunner, TransferStops,
};
use emuterra_session::Settings;
use emuterra_transfer::budget::{Budget, FlightBudget};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::transfer_queue::{PlannedTransfer, QueueRow, TaskId};

/// The engine ids one worker may hand out between its own id bases.
///
/// The engine numbers its tasks from **one**; with one worker per host two
/// engines would hand the window the same row twice. So the window gives
/// every worker an **id base**, and the rows it publishes carry `base +
/// engine id`. The base steps by this span, and the span is the number of
/// tasks one worker may name: sixteen million files per host is more than a
/// window will queue in a day, and the highest global id stays below
/// `PLANNED_ID_BASE`, which is the row space the window keeps for **its
/// own** planned rows.
pub const WORKER_ID_SPAN: u64 = 1 << 24;

/// How many id bases one window hands out before the first is reused.
///
/// `WORKER_ID_SPAN * ID_SLOTS` is `PLANNED_ID_BASE`: the bases fill the
/// engine's half of the queue-id space and no further. A window that
/// starts its four-thousand-and-ninth host worker reuses a base whose
/// rows it has long since forgotten.
pub const ID_SLOTS: u64 = 256;

/// One host's queue worker, with the facts the window needs to route to it.
pub struct HostQueueWorker {
    /// The pane whose authenticated session this worker's channels ride.
    /// Closing that pane stops this worker and no other.
    pub owner: crate::pane_tree::PaneId,
    /// The worker's half of the queue-id space: `slot * WORKER_ID_SPAN`.
    pub id_base: u64,
    /// The alias the rows carry — the pane's tab title, the name the
    /// person reads beside the progress.
    pub alias: String,
    /// The **planned** rows this worker was given: the rows the engine
    /// has not answered to yet, so a worker that dies with a channel it
    /// could not open fails *its* host's waiting rows and no other
    /// host's.
    pub planned: Vec<u64>,
    /// The worker itself.
    pub worker: QueueWorker,
    /// Whether this worker's channel runs the SFTP server through `sudo`
    /// (the host's *Use sudo* was on when it started).
    pub sudo: bool,
}

/// One byte stream that speaks SFTP to a server: what a queue worker's engine
/// drives. A real session gives `ChannelStream`s; a test gives the two halves
/// of a `tokio::io::duplex` whose other end is an in-process SFTP server.
pub trait QueueStream: AsyncRead + AsyncWrite + Unpin + Send + 'static {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send + 'static> QueueStream for T {}

/// **The seam for a Files pane without SSH.** Opens the streams of one queue
/// worker; the argument says whether the worker rides the **sudo** channel.
/// `TerminalApp::with_queue_stream_opener` installs one; the window then asks
/// it instead of the session's own channels. Production never installs one.
pub type QueueStreamOpener =
    Arc<dyn Fn(bool) -> Result<Vec<Box<dyn QueueStream>>, String> + Send + Sync>;

/// What the window does when a host's *Use sudo* switch no longer matches the
/// channel its running queue worker rides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelSwitch {
    /// The worker already rides the channel the switch asks for.
    Keep,
    /// The queue is busy: the worker keeps its channel, the next transfer gets the
    /// new one, and the window says so (`sudo_switch_note`).
    Wait,
    /// The queue is idle: the worker is replaced by one of the right kind now.
    Replace,
}

/// Decides the channel switch of a running worker (`running_sudo`) against the
/// host's switch (`want_sudo`); `idle` is true when every queue row is finished.
pub fn channel_switch(running_sudo: bool, want_sudo: bool, idle: bool) -> ChannelSwitch {
    if running_sudo == want_sudo {
        ChannelSwitch::Keep
    } else if idle {
        ChannelSwitch::Replace
    } else {
        ChannelSwitch::Wait
    }
}

/// The sentence of a [`ChannelSwitch::Wait`]: which account the **next** transfer uses.
pub fn sudo_switch_note(want_sudo: bool) -> String {
    if want_sudo {
        emuterra_session::tr!("status.sudo-next-transfer")
    } else {
        emuterra_session::tr!("status.sudo-off-next-transfer")
    }
}

/// What the queue worker needs to open its channel through `sudo`: who the
/// password is for, where *Remember* keeps it and who asks the person.
///
/// The password is asked on the worker's thread through `asker` (the window's
/// secret prompt), sent once and not kept unless the person ticked *Remember*.
pub struct SudoOpen {
    /// Host name, port and account the password is asked and stored for.
    pub identity: (String, u16, String),
    /// Where *Remember* keeps it.
    pub store: Option<Arc<dyn emuterra_secrets::SecretStore>>,
    /// Who asks.
    pub asker: Arc<dyn emuterra_core::sftp_sudo::SudoAsker>,
}

/// Opens the one channel that runs the SFTP server under `sudo` (a root
/// channel is not multiplied): the probe, the password (asked on this thread
/// through `sudo.asker`, sent once, kept only when the person ticked
/// *Remember*) and the stream. The password is in no error text.
pub(crate) fn open_sudo_streams(
    channels: &emuterra_sshcore::sync_session::SessionChannels,
    settings: &Settings,
    sudo: &SudoOpen,
) -> Result<Vec<emuterra_sshcore::ChannelStream>, String> {
    use emuterra_core::sftp_sudo as su;
    let prepared =
        su::prepare(channels, &su::configured_paths(settings)).map_err(|error| error.reason())?;
    let (host, port, user) = &sudo.identity;
    let password = if prepared.needs_password {
        let key = emuterra_secrets::SecretKey::sudo(host, *port, user);
        Some(
            su::password_for(sudo.store.as_deref(), &key, sudo.asker.as_ref(), host, user)
                .ok_or_else(|| su::SudoError::Declined.reason())?,
        )
    } else {
        None
    };
    let stream =
        su::open_stream(channels, &prepared, password.as_ref()).map_err(|error| error.reason())?;
    Ok(vec![stream])
}

/// How long the worker rests between two actions while a **stop** drains.
///
/// The stop cancels the tasks and then drives the engine until its cleanups
/// have run; the rest keeps that thread from spinning. A transfer that is
/// moving does not rest: its own I/O is the wait, and the frame is never asked
/// to wait with it.
const ROUND_REST: Duration = Duration::from_millis(10);

/// What the window asks the worker to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueRequest {
    /// Queue a plan the person made — `F5`, a paste, a dropped file.
    Enqueue(QueuePlan),
    /// Queue a plan that moves: each of its transfers is answered with
    /// [`QueueEvent::Moved`] when all its files have ended.
    EnqueueMove(QueuePlan),
    /// Stop one transfer and keep its bytes.
    Pause(u64),
    /// Start a paused transfer again.
    Resume(u64),
    /// Restore exactly the journal task chosen by the person.
    ResumeJournal(emuterra_transfer::journal::JournalTask),
    /// Remove exactly the chosen journal task and its partial destination.
    CancelJournal(emuterra_transfer::journal::JournalTask),
    /// Stop one transfer for good.
    Cancel(u64),
    /// Move a **waiting** transfer one place up the queue.
    MoveUp(u64),
    /// Move a **waiting** transfer one place down the queue.
    MoveDown(u64),
    /// Drop one **finished** transfer — the dock's *Remove* and *Clear
    /// finished*: out of the engine, out of the published rows and out of the
    /// journal, so it does not come back with the next plan or a restart.
    Forget(u64),
    /// Stop **every** transfer — *Cancel all*'s second press.
    ///
    /// The worker **stays**: its engine's ids keep counting, so the next plan
    /// cannot collide with the rows the cancelled tasks left in the window.
    Stop,
}

/// A plan the window hands over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuePlan {
    /// The **planned** rows the window made for this plan — its own ids.
    ///
    /// The engine names its tasks with its own counter, so the plan's rows are
    /// the window's until the engine has taken them over: [`QueueEvent::Taken`]
    /// is the answer that says which ones it did.
    pub planned: Vec<u64>,
    /// Which way the bytes move.
    pub direction: Direction,
    /// The files and the folders.
    pub transfers: Vec<PlannedTransfer>,
    /// The **merge** rule of the plan: what happens to a file that is
    /// on **both** sides of a **folder** that is copied onto a folder that is
    /// there already.
    ///
    /// A plan carries **one** rule, and the window sends the transfers that
    /// carry different rules in **different** plans.
    pub conflict: emuterra_core::transfer::ConflictRule,
}

/// What the worker answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueEvent {
    /// The engine **took these planned rows over**: the window drops the
    /// plan's row, because the engine's row is the only one that is true.
    Taken(Vec<u64>),
    /// How one planned transfer of a move ended: every file that arrived and
    /// was verified as asked, or why its original has to stay.
    Moved {
        /// The planned row the transfer was queued as.
        planned: u64,
        /// The files, or the reason.
        result: Result<Vec<emuterra_core::transfer::CopiedFile>, String>,
    },
    /// The engine's own rows — its snapshot, filtered to this worker's tasks.
    Rows(Vec<QueueRow>),
    /// Some bytes moved, for the status line.
    Progress {
        /// How many bytes are there.
        done: u64,
        /// How many bytes there are.
        total: u64,
    },
    /// A planned transfer never became a task, and this is why.
    Refused {
        /// The planned row it was.
        planned: u64,
        /// The name the row shows.
        name: String,
        /// The sentence a person can read.
        reason: String,
    },
    /// The worker could not open its channel; every row it was given is
    /// failed with this sentence.
    Failed {
        /// The reason — the server's or the channel's own words.
        reason: String,
    },
    /// The chosen persisted offer has been restored or cancelled.
    JournalActionFinished {
        /// The transfer's durable id.
        id: String,
        /// The resolved host this id belongs to.
        target: String,
    },
    /// Everything the worker was given has finished.
    Idle,
}

/// A published snapshot of the rows: its generation and the rows.
type Snapshot = (u64, Vec<QueueRow>);
const ROW_PROGRESS_EVERY: std::time::Duration = std::time::Duration::from_millis(100);

/// The worker's **latest rows** — one snapshot, and the next one replaces it.
///
/// The window asks the worker "what are the rows?" every frame, and the
/// worker answers with the engine's **latest** snapshot. A snapshot that has
/// not been read yet is **replaced** by the next one: a slow window must not
/// make the worker hold a queue of stale full snapshots, each of them as big
/// as the whole queue.
///
/// The generation is what tells the window that a snapshot is **new**: the
/// window remembers the last one it read and does not take the same snapshot
/// twice.
#[derive(Clone)]
struct LatestRows {
    /// The snapshot and its generation — `None` until the worker publishes
    /// one.
    inner: Arc<Mutex<Option<Snapshot>>>,
    /// The counter of the snapshots.
    generation: Arc<AtomicU64>,
    /// The last published rows and time, used to avoid redundant snapshots
    /// and coalesce progress-only updates.
    last: Arc<Mutex<Option<LastRows>>>,
    /// Progress cadence independent of lifecycle snapshots, which can arrive
    /// more often than the coalescing interval while a transfer is active.
    last_progress: Arc<Mutex<Option<std::time::Instant>>>,
    /// Whether the worker was stopped. Read and set under `last`'s lock.
    stopped: Arc<std::sync::atomic::AtomicBool>,
}

type LastRows = (Vec<QueueRow>, std::time::Instant);

impl LatestRows {
    /// The empty slot.
    fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(None)),
            generation: Arc::new(AtomicU64::new(0)),
            last: Arc::new(Mutex::new(None)),
            last_progress: Arc::new(Mutex::new(None)),
            stopped: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    /// Publishes a snapshot — **replacing** the one before it — and answers
    /// the **generation** it is.
    ///
    /// After [`Self::cancel_unfinished`] a row that has not finished is published as
    /// cancelled, whatever the caller saw. `last` stays locked until the snapshot is in
    /// the slot, so an older one cannot land on top of a newer one.
    fn publish(&self, mut rows: Vec<QueueRow>) -> u64 {
        let now = std::time::Instant::now();
        let mut last = self.last.lock().unwrap_or_else(|error| error.into_inner());
        if self.stopped.load(AtomicOrdering::SeqCst) {
            cancel_rows(&mut rows);
        }
        if let Some((previous, _published_at)) = last.as_ref() {
            preserve_live_progress(previous, &mut rows);
            if previous == &rows
                || (only_done_changed(previous, &rows) && done_regressed(previous, &rows))
            {
                return self.generation.load(AtomicOrdering::SeqCst);
            }
            if only_done_changed(previous, &rows) {
                let mut last_progress = self
                    .last_progress
                    .lock()
                    .unwrap_or_else(|error| error.into_inner());
                if last_progress.is_some_and(|last| now.duration_since(last) < ROW_PROGRESS_EVERY) {
                    return self.generation.load(AtomicOrdering::SeqCst);
                }
                *last_progress = Some(now);
            }
        }
        *last = Some((rows.clone(), now));
        let generation = self.generation.fetch_add(1, AtomicOrdering::SeqCst) + 1;
        let mut slot = self.inner.lock().unwrap_or_else(|error| error.into_inner());
        *slot = Some((generation, rows));
        generation
    }

    /// Updates one row from an in-flight backend callback.
    fn update_progress(&self, id: u64, done: u64) {
        let rows = {
            let last = self.last.lock().unwrap_or_else(|error| error.into_inner());
            let Some((rows, _)) = last.as_ref() else {
                return;
            };
            let mut rows = rows.clone();
            let Some(row) = rows.iter_mut().find(|row| row.id == id) else {
                return;
            };
            if !matches!(
                row.state,
                crate::transfer_queue::QueueState::Queued
                    | crate::transfer_queue::QueueState::Running
                    | crate::transfer_queue::QueueState::Verifying
            ) {
                return;
            }
            let done = done.min(row.total);
            if done <= row.done {
                return;
            }
            row.state = crate::transfer_queue::QueueState::Running;
            row.done = done;
            rows
        };
        self.publish(rows);
    }

    /// Marks every unfinished row of the latest snapshot **cancelled**.
    ///
    /// The worker is stopped without waiting for its thread, so the window
    /// cannot wait for the engine's final snapshot. The stop cancels every
    /// task the engine still holds, and this is that answer in the row model:
    /// done and already-cancelled rows stay as they are, everything else ends
    /// cancelled.
    ///
    /// It holds for every later snapshot too: the thread is still running, and what it
    /// saw before the stop can arrive after it.
    fn cancel_unfinished(&self) {
        let rows = {
            let last = self.last.lock().unwrap_or_else(|error| error.into_inner());
            self.stopped.store(true, AtomicOrdering::SeqCst);
            let Some((rows, _)) = last.as_ref() else {
                return;
            };
            rows.clone()
        };
        self.publish(rows);
    }

    /// Takes the snapshot, when it is **newer** than the last one read.
    ///
    /// `seen` is the generation the caller already has; the snapshot is
    /// taken only when it is a later one. A snapshot that is **not** newer is
    /// left where it is — the caller has it already, and throwing it away
    /// would lose a state nobody has read.
    fn take(&self, seen: &mut u64) -> Option<Vec<QueueRow>> {
        let mut slot = self.inner.lock().unwrap_or_else(|error| error.into_inner());
        let newer = slot
            .as_ref()
            .is_some_and(|(generation, _)| *generation > *seen);
        if !newer {
            return None;
        }
        let taken = slot.take();
        match taken {
            Some((generation, rows)) => {
                *seen = generation;
                Some(rows)
            }
            None => None,
        }
    }
}

/// Ends every row that is not done as **cancelled**.
fn cancel_rows(rows: &mut [QueueRow]) {
    for row in rows {
        if !matches!(
            row.state,
            crate::transfer_queue::QueueState::Done | crate::transfer_queue::QueueState::Cancelled
        ) {
            row.state = crate::transfer_queue::QueueState::Cancelled;
            if let Some(details) = row.details.as_mut() {
                details.eta_seconds = None;
            }
        }
    }
}

/// Preserves acknowledged in-flight bytes when the next engine snapshot
/// arrives before its partial-progress event has been applied to the engine.
fn preserve_live_progress(previous: &[QueueRow], current: &mut [QueueRow]) {
    let previous: HashMap<u64, &QueueRow> = previous.iter().map(|row| (row.id, row)).collect();
    for row in current {
        if let Some(old) = previous.get(&row.id) {
            let old_is_live = matches!(
                old.state,
                crate::transfer_queue::QueueState::Queued
                    | crate::transfer_queue::QueueState::Running
                    | crate::transfer_queue::QueueState::Verifying
            );
            let new_is_live = matches!(
                row.state,
                crate::transfer_queue::QueueState::Queued
                    | crate::transfer_queue::QueueState::Running
                    | crate::transfer_queue::QueueState::Verifying
            );
            if old_is_live && new_is_live && old.total == row.total {
                row.done = row.done.max(old.done);
            }
        }
    }
}

/// Whether the rows differ only in their per-file byte counts.
fn only_done_changed(previous: &[QueueRow], current: &[QueueRow]) -> bool {
    previous.len() == current.len()
        && previous.iter().zip(current).all(|(old, new)| {
            let mut old = old.clone();
            old.done = new.done;
            // Transfer rows carry the same byte count in both fields. Keep
            // the worker's progress-only coalescing aware of the phase
            // counter so these snapshots stay bounded as well.
            if let (Some(old_details), Some(new_details)) =
                (old.details.as_mut(), new.details.as_ref())
            {
                old_details.phase_done = new_details.phase_done;
            }
            old == *new
        })
}

/// Whether a snapshot would move any live row backwards.
fn done_regressed(previous: &[QueueRow], current: &[QueueRow]) -> bool {
    previous
        .iter()
        .zip(current)
        .any(|(old, new)| new.done < old.done)
}

/// The channel of answers, and the **count** of the answers that are waiting.
///
/// The count is the measurement seam of the queue bound: a window that is
/// slow to draw must not leave a **queue** of answers behind, and the number
/// of the waiting answers is what says so.
#[derive(Clone)]
struct Events {
    /// The channel itself.
    sender: Sender<QueueEvent>,
    /// The answers that were sent and not read yet.
    pending: Arc<AtomicUsize>,
}

impl Events {
    /// The channel and its receiver.
    fn new() -> (Events, Receiver<QueueEvent>) {
        let (sender, receiver) = channel::<QueueEvent>();
        (
            Events {
                sender,
                pending: Arc::new(AtomicUsize::new(0)),
            },
            receiver,
        )
    }

    /// Sends an answer — and **counts** it.
    fn send(&self, event: QueueEvent) {
        let _ = self.sender.send(event);
        self.pending.fetch_add(1, AtomicOrdering::SeqCst);
    }

    /// The number of answers that are waiting for the window.
    fn pending(&self) -> usize {
        self.pending.load(AtomicOrdering::SeqCst)
    }
}

/// The **latest progress** — one slot, and the next value replaces it.
///
/// The bytes that move are **coalesced**: a window that is slow to draw
/// does not make the worker hold a queue of a thousand progress answers,
/// and the answer the window finally reads is the **latest** one — the one
/// that says where the bytes are now. The progress is a *reading*, not an
/// *event*: nothing is lost by reading only the newest value, and the queue
/// of stale values was the unbounded part.
#[derive(Clone)]
struct LatestProgress {
    /// The value, when there is one that was not read yet.
    inner: Arc<Mutex<Option<(u64, u64)>>>,
}

impl LatestProgress {
    /// The empty slot.
    fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(None)),
        }
    }

    /// Publishes the progress — **replacing** the one before it.
    fn publish(&self, done: u64, total: u64) {
        let mut slot = self.inner.lock().unwrap_or_else(|error| error.into_inner());
        *slot = Some((done, total));
    }

    /// Takes the progress, when there is one.
    fn take(&self) -> Option<(u64, u64)> {
        let mut slot = self.inner.lock().unwrap_or_else(|error| error.into_inner());
        slot.take()
    }
}

/// The signal that wakes the SFTP client's in-flight requests when the
/// worker is stopped, even when both request deadlines are disabled.
type CancelPending = Arc<dyn Fn() + Send + Sync>;

/// The worker: the handle the window holds.
pub struct QueueWorker {
    /// The requests, towards the thread.
    requests: Sender<QueueRequest>,
    /// The answers, back from the thread — the **reliable** ones: a plan
    /// that was taken over, a plan that was refused, a failure, the end.
    events: Receiver<QueueEvent>,
    /// The channel the answers came through, with the **count** of the ones
    /// that are waiting — the measurement seam of the queue bound.
    events_sender: Events,
    /// The engine's **latest** rows — coalesced, so that a slow window does
    /// not leave a queue of stale snapshots behind.
    rows: LatestRows,
    /// The **latest** progress — coalesced, for the same reason.
    progress: LatestProgress,
    /// The generation of the snapshot the window already has.
    rows_seen: u64,
    /// The thread itself; shutdown drops the handle without joining so an
    /// unanswered request cannot block the event loop.
    thread: Option<std::thread::JoinHandle<()>>,
    /// Cancels the SFTP client's pending requests before shutdown. It is set
    /// on the worker thread once the runner exists.
    cancel: Option<Arc<OnceLock<CancelPending>>>,
    /// SCP mode only: how a request reaches the file that is running (the
    /// worker thread is inside it and cannot read the channel).
    scp_cancel: Option<ScpCancel>,
    /// SFTP mode: stops the chunk a task is moving at the press, before the
    /// worker's thread reads the request.
    stops: TransferStops,
    /// The worker's half of the window's queue-id space: the rows it
    /// publishes carry `id_base + engine id`, and the requests that come
    /// back over those numbers are translated here before the engine is
    /// asked. Zero — what every lone worker and every existing test uses —
    /// is the identity translation.
    id_base: u64,
}

/// The shared things every host's worker of one window draws from.
///
/// The critique's **one shared resource budget**: the files in flight, the
/// bytes of the buffers and the channels of the engines are not each
/// worker's own allowance — they are one account the window opens once
/// and hands to every worker it starts.
#[derive(Clone)]
pub struct QueueShared {
    /// The ceiling of files in flight **across all hosts**.
    pub flight: std::sync::Arc<FlightBudget>,
    /// The ceiling of buffered bytes across all hosts.
    pub memory: Budget,
    /// The ceiling on the bytes **all** the window's transfers move
    /// (`transfer.speed_limit_kib`); the queue's *Speed limit* menu changes
    /// it while they run.
    pub speed: std::sync::Arc<emuterra_transfer::SpeedLimit>,
}

impl QueueShared {
    /// The window's accounts, read out of the schema.
    pub fn from_settings(settings: &Settings) -> QueueShared {
        let flight = std::sync::Arc::new(FlightBudget::new(
            settings.int_or_default("transfer.global_max_files").max(1) as usize,
        ));
        let memory = Budget::new(
            settings.int_or_default("transfer.max_memory_mb").max(1) as u64 * 1024 * 1024,
        );
        let speed = std::sync::Arc::new(emuterra_transfer::SpeedLimit::new(
            u64::try_from(settings.int_or_default("transfer.speed_limit_kib")).unwrap_or(0),
        ));
        QueueShared {
            flight,
            memory,
            speed,
        }
    }
}

/// The thread's own state: the channels it answers on and the facts of the
/// host it serves. `drive` and `drive_scp` take it as one bundle.
struct WorkerThread {
    /// The stop flags the window sets.
    stops: TransferStops,
    /// The worker's queue-id base; its rows carry `base + engine id`.
    id_base: u64,
    /// The alias the rows name — `None` leaves the row unlabelled.
    host: Option<String>,
    /// The requests, from the window to the thread.
    to_worker: Receiver<QueueRequest>,
    /// The answers, from the thread to the window.
    from_worker: Events,
    /// The latest-rows slot the thread publishes into.
    rows: LatestRows,
    /// The **latest progress** slot the thread publishes into: the bytes that
    /// move are coalesced, not queued.
    progress: LatestProgress,
}

/// The shared cancel state of the SCP worker: the flag the backend checks
/// between chunks, and the row that is running.
#[derive(Clone, Default)]
struct ScpCancel {
    flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
    running: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// The row whose stop was a **pause** (SCP cannot resume, so the file is
    /// stopped like a cancel and the row goes back to the start).
    pausing: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl std::fmt::Debug for QueueWorker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QueueWorker").finish_non_exhaustive()
    }
}

impl QueueWorker {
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
    ) -> QueueWorker {
        Self::start_hosted(channels, subsystem, settings, session, target, 0, None)
    }

    /// Starts the worker as one **host's** engine of a window that keeps
    /// several.
    ///
    /// `id_base` is the worker's half of the window's queue-id space: the
    /// rows it publishes carry `id_base + engine id`, and the requests that
    /// come back over the same numbers are translated before the engine is
    /// asked. `shared` is the window's one account — the ceiling of files
    /// in flight and of buffered bytes across **all** its hosts; `None`
    /// leaves the engine to its own numbers, which is what a lone worker
    /// (and every test of one) has always done.
    #[allow(clippy::too_many_arguments)]
    pub fn start_hosted(
        channels: std::sync::Arc<emuterra_sshcore::sync_session::SessionChannels>,
        subsystem: bool,
        settings: Settings,
        session: String,
        target: String,
        id_base: u64,
        shared: Option<QueueShared>,
    ) -> QueueWorker {
        Self::start_hosted_with(
            channels, subsystem, settings, session, target, id_base, shared, None,
        )
    }

    /// [`Self::start_hosted`] with the **sudo** way: `Some` opens one channel
    /// that runs the SFTP server under `sudo` (a root channel is not
    /// multiplied) instead of the subsystem's lanes.
    #[allow(clippy::too_many_arguments)]
    pub fn start_hosted_with(
        channels: std::sync::Arc<emuterra_sshcore::sync_session::SessionChannels>,
        subsystem: bool,
        settings: Settings,
        session: String,
        target: String,
        id_base: u64,
        shared: Option<QueueShared>,
        sudo: Option<SudoOpen>,
    ) -> QueueWorker {
        if let Some(sudo) = sudo {
            return Self::spawn_with(
                settings.clone(),
                session,
                target,
                id_base,
                shared,
                move || open_sudo_streams(&channels, &settings, &sudo),
            );
        }
        // The **lanes**: one channel per file that may be in flight, all of
        // them on the session's own connection. Under the shared ceiling
        // the window may not open more channels than its own budget of
        // files — the account says how many the hosts get between them.
        let count = match &shared {
            Some(shared) => {
                emuterra_core::transfer::channel_count(&settings).min(shared.flight.ceiling() + 1)
            }
            None => emuterra_core::transfer::channel_count(&settings),
        };
        Self::spawn_with(settings, session, target, id_base, shared, move || {
            let mut streams = Vec::with_capacity(count);
            for _ in 0..count {
                match emuterra_core::sftp::open_sftp_stream_over(&channels, subsystem) {
                    Ok(stream) => streams.push(stream),
                    Err(error) => {
                        if streams.is_empty() {
                            return Err(error.to_string());
                        }
                        // The server refused another channel: the queue
                        // moves the files on the channels it has.
                        break;
                    }
                }
            }
            Ok(streams)
        })
    }

    /// Starts a hosted worker over streams the caller opens (see
    /// [`QueueStreamOpener`]): the same engine, journal and rows as
    /// [`Self::start_hosted_with`], with no SSH session behind it.
    pub fn start_hosted_over<F>(
        settings: Settings,
        session: String,
        target: String,
        id_base: u64,
        shared: Option<QueueShared>,
        open: F,
    ) -> QueueWorker
    where
        F: FnOnce() -> Result<Vec<Box<dyn QueueStream>>, String> + Send + 'static,
    {
        Self::spawn_with(settings, session, target, id_base, shared, open)
    }

    /// Starts the worker in **SCP mode** (`sftp.mode`).
    ///
    /// No SFTP channel and no engine: the plan is expanded into single files
    /// ([`emuterra_core::scp::run::plan`]) and the files run **one by one**
    /// through the SCP backend, reporting its bytes per chunk (throttled). *Cancel* (and *Stop*) of the running file sets a flag
    /// the backend checks between chunks (an upload leaves only its part file,
    /// a download removes its local one); *Pause* of the running file stops it
    /// the same way and the row waits as *Paused*, to start again from byte 0
    /// (SCP cannot resume).
    pub fn start_scp(
        channels: std::sync::Arc<emuterra_sshcore::sync_session::SessionChannels>,
        settings: Settings,
    ) -> QueueWorker {
        Self::start_scp_hosted(channels, settings, 0, None)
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
    ) -> QueueWorker
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        Self::spawn_with(settings, session, target, 0, None, move || Ok(vec![stream]))
    }

    /// Starts the worker in **SCP mode** as one host's worker of a window
    /// that keeps several: the rows carry `id_base + n`, the requests come
    /// back over the same numbers.
    pub fn start_scp_hosted(
        channels: std::sync::Arc<emuterra_sshcore::sync_session::SessionChannels>,
        settings: Settings,
        id_base: u64,
        host: Option<String>,
    ) -> QueueWorker {
        let (requests, to_worker) = channel::<QueueRequest>();
        let (from_worker, events) = Events::new();
        let events_sender = from_worker.clone();
        let control = ScpCancel::default();
        let shared_ctl = control.clone();
        let rows = LatestRows::new();
        let worker_rows = rows.clone();
        let progress = LatestProgress::new();
        let worker_progress = progress.clone();
        let thread = std::thread::Builder::new()
            .name("emuterra-queue-scp".to_string())
            .spawn(move || {
                drive_scp(
                    channels,
                    settings,
                    shared_ctl,
                    WorkerThread {
                        stops: TransferStops::default(),
                        id_base,
                        host,
                        to_worker,
                        from_worker,
                        rows: worker_rows,
                        progress: worker_progress,
                    },
                )
            })
            .ok();
        QueueWorker {
            requests,
            events,
            events_sender,
            rows,
            progress,
            rows_seen: 0,
            thread,
            cancel: None,
            scp_cancel: Some(control),
            stops: TransferStops::default(),
            id_base,
        }
    }

    /// Starts the thread with the worker's **id base** and the window's
    /// shared accounts.
    fn spawn_with<S, F>(
        settings: Settings,
        session: String,
        target: String,
        id_base: u64,
        shared: Option<QueueShared>,
        open: F,
    ) -> QueueWorker
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
        F: FnOnce() -> Result<Vec<S>, String> + Send + 'static,
    {
        let (requests, to_worker) = channel::<QueueRequest>();
        let (from_worker, events) = Events::new();
        let events_sender = from_worker.clone();
        let rows = LatestRows::new();
        let worker_rows = rows.clone();
        let progress = LatestProgress::new();
        let worker_progress = progress.clone();
        let cancel: Arc<OnceLock<CancelPending>> = Arc::new(OnceLock::new());
        let worker_cancel = Arc::clone(&cancel);
        let stops = TransferStops::default();
        let worker_stops = stops.clone();
        let thread = std::thread::Builder::new()
            .name("emuterra-queue".to_string())
            .spawn(move || {
                let streams = match open() {
                    Ok(streams) => streams,
                    Err(reason) => {
                        from_worker.send(QueueEvent::Failed { reason });
                        return;
                    }
                };
                drive(
                    streams,
                    settings,
                    session,
                    target,
                    shared,
                    WorkerThread {
                        stops: worker_stops,
                        id_base,
                        host: None,
                        to_worker,
                        from_worker,
                        rows: worker_rows,
                        progress: worker_progress,
                    },
                    worker_cancel,
                );
            })
            .ok();
        QueueWorker {
            requests,
            events,
            events_sender,
            rows,
            progress,
            rows_seen: 0,
            thread,
            cancel: Some(cancel),
            scp_cancel: None,
            stops,
            id_base,
        }
    }

    /// Asks the worker to do something.
    ///
    /// The call **does not block**: the channel is unbounded and the worker
    /// does the waiting.
    pub fn send(&self, request: QueueRequest) -> bool {
        use std::sync::atomic::Ordering;
        // SCP: a cancel of the running file (or a stop) sets the flag the
        // backend checks between chunks; the request still goes down the
        // channel for the rows that are not running.
        if let Some(scp) = &self.scp_cancel {
            match &request {
                QueueRequest::Cancel(id) if scp.running.load(Ordering::SeqCst) == *id => {
                    scp.flag.store(true, Ordering::SeqCst);
                }
                QueueRequest::Pause(id) if scp.running.load(Ordering::SeqCst) == *id => {
                    scp.pausing.store(*id, Ordering::SeqCst);
                    scp.flag.store(true, Ordering::SeqCst);
                }
                QueueRequest::Stop => scp.flag.store(true, Ordering::SeqCst),
                _ => {}
            }
        }
        // The window asks about **queue** ids — `id_base + engine id`, the
        // number its rows carry. The engine knows only its own numbers, so
        // the request is translated here, and a number that is not this
        // worker's at all (another host's row, a plan the engine never
        // took) is dropped rather than aimed at a stranger's task.
        let request = match request {
            QueueRequest::Pause(id)
            | QueueRequest::Resume(id)
            | QueueRequest::Cancel(id)
            | QueueRequest::MoveUp(id)
            | QueueRequest::MoveDown(id)
            | QueueRequest::Forget(id)
                if self.scp_cancel.is_none() =>
            {
                match self.local_id(id) {
                    Some(local) => match request {
                        QueueRequest::Pause(_) => QueueRequest::Pause(local),
                        QueueRequest::Resume(_) => QueueRequest::Resume(local),
                        QueueRequest::Forget(_) => QueueRequest::Forget(local),
                        QueueRequest::MoveUp(_) => QueueRequest::MoveUp(local),
                        QueueRequest::MoveDown(_) => QueueRequest::MoveDown(local),
                        _ => QueueRequest::Cancel(local),
                    },
                    None => return true,
                }
            }
            other => other,
        };
        if self.scp_cancel.is_none() {
            match &request {
                QueueRequest::Pause(id) | QueueRequest::Cancel(id) => {
                    self.stops.stop(emuterra_transfer::TaskId(*id));
                }
                QueueRequest::Stop => self.stops.stop_all(),
                _ => {}
            }
        }
        self.requests.send(request).is_ok()
    }

    /// The engine's own number of a queue id, if this worker owns it.
    fn local_id(&self, id: u64) -> Option<u64> {
        let local = id.checked_sub(self.id_base)?;
        (1..WORKER_ID_SPAN).contains(&local).then_some(local)
    }

    /// Takes **every** answer that has arrived.
    ///
    /// The drain is **not** a wait: a frame must never block on a network.
    ///
    /// The rows are the **latest** snapshot and only that one: a worker that
    /// ran for a minute while the window was slow has one snapshot waiting,
    /// not a minute of them. The lifecycle answers — a plan that was taken
    /// over, a plan that was refused, a failure, the end — are **reliable**
    /// and every one of them is here.
    pub fn drain(&mut self) -> Vec<QueueEvent> {
        let mut events = Vec::new();
        // The rows come **first**, as they always did: the window draws the
        // queue's rows and then applies the answers that came with them.
        if let Some(rows) = self.rows.take(&mut self.rows_seen) {
            events.push(QueueEvent::Rows(rows));
        }
        while let Ok(event) = self.events.try_recv() {
            events.push(event);
        }
        // The answers that were read are no longer waiting.
        let read = events
            .iter()
            .filter(|event| !matches!(event, QueueEvent::Progress { .. }))
            .count();
        self.events_sender
            .pending
            .try_update(AtomicOrdering::SeqCst, AtomicOrdering::SeqCst, |pending| {
                Some(pending.saturating_sub(read))
            })
            .ok();
        // The **progress** is coalesced: the answer the window reads is the
        // **latest** one, and a slow window leaves **one** of them behind —
        // not a queue of a thousand.
        if let Some((done, total)) = self.progress.take() {
            events.push(QueueEvent::Progress { done, total });
        }
        events
    }

    /// How many answers are **waiting** for the window.
    ///
    /// The measurement seam of the queue bound: a window that is slow to
    /// draw must not leave a queue of answers behind, and the number of the
    /// waiting answers is what says so.
    pub fn pending_event_count(&self) -> usize {
        self.events_sender.pending()
    }

    /// Whether the worker's thread is still running.
    ///
    /// A worker whose stream could not be opened is gone, and the window
    /// starts a new one on the next plan instead of asking a dead thread.
    pub fn is_running(&self) -> bool {
        self.thread
            .as_ref()
            .is_some_and(|thread| !thread.is_finished())
    }

    /// Stops the worker without waiting on a possibly unanswered request.
    ///
    /// The sender is dropped first, so a transfer that is still running is
    /// **cancelled** by the loop rather than waited for. The remote-side
    /// cancellation signal wakes requests already inside the SFTP client even
    /// when both deadlines are disabled; the thread handle is dropped to
    /// detach the thread, because the event loop must never join a network
    /// worker.
    pub fn stop(&mut self) {
        self.requests = channel().0;
        if let Some(scp) = &self.scp_cancel {
            scp.flag.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        self.stops.stop_all();
        if let Some(cancel) = &self.cancel {
            if let Some(cancel) = cancel.get() {
                cancel();
            }
        }
        // The final engine snapshot is published by a thread that is not
        // joined; the rows the window next drains still have to say the stop
        // cancelled the live ones.
        self.rows.cancel_unfinished();
        drop(self.thread.take());
    }
}

impl Drop for QueueWorker {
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
    shared: Option<QueueShared>,
    worker: WorkerThread,
    cancel: Arc<OnceLock<CancelPending>>,
) where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let WorkerThread {
        stops,
        id_base,
        host,
        to_worker,
        from_worker,
        rows,
        progress,
    } = worker;
    // Without a host label of its own the worker names its rows after the
    // session it rides — the alias the window handed with the channels.
    let host = host.or_else(|| (!session.is_empty()).then(|| session.clone()));
    let journal = configured_journal(&settings);
    let mut streams = streams.into_iter();
    let Some(first) = streams.next() else {
        from_worker.send(QueueEvent::Failed {
            reason: "the SFTP channel could not be opened".to_string(),
        });
        return;
    };
    let mut runner = match TransferRunner::new(&settings, first) {
        Ok(runner) => runner,
        Err(error) => {
            from_worker.send(QueueEvent::Failed {
                reason: error.to_string(),
            });
            return;
        }
    };
    // The **lanes**: the other channels, one thread each. The files that are
    // in flight at the same time move at the same time.
    for stream in streams {
        if runner.add_lane(stream).is_err() {
            break;
        }
    }
    let mut runner = match &journal {
        Some(journal) => runner.with_journal(journal),
        None => runner,
    };
    runner.set_stops(stops);
    let _ = cancel.set(runner.cancellation_handle());
    // The window's **shared accounts**: the ceiling of files in flight
    // across all hosts, and the ceiling of buffered bytes. The engine
    // answers both: a file the shared budget will not admit stays queued,
    // and a lane that wants a buffer the memory account will not admit
    // waits for one to free — the same rule the person set for one host,
    // now counted over all of them.
    if let Some(shared) = &shared {
        runner.set_flight_budget(std::sync::Arc::clone(&shared.flight));
        runner.set_memory_budget(shared.memory.clone());
        runner.set_speed_limit(std::sync::Arc::clone(&shared.speed));
    }
    // The **progress**: the bytes that move, as they move — **coalesced**
    // into one slot, so that a slow window does not leave a queue of stale
    // answers behind.
    let progress_slot = progress.clone();
    runner.set_progress(Box::new(move |event| match event {
        emuterra_core::transfer::Progress::Started { total, .. } => {
            progress_slot.publish(0, total);
        }
        emuterra_core::transfer::Progress::Advanced { done, total, .. } => {
            progress_slot.publish(done, total);
        }
        emuterra_core::transfer::Progress::Finished { .. } => {}
    }));
    let progress_rows = rows.clone();
    runner.set_live_progress(std::sync::Arc::new(move |task, done| {
        progress_rows.update_progress(id_base + task.0, done);
    }));

    // The engine's ids this worker owns: the rows are its snapshot **filtered**
    // to them, so a row of another engine (there is none in the window, but a
    // test may share one) is not this worker's to report.
    let mut tracked = TrackedTasks {
        id_base,
        ..TrackedTasks::default()
    };
    let mut stop = false;
    let mut was_busy = false;
    loop {
        // The requests that have arrived — before **every action**, so a
        // pause sent while the bytes move lands on the next chunk and not
        // after the whole file. This is why the worker steps one action at a
        // time and not a whole round.
        loop {
            match to_worker.try_recv() {
                Ok(request) => apply(
                    request,
                    &mut runner,
                    &mut tracked,
                    &settings,
                    &session,
                    &target,
                    &from_worker,
                ),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    // The window dropped the handle: nothing waits for the
                    // bytes, so the queue is stopped and joined at once.
                    runner.cancel_all_tasks();
                    stop = true;
                    break;
                }
            }
        }
        let busy = step_and_publish(&mut runner, &mut tracked, &rows, id_base, &host);
        settle_moves(&runner, &mut tracked, &from_worker);
        if was_busy && !busy {
            from_worker.send(QueueEvent::Idle);
        }
        was_busy = busy;
        if stop {
            if !busy {
                // The last rows are published before the worker goes: the
                // window must not be left with the state before the end.
                publish_rows(&runner, &mut tracked, &rows, id_base, &host);
                settle_moves(&runner, &mut tracked, &from_worker);
                from_worker.send(QueueEvent::Idle);
                break;
            }
            std::thread::sleep(ROUND_REST);
            continue;
        }
        if busy {
            continue;
        }
        // Nothing to do: **wait** for the next request. A loop that asked
        // again would wake a hundred times a second for a queue that is empty.
        match to_worker.recv() {
            Ok(request) => apply(
                request,
                &mut runner,
                &mut tracked,
                &settings,
                &session,
                &target,
                &from_worker,
            ),
            Err(_) => {
                runner.cancel_all_tasks();
                stop = true;
            }
        }
    }
}

#[derive(Default)]
struct TrackedTasks {
    /// The worker's base of the queue ids (`id_base + engine id`).
    id_base: u64,
    /// The engine's ids this worker owns — a **set**, so that the lookup of
    /// a task is a lookup and not a walk.
    ids: HashSet<u64>,
    /// The groups of a plan: the files of one plan, in their order.
    groups: Vec<Vec<u64>>,
    /// The **tail** of the finished rows — the rows of the transfers that
    /// are done, kept for a window that reads the snapshot late. It is
    /// **bounded**: [`FINISHED_ROWS_TAIL`] rows and no more.
    finished: VecDeque<QueueRow>,
    /// The row made for each unfinished task and the task's mark at that
    /// moment: a row is made again only when the mark has moved.
    made: HashMap<u64, (u64, QueueRow)>,
    /// The transfers of moves whose files have not all ended.
    moves: Vec<MoveTrack>,
    /// The tasks that ended since the moves were last looked at.
    ended: Vec<QueueRow>,
}

/// One planned transfer of a move.
struct MoveTrack {
    planned: u64,
    /// The engine's ids (the SCP loop: the row ids) still to end.
    waiting: HashSet<u64>,
    files: Vec<emuterra_core::transfer::CopiedFile>,
    problem: Option<String>,
}

impl MoveTrack {
    /// The answer, once nothing is left to wait for.
    fn answer(&mut self) -> Option<QueueEvent> {
        self.waiting.is_empty().then(|| QueueEvent::Moved {
            planned: self.planned,
            result: match self.problem.take() {
                Some(problem) => Err(problem),
                None => Ok(std::mem::take(&mut self.files)),
            },
        })
    }
}

/// Sends the answer of every move that has nothing left to wait for.
fn answer_moves(moves: &mut Vec<MoveTrack>, from_worker: &Events) {
    moves.retain_mut(|track| match track.answer() {
        Some(event) => {
            from_worker.send(event);
            false
        }
        None => true,
    });
}

/// Takes the tasks that ended into the moves that wait for them.
fn settle_moves<S>(runner: &TransferRunner<S>, tracked: &mut TrackedTasks, from_worker: &Events)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    for row in std::mem::take(&mut tracked.ended) {
        let id = row.id - tracked.id_base;
        for track in &mut tracked.moves {
            if !track.waiting.remove(&id) {
                continue;
            }
            let shortfall = runner.verification_shortfall(TaskId(id));
            match (row.state, shortfall, runner.task_file(TaskId(id))) {
                (crate::transfer_queue::QueueState::Done, None, Some(file)) => {
                    track.files.push(file);
                }
                (_, shortfall, _) => {
                    let why = shortfall
                        .or_else(|| row.note.clone())
                        .unwrap_or_else(|| row.state.label());
                    track.problem = Some(format!("{}: {why}", row.name));
                }
            }
        }
    }
    answer_moves(&mut tracked.moves, from_worker);
}

/// Applies one request.
fn apply<S>(
    request: QueueRequest,
    runner: &mut TransferRunner<S>,
    tracked: &mut TrackedTasks,
    settings: &Settings,
    session: &str,
    target: &str,
    from_worker: &Events,
) where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    match request {
        request @ (QueueRequest::Enqueue(_) | QueueRequest::EnqueueMove(_)) => {
            let moving = matches!(request, QueueRequest::EnqueueMove(_));
            let (QueueRequest::Enqueue(plan) | QueueRequest::EnqueueMove(plan)) = request else {
                return;
            };
            let plan_transfers: Vec<QueuedTransfer> = plan
                .transfers
                .iter()
                .map(|transfer| QueuedTransfer {
                    source: transfer.source.clone(),
                    destination: transfer.destination.clone(),
                    is_folder: transfer.is_folder,
                    conflict: plan.conflict,
                })
                .collect();
            let outcome = queued_request(
                runner,
                session,
                target,
                plan.direction,
                &plan_transfers,
                settings,
            );
            let mut refused: Vec<usize> =
                outcome.refusals.iter().map(|(index, _)| *index).collect();
            let mut queued: Vec<u64> = Vec::new();
            for (index, reason) in &outcome.refusals {
                let planned = plan.planned.get(*index).copied().unwrap_or(0);
                let name = plan
                    .transfers
                    .get(*index)
                    .map(|transfer| transfer.name())
                    .unwrap_or_default();
                from_worker.send(QueueEvent::Refused {
                    planned,
                    name,
                    reason: reason.clone(),
                });
            }
            if !outcome.request.files.is_empty() || !outcome.request.trees.is_empty() {
                let group: Vec<u64> = runner
                    .enqueue_resuming(&outcome.request, &outcome.resume)
                    .into_iter()
                    .map(|id| {
                        tracked.ids.insert(id.0);
                        id.0
                    })
                    .collect();
                queued.clone_from(&group);
                if group.len() > 1 {
                    tracked.groups.push(group);
                }
            }
            // A folder whose destination could not be listed never became
            // tasks: its row stays, failed, with the reason.
            for tree in runner.take_refused_trees() {
                // The destination of a tree is the text the plan gave it.
                let Some(index) = plan
                    .transfers
                    .iter()
                    .position(|transfer| transfer.destination == tree.destination)
                else {
                    continue;
                };
                refused.push(index);
                from_worker.send(QueueEvent::Refused {
                    planned: plan.planned.get(index).copied().unwrap_or(0),
                    name: plan.transfers[index].name(),
                    reason: emuterra_session::tr!(
                        tree.message_key(),
                        "destination" => &tree.destination,
                        "reason" => &tree.reason
                    ),
                });
            }
            if moving {
                for (index, transfer) in plan.transfers.iter().enumerate() {
                    let waiting = queued
                        .iter()
                        .copied()
                        .filter(|id| {
                            runner
                                .task_file(TaskId(*id))
                                .is_some_and(|file| match plan.direction {
                                    Direction::Upload => file.local.starts_with(&transfer.source),
                                    Direction::Download => file
                                        .remote
                                        .strip_prefix(transfer.source.trim_end_matches('/'))
                                        .is_some_and(|rest| {
                                            rest.is_empty() || rest.starts_with('/')
                                        }),
                                })
                        })
                        .collect();
                    tracked.moves.push(MoveTrack {
                        planned: plan.planned.get(index).copied().unwrap_or(0),
                        waiting,
                        files: Vec::new(),
                        problem: refused
                            .contains(&index)
                            .then(|| format!("{}: not copied", transfer.source)),
                    });
                }
            }
            // The rows the engine **did** take over: the plan's row is the
            // window's, and the engine's row replaces it.
            let taken: Vec<u64> = plan
                .planned
                .iter()
                .enumerate()
                .filter(|(index, _)| !refused.contains(index))
                .map(|(_, id)| *id)
                .collect();
            from_worker.send(QueueEvent::Taken(taken));
        }
        QueueRequest::Pause(id) => {
            runner.pause_task(TaskId(id));
        }
        QueueRequest::Resume(id) => {
            runner.resume_task(TaskId(id));
        }
        QueueRequest::ResumeJournal(task) => {
            if task.target != target || task.alias != session {
                from_worker.send(QueueEvent::Failed {
                    reason: "the selected transfer belongs to a different host".to_string(),
                });
                return;
            }
            let mut journal = emuterra_transfer::journal::Journal::new();
            journal.push(task);
            let report = runner.resume(&journal);
            tracked
                .ids
                .extend(runner.task_ids().into_iter().map(|id| id.0));
            if !report.files.is_empty() && report.all_done() {
                from_worker.send(QueueEvent::JournalActionFinished {
                    id: journal.tasks()[0].id.clone(),
                    target: journal.tasks()[0].target.clone(),
                });
            } else {
                from_worker.send(QueueEvent::Failed {
                    reason: "the selected transfer could not be resumed".to_string(),
                });
            }
        }
        QueueRequest::CancelJournal(task) => {
            if task.target != target || task.alias != session {
                from_worker.send(QueueEvent::Failed {
                    reason: "the selected transfer belongs to a different host".to_string(),
                });
                return;
            }
            let Some(journal_path) = configured_journal(settings) else {
                from_worker.send(QueueEvent::Failed {
                    reason: emuterra_session::tr!("transfer-queue.no-journal"),
                });
                return;
            };
            let mut sink =
                emuterra_transfer::journal::JournalSink::new(journal_path, Duration::ZERO);
            let mut removed = None;
            let mut part_error = None;
            let result = sink.transact(std::time::Instant::now(), true, |mut journal| {
                let candidate = journal.remove_task(&task.id, &task.target)?;
                let part_result = match task.direction {
                    emuterra_transfer::journal::TransferDirection::ToLocal => {
                        match emuterra_transfer::sweep::part_file_of(&task) {
                            Some(path) => match std::fs::remove_file(path) {
                                Ok(()) => Ok(()),
                                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                                    Ok(())
                                }
                                Err(error) => Err(error.to_string()),
                            },
                            None => Err("the selected transfer has no local part path".to_string()),
                        }
                    }
                    emuterra_transfer::journal::TransferDirection::ToServer => runner
                        .remove_remote_part(&task.remote, &task.id)
                        .map_err(|error| error.to_string()),
                };
                match part_result {
                    Ok(()) => {
                        removed = Some(candidate);
                        Some(journal)
                    }
                    Err(reason) => {
                        part_error = Some(reason);
                        None
                    }
                }
            });
            match result {
                Ok(_) if removed.is_some() => {
                    from_worker.send(QueueEvent::JournalActionFinished {
                        id: task.id,
                        target: task.target,
                    });
                }
                Ok(_) if part_error.is_some() => from_worker.send(QueueEvent::Failed {
                    reason: part_error.expect("the part removal error was checked"),
                }),
                Ok(_) => {}
                Err(error) => from_worker.send(QueueEvent::Failed {
                    reason: error.to_string(),
                }),
            }
        }
        QueueRequest::Cancel(id) => {
            runner.cancel_task(TaskId(id));
        }
        QueueRequest::MoveUp(id) => {
            runner.move_task(TaskId(id), true);
        }
        QueueRequest::MoveDown(id) => {
            runner.move_task(TaskId(id), false);
        }
        QueueRequest::Forget(id) => {
            // The engine lets go of the task and the journal loses its record;
            // the **tail** of finished rows is republished on every step, so
            // the row has to leave it as well — it was the tail that brought
            // removed rows back with the next plan. A task that can still move
            // is refused by the runner and keeps its row.
            if runner.forget_task(TaskId(id)) || !runner.has_task(TaskId(id)) {
                let queue_id = tracked.id_base + id;
                tracked.finished.retain(|row| row.id != queue_id);
                tracked.ids.remove(&id);
                tracked.made.remove(&id);
            }
        }
        QueueRequest::Stop => {
            runner.cancel_all_tasks();
        }
    }
}

/// How many **finished** rows the worker keeps.
///
/// The worker keeps the rows of the transfers that are moving — and a short
/// **tail** of the ones that are done, so that a window that reads the
/// snapshot right after a transfer ended still sees its row. The tail is
/// bounded: a queue of ten thousand files does not leave ten thousand rows
/// behind.
pub const FINISHED_ROWS_TAIL: usize = 64;

/// The engine's rows, filtered to this worker's tasks.
///
/// The work is **indexed**, not quadratic: the tasks this worker owns are a
/// **set** (a lookup, not a walk), and the group's own rows are found through
/// a **map** from the task's id to the row's place. The old shape walked the
/// tracked ids for every view and then walked the rows again for every
/// member of every group — which is a hundred thousand comparisons for a
/// queue of ten thousand files, on every step of every transfer.
fn rows_of(views: &[emuterra_transfer::engine::TaskView], tracked: &TrackedTasks) -> Vec<QueueRow> {
    let mut rows = crate::transfer_queue::rows_from_views(views);
    // Where each task's row is — built **once**, so that a group's members
    // are found by a lookup.
    let places: HashMap<u64, usize> = rows
        .iter()
        .enumerate()
        .map(|(place, row)| (row.id, place))
        .collect();
    for group in tracked.groups.iter().filter(|group| group.len() > 1) {
        for (index, id) in group.iter().enumerate() {
            let Some(place) = places.get(id).copied() else {
                continue;
            };
            if let Some(row) = rows.get_mut(place) {
                let mut details = row.details.take().unwrap_or_default();
                details.file_number = Some(index + 1);
                details.file_count = Some(group.len());
                details.group = group.first().copied();
                row.details = Some(details);
            }
        }
    }
    rows
}

/// One action of the queue, with its rows published around it.
fn step_and_publish<S>(
    runner: &mut TransferRunner<S>,
    tracked: &mut TrackedTasks,
    rows: &LatestRows,
    id_base: u64,
    host: &Option<String>,
) -> bool
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    // Publish newly accepted rows before a synchronous backend can spend
    // time transferring its first chunk; live progress callbacks update
    // the same latest snapshot while that action is in flight.
    publish_rows(runner, tracked, rows, id_base, host);
    let busy = runner.step_one(Instant::now());
    // The rows are **published**, not queued: the snapshot before this one
    // is replaced, so a window that is slow to drain does not find a queue
    // of stale full snapshots waiting for it. The ids carry the worker's
    // base and the rows name their host — the window's one list holds
    // several hosts' rows, and a row must say where its bytes are moving.
    publish_rows(runner, tracked, rows, id_base, host);
    busy
}

/// Publishes the engine's rows — and forgets the tasks that are **done**.
///
/// The rows are the **latest** snapshot: the one before is replaced, so a
/// window that is slow to drain does not find a queue of stale full
/// snapshots waiting for it.
///
/// The tasks that are **finished** leave the live set: the worker keeps the
/// rows of the transfers that are **moving**, and a short **tail** of the
/// finished ones — so a window that reads the snapshot late still sees the
/// row it is waiting for, and a queue of ten thousand files does not leave
/// ten thousand rows behind.
fn publish_rows<S>(
    runner: &TransferRunner<S>,
    tracked: &mut TrackedTasks,
    rows: &LatestRows,
    id_base: u64,
    host: &Option<String>,
) where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    // The marks cost no allocation; a view is built only for a task whose
    // row is out of date.
    let marks: Vec<(u64, u64)> = runner
        .task_marks()
        .filter(|(id, _)| tracked.ids.contains(&id.0))
        .map(|(id, mark)| (id.0, mark))
        .collect();
    let stale: HashSet<u64> = marks
        .iter()
        .filter(|(id, mark)| tracked.made.get(id).is_none_or(|(made, _)| made != mark))
        .map(|(id, _)| *id)
        .collect();
    let views = runner.snapshot_of(|id| stale.contains(&id.0));
    let mut fresh: HashMap<u64, QueueRow> = rows_of(&views, tracked)
        .into_iter()
        .map(|mut row| {
            let id = row.id;
            row.id += id_base;
            row.host = host.clone();
            (id, row)
        })
        .collect();
    // The finished rows join the **tail** and leave the live set.
    let mut published = Vec::with_capacity(marks.len() + tracked.finished.len());
    for (id, mark) in marks {
        if let Some(row) = fresh.remove(&id) {
            tracked.made.insert(id, (mark, row));
        }
        let Some((_, row)) = tracked.made.get(&id) else {
            continue;
        };
        let terminal = matches!(
            row.state,
            crate::transfer_queue::QueueState::Done
                | crate::transfer_queue::QueueState::Failed
                | crate::transfer_queue::QueueState::Cancelled
        );
        if terminal {
            if !tracked.moves.is_empty() {
                tracked.ended.push(row.clone());
            }
            tracked.finished.push_back(row.clone());
            tracked.ids.remove(&id);
            tracked.made.remove(&id);
        } else {
            published.push(row.clone());
        }
    }
    while tracked.finished.len() > FINISHED_ROWS_TAIL {
        tracked.finished.pop_front();
    }
    // The groups that lost every member are forgotten as well: the "file 3
    // of 20" of a group that is over is a number of nothing.
    tracked
        .groups
        .retain(|group| group.iter().any(|id| tracked.ids.contains(id)));
    published.extend(tracked.finished.iter().cloned());
    rows.publish(published);
}

/// The least time between two row-progress events of a running SCP file.
const SCP_PROGRESS_EVERY: std::time::Duration = std::time::Duration::from_millis(100);

/// The SCP-mode loop: single files, one at a time, no engine.
fn drive_scp(
    channels: std::sync::Arc<emuterra_sshcore::sync_session::SessionChannels>,
    settings: Settings,
    control: ScpCancel,
    worker: WorkerThread,
) {
    let WorkerThread {
        stops: _,
        id_base,
        host,
        to_worker,
        from_worker,
        rows: rows_publisher,
        progress,
    } = worker;
    use crate::transfer_queue::QueueState;
    use emuterra_core::scp::run::{plan, run_job, ScpJob};
    use std::sync::atomic::Ordering;

    struct Pending {
        row: QueueRow,
        job: ScpJob,
        direction: Direction,
    }

    use emuterra_core::sftp::RemoteFiles;
    let mut moves: Vec<MoveTrack> = Vec::new();
    // The modification time of each moving row's source, by row id.
    let mut moving_rows: HashMap<u64, u64> = HashMap::new();
    let mut backend = emuterra_core::scp::ScpBackend::new((*channels).clone())
        .with_cancel(control.flag.clone())
        .with_settings(&settings);
    let verify_note = matches!(
        settings.str_or_default("transfer.verify"),
        "remote-hash" | "local" | "full"
    )
    .then(|| emuterra_session::tr!("transfer-queue.scp-verify"));
    let mut next_id = id_base + 1;
    let mut rows: Vec<Pending> = Vec::new();
    let mut open = true;
    let send_rows = |pending: &[Pending]| {
        // The rows are **published**, not queued: the snapshot before this
        // one is replaced, so a window that is slow to drain does not find a
        // queue of stale full snapshots waiting for it.
        rows_publisher.publish(pending.iter().map(|p| p.row.clone()).collect());
    };
    while open || rows.iter().any(|p| p.row.state == QueueState::Queued) {
        // Take the requests that have arrived; wait for one only when nothing
        // is queued.
        let waiting = !rows.iter().any(|p| p.row.state == QueueState::Queued);
        let mut incoming: Vec<QueueRequest> = Vec::new();
        if open && waiting {
            match to_worker.recv() {
                Ok(request) => incoming.push(request),
                Err(_) => open = false,
            }
        }
        while open {
            match to_worker.try_recv() {
                Ok(request) => incoming.push(request),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => open = false,
            }
        }
        if !open {
            // The window dropped the handle: nothing waits for the bytes.
            for pending in rows.iter_mut() {
                if matches!(pending.row.state, QueueState::Queued | QueueState::Paused) {
                    pending.row.state = QueueState::Cancelled;
                }
            }
            break;
        }
        // A move is planned one transfer at a time, so that each job is known
        // to belong to one of them.
        let incoming = incoming.into_iter().flat_map(|request| match request {
            QueueRequest::EnqueueMove(plan) => plan
                .planned
                .iter()
                .zip(&plan.transfers)
                .map(|(id, transfer)| {
                    QueueRequest::EnqueueMove(QueuePlan {
                        planned: vec![*id],
                        direction: plan.direction,
                        transfers: vec![transfer.clone()],
                        conflict: plan.conflict,
                    })
                })
                .collect(),
            other => vec![other],
        });
        for request in incoming.collect::<Vec<_>>() {
            let moving = matches!(request, QueueRequest::EnqueueMove(_));
            match request {
                QueueRequest::Enqueue(queued) | QueueRequest::EnqueueMove(queued) => {
                    let transfers: Vec<QueuedTransfer> = queued
                        .transfers
                        .iter()
                        .map(|t| QueuedTransfer {
                            source: t.source.clone(),
                            destination: t.destination.clone(),
                            is_folder: t.is_folder,
                            conflict: queued.conflict,
                        })
                        .collect();
                    let planned = plan(&channels, queued.direction, &transfers);
                    let refused: Vec<usize> =
                        planned.refusals.iter().map(|(index, _)| *index).collect();
                    for (index, reason) in &planned.refusals {
                        from_worker.send(QueueEvent::Refused {
                            planned: queued.planned.get(*index).copied().unwrap_or(0),
                            name: queued
                                .transfers
                                .get(*index)
                                .map(|t| t.name())
                                .unwrap_or_default(),
                            reason: reason.clone(),
                        });
                    }
                    let taken: Vec<u64> = queued
                        .planned
                        .iter()
                        .enumerate()
                        .filter(|(index, _)| !refused.contains(index))
                        .map(|(_, id)| *id)
                        .collect();
                    from_worker.send(QueueEvent::Taken(taken));
                    let file_count = planned.jobs.len();
                    if moving {
                        moves.push(MoveTrack {
                            planned: queued.planned.first().copied().unwrap_or(0),
                            waiting: (next_id..next_id + file_count as u64).collect(),
                            files: Vec::new(),
                            problem: (!refused.is_empty())
                                .then(|| "not all of it was copied".to_string()),
                        });
                        moving_rows
                            .extend((next_id..next_id + file_count as u64).map(|id| (id, 0)));
                    }
                    for (index, job) in planned.jobs.into_iter().enumerate() {
                        let row = QueueRow {
                            id: next_id,
                            name: job.name.clone(),
                            done: 0,
                            total: job.size,
                            state: QueueState::Queued,
                            ascii: false,
                            note: verify_note.clone(),
                            host: host.clone(),
                            details: (file_count > 1).then_some(
                                crate::transfer_queue::QueueDetails {
                                    file_number: Some(index + 1),
                                    file_count: Some(file_count),
                                    ..crate::transfer_queue::QueueDetails::default()
                                },
                            ),
                        };
                        next_id += 1;
                        rows.push(Pending {
                            row,
                            job,
                            direction: queued.direction,
                        });
                    }
                }
                QueueRequest::Pause(id) => {
                    if let Some(p) = rows.iter_mut().find(|p| p.row.id == id) {
                        if p.row.state == QueueState::Queued {
                            p.row.state = QueueState::Paused;
                        }
                    }
                }
                QueueRequest::Resume(id) => {
                    if let Some(p) = rows.iter_mut().find(|p| p.row.id == id) {
                        if p.row.state == QueueState::Paused {
                            p.row.state = QueueState::Queued;
                            p.row.done = 0;
                            p.row.note = verify_note.clone();
                        }
                    }
                }
                QueueRequest::ResumeJournal(task) | QueueRequest::CancelJournal(task) => {
                    from_worker.send(QueueEvent::Failed {
                        reason: format!("SCP cannot resume transfer {}", task.id),
                    });
                }
                QueueRequest::Cancel(id) => {
                    if let Some(p) = rows.iter_mut().find(|p| p.row.id == id) {
                        if matches!(p.row.state, QueueState::Queued | QueueState::Paused) {
                            p.row.state = QueueState::Cancelled;
                        }
                    }
                }
                QueueRequest::MoveUp(id) | QueueRequest::MoveDown(id) => {
                    // The same rule as the engine's: swap with the nearest
                    // waiting row in that direction.
                    let up = matches!(request, QueueRequest::MoveUp(_));
                    if let Some(at) = rows.iter().position(|p| p.row.id == id) {
                        if rows[at].row.state == QueueState::Queued {
                            let other = if up {
                                (0..at)
                                    .rev()
                                    .find(|i| rows[*i].row.state == QueueState::Queued)
                            } else {
                                (at + 1..rows.len())
                                    .find(|i| rows[*i].row.state == QueueState::Queued)
                            };
                            if let Some(other) = other {
                                rows.swap(at, other);
                            }
                        }
                    }
                }
                QueueRequest::Forget(id) => {
                    rows.retain(|p| p.row.id != id || !p.row.state.is_finished());
                }
                QueueRequest::Stop => {
                    for p in rows.iter_mut() {
                        if matches!(p.row.state, QueueState::Queued | QueueState::Paused) {
                            p.row.state = QueueState::Cancelled;
                        }
                    }
                }
            }
        }
        send_rows(&rows);
        // Rows that will not run any more end the moves that waited for them.
        for track in &mut moves {
            track.waiting.retain(|id| {
                let over = rows
                    .iter()
                    .find(|p| p.row.id == *id)
                    .is_none_or(|p| p.row.state == QueueState::Cancelled);
                if over {
                    track.problem = Some(QueueState::Cancelled.label());
                }
                !over
            });
        }
        answer_moves(&mut moves, &from_worker);
        // One file.
        let Some(at) = rows.iter().position(|p| p.row.state == QueueState::Queued) else {
            from_worker.send(QueueEvent::Idle);
            continue;
        };
        rows[at].row.state = QueueState::Running;
        let total = rows[at].job.size;
        progress.publish(0, total);
        send_rows(&rows);
        let transfer_id = format!("scp-{}-{}", std::process::id(), rows[at].row.id);
        control.flag.store(false, Ordering::SeqCst);
        control.pausing.store(0, Ordering::SeqCst);
        control.running.store(rows[at].row.id, Ordering::SeqCst);
        // The bytes per chunk, as row progress; one event per 100 ms at most.
        {
            let snapshot: Vec<QueueRow> = rows.iter().map(|p| p.row.clone()).collect();
            let progress_slot = progress.clone();
            let publisher = rows_publisher.clone();
            let last = std::sync::Mutex::new(std::time::Instant::now());
            backend.set_progress(Some(std::sync::Arc::new(move |done: u64| {
                let mut at_last = last.lock().unwrap_or_else(|e| e.into_inner());
                if at_last.elapsed() < SCP_PROGRESS_EVERY {
                    return;
                }
                *at_last = std::time::Instant::now();
                let mut rows = snapshot.clone();
                rows[at].done = done;
                publisher.publish(rows);
                progress_slot.publish(done, total);
            })));
        }
        let moving_row = rows[at].row.id;
        let source_mtime = if moving_rows.contains_key(&moving_row) {
            match rows[at].direction {
                Direction::Upload => emuterra_core::transfer::mtime_of(&rows[at].job.local),
                Direction::Download => emuterra_core::scp::ScpFiles::over((*channels).clone())
                    .stat(&rows[at].job.remote)
                    .ok()
                    .and_then(|entry| entry.modified)
                    .and_then(|time| u64::try_from(time).ok())
                    .unwrap_or(0),
            }
        } else {
            0
        };
        let result = run_job(
            &mut backend,
            rows[at].direction,
            &rows[at].job,
            &transfer_id,
        );
        control.running.store(0, Ordering::SeqCst);
        backend.set_progress(None);
        match result {
            Err(_)
                if control.flag.load(Ordering::SeqCst)
                    && control.pausing.load(Ordering::SeqCst) == rows[at].row.id =>
            {
                rows[at].row.state = QueueState::Paused;
                rows[at].row.done = 0;
                rows[at].row.note = Some(emuterra_session::tr!("transfer-queue.scp-paused"));
            }
            Err(_) if control.flag.load(Ordering::SeqCst) => {
                rows[at].row.state = QueueState::Cancelled;
            }
            Ok(()) => {
                rows[at].row.state = QueueState::Done;
                rows[at].row.done = total;
                progress.publish(total, total);
            }
            Err(reason) => {
                rows[at].row.state = QueueState::Failed;
                rows[at].row.note = Some(format!(
                    "{reason} — {}",
                    emuterra_session::tr!("transfer-queue.scp-no-resume")
                ));
            }
        }
        send_rows(&rows);
        for track in &mut moves {
            let done = &rows[at];
            if done.row.state == QueueState::Paused || !track.waiting.remove(&done.row.id) {
                continue;
            }
            match (done.row.state, &verify_note) {
                (QueueState::Done, None) => track.files.push(emuterra_core::transfer::CopiedFile {
                    local: done.job.local.clone(),
                    remote: done.job.remote.clone(),
                    size: done.job.size,
                    mtime: source_mtime,
                }),
                (_, note) => {
                    let why = note
                        .clone()
                        .or_else(|| done.row.note.clone())
                        .unwrap_or_else(|| done.row.state.label());
                    track.problem = Some(format!("{}: {why}", done.row.name));
                }
            }
        }
        answer_moves(&mut moves, &from_worker);
        if !rows.iter().any(|p| p.row.state == QueueState::Queued) {
            from_worker.send(QueueEvent::Idle);
        }
    }
    send_rows(&rows);
    from_worker.send(QueueEvent::Idle);
}

/// The journal the caller's settings name. A worker resolves no directory of
/// its own: without a name it keeps no journal.
pub(crate) fn configured_journal(
    settings: &emuterra_session::Settings,
) -> Option<std::path::PathBuf> {
    let configured = settings.str_or_default("transfer.journal_path").trim();
    (!configured.is_empty()).then(|| std::path::PathBuf::from(configured))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfer_queue::QueueState;
    use emuterra_core::transfer::{Direction, TransferFile, TransferRequest};
    use emuterra_sshfs::test_server::{Faults, TestServer};
    use emuterra_sshfs::RemotePath;

    /// Publishing the rows of a long queue does not build a view of every
    /// task on every step.
    #[test]
    fn stepping_a_queue_publishes_rows_without_rebuilding_them_every_step() {
        const FILES: u64 = 200;
        let dir = tempfile::tempdir().expect("a temporary folder");
        let server_runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let (client, server) = tokio::io::duplex(64 * 1024);
        let root = dir.path().join("served");
        std::fs::create_dir_all(&root).expect("the served folder");
        server_runtime.spawn(TestServer::new(root, Faults::default()).serve(server));
        let mut runner = TransferRunner::new(&Settings::default(), client).expect("the runner");
        let files = (0..FILES)
            .map(|index| {
                let local = dir.path().join(format!("{index}.bin"));
                std::fs::write(&local, b"bytes").expect("a file");
                TransferFile {
                    local,
                    remote: RemotePath::from_text(&format!("/{index}.bin")),
                    size: 5,
                    mtime: 0,
                }
            })
            .collect();
        let ids = runner.enqueue(&TransferRequest {
            session: "web-1".to_string(),
            target: "root@192.0.2.10:22".to_string(),
            direction: Direction::Upload,
            files,
            trees: Vec::new(),
            verify: emuterra_transfer::verify::Verify::Length,
        });
        let mut tracked = TrackedTasks::default();
        tracked.ids.extend(ids.iter().map(|id| id.0));
        let rows = LatestRows::new();

        let before = runner.views_built();
        let mut steps = 0u64;
        while step_and_publish(&mut runner, &mut tracked, &rows, 0, &None) {
            steps += 1;
        }
        let built = runner.views_built() - before;

        assert!(
            built <= steps * FILES / 10,
            "{built} views built in {steps} steps over {FILES} files"
        );
        let last = rows.take(&mut 0).expect("the final rows");
        assert!(tracked.ids.is_empty(), "every task ended");
        assert!(last.iter().all(|row| row.state == QueueState::Done));
    }

    /// A folder refused because its destination cannot be listed is told to
    /// the window as a refusal, with the reason whole.
    #[cfg(windows)]
    #[test]
    fn a_refused_folder_reaches_the_window_as_a_refusal() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().expect("a temporary folder");
        let root = dir.path().join("served");
        std::fs::create_dir_all(root.join("docs/locked")).expect("the destination");
        // Held open and shared with nobody: listing it is refused.
        let _held = std::fs::File::options()
            .read(true)
            .share_mode(0)
            .custom_flags(0x0200_0000) // FILE_FLAG_BACKUP_SEMANTICS
            .open(root.join("docs/locked"))
            .expect("the folder is held");
        let source = dir.path().join("docs");
        std::fs::create_dir_all(&source).expect("the source");
        std::fs::write(source.join("a.txt"), b"bytes").expect("a file");
        let server_runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let (client, server) = tokio::io::duplex(64 * 1024);
        server_runtime.spawn(TestServer::new(root, Faults::default()).serve(server));
        let settings = Settings::default();
        let mut runner = TransferRunner::new(&settings, client).expect("the runner");
        let (events, answers) = Events::new();

        apply(
            QueueRequest::Enqueue(QueuePlan {
                planned: vec![41],
                direction: Direction::Upload,
                transfers: vec![crate::transfer_queue::PlannedTransfer {
                    source: source.display().to_string(),
                    destination: "/docs".to_string(),
                    is_folder: true,
                    files: None,
                }],
                conflict: emuterra_core::transfer::ConflictRule::Skip,
            }),
            &mut runner,
            &mut TrackedTasks::default(),
            &settings,
            "web-1",
            "root@192.0.2.10:22",
            &events,
        );

        let answers: Vec<QueueEvent> = answers.try_iter().collect();
        assert!(
            answers.iter().any(|answer| matches!(
                answer,
                QueueEvent::Refused { planned: 41, reason, .. }
                    if reason.contains("/docs") && reason.contains("could not")
            )),
            "{answers:?}"
        );
        assert!(
            answers.contains(&QueueEvent::Taken(Vec::new())),
            "the refused row stays: {answers:?}"
        );
    }

    fn a_row(state: QueueState, done: u64) -> QueueRow {
        QueueRow {
            id: 1,
            name: "keep.bin".to_string(),
            done,
            total: 100,
            state,
            ascii: false,
            note: None,
            host: None,
            details: None,
        }
    }

    /// The thread of a stopped worker is not joined, so it can publish what it saw
    /// **before** the stop after it. The window reads the rows once more and never
    /// again: a row that said *running* there said so for good.
    #[test]
    fn a_late_snapshot_does_not_revive_a_stopped_transfer() {
        let rows = LatestRows::new();
        rows.publish(vec![a_row(QueueState::Running, 10)]);
        rows.cancel_unfinished();
        rows.publish(vec![a_row(QueueState::Running, 20)]);
        let last = rows.take(&mut 0).expect("a snapshot");
        assert_eq!(last[0].state, QueueState::Cancelled);
    }

    /// A transfer that did finish says so, even when the stop came first.
    #[test]
    fn a_late_snapshot_of_a_finished_transfer_is_kept() {
        let rows = LatestRows::new();
        rows.publish(vec![a_row(QueueState::Running, 10)]);
        rows.cancel_unfinished();
        rows.publish(vec![a_row(QueueState::Done, 100)]);
        let last = rows.take(&mut 0).expect("a snapshot");
        assert_eq!(last[0].state, QueueState::Done);
    }
}
