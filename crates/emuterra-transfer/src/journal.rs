//! The **journal**: what a killed transfer leaves behind, and what a restart
//! reads.
//!
//! A transfer that is killed — a machine that loses power, a window that is
//! closed, a process that is `kill -9`'d — leaves a file behind. That file is
//! the **journal**, and it is what lets the next start continue at the chunk
//! where the work stopped instead of at the beginning.
//!
//! Six rules are in here, and each of them is a decision rather than a format.
//!
//! * **The journal is chunk-level.** The unit that is recorded is the
//!   **chunk**, not the file: a 4 GiB file cut into 4 MiB chunks has a thousand
//!   units, and "the file was 40 % done" is a fact nobody can resume from.
//! * **The journal holds no secret.** It names the host by its **alias** and by
//!   its resolved `user@host:port` — a **store key**, which the program shows
//!   on the screen in other places — and never a password. The type has no
//!   field a password could go into, and the test checks the bytes.
//! * **A file that does not parse is set aside, never deleted.** It is renamed
//!   `transfers.json.bad-<YYYYMMDD-HHMMSS>` and the error names both paths, so
//!   a person can look at what was there and the program can start again.
//!   Deleting it would destroy the only record of what the machine was doing.
//! * **A resumed file re-stats its source.** A source whose size or whose
//!   modification time changed since the journal was written is **not**
//!   resumed: the chunks that are done belong to the old file, and skipping
//!   them would splice two different files together.
//! * **Only `Queued`, `Running` and `Paused` are offered for a resume.** A
//!   finished, failed or cancelled task has nothing to continue.
//! * **The task's id is the transfer's id.** The runner writes the
//!   **destination and the source** as the id (see [`crate::transfer_id`]), and
//!   the **part file's name** carries it: the part file belongs to the transfer
//!   and not to the run, so a resumed task writes into the part file the killed
//!   run left. An id that changed from run to run would leave the resumed
//!   transfer writing into an empty file, and the destination would be replaced
//!   with a file of holes. The **source** is in the id because the destination
//!   alone is not unique: two transfers in one run may have the same
//!   destination, and the id has to be unique inside the journal.
//! * **The write is at most once per `transfer.journal_interval_ms`**, and it
//!   is **atomic** (`emuterra-fsutil`'s `write_atomic_detailed`): a journal
//!   that a power failure tore in half is a journal nobody can read, and a
//!   resume from half a journal is a resume from a lie.
//!
//! ## The time is an argument
//!
//! The engine is sans-IO, so nothing here reads the clock: the sink is handed
//! the time of the write, and the loader is handed the time whose stamp the
//! set-aside file carries. A test drives ten simulated seconds in a
//! millisecond, and an expiry is a fact that can be checked exactly instead of
//! waited for.
//!
//! ## What this module does not do
//!
//! It does not own the **schedule** of the tasks. The engine holds the queue,
//! the states and the priority; this module records what the engine decided and
//! reads it back. The engine's `restore` is a thin call into
//! [`Journal::restore`].
//!
//! ## The transaction is **here**
//!
//! The journal is **one file shared by many writers**: every host's queue
//! worker, the command line and — across processes — the window and every
//! `emt transfer` command. A read-merge-write that drops its lock before
//! the bytes land on the disk is two answers and not one, and the later writer
//! silently deletes the earlier one's recovery record. So the coordinated
//! transaction — [`JournalSink::transact`] — lives in this shared code: the
//! read, the merge decision and the actual persisted replacement happen under
//! one process lock **and** one cross-process file lock (`emuterra-fsutil`'s
//! `FileLock`), and the throttle is checked **before** the full-file read, not
//! after it.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use emuterra_fsutil::{FileLock, LockOptions};
use emuterra_session::Settings;
use serde::{Deserialize, Serialize};

use crate::chunk::{ChunkBitmap, ChunkSet};

/// The version of the journal's format.
///
/// A journal that carries a different version is **not** a corrupt file: it
/// parses, and it is another format. It is reported as
/// [`JournalError::UnsupportedVersion`] and the file is **left where it is** —
/// renaming it away would throw away a file a newer program could read.
///
/// ## Version 2: the direction's words say what happened
///
/// Version 1 wrote the words crossed: `"download"` for a file that went **to**
/// the server and `"upload"` for one that came back. A person reading
/// `transfers.json` after a `put` saw `"direction": "download"`. Version 2
/// writes `"upload"` for [`TransferDirection::ToServer`] and `"download"` for
/// [`TransferDirection::ToLocal`]. A version 1 file is **read** (its words are
/// swapped on the way in, [`Journal::from_bytes`]) and is rewritten as version
/// 2 by the next save.
pub const JOURNAL_VERSION: u32 = 2;

/// The state a task is in, as the journal records it.
///
/// The engine's own state type has more states — the ones that are **moments**
/// of a transfer (`Hashing`, `Verifying`, `AtomicReplace`) and not results.
/// The journal records the **results**: what a task was doing when the program
/// stopped, and what it will be offered as when it starts again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalState {
    /// The task is in the queue and has not started.
    Queued,
    /// The task was running when the journal was written.
    Running,
    /// The task was paused by the person.
    Paused,
    /// The task is finished.
    Done,
    /// The task failed.
    Failed,
    /// The task was cancelled.
    Cancelled,
}

/// The live work phase recorded for a running transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum JournalPhase {
    /// Bytes are moving between the source and destination.
    #[default]
    Transferring,
    /// The destination is being checked after the payload is complete.
    Verifying,
}

impl JournalState {
    /// Whether the task is **offered for a resume**.
    ///
    /// The three that are: a queued task never started, a running one was cut
    /// short, and a paused one was stopped on purpose. The three that are not:
    /// there is nothing left to continue.
    pub fn is_resumable(self) -> bool {
        matches!(self, Self::Queued | Self::Running | Self::Paused)
    }
}

/// Which way the bytes of a transfer move.
///
/// The journal names the **two paths** of a file — the local one and the remote
/// one — and the paths alone do not say which of them the bytes are read from.
/// A resume that guessed would move the file the wrong way, so the direction
/// is recorded with the task.
///
/// ## The names say where the bytes **end**, not which word the wire uses
///
/// The variants used to be named `Upload` and `Download`, and the journal's
/// `Upload` meant **remote → local** — the opposite of
/// `emuterra_sshfs::backend::Direction::Upload`, which means **local →
/// server**. [`ToServer`] and [`ToLocal`] name the destination, so the word and
/// the direction agree in both crates.
///
/// [`ToServer`]: TransferDirection::ToServer
/// [`ToLocal`]: TransferDirection::ToLocal
///
/// ## The on-disk words (journal version 2)
///
/// `"upload"` is [`ToServer`] and `"download"` is [`ToLocal`] — the words a
/// person would use. Version 1 wrote them crossed; [`Journal::from_bytes`]
/// swaps them when it reads a version 1 file. The **default** is [`ToLocal`],
/// the shape `FileTask::new` describes by default: a task with no `direction`
/// field reads the bytes on the remote side and writes them here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TransferDirection {
    /// The bytes are read here and written on the **server**.
    ///
    /// The on-disk value is `"upload"` (version 2; version 1 said `"download"`).
    #[serde(rename = "upload")]
    ToServer,
    /// The bytes are read on the **server** and written here — the default.
    ///
    /// The on-disk value is `"download"` (version 2; version 1 said `"upload"`).
    #[serde(rename = "download")]
    #[default]
    ToLocal,
}

/// One task in the journal.
///
/// ## No secret can be in here
///
/// The fields are the ones a resume needs and no more: which host, which two
/// paths, which way the bytes move, how big the source was, when it was
/// changed, how it was cut, and which chunks are done. There is **no** field a
/// password could go into, and `target` is a **store key** (`user@host:port`),
/// which this program shows on the screen in other places — a key may be
/// shown, a value never is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalTask {
    /// The task's own identifier, unique inside the journal.
    ///
    /// The id is the **transfer's** id, and it is what the **part file's
    /// name** carries: the part file belongs to the transfer and not to the
    /// run, so a resumed task writes into the part file the killed run left
    /// and the chunks that were already transferred are still in it.
    ///
    /// The **runner** writes the **destination and the source** as the id
    /// (see [`crate::transfer_id`]), and that is the id the engine's part
    /// file's name carries — the two agree because the id **is** the
    /// transfer's identity and not because two places computed it the same
    /// way by accident.
    ///
    /// The destination alone would not do: two transfers in one run may have
    /// the same destination, and the id has to be **unique inside the
    /// journal** — the journal's own lookup answers the **first** match, so
    /// two tasks with one id would give the second task the first task's
    /// paths on a resume.
    pub id: String,
    /// The state the task was in when the journal was written.
    pub state: JournalState,
    /// The phase of a running task.
    #[serde(default)]
    pub phase: JournalPhase,
    /// Bytes completed in the current phase.
    #[serde(default)]
    pub phase_done: u64,
    /// Bytes expected in the current phase.
    #[serde(default)]
    pub phase_total: u64,
    /// The current phase's measured bytes per second.
    #[serde(default)]
    pub speed_bps: u64,
    /// The host's **alias** — a name the person chose.
    pub alias: String,
    /// The resolved `user@host:port` — a **store key**.
    pub target: String,
    /// The **local** path of the file.
    pub local: String,
    /// The **remote** path of the file.
    pub remote: String,
    /// Which way the bytes move.
    ///
    /// A journal written before this field existed reads as
    /// [`TransferDirection::ToLocal`] — the shape `FileTask::new` describes by
    /// default (the bytes come from the server to this machine).
    #[serde(default)]
    pub direction: TransferDirection,
    /// The size of the source in bytes, when the task was queued.
    pub size: u64,
    /// The source's modification time, in **seconds** since the epoch.
    pub mtime: i64,
    /// The size of one chunk, in bytes.
    pub chunk_size: u64,
    /// The bitmap of the chunks that are done, as its **words**.
    pub done: Vec<u64>,
}

impl JournalTask {
    /// A task for a host, with nothing done yet.
    ///
    /// The task is built in three steps, because the three facts are three
    /// different things: **which** host, **which** two paths, and **what** the
    /// source looked like. A constructor with eight arguments is eight
    /// arguments a caller can put in the wrong order.
    pub fn new(id: impl Into<String>, alias: impl Into<String>, target: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            state: JournalState::Queued,
            phase: JournalPhase::Transferring,
            phase_done: 0,
            phase_total: 0,
            speed_bps: 0,
            alias: alias.into(),
            target: target.into(),
            local: String::new(),
            remote: String::new(),
            direction: TransferDirection::default(),
            size: 0,
            mtime: 0,
            chunk_size: 0,
            done: Vec::new(),
        }
    }

    /// The same task with its two paths.
    pub fn with_paths(mut self, local: impl Into<String>, remote: impl Into<String>) -> Self {
        self.local = local.into();
        self.remote = remote.into();
        self
    }

    /// The same task with the facts of its source: the size, the modification
    /// time (in seconds since the epoch) and the size of one chunk.
    pub fn with_source(mut self, size: u64, mtime: i64, chunk_size: u64) -> Self {
        self.size = size;
        self.mtime = mtime;
        self.chunk_size = chunk_size;
        self
    }

    /// The same task in another state.
    pub fn with_state(mut self, state: JournalState) -> Self {
        self.state = state;
        self
    }

    /// The same task, moving its bytes in this direction.
    pub fn with_direction(mut self, direction: TransferDirection) -> Self {
        self.direction = direction;
        self
    }

    /// The number of chunks the file has.
    ///
    /// A **zero** chunk size — a hand-edited file, or a file written by a
    /// version that had none — has no chunks, and the answer is zero rather
    /// than a panic: the journal is read from disk and nothing on disk is
    /// trusted.
    pub fn chunk_count(&self) -> u64 {
        match self.chunk_set() {
            Some(set) => set.chunk_count(),
            None => 0,
        }
    }

    /// The chunks that are done, as their numbers.
    pub fn done_indices(&self) -> Vec<u64> {
        let mut indices = Vec::new();
        for (word_index, word) in self.done.iter().enumerate() {
            let mut bits = *word;
            while bits != 0 {
                let bit = bits.trailing_zeros() as u64;
                indices.push(word_index as u64 * 64 + bit);
                bits &= bits - 1;
            }
        }
        indices
    }

    /// The chunks that are **not** done, as their numbers — the ones a resume
    /// has to do.
    pub fn pending_indices(&self) -> Vec<u64> {
        let count = self.chunk_count();
        (0..count).filter(|index| !self.is_done(*index)).collect()
    }

    /// Whether the chunk `index` is done.
    pub fn is_done(&self, index: u64) -> bool {
        let word = index / 64;
        let bit = index % 64;
        self.done
            .get(word as usize)
            .map(|w| w & (1u64 << bit) != 0)
            .unwrap_or(false)
    }

    /// How many bytes of the file are done.
    pub fn done_bytes(&self) -> u64 {
        let mut total = 0;
        for index in self.done_indices() {
            total += self.chunk_len(index);
        }
        total
    }

    /// The bitmap of the chunks that are done.
    pub fn bitmap(&self) -> ChunkBitmap {
        if self.chunk_size == 0 {
            return ChunkBitmap::with_chunks(0);
        }
        let mut set = ChunkSet::new(self.size, self.chunk_size);
        for index in self.done_indices() {
            set.mark_done(index);
        }
        set.bits().clone()
    }

    /// Records the bitmap of the chunks that are done.
    pub fn set_bitmap(&mut self, bitmap: &ChunkBitmap) {
        let words = bitmap.capacity().div_ceil(64) as usize;
        let mut done = vec![0u64; words];
        for index in 0..bitmap.capacity() {
            if bitmap.is_done(index) {
                let word = (index / 64) as usize;
                done[word] |= 1u64 << (index % 64);
            }
        }
        self.done = done;
    }

    /// Records the chunk `index` as **done**.
    pub fn mark_done(&mut self, index: u64) {
        let word = (index / 64) as usize;
        if word >= self.done.len() {
            let words = word + 1;
            self.done.resize(words, 0);
        }
        self.done[word] |= 1u64 << (index % 64);
    }

    /// The chunk set of the file, or `None` when the chunk size is zero.
    fn chunk_set(&self) -> Option<ChunkSet> {
        if self.chunk_size == 0 {
            return None;
        }
        Some(ChunkSet::new(self.size, self.chunk_size))
    }

    /// The length of the chunk `index` — the remainder for the last one.
    fn chunk_len(&self, index: u64) -> u64 {
        if self.chunk_size == 0 {
            return 0;
        }
        let offset = index * self.chunk_size;
        if offset >= self.size {
            0
        } else {
            self.chunk_size.min(self.size - offset)
        }
    }
}

/// The journal: the tasks and the format's version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Journal {
    /// The format's version — [`JOURNAL_VERSION`].
    pub v: u32,
    /// The tasks, in the order they were queued.
    pub tasks: Vec<JournalTask>,
}

impl Default for Journal {
    fn default() -> Self {
        Self::new()
    }
}

impl Journal {
    /// An empty journal of the current version.
    pub fn new() -> Self {
        Self {
            v: JOURNAL_VERSION,
            tasks: Vec::new(),
        }
    }

    /// The tasks.
    pub fn tasks(&self) -> &[JournalTask] {
        &self.tasks
    }

    /// The task with that identifier, if there is one.
    pub fn task(&self, id: &str) -> Option<&JournalTask> {
        self.tasks.iter().find(|task| task.id == id)
    }

    /// The task with that identifier, for writing.
    pub fn task_mut(&mut self, id: &str) -> Option<&mut JournalTask> {
        self.tasks.iter_mut().find(|task| task.id == id)
    }

    /// Removes one task only when both its journal id and resolved host match.
    pub fn remove_task(&mut self, id: &str, target: &str) -> Option<JournalTask> {
        let index = self
            .tasks
            .iter()
            .position(|task| task.id == id && task.target == target)?;
        Some(self.tasks.remove(index))
    }

    /// Adds a task.
    pub fn push(&mut self, task: JournalTask) {
        self.tasks.push(task);
    }

    /// The journal as **bytes**.
    ///
    /// The bytes are what the file holds, and the file is written atomically,
    /// so a reader either sees the whole journal or the whole of the previous
    /// one.
    pub fn to_bytes(&self) -> Result<Vec<u8>, JournalError> {
        serde_json::to_vec_pretty(self).map_err(|e| JournalError::Encode(e.to_string()))
    }

    /// The journal out of **bytes**.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, JournalError> {
        let mut value: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|e| JournalError::Parse(e.to_string()))?;
        // Version 1 wrote the direction's two words crossed; read them as
        // version 2 does. A task with no `direction` stays with the default.
        if value.get("v").and_then(serde_json::Value::as_u64) == Some(1) {
            if let Some(tasks) = value.get_mut("tasks").and_then(|t| t.as_array_mut()) {
                for task in tasks {
                    if let Some(direction) = task.get_mut("direction") {
                        let swapped = match direction.as_str() {
                            Some("upload") => Some("download"),
                            Some("download") => Some("upload"),
                            _ => None,
                        };
                        if let Some(word) = swapped {
                            *direction = serde_json::Value::String(word.to_string());
                        }
                    }
                }
            }
            value["v"] = serde_json::Value::from(JOURNAL_VERSION);
        }
        let journal: Journal =
            serde_json::from_value(value).map_err(|e| JournalError::Parse(e.to_string()))?;
        if journal.v != JOURNAL_VERSION {
            return Err(JournalError::UnsupportedVersion {
                found: journal.v,
                expected: JOURNAL_VERSION,
            });
        }
        Ok(journal)
    }

    /// What a restore decided about every task.
    ///
    /// The rules are the ones of the module's doc: only the three resumable
    /// states are offered, and a source whose size or modification time
    /// changed is **refused** rather than continued.
    pub fn restore<F>(&self, source_of: F) -> RestorePlan
    where
        F: Fn(&JournalTask) -> Option<SourceFacts>,
    {
        let mut outcomes = Vec::with_capacity(self.tasks.len());
        for task in &self.tasks {
            if !task.state.is_resumable() {
                outcomes.push(RestoreOutcome::Refused {
                    id: task.id.clone(),
                    reason: RestoreRefusal::NotOffered,
                });
                continue;
            }
            let Some(facts) = source_of(task) else {
                outcomes.push(RestoreOutcome::Refused {
                    id: task.id.clone(),
                    reason: RestoreRefusal::Missing,
                });
                continue;
            };
            if facts.size != task.size {
                outcomes.push(RestoreOutcome::Refused {
                    id: task.id.clone(),
                    reason: RestoreRefusal::SizeChanged {
                        was: task.size,
                        now: facts.size,
                    },
                });
                continue;
            }
            if facts.mtime != task.mtime {
                outcomes.push(RestoreOutcome::Refused {
                    id: task.id.clone(),
                    reason: RestoreRefusal::MtimeChanged {
                        was: task.mtime,
                        now: facts.mtime,
                    },
                });
                continue;
            }
            outcomes.push(RestoreOutcome::Resume(RestoreTask {
                id: task.id.clone(),
                state: task.state,
                size: task.size,
                chunk_size: task.chunk_size,
                done_bytes: task.done_bytes(),
                pending: task.pending_indices(),
            }));
        }
        RestorePlan { outcomes }
    }
}

/// What the source of a task looks like **now**.
///
/// The two facts a resume checks: the size and the modification time, in the
/// same units the journal recorded them (bytes, and seconds since the epoch).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceFacts {
    /// The source's size in bytes.
    pub size: u64,
    /// The source's modification time, in seconds since the epoch.
    pub mtime: i64,
}

/// Why a task is **not** resumed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreRefusal {
    /// The source is gone.
    Missing,
    /// The source's size changed since the journal was written.
    SizeChanged {
        /// The size the journal recorded.
        was: u64,
        /// The size the source has now.
        now: u64,
    },
    /// The source's modification time changed since the journal was written.
    MtimeChanged {
        /// The modification time the journal recorded.
        was: i64,
        /// The modification time the source has now.
        now: i64,
    },
    /// The task is not in a state that is offered for a resume.
    NotOffered,
}

/// A task that **is** resumed: the chunks that are done stay done and the
/// rest are the work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreTask {
    /// The task's identifier.
    pub id: String,
    /// The state the task was in.
    pub state: JournalState,
    /// The file's size.
    pub size: u64,
    /// The size of one chunk.
    pub chunk_size: u64,
    /// How many bytes of the file are already transferred.
    pub done_bytes: u64,
    /// The chunks that are still to do, in order.
    pub pending: Vec<u64>,
}

/// What a restore decided about one task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreOutcome {
    /// The task is resumed.
    Resume(RestoreTask),
    /// The task is not resumed, and this is why.
    Refused {
        /// The task's identifier.
        id: String,
        /// The reason.
        reason: RestoreRefusal,
    },
}

/// The plan a restore produced: one outcome per task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestorePlan {
    /// The outcomes, in the order of the journal's tasks.
    pub outcomes: Vec<RestoreOutcome>,
}

impl RestorePlan {
    /// The tasks that are resumed.
    pub fn resumed(&self) -> Vec<&RestoreTask> {
        self.outcomes
            .iter()
            .filter_map(|outcome| match outcome {
                RestoreOutcome::Resume(task) => Some(task),
                RestoreOutcome::Refused { .. } => None,
            })
            .collect()
    }

    /// The tasks that are **not** resumed, with their reasons.
    pub fn refused(&self) -> Vec<(&str, &RestoreRefusal)> {
        self.outcomes
            .iter()
            .filter_map(|outcome| match outcome {
                RestoreOutcome::Refused { id, reason } => Some((id.as_str(), reason)),
                RestoreOutcome::Resume(_) => None,
            })
            .collect()
    }
}

/// The settings the journal reads.
///
/// One key today: `transfer.journal_interval_ms` — how often the journal may
/// be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JournalSettings {
    /// `transfer.journal_interval_ms` — the shortest time between two writes.
    pub interval: Duration,
}

impl JournalSettings {
    /// Reads the key out of the settings.
    ///
    /// A key that is **absent** falls back to the schema's own default, and no
    /// read carries a literal fallback: the schema is the one place a default
    /// lives. A negative interval — a hand-edited file — reads as zero, and an
    /// interval of zero means "write whenever there is something to write".
    pub fn from_settings(settings: &Settings) -> Self {
        let millis = settings.int_or_default("transfer.journal_interval_ms");
        Self {
            interval: Duration::from_millis(u64::try_from(millis).unwrap_or(0)),
        }
    }
}

/// The process locks over journal transactions, **one for each file**.
type JournalLocks = std::collections::HashMap<PathBuf, Arc<Mutex<()>>>;

static JOURNAL_PROCESS_LOCKS: OnceLock<Mutex<JournalLocks>> = OnceLock::new();

/// The process's lock over the journal at `path`.
///
/// Two threads of one program, such as two hosts' workers, take turns here first and
/// cheaply; the file lock below it excludes other **processes**, and also covers one
/// file reached by two spellings of its path.
///
/// Each file has its own lock because a hold lasts as long as the disk needs, and a
/// forced write gives up after a tenth of a second: one lock over every file dropped
/// records of a journal nobody else was writing. A transaction takes one of these
/// locks and never two, so there is no order to get wrong.
fn process_lock_of(path: &Path) -> Arc<Mutex<()>> {
    let mut locks = JOURNAL_PROCESS_LOCKS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // A lock only the table holds is nobody's.
    locks.retain(|_, lock| Arc::strong_count(lock) > 1);
    Arc::clone(locks.entry(path.to_path_buf()).or_default())
}

/// Merge one writer's snapshot into the journal found on disk.
///
/// ## The ownership is the **operation**, not a name for the host
///
/// The snapshot is the whole truth about **its own tasks** and nothing
/// about anybody else's. A task is owned by its **durable identity** — the
/// transfer id within a **connection identity**, the resolved
/// `user@host:port` store key — and never by a display label: two panes
/// opened for one host, two tabs renamed alike, and the same transfer
/// written from the command line are three answers about (at most) one task
/// each. The merge therefore replaces every found task whose **(target,
/// id)** the snapshot speaks about, in its place, and **keeps every other
/// task** — including another worker's tasks on the same host, which the
/// whole-target rule erased.
///
/// A task this worker does not carry is **not** evidence against it: the
/// engine never drops a task from its snapshot while the worker lives,
/// and the record of a worker that is gone is the last write it made —
/// the resume offer and the sweep read the file.
pub fn merge_journal(found: &Journal, mine: &Journal) -> Journal {
    let own: std::collections::HashSet<(&str, &str)> = mine
        .tasks()
        .iter()
        .map(|task| (task.target.as_str(), task.id.as_str()))
        .collect();
    let mut seen_ids = std::collections::HashSet::new();
    let mut seen_paths = std::collections::HashSet::new();
    let mut merged = Journal::new();

    let mut insert_once = |task: &JournalTask, merged: &mut Journal| {
        let id_key = (task.target.clone(), task.id.clone());
        let path_key = (
            task.target.clone(),
            task.local.clone(),
            task.remote.clone(),
            task.direction == TransferDirection::ToServer,
        );
        if seen_ids.contains(&id_key) || seen_paths.contains(&path_key) {
            return;
        }
        seen_ids.insert(id_key);
        seen_paths.insert(path_key);
        merged.push(task.clone());
    };

    // Prefer the transactionally fresh copy of a task with a matching id.
    // Old journals can also repeat an id or host/path tuple, so keep one.
    for task in found.tasks() {
        let key = (task.target.as_str(), task.id.as_str());
        if own.contains(&key) {
            if let Some(fresh) = mine
                .tasks()
                .iter()
                .find(|candidate| (candidate.target.as_str(), candidate.id.as_str()) == key)
            {
                insert_once(fresh, &mut merged);
            }
        } else {
            insert_once(task, &mut merged);
        }
    }
    for task in mine.tasks() {
        insert_once(task, &mut merged);
    }
    merged
}

/// The writer: the journal's file, written atomically and at most once per
/// interval.
///
/// The sink is the **boundary** of the sans-IO engine: the engine hands it a
/// journal and the time, and it answers whether it wrote. The engine's
/// decisions stay behind no `await` and no clock.
#[derive(Debug)]
pub struct JournalSink {
    path: PathBuf,
    interval: Duration,
    last: Option<Instant>,
    last_attempt: Option<Instant>,
    writes: u64,
    /// The file on the disk is of a **newer** version than this build reads:
    /// it is never overwritten. The first write says so; the later ones are
    /// quiet (one note, not one per flush).
    foreign: bool,
}

impl JournalSink {
    /// A sink for the journal at `path`, writing at most once per `interval`.
    pub fn new(path: impl Into<PathBuf>, interval: Duration) -> Self {
        Self {
            path: path.into(),
            interval,
            last: None,
            last_attempt: None,
            writes: 0,
            foreign: false,
        }
    }

    /// The file the journal is written to.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// How many times the journal has been written.
    pub fn writes(&self) -> u64 {
        self.writes
    }

    /// Whether the interval lets a write happen at `now` — asked **before**
    /// any file is read, so a refused write is not a full round trip to the
    /// disk first.
    pub fn due(&self, now: Instant) -> bool {
        !self.foreign
            && self
                .last
                .is_none_or(|last| now.saturating_duration_since(last) >= self.interval)
    }

    /// Whether [`try_transact`](Self::try_transact) would attempt a write at
    /// `now`. A caller asks before it builds the record it would hand over.
    pub fn would_try(&self, now: Instant, force: bool) -> bool {
        if self.foreign {
            return false;
        }
        let interval = self.interval.max(Duration::from_millis(500));
        force
            || (self.due(now)
                && self
                    .last_attempt
                    .is_none_or(|last| now.saturating_duration_since(last) >= interval))
    }

    /// One coordinated **journal transaction**: read the file, let `update`
    /// decide the whole answer from what was found, and replace the file —
    /// all of it under the process lock and the cross-process file lock.
    ///
    /// This is the door every **merge** takes: an answer built from a read
    /// that another writer can replace before the bytes land is not an
    /// answer, it is a wish. `update` answers `None` to say the transaction
    /// has nothing to write, and the file is left exactly as it was.
    ///
    /// The interval is checked first, and `force` says it is the end of a
    /// run — the write that happens whatever the interval says.
    pub fn transact<F>(
        &mut self,
        now: Instant,
        force: bool,
        update: F,
    ) -> Result<bool, JournalError>
    where
        F: FnOnce(Journal) -> Option<Journal>,
    {
        if self.foreign {
            return Ok(false);
        }
        if !force && !self.due(now) {
            return Ok(false);
        }
        let process = process_lock_of(&self.path);
        let _process = process
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _file = FileLock::acquire_with(&self.path, LockOptions::from_schema_defaults())
            .map_err(|error| {
                JournalError::Io(format!("the journal's lock could not be taken: {error}"))
            })?;
        self.transact_locked(now, update)
    }

    /// Tries a journal transaction without holding the caller on another
    /// writer. Progress is coalesced for at least 500 ms, and lock contention
    /// answers `false` so a transfer lane can keep moving.
    pub fn try_transact<F>(
        &mut self,
        now: Instant,
        force: bool,
        update: F,
    ) -> Result<bool, JournalError>
    where
        F: FnOnce(Journal) -> Option<Journal>,
    {
        if !self.would_try(now, force) {
            return Ok(false);
        }
        // A forced lifecycle write (enqueue, pause/cancel, or final flush)
        // must beat the progress throttle.
        let wait_until = force.then(|| std::time::Instant::now() + Duration::from_millis(100));
        let process = process_lock_of(&self.path);
        let _process = loop {
            match process.try_lock() {
                Ok(lock) => break lock,
                Err(std::sync::TryLockError::Poisoned(error)) => break error.into_inner(),
                Err(std::sync::TryLockError::WouldBlock)
                    if wait_until.is_some_and(|deadline| std::time::Instant::now() < deadline) =>
                {
                    std::thread::yield_now();
                }
                Err(std::sync::TryLockError::WouldBlock) => return Ok(false),
            }
        };
        let defaults = LockOptions::from_schema_defaults();
        let file_lock_wait_ms = if force { 100 } else { 25 };
        let _file = match FileLock::acquire_with(
            &self.path,
            LockOptions::new(file_lock_wait_ms, defaults.stale_ms),
        ) {
            Ok(lock) => lock,
            Err(error) if error.is_lock_held() => return Ok(false),
            Err(error) => {
                return Err(JournalError::Io(format!(
                    "the journal's lock could not be taken: {error}"
                )));
            }
        };
        self.last_attempt = Some(now);
        self.transact_locked(now, update)
    }

    /// Reads, merges and publishes under locks already acquired by the caller.
    fn transact_locked<F>(&mut self, now: Instant, update: F) -> Result<bool, JournalError>
    where
        F: FnOnce(Journal) -> Option<Journal>,
    {
        let found = match fs::read(&self.path) {
            Ok(bytes) => match Journal::from_bytes(&bytes) {
                Ok(journal) => journal,
                Err(error @ JournalError::UnsupportedVersion { .. }) => {
                    // A newer build owns the file now; this one never
                    // overwrites what it cannot read.
                    self.foreign = true;
                    return Err(error);
                }
                // A file that does not parse is set aside, as [`load`]
                // does, before the writer replaces it: the other tasks'
                // resume records stay readable by a person.
                Err(other) => {
                    let set_aside = set_aside_path(&self.path, SystemTime::now());
                    if let Err(e) = fs::rename(&self.path, &set_aside) {
                        return Err(JournalError::Io(format!(
                            "the journal {} does not parse ({other}) and could not be set aside: {e}",
                            self.path.display()
                        )));
                    }
                    Journal::new()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Journal::new(),
            Err(error) => {
                return Err(JournalError::Io(format!(
                    "cannot read the journal {}: {error}",
                    self.path.display()
                )));
            }
        };
        let Some(journal) = update(found) else {
            return Ok(false);
        };
        self.publish(&journal, now)
    }

    /// Writes the journal, if the interval has passed.
    ///
    /// Answers whether it wrote. The interval is measured from the **last
    /// write**, not from the last call: a call that was refused does not push
    /// the next write away, or a program that asked to save every frame would
    /// never write at all.
    pub fn write(&mut self, journal: &Journal, now: Instant) -> Result<bool, JournalError> {
        if let Some(last) = self.last {
            if now.saturating_duration_since(last) < self.interval {
                return Ok(false);
            }
        }
        self.write_now(journal, now)
    }

    /// Writes the journal **now**, whatever the interval says.
    ///
    /// This is the write at the end of a run: a transfer that finished in the
    /// last two hundred milliseconds must still leave a journal behind, or the
    /// next start would not know that the work is done.
    pub fn flush(&mut self, journal: &Journal, now: Instant) -> Result<bool, JournalError> {
        self.write_now(journal, now)
    }

    /// The write itself, with the interval out of the way.
    ///
    /// A whole write is a transaction too.
    fn write_now(&mut self, journal: &Journal, now: Instant) -> Result<bool, JournalError> {
        if self.foreign {
            return Ok(false);
        }
        let process = process_lock_of(&self.path);
        let _process = process
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _file = FileLock::acquire_with(&self.path, LockOptions::from_schema_defaults())
            .map_err(|error| {
                JournalError::Io(format!("the journal's lock could not be taken: {error}"))
            })?;
        // A file a **newer** build wrote is kept as it is: this build cannot
        // read it, so it must not replace it with a version it can.
        if let Some(found) = newer_version_on_disk(&self.path) {
            self.foreign = true;
            return Err(JournalError::UnsupportedVersion {
                found,
                expected: JOURNAL_VERSION,
            });
        }
        self.publish(journal, now)
    }

    /// The replacement itself, under the caller's locks.
    ///
    /// The journal file itself is restricted by the atomic writer. Its
    /// temporary file carries the protected descriptor before the first byte,
    /// and the rename publishes it. The parent directory is left untouched
    /// because it may be shared with unrelated files.
    fn publish(&mut self, journal: &Journal, now: Instant) -> Result<bool, JournalError> {
        let bytes = journal.to_bytes()?;
        if let Some(dir) = self.path.parent().filter(|d| !d.as_os_str().is_empty()) {
            fs::create_dir_all(dir).map_err(|e| {
                JournalError::Io(format!(
                    "cannot create the journal's directory {}: {e}",
                    dir.display()
                ))
            })?;
        }
        emuterra_fsutil::write_atomic_detailed(&self.path, &bytes)
            .map_err(|e| JournalError::Io(e.to_string()))?;
        self.last = Some(now);
        self.writes += 1;
        Ok(true)
    }
}

/// The version of the file at `path` when it is **newer** than this build's.
fn newer_version_on_disk(path: &Path) -> Option<u32> {
    let bytes = fs::read(path).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let found = u32::try_from(value.get("v")?.as_u64()?).ok()?;
    (found > JOURNAL_VERSION).then_some(found)
}

/// Reads the journal at `path`.
///
/// * A file that is **not there** is an **empty journal**: a program that has
///   never transferred anything has no journal, and that is not a fault.
/// * A file that **does not parse** is **set aside** — renamed
///   `transfers.json.bad-<YYYYMMDD-HHMMSS>` — and reported as
///   [`JournalError::Corrupt`]. It is **never deleted**: the file is the only
///   record of what the machine was doing, and a person may want to look at
///   it.
/// * A file of **another version** is reported as
///   [`JournalError::UnsupportedVersion`] and **left where it is**: it parses,
///   and a newer program may read it.
///
/// The time is an argument: it is the stamp the set-aside file carries, and
/// the engine never reads the clock.
pub fn load(path: &Path, now: SystemTime) -> Result<Journal, JournalError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Journal::new()),
        Err(e) => {
            return Err(JournalError::Io(format!(
                "cannot read the journal {}: {e}",
                path.display()
            )));
        }
    };
    match Journal::from_bytes(&bytes) {
        Ok(journal) => Ok(journal),
        Err(JournalError::UnsupportedVersion { found, expected }) => {
            Err(JournalError::UnsupportedVersion { found, expected })
        }
        Err(other) => {
            // The file does not parse: set it aside and say so. The name
            // carries the stamp, so two bad journals on the same day do not
            // overwrite each other.
            let set_aside = set_aside_path(path, now);
            match fs::rename(path, &set_aside) {
                Ok(()) => Err(JournalError::Corrupt {
                    path: path.to_path_buf(),
                    set_aside,
                    detail: other.to_string(),
                }),
                Err(e) => Err(JournalError::Io(format!(
                    "the journal {} does not parse ({other}) and could not be set aside: {e}",
                    path.display()
                ))),
            }
        }
    }
}

/// The name a journal that does not parse is renamed to.
///
/// `transfers.json` becomes `transfers.json.bad-20261021-101500` — the stamp
/// is **UTC**, so the name does not depend on where the machine is.
pub fn set_aside_path(path: &Path, now: SystemTime) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "transfers.json".to_string());
    let stamp = stamp(now);
    path.with_file_name(format!("{name}.bad-{stamp}"))
}

/// The stamp of a moment, as `YYYYMMDD-HHMMSS` in UTC.
///
/// The calendar is computed, not tabulated: the algorithm is the one Howard
/// Hinnant's `civil_from_days` describes, and no package enters the lock for
/// a date the program only writes into a file name.
pub fn stamp(now: SystemTime) -> String {
    let seconds = now
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    let (hour, minute, second) = (rest / 3600, (rest % 3600) / 60, rest % 60);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

/// The calendar date of a number of days since 1970-01-01.
///
/// The algorithm is the one in Howard Hinnant's `chrono`-compatible notes: the
/// days are shifted into an era of 400 years, the year is read out of the
/// era, and the month and the day follow from the day of the year. It is
/// computed here because the journal needs **one** timestamp and a package
/// that formats dates would be a package in every closure for that.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = if month <= 2 { year + 1 } else { year };
    (year, month, day)
}

/// What went wrong with the journal.
#[derive(Debug)]
pub enum JournalError {
    /// The file could not be read or written.
    Io(String),
    /// The journal could not be written as bytes.
    Encode(String),
    /// The bytes are not a journal.
    ///
    /// The loader turns this into [`JournalError::Corrupt`] — the file is set
    /// aside — and the reader of a journal turns it into an error of its own.
    Parse(String),
    /// The file does not parse. It has been **set aside**, and the path it was
    /// moved to is named.
    Corrupt {
        /// The file that did not parse.
        path: PathBuf,
        /// The file it was renamed to.
        set_aside: PathBuf,
        /// What the parser said.
        detail: String,
    },
    /// The file is of another version. It was **not** moved.
    UnsupportedVersion {
        /// The version the file carries.
        found: u32,
        /// The version this build reads.
        expected: u32,
    },
}

impl fmt::Display for JournalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(message) => write!(f, "{message}"),
            Self::Encode(message) => write!(f, "cannot write the journal: {message}"),
            Self::Parse(message) => write!(f, "the journal does not parse: {message}"),
            Self::Corrupt {
                path,
                set_aside,
                detail,
            } => write!(
                f,
                "the journal {} does not parse ({detail}) and was set aside as {}",
                path.display(),
                set_aside.display()
            ),
            Self::UnsupportedVersion { found, expected } => write!(
                f,
                "the journal is of version {found} and this build reads version {expected}; it is ignored and kept as it is"
            ),
        }
    }
}

impl std::error::Error for JournalError {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A queue writer skips a journal another host currently owns instead of
    /// stalling its transfer lane for the general file-lock timeout.
    #[test]
    fn a_contended_try_transaction_returns_quickly() {
        let path = std::env::temp_dir().join(format!(
            "emuterra-journal-nonblocking-{}-{:?}.json",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_file(&path);
        let lock = FileLock::acquire_with(&path, LockOptions::from_schema_defaults())
            .expect("the test holds the journal lock");
        let mut sink = JournalSink::new(&path, Duration::from_secs(1));
        let started = Instant::now();
        let written = sink
            .try_transact(Instant::now(), true, |_| Some(Journal::new()))
            .expect("a held lock is ordinary contention");
        assert!(!written, "a contended save is skipped for now");
        assert!(
            started.elapsed() < Duration::from_millis(250),
            "a journal lock never holds the runner for seconds"
        );
        drop(lock);
        let _ = fs::remove_file(&path);
    }

    /// The end of a run waits for a writer that holds the lock longer than
    /// the try path's short wait, and its record reaches the disk; the try
    /// path, under the same contention, drops it.
    #[test]
    fn a_waiting_transaction_outlasts_a_long_holder_and_writes() {
        let path = std::env::temp_dir().join(format!(
            "emuterra-journal-waiting-{}-{:?}.json",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_file(&path);
        let (held, release) = std::sync::mpsc::channel::<()>();
        let lock = process_lock_of(&path);
        let holder = std::thread::spawn(move || {
            let _guard = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            held.send(()).expect("the test waits for the holder");
            std::thread::sleep(Duration::from_millis(400));
        });
        release.recv().expect("the holder holds the lock");
        let mut tried = JournalSink::new(&path, Duration::from_secs(1));
        let dropped = tried
            .try_transact(Instant::now(), true, |_| Some(Journal::new()))
            .expect("contention is not an error");
        assert!(!dropped, "the try path gives up behind a long holder");
        let mut waited = JournalSink::new(&path, Duration::from_secs(1));
        let written = waited
            .transact(Instant::now(), true, |_| Some(Journal::new()))
            .expect("the waiting path takes the lock once it is free");
        assert!(written, "the waiting path writes the record");
        assert!(path.exists(), "the record is on the disk");
        holder.join().expect("the holder ends");
        let _ = fs::remove_file(&path);
    }

    /// The stamp of a known moment is the known stamp.
    ///
    /// The calendar is computed, and a computed calendar that is wrong is a
    /// file name nobody can read: `transfers.json.bad-20261021-101500`.
    #[test]
    fn the_stamp_of_a_known_moment_is_right() {
        let when = UNIX_EPOCH + Duration::from_secs(1_792_577_700);
        assert_eq!(stamp(when), "20261021-101500");
        // The epoch itself.
        assert_eq!(stamp(UNIX_EPOCH), "19700101-000000");
    }

    /// A corrupt journal seen by a writer is set aside, not overwritten.
    #[test]
    fn a_writer_sets_a_corrupt_journal_aside() {
        let dir =
            std::env::temp_dir().join(format!("emuterra-journal-corrupt-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("transfers.json");
        fs::write(&path, b"{ not json").unwrap();
        let mut sink = JournalSink::new(&path, Duration::from_secs(0));
        let written = sink
            .try_transact(Instant::now(), true, |_| Some(Journal::new()))
            .expect("the write goes through");
        assert!(written, "nobody else writes this journal");
        let aside: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".bad-"))
            .collect();
        assert_eq!(aside.len(), 1, "the corrupt file is kept as .bad-<stamp>");
        assert_eq!(fs::read(aside[0].path()).unwrap(), b"{ not json");
        let _ = fs::remove_dir_all(&dir);
    }

    /// An upload and a download of the same pair are two records.
    #[test]
    fn merge_keeps_both_directions_of_one_path_pair() {
        let mut mine = Journal::new();
        mine.push(
            JournalTask::new("t1", "a", "u@h:22")
                .with_paths("/l", "/r")
                .with_direction(TransferDirection::ToServer),
        );
        mine.push(
            JournalTask::new("t2", "b", "u@h:22")
                .with_paths("/l", "/r")
                .with_direction(TransferDirection::ToLocal),
        );
        let merged = merge_journal(&Journal::new(), &mine);
        assert_eq!(merged.tasks().len(), 2);
    }

    /// The journal's own bytes round-trip.
    #[test]
    fn the_journal_round_trips() {
        let mut journal = Journal::new();
        journal.push(
            JournalTask::new("t1", "web-1", "root@192.0.2.10:22")
                .with_paths("/tmp/a", "/srv/a")
                .with_source(1000, 7, 400)
                .with_state(JournalState::Running),
        );
        let bytes = journal.to_bytes().expect("the journal writes");
        let back = Journal::from_bytes(&bytes).expect("the journal reads");
        assert_eq!(back, journal);
    }

    /// A file of another version is not a corrupt file.
    #[test]
    fn another_version_is_not_a_corrupt_file() {
        let bytes = br#"{"v":99,"tasks":[]}"#;
        match Journal::from_bytes(bytes) {
            Err(JournalError::UnsupportedVersion { found, expected }) => {
                assert_eq!(found, 99);
                assert_eq!(expected, JOURNAL_VERSION);
            }
            other => panic!("another version must be reported as such: {other:?}"),
        }
    }

    /// The bitmap of the done chunks survives the round trip.
    #[test]
    fn the_bitmap_survives_the_round_trip() {
        let mut task = JournalTask::new("t1", "web-1", "root@192.0.2.10:22")
            .with_paths("/tmp/a", "/srv/a")
            .with_source(1600, 7, 400);
        let mut set = ChunkSet::new(1600, 400);
        set.mark_done(0);
        set.mark_done(2);
        task.set_bitmap(set.bits());
        assert_eq!(task.done_indices(), vec![0, 2]);
        assert_eq!(task.pending_indices(), vec![1, 3]);
        assert_eq!(task.done_bytes(), 800);
    }

    /// Read-back on Windows: the journal file carries the explicit
    /// owner-only DACL through the atomic writer's protected descriptor.
    #[cfg(windows)]
    #[test]
    fn on_windows_the_journal_file_is_owner_only_without_restricting_its_directory() {
        let base = std::env::temp_dir().join(format!(
            "emuterra-journal-dacl-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let dir = base.join("transfers");
        let path = dir.join("journal.json");
        // The parent can be shared; this write must restrict only its journal
        // file and leave the directory's DACL unchanged.
        fs::create_dir_all(&dir).unwrap();
        let mut journal = Journal::new();
        journal.push(
            JournalTask::new("t1", "web-1", "root@192.0.2.10:22")
                .with_paths("/tmp/a", "/srv/a")
                .with_source(1000, 7, 400)
                .with_state(JournalState::Running),
        );
        let mut sink = JournalSink::new(path.clone(), Duration::ZERO);
        sink.flush(&journal, Instant::now())
            .expect("the journal writes");
        emuterra_fsutil::check_owner_only(&path)
            .expect("the journal file is owner-only whatever the directory grants");
        let _ = fs::remove_dir_all(&base);
    }
}
