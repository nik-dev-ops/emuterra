//! `emuterra-transfer` — the **sans-IO** transfer engine.
//!
//! ## What "sans-IO" means here, precisely
//!
//! The engine is a state machine: it is fed **events** and **the time** and it
//! answers **actions**. It never opens a socket, never spawns a thread, never
//! sleeps and never reads the clock — the time is an argument, so a test can
//! hand it a fake clock and get the same answer every run.
//!
//! The alternative that was rejected is an async scheduler on `tokio`: there,
//! the scheduler's decisions sit behind `await` points that a test can only
//! reach with real timing, and the measurement needed — a
//! controller that escalates and then **stays** — is exactly the measurement
//! that cannot afford to be timing-dependent.
//!
//! ## What is in this crate today
//!
//! * [`chunk`] — the chunks of a file and the bitmap of the ones that are done
//!   (`ChunkSet`, `ChunkBitmap`, `chunks_for`).
//! * [`budget`] — the memory account: one ceiling, and every buffer taken out
//!   of it and given back.
//! * [`retry`] — the backoff a failed attempt waits (`RetryPolicy`), with the
//!   jitter's random draw as an **argument**.
//! * [`rate`] — the bucket that shapes how fast bytes may move
//!   (`TokenBucket`), and the three keys of the rate limit —
//!   `transfer.rate_limit_bps`, `transfer.rate_limit_scope` and
//!   `transfer.rate_limit_burst_kb`.
//! * [`journal`] — the record a killed transfer leaves behind: the journal's
//!   format, its **atomic** writer, the loader that sets a file that does not
//!   parse aside, and the restore that refuses a source whose size or mtime
//!   changed.
//! * [`adaptive`] — the controller that decides how many files are in flight
//!   (`Controller`), and the six keys it reads.
//! * [`levels`] — the three levels of parallelism (`Levels`) and the seven
//!   keys they are chosen from.
//! * [`sweep`] — the housekeeping of the **part files** a killed transfer
//!   left behind: the part file of every task the journal names and that is
//!   **not** resumable is removed, and a part file the journal cannot name
//!   is left alone.
//! * [`compare`] — the folder comparison and the sync plan (`Tree`, `compare`,
//!   `SyncPlan`): one comparison, one direction, and the removals only when the
//!   caller asks for them.
//! * [`textdiff`] — the **text diff**: a Myers line diff over two texts, with
//!   GNU `diff -u`'s output, the binary rule and the bound of
//!   `sftp.diff_text_max_kb`.
//! * [`verify_hook`] — the levels **wired into the scheduler** (`LevelHook`):
//!   the hook that hashes the bytes that move, reads the destination back
//!   when the level wants it, and answers the engine with the levels' own
//!   verdict.
//! * [`TransferSettings`] — the four `transfer.*` keys the engine reads, and
//!   their **first** product readers.
//!
//! The rest of the engine — the **verification** levels — is added by the tasks
//! that follow, each of them to this crate and not to a front end.

pub mod adaptive;
pub mod budget;
pub mod chunk;
pub mod compare;
pub mod dircache;
pub mod engine;
pub mod journal;
pub mod levels;
pub mod rate;
pub mod retry;
#[cfg(test)]
mod scaling;
pub mod sweep;
pub mod textdiff;
pub mod verify_hook;

/// The fake backend and the fake clock — the hundred-task run's other half.
///
/// It is behind the `test-support` feature, so it is in **no** product's
/// closure.
#[cfg(any(test, feature = "test-support"))]
pub mod fake;
pub mod verify;

pub use adaptive::{AdaptiveConfig, Controller};
pub use budget::{Budget, FlightBudget, FlightSlot, Grant};
pub use chunk::{chunks_for, Chunk, ChunkBitmap, ChunkSet};
// The comparison's `Side` (`Left`/`Right`, the two trees) is re-exported as
// `TreeSide`, because the scheduler's `Side` (`Local`/`Remote`, where a file
// is) is the one a transfer names at the crate root — two types with one name
// there would be a question the reader cannot answer (the `JournalSink` rule).
pub use compare::{
    compare, compare_listings, By, CopyAction, Difference, Direction, ListingClass, ListingDiff,
    Node, RemovalAction, Side as TreeSide, SyncPlan, Tree,
};
pub use dircache::{
    prefetch_batches, CacheAnswer, DirCache, DirCacheSettings, DirEntry, DirKey, EntryKind,
    Listing, StatVfs,
};
pub use engine::{
    part_file_name, transfer_id, transfer_token, AcceptAll, Action, Backend, DeterministicJitter,
    DoneChunks, Engine, EngineSettings, Event, FileState, FileTask, HashPhase, Jitter, JournalSink,
    Priority, RestoreResult, Side, TaskId, TaskView, TransferError, Verification, Verifier,
};
pub use journal::{
    load, Journal, JournalError, JournalSettings, JournalState, JournalTask, RestoreOutcome,
    RestorePlan, RestoreRefusal, RestoreTask, SourceFacts, TransferDirection, JOURNAL_VERSION,
};
// `JournalSink` is **not** re-exported here on purpose: the engine names its
// own hook `JournalSink`, and two types with one name at the crate root
// would be a question the reader cannot answer. The writer is
// `emuterra_transfer::journal::JournalSink`.
pub use levels::{LevelSettings, Levels, Profile};
pub use rate::{RateLimit, RateScope, SpeedLimit, TokenBucket};
pub use retry::RetryPolicy;
pub use sweep::{abandoned_part_files, part_file_of, sweep_part_files, SweepReport};
pub use textdiff::{
    binary_note, diff_bytes, diff_lines, diff_lines_with_context, is_binary, too_different_note,
    too_large_note, unified, DiffLine, DiffOutcome, DiffSettings, DiffSide, Hunk, LineKind,
    TooDifferent, MAX_EDIT_DISTANCE,
};
// The verification levels' `Verifier` and `Verification` are re-exported as
// `LevelVerifier` and `LevelVerification`: the scheduler's hook trait and its
// answer hold those two names at the crate root (the `JournalSink` and
// `TreeSide` rule — two types with one name there is a question the reader
// cannot answer). The full names are `emuterra_transfer::verify::{Verifier,
// Verification}`.
pub use verify::{
    Checksum, ChecksumAlgo, Hasher, Verification as LevelVerification, VerificationFacts,
    Verifier as LevelVerifier, Verify, VerifyOutcome,
};
// The hook that implements the scheduler's `Verifier` over the levels. It is
// **not** re-exported under the name `Verifier` — that name is the
// scheduler's own hook trait, and two types with one name at the crate root
// would be a question the reader cannot answer (the `JournalSink` and
// `LevelVerifier` rule).
pub use verify_hook::LevelHook;

use emuterra_session::Settings;

/// The settings the transfer engine reads, in **bytes**.
///
/// Every number comes from the schema (`crates/emuterra-session/src/defaults/`)
/// and from nowhere else. The conversion from the schema's kilobytes and
/// megabytes happens **here**, in one place, so that a caller never has to
/// remember which of the four numbers is in which unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransferSettings {
    /// `transfer.chunk_size_kb` — the size of one chunk, in bytes.
    pub chunk_size_bytes: u64,
    /// `transfer.small_file_kb` — below this size a file is a small job.
    pub small_file_bytes: u64,
    /// `transfer.stream_threshold_kb` — above this size a file is streamed and
    /// never held whole.
    pub stream_threshold_bytes: u64,
    /// `transfer.max_memory_mb` — the hard memory ceiling, in bytes.
    pub max_memory_bytes: u64,
}

/// The kilobytes in a byte.
const KB: u64 = 1024;
/// The megabytes in a byte.
const MB: u64 = 1024 * 1024;

impl TransferSettings {
    /// Reads the four keys out of the settings.
    ///
    /// A key that is **absent** falls back to the schema's own default
    /// (`Settings::int_or_default`), so this crate holds no second copy of a
    /// default that could drift away from the schema's.
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            chunk_size_bytes: kilobytes(settings, "transfer.chunk_size_kb"),
            small_file_bytes: kilobytes(settings, "transfer.small_file_kb"),
            stream_threshold_bytes: kilobytes(settings, "transfer.stream_threshold_kb"),
            max_memory_bytes: megabytes(settings, "transfer.max_memory_mb"),
        }
    }

    /// The budget of this engine: the ceiling of `transfer.max_memory_mb`.
    pub fn budget(&self) -> Budget {
        Budget::new(self.max_memory_bytes)
    }
}

/// Reads an integer setting in **kilobytes** and answers it in bytes.
///
/// A value that is not there falls back to the schema's own default, and a
/// value that is negative is read as zero — the schema's range starts above
/// zero, so a negative value can only be a hand-edited file, and a negative
/// number of bytes is not a thing.
fn kilobytes(settings: &Settings, key: &str) -> u64 {
    let value = settings.int_or_default(key);
    u64::try_from(value).unwrap_or(0).saturating_mul(KB)
}

/// Reads an integer setting in **megabytes** and answers it in bytes.
fn megabytes(settings: &Settings, key: &str) -> u64 {
    let value = settings.int_or_default(key);
    u64::try_from(value).unwrap_or(0).saturating_mul(MB)
}
