//! The levels, **wired into the scheduler**.
//!
//! [`crate::verify`] decides every level: it is a **pure function** of what
//! is known about the two sides, and it is tested on its own. What was
//! missing is the other half — the scheduler never asked it anything, and
//! nothing hashed the bytes that were moving. This module is that half: a
//! [`LevelHook`] that implements the **scheduler's** [`Verifier`] hook over
//! the levels, and the rules for feeding it.
//!
//! ## What the driver has to do
//!
//! The engine never holds the bytes: the backend reads them and the driver
//! hands them over. The hook therefore asks for three things, and the driver
//! answers with [`Engine::hash_chunk`], [`Engine::hash_written`] and
//! [`Engine::provide_destination_bytes`]:
//!
//! | the level | what the driver supplies |
//! |---|---|
//! | `off` | nothing at all |
//! | `length` | nothing at all — the two sizes are enough |
//! | `remote-hash` | nothing at all — see the note below |
//! | `local` | the bytes of every chunk that leaves the source, and the bytes of every chunk that lands |
//! | `full` | the bytes of every chunk that leaves the source, and the destination **read back** from the disk |
//!
//! The driver asks the engine what the hook wants
//! ([`Engine::hashes_in_flight`], [`Engine::hashes_written_bytes`] and
//! [`Engine::awaiting_destination`]), so a driver that does not know about
//! the levels still does the right thing.
//!
//! ## Three decisions, and why
//!
//! * **A chunk that is read twice is hashed once.** A chunk that fails and
//!   is read again hands the same bytes over a second time; hashing them
//!   twice would make the digest of the file the digest of a file with a
//!   hole in it. The chunk's number is remembered and the second visit is
//!   ignored.
//! * **The bytes are hashed in the order the engine reads them**, and the
//!   engine reads a chunk's neighbours only after it is written (the
//!   backoff of a failed chunk stops the whole task), so the digest is over
//!   the file in order — a digest of the same bytes in another order is a
//!   different digest.
//! * **`remote-hash` falls back to the length, and says so.** OpenSSH advertises **no** hash
//!   extension, so the server's own hash cannot be had. The level compares the length and the
//!   answer carries the note, because a downgrade that is not visible is a downgrade that is
//!   silent.
//!
//! ## A resumed transfer
//!
//! A task that was resumed has chunks that were hashed in an **earlier
//! run**: their bytes are not in this run's hands, so the source's digest
//! cannot be computed. The hook says so — the level falls back to the
//! length with a note — instead of comparing half a digest with half a
//! digest and calling it a mismatch.

use std::collections::{BTreeMap, BTreeSet};

use emuterra_session::Settings;

use crate::engine::{
    Action, Side, TaskId, TaskView, TransferError, Verification, Verifier as EngineVerifier,
};
use crate::verify::{
    Checksum, ChecksumAlgo, Hasher, VerificationFacts, Verifier as LevelVerifier, Verify,
    VerifyOutcome,
};

/// What the hook remembers about one task.
#[derive(Debug, Default, Clone)]
struct HookTask {
    /// The hasher of the bytes that **leave the source**.
    source: Option<Hasher>,
    /// The chunks that were hashed already — a chunk that is read twice is
    /// hashed once.
    hashed: BTreeSet<u64>,
    /// The hasher of the bytes that are **written**.
    written: Option<Hasher>,
    /// How many bytes of the destination were reported as written.
    written_bytes: u64,
    /// The hasher of the destination that was **read back**.
    readback: Option<Hasher>,
    /// How many bytes of the destination were read back.
    readback_bytes: u64,
    /// The note of the last verification.
    note: Option<String>,
}

/// It is the **hook**: the engine asks it, and it answers with the levels'
/// own verdict — a pass, a mismatch, or *pending* (the destination has to
/// be read back before the level can compare anything).
#[derive(Debug, Clone)]
pub struct LevelHook {
    /// The level and the algorithm — the levels' own.
    verifier: LevelVerifier,
    /// What is remembered about each task.
    tasks: BTreeMap<TaskId, HookTask>,
}

impl LevelHook {
    /// A hook for a level and an algorithm.
    pub fn new(level: Verify, algo: ChecksumAlgo) -> Self {
        Self {
            verifier: LevelVerifier::new(level, algo),
            tasks: BTreeMap::new(),
        }
    }

    /// A hook that reads its level and its algorithm out of the settings:
    /// `transfer.verify` and `transfer.checksum_algo`.
    ///
    /// A key that is **absent** falls back to the schema's own default, so
    /// this module holds no second copy of a default that could drift.
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            verifier: LevelVerifier::from_settings(settings),
            tasks: BTreeMap::new(),
        }
    }

    /// The level this hook compares at.
    pub fn level(&self) -> Verify {
        self.verifier.level()
    }

    /// The algorithm this hook hashes with.
    pub fn algo(&self) -> ChecksumAlgo {
        self.verifier.algo()
    }

    /// The state of one task, made if it is not there.
    fn state(&mut self, id: TaskId) -> &mut HookTask {
        self.tasks.entry(id).or_default()
    }

    /// How many bytes of the destination were read back.
    fn readback_bytes(&self, id: TaskId) -> u64 {
        self.tasks.get(&id).map_or(0, |task| task.readback_bytes)
    }

    /// How many bytes of the destination were reported as written.
    fn written_bytes(&self, id: TaskId) -> u64 {
        self.tasks.get(&id).map_or(0, |task| task.written_bytes)
    }

    /// The digest of a hasher, without spending it.
    fn digest(hasher: Option<Hasher>) -> Option<Checksum> {
        hasher.map(Hasher::finish)
    }

    /// Whether the level compares the **destination's size**.
    ///
    /// The `length` level compares it and `remote-hash` falls back to it; the
    /// `local` level compares it when the destination is on the **server**,
    /// because there is nothing on this side to hash it against. The `full`
    /// level compares the hashes and the `off` level compares nothing — and a
    /// level that compares nothing must not cost a round trip.
    fn level_wants_destination_size(&self, task: &TaskView) -> bool {
        match self.verifier.level() {
            Verify::Off => false,
            Verify::Length | Verify::RemoteHash => true,
            Verify::Local => task.destination_side != Side::Local,
            Verify::Full => false,
        }
    }
}

impl EngineVerifier for LevelHook {
    fn verify(
        &mut self,
        task: &TaskView,
        _actions: &mut Vec<Action>,
    ) -> Result<Verification, TransferError> {
        // A **resumed** task has chunks that were hashed in an earlier run:
        // their bytes are not in this run's hands, so the source's digest
        // cannot be computed. The honest answer is **"not verified"** — a
        // failure with a note — and not a pass on a number: the length may
        // be compared, but the task is not reported as verified.
        if self.verifier.hashes_in_flight() && task.resumed {
            let note = "the task was resumed, so the source's hash could not be computed and \
                        the task is not reported as verified"
                .to_string();
            let state = self.state(task.id);
            state.note = Some(note.clone());
            let detail = "the task was resumed, so the bytes that were transferred before \
                          could not be hashed and the transfer is not verified"
                .to_string();
            return Ok(Verification::Mismatch { detail });
        }
        // The `full` level reads the destination back, and the bytes of a
        // file on the disk are not in the engine's hands: the answer waits
        // for the driver.
        if self.verifier.reads_destination_back() && self.readback_bytes(task.id) < task.size {
            return Ok(Verification::Pending);
        }
        // The `local` level compares the bytes that landed with the bytes
        // that left the source. If the driver did not report all of them,
        // the comparison cannot be made — and a level that promises the most
        // must not answer with the least.
        //
        // The number expected is the **source's** size and not the engine's
        // counter: the counter says what the engine believes it wrote, and
        // the source's size is a fact about the file.
        if self.verifier.hashes_written_bytes() && self.written_bytes(task.id) < task.size {
            let have = self.written_bytes(task.id);
            let detail = format!(
                "only {have} of the {} bytes of the destination were reported, so the hash \
                 could not be compared",
                task.size
            );
            let state = self.state(task.id);
            state.note = Some(detail.clone());
            return Ok(Verification::Mismatch { detail });
        }
        // The level compares the **destination's** size, and the size is not
        // known until the driver has measured it: the engine cannot stat a
        // file (it is sans-IO), and its own counter of the bytes it wrote is
        // a number against itself.
        if self.level_wants_destination_size(task) && task.destination_size.is_none() {
            return Ok(Verification::Pending);
        }
        let source_hash = Self::digest(self.tasks.get(&task.id).and_then(|t| t.source.clone()));
        let destination_hash = if self.verifier.reads_destination_back() {
            Self::digest(self.tasks.get(&task.id).and_then(|t| t.readback.clone()))
        } else if self.verifier.hashes_written_bytes() {
            Self::digest(self.tasks.get(&task.id).and_then(|t| t.written.clone()))
        } else {
            None
        };
        let facts = VerificationFacts {
            finished: true,
            source_size: task.size,
            // The **destination's** size, as the driver measured it — and
            // never the engine's counter of the bytes it wrote: a file that
            // never landed has the counter's number and not the file's.
            destination_size: task.destination_size.unwrap_or(0),
            source_hash,
            server_hash: None,
            destination_hash,
            // A download's destination is on the server; an upload's is on
            // this machine.
            destination_is_local: task.destination_side == Side::Local,
            // OpenSSH advertises no hash extension, so the server's own
            // hash cannot be had.
            remote_hash_supported: false,
        };
        let answer = self.verifier.verify(&facts);
        let note = answer.note.clone();
        let state = self.state(task.id);
        state.note = note;
        match answer.outcome {
            // The facts say the transfer is finished, so this cannot happen;
            // it is answered as *pending* rather than as a pass.
            VerifyOutcome::Verifying => Ok(Verification::Pending),
            VerifyOutcome::AtomicReplace => Ok(Verification::Passed),
            VerifyOutcome::Failed {
                source,
                destination,
                sizes,
            } => Ok(Verification::Mismatch {
                detail: describe(source, destination, sizes),
            }),
        }
    }

    fn hash_chunk(&mut self, task: &TaskView, chunk: u64, bytes: &[u8]) {
        if !self.verifier.hashes_in_flight() {
            return;
        }
        let algo = self.verifier.algo();
        let state = self.state(task.id);
        // A chunk that is read twice is hashed once: the bytes are the same
        // bytes, and the digest of a file with a hole in it is not the
        // digest of the file.
        if !state.hashed.insert(chunk) {
            return;
        }
        let hasher = state.source.get_or_insert_with(|| Hasher::new(algo));
        hasher.update(bytes);
    }

    fn hash_written(&mut self, task: &TaskView, _chunk: u64, bytes: &[u8]) {
        if !self.verifier.hashes_written_bytes() {
            return;
        }
        let algo = self.verifier.algo();
        let state = self.state(task.id);
        state.written_bytes += bytes.len() as u64;
        let hasher = state.written.get_or_insert_with(|| Hasher::new(algo));
        hasher.update(bytes);
    }

    fn hash_destination(&mut self, task: &TaskView, _offset: u64, bytes: &[u8]) {
        if !self.verifier.reads_destination_back() {
            return;
        }
        let algo = self.verifier.algo();
        let state = self.state(task.id);
        state.readback_bytes += bytes.len() as u64;
        let hasher = state.readback.get_or_insert_with(|| Hasher::new(algo));
        hasher.update(bytes);
    }

    fn hashes_in_flight(&self) -> bool {
        self.verifier.hashes_in_flight()
    }

    fn hashes_written_bytes(&self) -> bool {
        self.verifier.hashes_written_bytes()
    }

    fn reads_destination_back(&self, task: &TaskView) -> Option<u64> {
        if !self.verifier.reads_destination_back() {
            return None;
        }
        Some(self.readback_bytes(task.id))
    }

    fn note(&self, task: &TaskView) -> Option<String> {
        self.tasks
            .get(&task.id)
            .and_then(|state| state.note.clone())
    }

    /// The level compares the destination's size, so the **driver** has to
    /// measure it: the engine cannot stat a file (it is sans-IO) and its own
    /// counter of the bytes it wrote is a number against itself.
    fn wants_destination_size(&self, task: &TaskView) -> bool {
        self.level_wants_destination_size(task)
    }

    fn forget(&mut self, task: TaskId) {
        self.tasks.remove(&task);
    }
}

/// The sentence a mismatch carries.
///
/// It names **both** sides: a report that says "the verification failed" and
/// nothing else sends the reader to the wrong place.
fn describe(
    source: Option<Checksum>,
    destination: Option<Checksum>,
    sizes: Option<(u64, u64)>,
) -> String {
    if let Some((source_size, destination_size)) = sizes {
        return format!(
            "the source is {source_size} bytes and the destination is {destination_size} bytes"
        );
    }
    match (source, destination) {
        (Some(source), Some(destination)) => format!(
            "the source hashes to {} and the destination to {}",
            source.hex(),
            destination.hex()
        ),
        (Some(source), None) => format!(
            "the source hashes to {} and the destination to nothing",
            source.hex()
        ),
        (None, Some(destination)) => format!(
            "the source hashes to nothing and the destination to {}",
            destination.hex()
        ),
        (None, None) => "nothing could be compared".to_string(),
    }
}
