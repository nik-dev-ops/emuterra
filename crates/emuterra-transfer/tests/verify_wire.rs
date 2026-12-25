//! The verification levels, **wired into the scheduler**.
//!
//! The levels themselves are tested in `tests/verify.rs`: they are a pure
//! function of what is known about the two sides. What is tested **here** is
//! the wiring — the scheduler asks the levels, the bytes that move are
//! hashed, and a destination that is corrupted **fails the task** and leaves
//! the destination exactly as it was.
//!
//! | the test | the claim |
//! |---|---|
//! | `a_corrupted_destination_fails_the_task` | the `full` level reads the destination back, finds other bytes than it sent, and fails the task — and the destination is not replaced |
//! | `a_corrupted_destination_fails_the_local_level_too` | the `local` level compares the bytes that landed with the bytes that left the source |
//! | `the_off_level_hashes_nothing` | `off` asks for no bytes at all |
//! | `the_length_level_hashes_nothing` | `length` compares the two sizes and asks for no bytes |
//! | `the_length_level_does_not_notice_a_corrupted_destination` | — |
//! | `the_source_is_hashed_chunk_by_chunk` | every chunk that leaves the source is hashed, once |
//! | `the_full_level_reads_the_destination_back` | the destination is read back, in pieces |
//! | `a_fallback_is_never_silent` | `remote-hash` falls back to the length **and says so** |
//!
//! **No test waits.** The time is an argument, the clock is the fake's and
//! nothing sleeps: the whole run is measured in the entry of the test.

use std::time::{Duration, Instant};

use emuterra_session::Settings;
use emuterra_transfer::fake::{drive, FakeBackend, FakeClock};
use emuterra_transfer::{
    Engine, FileState, FileTask, Journal, JournalState, JournalTask, LevelHook, Priority, Side,
    SourceFacts, TaskId, TaskView, TransferDirection, TransferError, Verification, Verifier,
};

/// The kilobytes in a byte.
const KB: u64 = 1024;

/// The origin of the fake clock.
fn at(millis: u64) -> Instant {
    Instant::now() + Duration::from_millis(millis)
}

/// The settings of a test: the given level, a small chunk, and no adaptive
/// controller — the controller's decisions depend on measurements, and a
/// test that counts the bytes that were hashed must not also measure the
/// controller.
fn settings(level: &str) -> Settings {
    let mut settings = Settings::default();
    settings
        .set("transfer.verify", level)
        .expect("the key is in the schema");
    settings
        .set("transfer.max_files", "8")
        .expect("the key is in the schema");
    settings
        .set("transfer.adaptive.enabled", "false")
        .expect("the key is in the schema");
    settings
        .set("transfer.chunk_size_kb", "4")
        .expect("the key is in the schema");
    settings
        .set("transfer.small_file_kb", "1")
        .expect("the key is in the schema");
    settings
}

/// The bytes of a file of the given size — a pattern, so the content of a
/// big file costs the test nothing.
fn content(size: u64) -> Vec<u8> {
    (0..size).map(|index| (index % 251) as u8).collect()
}

/// A file of six hundred kilobytes — three chunks of two hundred and fifty-six.
const SIZE: u64 = 600 * KB;

/// An engine with the levels in force, and a backend that serves the file.
fn engine_and_backend(level: &str) -> (Engine, FakeBackend, FakeClock) {
    let settings = settings(level);
    let mut engine = Engine::new(&settings);
    engine.set_verifier(Box::new(LevelHook::from_settings(&settings)));
    let backend = FakeBackend::new().with_file("/remote/a.bin", content(SIZE));
    let clock = FakeClock::new(at(0), Duration::from_millis(1));
    (engine, backend, clock)
}

/// The task of the tests: an upload of `/remote/a.bin` to `/local/a.bin`.
const SOURCE: &str = "/remote/a.bin";
const DESTINATION: &str = "/local/a.bin";

/// **A corrupted destination fails the task**, and the destination is left
/// exactly as it was.
///
/// The `full` level reads the destination **back** from the disk, so the
/// bytes that are on the disk are the bytes that are compared — and a file
/// that was damaged on the way there is a failure and not a pass.
#[test]
fn a_corrupted_destination_fails_the_task() {
    let (mut engine, mut backend, mut clock) = engine_and_backend("full");
    backend = backend.corrupting(DESTINATION);

    let id = engine.enqueue(FileTask::new(SOURCE, DESTINATION, SIZE));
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
        backend.written(DESTINATION).is_none(),
        "the destination was never written to: the part file was thrown away and the rename \
         never happened"
    );
}

/// The `local` level compares the bytes that **landed** with the bytes that
/// left the source — and a destination that was damaged on the way there is
/// caught by that too.
#[test]
fn a_corrupted_destination_fails_the_local_level_too() {
    let (mut engine, mut backend, mut clock) = engine_and_backend("local");
    backend = backend.corrupting(DESTINATION);

    let id = engine.enqueue(FileTask::new(SOURCE, DESTINATION, SIZE));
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
        backend.written(DESTINATION).is_none(),
        "the destination was never written to"
    );
}

/// The `off` level asks for **no** bytes at all: nothing is hashed and the
/// destination is not read back.
#[test]
fn the_off_level_hashes_nothing() {
    let (mut engine, mut backend, mut clock) = engine_and_backend("off");

    let id = engine.enqueue(FileTask::new(SOURCE, DESTINATION, SIZE));
    drive(&mut engine, &mut backend, &mut clock);

    assert!(
        matches!(
            engine.task(id).map(|task| task.state),
            Some(FileState::Done { .. })
        ),
        "the task finished"
    );
    assert_eq!(
        backend.chunk_bytes_calls, 0,
        "the bytes that leave the source were never asked for"
    );
    assert_eq!(
        backend.destination_reads, 0,
        "the destination was never read back"
    );
}

/// The `length` level compares the two **sizes**, and asks for no bytes.
#[test]
fn the_length_level_hashes_nothing() {
    let (mut engine, mut backend, mut clock) = engine_and_backend("length");

    let id = engine.enqueue(FileTask::new(SOURCE, DESTINATION, SIZE));
    drive(&mut engine, &mut backend, &mut clock);

    assert!(
        matches!(
            engine.task(id).map(|task| task.state),
            Some(FileState::Done { .. })
        ),
        "the task finished"
    );
    assert_eq!(
        backend.chunk_bytes_calls, 0,
        "the bytes that leave the source were never asked for"
    );
    assert_eq!(
        backend.destination_reads, 0,
        "the destination was never read back"
    );
}

/// The test is here because a level that is quietly stronger than it says is
/// as bad as one that is quietly weaker: the person who chose `length`
/// chose the size and not the bytes.
#[test]
fn the_length_level_does_not_notice_a_corrupted_destination() {
    let (mut engine, mut backend, mut clock) = engine_and_backend("length");
    backend = backend.corrupting(DESTINATION);

    let id = engine.enqueue(FileTask::new(SOURCE, DESTINATION, SIZE));
    drive(&mut engine, &mut backend, &mut clock);

    assert!(
        matches!(
            engine.task(id).map(|task| task.state),
            Some(FileState::Done { .. })
        ),
        "the level compares the sizes, and the sizes are the same"
    );
}

/// Every chunk that leaves the source is hashed — **once**, and the number of
/// the asks is the number of the chunks.
#[test]
fn the_source_is_hashed_chunk_by_chunk() {
    let (mut engine, mut backend, mut clock) = engine_and_backend("local");

    let id = engine.enqueue(FileTask::new(SOURCE, DESTINATION, SIZE));
    drive(&mut engine, &mut backend, &mut clock);

    assert!(
        matches!(
            engine.task(id).map(|task| task.state),
            Some(FileState::Done { .. })
        ),
        "the task finished"
    );
    // Six hundred kilobytes in two-hundred-and-fifty-six-kilobyte chunks:
    // three chunks.
    assert_eq!(
        backend.chunk_bytes_calls, 3,
        "the bytes of every chunk that left the source were asked for, once"
    );
}

/// The `full` level reads the destination **back**, in pieces — and the
/// pieces are the pieces of the task's own chunk size.
#[test]
fn the_full_level_reads_the_destination_back() {
    let (mut engine, mut backend, mut clock) = engine_and_backend("full");

    let id = engine.enqueue(FileTask::new(SOURCE, DESTINATION, SIZE));
    drive(&mut engine, &mut backend, &mut clock);

    assert!(
        matches!(
            engine.task(id).map(|task| task.state),
            Some(FileState::Done { .. })
        ),
        "the task finished"
    );
    assert_eq!(
        backend.destination_reads, 3,
        "the destination was read back in three pieces"
    );
    assert_eq!(
        engine
            .task(id)
            .expect("the task remains visible")
            .verification_done,
        SIZE,
        "the engine exposes bytes read back so the queue can report verification progress"
    );
    assert_eq!(
        backend.chunk_bytes_calls, 3,
        "the bytes of every chunk that left the source were asked for, once"
    );
}

/// A downgrade is **never silent**: `remote-hash` against a server that
/// advertises no hash extension compares the length, and the task's note
/// says so.
#[test]
fn a_fallback_is_never_silent() {
    let (mut engine, mut backend, mut clock) = engine_and_backend("remote-hash");

    let id = engine.enqueue(FileTask::new(SOURCE, DESTINATION, SIZE));
    drive(&mut engine, &mut backend, &mut clock);

    assert!(
        matches!(
            engine.task(id).map(|task| task.state),
            Some(FileState::Done { .. })
        ),
        "the task finished"
    );
    let note = engine
        .task(id)
        .and_then(|task| task.note)
        .expect("the fallback is reported");
    assert!(
        note.contains("hash extension"),
        "the note says that the server advertises no hash extension: {note}"
    );
}

/// The verifier's own answer is the engine's answer: a hook that is asked
/// for the levels' verdict gets it.
#[test]
fn the_hook_answers_with_the_levels_own_verdict() {
    let settings = settings("length");
    let hook = LevelHook::from_settings(&settings);
    assert_eq!(
        hook.level(),
        emuterra_transfer::verify::Verify::Length,
        "the level is read out of the settings"
    );
    assert_eq!(
        hook.algo(),
        emuterra_transfer::verify::ChecksumAlgo::Blake3,
        "the algorithm is read out of the settings"
    );
    let _ = Verification::Pending;
}

// ---------------------------------------------------------------------------
// The destination, and not the counter
// ---------------------------------------------------------------------------

/// **The `length` level compares the destination, and not the counter.**
///
/// The engine's counter says how many bytes it believes it wrote, and the
/// source's size is the number it was told to write — so a comparison of the
/// two is a **number against itself**, and a file that never landed passes
/// it. The level must compare the size of the file that is really there, and
/// the **driver** is the only one who can measure it: the engine is sans-IO.
///
/// Setting the verifier's `destination_size` back
/// to the engine's counter makes this test red.
#[test]
fn the_length_level_compares_the_destination_and_not_the_counter() {
    let mut hook = LevelHook::from_settings(&settings("length"));
    let view = TaskView {
        id: TaskId(1),
        session: "web-1".to_string(),
        source: SOURCE.to_string(),
        destination: DESTINATION.to_string(),
        size: SIZE,
        // The engine's counter: every byte it believes it wrote.
        done: SIZE,
        verification_done: 0,
        chunk_size: 4 * KB,
        done_chunks: Vec::new(),
        priority: Priority::HIGHEST,
        source_side: Side::Remote,
        destination_side: Side::Local,
        state: FileState::Verifying,
        note: None,
        resumed: false,
        // The file that is really there: one byte short.
        destination_size: Some(SIZE - 1),
    };
    let verdict = hook.verify(&view, &mut Vec::new());
    match verdict {
        Ok(Verification::Mismatch { detail }) => assert!(
            detail.contains("bytes"),
            "the failure names the two sizes: {detail}"
        ),
        other => panic!("the verification failed on the destination's size: {other:?}"),
    }
}

/// The same claim, through the **scheduler**: a destination that is short
/// fails the task at the `length` level, and the destination is not
/// replaced.
///
/// The source's file is half the size the task says it is — the stat lies,
/// so the drift rule does not pause the task, and the bytes that are read
/// are short. The engine's counter says every byte was written; the file
/// that lands is **short**, and the level compares the file.
#[test]
fn a_short_destination_fails_the_task_at_length() {
    let (mut engine, mut backend, mut clock) = engine_and_backend("length");
    backend = backend
        .with_file(SOURCE, content(SIZE / 2))
        // The source's stat answers the task's size twice: once before the
        // bytes move and once after them.
        .stat(SOURCE, SIZE, 0)
        .stat(SOURCE, SIZE, 0);

    let id = engine.enqueue(FileTask::new(SOURCE, DESTINATION, SIZE));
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
        backend.written(DESTINATION).is_none(),
        "the destination was never written to: the part file was thrown away and the rename \
         never happened"
    );
}

/// A **resumed** task is not reported as verified.
///
/// The chunks that were transferred before the program stopped are not in
/// this run's hands, so the source's hash cannot be computed — and the
/// honest answer is **"not verified"**: a failure with a note, and not a
/// pass on a number.
#[test]
fn a_resumed_task_is_not_verified_when_its_bytes_cannot_be_hashed() {
    let settings = settings("full");
    let mut engine = Engine::new(&settings);
    engine.set_verifier(Box::new(LevelHook::from_settings(&settings)));
    let mut backend = FakeBackend::new().with_file(SOURCE, content(SIZE));
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));

    // A journal of a transfer that was killed after seven of its chunks.
    let mut task = JournalTask::new("t1", "web-1", "root@192.0.2.10:22")
        .with_paths(DESTINATION, SOURCE)
        .with_source(SIZE, 7, 4 * KB)
        .with_state(JournalState::Running)
        .with_direction(TransferDirection::ToLocal);
    for index in 0..7 {
        task.mark_done(index);
    }
    let mut journal = Journal::new();
    journal.push(task);

    let results = engine.restore(&journal, |_task| {
        Some(SourceFacts {
            size: SIZE,
            mtime: 7,
        })
    });
    let id = results
        .iter()
        .find_map(|result| match result {
            emuterra_transfer::RestoreResult::Resumed { id, .. } => Some(*id),
            _ => None,
        })
        .expect("the task was resumed");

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
    let note = engine
        .verification_note(id)
        .expect("the reason is reported");
    assert!(
        note.contains("resumed"),
        "the note says that the task was resumed and is not verified: {note}"
    );
}
