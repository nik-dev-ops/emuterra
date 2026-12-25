//! The fake backend and the fake clock — the hundred-task run's other half.
//!
//! The engine is sans-IO: it decides and it answers actions, and somebody else
//! has to perform them. This module is that somebody else, for a test: a
//! backend with **scripted** latencies, failures, `ENOSPC` and drift, and a
//! clock that advances by a fixed step instead of by the wall clock.
//!
//! It is behind the `test-support` feature, so it is in **no** product's
//! closure: only a test asks for it. The feature is turned on by the crate's
//! own `[dev-dependencies]` edge, the same pattern `emuterra-sshcore` uses.
//!
//! ## What the fake measures
//!
//! * **The bytes it holds.** A read takes the bytes out of the fake and a
//!   write gives them back, so the fake knows how many bytes are in flight at
//!   any moment. That is the number the memory ceiling is about: the
//!   *engine's* account says what it *granted*, and the fake says what was
//!   really held. A scheduler that emitted a read without taking the bytes
//!   out of the account would be caught by the fake and not by the account.
//! * **The channels.**
//! * **The reads per chunk.** A chunk that was read twice is a chunk that was
//!   retried, and the count is what says "the chunk was retried, not the
//!   file".

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::{Duration, Instant};

use crate::engine::{Action, Backend, Engine, Event, Side, TaskId, TransferError};

/// The clock a test drives.
///
/// The engine never reads the clock, so a test hands it one: an origin and a
/// step, and every operation advances it by the step. Nothing sleeps and
/// nothing waits — the whole hundred-task run takes microseconds.
#[derive(Debug, Clone)]
pub struct FakeClock {
    now: Instant,
    step: Duration,
}

impl FakeClock {
    /// A clock at the given origin, advancing by `step` on every operation.
    pub fn new(origin: Instant, step: Duration) -> Self {
        Self { now: origin, step }
    }

    /// The time now.
    pub fn now(&self) -> Instant {
        self.now
    }

    /// The step the clock advances by.
    pub fn step(&self) -> Duration {
        self.step
    }

    /// Moves the clock on by one step and answers the new time.
    pub fn advance(&mut self) -> Instant {
        self.now += self.step;
        self.now
    }
}

/// Which operation a script is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Op {
    /// A read of the source.
    Read,
    /// A write to the destination.
    Write,
    /// A stat of the source.
    Stat,
    /// The rename of the part file.
    Replace,
}

/// What a scripted call does instead of what it would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The call fails and may be tried again.
    Transient(String),
    /// The call fails for good.
    Permanent(String),
    /// The destination is out of space, on the given side.
    NoSpace(Side),
    /// The source reports a different size.
    Drift(u64),
}

/// The backend of the fake: the files it serves and the failures it scripts.
#[derive(Debug, Clone, Default)]
pub struct FakeBackend {
    /// The files the fake serves, by path.
    files: BTreeMap<String, Vec<u8>>,
    /// The files whose bytes are generated, by path: the path and the size.
    generated: BTreeMap<String, u64>,
    /// The bytes written to the destinations, by path.
    written: BTreeMap<String, Vec<u8>>,
    /// The scripted outcomes, by path and operation.
    scripts: BTreeMap<(String, Op), VecDeque<Failure>>,
    /// The scripted stat answers, by path.
    stats: BTreeMap<String, VecDeque<(u64, u64)>>,
    /// The paths whose writes are **corrupted**: the bytes that land are not
    /// the bytes that were read.
    corrupt: Vec<String>,
    /// The bytes held by the reads that were not written yet.
    held: BTreeMap<(u64, u64), Vec<u8>>,
    /// The transfers that have already truncated their file — the first
    /// write of a transfer truncates it **once**.
    truncated: BTreeSet<(u64, String)>,
    /// The highest number of bytes that were held at once.
    peak_held: u64,
    /// The bytes that are held now.
    held_now: u64,
    /// Whether the writes are held back until they are asked for.
    hold_writes: bool,
    /// The writes that were held back.
    deferred: VecDeque<(Action, Vec<u8>)>,
    /// Every read, in order: the task, the chunk and the channel.
    pub reads: Vec<(u64, u64, usize)>,
    /// How often each chunk was read.
    pub read_counts: BTreeMap<(u64, u64), u32>,
    /// Every write, in order: the task, the chunk and the path.
    pub writes: Vec<(u64, u64, String)>,
    /// How often the bytes of a chunk were asked for — a verifier that
    /// hashes in flight asks for them once per chunk.
    pub chunk_bytes_calls: usize,
    /// How often the destination was read back — a verifier that reads it
    /// back asks for it once per chunk of the destination.
    pub destination_reads: usize,
}

impl FakeBackend {
    /// A backend with nothing in it.
    pub fn new() -> Self {
        Self::default()
    }

    /// A file the fake serves.
    pub fn with_file(mut self, path: impl Into<String>, bytes: Vec<u8>) -> Self {
        self.files.insert(path.into(), bytes);
        self
    }

    /// A file of the given size whose bytes are **generated**.
    ///
    /// The bytes are a pattern, so a file of a gigabyte costs the fake
    /// nothing: the ceiling test needs a file that is bigger than the memory
    /// the engine may hold, and a file that is really a gigabyte of bytes in
    /// the test's own memory would be the test's ceiling, not the engine's.
    pub fn with_generated_file(mut self, path: impl Into<String>, size: u64) -> Self {
        self.generated.insert(path.into(), size);
        self
    }

    /// The bytes that are **already at a path**.
    ///
    /// This is what a killed transfer leaves behind: the part of the file
    /// that was already written. A resume writes the rest of it beside those
    /// bytes, and the destination ends up the whole file.
    pub fn with_written(mut self, path: impl Into<String>, bytes: Vec<u8>) -> Self {
        self.written.insert(path.into(), bytes);
        self
    }

    /// The bytes of a chunk of a file the fake serves.
    fn bytes_of(&self, path: &str, offset: u64, len: u64) -> Vec<u8> {
        if let Some(file) = self.files.get(path) {
            let start = (offset as usize).min(file.len());
            let end = (offset as usize + len as usize).min(file.len());
            return file[start..end].to_vec();
        }
        let Some(size) = self.generated.get(path) else {
            return Vec::new();
        };
        let start = offset.min(*size);
        let end = offset.saturating_add(len).min(*size);
        // The pattern is a function of the offset, so the bytes of a chunk
        // are the same wherever they are written.
        (start..end).map(|index| (index % 251) as u8).collect()
    }

    /// What a call on this path and operation does instead of what it would do.
    ///
    /// The outcomes are a **queue**: the first call takes the first outcome,
    /// the second call the second, and a call that finds an empty queue does
    /// what it would normally do.
    pub fn script(mut self, path: impl Into<String>, op: Op, outcome: Failure) -> Self {
        self.scripts
            .entry((path.into(), op))
            .or_default()
            .push_back(outcome);
        self
    }

    /// How many scripted outcomes of this path and operation were not used yet.
    pub fn script_left(&self, path: &str, op: Op) -> usize {
        self.scripts
            .get(&(path.to_string(), op))
            .map_or(0, VecDeque::len)
    }

    /// What the stat of this path answers, once.
    ///
    /// The answers are a queue, like the failures: the first stat takes the
    /// first answer. A path with no answers reports its own size.
    pub fn stat(mut self, path: impl Into<String>, size: u64, mtime: u64) -> Self {
        self.stats
            .entry(path.into())
            .or_default()
            .push_back((size, mtime));
        self
    }

    /// Every write to a path that **starts with** this prefix lands
    /// **corrupted**: the bytes that are stored are not the bytes that were
    /// read.
    ///
    /// The prefix is what makes the part file reachable: the part file's
    /// name is the destination's name with a suffix, so a prefix names both
    /// the destination and the part file — and the test does not have to
    /// know how the engine names its part files.
    ///
    /// This is what a file that is damaged on the way to the disk looks
    /// like, and it is what the verification levels are for: a task whose
    /// destination is corrupted must **fail** and must leave the destination
    /// exactly as it was.
    pub fn corrupting(mut self, prefix: impl Into<String>) -> Self {
        self.corrupt.push(prefix.into());
        self
    }

    /// Holds every write back until [`FakeBackend::release_writes`] is called.
    ///
    /// This is what makes the memory ceiling measurable: with the writes held
    /// back, the bytes of every read stay in the fake, and the number of bytes
    /// that are held is the number the ceiling is about.
    pub fn holding_writes(mut self) -> Self {
        self.hold_writes = true;
        self
    }

    /// The bytes that are held now — the reads that were not written yet.
    pub fn held_bytes(&self) -> u64 {
        self.held_now
    }

    /// The highest number of bytes that were held at once.
    pub fn peak_held_bytes(&self) -> u64 {
        self.peak_held
    }

    /// The bytes written to a path.
    pub fn written(&self, path: &str) -> Option<&[u8]> {
        self.written.get(path).map(|bytes| bytes.as_slice())
    }

    /// The bytes of a range of a file the fake wrote.
    ///
    /// The read-back of the destination goes through here, and so do the
    /// bytes that are handed to a verifier that compares what landed with
    /// what was sent.
    pub fn file_bytes(&self, path: &str, offset: u64, len: u64) -> Option<Vec<u8>> {
        let file = self.written.get(path)?;
        let start = (offset as usize).min(file.len());
        let end = (offset as usize + len as usize).min(file.len());
        Some(file[start..end].to_vec())
    }

    /// The **length** of a file that was written to.
    ///
    /// The verification asks the driver for the destination's size, and the
    /// driver asks the file system: this is the file system's answer in the
    /// fake.
    pub fn file_len(&self, path: &str) -> Option<u64> {
        self.written.get(path).map(|file| file.len() as u64)
    }

    /// The bytes of a chunk that was read and not written yet.
    ///
    /// A verifier that hashes in flight needs them, and the driver asks for
    /// them right after the read.
    pub fn chunk_bytes(&mut self, task: u64, chunk: u64) -> Option<Vec<u8>> {
        self.chunk_bytes_calls += 1;
        self.held.get(&(task, chunk)).cloned()
    }

    /// The writes that were held back, released now.
    ///
    /// The answers are the events the writes would have caused, so a driver
    /// feeds them back exactly as it feeds the ones that were not held.
    pub fn release_writes(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        while let Some((action, bytes)) = self.deferred.pop_front() {
            let Action::Write {
                task,
                chunk,
                offset,
                path,
                resumed,
                ..
            } = action
            else {
                continue;
            };
            self.truncate_for(task.0, &path, resumed);
            self.write_bytes(&path, offset, &bytes);
            self.held_now = self.held_now.saturating_sub(bytes.len() as u64);
            self.writes.push((task.0, chunk, path));
            events.push(Event::ChunkWritten { task, chunk });
        }
        events
    }

    /// How often a chunk was read.
    pub fn reads_of(&self, task: u64, chunk: u64) -> u32 {
        self.read_counts
            .get(&(task, chunk))
            .copied()
            .unwrap_or_default()
    }

    /// The next scripted outcome of a call, if there is one.
    fn take_script(&mut self, path: &str, op: Op) -> Option<Failure> {
        self.scripts
            .get_mut(&(path.to_string(), op))
            .and_then(|queue| {
                if queue.is_empty() {
                    None
                } else {
                    queue.pop_front()
                }
            })
    }

    /// The next scripted stat answer, if there is one.
    fn take_stat(&mut self, path: &str) -> Option<(u64, u64)> {
        self.stats.get_mut(path).and_then(|queue| {
            if queue.is_empty() {
                None
            } else {
                queue.pop_front()
            }
        })
    }

    /// Truncates the file at `path`, if this is the first write of the task.
    ///
    /// The rule is the **real backend's**: a transfer that starts from the
    /// beginning says that what is in the file is not ours, and the file is
    /// truncated **once**, before the first write, **whatever offset that
    /// write is at**. A **resumed** transfer does not truncate: the bytes that
    /// are in the file are the chunks that were already transferred, and they
    /// are wanted.
    ///
    /// The fake models it, because a fake that does not is a test suite that
    /// cannot fail: the stale bytes would stay in the fake and the engine's
    /// own fix would be invisible to every engine-level test.
    fn truncate_for(&mut self, task: u64, path: &str, resumed: bool) {
        if resumed {
            return;
        }
        if !self.truncated.insert((task, path.to_string())) {
            return;
        }
        if let Some(entry) = self.written.get_mut(path) {
            entry.clear();
        }
    }

    /// Writes the bytes of a chunk into a path, at the offset they belong to.
    ///
    /// A path the fake was told to **corrupt** gets the bytes flipped: what
    /// lands on the disk is not what was read.
    fn write_bytes(&mut self, path: &str, offset: u64, bytes: &[u8]) {
        let corrupt = self.corrupt.iter().any(|prefix| path.starts_with(prefix));
        let entry = self.written.entry(path.to_string()).or_default();
        let end = offset as usize + bytes.len();
        if entry.len() < end {
            entry.resize(end, 0);
        }
        if corrupt {
            for byte in &mut entry[offset as usize..end] {
                *byte = !*byte;
            }
        } else {
            entry[offset as usize..end].copy_from_slice(bytes);
        }
    }

    /// Gives the bytes of a chunk back.
    fn release(&mut self, task: u64, chunk: u64) {
        if let Some(bytes) = self.held.remove(&(task, chunk)) {
            self.held_now = self.held_now.saturating_sub(bytes.len() as u64);
        }
    }

    /// The events a scripted failure produces.
    ///
    /// `chunk` is `None` when the failure is not about one chunk.
    fn failure_events(&self, task: TaskId, chunk: Option<u64>, outcome: Failure) -> Vec<Event> {
        let error = match outcome {
            Failure::Transient(detail) => TransferError::Transient(detail),
            Failure::Permanent(detail) => TransferError::Permanent(detail),
            Failure::NoSpace(side) => TransferError::NoSpace { side },
            Failure::Drift(size) => TransferError::Drift {
                detail: format!("the size is now {size} bytes"),
            },
        };
        vec![Event::Failed { task, chunk, error }]
    }
}

impl Backend for FakeBackend {
    fn perform(&mut self, action: Action, _now: Instant) -> Vec<Event> {
        match action {
            Action::Read {
                task,
                chunk,
                offset,
                len,
                channel,
                source,
            } => {
                // The attempt is counted **before** the script is looked at: a
                // read that failed was still an attempt, and "the chunk was
                // read twice" is the claim a retry test makes.
                *self.read_counts.entry((task.0, chunk)).or_default() += 1;
                if let Some(outcome) = self.take_script(&source, Op::Read) {
                    return self.failure_events(task, Some(chunk), outcome);
                }
                let bytes = self.bytes_of(&source, offset, len);
                if let Some(old) = self.held.insert((task.0, chunk), bytes) {
                    self.held_now = self.held_now.saturating_sub(old.len() as u64);
                }
                self.held_now += len;
                self.peak_held = self.peak_held.max(self.held_now);
                self.reads.push((task.0, chunk, channel));
                vec![Event::ChunkRead { task, chunk }]
            }
            Action::Write {
                task,
                chunk,
                offset,
                len,
                channel,
                path,
                resumed,
            } => {
                // The `resumed` flag decides the **truncation**: a transfer
                // that starts from the beginning truncates the file once,
                // before the first write, and a resumed transfer does not —
                // the bytes that are already in the file are the chunks that
                // were transferred before the program stopped, and they are
                // wanted. The fake models the rule, because a fake that does
                // not is a test suite that cannot fail.
                if let Some(outcome) = self.take_script(&path, Op::Write) {
                    // The bytes of a failed write are gone.
                    self.release(task.0, chunk);
                    return self.failure_events(task, Some(chunk), outcome);
                }
                let bytes = self.held.remove(&(task.0, chunk)).unwrap_or_default();
                if self.hold_writes {
                    self.deferred.push_back((
                        Action::Write {
                            task,
                            chunk,
                            offset,
                            len,
                            channel,
                            path: path.clone(),
                            resumed,
                        },
                        bytes,
                    ));
                    return Vec::new();
                }
                self.truncate_for(task.0, &path, resumed);
                self.write_bytes(&path, offset, &bytes);
                self.held_now = self.held_now.saturating_sub(bytes.len() as u64);
                self.writes.push((task.0, chunk, path));
                vec![Event::ChunkWritten { task, chunk }]
            }
            Action::Stat { task, source } => {
                if let Some(outcome) = self.take_script(&source, Op::Stat) {
                    return self.failure_events(task, None, outcome);
                }
                let (size, mtime) = match self.take_stat(&source) {
                    Some(answer) => answer,
                    None => (
                        self.files
                            .get(&source)
                            .map(|f| f.len() as u64)
                            .or_else(|| self.generated.get(&source).copied())
                            .unwrap_or(0),
                        0,
                    ),
                };
                vec![Event::Stat { task, size, mtime }]
            }
            Action::Measure { task, path } => {
                // The size of the file the bytes go into — **zero** when
                // there is no such file, which is what a part file that was
                // deleted by hand (or never created) looks like.
                let size = self
                    .written
                    .get(&path)
                    .map(|file| file.len() as u64)
                    .unwrap_or(0);
                vec![Event::Measured { task, size }]
            }
            Action::AtomicReplace {
                task,
                temp,
                destination,
            } => {
                if let Some(outcome) = self.take_script(&temp, Op::Replace) {
                    return self.failure_events(task, None, outcome);
                }
                if let Some(bytes) = self.written.remove(&temp) {
                    self.written.insert(destination, bytes);
                }
                vec![Event::Replaced { task }]
            }
            Action::Cleanup { task, temp } => {
                self.written.remove(&temp);
                let held: Vec<u64> = self
                    .held
                    .keys()
                    .filter(|(id, _)| *id == task.0)
                    .map(|(_, chunk)| *chunk)
                    .collect();
                for chunk in held {
                    self.release(task.0, chunk);
                }
                Vec::new()
            }
        }
    }
}

/// Runs the engine until it has nothing left to do.
///
/// The driver is the other half of the sans-IO arrangement: it asks the
/// engine what to do, performs the actions and feeds the answers back. The
/// loop is **bounded** — a driver that waited for ever would be a hung test,
/// and the bound is what turns "the engine is stuck" into a failure with a
/// message.
///
/// The clock moves on when there is nothing to do, because a chunk waiting
/// for its backoff needs time to pass and no action would pass it.
pub fn drive(engine: &mut Engine, backend: &mut FakeBackend, clock: &mut FakeClock) -> usize {
    drive_with(engine, backend, clock, Vec::new())
}

/// Runs the engine until it has nothing left to do, with actions that are
/// already on their way.
///
/// A caller that performed some actions itself — to pause a task in the
/// middle of a run, say — hands the rest over here, so that nothing the
/// engine is waiting for is lost.
pub fn drive_with(
    engine: &mut Engine,
    backend: &mut FakeBackend,
    clock: &mut FakeClock,
    pending: Vec<Action>,
) -> usize {
    const MAX_ROUNDS: usize = 100_000;
    let mut rounds = 0usize;
    let mut actions = 0usize;
    let mut pending: VecDeque<Action> = pending.into();
    loop {
        rounds += 1;
        assert!(
            rounds <= MAX_ROUNDS,
            "the engine did not settle in {MAX_ROUNDS} rounds: a driver that waits for ever is a \
             hung test, not a slow one"
        );
        pending.extend(engine.handle(Event::Tick, clock.now()));
        // The verification may want the **destination's size**: the level
        // that compares it asks the driver for it, because the engine cannot
        // stat a file and its own counter of the bytes it wrote is a number
        // against itself.
        for (id, path) in engine.awaiting_destination_size() {
            let Some(size) = backend.file_len(&path) else {
                continue;
            };
            let now = clock.advance();
            pending.extend(engine.provide_destination_size(id, size, now));
        }
        // The verification may want the destination's bytes: they are read
        // back from the file the bytes were written to, and the engine asks
        // for the range it wants.
        for (id, offset, len) in engine.awaiting_destination() {
            let Some(path) = engine.write_path(id) else {
                continue;
            };
            let Some(bytes) = backend.file_bytes(&path, offset, len) else {
                continue;
            };
            backend.destination_reads += 1;
            let now = clock.advance();
            pending.extend(engine.provide_destination_bytes(id, offset, &bytes, now));
        }
        let mut did_something = false;
        while let Some(action) = pending.pop_front() {
            did_something = true;
            actions += 1;
            // What the verifier wants to see, and where the bytes are.
            // The engine says what it wants; the driver fetches them from
            // the backend.
            let want_source = match &action {
                Action::Read { task, chunk, .. } => {
                    engine.hashes_in_flight().then_some((*task, *chunk))
                }
                _ => None,
            };
            let want_written = match &action {
                Action::Write {
                    task,
                    chunk,
                    offset,
                    len,
                    path,
                    ..
                } => engine.hashes_written_bytes().then_some((
                    *task,
                    *chunk,
                    path.clone(),
                    *offset,
                    *len,
                )),
                _ => None,
            };
            let events = backend.perform(action, clock.now());
            if let Some((task, chunk)) = want_source {
                if let Some(bytes) = backend.chunk_bytes(task.0, chunk) {
                    engine.hash_chunk(task, chunk, &bytes);
                }
            }
            if let Some((task, chunk, path, offset, len)) = want_written {
                // The bytes are read back from the file, so the hash is of
                // what is on the disk and not of what was in the buffer.
                if let Some(bytes) = backend.file_bytes(&path, offset, len) {
                    engine.hash_written(task, chunk, &bytes);
                }
            }
            let now = clock.advance();
            for event in events {
                pending.extend(engine.handle(event, now));
            }
        }
        if engine.is_idle() {
            return actions;
        }
        if !did_something {
            // Nothing is happening: let the backoff of a waiting chunk pass.
            clock.advance();
        }
    }
}
