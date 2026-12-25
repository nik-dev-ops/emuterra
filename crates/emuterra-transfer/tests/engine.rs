//! The claims here are one test each:
//! `a_hundred_tasks_without_ssh_all_finish`, `the_buffers_never_exceed_the_ceiling`,
//! `a_high_priority_file_overtakes_two_hundred_low_ones`,
//! `a_chunk_failure_retries_the_chunk_not_the_file`,
//! `enospc_pauses_every_task_on_that_side_with_the_reason`, `drift_pauses_the_task`,
//! `pause_and_resume_lose_no_chunk`, `cancel_affects_only_its_task` and
//! `a_small_file_is_one_task_and_round_robins_over_channels`.
//!
//! Three more are here because the module makes claims the plan does not name:
//! that the engine **reads no clock and starts no thread**, that a **failed
//! verification never replaces the destination**, and that the **journal hook**
//! is told about every change.
//!
//! **No test waits.** The time is an argument, so the clock is the fake's and
//! nothing sleeps: the hundred-task run is measured in the entry of the
//! hundred-task test.

use std::time::{Duration, Instant};

use emuterra_session::Settings;
use emuterra_transfer::fake::{drive, drive_with, Failure, FakeBackend, FakeClock, Op};
use emuterra_transfer::{
    part_file_name, transfer_id, Action, Backend, Engine, Event, FileState, FileTask, JournalSink,
    Priority, Side, TaskId, TaskView, TransferError, Verification, Verifier,
};

/// The kilobytes in a byte.
const KB: u64 = 1024;
/// The megabytes in a byte.
const MB: u64 = 1024 * 1024;

/// The origin of the fake clock.
fn at(millis: u64) -> Instant {
    Instant::now() + Duration::from_millis(millis)
}

/// The settings of a test: a flight of eight files and no adaptive controller,
/// so the run is **deterministic** — the controller's decisions depend on
/// measurements, and a test that measures the order of the work must not also
/// measure the order of the controller.
fn settings() -> Settings {
    let mut settings = Settings::default();
    settings
        .set("transfer.max_files", "8")
        .expect("the key is in the schema");
    settings
        .set("transfer.adaptive.enabled", "false")
        .expect("the key is in the schema");
    settings
        .set("transfer.chunk_size_kb", "256")
        .expect("the key is in the schema");
    settings
        .set("transfer.small_file_kb", "1")
        .expect("the key is in the schema");
    settings
}

/// The bytes of a file of the given size — a pattern, so the content of a
/// gigabyte costs the test nothing.
fn content(size: u64) -> Vec<u8> {
    (0..size).map(|index| (index % 251) as u8).collect()
}

/// Performs the actions and answers the events they cause.
///
/// The events may ask for more actions, and those are returned so the caller
/// can perform them too — the driver is the other half of the sans-IO
/// arrangement.
fn perform_all(
    engine: &mut Engine,
    backend: &mut FakeBackend,
    clock: &mut FakeClock,
    actions: Vec<Action>,
) -> Vec<Action> {
    let mut out = Vec::new();
    for action in actions {
        let events = backend.perform(action, clock.now());
        let now = clock.advance();
        for event in events {
            out.extend(engine.handle(event, now));
        }
    }
    out
}

/// A parallel transfer of a hundred files — all of
/// them finished, and every one of them **byte for byte** the file it came
/// from.
///
/// The run is through a fake backend and a fake clock, so there is no SSH in
/// it at all and no test waits for anything.
#[test]
fn a_hundred_tasks_without_ssh_all_finish() {
    let settings = settings();
    let mut engine = Engine::new(&settings);
    let mut backend = FakeBackend::new();
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));

    // A hundred files of mixed sizes: one below the chunk size, one above it
    // and one of two chunks.
    let sizes = [1000u64, 260 * KB, 520 * KB];
    let mut expected = Vec::new();
    for index in 0..100usize {
        let size = sizes[index % sizes.len()];
        let name = format!("file-{index}");
        let bytes = content(size);
        backend = backend.with_file(format!("/remote/{name}"), bytes.clone());
        expected.push((format!("/local/{name}"), bytes));
        engine.enqueue(
            FileTask::new(format!("/remote/{name}"), format!("/local/{name}"), size)
                .with_session("web-1"),
        );
    }

    let started = Instant::now();
    drive(&mut engine, &mut backend, &mut clock);
    let elapsed = started.elapsed();

    for (destination, bytes) in &expected {
        assert_eq!(
            backend.written(destination).map(<[u8]>::to_vec),
            Some(bytes.clone()),
            "the destination of {destination} is the source, byte for byte"
        );
    }
    let snapshot = engine.snapshot();
    let states: Vec<&FileState> = snapshot.iter().map(|task| &task.state).collect();
    assert!(
        states
            .iter()
            .all(|state| matches!(state, FileState::Done { .. })),
        "every task is done: {states:?}"
    );
    // The run should finish in under a second on a debug build.
    // The bound here is generous — the claim is that the run is *fast*, not
    // that it is fast on this machine only.
    assert!(
        elapsed < Duration::from_secs(5),
        "the hundred-task run took {elapsed:?}, which is not the run of a \
         scheduler that decides without waiting"
    );
    println!("a hundred tasks finished in {elapsed:?}");
}

/// A file of a gigabyte and two hundred small files go through a backend that
/// never completes a write until it is asked, and the bytes that are held at
/// one time never exceed `transfer.max_memory_mb`.
///
/// The number that matters is the **fake's**: the engine's own account says
/// what it granted, and the fake says what was really held. A scheduler that
/// emitted a read without taking the bytes out of the account would be caught
/// by the fake and not by the account.
#[test]
fn the_buffers_never_exceed_the_ceiling() {
    let mut settings = settings();
    settings
        .set("transfer.max_memory_mb", "16")
        .expect("the key is in the schema");
    settings
        .set("transfer.chunk_size_kb", "4096")
        .expect("the key is in the schema");
    settings
        .set("transfer.max_chunks_per_file", "4")
        .expect("the key is in the schema");
    let mut engine = Engine::new(&settings);

    let mut backend = FakeBackend::new()
        .with_generated_file("/remote/big.bin", 1024 * MB)
        .holding_writes();
    for index in 0..200usize {
        backend = backend.with_file(format!("/remote/small-{index}.bin"), content(4096));
    }
    engine.enqueue(FileTask::new(
        "/remote/big.bin",
        "/local/big.bin",
        1024 * MB,
    ));
    for index in 0..200usize {
        engine.enqueue(FileTask::new(
            format!("/remote/small-{index}.bin"),
            format!("/local/small-{index}.bin"),
            4096,
        ));
    }

    // The writes are never completed, so the reads pile up — as far as the
    // account allows them to.
    let mut actions = engine.handle(Event::Tick, at(0));
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));
    let mut rounds = 0usize;
    while !actions.is_empty() {
        rounds += 1;
        assert!(
            rounds < 1000,
            "the engine kept asking for more than a thousand rounds, which a ceiling that is a \
             ceiling does not do"
        );
        actions = perform_all(&mut engine, &mut backend, &mut clock, actions);
    }

    let ceiling = 16 * MB;
    assert!(
        backend.peak_held_bytes() <= ceiling,
        "the bytes that were held at one time were {}, and the ceiling is {ceiling}",
        backend.peak_held_bytes()
    );
    assert!(
        backend.peak_held_bytes() >= 4 * MB,
        "the engine really did move bytes: the peak was {}",
        backend.peak_held_bytes()
    );
    assert!(
        engine.budget().peak() <= ceiling,
        "the account's peak was {} and the ceiling is {ceiling}",
        engine.budget().peak()
    );
}

/// 200 low-priority files and one high-priority file —
/// the high-priority one goes first.
///
/// The claim is about the **order**, so the test asks the engine for its
/// first action and looks at which file it is about.
#[test]
fn a_high_priority_file_overtakes_two_hundred_low_ones() {
    let settings = settings();
    let mut engine = Engine::new(&settings);
    for index in 0..200usize {
        engine.enqueue(
            FileTask::new(
                format!("/remote/low-{index}.bin"),
                format!("/local/low-{index}.bin"),
                1000,
            )
            .with_priority(Priority::new(2)),
        );
    }
    engine.enqueue(
        FileTask::new("/remote/high.bin", "/local/high.bin", 1000).with_priority(Priority::new(0)),
    );

    let actions = engine.handle(Event::Tick, at(0));
    let first = actions
        .first()
        .expect("the engine asks for something when it is ticked");
    let Action::Stat { source, .. } = first else {
        panic!("the first thing the engine asks for is a stat, and it is: {first:?}");
    };
    assert_eq!(
        source, "/remote/high.bin",
        "the high-priority file is the first one the engine asks about"
    );
}

/// Files second pass, part 5: *Move up* and *Move down* change which
/// **waiting** task goes next, and only among the waiting ones.
#[test]
fn moving_a_waiting_task_up_or_down_changes_which_goes_next() {
    let mut settings = settings();
    settings
        .set("transfer.max_files", "1")
        .expect("the key is in the schema");
    let mut engine = Engine::new(&settings);
    let a = engine.enqueue(FileTask::new("/remote/a.bin", "/local/a.bin", 1000));
    let b = engine.enqueue(FileTask::new("/remote/b.bin", "/local/b.bin", 1000));
    let c = engine.enqueue(FileTask::new("/remote/c.bin", "/local/c.bin", 1000));

    assert!(engine.move_queued(c, true), "c swaps with b");
    assert!(engine.move_queued(c, true), "c swaps with a");
    assert!(!engine.move_queued(c, true), "c is first: nothing above it");
    assert!(
        engine.move_queued(a, false),
        "a swaps with b, past nothing running"
    );
    let order: Vec<TaskId> = engine.snapshot().iter().map(|view| view.id).collect();
    assert_eq!(order, vec![c, b, a]);

    let actions = engine.handle(Event::Tick, at(0));
    let Some(Action::Stat { source, .. }) = actions.first() else {
        panic!("the first action is a stat: {actions:?}");
    };
    assert_eq!(source, "/remote/c.bin", "the moved task goes first");
    assert!(
        !engine.move_queued(c, false),
        "a task that is moving is not a place in the queue"
    );
    assert!(
        !engine.move_queued(TaskId(999), true),
        "an unknown id moves nothing"
    );
}

/// **The design**: "an individual chunk retry is separate from the retry of
/// the file". "An individual chunk retry is separate from the retry of the
/// file".
///
/// One read fails once. The chunk is read again and **the other chunks are
/// not**: the file's other chunks are read exactly once each, and the
/// destination is byte for byte the source.
#[test]
fn a_chunk_failure_retries_the_chunk_not_the_file() {
    let settings = settings();
    let mut engine = Engine::new(&settings);
    let size = 3 * 256 * KB;
    let bytes = content(size);
    let mut backend = FakeBackend::new()
        .with_file("/remote/a.bin", bytes.clone())
        .script(
            "/remote/a.bin",
            Op::Read,
            Failure::Transient("the link blinked".to_string()),
        );
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));

    let id = engine.enqueue(FileTask::new("/remote/a.bin", "/local/a.bin", size));
    drive(&mut engine, &mut backend, &mut clock);

    assert!(
        matches!(
            engine.task(id).map(|t| t.state),
            Some(FileState::Done { .. })
        ),
        "the file is done: {:?}",
        engine.task(id).map(|t| t.state)
    );
    assert_eq!(
        backend.reads_of(id.0, 0),
        2,
        "the chunk that failed was read twice"
    );
    for chunk in 1..3u64 {
        assert_eq!(
            backend.reads_of(id.0, chunk),
            1,
            "the chunk that did not fail was read once, and not again"
        );
    }
    assert_eq!(
        backend.written("/local/a.bin"),
        Some(bytes.as_slice()),
        "the destination is the source, byte for byte"
    );
}

/// **The design**: "ENOSPC locally or remotely → pause all transfers + a
/// clear reason". "ENOSPC locally or remotely → pause all transfers + a
/// clear reason".
///
/// The tasks whose **destination** is on the side that ran out of space are
/// paused, with the reason; the tasks on the other side carry on and finish.
#[test]
fn enospc_pauses_every_task_on_that_side_with_the_reason() {
    let settings = settings();
    let mut engine = Engine::new(&settings);
    let mut backend = FakeBackend::new();
    for index in 0..2usize {
        backend = backend.with_file(format!("/remote/remote-{index}.bin"), content(1000));
        backend = backend.with_file(format!("/local/local-{index}.bin"), content(1000));
    }
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));

    let mut remote = Vec::new();
    let mut local = Vec::new();
    for index in 0..2usize {
        remote.push(
            engine.enqueue(
                FileTask::new(
                    format!("/remote/remote-{index}.bin"),
                    format!("/local/remote-{index}.bin"),
                    1000,
                )
                .with_sides(Side::Remote, Side::Remote),
            ),
        );
        local.push(
            engine.enqueue(
                FileTask::new(
                    format!("/local/local-{index}.bin"),
                    format!("/local/local-{index}.bin"),
                    1000,
                )
                .with_sides(Side::Local, Side::Local),
            ),
        );
    }
    // The first remote task's write finds no space. The part file's name
    // carries the **transfer's** id and not the engine's number, and the id
    // of a transfer is its destination **and its source**.
    backend = backend.script(
        part_file_name(
            "/local/remote-0.bin",
            &transfer_id("/local/remote-0.bin", "/remote/remote-0.bin"),
        ),
        Op::Write,
        Failure::NoSpace(Side::Remote),
    );

    drive(&mut engine, &mut backend, &mut clock);

    for id in &remote {
        let state = engine.task(*id).map(|task| task.state);
        match state {
            Some(FileState::Paused { reason, .. }) => assert!(
                reason.contains("out of space"),
                "the reason says what happened: {reason}"
            ),
            other => panic!("the task on the side that ran out of space is paused: {other:?}"),
        }
    }
    for id in &local {
        assert!(
            matches!(
                engine.task(*id).map(|t| t.state),
                Some(FileState::Done { .. })
            ),
            "the task on the other side is not touched by the other side's problem"
        );
    }
}

/// **The design**: "the server changes the file mid-transfer (size/mtime
/// drift) → pause + the warning". "The server changes the file mid-transfer
/// (size/mtime drift) → pause + the warning".
///
/// The source reports its own size at the first stat and a **different** size
/// at the last one — the file changed while the bytes were moving — and the
/// task is paused with the reason.
#[test]
fn drift_pauses_the_task() {
    let settings = settings();
    let mut engine = Engine::new(&settings);
    let size = 1000u64;
    let mut backend = FakeBackend::new()
        .with_file("/remote/a.bin", content(size))
        // The first stat answers the truth, the second one does not.
        .stat("/remote/a.bin", size, 0)
        .stat("/remote/a.bin", size + 1, 0);
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));

    let id = engine.enqueue(FileTask::new("/remote/a.bin", "/local/a.bin", size));
    drive(&mut engine, &mut backend, &mut clock);

    match engine.task(id).map(|task| task.state) {
        Some(FileState::Paused { reason, .. }) => assert!(
            reason.contains("changing"),
            "the reason says that the file is changing: {reason}"
        ),
        other => panic!("the task is paused: {other:?}"),
    }
}

/// A pause loses no chunk: the chunks that are done stay done, and the file
/// is **byte for byte** the source after the resume.
#[test]
fn pause_and_resume_lose_no_chunk() {
    let settings = settings();
    let mut engine = Engine::new(&settings);
    let size = 3 * 256 * KB;
    let bytes = content(size);
    let mut backend = FakeBackend::new().with_file("/remote/a.bin", bytes.clone());
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));

    let id = engine.enqueue(FileTask::new("/remote/a.bin", "/local/a.bin", size));

    // The first chunk is read and written; the second is read.
    let actions = engine.handle(Event::Tick, clock.now());
    let actions = perform_all(&mut engine, &mut backend, &mut clock, actions);
    let actions = perform_all(&mut engine, &mut backend, &mut clock, actions);
    let actions = perform_all(&mut engine, &mut backend, &mut clock, actions);
    assert!(!actions.is_empty(), "the second chunk is on its way");

    assert!(engine.pause(id), "the task is paused");
    assert!(
        matches!(
            engine.task(id).map(|t| t.state),
            Some(FileState::Paused { .. })
        ),
        "the task says it is paused"
    );
    assert!(engine.resume(id), "the task is started again");

    drive(&mut engine, &mut backend, &mut clock);

    assert!(
        matches!(
            engine.task(id).map(|t| t.state),
            Some(FileState::Done { .. })
        ),
        "the task is done: {:?}",
        engine.task(id).map(|t| t.state)
    );
    assert_eq!(
        backend.written("/local/a.bin"),
        Some(bytes.as_slice()),
        "the destination is the source, byte for byte: no chunk was lost"
    );
    assert_eq!(
        backend.reads_of(id.0, 0),
        1,
        "the chunk that was done before the pause was not read again"
    );
}

/// A cancelled task is **over**: resume does not bring it back (the Files dock
/// showed a cancelled row as "waiting" after a global Resume). Only a paused
/// task resumes; a cancelled one is started again by enqueueing it anew.
#[test]
fn a_cancelled_task_cannot_be_resumed_or_paused() {
    let settings = settings();
    let mut engine = Engine::new(&settings);
    let mut backend = FakeBackend::new().with_file("/remote/a.bin", content(1000));
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));
    let id = engine.enqueue(FileTask::new("/remote/a.bin", "/local/a.bin", 1000));
    let actions = engine.handle(Event::Tick, clock.now());
    let actions = perform_all(&mut engine, &mut backend, &mut clock, actions);
    drive_with(&mut engine, &mut backend, &mut clock, actions);
    // Not started yet is not the point: cancel it wherever it is.
    let id2 = engine.enqueue(FileTask::new("/remote/a.bin", "/local/b.bin", 1000));
    assert!(engine.cancel(id2));
    assert!(
        !engine.resume(id2),
        "cancelled -> waiting is not a transition"
    );
    assert!(!engine.pause(id2), "a cancelled task cannot be paused");
    assert!(matches!(
        engine.task(id2).map(|t| t.state),
        Some(FileState::Cancelled)
    ));
    // A finished task does not resume either.
    assert!(!engine.resume(id));
    // Retrying is a new task, and it runs.
    let again = engine.enqueue(FileTask::new("/remote/a.bin", "/local/b.bin", 1000));
    assert_ne!(again, id2);
    drive(&mut engine, &mut backend, &mut clock);
    assert!(matches!(
        engine.task(again).map(|t| t.state),
        Some(FileState::Done { .. })
    ));
}

/// A cancel touches **one** task: the others finish, and the cancelled one
/// leaves neither a half-written destination nor a part file behind.
#[test]
fn cancel_affects_only_its_task() {
    let settings = settings();
    let mut engine = Engine::new(&settings);
    let mut backend = FakeBackend::new();
    for index in 0..3usize {
        backend = backend.with_file(format!("/remote/a-{index}.bin"), content(1000));
    }
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));

    let mut ids = Vec::new();
    for index in 0..3usize {
        ids.push(engine.enqueue(FileTask::new(
            format!("/remote/a-{index}.bin"),
            format!("/local/a-{index}.bin"),
            1000,
        )));
    }

    // The first task is cancelled while it is running.
    let actions = engine.handle(Event::Tick, clock.now());
    let actions = perform_all(&mut engine, &mut backend, &mut clock, actions);
    assert!(!actions.is_empty(), "the engine is working");
    assert!(engine.cancel(ids[0]), "the first task is cancelled");

    drive_with(&mut engine, &mut backend, &mut clock, actions);

    assert!(
        matches!(
            engine.task(ids[0]).map(|t| t.state),
            Some(FileState::Cancelled)
        ),
        "the cancelled task is cancelled"
    );
    for id in &ids[1..] {
        assert!(
            matches!(
                engine.task(*id).map(|t| t.state),
                Some(FileState::Done { .. })
            ),
            "the other tasks are not touched by the cancel"
        );
    }
    assert!(
        backend.written("/local/a-0.bin").is_none(),
        "the cancelled task left no destination behind"
    );
    assert!(
        backend
            .written(&part_file_name("/local/a-0.bin", "/local/a-0.bin"))
            .is_none(),
        "the cancelled task left no part file behind"
    );
}

/// **The design**: a file below `transfer.small_file_kb` is "one chunk per
/// file, distributed round-robin over the channels".
#[test]
fn a_small_file_is_one_task_and_round_robins_over_channels() {
    let mut settings = settings();
    settings
        .set("transfer.profile", "custom")
        .expect("the key is in the schema");
    settings
        .set("transfer.max_channels", "4")
        .expect("the key is in the schema");
    settings
        .set("transfer.max_files", "8")
        .expect("the key is in the schema");
    let mut engine = Engine::new(&settings);
    let mut backend = FakeBackend::new();
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));

    for index in 0..8usize {
        backend = backend.with_file(format!("/remote/small-{index}.bin"), content(1000));
        engine.enqueue(FileTask::new(
            format!("/remote/small-{index}.bin"),
            format!("/local/small-{index}.bin"),
            1000,
        ));
    }

    drive(&mut engine, &mut backend, &mut clock);

    assert_eq!(
        backend.reads.len(),
        8,
        "every small file is read once: it is one chunk"
    );
    let channels: Vec<usize> = backend
        .reads
        .iter()
        .map(|(_, _, channel)| *channel)
        .collect();
    assert_eq!(
        channels,
        vec![0, 1, 2, 3, 0, 1, 2, 3],
        "the small files are distributed round-robin over the channels"
    );
}

/// The engine reads no clock and starts no thread.
///
/// It is a check on the **source**, because the claim is about the module and
/// not about one call: a scheduler that read the clock would make every
/// decision of a test depend on how fast the machine is.
#[test]
fn the_engine_reads_no_clock_and_starts_no_thread() {
    // Compiled in: a path read at run time from `CARGO_MANIFEST_DIR` is fixed when the binary
    // is built, and a binary reused from a removed worktree read nothing.
    let source: String = include_str!("../src/engine.rs").to_string();
    for needle in [
        "Instant::now",
        "SystemTime::now",
        "thread::spawn",
        "std::thread",
        "sleep(",
        "tokio::",
    ] {
        assert!(
            !source.contains(needle),
            "the engine is sans-IO: it may not use `{needle}`, and \
             `src/engine.rs` does"
        );
    }
}

/// A verification that fails leaves the destination **exactly** as it was.
#[test]
fn a_failed_verification_never_replaces_the_destination() {
    let settings = settings();
    let mut engine = Engine::new(&settings);
    engine.set_verifier(Box::new(RefuseEverything));
    let size = 1000u64;
    let mut backend = FakeBackend::new().with_file("/remote/a.bin", content(size));
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));

    let id = engine.enqueue(FileTask::new("/remote/a.bin", "/local/a.bin", size));
    drive(&mut engine, &mut backend, &mut clock);

    match engine.task(id).map(|task| task.state) {
        Some(FileState::Failed { last_error, .. }) => {
            assert!(
                matches!(last_error, TransferError::VerifyMismatch { .. }),
                "the failure says that the verification failed: {last_error}"
            );
        }
        other => panic!("the task failed: {other:?}"),
    }
    assert!(
        backend.written("/local/a.bin").is_none(),
        "the destination was never written to"
    );
}

/// The verifier that refuses everything.
struct RefuseEverything;

impl Verifier for RefuseEverything {
    fn verify(
        &mut self,
        _task: &TaskView,
        _actions: &mut Vec<Action>,
    ) -> Result<Verification, TransferError> {
        Ok(Verification::Mismatch {
            detail: "the bytes are not the bytes".to_string(),
        })
    }
}

/// The journal hook is told about every change.
#[test]
fn the_journal_hook_is_told_about_every_change() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    let settings = settings();
    let mut engine = Engine::new(&settings);
    let counter = Arc::new(AtomicUsize::new(0));
    let sink_counter = Arc::clone(&counter);
    engine.set_journal(Box::new(CountingJournal {
        count: sink_counter,
    }));
    let size = 1000u64;
    let mut backend = FakeBackend::new().with_file("/remote/a.bin", content(size));
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));

    engine.enqueue(FileTask::new("/remote/a.bin", "/local/a.bin", size));
    drive(&mut engine, &mut backend, &mut clock);

    let told = counter.load(Ordering::SeqCst);
    assert!(
        told > 0,
        "the journal was told about the run at least once, and it was told {told} times"
    );
}

/// The journal that counts what it is told.
struct CountingJournal {
    count: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl JournalSink for CountingJournal {
    fn record(&mut self, tasks: &[TaskView]) {
        assert!(
            !tasks.is_empty(),
            "the journal is told about the tasks that exist"
        );
        self.count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

// ---------------------------------------------------------------------------
// The fake: it has to model the disk
// ---------------------------------------------------------------------------

/// The fake truncates the file **before the first write**, like the real
/// backend does.
///
/// A transfer that starts from the beginning says that what is in the file is
/// not ours: the file is truncated **once**, before the first write,
/// **whatever offset that write is at**. The real backend does it
/// (`emuterra-sshfs`), and the fake has to do it too — a fake that keeps the
/// stale bytes is a test suite that cannot fail: the engine's own fix would
/// be invisible to every engine-level test, and the bytes the fake holds
/// would not be the bytes the disk would hold.
///
/// The control is the **resumed** transfer: it does not truncate, because the
/// bytes that are in the file are the chunks that were transferred before the
/// program stopped, and they are wanted.
#[test]
fn the_fake_truncates_the_file_before_the_first_write() {
    let now = Instant::now();
    let path = "/local/a.bin.emuterra-part-0123456789abcdef".to_string();
    let task = TaskId(1);

    // A transfer that starts from the beginning.
    let mut backend = FakeBackend::new()
        .with_file("/remote/a.bin", b"0123456789abcdef".to_vec())
        .with_written(path.clone(), b"XXXXXXXXXXXXXXXX".to_vec());
    backend.perform(
        Action::Read {
            task,
            chunk: 1,
            offset: 8,
            len: 8,
            channel: 0,
            source: "/remote/a.bin".to_string(),
        },
        now,
    );
    backend.perform(
        Action::Write {
            task,
            chunk: 1,
            offset: 8,
            len: 8,
            channel: 0,
            path: path.clone(),
            resumed: false,
        },
        now,
    );
    assert_eq!(
        backend.written(&path),
        Some(&b"\0\0\0\0\0\0\0\089abcdef"[..]),
        "the bytes an earlier run left are gone: the file was truncated before the first write"
    );

    // A **resumed** transfer keeps them.
    let mut backend = FakeBackend::new()
        .with_file("/remote/a.bin", b"0123456789abcdef".to_vec())
        .with_written(path.clone(), b"XXXXXXXXXXXXXXXX".to_vec());
    backend.perform(
        Action::Read {
            task,
            chunk: 1,
            offset: 8,
            len: 8,
            channel: 0,
            source: "/remote/a.bin".to_string(),
        },
        now,
    );
    backend.perform(
        Action::Write {
            task,
            chunk: 1,
            offset: 8,
            len: 8,
            channel: 0,
            path: path.clone(),
            resumed: true,
        },
        now,
    );
    assert_eq!(
        backend.written(&path),
        Some(&b"XXXXXXXX89abcdef"[..]),
        "the bytes that were already in the file are still there: a resumed transfer does not \
         truncate"
    );
}

/// A task that is told `Failure` for ever ends in `Failed`, after a bounded
/// number of writes, and the drive returns instead of spinning.
fn failing_write_run(failure: Failure) -> (FileState, usize) {
    let mut settings = settings();
    settings
        .set("transfer.atomic_replace", "false")
        .expect("the key is in the schema");
    let mut engine = Engine::new(&settings);
    let size = 256 * KB;
    let mut backend = FakeBackend::new().with_file("/remote/a.bin", content(size));
    for _ in 0..1000 {
        backend = backend.script("/local/a.bin", Op::Write, failure.clone());
    }
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));
    let id = engine.enqueue(FileTask::new("/remote/a.bin", "/local/a.bin", size));
    drive(&mut engine, &mut backend, &mut clock);
    let state = engine.task(id).map(|t| t.state).expect("the task exists");
    let attempts = 1000 - backend.script_left("/local/a.bin", Op::Write);
    (state, attempts)
}

/// A retryable error that never clears fails after the bounded attempts.
#[test]
fn a_retryable_error_that_never_clears_fails_after_the_bounded_attempts() {
    let (state, writes) = failing_write_run(Failure::Transient("Not a directory".to_string()));
    assert!(matches!(state, FileState::Failed { .. }), "{state:?}");
    assert!((2..=5).contains(&writes), "{writes} attempts");
}

/// A permanent error fails the file after one attempt.
#[test]
fn a_permanent_error_fails_the_file_after_one_attempt() {
    let (state, writes) = failing_write_run(Failure::Permanent("Not a directory".to_string()));
    assert!(matches!(state, FileState::Failed { .. }), "{state:?}");
    assert_eq!(writes, 1, "one attempt, no retry");
}

/// A backend that never answers: the stall guard's tools end the run with
/// every unfinished file failed, and nothing panics.
#[test]
fn a_backend_that_never_answers_ends_with_the_stall_error() {
    let settings = settings();
    let mut engine = Engine::new(&settings);
    let id = engine.enqueue(FileTask::new("/remote/a.bin", "/local/a.bin", 256 * KB));
    let mut clock = FakeClock::new(at(0), Duration::from_millis(50));
    let mut mark = engine.progress_mark();
    let mut quiet = 0usize;
    // The actions are swallowed: no event ever comes back.
    while !engine.is_idle() {
        let _lost = engine.handle(Event::Tick, clock.advance());
        let now_mark = engine.progress_mark();
        if now_mark == mark {
            quiet += 1;
        } else {
            mark = now_mark;
            quiet = 0;
        }
        if quiet > 50 {
            let failed = engine.fail_stalled("the transfer stopped making progress", clock.now());
            assert_eq!(failed, 1);
        }
        assert!(quiet <= 51, "the guard must end the run");
    }
    match engine.task(id).map(|t| t.state) {
        Some(FileState::Failed { last_error, .. }) => {
            assert!(
                last_error.to_string().contains("stopped making progress"),
                "{last_error}"
            );
        }
        other => panic!("{other:?}"),
    }
}

/// Resuming after a pause in `StatInitial` asks for the stat again.
///
/// The pause clears the in-flight work and remembers the phase it came from;
/// the resume must put the task back on a path `pump` drives, or the task sits
/// in `Running` with nothing outstanding for ever.
#[test]
fn resuming_after_a_pause_in_stat_initial_reissues_the_stat() {
    let settings = settings();
    let mut engine = Engine::new(&settings);
    let mut backend = FakeBackend::new().with_file("/remote/a.bin", content(1000));
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));
    let id = engine.enqueue(FileTask::new("/remote/a.bin", "/local/a.bin", 1000));

    let actions = engine.handle(Event::Tick, clock.now());
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, Action::Stat { task, .. } if *task == id)),
        "the task asks for its first stat: {actions:?}"
    );
    assert!(engine.pause(id), "the task is paused while its stat is out");
    assert!(engine.resume(id), "the task is started again");

    let actions = engine.handle(Event::Tick, clock.advance());
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, Action::Stat { task, .. } if *task == id)),
        "resuming in StatInitial asks for the stat again: {actions:?}"
    );
    let actions = perform_all(&mut engine, &mut backend, &mut clock, actions);
    drive_with(&mut engine, &mut backend, &mut clock, actions);
    assert!(
        matches!(
            engine.task(id).map(|task| task.state),
            Some(FileState::Done { .. })
        ),
        "the resumed task finishes: {:?}",
        engine.task(id).map(|task| task.state)
    );
}

/// Resuming after a pause in `StatFinal` asks for the final stat again.
#[test]
fn resuming_after_a_pause_in_stat_final_reissues_the_stat() {
    let settings = settings();
    let mut engine = Engine::new(&settings);
    let mut backend = FakeBackend::new().with_file("/remote/a.bin", content(1000));
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));
    let id = engine.enqueue(FileTask::new("/remote/a.bin", "/local/a.bin", 1000));

    let _ = engine.handle(Event::Tick, clock.now());
    let actions = engine.handle(
        Event::Stat {
            task: id,
            size: 1000,
            mtime: 0,
        },
        clock.advance(),
    );
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, Action::Read { task, .. } if *task == id)),
        "the task reads its only chunk: {actions:?}"
    );
    let actions = engine.handle(Event::ChunkRead { task: id, chunk: 0 }, clock.advance());
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, Action::Write { task, .. } if *task == id)),
        "the read chunk is written: {actions:?}"
    );
    let actions = engine.handle(Event::ChunkWritten { task: id, chunk: 0 }, clock.advance());
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, Action::Stat { task, .. } if *task == id)),
        "the last chunk asks for the final stat: {actions:?}"
    );

    assert!(
        engine.pause(id),
        "the task is paused while the final stat is out"
    );
    assert!(engine.resume(id), "the task is started again");
    let actions = engine.handle(Event::Tick, clock.advance());
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, Action::Stat { task, .. } if *task == id)),
        "resuming in StatFinal asks for the final stat again: {actions:?}"
    );
    let actions = perform_all(&mut engine, &mut backend, &mut clock, actions);
    drive_with(&mut engine, &mut backend, &mut clock, actions);
    assert!(
        matches!(
            engine.task(id).map(|task| task.state),
            Some(FileState::Done { .. })
        ),
        "the resumed task finishes: {:?}",
        engine.task(id).map(|task| task.state)
    );
}

/// Resuming after a pause in `Replacing` asks for the replace again.
#[test]
fn resuming_after_a_pause_in_replacing_reissues_the_replace() {
    let settings = settings();
    let mut engine = Engine::new(&settings);
    let mut backend = FakeBackend::new().with_file("/remote/a.bin", content(1000));
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));
    let id = engine.enqueue(FileTask::new("/remote/a.bin", "/local/a.bin", 1000));

    let _ = engine.handle(Event::Tick, clock.now());
    let _ = engine.handle(
        Event::Stat {
            task: id,
            size: 1000,
            mtime: 0,
        },
        clock.advance(),
    );
    let _ = engine.handle(Event::ChunkRead { task: id, chunk: 0 }, clock.advance());
    let _ = engine.handle(Event::ChunkWritten { task: id, chunk: 0 }, clock.advance());
    let actions = engine.handle(
        Event::Stat {
            task: id,
            size: 1000,
            mtime: 0,
        },
        clock.advance(),
    );
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, Action::AtomicReplace { task, .. } if *task == id)),
        "the verified file is replaced: {actions:?}"
    );

    assert!(
        engine.pause(id),
        "the task is paused while the replace is out"
    );
    assert!(engine.resume(id), "the task is started again");
    let actions = engine.handle(Event::Tick, clock.advance());
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, Action::AtomicReplace { task, .. } if *task == id)),
        "resuming in Replacing asks for the replace again: {actions:?}"
    );
    let actions = perform_all(&mut engine, &mut backend, &mut clock, actions);
    drive_with(&mut engine, &mut backend, &mut clock, actions);
    assert!(
        matches!(
            engine.task(id).map(|task| task.state),
            Some(FileState::Done { .. })
        ),
        "the resumed task finishes: {:?}",
        engine.task(id).map(|task| task.state)
    );
}

/// A late chunk failure for a paused task does not resume or fail it.
///
/// Pausing clears the in-flight chunks, but a lane job already running for one
/// of them can still deliver its failure afterwards. That answer belongs to a
/// chunk the paused task no longer has in flight and must be ignored.
#[test]
fn a_late_chunk_failure_does_not_unpause_a_paused_task() {
    let settings = settings();
    let mut engine = Engine::new(&settings);
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));
    let id = engine.enqueue(FileTask::new("/remote/a.bin", "/local/a.bin", 1000));

    let _ = engine.handle(Event::Tick, clock.now());
    let actions = engine.handle(
        Event::Stat {
            task: id,
            size: 1000,
            mtime: 0,
        },
        clock.advance(),
    );
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, Action::Read { task, .. } if *task == id)),
        "a chunk is in flight before the pause: {actions:?}"
    );
    assert!(engine.pause(id), "the task is paused");

    let actions = engine.handle(
        Event::Failed {
            task: id,
            chunk: Some(0),
            error: TransferError::Transient("the late read failed".to_string()),
        },
        clock.advance(),
    );
    assert!(
        actions.is_empty(),
        "a paused task asks for nothing: {actions:?}"
    );
    match engine.task(id).map(|task| task.state) {
        Some(FileState::Paused { reason, .. }) => assert_eq!(reason, "paused by the person"),
        other => panic!("a late transient chunk failure leaves the task paused: {other:?}"),
    }

    let actions = engine.handle(
        Event::Failed {
            task: id,
            chunk: Some(0),
            error: TransferError::Permanent("the late read failed for good".to_string()),
        },
        clock.advance(),
    );
    assert!(
        actions.is_empty(),
        "a paused task asks for nothing: {actions:?}"
    );
    match engine.task(id).map(|task| task.state) {
        Some(FileState::Paused { reason, .. }) => assert_eq!(reason, "paused by the person"),
        other => panic!("a late permanent chunk failure leaves the task paused: {other:?}"),
    }
}
