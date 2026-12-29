//! The **transfer queue** and the **Files tab**.
//!
//! ## What this module is
//!
//! Two things that a person looks at:
//!
//! * the **queue** — the rows of the transfers that are running, waiting or
//!   finished, and the **aggregate** line that counts them;
//! * the **Files tab** — a local pane and a remote pane, and the plan `F5`
//!   makes out of the selection in one of them.
//!
//! It has **no I/O, no drawing and no thread**, and that is the whole point
//! of it being a module of pure functions: every rule a person would state
//! about a transfer queue — *the aggregate adds up*, *cancelling one leaves
//! the others*, *the prompt offers overwrite, skip and rename* — is a test
//! with **no display server** and **no host**.
//!
//! ## The queue is a **projection** of the engine's tasks
//!
//! The rows are made out of [`emuterra_transfer::engine::TaskView`]s — the
//! engine's own view of a task — and of nothing else. The window does not
//! keep a second copy of "how far along is this file": a second copy is a
//! second answer to that question, and the two answers drift the moment one
//! of them is updated and the other is not.
//!
//! ## The **journal** is the other reader of the same facts
//!
//! The CLI's `emt transfer ls` keeps acting on the **journal**, and the
//! window's queue is the window's own. The two are one answer because the
//! journal is written **while** the queue runs, and [`resume_offer`] is the
//! window's reading of what the journal offers at start-up.
//!
//! ## The three decisions that are in here
//!
//! * **The overwrite prompt offers three answers** — *overwrite*, *skip* and
//!   *rename* — and `prompt` means it asks **once per conflict**, with an
//!   *"apply to all"*. `sftp.copy_mode` names the three modes and the panel
//!   asks the question; the **decision** is here, so the window and the
//!   shell cannot disagree about what *rename* means.
//! * **ASCII mode is a client-side line-ending conversion**: SFTP v3 has no
//!   text mode, so the bytes are converted here, and the row says **ASCII**
//!   because the sizes then differ and the transfer cannot be resumed at a
//!   chunk.
//! * **The queue drives the engine it owns**: the rows are the engine's
//!   tasks, the aggregate is made of them, and a row that is paused in the
//!   window is paused in the journal — which is what the CLI reads.

use std::path::{Path, PathBuf};
use std::time::Duration;

use emuterra_session::{tr, Settings};

use crate::file_pane::{Entry, FilePane, ListingState, RemoteSide};
pub use emuterra_viewmodel::queue::{format_progress_pair, format_rate, rate_text, MEANINGFUL_RUN};

/// The **merge** rule of a folder copied onto a folder that is there
/// already — **re-exported** for the same reason.
pub use emuterra_core::transfer::ConflictRule;
/// The engine's own types, **re-exported**.
///
/// The queue's rows are a projection of the engine's tasks, and a caller (or
/// a test) that wants to make a task has to name its type — so the type is
/// handed over **here**, and the caller does not have to know that the
/// engine lives in another crate.
pub use emuterra_transfer::engine::{FileState, Priority, Side, TaskId, TaskView};
/// The journal's own types, **re-exported** for the same reason.
pub use emuterra_transfer::journal::{Journal, JournalState, JournalTask, TransferDirection};

/// The button that copies the selection to the other pane — `F5`.
pub const COPY: &str = "copy";
/// The button that moves the selection to the other pane — `F6`.
pub const MOVE: &str = "move";
/// The button that pauses the chosen transfer.
pub const PAUSE: &str = "pause";
/// The button that starts a paused transfer again.
pub const RESUME: &str = "resume";
/// The button that stops the chosen transfer.
pub const CANCEL: &str = "cancel";
/// The button that stops **every** transfer — and asks first.
pub const CANCEL_ALL: &str = "cancel-all";
/// The queue's *Move up* button: the chosen waiting transfer goes earlier.
pub const MOVE_UP: &str = "move-up";
/// The queue's *Move down* button.
pub const MOVE_DOWN: &str = "move-down";
/// The queue's *Speed limit* menu.
pub const SPEED: &str = "speed-limit";
/// *Pause all*: every moving or waiting transfer is paused.
pub const PAUSE_ALL: &str = "pause-all";
/// *Resume all*: every paused transfer goes on.
pub const RESUME_ALL: &str = "resume-all";
/// The queue's *When done* menu.
pub const WHEN_DONE: &str = "when-done";
/// The button that closes the panel.
pub const CLOSE: &str = "close";

/// The button that shows the **properties** of the entry under the cursor.
pub const PROPERTIES: &str = "properties";

/// The button that opens the **permission editor** of the entry under the
/// cursor.
pub const PERMISSIONS: &str = "permissions";

/// The button that opens the **sync panel**.
///
/// The panel had a **key** (`sftp.sync_key`, `F9`) and no button, so a person
/// with a mouse could not reach it at all.
pub const SYNC: &str = "sync";

/// The **edit** of the entry under the cursor.
///
/// A **row of its own** and not the double click: `sftp.double_click_action`
/// has no "edit" value.
pub const EDIT: &str = "edit";

/// The first identifier of a **planned** row.
///
/// A plan is not an engine's task: the engine names its tasks with a counter
/// that starts at **one**, and a planned row that carried the same number
/// would be **one row** with two meanings. The planned rows therefore live
/// in their **own** space, far above any counter the engine reaches.
pub const PLANNED_ID_BASE: u64 = 1 << 32;

/// How many retry plans a Files tab keeps at most.
pub const RETRY_PLANS_MAX: usize = 256;

/// The list of the **local** pane.
pub const LOCAL_LIST: &str = "local";
/// The list of the **remote** pane.
pub const REMOTE_LIST: &str = "remote";
/// The list of the **queue**.
pub const QUEUE_LIST: &str = "queue";

/// The items the **shared view model** owns — re-exported here so that every
/// path in the window (`crate::transfer_queue::…`) stays a path that exists
/// and speaks of one set of types and rules.
pub use emuterra_viewmodel::queue::{
    apply_decision, conflict_outcome_for, decide_conflict, decide_conflict_for, renamed_path,
    to_dos_line_endings, to_unix_line_endings, ConflictAnswer, ConflictDecision, CopyMode,
    Destination, PaneSide, PlannedTransfer, TransferMode,
};

/// What a planned row was: everything a retry has to repeat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetryPlan {
    /// The row.
    pub id: u64,
    /// Which way the bytes move.
    pub direction: emuterra_core::transfer::Direction,
    /// The source and the destination.
    pub transfer: PlannedTransfer,
    /// The pane the plan was queued for.
    pub owner: Option<crate::pane_tree::PaneId>,
    /// The alias of that pane's host.
    pub host: String,
    /// The destination folder and the names it held then, so that a retry
    /// asks about them again.
    pub destination: Destination,
}

/// Size and date of one of the two files a question is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileFacts {
    /// The size in bytes.
    pub size: u64,
    /// The modification time, in seconds since the epoch.
    pub modified: Option<i64>,
}

/// The facts of the file at `path`: from the disk when it is this machine's
/// and there, and otherwise from the pane that lists `folder`.
fn facts_of(pane: &FilePane, folder: &str, path: &str, local: bool) -> Option<FileFacts> {
    if local {
        if let Ok(data) = std::fs::metadata(path) {
            let modified = data
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|since| i64::try_from(since.as_secs()).ok());
            return Some(FileFacts {
                size: data.len(),
                modified,
            });
        }
    }
    let (parent, name) = if local {
        let path = std::path::Path::new(path);
        let parent = path.parent()? == std::path::Path::new(folder);
        (parent, path.file_name()?.to_str()?)
    } else {
        let (parent, name) = path.rsplit_once('/')?;
        (parent == folder.trim_end_matches('/'), name)
    };
    if !parent {
        return None;
    }
    pane.rows()
        .iter()
        .find(|row| row.entry.name == name)
        .map(|row| FileFacts {
            size: row.entry.size,
            modified: row.entry.modified,
        })
}

/// The **question** one queue row asks.
///
/// The destination is there already, and the row asks what happens. The
/// answer is **this row's**: the next row asks again, because the global key
/// is the **default** and not a lock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowQuestion {
    /// The row that asks.
    pub id: u64,
    /// The file's name.
    pub name: String,
    /// The answers the question offers.
    pub answers: Vec<ConflictAnswer>,
    /// The transfer that waits for the answer.
    pub transfer: PlannedTransfer,
    /// The file that would arrive, as it was when the question was raised.
    pub arriving: Option<FileFacts>,
    /// The file that is there, as it was when the question was raised.
    pub existing: Option<FileFacts>,
    /// Which way the bytes move.
    ///
    /// The question carries it because the transfer **waits**: the direction is
    /// decided when the transfer is planned, and the answer comes later.
    pub direction: emuterra_core::transfer::Direction,
    /// The session the plan was queued **for**.
    ///
    /// The same reason as the direction, and the same consequence: the answer
    /// arrives later than the question, and by then the active tab may be
    /// another host's, or the tab may be gone. A pane **identity** and not an
    /// index, because closing a tab renumbers the ones above it.
    pub owner: Option<crate::pane_tree::PaneId>,
    /// Whether this row's answer applies to its queued batch.
    pub apply_to_all: bool,
    /// First row ID in the batch that produced this question.
    pub batch_id: u64,
    /// The **destination** the transfer lands in, and the names it holds.
    ///
    /// The question carries it because the answer comes later, and a rename
    /// has to know which names are already taken **there** — a remote folder's
    /// names cannot be asked of the local disk (CODE-B-3).
    pub destination: Destination,
    /// Whether that destination is **this machine's** disk.
    pub local: bool,
}

impl RowQuestion {
    /// The question's own sentence — what the row shows.
    ///
    /// The sentence is the **catalogue's**: the row asks the question in the
    /// words a person reads, and a word written straight into the module is a
    /// word no translator can reach.
    pub fn text(&self) -> String {
        tr!("transfer-queue.conflict-question", "name" => &self.name)
    }
}

/// Where a task is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueState {
    /// Waiting for a slot.
    Queued,
    /// Moving bytes.
    Running,
    /// All payload bytes are present; the destination is being verified.
    Verifying,
    /// Stopped, and can be started again.
    Paused,
    /// Finished.
    Done,
    /// Stopped for good.
    Failed,
    /// Stopped by the person.
    Cancelled,
}

impl QueueState {
    /// The **key** of the word the row shows.
    ///
    /// The key and not the word: the word is the catalogue's
    /// ([`QueueState::label`]), and the key is what the gate checks against
    /// **both** catalogues.
    pub fn key(self) -> &'static str {
        match self {
            QueueState::Queued => "transfer-queue.state.waiting",
            QueueState::Running => "transfer-queue.state.transferring",
            QueueState::Verifying => "transfer-queue.state.verifying",
            QueueState::Paused => "transfer-queue.state.paused",
            QueueState::Done => "transfer-queue.state.done",
            QueueState::Failed => "transfer-queue.state.failed",
            QueueState::Cancelled => "transfer-queue.state.cancelled",
        }
    }

    /// The **word** the row shows — the catalogue's.
    ///
    /// The state is a word a person reads in the queue's row, so it is the
    /// catalogue's: a Serbian queue says *pauziran* where the English one
    /// says *paused*.
    pub fn label(self) -> String {
        tr!(self.key())
    }

    /// Whether the task is still **moving** — running or about to.
    pub fn is_active(self) -> bool {
        matches!(
            self,
            QueueState::Running | QueueState::Verifying | QueueState::Queued
        )
    }

    /// Whether the task will not move again.
    pub fn is_finished(self) -> bool {
        matches!(
            self,
            QueueState::Done | QueueState::Failed | QueueState::Cancelled
        )
    }
}

/// One row of the queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueRow {
    /// The engine's identifier of the task.
    pub id: u64,
    /// The name the row shows — the file's own name.
    pub name: String,
    /// How many bytes have moved.
    pub done: u64,
    /// How many bytes there are.
    pub total: u64,
    /// Where the task is.
    pub state: QueueState,
    /// Whether the bytes are converted on the way.
    pub ascii: bool,
    /// The note the engine carried — a downgraded verification, a reason.
    pub note: Option<String>,
    /// The host whose worker moves this row's bytes — the alias the pane
    /// carries. `None` is the row of a window with one host's engine, and
    /// of a planned row the engine has not taken.
    pub host: Option<String>,
    /// Per-row speed, ETA, and position in a multi-file transfer plan.
    pub details: Option<QueueDetails>,
}

/// Live display details for one row; the transfer engine remains the source
/// of its byte count and the queue derives only the rate from snapshots.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QueueDetails {
    /// Where the bytes come from, as the engine names it (the queue table's
    /// *Source* column). Empty for a row the engine has not taken.
    pub source: String,
    /// Where the bytes go (the *Destination* column).
    pub destination: String,
    /// `Some(true)` for an upload, `Some(false)` for a download.
    pub upload: Option<bool>,
    /// The id of the first member of the batch this row belongs to, when the
    /// row is one of several files queued together (the disclosure's key).
    pub group: Option<u64>,
    /// One-based position in a multi-file plan, when the plan has several files.
    pub file_number: Option<usize>,
    /// Number of files in that plan, when it has several files.
    pub file_count: Option<usize>,
    /// Bytes per second, estimated from recent samples or from the transfer average.
    pub speed_bps: u64,
    /// The phase whose live speed is shown on the row.
    pub phase: QueuePhase,
    /// Bytes completed in the current phase.
    pub phase_done: u64,
    /// Bytes expected in the current phase.
    pub phase_total: u64,
    /// Last measured transfer rate, retained when verification begins.
    pub transfer_speed_bps: u64,
    /// Last measured verification rate.
    pub verification_speed_bps: u64,
    /// Remaining seconds, absent until a speed can be estimated.
    pub eta_seconds: Option<u64>,
    /// How long the transfer ran, retained after it finishes.
    pub duration: Option<Duration>,
}

/// The byte-moving or destination-checking phase of a queue row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QueuePhase {
    #[default]
    Transferring,
    Verifying,
}

impl QueueRow {
    /// The row's own text: the name, the progress and the state.
    ///
    /// Every word of it is the **catalogue's**: the row is a sentence a person
    /// reads, and the pieces — the progress, the ASCII mark, the state — are
    /// keys of their own.
    pub fn text(&self) -> String {
        let mut text = format!("{} — {}", self.name, self.progress_text());
        if let Some(host) = &self.host {
            // The host rides with the name: in a one-host window the row
            // already said where it was going by being the only row; in a
            // two-host window the two `report.txt` rows are one sentence
            // apart only by this word.
            text.push_str(" · ");
            text.push_str(host);
        }
        if self.ascii {
            text.push_str(" · ");
            text.push_str(&tr!("transfer-queue.ascii-mark"));
        }
        text.push_str(" · ");
        text.push_str(&self.state.label());
        if let Some(details) = self.details.clone() {
            if details.phase == QueuePhase::Verifying && self.state == QueueState::Verifying {
                text.push_str(" · ");
                let (done, total, unit) =
                    format_progress_pair(details.phase_done, details.phase_total);
                text.push_str(&tr!(
                    "transfer-queue.verification-sized",
                    "done" => &done,
                    "total" => &total,
                    "unit" => unit
                ));
            }
            if let (Some(file_number), Some(file_count)) = (details.file_number, details.file_count)
            {
                text.push_str(" · ");
                text.push_str(&tr!(
                    "transfer-queue.file-of",
                    "index" => &file_number.to_string(),
                    "total" => &file_count.to_string()
                ));
            }
            if self.state == QueueState::Done {
                if let Some(duration) = details.duration {
                    text.push_str(" · ");
                    // The average speed is said only for a run long enough for
                    // it to mean something.
                    if duration >= MEANINGFUL_RUN && details.speed_bps > 0 {
                        text.push_str(&tr!(
                            "transfer-queue.finished-speed",
                            "duration" => &duration_label(duration),
                            "speed" => &rate_text(details.speed_bps)
                        ));
                    } else {
                        text.push_str(&tr!(
                            "transfer-queue.finished",
                            "duration" => &duration_label(duration)
                        ));
                    }
                }
            } else if matches!(self.state, QueueState::Cancelled | QueueState::Failed) {
                // Over, and not moving: a speed or an ETA here would be a
                // number about something that is not happening.
            } else if details.speed_bps > 0 {
                text.push_str(" · ");
                text.push_str(&rate_text(details.speed_bps));
                if let Some(seconds) = details.eta_seconds {
                    text.push_str(" · ");
                    text.push_str(&eta_label(seconds));
                }
            } else if matches!(self.state, QueueState::Running | QueueState::Verifying) {
                text.push_str(" · ");
                text.push_str(&tr!("transfer-queue.speed-pending"));
            }
        }
        text
    }

    /// The progress of the row: `12.4/45.0 MiB`.
    pub fn progress_text(&self) -> String {
        let (done, total, unit) = format_progress_pair(self.done, self.total);
        tr!(
            "transfer-queue.progress-unit",
            "done" => &done,
            "total" => &total,
            "unit" => unit
        )
    }
}

pub fn eta_label(seconds: u64) -> String {
    if seconds < 60 {
        tr!("transfer-queue.eta-seconds", "seconds" => &seconds.to_string())
    } else if seconds < 3600 {
        tr!(
            "transfer-queue.eta-minutes",
            "minutes" => &seconds.div_ceil(60).to_string()
        )
    } else {
        tr!(
            "transfer-queue.eta-hours",
            "hours" => &seconds.div_ceil(3600).to_string()
        )
    }
}

/// Bytes per second over a measured wall-clock duration.
pub fn average_speed(bytes: u64, duration: Duration) -> u64 {
    let seconds = duration.as_secs_f64();
    if seconds <= 0.0 {
        0
    } else {
        (bytes as f64 / seconds) as u64
    }
}

/// A short, localized duration; under a tenth of a second is said as such.
fn duration_label(duration: Duration) -> String {
    if duration < Duration::from_millis(100) {
        tr!("transfer-queue.under-tenth")
    } else if duration < Duration::from_secs(60) {
        format!("{:.1} s", duration.as_secs_f64())
    } else {
        eta_label(duration.as_secs())
    }
}

/// A number of bytes, in **MiB**, with one decimal.
///
/// The unit is in the text and not implied: a row that said `12.4/45.0` and
/// nothing else would be read as a number of gigabytes by half the people
/// who see it.
pub fn format_mib(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    format!("{:.1}", bytes as f64 / MIB)
}

/// The rows of the queue — a projection of the engine's tasks.
///
/// The engine is the **only** source: a row that the window kept for itself
/// would be a second answer to "how far along is this file".
pub fn rows_from_views(views: &[TaskView]) -> Vec<QueueRow> {
    views
        .iter()
        .map(|view| {
            let phase = if matches!(
                view.state,
                FileState::Verifying | FileState::AtomicReplace { .. }
            ) {
                QueuePhase::Verifying
            } else {
                QueuePhase::Transferring
            };
            QueueRow {
                id: view.id.0,
                name: file_name_of(&view.destination),
                done: view.done,
                total: view.size,
                state: queue_state(&view.state),
                ascii: false,
                note: row_note(&view.state, view.note.as_deref()),
                host: None,
                details: Some(QueueDetails {
                    source: view.source.clone(),
                    destination: view.destination.clone(),
                    upload: Some(view.source_side == emuterra_transfer::engine::Side::Local),
                    phase,
                    phase_done: if phase == QueuePhase::Verifying {
                        view.verification_done
                    } else {
                        view.done
                    },
                    phase_total: view.size,
                    ..QueueDetails::default()
                }),
            }
        })
        .collect()
}

/// The row's sentence — the verification's note, or the **reason a task
/// stopped**.
///
/// A failed task's `last_error` is what a person can act on (the server's
/// refusal, the bytes that did not match), and a row that said *failed* and
/// nothing else would be a row that knows why and does not say. It is here
/// and not in a front end for the reason the whole projection is: the queue
/// and the drop worker's rows are one answer, and a second place that decided
/// what a failed row says would be a second answer.
pub fn row_note(state: &FileState, note: Option<&str>) -> Option<String> {
    match state {
        FileState::Failed { last_error, .. } => Some(last_error.to_string()),
        _ => note.map(str::to_string),
    }
}

/// The queue's state of an engine's state.
///
/// The engine's moments — hashing, verifying, replacing — are **running**
/// as far as the queue is concerned: the task was not finished when the row
/// was made.
pub fn queue_state(state: &FileState) -> QueueState {
    match state {
        FileState::Queued { .. } => QueueState::Queued,
        FileState::Paused { .. } => QueueState::Paused,
        FileState::Verifying | FileState::AtomicReplace { .. } => QueueState::Verifying,
        FileState::Done { .. } => QueueState::Done,
        FileState::Failed { .. } => QueueState::Failed,
        FileState::Cancelled => QueueState::Cancelled,
        _ => QueueState::Running,
    }
}

/// The file's own name, out of the path the engine carries.
fn file_name_of(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(path)
        .to_string()
}

/// The counts the queue's aggregate line is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Aggregate {
    /// The tasks that are moving or about to.
    pub active: usize,
    /// The tasks that are waiting for a slot.
    pub waiting: usize,
    /// The tasks that are stopped and can be started again.
    pub paused: usize,
    /// The tasks that are finished.
    pub done: usize,
    /// The tasks that stopped for good.
    pub failed: usize,
    /// The tasks the person stopped.
    pub cancelled: usize,
    /// How many bytes have moved.
    pub bytes_done: u64,
    /// How many bytes there are.
    pub bytes_total: u64,
    /// The throughput, in bytes per second.
    pub throughput_bps: u64,
}

impl Aggregate {
    /// How many rows the queue holds.
    pub fn total(&self) -> usize {
        self.active + self.waiting + self.paused + self.done + self.failed + self.cancelled
    }
}

/// The counts of the rows.
///
/// The **elapsed** time is an argument and not a clock the module reads: the
/// window knows how long the queue has been running, and a function that
/// read a clock would answer a different number every time it was asked.
pub fn aggregate(rows: &[QueueRow], elapsed: Duration) -> Aggregate {
    let mut counts = Aggregate::default();
    for row in rows {
        match row.state {
            QueueState::Running | QueueState::Verifying => counts.active += 1,
            QueueState::Queued => counts.waiting += 1,
            QueueState::Paused => counts.paused += 1,
            QueueState::Done => counts.done += 1,
            QueueState::Failed => counts.failed += 1,
            QueueState::Cancelled => counts.cancelled += 1,
        }
        counts.bytes_done += row.done;
        counts.bytes_total += row.total;
    }
    let seconds = elapsed.as_secs_f64();
    if seconds > 0.0 {
        counts.throughput_bps = (counts.bytes_done as f64 / seconds) as u64;
    }
    counts
}

/// The aggregate line: `2 active · 1 waiting · 5 done · 0 failed`.
///
/// The **throughput** is added only when the setting asks for it
/// (`transfer.show_throughput`) — a line that always carries a speed is a
/// line that is always changing, and a person reading the states cannot
/// read them.
pub fn aggregate_line(counts: &Aggregate, show_throughput: bool) -> String {
    let mut parts = vec![
        tr!("transfer-queue.count-active", "count" => &counts.active.to_string()),
        tr!(
            "transfer-queue.count-waiting",
            "count" => &counts.waiting.to_string()
        ),
        tr!("transfer-queue.count-done", "count" => &counts.done.to_string()),
        tr!(
            "transfer-queue.count-failed",
            "count" => &counts.failed.to_string()
        ),
    ];
    if counts.paused > 0 {
        parts.push(tr!(
            "transfer-queue.count-paused",
            "count" => &counts.paused.to_string()
        ));
    }
    if counts.cancelled > 0 {
        parts.push(tr!(
            "transfer-queue.count-cancelled",
            "count" => &counts.cancelled.to_string()
        ));
    }
    if show_throughput {
        let (speed, unit) = format_rate(counts.throughput_bps);
        parts.push(tr!(
            "transfer-queue.throughput-unit",
            "speed" => &speed,
            "unit" => unit
        ));
    }
    parts.join(" · ")
}

/// The queue: the rows, and the two things the window asks of it.
#[derive(Debug, Clone, Default)]
pub struct TransferQueue {
    /// The rows, in the order the engine gave them. Shared with the page's
    /// model, so a frame does not copy them.
    rows: std::sync::Arc<Vec<QueueRow>>,
    /// Whether the aggregate line carries the throughput.
    show_throughput: bool,
    /// Whether *"cancel all"* is **armed** — the confirmation.
    ///
    /// The arming is a **two-step**: the first press says what the second
    /// one will do, and the second one does it. A confirmation that is a
    /// panel of its own cannot be drawn while the panel that asked the
    /// question is open, and a "cancel all" that happens on the first press
    /// is the thing this arming exists to prevent.
    cancel_all_armed: bool,
    /// `(when, total bytes moved)` samples of the last few seconds: the speed
    /// is the bytes that **actually moved** in this window, and not the total
    /// over the time since the page opened.
    samples: std::collections::VecDeque<(std::time::Instant, u64)>,
    /// Progress samples per task for the row's speed and ETA.
    row_samples: std::collections::BTreeMap<
        u64,
        (
            QueuePhase,
            std::collections::VecDeque<(std::time::Instant, u64)>,
        ),
    >,
    /// First observed time for each row, retained after the live-rate window ages.
    row_started: std::collections::BTreeMap<u64, (std::time::Instant, u64)>,
    /// When payload transfer ended, so verification time is excluded from its rate.
    row_transfer_finished: std::collections::BTreeMap<u64, std::time::Instant>,
    /// Aggregate baseline for the current active run.
    aggregate_started: Option<(std::time::Instant, u64)>,
    aggregate_active: bool,
}

/// How far back the speed readout looks.
const SPEED_WINDOW: Duration = Duration::from_secs(5);

/// Bytes per second over the samples of the last [`SPEED_WINDOW`]; `0` when
/// nothing moved in it.
pub fn windowed_speed(
    samples: &std::collections::VecDeque<(std::time::Instant, u64)>,
    now: std::time::Instant,
) -> u64 {
    let Some(&(newest_at, newest)) = samples.back() else {
        return 0;
    };
    if now.saturating_duration_since(newest_at) > SPEED_WINDOW {
        return 0;
    }
    let measured = samples.iter().find(|(at, _)| {
        now.saturating_duration_since(*at) <= SPEED_WINDOW
            && newest_at.saturating_duration_since(*at) >= Duration::from_millis(250)
    });
    // Two samples at least 250 ms apart give a useful live rate. Before that,
    // the recent average remains available for short transfers.
    let (start_at, start_bytes) = measured.map_or((newest_at, newest), |sample| *sample);
    average_speed(
        newest.saturating_sub(start_bytes),
        newest_at.saturating_duration_since(start_at),
    )
}

impl TransferQueue {
    fn note_sample(&mut self) {
        let now = std::time::Instant::now();
        let bytes: u64 = self.rows.iter().map(|row| row.done).sum();
        let active = self.rows.iter().any(|row| row.state.is_active());
        if active && !self.aggregate_active {
            self.aggregate_started = Some((now, bytes));
        }
        self.aggregate_active = active;
        if self.samples.back().is_some_and(|&(_, last)| last == bytes) {
            // Unchanged bytes still age the window, but only the newest
            // timestamp matters; keep one sample per distinct value.
            if let Some(back) = self.samples.back_mut() {
                back.0 = now;
            }
        } else {
            self.samples.push_back((now, bytes));
        }
        while self
            .samples
            .front()
            .is_some_and(|&(at, _)| now.saturating_duration_since(at) > SPEED_WINDOW)
            && self.samples.len() > 2
        {
            self.samples.pop_front();
        }
    }

    /// An empty queue.
    pub fn new() -> TransferQueue {
        TransferQueue::default()
    }

    /// A queue that shows the throughput in its aggregate line.
    pub fn with_throughput(show: bool) -> TransferQueue {
        TransferQueue {
            show_throughput: show,
            ..TransferQueue::default()
        }
    }

    /// The rows.
    pub fn rows(&self) -> &[QueueRow] {
        &self.rows
    }

    /// The rows as the page's model holds them.
    fn shared_rows(&self) -> std::sync::Arc<Vec<QueueRow>> {
        std::sync::Arc::clone(&self.rows)
    }

    /// The rows, to change them.
    pub fn rows_mut(&mut self) -> &mut [QueueRow] {
        std::sync::Arc::make_mut(&mut self.rows).as_mut_slice()
    }

    /// Replaces the rows — the engine's own snapshot.
    pub fn set_rows(&mut self, rows: Vec<QueueRow>) {
        self.rows = std::sync::Arc::new(rows);
        let now = std::time::Instant::now();
        let samples: Vec<(u64, QueuePhase, u64)> = self
            .rows
            .iter()
            .map(|row| {
                let details = row.details.clone().unwrap_or_default();
                (row.id, details.phase, details.phase_done)
            })
            .collect();
        for (id, phase, bytes) in samples {
            self.note_row_sample(id, phase, bytes, now);
        }
        self.prune_tracking_maps();
        self.note_sample();
    }

    /// Adds a row — a transfer that was **planned** and not yet started.
    pub fn push(&mut self, row: QueueRow) {
        std::sync::Arc::make_mut(&mut self.rows).push(row);
    }

    /// Puts the **engine's own rows** into the queue.
    ///
    /// A row whose identifier is already there is **replaced** — the engine is
    /// the only source of a row's progress, and a second copy would be a
    /// second answer to "how far along is this file" — and a row that is new
    /// is **added**.
    pub fn merge(&mut self, rows: Vec<QueueRow>) {
        let now = std::time::Instant::now();
        // Where each row is, looked up once per merge.
        let mut places: std::collections::HashMap<u64, usize> = self
            .rows
            .iter()
            .enumerate()
            .map(|(place, row)| (row.id, place))
            .collect();
        for mut row in rows {
            let place = places.get(&row.id).copied();
            if let Some(existing) = place.and_then(|place| self.rows.get(place)) {
                row.done = row.done.max(existing.done);
                if row.details.is_none()
                    || (existing.state == QueueState::Done && row.state == QueueState::Done)
                {
                    row.details = existing.details.clone();
                } else if let (Some(old), Some(new)) =
                    (existing.details.clone(), row.details.as_mut())
                {
                    new.transfer_speed_bps = old.transfer_speed_bps;
                    new.verification_speed_bps = old.verification_speed_bps;
                }
            }
            let mut calculated_details = row.details.clone().unwrap_or_default();
            self.note_row_sample(
                row.id,
                calculated_details.phase,
                calculated_details.phase_done,
                now,
            );
            let measured = self
                .row_samples
                .get(&row.id)
                .map_or(0, |(_, samples)| windowed_speed(samples, now));
            calculated_details.speed_bps = measured;
            match calculated_details.phase {
                QueuePhase::Transferring => calculated_details.transfer_speed_bps = measured,
                QueuePhase::Verifying => calculated_details.verification_speed_bps = measured,
            }
            if let Some(details) = row.details.as_mut() {
                *details = calculated_details;
                if row.state == QueueState::Done {
                    if details.duration.is_none() {
                        let duration = self.row_transfer_finished.get(&row.id).map_or_else(
                            || {
                                self.row_started
                                    .get(&row.id)
                                    .map(|(started, _)| now.saturating_duration_since(*started))
                                    .unwrap_or_default()
                            },
                            |finished| {
                                self.row_started
                                    .get(&row.id)
                                    .map(|(started, _)| {
                                        finished.saturating_duration_since(*started)
                                    })
                                    .unwrap_or_default()
                            },
                        );
                        details.duration = Some(duration);
                        details.transfer_speed_bps = average_speed(
                            self.row_started
                                .get(&row.id)
                                .map_or(row.done, |(_, started_bytes)| {
                                    row.done.saturating_sub(*started_bytes)
                                }),
                            duration,
                        );
                        details.speed_bps = details.transfer_speed_bps;
                    }
                    details.eta_seconds = None;
                } else {
                    details.speed_bps = if measured > 0 {
                        measured
                    } else {
                        match details.phase {
                            QueuePhase::Transferring => {
                                self.row_started.get(&row.id).map_or(0, |(started, bytes)| {
                                    average_speed(
                                        row.done.saturating_sub(*bytes),
                                        now.saturating_duration_since(*started),
                                    )
                                })
                            }
                            QueuePhase::Verifying => details.verification_speed_bps,
                        }
                    };
                    details.duration = None;
                    let remaining = match details.phase {
                        QueuePhase::Transferring => row.total.saturating_sub(row.done),
                        QueuePhase::Verifying => {
                            details.phase_total.saturating_sub(details.phase_done)
                        }
                    };
                    details.eta_seconds =
                        (details.speed_bps > 0).then(|| remaining / details.speed_bps);
                }
            }
            let shared = std::sync::Arc::make_mut(&mut self.rows);
            match place.and_then(|place| shared.get_mut(place)) {
                Some(existing) => *existing = row,
                None => {
                    places.insert(row.id, shared.len());
                    shared.push(row);
                }
            }
        }
        self.prune_tracking_maps();
        self.note_sample();
    }

    /// Drops the speed and ETA samples of rows that are terminal or no longer
    /// in the queue.
    fn prune_tracking_maps(&mut self) {
        let live: std::collections::BTreeSet<u64> = self
            .rows
            .iter()
            .filter(|row| !row.state.is_finished())
            .map(|row| row.id)
            .collect();
        self.row_samples.retain(|id, _| live.contains(id));
        self.row_started.retain(|id, _| live.contains(id));
        self.row_transfer_finished.retain(|id, _| live.contains(id));
    }

    fn note_row_sample(&mut self, id: u64, phase: QueuePhase, bytes: u64, now: std::time::Instant) {
        if phase == QueuePhase::Transferring {
            self.row_started.entry(id).or_insert((now, bytes));
        }
        let previous_phase = self.row_samples.get(&id).map(|(phase, _)| *phase);
        if previous_phase == Some(QueuePhase::Transferring) && phase == QueuePhase::Verifying {
            self.row_transfer_finished.entry(id).or_insert(now);
        }
        let (sample_phase, samples) = self
            .row_samples
            .entry(id)
            .or_insert_with(|| (phase, std::collections::VecDeque::new()));
        if *sample_phase != phase {
            *sample_phase = phase;
            samples.clear();
        }
        if samples
            .back()
            .is_none_or(|&(_, previous)| previous != bytes)
        {
            samples.push_back((now, bytes));
        }
        while samples
            .front()
            .is_some_and(|&(at, _)| now.saturating_duration_since(at) > SPEED_WINDOW)
            && samples.len() > 2
        {
            samples.pop_front();
        }
    }

    /// Removes a row by the engine's identifier.
    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.rows.len();
        std::sync::Arc::make_mut(&mut self.rows).retain(|row| row.id != id);
        self.row_samples.remove(&id);
        self.row_started.remove(&id);
        self.row_transfer_finished.remove(&id);
        self.rows.len() != before
    }

    /// The number of task ids the per-row speed and ETA sample maps retain.
    ///
    /// The measurement seam of the bound: finished and removed rows must not
    /// keep entries in `row_samples`, `row_started` or `row_transfer_finished`.
    pub fn retained_sample_ids(&self) -> usize {
        self.row_samples
            .len()
            .max(self.row_started.len())
            .max(self.row_transfer_finished.len())
    }

    /// The counts of the rows.
    pub fn counts(&self, elapsed: Duration) -> Aggregate {
        let mut counts = aggregate(&self.rows, elapsed);
        let now = std::time::Instant::now();
        let measured = windowed_speed(&self.samples, now);
        counts.throughput_bps = if measured > 0 {
            measured
        } else if counts.active > 0 {
            self.aggregate_started.map_or(0, |(started, bytes)| {
                average_speed(
                    counts.bytes_done.saturating_sub(bytes),
                    now.saturating_duration_since(started),
                )
            })
        } else {
            0
        };
        counts
    }

    /// The aggregate line.
    pub fn aggregate_line(&self, elapsed: Duration) -> String {
        let counts = self.counts(elapsed);
        // A live queue always reports its current total throughput; the
        // preference only controls the idle summary.
        aggregate_line(&counts, self.show_throughput || counts.active > 0)
    }

    /// Whether the throughput is shown.
    pub fn shows_throughput(&self) -> bool {
        self.show_throughput
    }

    /// Whether *"cancel all"* is armed.
    pub fn cancel_all_armed(&self) -> bool {
        self.cancel_all_armed
    }

    /// Arms *"cancel all"* — the first press.
    ///
    /// It answers the sentence the status strip shows, so the person knows
    /// what the second press will do. The sentence is the **catalogue's**.
    pub fn arm_cancel_all(&mut self) -> String {
        self.cancel_all_armed = true;
        tr!("transfer-queue.cancel-all-armed")
    }

    /// The *"cancel all"* is **disarmed** — the queue goes back to waiting.
    pub fn disarm_cancel_all(&mut self) {
        self.cancel_all_armed = false;
    }

    /// Takes the arming away, and says whether it was there.
    ///
    /// The caller asks **once**: the second press consumes the arming, and a
    /// third press has to arm it again — otherwise a person who pressed
    /// twice by accident would cancel everything.
    pub fn take_cancel_all(&mut self) -> bool {
        let armed = self.cancel_all_armed;
        self.cancel_all_armed = false;
        armed
    }
}

/// The plan of a **paste**.
///
/// The two halves are the two answers a person needs: the transfers the
/// paste makes, and the paths that were **refused** — with the reason.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PastePlan {
    /// The transfers the paste makes.
    pub transfers: Vec<PlannedTransfer>,
    /// The sentences that say why a path was refused.
    pub refusals: Vec<String>,
}

/// Which part of the **Files page** has the keyboard.
///
/// The page is a **tab** with several parts, and the keyboard moves between
/// them — the same way the panel's `Tab` moved between its lists and its
/// buttons, and for the same reason: a control that cannot be reached from
/// the keyboard is a control a person cannot use without a mouse.
///
/// ## The order, and why it is one list
///
/// The five regions in the order the keyboard walks them: the two panes, the
/// toolbar, the queue and the queue's own buttons. The **left** pane first,
/// because the person opened the page to look at **this** machine's files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilesRegion {
    /// The **local pane**'s rows.
    Local,
    /// The **remote pane**'s rows.
    Remote,
    /// The **toolbar**'s buttons.
    Toolbar,
    /// The **queue**'s rows.
    Queue,
    /// The **queue's own buttons**.
    QueueButtons,
}

impl FilesRegion {
    /// The regions, in the order the keyboard walks them.
    pub const ORDER: [FilesRegion; 5] = [
        FilesRegion::Local,
        FilesRegion::Remote,
        FilesRegion::Toolbar,
        FilesRegion::Queue,
        FilesRegion::QueueButtons,
    ];

    /// The region's own name — for the a11y tree and for the tests.
    pub fn as_str(self) -> &'static str {
        match self {
            FilesRegion::Local => "local",
            FilesRegion::Remote => "remote",
            FilesRegion::Toolbar => "toolbar",
            FilesRegion::Queue => "queue",
            FilesRegion::QueueButtons => "queue-buttons",
        }
    }

    /// The region's **next** one, and the one before it.
    ///
    /// The walk **wraps**: a person who walks past the last region and
    /// presses `Tab` again is back at the first, and a walk that stopped at
    /// the end would leave the regions after it unreachable without a mouse.
    pub fn step(self, back: bool) -> FilesRegion {
        let order = FilesRegion::ORDER;
        let index = order.iter().position(|region| *region == self).unwrap_or(0);
        let next = if back {
            (index + order.len() - 1) % order.len()
        } else {
            (index + 1) % order.len()
        };
        order[next]
    }
}

/// A path field that has the keyboard: its text, the caret and the selection,
/// the last two in characters.
pub type PathEdit = (String, usize, Option<(usize, usize)>);

/// How one row differs from the other pane's folder: the painter tints the
/// row by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareMark {
    /// The name is only in this pane.
    Only,
    /// The name is in both and this one was modified later.
    Newer,
    /// The name is in both and they differ some other way (or this one is
    /// the older of the two).
    Different,
}

/// The result of *Compare* on the Files page: the marks of each pane's rows
/// by name, and the folders they were made for (the marks are dropped from
/// the page when either folder changes).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CompareState {
    /// The local folder compared.
    pub local_path: String,
    /// The remote folder compared.
    pub remote_path: String,
    /// The local rows' marks, by name.
    pub local: std::collections::BTreeMap<String, CompareMark>,
    /// The remote rows' marks, by name.
    pub remote: std::collections::BTreeMap<String, CompareMark>,
}

impl CompareState {
    /// The status line of one pane: *N different · M only here*.
    pub fn line(&self, side: PaneSide) -> String {
        let marks = match side {
            PaneSide::Local => &self.local,
            PaneSide::Remote => &self.remote,
        };
        let only = marks.values().filter(|m| **m == CompareMark::Only).count();
        let different = marks.len() - only;
        emuterra_session::tr!(
            "files-compare.status",
            "different" => &different.to_string(),
            "only" => &only.to_string(),
        )
    }
}

/// One row of the **Files page**.
///
/// The three **columns** the pane's own model has: the name, the size and
/// when it changed.
///
/// The size and the date are **words** and not numbers, and the reason is the
/// painter's: a list view measures its cells, and a cell that was measured as
/// a number would be measured as a number's **width**. The words are made
/// **once**, where the zone is known, and not once per frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilesPageRow {
    /// The entry's own name.
    pub name: String,
    /// Its size, in the shortest spelling that is still true.
    pub size: String,
    /// When it changed — the local date.
    pub modified: String,
    /// Whether the person **selected** this row.
    ///
    /// The selection is the pane's own, and the page draws it: a row that is
    /// selected and not drawn as selected is a row the person cannot see they
    /// picked.
    pub selected: bool,
    /// What the entry is — the icon that starts the row.
    pub kind: crate::file_pane::EntryKind,
    /// How the row differs from the other pane's folder, while *Compare* is on.
    pub mark: Option<CompareMark>,
}

/// The **Files page**'s own content.
///
/// ## One copy of the facts
///
/// The queue's rows are the **engine's projection**
/// ([`crate::transfer_queue::rows_from_views`]), and the page draws them as
/// they are — it keeps **no** second copy of a task's state, because a page
/// that kept one could disagree with the engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilesPage {
    /// The local pane's folder.
    pub local_path: String,
    /// The remote pane's folder.
    pub remote_path: String,
    /// The remote pane's **alias** — the session's identity, and not the
    /// tab's title.
    ///
    /// It is drawn in front of the folder, so the page says **which host** it
    /// is looking at.
    pub remote_alias: Option<String>,
    /// The remote pane's **location** — `demo:/incoming`.
    ///
    /// The alias and the folder, and the folder the terminal reported when
    /// the pane's own path is the protocol's `.` — a location is always a
    /// place a person can go to.
    pub remote_location: String,
    /// The local pane's rows: all of them, or the ones on the screen from
    /// [`Self::local_offset`] on.
    pub local: Vec<FilesPageRow>,
    /// The remote pane's rows, the same way.
    pub remote: Vec<FilesPageRow>,
    /// The position in the folder of the first row of [`Self::local`].
    pub local_offset: usize,
    /// The position in the folder of the first row of [`Self::remote`].
    pub remote_offset: usize,
    /// How many entries the local folder lists.
    pub local_total: usize,
    /// How many entries the remote folder lists.
    pub remote_total: usize,
    /// Which pane the keyboard is in.
    pub focus: PaneSide,
    /// Which **region** of the page has the keyboard.
    ///
    /// The region's own fact and not the pane's: the page has five regions
    /// and the keyboard walks them with `Tab`, so the pane the keyboard is in
    /// and the region it is in are two different facts.
    pub region: FilesRegion,
    /// Which of the focused **region's** buttons has the keyboard.
    ///
    /// `0` in the regions that have no buttons.
    pub button: usize,
    /// The local pane's cursor — the row the keyboard is on, as an **absolute**
    /// position in `local` (the same index space as `Hit::FilesRow`, never
    /// relative to the scroll).
    pub local_cursor: Option<usize>,
    /// The remote pane's cursor.
    pub remote_cursor: Option<usize>,
    /// The queue's rows, in the engine's order.
    ///
    /// The **rows** and not their sentences: a row carries its **id**, and the
    /// id is what the queue's own buttons act on (the chosen row).
    pub queue: std::sync::Arc<Vec<QueueRow>>,
    /// The **questions** the rows ask — one per row whose destination is
    /// there already.
    pub questions: Vec<RowQuestion>,
    /// The **offer** the page's bar shows.
    pub offer: Vec<String>,
    /// The unique journal tasks offered as actionable rows.
    pub offer_tasks: Vec<emuterra_transfer::journal::JournalTask>,
    /// The selected task's `(id, resolved target)`, highlighted for Resume or Cancel.
    pub chosen_offer: Option<(String, String)>,
    /// The aggregate line under the queue.
    pub aggregate: String,
    /// The local pane's *Compare* status line; empty when Compare is off.
    pub local_compare: String,
    /// The remote pane's *Compare* status line; empty when Compare is off.
    pub remote_compare: String,
    /// Whether the remote side is there at all.
    ///
    /// A page that said *"this directory is empty"* about a directory that was
    /// never read would be the lie the table exists to stop.
    pub remote_available: bool,
    /// The **local pane**'s empty state — and `None` when the pane has rows.
    ///
    /// The **table's** words (`empty_states::EMPTY_STATES`), and not a
    /// sentence of the page's own: a list that says *"nothing to choose from"*
    /// is the defect the table exists to stop, and a page that wrote a second
    /// sentence beside it would be that defect again.
    pub local_empty: Option<crate::chrome::EmptyState>,
    /// The **remote pane**'s empty state — and `None` when the pane has rows.
    pub remote_empty: Option<crate::chrome::EmptyState>,
    /// The remote pane's **failed listing** as a block (title, reason, remedy,
    /// Retry, Details), or `None`. When it is `Some` the pane shows it in the
    /// rows' place.
    pub remote_fault: Option<crate::file_state::StateBlock>,
    /// Whether that block's **Details** are open.
    pub remote_details_open: bool,
    /// How far the wait for the remote listing has got.
    pub remote_load: crate::file_state::LoadPhase,
    /// Whether the remote pane, which has **no old rows**, draws skeleton rows
    /// (a listing waited for more than a second).
    pub remote_skeleton: bool,
    /// The remote pane's status line while a listing is slow: *Still waiting
    /// for host*. Empty otherwise.
    pub remote_status: String,
    /// How far the wait for the **local** listing has got.
    pub local_load: crate::file_state::LoadPhase,
    /// Whether the local pane, which has **no old rows**, draws skeleton rows
    /// (a listing waited for more than a second).
    pub local_skeleton: bool,
    /// The **queue's** empty state — and `None` when the queue has rows.
    pub queue_empty: Option<crate::chrome::EmptyState>,
    /// The local path field while it **has the keyboard**: text, caret and
    /// selection (characters). `None` when it is only showing the folder.
    pub local_path_edit: Option<PathEdit>,
    /// The remote path field while it has the keyboard.
    pub remote_path_edit: Option<PathEdit>,
    /// The first row of the local list that is shown (the pane's own scroll).
    pub local_scroll: usize,
    /// The first row of the remote list that is shown.
    pub remote_scroll: usize,
    /// The first queue row that is shown.
    pub queue_scroll: usize,
    /// The local pane's share of the width, in thousandths (the splitter).
    pub split_permille: u32,
    /// How many rows the queue table shows (its dragged height).
    pub queue_lines: u32,
    /// The batches that are open (their files shown).
    pub queue_open: std::collections::BTreeSet<u64>,
    /// The speed limit in KiB/s (`0` = none).
    pub speed_kib: u64,
    /// `transfer.when_done`.
    pub when_done: String,
    /// The queue row the person chose (its engine id), drawn highlighted.
    pub queue_chosen: Option<u64>,
    /// The **remembered** width of each column of the local pane, in cells.
    ///
    /// The widths are the **minimum** a column is drawn with: a column that
    /// was wide keeps that width, and a column whose content needs more room
    /// still gets it.
    pub local_widths: Vec<u32>,
    /// The remembered width of each column of the remote pane.
    pub remote_widths: Vec<u32>,
    /// The remembered width of each data column of the queue table (see
    /// `QUEUE_COL_KEYS`), `0` = the layout's own width.
    pub queue_widths: Vec<u32>,
    /// The local pane's sort — the column and the direction — as the header
    /// shows it (the arrow).
    pub local_sort: Option<(crate::file_pane::SortColumn, bool)>,
    /// The remote pane's sort.
    pub remote_sort: Option<(crate::file_pane::SortColumn, bool)>,
    /// The columns the local pane shows, in order (Name is always first).
    pub local_cols: Vec<crate::sidebar_columns::Column>,
    /// The columns the remote pane shows.
    pub remote_cols: Vec<crate::sidebar_columns::Column>,
    /// The pane whose path drop-down is open, if one is.
    pub path_menu: Option<PaneSide>,
    /// The reason the remote pane refused a typed path, drawn in the pane's
    /// status line (a row that is always there, so nothing moves).
    pub path_error: Option<String>,
}

/// The columns the Files page offers: the page's rows know these four.
pub const PAGE_COLUMNS: [crate::sidebar_columns::Column; 4] = [
    crate::sidebar_columns::Column::Name,
    crate::sidebar_columns::Column::Size,
    crate::sidebar_columns::Column::Modified,
    crate::sidebar_columns::Column::Type,
];

/// Whether the queue's own button `key` would **do something** now.
///
/// The buttons act on the chosen row (and the resume offer): a button that
/// would do nothing is drawn disabled, and its click is refused. Pause needs
/// a moving or waiting row, Resume a **paused** one (never a cancelled one),
/// Cancel a row that is not over, and the trash a transfer that can still be
/// stopped or an offer to forget.
pub fn queue_button_enabled(
    key: &str,
    rows: &[QueueRow],
    chosen: Option<u64>,
    offer_chosen: bool,
    offers: bool,
) -> bool {
    let chosen = chosen.and_then(|id| rows.iter().find(|row| row.id == id));
    match key {
        PAUSE => chosen.is_some_and(|row| row.state.is_active()),
        RESUME => offer_chosen || chosen.is_some_and(|row| row.state == QueueState::Paused),
        crate::file_ops_dialog::CANCEL => {
            offer_chosen || chosen.is_some_and(|row| !row.state.is_finished())
        }
        CANCEL_ALL => offers || rows.iter().any(|row| !row.state.is_finished()),
        MOVE_UP | MOVE_DOWN => chosen.is_some_and(|row| row.state == QueueState::Queued),
        PAUSE_ALL => rows.iter().any(|row| row.state.is_active()),
        RESUME_ALL => rows.iter().any(|row| row.state == QueueState::Paused),
        _ => true,
    }
}

impl FilesTab {
    /// [`queue_button_enabled`] for the tab's own state.
    pub fn queue_button_enabled(&self, key: &str) -> bool {
        queue_button_enabled(
            key,
            self.queue.rows(),
            self.chosen,
            self.selected_resume_offer().is_some(),
            !self.offer_tasks.is_empty(),
        )
    }
}

impl FilesPage {
    /// [`queue_button_enabled`] for the page's state.
    pub fn queue_button_enabled(&self, key: &str) -> bool {
        queue_button_enabled(
            key,
            &self.queue,
            self.queue_chosen,
            self.chosen_offer.is_some(),
            !self.offer_tasks.is_empty(),
        )
    }
}

/// The settings the **Files tab** reads.
///
/// The keys are read through the schema, and this is their **first product
/// reader**: `sftp.transfer_mode` had none before.
///
/// ## The one key that is **not** here
///
/// `sftp.download_dir` — where a download lands — is **not** in this
/// struct, and it is not in the tab either. The key is read by the **one**
/// thing that decides where a download goes: the **window's own image** of
/// the settings, at the moment the OS's Save dialog is put up. A copy of the
/// key taken when the tab was built is a **snapshot**, and a snapshot answers
/// a question about the folder the person had *then*.
#[derive(Debug, Clone)]
pub struct FilesSettings {
    /// `sftp.transfer_mode` — `binary` or `ascii`.
    pub mode: TransferMode,
    /// `sftp.copy_mode` — what happens when the destination is there.
    pub copy_mode: CopyMode,
    /// `transfer.show_throughput` — whether the aggregate line carries the
    /// throughput.
    pub show_throughput: bool,
    /// `sftp.hidden_files` — whether the hidden entries are shown.
    pub hidden_files: bool,
    /// `sftp.default_sort` — the column the listing is sorted by.
    pub default_sort: String,
    /// `sftp.show_owner` — whether the owner column is shown.
    pub show_owner: bool,
    /// `sftp.view_mode` — how the listing is drawn.
    pub view_mode: String,
    /// `sftp.local_start_dir` — the folder the local pane starts in.
    pub local_start_dir: String,
    /// `sftp.remote_start_dir` — the folder the remote pane starts in when
    /// the session does not say.
    pub remote_start_dir: String,
}

impl Default for FilesSettings {
    /// The **schema's** defaults — read out of the schema and not written
    /// out here.
    fn default() -> FilesSettings {
        FilesSettings::from_settings(&emuterra_session::Settings::default())
    }
}

impl FilesSettings {
    /// The settings, read out of the schema.
    pub fn from_settings(settings: &Settings) -> FilesSettings {
        FilesSettings {
            mode: TransferMode::from_settings(settings),
            copy_mode: CopyMode::from_settings(settings),
            show_throughput: settings.bool_or_default("transfer.show_throughput"),
            hidden_files: settings.bool_or_default("sftp.hidden_files"),
            default_sort: settings
                .str_or_default("sftp.default_sort")
                .trim()
                .to_string(),
            show_owner: settings.bool_or_default("sftp.show_owner"),
            view_mode: settings.str_or_default("sftp.view_mode").trim().to_string(),
            local_start_dir: settings
                .str_or_default("sftp.local_start_dir")
                .trim()
                .to_string(),
            remote_start_dir: settings
                .str_or_default("sftp.remote_start_dir")
                .trim()
                .to_string(),
        }
    }

    /// The pane the settings describe — the **same** pane model the SFTP
    /// side tab uses.
    pub fn pane(&self) -> FilePane {
        let mut pane = FilePane::new();
        pane.set_show_hidden(self.hidden_files);
        pane.set_sort_column(crate::file_pane::SortColumn::parse(&self.default_sort));
        pane.set_show_owner(self.show_owner);
        pane.set_view_mode(crate::file_pane::ViewMode::parse(&self.view_mode));
        pane
    }
}

/// The **Files tab**: a local pane, a remote pane and the queue between them.
#[derive(Debug, Clone)]
pub struct FilesTab {
    /// The pane of this machine.
    pub local: FilePane,
    /// The pane of the server.
    pub remote: FilePane,
    /// The queue of the transfers.
    pub queue: TransferQueue,
    /// The folder the local pane is in.
    pub local_path: PathBuf,
    /// Whether the **local** folder has to be read again.
    ///
    /// The one local pane is every host's destination, so a transfer that
    /// finished on a host the person is **not** looking at can still have
    /// landed a file here — and walking the disk on that frame, for a folder
    /// nobody is looking at, is work the window avoids. The
    /// completion marks the folder stale; the page reads it again when it is
    /// opened.
    pub local_stale: bool,
    /// When the local listing being waited for was asked.
    ///
    /// `None` when the pane is not waiting: the listing has arrived (or
    /// failed), or nothing was asked yet. The pane reads the wait's age the
    /// same way the remote pane does (`LoadPhase`).
    pub local_listing_since: Option<std::time::Instant>,
    /// The request id of the local listing the pane is waiting for (CODE-A-9).
    ///
    /// A listing answer carries its id, and an answer whose id is not this
    /// one is for a folder the person already left: it is dropped.
    pub local_request: u64,
    /// Whether the local listing being waited for is the **same folder** read
    /// again (keep the rows still there chosen) rather than a new folder.
    pub local_listing_same: bool,
    /// The folder the remote pane is in.
    pub remote_path: String,
    /// The **alias** of the remote side — the session's identity, and not the
    /// tab's title.
    ///
    /// The location the page shows is `alias:/folder`, and a title is a thing
    /// a person may change: a remote location that followed a rename would
    /// name a host that is not there.
    pub remote_alias: Option<String>,
    /// The working directory the **terminal** reported, when it reported one.
    ///
    /// It is the folder the pane's `.` stands for, and the window's own fact
    /// — the pane does not know it.
    pub remote_cwd: Option<String>,
    /// Which pane the keyboard is in.
    pub focus: PaneSide,
    /// Which **region** of the page has the keyboard.
    ///
    /// The page's **own** fact: the five regions are the page's, and the
    /// window asks the page where the keyboard is — the same way the page's
    /// panes are the page's own model.
    pub region: FilesRegion,
    /// Which of the focused **region's** buttons has the keyboard.
    ///
    /// `0` in the regions that have no buttons.
    pub button: usize,
    /// How the bytes are treated on the way.
    pub mode: TransferMode,
    /// What happens when the destination is there.
    pub copy_mode: CopyMode,
    /// What the **local** listing is doing: a read in flight is `Loading`
    /// (the worker reads the folder, CODE-A-9), a failed read is `Failed`,
    /// and a finished one is `Ready`.
    pub local_state: ListingState,
    /// What the **remote** listing is doing — the SFTP side tab's own fact,
    /// mirrored here.
    pub remote_state: ListingState,
    /// The remote listing's failure, as a block, while it has failed.
    pub remote_fault: Option<crate::file_state::StateBlock>,
    /// When the remote listing being waited for was asked.
    pub remote_listing_since: Option<std::time::Instant>,
    /// Whether the remote failure block's **Details** are open.
    pub remote_details_open: bool,
    /// The **row of the queue the buttons act on**, by its own id.
    ///
    /// The panel's list is rebuilt on every change (a pause, a resume), and a
    /// rebuilt list starts on its first row — so the person's *Resume* acted
    /// on another transfer than the one they had clicked. The **id** and not
    /// the index survives the rebuild: the rows keep their identities, and a
    /// row that is gone is a row the buttons have nothing to act on.
    pub chosen: Option<u64>,
    /// Whether the session has a remote side at all.
    ///
    /// A Files tab opened with a local session has nothing to list on the
    /// right, and saying *"this directory is empty"* about a directory that
    /// was never read is the lie the table exists to stop: the remote pane
    /// says there is no remote side, in the SFTP tab's own words.
    pub remote_available: bool,
    /// The state of the session's **remote side**: local, still connecting, or
    /// a remote one that is not connected (its connect failed or it ended).
    ///
    /// The remote pane says that, and not "no remote side".
    pub remote_side: RemoteSide,
    /// Which of the **answers** of the chosen row's question has the
    /// keyboard.
    ///
    /// `0` when the chosen row asks nothing.
    pub answer_index: usize,
    /// The sequence that **sorts** the listing of the pane the keyboard is in
    /// — `sftp.sort_key`.
    ///
    /// The column headings had **no keyboard door**: the click sorted the
    /// pane and the sort was remembered, and the headings were reachable with
    /// the mouse only. The key is the **page's own**, and it is read when the
    /// page is opened — the same moment the page's other keys are read.
    pub sort_key: Option<crate::app::Binding>,
    /// The **questions** the queue's rows ask.
    ///
    /// A question is the window's own fact and not the engine's: the engine
    /// has no conflicts — it moves bytes and verifies them — and the question
    /// is asked **before** the first byte moves.
    ///
    /// The **answer** is the row's own, and the next row asks again: the
    /// global key `sftp.copy_mode` is the **default** and not a lock.
    pub questions: Vec<RowQuestion>,
    /// What each planned row was, so that it can be **retried**. A row the
    /// engine has taken carries its own source, destination and host.
    pub retry_plans: Vec<RetryPlan>,
    /// The **offer** the page's bar shows.
    ///
    /// The tasks the **journal** offers at start-up. They are **not** queue
    /// rows: a task that was running when the window was killed is offered,
    /// and the program does not resume it for the person.
    pub offer: Vec<String>,
    /// The unique journal tasks offered as actionable rows.
    pub offer_tasks: Vec<emuterra_transfer::journal::JournalTask>,
    /// The selected task's `(id, resolved target)` from the resume offers.
    pub chosen_offer: Option<(String, String)>,
    /// The first queue row shown in the Transfers area (its own scroll).
    pub queue_scroll: usize,
    /// How many listing rows have been formatted for the page so far.
    pub formatted_rows: std::cell::Cell<u64>,
    /// The highest planned row id handed out.
    last_planned_id: u64,
    /// The result of *Compare*, until Esc clears it or a folder changes.
    pub compare: Option<CompareState>,
    /// The local pane's share of the page's width, in thousandths — where the
    /// splitter stands, remembered.
    pub split_permille: u32,
    /// How many rows the queue table shows — its height, dragged and
    /// remembered.
    pub queue_lines: u32,
    /// The batches whose files are shown under their row (the disclosure).
    pub queue_open: std::collections::BTreeSet<u64>,
    /// The speed limit in KiB/s as the queue's menu shows it (`0` = none).
    pub speed_kib: u64,
    /// `transfer.when_done`, as the queue's menu shows it.
    pub when_done: String,
    /// The **remembered** width of each column of the local pane, in cells.
    ///
    /// The widths are the **minimum** a column is drawn with: a column that
    /// was wide keeps that width, and a column whose content needs more room
    /// still gets it.
    pub local_widths: Vec<u32>,
    /// The remembered width of each column of the remote pane.
    pub remote_widths: Vec<u32>,
    /// The remembered width of each data column of the queue table (see
    /// `QUEUE_COL_KEYS`), `0` = the layout's own width.
    pub queue_widths: Vec<u32>,
    /// The columns the local pane shows (`sftp.columns_page`, or the choice in
    /// the state file).
    pub local_cols: Vec<crate::sidebar_columns::Column>,
    /// The columns the remote pane shows.
    pub remote_cols: Vec<crate::sidebar_columns::Column>,
}

impl FilesTab {
    /// Selects one journal offer by its visible row index.
    pub fn select_resume_offer(&mut self, index: usize) -> bool {
        let Some(task) = self.offer_tasks.get(index) else {
            return false;
        };
        self.chosen_offer = Some((task.id.clone(), task.target.clone()));
        true
    }

    /// The exact journal task selected for Resume or Cancel.
    pub fn selected_resume_offer(&self) -> Option<&emuterra_transfer::journal::JournalTask> {
        let (id, target) = self.chosen_offer.as_ref()?;
        self.offer_tasks
            .iter()
            .find(|task| task.id == *id && task.target == *target)
    }

    /// Remembers the plans of queued rows so that they can be retried.
    ///
    /// A plan replaces an older one of the same row, and the list is bounded
    /// to [`RETRY_PLANS_MAX`] entries: a long-lived window queues thousands of
    /// files and must not keep every plan it has ever seen.
    pub fn remember_retry_plans(&mut self, plans: Vec<RetryPlan>) {
        let new: std::collections::HashSet<u64> = plans.iter().map(|plan| plan.id).collect();
        self.retry_plans.retain(|plan| !new.contains(&plan.id));
        self.retry_plans.extend(plans);
        self.prune_retry_plans();
    }

    /// The retry plan of a row.
    pub fn retry_plan_for(&self, id: u64) -> Option<RetryPlan> {
        self.retry_plans.iter().find(|plan| plan.id == id).cloned()
    }

    /// Drops the retry plans of rows that are done or no longer in the queue
    /// and bounds the remaining list to [`RETRY_PLANS_MAX`] entries.
    pub fn prune_retry_plans(&mut self) {
        let live: std::collections::HashSet<u64> = self
            .queue
            .rows()
            .iter()
            .filter(|row| row.state != QueueState::Done)
            .map(|row| row.id)
            .collect();
        self.retry_plans.retain(|plan| live.contains(&plan.id));
        let overflow = self.retry_plans.len().saturating_sub(RETRY_PLANS_MAX);
        if overflow > 0 {
            self.retry_plans.drain(0..overflow);
        }
    }

    /// A Files tab with two panes, built from the settings.
    ///
    /// The panes are the **same model** the SFTP side tab uses, so
    /// `sftp.hidden_files`, `sftp.default_sort`, `sftp.show_owner` and
    /// `sftp.view_mode` decide what both of them show.
    pub fn from_settings(settings: &FilesSettings) -> FilesTab {
        FilesTab {
            local: settings.pane(),
            remote: settings.pane(),
            queue: TransferQueue::with_throughput(settings.show_throughput),
            local_path: PathBuf::new(),
            local_stale: false,
            local_listing_since: None,
            local_request: 0,
            local_listing_same: false,
            remote_path: String::new(),
            remote_alias: None,
            remote_cwd: None,
            focus: PaneSide::Local,
            region: FilesRegion::Local,
            button: 0,
            mode: settings.mode,
            copy_mode: settings.copy_mode,
            local_state: ListingState::Ready,
            remote_state: ListingState::Ready,
            remote_fault: None,
            remote_listing_since: None,
            remote_details_open: false,
            remote_available: false,
            remote_side: RemoteSide::Local,
            chosen: None,
            answer_index: 0,
            sort_key: None,
            questions: Vec::new(),
            retry_plans: Vec::new(),
            offer: Vec::new(),
            offer_tasks: Vec::new(),
            chosen_offer: None,
            queue_scroll: 0,
            formatted_rows: Default::default(),
            last_planned_id: 0,
            compare: None,
            split_permille: 500,
            queue_lines: 4,
            queue_open: std::collections::BTreeSet::new(),
            speed_kib: 0,
            when_done: String::new(),
            local_widths: Vec::new(),
            remote_widths: Vec::new(),
            queue_widths: Vec::new(),
            local_cols: PAGE_COLUMNS.to_vec(),
            remote_cols: PAGE_COLUMNS.to_vec(),
        }
    }

    /// Asks the **conflict** question for the transfers whose destination is
    /// there already, and returns the transfers that go **now**.
    ///
    /// ## The mode is the **default**, not a lock
    ///
    /// With `sftp.copy_mode = prompt` every conflicting transfer asks, and
    /// the answers are **per row**: a person who answered one row has not
    /// answered the next one. A mode that is not
    /// **prompt** has no question to ask, so it answers itself and the
    /// transfer goes at once.
    ///
    /// The **ids** are the queue's own rows' ids, in the plan's order: the
    /// question names the row that asks, and a question with no row is a
    /// question nobody can answer.
    ///
    /// ## A **folder** is **merged**, not refused
    ///
    /// A folder whose name is there already is not a file that is there
    /// already: it is a **tree** that is merged into the one that is there.
    /// The files that are only in the source are **added**, and the files
    /// that are on **both** sides follow the person's own choice — the
    /// **overwrite** replaces them and the **skip** leaves them as they
    /// are. Nothing on the target is ever removed.
    /// Asks the rows of a plan that belongs to **the session showing now**.
    ///
    /// The plan of a key press or of a page button is asked here: nothing is
    /// delayed, so nothing has to be remembered, and the session is whatever
    /// the person is looking at.
    pub fn ask_conflicts(
        &mut self,
        mode: CopyMode,
        direction: emuterra_core::transfer::Direction,
        plan: Vec<PlannedTransfer>,
        ids: &[u64],
        destination: &Destination,
    ) -> Vec<(u64, PlannedTransfer, ConflictRule)> {
        self.ask_conflicts_for(mode, direction, plan, ids, destination, None)
    }

    /// Asks the rows of a plan queued **for one session** — the identity every
    /// question carries with it.
    ///
    /// ## Why the question needs the session
    ///
    /// A row that asks is a decision the person has **not** taken yet, and a
    /// late decision is exactly where a delayed operation used to lose its
    /// host: by the time the answer arrives the active tab may be another
    /// machine's, or the tab may be gone. The window resolves the identity at
    /// the answer, cancels the row when the session has closed, and otherwise
    /// starts the engine over the session the plan was made for.
    pub fn ask_conflicts_for(
        &mut self,
        mode: CopyMode,
        direction: emuterra_core::transfer::Direction,
        plan: Vec<PlannedTransfer>,
        ids: &[u64],
        destination: &Destination,
        owner: Option<crate::pane_tree::PaneId>,
    ) -> Vec<(u64, PlannedTransfer, ConflictRule)> {
        let batch_id = ids.first().copied().unwrap_or_default();
        let mut ready = Vec::with_capacity(plan.len());
        for (index, transfer) in plan.into_iter().enumerate() {
            let id = ids.get(index).copied().unwrap_or_default();
            // The **names** are the destination's own: a remote folder's
            // listing, and for a local one the disk as well — its listing may
            // not be read yet, and a file that is there is never replaced
            // without an answer.
            let local = matches!(direction, emuterra_core::transfer::Direction::Download);
            let holds = destination.holds(&transfer.name())
                || (local && std::path::Path::new(&transfer.destination).exists());
            match conflict_outcome_for(holds, mode, &transfer, destination, local) {
                emuterra_viewmodel::queue::ConflictOutcome::Ready { transfer, rule } => {
                    ready.push((id, transfer, rule));
                }
                // The answer was *skip*: nothing is sent for this file.
                emuterra_viewmodel::queue::ConflictOutcome::Skipped => {}
                // The row asks: the transfer waits for the person.
                emuterra_viewmodel::queue::ConflictOutcome::Asks => {
                    let here = self.local_path.to_string_lossy();
                    let (arriving, existing) = match direction {
                        emuterra_core::transfer::Direction::Upload => (
                            facts_of(&self.local, &here, &transfer.source, true),
                            facts_of(
                                &self.remote,
                                &self.remote_path,
                                &transfer.destination,
                                false,
                            ),
                        ),
                        emuterra_core::transfer::Direction::Download => (
                            facts_of(&self.remote, &self.remote_path, &transfer.source, false),
                            facts_of(&self.local, &here, &transfer.destination, true),
                        ),
                    };
                    self.questions.push(RowQuestion {
                        arriving,
                        existing,
                        id,
                        name: transfer.name(),
                        answers: mode.answers(),
                        transfer,
                        direction,
                        owner,
                        apply_to_all: false,
                        batch_id,
                        destination: destination.clone(),
                        local,
                    });
                }
            }
        }
        ready
    }

    /// The **remote** pane's current folder and the names it holds — where an
    /// upload lands.
    pub fn destination_remote(&self) -> Destination {
        Destination {
            folder: self.remote_path.clone(),
            // The **whole** listing and not the pane's shown rows: a hidden
            // file is not shown, and a question about a file that is already
            // there has to see it.
            names: self.remote.entry_names(),
        }
    }

    /// The **local** pane's current folder and the names it holds — where a
    /// download lands.
    pub fn destination_local(&self) -> Destination {
        Destination {
            folder: self.local_path.to_string_lossy().into_owned(),
            // The **whole** listing and not the pane's shown rows, for the
            // reason the remote one's says.
            names: self.local.entry_names(),
        }
    }

    /// Answers one row's question — and **only** that row.
    ///
    /// The question is closed, the decision is taken, and the transfer comes
    /// back — ready to be queued. The **next** row still asks.
    ///
    /// The answer of a **folder** is a **merge**: the **overwrite**
    /// replaces the files that are on both sides, the **skip** leaves them
    /// as they are and adds the ones that are only in the source, and the
    /// **rename** puts the whole tree under another name.
    pub fn answer_question(
        &mut self,
        id: u64,
        answer: ConflictAnswer,
    ) -> Option<(PlannedTransfer, ConflictRule)> {
        let index = self
            .questions
            .iter()
            .position(|question| question.id == id)?;
        let question = self.questions.remove(index);
        // The two answers that need the files' facts.
        match answer {
            ConflictAnswer::OverwriteIfNewer => {
                if question.transfer.is_folder {
                    // A folder is a merge: each file decides for itself.
                    return Some((question.transfer, ConflictRule::OverwriteIfNewer));
                }
                let decision = emuterra_viewmodel::queue::newer_decision(
                    question
                        .arriving
                        .and_then(|entry| entry.modified)
                        .and_then(|m| u64::try_from(m).ok()),
                    question
                        .existing
                        .and_then(|entry| entry.modified)
                        .and_then(|m| u64::try_from(m).ok()),
                );
                return apply_decision(question.transfer, decision)
                    .map(|transfer| (transfer, ConflictRule::Overwrite));
            }
            ConflictAnswer::Resume => {
                let resumable = !question.transfer.is_folder
                    && emuterra_viewmodel::queue::can_resume(
                        question.arriving.map(|entry| entry.size),
                        question.existing.map(|entry| entry.size),
                    );
                let rule = if resumable {
                    ConflictRule::Resume
                } else {
                    ConflictRule::Overwrite
                };
                return Some((question.transfer, rule));
            }
            _ => {}
        }
        // The **mode** is `prompt` here on purpose: the mode was the
        // *default*, and the answer is the row's own. The names a rename has
        // to skip are the **destination's** (CODE-B-3).
        let decision = decide_conflict_for(
            CopyMode::Prompt,
            answer,
            &question.transfer.destination,
            &question.destination,
            question.local,
        );
        // The **skip** of a **folder** is a merge: the tree still goes, and
        // the files that are on both sides are left as they are.
        if decision == ConflictDecision::Skip && question.transfer.is_folder {
            return Some((question.transfer, ConflictRule::Skip));
        }
        apply_decision(question.transfer, decision)
            .map(|transfer| (transfer, ConflictRule::Overwrite))
    }

    /// The question of one row, if it asks one.
    pub fn question_of(&self, id: u64) -> Option<&RowQuestion> {
        self.questions.iter().find(|question| question.id == id)
    }

    /// Toggles whether this question's answer applies to its originating batch.
    pub fn toggle_apply_to_all(&mut self, id: u64) -> bool {
        let Some(question) = self.questions.iter_mut().find(|question| question.id == id) else {
            return false;
        };
        question.apply_to_all = !question.apply_to_all;
        true
    }

    /// Returns the still-pending questions in the same queued batch.
    pub fn batch_question_ids(&self, id: u64) -> Vec<u64> {
        let Some(question) = self.question_of(id) else {
            return Vec::new();
        };
        if !question.apply_to_all {
            return vec![id];
        }
        let batch_id = question.batch_id;
        self.questions
            .iter()
            .filter(|candidate| candidate.batch_id == batch_id)
            .map(|candidate| candidate.id)
            .collect()
    }

    /// Closes one row's question **without** answering it.
    ///
    /// The row of a session that has gone is cancelled rather than sent, and a
    /// cancelled row must stop asking: a question left in the list would be
    /// answered again, by a click or by a key, against whichever session is
    /// showing then.
    pub fn take_question(&mut self, id: u64) -> Option<RowQuestion> {
        let index = self
            .questions
            .iter()
            .position(|question| question.id == id)?;
        Some(self.questions.remove(index))
    }

    /// How far the wait for the **local** listing has got, at `now`.
    ///
    /// The same `LoadPhase` the remote pane reads: the old rows dim at once,
    /// the 2 px bar runs after `BAR_AFTER`, and a pane with no old rows draws
    /// skeleton rows after a second.
    pub fn local_load_phase(&self, now: std::time::Instant) -> crate::file_state::LoadPhase {
        if self.local_state == ListingState::Loading {
            crate::file_state::LoadPhase::of(self.local_listing_since.or(Some(now)), now)
        } else {
            crate::file_state::LoadPhase::Idle
        }
    }

    /// Whether the local pane draws **skeleton rows** at `now`: a listing is
    /// being waited for, there are no old rows to keep, and a second has passed.
    pub fn local_skeleton_at(&self, now: std::time::Instant) -> bool {
        self.local_state == ListingState::Loading
            && self.local.rows().is_empty()
            && crate::file_state::LoadPhase::skeleton_visible(self.local_listing_since, now)
    }

    /// How far the wait for the remote listing has got, at `now`.
    pub fn remote_load_phase(&self, now: std::time::Instant) -> crate::file_state::LoadPhase {
        if self.remote_state == ListingState::Loading {
            crate::file_state::LoadPhase::of(self.remote_listing_since.or(Some(now)), now)
        } else {
            crate::file_state::LoadPhase::Idle
        }
    }

    /// Whether the remote pane draws **skeleton rows** at `now`: a listing is
    /// being waited for, there are no old rows to keep, and a second has passed.
    pub fn remote_skeleton_at(&self, now: std::time::Instant) -> bool {
        self.remote_state == ListingState::Loading
            && self.remote.rows().is_empty()
            && crate::file_state::LoadPhase::skeleton_visible(self.remote_listing_since, now)
    }

    /// The remote pane's status line while the listing is slow, and empty
    /// otherwise: it sits in a row the page reserves, so it moves nothing.
    pub fn remote_status_line(&self, now: std::time::Instant) -> String {
        if self.remote_load_phase(now).is_slow() {
            crate::file_state::still_waiting(self.remote_alias.as_deref())
        } else {
            String::new()
        }
    }

    /// The **page's** content — what the painter draws.
    ///
    /// The rows are the pane's **visible** ones: the row that is drawn and
    /// the row that is clicked have to be the same row, and a virtualised
    /// list's visible rows are the ones on screen.
    pub fn page(&self, elapsed: Duration, zone: crate::clock::ZoneOffset) -> FilesPage {
        let mut page = self.page_without_rows(elapsed);
        self.fill_page_rows(&mut page, zone, 0..usize::MAX, 0..usize::MAX);
        page
    }

    /// Formats the listing rows in the two ranges into `page`.
    pub(crate) fn fill_page_rows(
        &self,
        page: &mut FilesPage,
        zone: crate::clock::ZoneOffset,
        local: std::ops::Range<usize>,
        remote: std::ops::Range<usize>,
    ) {
        let within = |pane: &FilePane, range: std::ops::Range<usize>| {
            let end = range.end.min(pane.rows().len());
            range.start.min(end)..end
        };
        let local = within(&self.local, local);
        let remote = within(&self.remote, remote);
        self.formatted_rows
            .set(self.formatted_rows.get() + (local.len() + remote.len()) as u64);
        page.local_offset = local.start;
        page.remote_offset = remote.start;
        page.local = page_rows(
            &self.local.rows()[local],
            &self.local,
            zone,
            self.live_compare().map(|c| &c.local),
        );
        page.remote = page_rows(
            &self.remote.rows()[remote],
            &self.remote,
            zone,
            self.live_compare().map(|c| &c.remote),
        );
    }

    /// The page's model with the counts of the two folders and none of their
    /// rows: what the layout needs.
    pub(crate) fn page_without_rows(&self, elapsed: Duration) -> FilesPage {
        FilesPage {
            local_path: self.local_path.to_string_lossy().into_owned(),
            remote_path: crate::sftp_pane::remote_folder(
                &self.remote_path,
                self.remote_cwd.as_deref(),
            ),
            remote_alias: self.remote_alias.clone(),
            remote_location: crate::sftp_pane::remote_location(
                self.remote_alias.as_deref(),
                &self.remote_path,
                self.remote_cwd.as_deref(),
            ),
            local: Vec::new(),
            remote: Vec::new(),
            local_offset: 0,
            remote_offset: 0,
            local_total: self.local.rows().len(),
            remote_total: self.remote.rows().len(),
            focus: self.focus,
            region: self.region,
            button: self.button,
            local_cursor: self.local.cursor_pos(),
            remote_cursor: self.remote.cursor_pos(),
            queue: self.queue.shared_rows(),
            questions: self.questions.clone(),
            offer: self.offer.clone(),
            offer_tasks: self.offer_tasks.clone(),
            chosen_offer: self.chosen_offer.clone(),
            aggregate: self.queue.aggregate_line(elapsed),
            local_compare: self
                .live_compare()
                .map(|c| c.line(PaneSide::Local))
                .unwrap_or_default(),
            remote_compare: self
                .live_compare()
                .map(|c| c.line(PaneSide::Remote))
                .unwrap_or_default(),
            remote_available: self.remote_available,
            local_empty: local_empty_state(self),
            local_load: self.local_load_phase(std::time::Instant::now()),
            local_skeleton: self.local_skeleton_at(std::time::Instant::now()),
            remote_empty: if self.remote_fault.is_some() {
                None
            } else {
                remote_empty_state(self)
            },
            remote_fault: self.remote_fault.clone(),
            remote_details_open: self.remote_details_open,
            remote_load: self.remote_load_phase(std::time::Instant::now()),
            remote_skeleton: self.remote_skeleton_at(std::time::Instant::now()),
            remote_status: self.remote_status_line(std::time::Instant::now()),
            queue_empty: queue_empty_state(self),
            local_path_edit: None,
            remote_path_edit: None,
            local_scroll: self.local.scroll(),
            remote_scroll: self.remote.scroll(),
            queue_scroll: self.queue_scroll,
            split_permille: self.split_permille,
            queue_lines: self.queue_lines,
            queue_open: self.queue_open.clone(),
            speed_kib: self.speed_kib,
            when_done: self.when_done.clone(),
            queue_chosen: self.chosen,
            local_widths: self.local_widths.clone(),
            remote_widths: self.remote_widths.clone(),
            queue_widths: self.queue_widths.clone(),
            local_sort: sort_of(&self.local),
            remote_sort: sort_of(&self.remote),
            local_cols: self.local_cols.clone(),
            remote_cols: self.remote_cols.clone(),
            path_menu: None,
            path_error: None,
        }
    }

    /// The *Compare* result, while it still belongs to the folders shown.
    pub fn live_compare(&self) -> Option<&CompareState> {
        let state = self.compare.as_ref()?;
        (state.local_path == self.local_path.to_string_lossy()
            && state.remote_path == self.remote_path)
            .then_some(state)
    }

    /// *Compare*: classifies the two panes' rows by name, size and modified
    /// time with the shared [`emuterra_transfer::compare_listings`] (the
    /// answer `emt sftp HOST compare` prints) and keeps the marks.
    /// Returns the two panes' status lines' counts as `(different, only)`
    /// for the local pane.
    pub fn compare_panes(&mut self) {
        use emuterra_transfer::ListingClass as C;
        let tree_of = |pane: &FilePane| {
            let mut tree = emuterra_transfer::Tree::new();
            for row in pane.rows() {
                let entry = &row.entry;
                let modified = entry.modified.unwrap_or(0);
                let node = if entry.kind.is_dir() {
                    emuterra_transfer::Node::directory(modified)
                } else {
                    emuterra_transfer::Node::file(entry.size, modified)
                };
                tree.insert(entry.name.as_bytes(), node);
            }
            tree
        };
        let diffs =
            emuterra_transfer::compare_listings(&tree_of(&self.local), &tree_of(&self.remote));
        let mut state = CompareState {
            local_path: self.local_path.to_string_lossy().into_owned(),
            remote_path: self.remote_path.clone(),
            ..CompareState::default()
        };
        for diff in diffs {
            let name = String::from_utf8_lossy(&diff.name).into_owned();
            let (left, right) = match diff.class {
                C::OnlyLeft => (Some(CompareMark::Only), None),
                C::OnlyRight => (None, Some(CompareMark::Only)),
                C::LeftNewer => (Some(CompareMark::Newer), Some(CompareMark::Different)),
                C::RightNewer => (Some(CompareMark::Different), Some(CompareMark::Newer)),
                C::Different => (Some(CompareMark::Different), Some(CompareMark::Different)),
            };
            if let Some(mark) = left {
                state.local.insert(name.clone(), mark);
            }
            if let Some(mark) = right {
                state.remote.insert(name, mark);
            }
        }
        self.compare = Some(state);
    }

    /// The pane of one side.
    pub fn pane(&self, side: PaneSide) -> &FilePane {
        match side {
            PaneSide::Local => &self.local,
            PaneSide::Remote => &self.remote,
        }
    }

    /// The pane of one side, to change.
    pub fn pane_mut(&mut self, side: PaneSide) -> &mut FilePane {
        match side {
            PaneSide::Local => &mut self.local,
            PaneSide::Remote => &mut self.remote,
        }
    }

    /// The **selected** entries of the focused pane, as names.
    pub fn selection(&self, side: PaneSide) -> Vec<String> {
        let pane = self.pane(side);
        pane.rows()
            .iter()
            .filter(|row| pane.is_selected(row.id))
            .map(|row| row.entry.name.clone())
            .collect()
    }

    /// The plan `F5` makes: the selection of one pane, copied to the other.
    ///
    /// A **folder** is copied as a **tree**.
    ///
    /// The names are the pane's own and they came from a **server**, so the
    /// ones that may not become a path component are **refused** — with a
    /// reason, in [`FilesTab::plan_copy_refusals`] — and the rest are
    /// copied. The rule is [`emuterra_core::copy`]'s, because the command
    /// line's `cp` must answer the same question the same way.
    pub fn plan_copy(&self, side: PaneSide) -> Vec<PlannedTransfer> {
        self.plan_copy_both(side).0
    }

    /// The names `F5`'s plan **refused**, and why.
    ///
    /// The refusals are kept and not flattened: a person who selected five
    /// files and one of them cannot be copied is told which one.
    pub fn plan_copy_refusals(&self, side: PaneSide) -> Vec<String> {
        self.plan_copy_both(side).1
    }

    /// The plan of a **paste**: the clipboard's paths into the pane the
    /// keyboard is in.
    ///
    /// The **direction** is the pane the keyboard is in: the paths are
    /// **remote** ones and the copy is a **download** when the local pane has
    /// the keyboard, and they are **local** ones and the copy is an
    /// **upload** when the remote pane has it.
    pub fn plan_paste(&self, sources: &[String], side: PaneSide) -> PastePlan {
        let directory = match side {
            PaneSide::Local => self.local_path.to_string_lossy().into_owned(),
            PaneSide::Remote => self.remote_path.clone(),
        };
        let plan = emuterra_core::copy::plan_into(sources, &directory);
        PastePlan {
            transfers: plan
                .pairs
                .iter()
                .map(|pair| PlannedTransfer {
                    source: pair.source.clone(),
                    destination: pair.destination.clone(),
                    is_folder: false,
                    files: None,
                })
                .collect(),
            refusals: plan.refusals,
        }
    }

    /// The plan `F5` makes, and the names it refused.
    fn plan_copy_both(&self, side: PaneSide) -> (Vec<PlannedTransfer>, Vec<String>) {
        let pane = self.pane(side);
        let (source_dir, destination_dir) = match side {
            PaneSide::Local => (
                self.local_path.to_string_lossy().into_owned(),
                self.remote_path.clone(),
            ),
            PaneSide::Remote => (
                self.remote_path.clone(),
                self.local_path.to_string_lossy().into_owned(),
            ),
        };
        let mut transfers = Vec::new();
        let mut refusals = Vec::new();
        for row in pane.rows().iter().filter(|row| pane.is_selected(row.id)) {
            let source = match emuterra_core::copy::destination_path(&source_dir, &row.entry.name) {
                Ok(path) => path,
                Err(reason) => {
                    refusals.push(reason.to_string());
                    continue;
                }
            };
            let destination =
                match emuterra_core::copy::destination_path(&destination_dir, &row.entry.name) {
                    Ok(path) => path,
                    Err(reason) => {
                        refusals.push(reason.to_string());
                        continue;
                    }
                };
            transfers.push(PlannedTransfer {
                source,
                destination,
                is_folder: row.entry.kind.is_dir(),
                files: None,
            });
        }
        (transfers, refusals)
    }

    /// Enqueues the plan: a row per transfer, waiting.
    pub fn enqueue(&mut self, plan: Vec<PlannedTransfer>) -> usize {
        self.enqueue_ids(plan).len()
    }

    /// Enqueues the plan and hands back the **planned rows' ids**.
    ///
    /// The window needs the ids to tell the engine which rows it took over:
    /// a plan is the window's row until the engine has a task for it, and
    /// the worker's `Taken` answer is the one that says the two are one.
    pub fn enqueue_ids(&mut self, plan: Vec<PlannedTransfer>) -> Vec<u64> {
        // The rows' ids **continue** the queue's own numbering: a row that
        // could name a row that is already there would be a row two
        // transfers share.
        //
        // The numbering is the **planned** one — `PLANNED_ID_BASE` and up —
        // and not the engine's: the engine names its own tasks with a
        // counter that starts at **one**, so a planned row that carried `1`
        // would be the **same row** as the engine's first task, and the plan
        // would be overwritten by the transfer that happens to carry the
        // same number.
        //
        // They continue after the **highest** planned id still in the queue,
        // not after the count of rows: after a *Remove* the count went down
        // and the next plan took the id of a row that was still there.
        let highest = self
            .queue
            .rows()
            .iter()
            .map(|row| row.id)
            .filter(|id| *id > PLANNED_ID_BASE)
            .max()
            .unwrap_or(PLANNED_ID_BASE);
        // Never one that was handed out before: a move and a question are
        // kept by it after the engine has taken the row away.
        let first = highest
            .max(PLANNED_ID_BASE + self.queue.rows().len() as u64)
            .max(self.last_planned_id)
            + 1;
        self.last_planned_id = first + plan.len() as u64 - u64::from(!plan.is_empty());
        let mut ids = Vec::with_capacity(plan.len());
        for (index, transfer) in plan.into_iter().enumerate() {
            let id = first + index as u64;
            self.queue.push(QueueRow {
                id,
                name: transfer.name(),
                done: 0,
                total: 0,
                state: QueueState::Queued,
                ascii: self.mode.is_ascii(),
                note: if transfer.is_folder {
                    Some(transfer.text())
                } else {
                    None
                },
                host: None,
                details: None,
            });
            ids.push(id);
        }
        ids
    }

    /// The chosen row of the **queue** — the one the buttons act on.
    pub fn chosen_transfer(&self, selected: Option<usize>) -> Option<&QueueRow> {
        let index = selected?;
        self.queue.rows().get(index)
    }

    /// Pauses the chosen transfer.
    ///
    /// The queue's own state is changed **and** the answer is the sentence
    /// the status strip shows — a panel that changed nothing and said
    /// nothing would be a panel that lies. The sentence is the
    /// **catalogue's**.
    /// Removes the rows that are finished and need nothing more from the
    /// person: the done ones and the cancelled ones (the dock's *Clear
    /// finished*). A **failed** row stays until it is retried or removed — it
    /// carries a reason the person has not acted on.
    pub fn clear_done(&mut self) -> usize {
        self.clear_done_ids().len()
    }

    /// [`Self::clear_done`], answering the ids of the rows it removed — the
    /// ones the workers must forget as well.
    pub fn clear_done_ids(&mut self) -> Vec<u64> {
        let ids: Vec<u64> = self
            .queue
            .rows()
            .iter()
            .filter(|row| matches!(row.state, QueueState::Done | QueueState::Cancelled))
            .map(|row| row.id)
            .collect();
        for id in &ids {
            self.queue.remove(*id);
        }
        self.prune_retry_plans();
        ids
    }

    /// Whether the chosen row can be paused (it is moving or waiting).
    pub fn can_pause_chosen(&self, selected: Option<usize>) -> bool {
        self.chosen_transfer(selected)
            .is_some_and(|row| row.state.is_active())
    }

    /// Whether the chosen row can be resumed: **paused only**. A cancelled
    /// row is over and comes back only through an explicit retry.
    pub fn can_resume_chosen(&self, selected: Option<usize>) -> bool {
        self.chosen_transfer(selected)
            .is_some_and(|row| row.state == QueueState::Paused)
    }

    pub fn pause_chosen(&mut self, selected: Option<usize>) -> String {
        let Some(row) = self.chosen_transfer(selected).cloned() else {
            return tr!("transfer-queue.no-transfer-chosen");
        };
        if !row.state.is_active() {
            return tr!("transfer-queue.cannot-pause", "name" => &row.name);
        }
        self.chosen = Some(row.id);
        self.set_state(row.id, QueueState::Paused);
        tr!("transfer-queue.paused-note", "name" => &row.name)
    }

    /// Starts the chosen transfer again.
    pub fn resume_chosen(&mut self, selected: Option<usize>) -> String {
        let Some(row) = self.chosen_transfer(selected).cloned() else {
            return tr!("transfer-queue.no-transfer-chosen");
        };
        if row.state != QueueState::Paused {
            return tr!("transfer-queue.cannot-resume", "name" => &row.name);
        }
        self.chosen = Some(row.id);
        self.set_state(row.id, QueueState::Queued);
        tr!("transfer-queue.started-again", "name" => &row.name)
    }

    /// Stops the chosen transfer — and **only** it.
    ///
    /// The other rows are left exactly as they were: a cancel that took the
    /// others with it would be the "cancel all" button, and there is one.
    pub fn cancel_chosen(&mut self, selected: Option<usize>) -> String {
        let Some(row) = self.chosen_transfer(selected).cloned() else {
            return tr!("transfer-queue.no-transfer-chosen");
        };
        // A transfer that is already over has nothing to cancel, and saying
        // "cancelled" about one that finished would be false.
        if matches!(
            row.state,
            QueueState::Done | QueueState::Failed | QueueState::Cancelled
        ) {
            return tr!("transfer-queue.already-finished", "name" => &row.name);
        }
        self.chosen = Some(row.id);
        self.set_state(row.id, QueueState::Cancelled);
        tr!("transfer-queue.cancelled-note", "name" => &row.name)
    }

    /// Stops **every** transfer — and asks first.
    ///
    /// The **arming** is the question: the first press says what the second
    /// one will do, and only the second one does it. A "cancel all" that
    /// happened on the first press is the thing this exists to prevent.
    pub fn cancel_all(&mut self) -> (bool, String) {
        if self.queue.take_cancel_all() {
            let names: Vec<String> = self
                .queue
                .rows()
                .iter()
                .map(|row| row.name.clone())
                .collect();
            for row in self.queue.rows_mut() {
                row.state = QueueState::Cancelled;
            }
            return (
                true,
                tr!(
                    "transfer-queue.cancelled-many",
                    "count" => &names.len().to_string()
                ),
            );
        }
        (false, self.queue.arm_cancel_all())
    }

    /// Changes the state of one row.
    fn set_state(&mut self, id: u64, state: QueueState) {
        for row in self.queue.rows_mut() {
            if row.id == id {
                row.state = state;
                return;
            }
        }
    }
}

/// The **local pane**'s empty state — and `None` when the pane has rows.
///
/// The **error** state when the read failed, and the empty state otherwise: a
/// pane that says *"this folder has no files"* about a folder that could not
/// be read is the lie the table exists to stop.
fn local_empty_state(tab: &FilesTab) -> Option<crate::chrome::EmptyState> {
    if !tab.local.rows().is_empty() {
        return None;
    }
    let path = tab.local_path.to_string_lossy().into_owned();
    Some(match tab.local_state {
        ListingState::Failed => {
            crate::empty_states::error_state(crate::empty_states::ListId::FilesLocal, &path)
        }
        // A listing in flight is the **load bar**, skeleton rows and dimmed
        // old rows, the same state the remote pane draws: no sentence and no
        // icon in the rows' place.
        ListingState::Loading => return None,
        ListingState::Ready => {
            crate::empty_states::empty_state(crate::empty_states::ListId::FilesLocal)
        }
    })
}

/// The **remote pane**'s empty state — and `None` when the pane has rows.
///
/// Three facts, and the pane says the right one: **no remote side** is the
/// SFTP tab's own sentence (it is the same fact), a **failed** read is the
/// listing's error state, and a **ready** listing with nothing in it is the
/// listing's empty state.
///
/// And the three states of the **session** are the three sentences of the
/// SFTP side tab: a local session has no remote side, a session that is
/// still connecting will have one, and a remote session that is not
/// connected will not.
fn remote_empty_state(tab: &FilesTab) -> Option<crate::chrome::EmptyState> {
    if !tab.remote.rows().is_empty() {
        return None;
    }
    if !tab.remote_available {
        return Some(match tab.remote_side {
            RemoteSide::Connecting => crate::chrome::EmptyState {
                sentence: emuterra_session::tr!("empty-states.sftp-connecting"),
                icon: Some(crate::icons::IconId("sftp")),
                action: None,
                action2: None,
                phase: None,
            },
            RemoteSide::NotConnected => crate::chrome::EmptyState {
                sentence: emuterra_session::tr!("empty-states.sftp-not-connected"),
                icon: Some(crate::icons::IconId("sftp")),
                action: None,
                action2: None,
                phase: None,
            },
            RemoteSide::Local => {
                crate::empty_states::empty_state(crate::empty_states::ListId::SftpTab)
            }
        });
    }
    Some(match tab.remote_state {
        // A listing in flight is the **load bar** and, after a second, skeleton
        // rows: no sentence and no icon in the rows' place (Files redesign).
        ListingState::Loading => return None,
        ListingState::Failed => crate::empty_states::error_state(
            crate::empty_states::ListId::RemoteListing,
            &tab.remote_path,
        ),
        ListingState::Ready => {
            crate::empty_states::empty_state(crate::empty_states::ListId::RemoteListing)
        }
    })
}

/// The **queue's** empty state — and `None` when the queue has rows.
fn queue_empty_state(tab: &FilesTab) -> Option<crate::chrome::EmptyState> {
    // Rows, or an offer of resumable tasks, are what the area shows: the
    // *"no transfers yet"* sentence is only true when there is neither.
    if !tab.queue.rows().is_empty() || !tab.offer.is_empty() {
        return None;
    }
    Some(crate::empty_states::empty_state(
        crate::empty_states::ListId::FilesQueue,
    ))
}

/// The **columns** of a Files pane, in the order they are drawn.
///
/// The names are the **state file's** names: a remembered width is written
/// under its column's name, and a name the file and the drawing disagreed
/// about would be a width remembered for the wrong column.
pub const FILES_COLUMNS: [&str; 3] = ["name", "size", "date"];

/// The sort column a **column index** names.
///
/// The pane's columns are Name · Size · Modified and the model's are
/// Name · Size · Date, and the two names are **one** answer here — a header
/// that sorted by a column the model does not have would be a header that
/// sorts nothing.
pub fn files_sort_column(
    cols: &[crate::sidebar_columns::Column],
    index: usize,
) -> crate::file_pane::SortColumn {
    cols.get(index)
        .and_then(|column| column.sort())
        .unwrap_or(crate::file_pane::SortColumn::Name)
}

/// The pane's sort — the column and the direction — as the header shows it.
///
/// `None` when **nobody** chose the sort: the pane's own default is not a
/// choice, and the state file keeps that difference.
fn sort_of(pane: &crate::file_pane::FilePane) -> Option<(crate::file_pane::SortColumn, bool)> {
    pane.is_sorted()
        .then(|| (pane.sort_column(), pane.is_descending()))
}

/// The page's rows of one pane.
///
/// The size and the date are made **here**, where the zone is known: the
/// painter measures words, and a word made per frame would be a word made
/// per row per frame.
fn page_rows(
    rows: &[crate::file_pane::Row],
    pane: &crate::file_pane::FilePane,
    zone: crate::clock::ZoneOffset,
    marks: Option<&std::collections::BTreeMap<String, CompareMark>>,
) -> Vec<FilesPageRow> {
    rows.iter()
        .map(|row| FilesPageRow {
            mark: marks.and_then(|marks| marks.get(&row.entry.name).copied()),
            name: row.entry.name.clone(),
            // A folder's size is not a size.
            size: if row.entry.kind.is_dir() {
                String::new()
            } else {
                page_size(row.entry.size)
            },
            kind: row.entry.kind,
            modified: row
                .entry
                .modified
                .map(|seconds| crate::clock::from_unix_with(seconds, zone).date())
                .unwrap_or_default(),
            selected: pane.is_selected(row.id),
        })
        .collect()
}

/// The size of a file, in the shortest spelling that is still true.
///
/// A size of zero is **not** shown: an empty file and a file whose size the
/// server did not send are two different facts, and the second one is not
/// "0 bytes".
pub(crate) fn page_size(size: u64) -> String {
    if size == 0 {
        return String::new();
    }
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = size as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{size} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// The tasks the **journal** offers at start-up.
///
/// The journal is the **one** answer: a task that was running when the
/// window was killed is offered here, and the CLI's `emt transfer ls`
/// says the same thing about the same task.
pub fn resume_offer(journal: &Journal) -> Vec<String> {
    resume_offer_tasks(journal)
        .iter()
        .map(|task| {
            let destination = match task.direction {
                emuterra_transfer::journal::TransferDirection::ToLocal => &task.local,
                emuterra_transfer::journal::TransferDirection::ToServer => &task.remote,
            };
            let name = file_name_of(destination);
            match task.state {
                JournalState::Paused => tr!("transfer-queue.resume-paused", "name" => &name),
                JournalState::Running => tr!("transfer-queue.resume-running", "name" => &name),
                _ => tr!("transfer-queue.resume-waiting", "name" => &name),
            }
        })
        .collect()
}

/// Unique resumable journal tasks, keyed by task id or host and paths.
pub fn resume_offer_tasks(journal: &Journal) -> Vec<emuterra_transfer::journal::JournalTask> {
    use std::collections::HashSet;

    let mut ids = HashSet::new();
    let mut paths = HashSet::new();
    journal
        .tasks()
        .iter()
        .filter(|task| task.state.is_resumable())
        .filter(|task| {
            let id = (task.target.clone(), task.id.clone());
            let path = (task.target.clone(), task.local.clone(), task.remote.clone());
            if ids.contains(&id) || paths.contains(&path) {
                return false;
            }
            ids.insert(id);
            paths.insert(path);
            true
        })
        .cloned()
        .collect()
}

/// The entries of a local folder, as the pane's model wants them.
///
/// The listing is **sorted by name** and the directories come first, because
/// that is what the pane does with any listing it is given.
///
/// A folder that cannot be read is the **empty** list here; the Files tab asks
/// [`local_listing`] on the worker so that it can say *why* the pane is empty.
/// This shape stays because the listing itself is the same list either way.
pub fn local_entries(path: &Path) -> Vec<Entry> {
    local_listing(path).unwrap_or_default()
}

/// The entries of a local folder, or the reason the folder could not be read.
///
/// This is the **blocking read itself** (`read_dir` plus `symlink_metadata`
/// per entry). The Files page never calls it on the event-loop thread: the
/// local-files worker does, through [`crate::local_files::LocalFs::list`]
/// (CODE-A-9), and the pane shows its loading state until the answer arrives.
pub fn local_listing(path: &Path) -> std::io::Result<Vec<Entry>> {
    let mut entries: Vec<Entry> = Vec::new();
    let reader = std::fs::read_dir(path)?;
    for entry in reader.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let kind = match entry.file_type() {
            Ok(file_type) if file_type.is_dir() => crate::file_pane::EntryKind::Directory,
            Ok(file_type) if file_type.is_symlink() => crate::file_pane::EntryKind::Symlink,
            _ => crate::file_pane::EntryKind::File,
        };
        let mut item = Entry {
            name,
            kind,
            size: 0,
            modified: None,
            owner: None,
            hidden: false,
            permissions: None,
        };
        // The size is the **file's own**, and it is read through the
        // folder's path: a name on its own names a file in the working
        // directory, which is not the folder the person is looking at.
        if let Ok(metadata) = entry.path().symlink_metadata() {
            item = item.with_size(metadata.len());
            // The date is the file's own, in the same unit the remote pane's
            // entries carry: seconds since the epoch.
            if let Some(seconds) = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|since| since.as_secs() as i64)
            {
                item = item.with_modified(seconds);
            }
        }
        entries.push(item);
    }
    Ok(entries)
}
