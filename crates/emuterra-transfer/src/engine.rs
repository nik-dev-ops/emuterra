//! The **scheduler**: a hundred tasks without SSH.
//!
//! The engine is a state machine. It is fed **events** and **the time** and it
//! answers **actions**; it never opens a socket, never spawns a thread, never
//! sleeps and never reads the clock. A [`Backend`] performs the actions and the
//! driver feeds the results back as events, so the whole hundred-task run
//! happens in memory, in milliseconds and in the same order every time.
//!
//! ## The shape of a task
//!
//! ```text
//! Queued ──stat──▶ Running ──all chunks done──▶ stat ──▶ Verifying
//!                                                            │
//!                                          ┌─────────────────┴──────────────┐
//!                                          ▼                                ▼
//!                                    AtomicReplace                       Failed
//!                                          │
//!                                          ▼
//!                                        Done
//! ```
//!
//! Every step of that line is a decision, and the decisions are in the code
//! beside the step they decide.
//!
//! ## The seven decisions
//!
//! * **Work starts on a tick, never on an enqueue.** A task that is enqueued
//!   waits in the queue until the engine is asked to look at it. That is what
//!   makes a **priority** mean anything: a file enqueued a moment later with a
//!   higher priority overtakes the queue instead of joining a flight that has
//!   already started.
//! * **The memory ceiling is an account and not a hope**. Every read is taken
//!   out of one [`Budget`] before the action that would allocate it is emitted,
//!   and the bytes come back when the write that consumed them is done. A
//!   scheduler that emitted a read whose buffer the budget refuses would make
//!   the ceiling a number in a file.
//! * **A chunk is retried, not a file**. A failed chunk is read again and the
//!   chunks around it are not touched.
//! * **The jitter's random draw is an argument.** The engine cannot draw a
//!   random number and still be reproducible, so the draw comes from a
//!   [`Jitter`] the caller may replace; the default is a deterministic
//!   sequence.
//! * **A failure of one side pauses that side.** `ENOSPC` on the remote pauses
//!   every task whose destination is remote, with the reason, and the tasks on
//!   the other side carry on.
//! * **The destination is replaced only at the end.** The bytes are written to a
//!   part file and renamed over the destination; a cancelled or failed task
//!   leaves the destination exactly as it was, and the part file is cleaned up.
//! * **The part file belongs to the transfer, not to the run**. Its name carries
//!   the **journal's task id** — the id the transfer has in the journal — and
//!   not the engine's own number, which is new in every run. A resumed task
//!   therefore writes into the part file the killed run left, and the chunks
//!   that were already transferred are still in it; a part file named after the
//!   *run* would leave the resumed transfer writing into an empty file, and the
//!   destination would be replaced with a file of holes.
//!
//! ## The resume
//!
//! [`Engine::restore`] puts the tasks of a **journal** back into the queue.
//! The **rule** is the journal's ([`Journal::restore`]): which tasks are
//! offered for a resume, which source changes are refused and which chunks
//! are still to do are decided there and nowhere else. The engine's part is
//! to put the offered tasks into the queue with the chunks that are **done**,
//! and two decisions are in it:
//!
//! * **The file is cut at the journal's chunk size**, not at the one the
//!   settings would give today: the done chunks are **numbers**, and a number
//!   means nothing without the size the file was cut at.
//! * **A task the person paused stays paused.** The journal records
//!   `Paused` because the person stopped it, and a restart is not the person
//!   saying "start it again".

use std::collections::BTreeMap;
use std::fmt;
use std::time::{Duration, Instant};

use emuterra_session::Settings;

use crate::adaptive::{AdaptiveConfig, Controller};
use crate::budget::{Budget, Grant};
use crate::chunk::ChunkSet;
use crate::journal::{
    Journal, JournalState, JournalTask, RestoreOutcome, RestoreRefusal, RestoreTask, SourceFacts,
    TransferDirection,
};
use crate::levels::{LevelSettings, Levels};
use crate::retry::RetryPolicy;
use crate::TransferSettings;

/// The megabytes in a byte.
const MB: u64 = 1024 * 1024;

/// The identifier of a task.
///
/// The engine hands it out; a caller never chooses one. Zero is never a
/// task, so a `TaskId` that came from nowhere is not a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TaskId(pub u64);

/// Which side of a transfer a thing is on.
///
/// The side matters for exactly one rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// This machine.
    Local,
    /// The server.
    Remote,
}

impl Side {
    /// The name the side is called in a message.
    pub fn name(self) -> &'static str {
        match self {
            Side::Local => "local",
            Side::Remote => "remote",
        }
    }
}

/// How urgent a task is.
///
/// **Zero is the most urgent.** The engine sorts the queue by the priority
/// first and by the order of arrival second, so a task of priority 1 never
/// overtakes a task of priority 0 that arrived earlier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Priority(u8);

impl Priority {
    /// The most urgent priority.
    pub const HIGHEST: Priority = Priority(0);

    /// A priority of the given level. Zero is the most urgent.
    pub fn new(level: u8) -> Self {
        Priority(level)
    }

    /// The level of the priority — zero is the most urgent.
    pub fn level(self) -> u8 {
        self.0
    }
}

/// Why a transfer stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferError {
    /// A failure that may go away: a dropped connection, a timeout.
    Transient(String),
    /// A failure that will not go away.
    Permanent(String),
    /// The destination is out of space — on the given side.
    NoSpace {
        /// The side that ran out of space.
        side: Side,
    },
    /// The source changed while it was being read.
    Drift {
        /// What the engine saw.
        detail: String,
    },
    /// The verification found a difference.
    VerifyMismatch {
        /// What the engine saw.
        detail: String,
    },
}

impl fmt::Display for TransferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TransferError::Transient(detail) => write!(f, "transient failure: {detail}"),
            TransferError::Permanent(detail) => write!(f, "permanent failure: {detail}"),
            TransferError::NoSpace { side } => {
                write!(f, "out of space on the {} side", side.name())
            }
            TransferError::Drift { detail } => write!(f, "the source changed: {detail}"),
            TransferError::VerifyMismatch { detail } => write!(f, "verification failed: {detail}"),
        }
    }
}

/// Which half of a verification is being computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HashPhase {
    /// The source is being hashed.
    Source,
    /// The destination is being hashed.
    Destination,
}

/// The state of a file, as the design writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileState {
    /// Waiting for a slot.
    Queued {
        /// How urgent the task is.
        priority: Priority,
    },
    /// Being hashed.
    Hashing {
        /// Which half.
        phase: HashPhase,
    },
    /// Moving bytes.
    Running {
        /// The bytes that are done.
        done: u64,
        /// The chunks that are done.
        chunks_done: u64,
        /// The channel the task runs on.
        channel: usize,
    },
    /// Stopped, and can be started again.
    Paused {
        /// The bytes that are done.
        done: u64,
        /// Why the task is paused — the reason is never empty.
        reason: String,
    },
    /// The bytes are all there and the destination is being checked.
    Verifying,
    /// The part file is being renamed over the destination.
    AtomicReplace {
        /// The part file's path.
        temp: String,
    },
    /// Finished.
    Done {
        /// How long it took.
        elapsed: Duration,
        /// How many bytes moved.
        bytes: u64,
    },
    /// Stopped for good.
    Failed {
        /// How many attempts were made.
        attempts: u32,
        /// Why it stopped.
        last_error: TransferError,
    },
    /// Stopped by the person.
    Cancelled,
}

/// What the verification says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verification {
    /// The destination may be replaced.
    Passed,
    /// The destination may **not** be replaced.
    Mismatch {
        /// What the verifier saw.
        detail: String,
    },
    /// The verification needs **more** before it can answer.
    ///
    /// The `full` level reads the destination back, and the bytes of a file
    /// on the disk are not in the engine's hands: the driver fetches them
    /// and hands them over (see [`Engine::provide_destination_bytes`]). A
    /// verifier that answers `Passed` here would be answering about half a
    /// file, so the engine keeps the task in [`FileState::Verifying`] and
    /// waits.
    Pending,
}

/// Something that happened.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The clock moved; the engine may start new work.
    Tick,
    /// A chunk was read into memory.
    ChunkRead {
        /// The task the chunk belongs to.
        task: TaskId,
        /// The chunk's number.
        chunk: u64,
    },
    /// A chunk was written to the destination.
    ChunkWritten {
        /// The task the chunk belongs to.
        task: TaskId,
        /// The chunk's number.
        chunk: u64,
    },
    /// Bytes acknowledged within a chunk that has not finished yet.
    ChunkProgress {
        /// The task the chunk belongs to.
        task: TaskId,
        /// The chunk's number.
        chunk: u64,
        /// The acknowledged prefix of this chunk.
        done: u64,
    },
    /// The source answered a stat.
    Stat {
        /// The task that asked.
        task: TaskId,
        /// The size the source reports now.
        size: u64,
        /// The modification time the source reports now.
        mtime: u64,
    },
    /// The part file was renamed over the destination.
    Replaced {
        /// The task that was replaced.
        task: TaskId,
    },
    /// The part file's size was measured.
    ///
    /// The answer is the **file system's** own: the number of bytes that are
    /// really in the file the bytes are written to.
    Measured {
        /// The task that asked.
        task: TaskId,
        /// The size the file has now.
        ///
        /// **Zero** means "there is no such file": a part file that was
        /// deleted by hand, or a transfer that was killed before it wrote
        /// anything, has no bytes at all.
        size: u64,
    },
    /// Something failed.
    Failed {
        /// The task it happened to.
        task: TaskId,
        /// The chunk it happened to — `None` when it is not about one chunk.
        chunk: Option<u64>,
        /// Why it failed.
        error: TransferError,
    },
}

/// Something the engine asks the backend to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Read a chunk of the source into memory.
    Read {
        /// The task the chunk belongs to.
        task: TaskId,
        /// The chunk's number.
        chunk: u64,
        /// The offset in the file.
        offset: u64,
        /// How many bytes.
        len: u64,
        /// The channel to read on.
        channel: usize,
        /// The path the bytes come from.
        source: String,
    },
    /// Write a chunk to the destination.
    Write {
        /// The task the chunk belongs to.
        task: TaskId,
        /// The chunk's number.
        chunk: u64,
        /// The offset in the file.
        offset: u64,
        /// How many bytes.
        len: u64,
        /// The channel to write on.
        channel: usize,
        /// The path the bytes go to — the part file, or the destination itself
        /// when the atomic replace is skipped.
        path: String,
        /// Whether the transfer **continues** the bytes that are already in
        /// the file.
        ///
        /// A **resumed** transfer continues: the chunks that were transferred
        /// before the program stopped are still in the part file, and they
        /// are wanted. A transfer that starts from the beginning does not:
        /// whatever an earlier run left in the file is not ours, and the file
        /// is truncated before the first write.
        ///
        /// The engine is the only one that knows this — it is the one that
        /// restored the task — so it says it here, and the backend does what
        /// it is told.
        resumed: bool,
    },
    /// Ask the source for its size and modification time.
    Stat {
        /// The task that asks.
        task: TaskId,
        /// The path that is asked about.
        source: String,
    },
    /// Measure the file the bytes are written to — the **part file** of a
    /// resumed transfer.
    ///
    /// The engine cannot stat a file, so the **driver** measures it and
    /// hands the number over (see [`Event::Measured`]).
    ///
    /// ## Why a resumed transfer asks
    ///
    /// The journal says which chunks were transferred before the program
    /// stopped, and the resume trusts it — but the journal is a **record**,
    /// not a measurement: the part file may be gone (deleted by hand) or
    /// **short** (the journal was written with `fsync`, the part file was
    /// not). A resume that trusted the record would write the missing chunks
    /// at their offsets into a file that is not there, the file would be
    /// **extended with zeros**, and the destination would be replaced with a
    /// file of holes — while the size of the result is exactly the size of
    /// the source, so the shipped `length` verification would pass it.
    ///
    /// So the **real size** decides which of the journal's chunks are really
    /// done: a chunk that is not wholly inside the file is not there, and it
    /// is asked for again.
    Measure {
        /// The task that asks.
        task: TaskId,
        /// The path that is measured.
        path: String,
    },
    /// Rename the part file over the destination.
    AtomicReplace {
        /// The task that is being replaced.
        task: TaskId,
        /// The part file's path.
        temp: String,
        /// The path the part file is renamed over.
        destination: String,
    },
    /// Throw the part file away — the task was cancelled or failed.
    Cleanup {
        /// The task the part file belongs to.
        task: TaskId,
        /// The part file's path.
        temp: String,
    },
}

/// The thing that performs the engine's actions.
///
/// The engine knows **what** has to happen and the backend knows **how**. The
/// backend answers with the events its actions caused, and the driver feeds
/// them back.
pub trait Backend {
    /// Performs one action and answers the events it caused.
    fn perform(&mut self, action: Action, now: Instant) -> Vec<Event>;
}

/// The hook that checks a finished file before it replaces the destination.
///
/// The verifier is handed the task and may ask for more actions — the `full`
/// level has to read the destination back — so it is given the list of
/// actions it may add to.
///
/// ## The bytes the verifier needs
///
/// The engine never holds the bytes itself: the backend reads them and the
/// driver hands them over. That is why the trait has three methods that
/// **feed** the verifier and three that say what the verifier wants:
///
/// | the driver asks | the driver does | the verifier gets |
/// |---|---|---|
/// | [`Verifier::hashes_in_flight`] | the bytes of every chunk that leaves the source | [`Verifier::hash_chunk`] |
/// | [`Verifier::hashes_written_bytes`] | the bytes of every chunk that lands on the destination | [`Verifier::hash_written`] |
/// | [`Verifier::reads_destination_back`] | the destination's bytes, read back from the disk | [`Verifier::hash_destination`] |
///
/// Every one of them has a **default** that does nothing, so a verifier that
/// compares nothing (the one that accepts everything) is still a verifier.
pub trait Verifier {
    /// Verifies a task whose bytes are all transferred.
    fn verify(
        &mut self,
        task: &TaskView,
        actions: &mut Vec<Action>,
    ) -> Result<Verification, TransferError>;

    /// The bytes of a chunk that **leave the source**.
    ///
    /// The default does nothing: a verifier that does not hash in flight
    /// never sees the bytes.
    fn hash_chunk(&mut self, _task: &TaskView, _chunk: u64, _bytes: &[u8]) {}

    /// The bytes that are **written** to the destination.
    ///
    /// The default does nothing. The `local` level wants them: it compares
    /// the bytes that left the source with the bytes that landed.
    fn hash_written(&mut self, _task: &TaskView, _chunk: u64, _bytes: &[u8]) {}

    /// The bytes of the destination that were **read back**.
    ///
    /// The default does nothing. The `full` level wants them: it proves that
    /// the bytes that landed are the bytes that are on the disk.
    fn hash_destination(&mut self, _task: &TaskView, _offset: u64, _bytes: &[u8]) {}

    /// Whether the verifier wants the bytes that leave the source.
    fn hashes_in_flight(&self) -> bool {
        false
    }

    /// Whether the verifier wants the bytes that are written.
    fn hashes_written_bytes(&self) -> bool {
        false
    }

    /// Whether the verifier wants the destination **read back**, and how many
    /// bytes of it it has got.
    ///
    /// `Some(bytes)` means "yes, and I have this many so far" — the driver
    /// reads the rest and hands it over (see
    /// [`Engine::provide_destination_bytes`]).
    fn reads_destination_back(&self, _task: &TaskView) -> Option<u64> {
        None
    }

    /// The note of the last verification of a task — **why** a level fell back
    /// to another one.
    ///
    /// The default is `None`: a verifier that compares one thing with one
    /// thing has nothing to say.
    fn note(&self, _task: &TaskView) -> Option<String> {
        None
    }

    /// Whether the verifier wants the **destination's real size**.
    ///
    /// The engine cannot stat a file — it is sans-IO — so a verifier that
    /// compares the destination's size asks the **driver** for it (see
    /// [`Engine::awaiting_destination_size`] and
    /// [`Engine::provide_destination_size`]). The default is `false`: a
    /// verifier that compares nothing must not cost a round trip.
    fn wants_destination_size(&self, _task: &TaskView) -> bool {
        false
    }

    /// The task is over — the verifier may forget everything about it.
    fn forget(&mut self, _task: TaskId) {}
}

/// The hook that receives the journal's view of the engine.
///
/// The engine calls it after every change; the sink decides how often it
/// really writes.
pub trait JournalSink {
    /// The engine's whole snapshot, after a change.
    fn record(&mut self, tasks: &[TaskView]);
}

/// The verifier that accepts everything.
#[derive(Debug, Clone, Copy)]
pub struct AcceptAll;

impl Verifier for AcceptAll {
    fn verify(
        &mut self,
        _task: &TaskView,
        _actions: &mut Vec<Action>,
    ) -> Result<Verification, TransferError> {
        Ok(Verification::Passed)
    }
}

/// Where the jitter's random draw comes from.
///
/// The engine cannot draw a random number and still be reproducible, so the
/// draw is somebody else's decision. The default is a deterministic sequence,
/// so two runs of the same test are the same run.
pub trait Jitter {
    /// The next draw, in `0.0..=1.0`.
    fn next(&mut self) -> f64;
}

/// The deterministic jitter — a counter, not a random number generator.
///
/// It is the same sequence on every run and on every machine, which is what
/// makes a test that depends on a backoff reproducible.
#[derive(Debug, Clone)]
pub struct DeterministicJitter {
    state: u64,
}

impl DeterministicJitter {
    /// A new sequence.
    pub fn new() -> Self {
        Self {
            state: 0x9E37_79B9_7F4A_7C15,
        }
    }
}

impl Default for DeterministicJitter {
    fn default() -> Self {
        Self::new()
    }
}

impl Jitter for DeterministicJitter {
    fn next(&mut self) -> f64 {
        // xorshift64* — a sequence, not a generator: the same calls give the
        // same numbers on every machine and every run.
        self.state ^= self.state >> 12;
        self.state ^= self.state << 25;
        self.state ^= self.state >> 27;
        let value = self.state.wrapping_mul(0x2545_F491_4F6C_DD1D);
        ((value >> 11) as f64) / ((1u64 << 53) as f64)
    }
}

/// The chunks of a file that are **already done** — the work of a resumed
/// transfer that is not work any more.
///
/// The chunk size is part of it, and it is not decoration: the numbers of the
/// done chunks mean nothing without the size they were cut at. A resume
/// therefore uses the size the **journal** recorded and not the size the
/// settings would give today — the chunks that are done belong to the file as
/// it was cut then.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DoneChunks {
    /// The size of one chunk, as the journal recorded it.
    pub chunk_size: u64,
    /// The numbers of the chunks that are done.
    pub chunks: Vec<u64>,
}

impl DoneChunks {
    /// The chunks that are done, cut at `chunk_size`.
    pub fn new(chunk_size: u64, chunks: impl IntoIterator<Item = u64>) -> Self {
        Self {
            chunk_size,
            chunks: chunks.into_iter().collect(),
        }
    }
}

/// A file the engine is asked to move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileTask {
    /// The session the task belongs to — an alias, never a secret.
    pub session: String,
    /// The path the bytes are read from.
    pub source: String,
    /// The path the bytes are written to.
    pub destination: String,
    /// The size of the source.
    pub size: u64,
    /// The modification time of the source — zero means "not known".
    pub mtime: u64,
    /// How urgent the task is.
    pub priority: Priority,
    /// The side the source is on.
    pub source_side: Side,
    /// The side the destination is on.
    pub destination_side: Side,
    /// The chunks that are **already done** — `None` for a task that starts
    /// from the beginning.
    pub done: Option<DoneChunks>,
    /// The **id of the transfer** — the id the journal carries and the id the
    /// part file's name carries.
    ///
    /// `None` means "the id the runner writes": the **destination and the
    /// source**, joined (see [`transfer_id`]) — the runner writes the
    /// destination's path as the journal's task id, so a task that says
    /// nothing carries the same id the journal will.
    pub transfer_id: Option<String>,
}

impl FileTask {
    /// A task of the given size, from `source` to `destination`.
    ///
    /// The sides are the **remote** source and the **local** destination,
    /// because that is the shape of a **download** (the server's bytes come
    /// here); the other way round says so with [`FileTask::with_sides`].
    pub fn new(source: impl Into<String>, destination: impl Into<String>, size: u64) -> Self {
        Self {
            session: String::new(),
            source: source.into(),
            destination: destination.into(),
            size,
            mtime: 0,
            priority: Priority::HIGHEST,
            source_side: Side::Remote,
            destination_side: Side::Local,
            done: None,
            transfer_id: None,
        }
    }

    /// The task belongs to this session.
    pub fn with_session(mut self, session: impl Into<String>) -> Self {
        self.session = session.into();
        self
    }

    /// The task has this priority.
    pub fn with_priority(mut self, priority: Priority) -> Self {
        self.priority = priority;
        self
    }

    /// The task's source and destination are on these sides.
    pub fn with_sides(mut self, source: Side, destination: Side) -> Self {
        self.source_side = source;
        self.destination_side = destination;
        self
    }

    /// The source's modification time.
    pub fn with_mtime(mut self, mtime: u64) -> Self {
        self.mtime = mtime;
        self
    }

    /// The chunks of this file that are **already done**.
    ///
    /// The chunk size is the one the file was cut at — the size a journal
    /// recorded, not the size the settings would give today. The engine
    /// honours both: the task is read and written in pieces of that size, and
    /// the chunks named here are not asked for again.
    pub fn with_done_chunks(
        mut self,
        chunk_size: u64,
        chunks: impl IntoIterator<Item = u64>,
    ) -> Self {
        self.done = Some(DoneChunks::new(chunk_size, chunks));
        self
    }

    /// The **id of the transfer**.
    ///
    /// The id is what the journal carries for the task and what the **part
    /// file's name** carries: the part file belongs to the *transfer* and not
    /// to the *run*, so a resumed task writes into the part file the killed
    /// run left and the chunks that were already transferred are still in it.
    ///
    /// A task that says nothing carries the **destination and the source** as
    /// its id (see [`transfer_id`]) — which is what the runner writes as the
    /// journal's task id, so the two agree without either of them inventing a
    /// second answer.
    pub fn with_transfer_id(mut self, id: impl Into<String>) -> Self {
        self.transfer_id = Some(id.into());
        self
    }
}

/// The engine's view of one task.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskView {
    /// The task's identifier.
    pub id: TaskId,
    /// The session the task belongs to.
    pub session: String,
    /// The path the bytes are read from.
    pub source: String,
    /// The path the bytes are written to.
    pub destination: String,
    /// The size of the source.
    pub size: u64,
    /// The bytes that are done.
    pub done: u64,
    /// Bytes read back from the destination during full verification.
    pub verification_done: u64,
    /// The size of one chunk.
    pub chunk_size: u64,
    /// The chunks that are done — what the journal writes.
    pub done_chunks: Vec<u64>,
    /// How urgent the task is.
    pub priority: Priority,
    /// The side the source is on.
    pub source_side: Side,
    /// The side the destination is on.
    pub destination_side: Side,
    /// The state of the task.
    pub state: FileState,
    /// The note of the last verification — **why** a level fell back to
    /// another one.
    pub note: Option<String>,
    /// Whether the task was **resumed** — some of its chunks were done in an
    /// earlier run.
    ///
    /// A resumed task's source cannot be hashed in full: the bytes of the
    /// chunks that were done before are not in this run's hands.
    pub resumed: bool,
    /// The **destination's** size, as the driver measured it.
    ///
    /// It is `None` while the driver has not answered the engine's question
    /// (see [`Engine::awaiting_destination_size`]). A verifier that compares
    /// the destination's size asks for it; a verifier that compares the
    /// engine's own **counter** of the bytes it wrote compares a number with
    /// itself, and that is not a verification.
    pub destination_size: Option<u64>,
}

/// The engine's settings — every number comes from the schema and from
/// nowhere else.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EngineSettings {
    /// The chunk size, the small-file threshold and the memory ceiling.
    pub transfer: TransferSettings,
    /// The three levels of parallelism.
    pub levels: LevelSettings,
    /// The adaptive controller's numbers.
    pub adaptive: AdaptiveConfig,
    /// The backoff a failed chunk waits.
    pub retry: RetryPolicy,
    /// `transfer.priority_levels` — how many priority levels there are.
    pub priority_levels: usize,
    /// `transfer.atomic_replace` — write to a part file and rename it.
    pub atomic_replace: bool,
    /// `transfer.atomic_replace_space_threshold_mb` — above this the atomic
    /// replace is skipped, so the disk is not filled twice over.
    pub atomic_replace_space_threshold_bytes: u64,
}

impl EngineSettings {
    /// Reads the keys out of the settings.
    ///
    /// A key that is **absent** falls back to the schema's own default, so
    /// this module holds no second copy of a default that could drift.
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            transfer: TransferSettings::from_settings(settings),
            levels: LevelSettings::from_settings(settings),
            adaptive: AdaptiveConfig::from_settings(settings),
            retry: RetryPolicy::from_settings(settings),
            priority_levels: unsigned(settings.int_or_default("transfer.priority_levels")).max(1),
            atomic_replace: settings.bool_or_default("transfer.atomic_replace"),
            atomic_replace_space_threshold_bytes: (unsigned(
                settings.int_or_default("transfer.atomic_replace_space_threshold_mb"),
            ) as u64)
                .saturating_mul(MB),
        }
    }
}

/// The internal phase of a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Waiting for a slot.
    Queued,
    /// The first stat is outstanding.
    StatInitial,
    /// Moving bytes.
    Transferring,
    /// The last stat is outstanding.
    StatFinal,
    /// The destination is being checked.
    Verifying,
    /// The part file is being renamed over the destination.
    Replacing,
    /// Stopped, and can be started again.
    Paused,
    /// Finished.
    Done,
    /// Stopped for good.
    Failed,
    /// Stopped by the person.
    Cancelled,
}

impl Phase {
    /// Whether the phase can still produce work.
    fn active(self) -> bool {
        matches!(
            self,
            Phase::Queued
                | Phase::StatInitial
                | Phase::Transferring
                | Phase::StatFinal
                | Phase::Verifying
                | Phase::Replacing
        )
    }
}

/// The action a resumed task must ask for again, when the phase it was
/// paused in had an action of its own outstanding (the stat of the first or
/// final phase, or the replace).
enum ResumeAction {
    Stat,
    AtomicReplace,
}

/// A chunk that has been read and is waiting to be written.
struct Inflight {
    /// The right to hold the bytes; dropping it gives them back.
    grant: Grant,
    /// When the read was asked for — the round trip is measured against it.
    emitted_at: Instant,
}

/// One task, as the engine holds it.
struct Task {
    id: TaskId,
    session: String,
    source: String,
    destination: String,
    size: u64,
    mtime: u64,
    priority: Priority,
    source_side: Side,
    destination_side: Side,
    chunk_size: u64,
    chunks: ChunkSet,
    /// The path the bytes are written to.
    write_path: String,
    phase: Phase,
    /// The phase a paused task returns to.
    paused_from: Phase,
    /// The action to emit again after a resume, for the phases whose work is
    /// not driven by the transfer loop itself.
    resume_action: Option<ResumeAction>,
    /// Why the task is paused.
    pause_reason: String,
    /// Why the task failed.
    error: Option<TransferError>,
    /// The chunks that are read and waiting to be written.
    inflight: BTreeMap<u64, Inflight>,
    /// Acknowledged prefixes of chunks that are still being written.
    inflight_progress: BTreeMap<u64, u64>,
    /// The chunk that is read next — set when a chunk has to be retried.
    next: Option<u64>,
    /// The time at which a failed chunk may be read again.
    ready_at: Option<Instant>,
    /// The attempts of the chunk that failed.
    attempt: u32,
    /// The attempts of the file itself.
    file_attempt: u32,
    /// Whether the first stat has come back.
    stat_seen: bool,
    /// When the task was started.
    started_at: Option<Instant>,
    /// When the task finished.
    finished_at: Option<Instant>,
    /// The channel the task runs on.
    channel: usize,
    /// The verification levels chosen.
    levels: Levels,
    /// The note of the last verification — **why** a level fell back to
    /// another one.
    ///
    /// The note is the **task's** own: the verifier forgets the task when
    /// it is over, and the reason a level fell back outlives it.
    note: Option<String>,
    /// Whether the task was resumed — some of its chunks were done in an
    /// earlier run.
    resumed: bool,
    /// Whether the **part file** has been measured.
    ///
    /// A resumed task waits for the answer before it treats the journal's
    /// done chunks as done: the journal is a record and the file is the
    /// truth (see [`Action::Measure`]).
    measured: bool,
    /// The size of the **part file**, as the driver measured it.
    part_size: Option<u64>,
    /// The **id of the transfer** — the id the journal carries and the id the
    /// part file's name carries.
    transfer_id: String,
    /// The **destination's** size, as the driver measured it.
    ///
    /// It is `None` until the driver answers the engine's question (see
    /// [`Engine::awaiting_destination_size`]): the engine is sans-IO and
    /// cannot stat a file, and the **counter** of the bytes it wrote is not
    /// the size of the file that is really there.
    destination_size: Option<u64>,
    /// Bytes the verifier has read back from the destination.
    verification_done: u64,
}

impl Task {
    /// The state, as the design writes it.
    fn state(&self) -> FileState {
        match self.phase {
            Phase::Queued => FileState::Queued {
                priority: self.priority,
            },
            Phase::StatInitial | Phase::Transferring | Phase::StatFinal => FileState::Running {
                done: self.progress_done(),
                chunks_done: self.chunks.bits().done_count(),
                channel: self.channel,
            },
            Phase::Verifying => FileState::Verifying,
            Phase::Replacing => FileState::AtomicReplace {
                temp: self.write_path.clone(),
            },
            Phase::Paused => FileState::Paused {
                done: self.progress_done(),
                reason: self.pause_reason.clone(),
            },
            Phase::Done => FileState::Done {
                elapsed: self.elapsed(),
                bytes: self.chunks.done_bytes(),
            },
            Phase::Failed => FileState::Failed {
                attempts: self.attempt.max(self.file_attempt),
                last_error: self
                    .error
                    .clone()
                    .unwrap_or_else(|| TransferError::Permanent("unknown failure".to_string())),
            },
            Phase::Cancelled => FileState::Cancelled,
        }
    }

    /// How long the task took.
    ///
    /// The two instants are the ones the caller handed in; the engine never
    /// reads the clock, so a task that has not finished has no elapsed time
    /// yet.
    fn elapsed(&self) -> Duration {
        match (self.started_at, self.finished_at) {
            (Some(start), Some(end)) => end.saturating_duration_since(start),
            _ => Duration::ZERO,
        }
    }

    /// The next chunk to read, or `None` when there is none.
    ///
    /// A chunk that is already in flight is skipped: it is being written, and
    /// reading it again would duplicate it.
    fn next_chunk(&self) -> Option<u64> {
        if let Some(chunk) = self.next {
            return Some(chunk);
        }
        let mut index = self.chunks.next_missing()?;
        let count = self.chunks.chunk_count();
        while self.inflight.contains_key(&index) {
            index += 1;
            if index >= count {
                return None;
            }
        }
        Some(index)
    }

    /// The offset of a chunk in the file.
    fn chunk_offset(&self, chunk: u64) -> u64 {
        chunk * self.chunk_size
    }

    /// The length of a chunk — the last one is short.
    fn chunk_len(&self, chunk: u64) -> u64 {
        let offset = self.chunk_offset(chunk);
        if offset >= self.size {
            0
        } else {
            self.chunk_size.min(self.size - offset)
        }
    }

    /// A digest of everything about the task that a view can show changing.
    fn mark(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (self.phase as u64).hash(&mut hasher);
        self.progress_done().hash(&mut hasher);
        self.verification_done.hash(&mut hasher);
        (self.attempt, self.file_attempt).hash(&mut hasher);
        self.destination_size.hash(&mut hasher);
        self.note.hash(&mut hasher);
        self.pause_reason.hash(&mut hasher);
        hasher.finish()
    }

    /// The view of the task.
    fn view(&self) -> TaskView {
        let count = self.chunks.chunk_count();
        let mut done_chunks = Vec::new();
        for index in 0..count {
            if self.chunks.is_done(index) {
                done_chunks.push(index);
            }
        }
        TaskView {
            id: self.id,
            session: self.session.clone(),
            source: self.source.clone(),
            destination: self.destination.clone(),
            size: self.size,
            done: self.progress_done(),
            chunk_size: self.chunk_size,
            done_chunks,
            priority: self.priority,
            source_side: self.source_side,
            destination_side: self.destination_side,
            state: self.state(),
            note: self.note.clone(),
            resumed: self.resumed,
            destination_size: self.destination_size,
            verification_done: self.verification_done,
        }
    }

    /// The completed chunks plus acknowledged bytes of the chunks in flight.
    fn progress_done(&self) -> u64 {
        self.chunks.done_bytes()
            + self
                .inflight_progress
                .values()
                .copied()
                .fold(0u64, u64::saturating_add)
    }
}

/// The scheduler.
pub struct Engine {
    /// How many [`TaskView`]s have been built — see [`Engine::views_built`].
    views_built: std::sync::atomic::AtomicU64,
    settings: EngineSettings,
    tasks: Vec<Task>,
    budget: Budget,
    controller: Controller,
    journal: Option<Box<dyn JournalSink>>,
    verifier: Box<dyn Verifier>,
    jitter: Box<dyn Jitter>,
    /// The channel the next task is given.
    next_channel: usize,
    /// The identifier the next task gets.
    next_id: u64,
    /// The part files that have to be thrown away.
    cleanups: Vec<(TaskId, String)>,
    /// How many channels the driver has — the SFTP channels the files may
    /// be spread over.
    ///
    /// The number is the **driver's** (the number of channels it opened), so
    /// the engine does not hand a task a channel the driver cannot serve.
    /// `None` means "the levels decide" — the case of a driver that has one
    /// channel and no lanes.
    channel_count: Option<usize>,
    /// The **shared flight budget** — the ceiling of files all the engines
    /// that hold it may have in flight together. `None` is the
    /// single-engine case: the command line's own run, and every engine
    /// that was never given the account.
    flight: Option<std::sync::Arc<crate::budget::FlightBudget>>,
    /// The slots this engine holds out of that budget, one per file it has
    /// started and not yet settled. Dropping a slot gives it back, so the
    /// bookkeeping cannot leak: the settle pass drops the slots of the
    /// files that left the flight, and the engine's own end drops the rest.
    flight_slots: std::collections::BTreeMap<TaskId, crate::budget::FlightSlot>,
    /// Whether something changed and the journal has not been told yet.
    dirty: bool,
}

impl Engine {
    /// An engine with the settings read out of the schema.
    pub fn new(settings: &Settings) -> Self {
        Self::with_settings(EngineSettings::from_settings(settings))
    }

    /// An engine with the given settings.
    pub fn with_settings(settings: EngineSettings) -> Self {
        Self {
            views_built: std::sync::atomic::AtomicU64::new(0),
            budget: settings.transfer.budget(),
            controller: Controller::new(settings.adaptive),
            settings,
            tasks: Vec::new(),
            journal: None,
            verifier: Box::new(AcceptAll),
            jitter: Box::new(DeterministicJitter::new()),
            next_channel: 0,
            next_id: 1,
            cleanups: Vec::new(),
            dirty: false,
            channel_count: None,
            flight: None,
            flight_slots: std::collections::BTreeMap::new(),
        }
    }

    /// The shared flight budget of the hosts this engine belongs to.
    ///
    /// With it the engine may not start a file the budget refuses, however
    /// much its own controller wants: the ceiling is the **window's** rule
    /// over all hosts, and `transfer.max_files` stays the per-host ceiling
    /// the controller answers within.
    pub fn set_flight_budget(&mut self, budget: std::sync::Arc<crate::budget::FlightBudget>) {
        self.flight = Some(budget);
    }

    /// Replaces the engine's memory account with a **shared** one: the
    /// window's hosts move files out of one ceiling of buffered bytes, not
    /// one ceiling each.
    pub fn set_budget(&mut self, budget: crate::budget::Budget) {
        self.budget = budget;
    }

    /// How many channels the driver has.
    ///
    /// The driver opens the channels and tells the engine how many there
    /// are: a task is given a channel the driver can serve, and two tasks
    /// that are in flight at the same time are on **different** channels —
    /// which is what makes the files move at the same time.
    pub fn set_channel_count(&mut self, channels: usize) {
        self.channel_count = Some(channels.max(1));
    }

    /// The channel a task runs on.
    ///
    /// The channel is the task's own: it is given one when it starts, and it
    /// keeps it until it ends — so the bytes of a file always travel on the
    /// same channel.
    pub fn channel_of(&self, id: TaskId) -> Option<usize> {
        self.task_ref(id).map(|task| task.channel)
    }

    /// An engine whose jitter comes from the caller.
    ///
    /// The draw is an **argument** of the retry policy, so a caller that
    /// wants a different sequence — or a test that wants to pin it — hands
    /// one over.
    pub fn with_jitter(settings: EngineSettings, jitter: Box<dyn Jitter>) -> Self {
        let mut engine = Self::with_settings(settings);
        engine.jitter = jitter;
        engine
    }

    /// The journal the engine tells.
    pub fn set_journal(&mut self, journal: Box<dyn JournalSink>) {
        self.journal = Some(journal);
    }

    /// The verifier the engine asks.
    pub fn set_verifier(&mut self, verifier: Box<dyn Verifier>) {
        self.verifier = verifier;
    }

    /// The settings the engine was made with.
    pub fn settings(&self) -> &EngineSettings {
        &self.settings
    }

    /// The memory account — the ceiling of `transfer.max_memory_mb`.
    pub fn budget(&self) -> &Budget {
        &self.budget
    }

    /// Whether the verifier wants the bytes that leave the source.
    ///
    /// The **driver** asks: the engine never holds the bytes, so somebody
    /// else has to fetch them and hand them over.
    pub fn hashes_in_flight(&self) -> bool {
        self.verifier.hashes_in_flight()
    }

    /// Whether the verifier wants the bytes that are written.
    pub fn hashes_written_bytes(&self) -> bool {
        self.verifier.hashes_written_bytes()
    }

    /// The bytes of a chunk that **leave the source**.
    ///
    /// The driver hands them over right after the read it performed. A
    /// verifier that hashes in flight needs them, and a verifier that does
    /// not is never asked for them.
    pub fn hash_chunk(&mut self, task: TaskId, chunk: u64, bytes: &[u8]) {
        let Some(view) = self.task(task) else {
            return;
        };
        self.verifier.hash_chunk(&view, chunk, bytes);
    }

    /// The bytes that were **written** to the destination.
    ///
    /// The driver hands them over right after the write it performed: the
    /// `local` level compares the bytes that left the source with the bytes
    /// that landed.
    pub fn hash_written(&mut self, task: TaskId, chunk: u64, bytes: &[u8]) {
        let Some(view) = self.task(task) else {
            return;
        };
        self.verifier.hash_written(&view, chunk, bytes);
    }

    /// The tasks whose verification is waiting for the destination's bytes.
    ///
    /// Every entry is the task, the offset the bytes are wanted at and how
    /// many of them are wanted. The driver reads that range from the file
    /// the bytes were written to and hands it over (see
    /// [`Engine::provide_destination_bytes`]).
    pub fn awaiting_destination(&self) -> Vec<(TaskId, u64, u64)> {
        let mut wanted = Vec::new();
        for task in &self.tasks {
            if task.phase != Phase::Verifying {
                continue;
            }
            let view = task.view();
            let Some(have) = self.verifier.reads_destination_back(&view) else {
                continue;
            };
            if have >= task.size {
                continue;
            }
            let len = task.chunk_size.max(1).min(task.size - have);
            wanted.push((task.id, have, len));
        }
        wanted
    }

    /// The bytes of the destination, handed to the verifier.
    ///
    /// The verifier is asked again afterwards, and the task goes on: the
    /// destination is replaced, or it is not.
    pub fn provide_destination_bytes(
        &mut self,
        task: TaskId,
        offset: u64,
        bytes: &[u8],
        now: Instant,
    ) -> Vec<Action> {
        let mut actions = Vec::new();
        let Some(view) = self.task(task) else {
            return actions;
        };
        if !matches!(view.state, FileState::Verifying) {
            return actions;
        }
        if let Some(record) = self.task_mut(task) {
            record.verification_done = record
                .verification_done
                .max(offset.saturating_add(bytes.len() as u64));
        }
        let Some(view) = self.task(task) else {
            return actions;
        };
        self.verifier.hash_destination(&view, offset, bytes);
        let mut extra = Vec::new();
        let verdict = self.verifier.verify(&view, &mut extra);
        actions.extend(extra);
        let size = view.size;
        self.apply_verdict(task, verdict, size, now, &mut actions);
        self.dirty = true;
        actions
    }

    /// The path the task's bytes are written to — the **part file** when the
    /// atomic replace is on, the destination itself otherwise.
    ///
    /// It is the file a read-back has to read: the destination does not hold
    /// the bytes yet.
    pub fn write_path(&self, id: TaskId) -> Option<String> {
        self.task_ref(id).map(|task| task.write_path.clone())
    }

    /// The tasks whose verification is waiting for the **destination's size**.
    ///
    /// Every entry is the task and the path the size has to be measured on —
    /// the **part file** when the atomic replace is on, the destination itself
    /// otherwise, because that is the file the bytes are in.
    ///
    /// The engine cannot stat a file, so the **driver** measures it and hands
    /// the number over (see [`Engine::provide_destination_size`]). A verifier
    /// that compared the engine's own counter of the bytes it wrote would
    /// compare a number with itself, and a file that never landed would pass.
    pub fn awaiting_destination_size(&self) -> Vec<(TaskId, String)> {
        let mut wanted = Vec::new();
        for task in &self.tasks {
            if task.phase != Phase::Verifying {
                continue;
            }
            let view = task.view();
            if !self.verifier.wants_destination_size(&view) {
                continue;
            }
            if view.destination_size.is_some() {
                continue;
            }
            wanted.push((task.id, task.write_path.clone()));
        }
        wanted
    }

    /// The destination's size, handed to the verifier.
    ///
    /// The verifier is asked again afterwards, and the task goes on: the
    /// destination is replaced, or it is not.
    pub fn provide_destination_size(
        &mut self,
        task: TaskId,
        size: u64,
        now: Instant,
    ) -> Vec<Action> {
        let mut actions = Vec::new();
        let Some(view) = self.task(task) else {
            return actions;
        };
        if !matches!(view.state, FileState::Verifying) {
            return actions;
        }
        if let Some(record) = self.task_mut(task) {
            record.destination_size = Some(size);
        }
        let Some(view) = self.task(task) else {
            return actions;
        };
        let mut extra = Vec::new();
        let verdict = self.verifier.verify(&view, &mut extra);
        actions.extend(extra);
        let source_size = view.size;
        self.apply_verdict(task, verdict, source_size, now, &mut actions);
        self.dirty = true;
        actions
    }

    /// The note of the last verification of a task.
    pub fn verification_note(&self, id: TaskId) -> Option<String> {
        self.task_ref(id).and_then(|task| task.note.clone())
    }

    /// Puts a file into the queue and answers its identifier.
    ///
    /// Nothing starts here: the engine looks at the queue when it is asked to
    /// (see the module's doc).
    pub fn enqueue(&mut self, task: FileTask) -> TaskId {
        let id = TaskId(self.next_id);
        self.next_id += 1;
        // A priority beyond the configured levels is the *lowest* urgency
        // there is: a level that does not exist cannot be more urgent than
        // the most urgent level that does.
        let levels = self.settings.priority_levels.max(1) as u8;
        let priority = Priority::new(task.priority.level().min(levels - 1));
        // A resumed task is cut at the size the **journal** recorded: the
        // chunks that are done belong to the file as it was cut then, and a
        // different size would make their numbers mean something else.
        let chunk_size = match task.done.as_ref() {
            Some(done) if done.chunk_size > 0 => done.chunk_size,
            _ => self.chunk_size_for(task.size),
        };
        let mut chunks = ChunkSet::new(task.size, chunk_size);
        if let Some(done) = task.done.as_ref() {
            for index in &done.chunks {
                chunks.mark_done(*index);
            }
        }
        // The **id of the transfer** — the id the part file's name carries.
        // A task that says nothing carries the id the **runner** writes as
        // the journal's task id: the destination and the source, joined (see
        // [`transfer_id`]). The two agree by construction, and a resumed
        // task — which says the journal's id — writes into the part file the
        // killed run left.
        //
        // The destination alone would **not** do: two transfers in one run
        // may have the same destination, and the two would share one part
        // file and one journal id.
        let transfer = task
            .transfer_id
            .unwrap_or_else(|| transfer_id(&task.destination, &task.source));
        self.tasks.push(Task {
            id,
            session: task.session,
            source: task.source,
            destination: task.destination.clone(),
            size: task.size,
            mtime: task.mtime,
            priority,
            source_side: task.source_side,
            destination_side: task.destination_side,
            chunk_size,
            chunks,
            write_path: task.destination.clone(),
            phase: Phase::Queued,
            paused_from: Phase::Queued,
            resume_action: None,
            pause_reason: String::new(),
            error: None,
            inflight: BTreeMap::new(),
            inflight_progress: BTreeMap::new(),
            next: None,
            ready_at: None,
            attempt: 0,
            file_attempt: 0,
            stat_seen: false,
            started_at: None,
            finished_at: None,
            channel: 0,
            levels: Levels {
                pipeline_depth: 1,
                channels: 1,
                connections: 1,
                chunks_per_file: 1,
            },
            note: None,
            resumed: task.done.is_some(),
            measured: !task.done.is_some(),
            part_size: None,
            transfer_id: transfer,
            destination_size: None,
            verification_done: 0,
        });
        self.dirty = true;
        id
    }

    /// The chunk size of a file of the given size.
    ///
    /// A file **below** `transfer.small_file_kb` is one chunk, and a larger
    /// one is cut into `transfer.chunk_size_kb` chunks. An empty file is one
    /// empty chunk, and its chunk size has to be above zero or `chunks_for`
    /// has no answer.
    fn chunk_size_for(&self, size: u64) -> u64 {
        if size < self.settings.transfer.small_file_bytes {
            size.max(1)
        } else {
            self.settings.transfer.chunk_size_bytes.max(1)
        }
    }

    /// Puts the tasks of a **journal** back into the engine.
    ///
    /// The **rule** is the journal's: which tasks are offered for a resume,
    /// which source changes are refused and which chunks are still to do are
    /// decided by [`Journal::restore`] and by nothing else. This method is a
    /// thin call into it, and then it puts the tasks it was offered into the
    /// queue with the chunks that are done.
    ///
    /// The source of a task is asked about through `source_of`, which answers
    /// the size and the modification time of the source **as it is now** — the
    /// two facts a resume checks. A source whose size or whose modification
    /// time changed since the journal was written is **not** resumed: the
    /// chunks that are done belong to the file as it was then, and splicing
    /// two different files together is worse than starting again.
    ///
    /// The **time** is not read here: the engine is sans-IO, and a restored
    /// task starts on the next tick like any other.
    ///
    /// The answers are one per task of the journal, in the journal's order.
    pub fn restore<F>(&mut self, journal: &Journal, source_of: F) -> Vec<RestoreResult>
    where
        F: Fn(&JournalTask) -> Option<SourceFacts>,
    {
        let plan = journal.restore(source_of);
        let mut results = Vec::with_capacity(plan.outcomes.len());
        for outcome in plan.outcomes {
            match outcome {
                RestoreOutcome::Resume(task) => {
                    let Some(journal_task) = journal.task(&task.id) else {
                        // The journal cannot name a task it does not have; the
                        // plan said it resumes, and there is nothing to resume.
                        results.push(RestoreResult::Refused {
                            journal_id: task.id.clone(),
                            reason: RestoreRefusal::Missing,
                        });
                        continue;
                    };
                    let id = self.enqueue(restored_task(journal_task));
                    // A task the **person** paused stays paused: a transfer
                    // that was stopped on purpose before the program stopped is
                    // not started again by a restart.
                    if task.state == JournalState::Paused {
                        self.pause_with_reason(id, "paused before the program stopped");
                    }
                    results.push(RestoreResult::Resumed {
                        id,
                        journal_id: task.id.clone(),
                        task,
                    });
                }
                RestoreOutcome::Refused { id, reason } => {
                    results.push(RestoreResult::Refused {
                        journal_id: id,
                        reason,
                    });
                }
            }
        }
        results
    }

    /// Handles one event and answers the actions it causes.
    ///
    /// The events are the engine's whole input: a tick, a request that
    /// finished, a request that failed. The actions are its whole output.
    pub fn handle(&mut self, event: Event, now: Instant) -> Vec<Action> {
        let mut actions = Vec::new();
        // The part files that have to be thrown away go first: they are the
        // engine's leftovers and nothing else may happen before they are gone.
        for (task, temp) in std::mem::take(&mut self.cleanups) {
            actions.push(Action::Cleanup { task, temp });
        }
        let start = matches!(event, Event::Tick);
        match event {
            Event::Tick => {}
            Event::ChunkRead { task, chunk } => self.on_chunk_read(task, chunk, &mut actions),
            Event::ChunkWritten { task, chunk } => {
                self.on_chunk_written(task, chunk, now, &mut actions)
            }
            Event::ChunkProgress { task, chunk, done } => self.on_chunk_progress(task, chunk, done),
            Event::Stat { task, size, mtime } => self.on_stat(task, size, mtime, now, &mut actions),
            Event::Measured { task, size } => self.on_measured(task, size),
            Event::Replaced { task } => self.on_replaced(task, now),
            Event::Failed { task, chunk, error } => {
                self.on_failed(task, chunk, error, now, &mut actions)
            }
        }
        self.pump(now, start, &mut actions);
        self.flush_journal();
        actions
    }

    /// Records an acknowledged prefix without marking the chunk complete.
    fn on_chunk_progress(&mut self, id: TaskId, chunk: u64, done: u64) {
        let Some(task) = self.task_mut(id) else {
            return;
        };
        if task.phase != Phase::Transferring || !task.inflight.contains_key(&chunk) {
            return;
        }
        let done = done
            .saturating_sub(task.chunk_offset(chunk))
            .min(task.chunk_len(chunk));
        let progress = task.inflight_progress.entry(chunk).or_default();
        *progress = (*progress).max(done);
    }

    /// A chunk was read: ask for it to be written.
    fn on_chunk_read(&mut self, id: TaskId, chunk: u64, actions: &mut Vec<Action>) {
        let Some(task) = self.task_mut(id) else {
            return;
        };
        if task.phase != Phase::Transferring {
            return;
        }
        let len = task.chunk_len(chunk);
        let offset = task.chunk_offset(chunk);
        let channel = task.channel;
        let path = task.write_path.clone();
        let resumed = task.resumed;
        actions.push(Action::Write {
            task: id,
            chunk,
            offset,
            len,
            channel,
            path,
            resumed,
        });
    }

    /// A chunk was written: it is done, and its bytes are free again.
    fn on_chunk_written(
        &mut self,
        id: TaskId,
        chunk: u64,
        now: Instant,
        actions: &mut Vec<Action>,
    ) {
        let (rtt, len, complete) = {
            let Some(task) = self.task_mut(id) else {
                return;
            };
            if task.phase != Phase::Transferring {
                return;
            }
            let Some(inflight) = task.inflight.remove(&chunk) else {
                return;
            };
            task.inflight_progress.remove(&chunk);
            let Inflight { grant, emitted_at } = inflight;
            // The bytes go back to the account when the grant is dropped —
            // here, and here only.
            drop(grant);
            let len = task.chunk_len(chunk);
            let rtt = now.saturating_duration_since(emitted_at);
            task.chunks.mark_done(chunk);
            (rtt, len, task.chunks.is_complete())
        };
        self.controller.sample(len, rtt, 0, now);
        self.dirty = true;
        if complete {
            // Every byte is there. The source is asked once more whether it
            // changed while the bytes were moving.
            let source = self.source_of(id);
            if let Some(task) = self.task_mut(id) {
                task.phase = Phase::StatFinal;
            }
            actions.push(Action::Stat { task: id, source });
        }
    }

    /// The source answered a stat.
    fn on_stat(
        &mut self,
        id: TaskId,
        size: u64,
        mtime: u64,
        now: Instant,
        actions: &mut Vec<Action>,
    ) {
        let Some(phase) = self.task_ref(id).map(|task| task.phase) else {
            return;
        };
        if phase != Phase::StatInitial && phase != Phase::StatFinal {
            return;
        }
        // The drift rule: the source may not change while it is being read.
        let (size_changed, mtime_changed, expected_size, expected_mtime, source_side) = {
            let Some(task) = self.task_ref(id) else {
                return;
            };
            (
                size != task.size,
                task.mtime != 0 && mtime != 0 && mtime != task.mtime,
                task.size,
                task.mtime,
                task.source_side,
            )
        };
        if size_changed || mtime_changed {
            let detail = if size_changed {
                format!("the size is now {size} bytes, it was {expected_size}")
            } else {
                format!("the modification time is now {mtime}, it was {expected_mtime}")
            };
            self.pause_task(
                id,
                format!(
                    "the file is changing on the {} side: {detail}",
                    source_side.name()
                ),
            );
            return;
        }
        match phase {
            Phase::StatInitial => {
                // A **resumed** task waits for the part file to be measured:
                // the chunks the journal says are done are only done if the
                // bytes are really in the file, and the file is the truth.
                let waiting = {
                    let Some(task) = self.task_mut(id) else {
                        return;
                    };
                    task.stat_seen = true;
                    task.resumed && !task.measured
                };
                if waiting {
                    return;
                }
                if let Some(task) = self.task_mut(id) {
                    task.phase = Phase::Transferring;
                }
                self.dirty = true;
            }
            Phase::StatFinal => {
                {
                    let Some(task) = self.task_mut(id) else {
                        return;
                    };
                    task.phase = Phase::Verifying;
                }
                let Some(view) = self.task(id) else {
                    return;
                };
                let size = view.size;
                let mut extra = Vec::new();
                let verdict = self.verifier.verify(&view, &mut extra);
                actions.extend(extra);
                self.apply_verdict(id, verdict, size, now, actions);
            }
            _ => {}
        }
    }

    /// The part file was measured.
    ///
    /// ## The rule
    ///
    /// The **real size** of the file decides which of the journal's done
    /// chunks are really done. A chunk that is not **wholly** inside the file
    /// is not there — the bytes of it were never written, or they were lost
    /// with the page cache — and it is asked for again.
    ///
    /// The chunks that are wholly inside the file are left alone: they are
    /// the bytes the killed run transferred, and they are wanted.
    ///
    /// This is the difference between a **record** and a **measurement**: the
    /// journal says seven of sixteen chunks are done, and a part file that is
    /// two chunks long says that five of them are not there. Believing the
    /// journal would leave the destination with five chunks of **zeros** in
    /// front of the nine that were transferred — and the size of the result
    /// would be exactly the size of the source, so the shipped `length`
    /// verification would pass it.
    fn on_measured(&mut self, id: TaskId, size: u64) {
        let Some(task) = self.task_mut(id) else {
            return;
        };
        if !task.resumed {
            // Only a resumed task is measured: a transfer that starts from
            // the beginning truncates the file and wants every chunk.
            task.measured = true;
            return;
        }
        task.part_size = Some(size);
        task.measured = true;
        // The chunks that are not wholly inside the file are not done.
        let mut missing = Vec::new();
        for index in 0..task.chunks.chunk_count() {
            if task.chunks.is_done(index) && task.chunks.chunk_end(index) > size {
                missing.push(index);
            }
        }
        for index in missing {
            task.chunks.clear_done(index);
        }
        // The task starts when the source's stat has come back as well.
        let start = task.stat_seen && task.phase == Phase::StatInitial;
        if start {
            task.phase = Phase::Transferring;
        }
        self.dirty = true;
    }

    /// What the engine does with the verifier's answer.
    ///
    /// The three answers are the three things that can happen to a task whose
    /// bytes are all there: the destination may be replaced, it may **not**
    /// be replaced (and the part file is thrown away), or the verifier needs
    /// more before it can answer at all.
    fn apply_verdict(
        &mut self,
        id: TaskId,
        verdict: Result<Verification, TransferError>,
        size: u64,
        now: Instant,
        actions: &mut Vec<Action>,
    ) {
        // The note of the verification goes into the **task's** own record:
        // it says **why** a level fell back to another one, and the task
        // outlives the verifier's own memory of it.
        let note = self.task(id).and_then(|view| self.verifier.note(&view));
        if let Some(task) = self.task_mut(id) {
            task.note = note;
        }
        match verdict {
            Ok(Verification::Passed) => {
                if self.atomic_replace_for(size) {
                    let temp = self.write_path_of(id);
                    let destination = self.destination_of(id);
                    if let Some(task) = self.task_mut(id) {
                        task.phase = Phase::Replacing;
                    }
                    actions.push(Action::AtomicReplace {
                        task: id,
                        temp,
                        destination,
                    });
                } else {
                    if let Some(task) = self.task_mut(id) {
                        task.phase = Phase::Done;
                        task.finished_at = Some(now);
                    }
                    self.verifier.forget(id);
                }
                self.dirty = true;
            }
            Ok(Verification::Mismatch { detail }) => {
                self.fail_task(id, TransferError::VerifyMismatch { detail }, now, actions);
            }
            // The verifier needs more bytes: the task stays in `Verifying`
            // and waits for the driver (see
            // [`Engine::provide_destination_bytes`]).
            Ok(Verification::Pending) => {
                self.dirty = true;
            }
            Err(error) => {
                self.fail_task(id, error, now, actions);
            }
        }
    }

    /// The part file was renamed over the destination.
    fn on_replaced(&mut self, id: TaskId, now: Instant) {
        let Some(task) = self.task_mut(id) else {
            return;
        };
        if task.phase != Phase::Replacing {
            return;
        }
        task.phase = Phase::Done;
        task.finished_at = Some(now);
        self.verifier.forget(id);
        self.dirty = true;
    }

    /// Something failed.
    fn on_failed(
        &mut self,
        id: TaskId,
        chunk: Option<u64>,
        error: TransferError,
        now: Instant,
        actions: &mut Vec<Action>,
    ) {
        let Some(phase) = self.task_ref(id).map(|task| task.phase) else {
            return;
        };
        if phase == Phase::Done || phase == Phase::Cancelled {
            return;
        }
        // A failure that names a chunk belongs to the chunk that was in
        // flight when the call was made. A paused task has no chunks in
        // flight any more, and a stale failure arriving afterwards must not
        // resume it or fail it; the same goes for a chunk that was already
        // settled.
        if let Some(chunk) = chunk {
            let Some(task) = self.task_ref(id) else {
                return;
            };
            if task.phase != Phase::Transferring || !task.inflight.contains_key(&chunk) {
                return;
            }
        } else if phase == Phase::Paused {
            return;
        }
        // A failure of the destination's side pauses **every** task on that
        // side, with the reason.
        if let TransferError::NoSpace { side } = &error {
            let side = *side;
            let reason = error.to_string();
            self.pause_all(side, reason);
            return;
        }
        if let TransferError::Drift { detail } = &error {
            let detail = detail.clone();
            self.pause_task(id, format!("the file is changing: {detail}"));
            return;
        }
        // A failure that will not go away is not retried: the file fails at
        // once, with the reason.
        if matches!(error, TransferError::Permanent(_)) {
            if let Some(chunk) = chunk {
                if let Some(task) = self.task_mut(id) {
                    task.inflight.remove(&chunk);
                    task.inflight_progress.remove(&chunk);
                }
            }
            self.fail_task(id, error, now, actions);
            return;
        }
        // The bytes of a chunk that failed are gone: the grant is dropped and
        // the chunk is read again.
        if let Some(chunk) = chunk {
            // The attempt number and the backoff are computed **before** the
            // task is touched: the policy and the jitter are the engine's,
            // and the task is one of its own fields.
            let attempt = self.attempt_of(id).saturating_add(1);
            let may_retry = self.settings.retry.may_retry(attempt);
            let delay = if may_retry {
                let draw = self.jitter.next();
                self.settings
                    .retry
                    .delay(attempt.saturating_sub(1), draw)
                    .unwrap_or_default()
            } else {
                Duration::ZERO
            };
            {
                let Some(task) = self.task_mut(id) else {
                    return;
                };
                task.inflight.remove(&chunk);
                task.inflight_progress.remove(&chunk);
                task.attempt = attempt;
                if may_retry {
                    task.next = Some(chunk);
                    task.ready_at = Some(now + delay);
                    task.phase = Phase::Transferring;
                }
            }
            if may_retry {
                self.dirty = true;
            } else {
                self.fail_task(id, error, now, actions);
            }
            return;
        }
        // A failure of the file itself: the file is tried again, and the
        // chunks that are done stay done.
        let attempt = self.file_attempt_of(id).saturating_add(1);
        let may_retry = self.settings.retry.may_retry(attempt);
        {
            let Some(task) = self.task_mut(id) else {
                return;
            };
            task.file_attempt = attempt;
            if may_retry {
                task.phase = Phase::Queued;
                task.attempt = 0;
                task.next = None;
                task.ready_at = Some(now);
            }
        }
        if may_retry {
            self.dirty = true;
        } else {
            self.fail_task(id, error, now, actions);
        }
    }

    /// The task stops for good.
    fn fail_task(
        &mut self,
        id: TaskId,
        error: TransferError,
        now: Instant,
        actions: &mut Vec<Action>,
    ) {
        let mut temp = None;
        {
            let Some(task) = self.task_mut(id) else {
                return;
            };
            task.error = Some(error);
            task.phase = Phase::Failed;
            task.finished_at = Some(now);
            // The bytes of the chunks that were in flight are free again.
            task.inflight.clear();
            task.inflight_progress.clear();
            if task.write_path != task.destination {
                temp = Some(task.write_path.clone());
            }
        }
        if let Some(temp) = temp {
            actions.push(Action::Cleanup { task: id, temp });
        }
        self.verifier.forget(id);
        self.dirty = true;
    }

    /// Whether a file of the given size is written to a part file and renamed.
    ///
    /// `transfer.atomic_replace` says whether it is done at all, and
    /// `transfer.atomic_replace_space_threshold_mb` says above which size the
    /// double disk use is not worth it.
    fn atomic_replace_for(&self, size: u64) -> bool {
        self.settings.atomic_replace && size <= self.settings.atomic_replace_space_threshold_bytes
    }

    /// Starts queued work and issues the reads that may be issued.
    ///
    /// `start` is true only on a tick: **new work starts when the engine is
    /// asked to look at the queue**, and never in the middle of somebody
    /// else's completion — that is what lets a higher priority overtake.
    fn pump(&mut self, now: Instant, start: bool, actions: &mut Vec<Action>) {
        if start {
            self.start_queued(now, actions);
        }
        // One pass, by position: a look-up by id per task would make every
        // event cost the square of the queue.
        for index in 0..self.tasks.len() {
            visit();
            self.issue_resumed_action(index, actions);
            self.issue_read(index, now, actions);
        }
    }

    /// Emits the action a task paused in `StatFinal` or `Replacing` still
    /// waits for: the final stat or the atomic replace.
    fn issue_resumed_action(&mut self, index: usize, actions: &mut Vec<Action>) {
        let task = &mut self.tasks[index];
        let Some(action) = task.resume_action.take() else {
            return;
        };
        match action {
            ResumeAction::Stat => actions.push(Action::Stat {
                task: task.id,
                source: task.source.clone(),
            }),
            ResumeAction::AtomicReplace => actions.push(Action::AtomicReplace {
                task: task.id,
                temp: task.write_path.clone(),
                destination: task.destination.clone(),
            }),
        }
    }

    /// Starts as many queued tasks as the flight allows.
    ///
    /// The flight is the controller's number; the **shared budget** may cut
    /// it further, and a file the budget refuses stays queued: it is the
    /// hosts' number of files in flight that is bounded, not one engine's
    /// wish.
    fn start_queued(&mut self, now: Instant, actions: &mut Vec<Action>) {
        let flight = self.controller.decide(now);
        self.settle_flight();
        let mut running = self
            .tasks
            .iter()
            .filter(|task| task.phase.active() && task.phase != Phase::Queued)
            .count();
        while running < flight {
            let Some(id) = self.pick_queued(now) else {
                break;
            };
            let Some(size) = self.size_of(id) else {
                continue;
            };
            // The **shared budget**: a file in flight takes a slot of the
            // hosts' ceiling before the engine moves it out of the queue,
            // and the slot is held by this map until the settle pass sees
            // the file leave the flight.
            if let Some(budget) = &self.flight {
                let Some(slot) = budget.try_take() else {
                    break;
                };
                self.flight_slots.insert(id, slot);
            }
            let rtt = Duration::from_millis(self.controller.rtt_ms().unwrap_or(0.0) as u64);
            let levels = self.settings.levels.choose(rtt, size);
            // The channel of a task is the **lane** it runs on: the driver
            // opened the channels, and two tasks that are in flight at the
            // same time are on different ones. A driver that has no lanes
            // (one channel) leaves the choice to the levels.
            let channels = match self.channel_count {
                Some(count) => count,
                None => levels.channels,
            };
            let channel = self.take_channel(channels);
            let atomic = self.atomic_replace_for(size);
            {
                let Some(task) = self.task_mut(id) else {
                    continue;
                };
                task.levels = levels;
                task.channel = channel;
                task.phase = Phase::StatInitial;
                task.started_at = Some(now);
                task.stat_seen = false;
                // The part file is named after the destination and the
                // **transfer's id**: the part file belongs to the transfer
                // and not to the run, so a resumed task writes into the part
                // file the killed run left.
                task.write_path = if atomic {
                    part_file_name(&task.destination, &task.transfer_id)
                } else {
                    task.destination.clone()
                };
            }
            let source = self.source_of(id);
            actions.push(Action::Stat { task: id, source });
            // A **resumed** task measures the file its bytes go into before
            // it believes the journal: the chunks the journal says are done
            // are only done if the bytes are really there (see
            // [`Action::Measure`]).
            let measure = {
                let Some(task) = self.task_ref(id) else {
                    continue;
                };
                if task.resumed && !task.measured {
                    Some(task.write_path.clone())
                } else {
                    None
                }
            };
            if let Some(path) = measure {
                if let Some(task) = self.task_mut(id) {
                    task.measured = false;
                }
                actions.push(Action::Measure { task: id, path });
            }
            running += 1;
            self.dirty = true;
        }
    }

    /// Gives back the slots of the files that left the flight.
    ///
    /// A file holds its slot of the shared budget while it is **in** the
    /// flight — started and not finished, cancelled, failed or paused — and
    /// the pass that says so is this one: it runs at the start of every
    /// round that may start work, and it drops the slots of the tasks the
    /// engine no longer counts as moving. The drop is the return: a slot
    /// gives itself back when it dies, so nothing here can forget.
    fn settle_flight(&mut self) {
        if self.flight.is_none() || self.flight_slots.is_empty() {
            return;
        }
        let moving: std::collections::BTreeSet<u64> = self
            .tasks
            .iter()
            .filter(|task| task.phase.active() && task.phase != Phase::Queued)
            .map(|task| task.id.0)
            .collect();
        self.flight_slots.retain(|id, _| moving.contains(&id.0));
    }

    /// The channel the next task is given.
    fn take_channel(&mut self, channels: usize) -> usize {
        let channels = channels.max(1);
        let channel = self.next_channel % channels;
        self.next_channel += 1;
        channel
    }

    /// The queued task that goes next: the most urgent, and then the first in
    /// the engine's own order (the order of arrival, which [`Engine::move_queued`]
    /// changes). `min_by_key` answers the **first** of equal keys.
    fn pick_queued(&self, now: Instant) -> Option<TaskId> {
        self.tasks
            .iter()
            .filter(|task| task.phase == Phase::Queued)
            .filter(|task| task.ready_at.is_none_or(|ready| now >= ready))
            .min_by_key(|task| task.priority)
            .map(|task| task.id)
    }

    /// The read a task may issue, if it may issue one.
    ///
    /// The answer is computed without the account: the grant is taken after,
    /// because the grant is what may refuse it.
    fn read_request(&self, index: usize, now: Instant) -> Option<(u64, u64, u64, usize)> {
        let task = &self.tasks[index];
        if task.phase != Phase::Transferring {
            return None;
        }
        if let Some(ready) = task.ready_at {
            if now < ready {
                // The chunk is waiting for its backoff.
                return None;
            }
        }
        if task.inflight.len() >= task.levels.chunks_per_file.max(1) {
            return None;
        }
        let chunk = task.next_chunk()?;
        let len = task.chunk_len(chunk);
        let offset = task.chunk_offset(chunk);
        Some((chunk, offset, len, task.channel))
    }
    /// Issues a read, if the task may issue one and the account allows it.
    fn issue_read(&mut self, index: usize, now: Instant, actions: &mut Vec<Action>) {
        let Some((chunk, offset, len, channel)) = self.read_request(index, now) else {
            return;
        };
        // **The ceiling.** The bytes are taken out of the account *before* the
        // action that would allocate them is emitted.
        let Some(grant) = self.budget.try_grant(len) else {
            return;
        };
        let task = &mut self.tasks[index];
        task.inflight.insert(
            chunk,
            Inflight {
                grant,
                emitted_at: now,
            },
        );
        task.next = None;
        actions.push(Action::Read {
            task: task.id,
            chunk,
            offset,
            len,
            channel,
            source: task.source.clone(),
        });
    }

    /// Stops the task and remembers why.
    fn pause_task(&mut self, id: TaskId, reason: String) {
        let Some(task) = self.task_mut(id) else {
            return;
        };
        if !task.phase.active() {
            return;
        }
        task.paused_from = task.phase;
        task.phase = Phase::Paused;
        task.pause_reason = reason;
        // The bytes of the chunks that were in flight are free again, and the
        // chunks themselves are read again when the task resumes.
        task.inflight.clear();
        task.inflight_progress.clear();
        self.dirty = true;
    }

    /// Moves a **waiting** task one place up or down the queue.
    ///
    /// The queue is the engine's task list in order; the task swaps places
    /// with the nearest task that is **also waiting** in that direction, so
    /// a running or finished neighbour never counts as a place. A task that
    /// is not waiting, or has no waiting neighbour that way, does not move
    /// (`false`).
    pub fn move_queued(&mut self, id: TaskId, up: bool) -> bool {
        let Some(at) = self.tasks.iter().position(|task| task.id == id) else {
            return false;
        };
        if self.tasks[at].phase != Phase::Queued {
            return false;
        }
        let other = if up {
            (0..at)
                .rev()
                .find(|index| self.tasks[*index].phase == Phase::Queued)
        } else {
            (at + 1..self.tasks.len()).find(|index| self.tasks[*index].phase == Phase::Queued)
        };
        let Some(other) = other else {
            return false;
        };
        self.tasks.swap(at, other);
        self.dirty = true;
        true
    }

    /// Stops the task and asks for it to be started again.
    pub fn pause(&mut self, id: TaskId) -> bool {
        self.pause_with_reason(id, "paused by the person")
    }

    /// Stops the task and says why.
    ///
    /// The reason is **never empty**: a paused task without a reason is a
    /// task nobody can tell from a task that is stuck.
    fn pause_with_reason(&mut self, id: TaskId, reason: &str) -> bool {
        let Some(task) = self.task_mut(id) else {
            return false;
        };
        if !task.phase.active() {
            return false;
        }
        task.paused_from = task.phase;
        task.phase = Phase::Paused;
        task.pause_reason = reason.to_string();
        task.inflight.clear();
        task.inflight_progress.clear();
        self.dirty = true;
        true
    }

    /// Starts a paused task again.
    ///
    /// The chunks that are done stay done: a pause loses no chunk.
    pub fn resume(&mut self, id: TaskId) -> bool {
        let Some(task) = self.task_mut(id) else {
            return false;
        };
        if task.phase != Phase::Paused {
            return false;
        }
        let paused_from = task.paused_from;
        task.resume_action = None;
        match paused_from {
            // The first stat is driven by `start_queued`, which restarts the
            // task from the queue and keeps its done chunks.
            Phase::StatInitial => {
                task.phase = Phase::Queued;
                task.next = None;
                task.ready_at = None;
            }
            // The final stat and the replace are actions `pump` emits when
            // the task asks for them again.
            Phase::StatFinal => {
                task.phase = Phase::StatFinal;
                task.resume_action = Some(ResumeAction::Stat);
            }
            Phase::Replacing => {
                task.phase = Phase::Replacing;
                task.resume_action = Some(ResumeAction::AtomicReplace);
            }
            other => task.phase = other,
        }
        task.pause_reason.clear();
        self.dirty = true;
        true
    }

    /// Stops the task for good and throws its part file away.
    ///
    /// The destination is **not** touched: the bytes were written to the part
    /// file and the part file is removed. The removal is asked for on the
    /// next [`Engine::handle`] — the engine has no way to do it itself,
    /// because it never touches a file.
    pub fn cancel(&mut self, id: TaskId) -> bool {
        let mut cleanup = None;
        {
            let Some(task) = self.task_mut(id) else {
                return false;
            };
            if task.phase == Phase::Done || task.phase == Phase::Cancelled {
                return false;
            }
            task.phase = Phase::Cancelled;
            task.inflight.clear();
            task.inflight_progress.clear();
            if task.write_path != task.destination {
                cleanup = Some((id, task.write_path.clone()));
            }
        }
        if let Some(cleanup) = cleanup {
            self.cleanups.push(cleanup);
        }
        self.verifier.forget(id);
        self.dirty = true;
        true
    }

    /// Drops a **finished** task (done, failed or cancelled) from the engine.
    ///
    /// The window's *Remove* and *Clear finished*: a finished task that stays
    /// in the engine stays in every snapshot and every journal write, so a
    /// row the person removed came back with the next transfer. A task that
    /// can still move is refused — Cancel is the way to stop it.
    pub fn forget(&mut self, id: TaskId) -> bool {
        let Some(index) = self.tasks.iter().position(|task| task.id == id) else {
            return false;
        };
        if !matches!(
            self.tasks[index].phase,
            Phase::Done | Phase::Failed | Phase::Cancelled
        ) {
            return false;
        }
        self.tasks.remove(index);
        self.verifier.forget(id);
        self.dirty = true;
        true
    }

    /// Stops every task whose **destination** is on the given side.
    ///
    /// The reason is the one the caller gives.
    pub fn pause_all(&mut self, side: Side, reason: impl Into<String>) -> Vec<TaskId> {
        let reason = reason.into();
        let ids: Vec<TaskId> = self
            .tasks
            .iter()
            .filter(|task| task.destination_side == side && task.phase.active())
            .map(|task| task.id)
            .collect();
        for id in &ids {
            self.pause_task(*id, reason.clone());
        }
        ids
    }

    /// A number that changes whenever a task moves: bytes done, phase, an
    /// attempt, a chunk in flight.
    ///
    /// A driver compares it between rounds to tell a **stalled** run from a
    /// slow one; it says nothing else and is not stable across versions.
    pub fn progress_mark(&self) -> u64 {
        let mut mark = 0u64;
        for task in &self.tasks {
            let facts = [
                task.progress_done(),
                task.phase as u64,
                u64::from(task.attempt),
                u64::from(task.file_attempt),
                task.inflight.len() as u64,
            ];
            for fact in facts {
                mark = mark
                    .wrapping_mul(0x0100_0000_01b3)
                    .wrapping_add(fact ^ task.id.0);
            }
        }
        mark
    }

    /// Ends every task that can still produce work, as failed, with `reason`.
    ///
    /// The stall guard of a driver: the part files are asked to be removed on
    /// the next [`Engine::handle`], and the journal hears of it on the next
    /// flush.
    pub fn fail_stalled(&mut self, reason: &str, now: Instant) -> usize {
        let ids: Vec<TaskId> = self
            .tasks
            .iter()
            .filter(|task| task.phase.active())
            .map(|task| task.id)
            .collect();
        for id in &ids {
            let mut actions = Vec::new();
            self.fail_task(
                *id,
                TransferError::Permanent(reason.to_string()),
                now,
                &mut actions,
            );
            for action in actions {
                if let Action::Cleanup { task, temp } = action {
                    self.cleanups.push((task, temp));
                }
            }
        }
        ids.len()
    }

    /// Every task, as the journal and the window see it.
    pub fn snapshot(&self) -> Vec<TaskView> {
        self.snapshot_of(|_| true)
    }

    /// The tasks `keep` answers for, and no views of the others.
    pub fn snapshot_of(&self, keep: impl Fn(TaskId) -> bool) -> Vec<TaskView> {
        self.tasks
            .iter()
            .filter(|task| keep(task.id))
            .map(|task| self.build_view(task))
            .collect()
    }

    /// Builds one view and counts it.
    fn build_view(&self, task: &Task) -> TaskView {
        self.views_built
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        task.view()
    }

    /// How many views this engine has built. A view copies a task's strings
    /// and chunk list, so this is the measure of what watching a queue costs.
    pub fn views_built(&self) -> u64 {
        self.views_built.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Every task's identifier, in the queue's order.
    pub fn task_ids(&self) -> impl Iterator<Item = TaskId> + '_ {
        self.tasks.iter().map(|task| task.id)
    }

    /// Each task's identifier, bytes done and size, without building views.
    pub fn progress_of_tasks(&self) -> impl Iterator<Item = (TaskId, u64, u64)> + '_ {
        self.tasks
            .iter()
            .map(|task| (task.id, task.progress_done(), task.size))
    }

    /// Each task's identifier, in the queue's order, with a number that
    /// changes whenever something its view shows does. It builds no view.
    pub fn task_marks(&self) -> impl Iterator<Item = (TaskId, u64)> + '_ {
        self.tasks.iter().map(|task| (task.id, task.mark()))
    }

    /// One task, as the window sees it.
    pub fn task(&self, id: TaskId) -> Option<TaskView> {
        self.tasks
            .iter()
            .find(|task| task.id == id)
            .map(|task| self.build_view(task))
    }

    /// Whether the engine has nothing left to do.
    ///
    /// A **paused** task is idle: it waits for a person, and a driver that
    /// waited for it would wait for ever.
    pub fn is_idle(&self) -> bool {
        !self.tasks.iter().any(|task| task.phase.active())
    }

    /// The task with the given identifier.
    fn task_mut(&mut self, id: TaskId) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|task| {
            visit();
            task.id == id
        })
    }

    /// The task with the given identifier, borrowed.
    fn task_ref(&self, id: TaskId) -> Option<&Task> {
        self.tasks.iter().find(|task| {
            visit();
            task.id == id
        })
    }

    /// The size of the task with the given identifier.
    fn size_of(&self, id: TaskId) -> Option<u64> {
        self.task_ref(id).map(|task| task.size)
    }

    /// The attempts of the chunk that failed last.
    fn attempt_of(&self, id: TaskId) -> u32 {
        self.task_ref(id)
            .map(|task| task.attempt)
            .unwrap_or_default()
    }

    /// The attempts of the file itself.
    fn file_attempt_of(&self, id: TaskId) -> u32 {
        self.task_ref(id)
            .map(|task| task.file_attempt)
            .unwrap_or_default()
    }

    /// The path the task's bytes are written to.
    fn write_path_of(&self, id: TaskId) -> String {
        self.task_ref(id)
            .map(|task| task.write_path.clone())
            .unwrap_or_default()
    }

    /// The path the task's bytes come from.
    fn source_of(&self, id: TaskId) -> String {
        self.task_ref(id)
            .map(|task| task.source.clone())
            .unwrap_or_default()
    }

    /// The path the task's bytes are written to, in the end.
    fn destination_of(&self, id: TaskId) -> String {
        self.task_ref(id)
            .map(|task| task.destination.clone())
            .unwrap_or_default()
    }

    /// Tells the journal, if there is one.
    fn flush_journal(&mut self) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        if self.journal.is_none() {
            return;
        }
        let views = self.snapshot();
        if let Some(journal) = self.journal.as_mut() {
            journal.record(&views);
        }
    }
}

/// What the engine did with one task of a journal.
///
/// The journal's own [`RestoreOutcome`] says what the **rule** decided; this
/// says what the **engine** did about it, and it carries the engine's own
/// identifier of a task that is in the queue again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreResult {
    /// The task is in the engine again, with the chunks that were done.
    Resumed {
        /// The engine's own identifier of the task.
        id: TaskId,
        /// The journal's identifier of the task.
        journal_id: String,
        /// What the journal said about it: its state, its size, its chunk size
        /// and the chunks that are still to do.
        task: RestoreTask,
    },
    /// The task was not resumed, and this is why.
    Refused {
        /// The journal's identifier of the task.
        journal_id: String,
        /// The reason — the journal's own, because the journal owns the rule.
        reason: RestoreRefusal,
    },
}

/// The task the engine puts back for a journal's task.
///
/// The two paths of the journal are the **local** and the **remote** one, and
/// the direction says which of them the bytes are read from:
/// [`TransferDirection::ToLocal`] reads the remote path and writes the local
/// one, and [`TransferDirection::ToServer`] the other way round. The chunk
/// size is the one the journal recorded, and the chunks that are done are the
/// ones the journal remembers.
fn restored_task(task: &JournalTask) -> FileTask {
    let (source, destination, source_side, destination_side) = match task.direction {
        TransferDirection::ToLocal => (
            task.remote.clone(),
            task.local.clone(),
            Side::Remote,
            Side::Local,
        ),
        TransferDirection::ToServer => (
            task.local.clone(),
            task.remote.clone(),
            Side::Local,
            Side::Remote,
        ),
    };
    let mut file_task = FileTask::new(source, destination, task.size)
        .with_session(task.alias.clone())
        .with_sides(source_side, destination_side)
        .with_mtime(u64::try_from(task.mtime).unwrap_or(0))
        // The **journal's own id** is the transfer's id, and the part file's
        // name carries it: the resumed task writes into the part file the
        // killed run left, and the chunks that were already transferred are
        // still in it.
        .with_transfer_id(task.id.clone());
    if task.chunk_size > 0 {
        file_task = file_task.with_done_chunks(task.chunk_size, task.done_indices());
    }
    file_task
}

/// Reads an integer setting and answers it as an unsigned number.
fn unsigned(value: i64) -> usize {
    usize::try_from(value).unwrap_or(0)
}

/// The **id of a transfer** — the id the journal carries and the part file's
/// name carries.
///
/// ## Why the id is not the destination
///
/// The id has to be **two** things at once, and the destination alone is only
/// one of them:
///
/// * **Unique inside the journal.** Two transfers in one run may well have
///   the **same** destination: `emt put a/x.txt b/x.txt host:/dest/`
///   maps both locals to the remote `/dest/x.txt`, because the remote name
///   is the local's `file_name()`. A journal whose id is the destination has
///   two tasks with one id, and `Journal::task` — which answers the **first**
///   match — would give the second task the first task's paths on a resume.
/// * **Stable across runs.** The part file's name carries the id, and a
///   resumed transfer has to find the part file the killed run left. An id
///   that changed from run to run would leave the resumed transfer writing
///   into an empty file, and the destination would be replaced with a file of
///   holes.
///
/// The **source** is the other half of the identity: two transfers with the
/// same destination and different sources are two transfers, and the source
/// is the one fact about them that does not change between the run that was
/// killed and the run that resumes it.
///
/// The two are joined with an arrow, and the arrow is **readable**: the id is
/// shown by `emt transfer ls` and typed back by
/// `emt transfer pause`.
///
/// ## Where the two places agree
///
/// The **runner** writes this id as the journal's task id and the **engine**
/// builds the same one when a task says nothing — so the part file of the
/// run that was killed and the part file of the run that resumes it are the
/// same file, without either of them inventing a second answer.
pub fn transfer_id(destination: &str, source: &str) -> String {
    format!("{destination} -> {source}")
}

/// The name of the **part file** of a transfer.
///
/// ## The part file belongs to the transfer, not to the run
///
/// The name carries the **id of the transfer** — the id the journal carries
/// for the task — because the part file is the *transfer's* file and not the
/// *run's*: a resumed task writes into the part file the killed run left, and
/// the chunks that were already transferred are still in it.
///
/// The name is the **suffix** the backend puts on the destination's own name:
/// the destination's path with `.emuterra-part-<token>` behind it, so the
/// backend can take the suffix off and put it on the real name — the remote
/// name is **bytes** and the engine only has a string.
///
/// ## Why the id is a token and not the id itself
///
/// The journal's task id is a **pair of paths** — the destination and the
/// source, joined by an arrow — and a path is not a name that can be put into
/// a file's name: a slash in it would make the part file a file in another
/// directory. The token is the id's bytes folded into sixteen hexadecimal
/// digits by a **pure function** ([`transfer_token`]), so the killed run and
/// the resumed run fold it the same way and write into the same part file,
/// and the name is the same length whatever the paths are.
pub fn part_file_name(destination: &str, transfer_id: &str) -> String {
    format!(
        "{destination}.emuterra-part-{}",
        transfer_token(transfer_id)
    )
}

/// The token the part file's name carries — the transfer's id, folded.
///
/// The fold is **FNV-1a** (64 bits), written out here: it is sixteen
/// hexadecimal digits, it is the same on every platform and in every version
/// of this program, and no package enters the lock for sixteen digits.
///
/// A fold is not an encoding — two different ids could fold to the same
/// token — and the odds of that are about one in eighteen quintillion. The
/// alternative, the id's own bytes in hexadecimal, would double the length of
/// every part file's name and put a path's length into a name that has to
/// fit beside the path.
pub fn transfer_token(transfer_id: &str) -> String {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET;
    for byte in transfer_id.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(PRIME);
    }
    format!("{hash:016x}")
}

impl Drop for Engine {
    /// The engine's last word is the budget's: the slots of the files it
    /// still held go back when the engine ends, so a window that stops a
    /// host's worker — or dies with it — does not leave the other hosts
    /// paying for files that moved no more.
    fn drop(&mut self) {
        self.flight_slots.clear();
    }
}

#[cfg(test)]
thread_local! {
    /// Tasks looked at, for the test of how the work grows.
    pub(crate) static VISITS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Counts one task looked at.
#[inline]
fn visit() {
    #[cfg(test)]
    VISITS.with(|visits| visits.set(visits.get() + 1));
}
