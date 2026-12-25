//! The resume: a **journal** put back into the **scheduler**.
//!
//! *"A resume after a kill re-sends the whole file"* was the defect, and the fix
//! is that a resumed task asks the backend **only for the chunks that are still
//! to do**.
//!
//! The **rule** is the journal's — which tasks are offered for a resume, which
//! source changes are refused and which chunks are pending is decided by
//! `Journal::restore` and by nothing else. What is tested here is the
//! **wiring**: the engine puts the journal's tasks into the queue with the
//! chunks that are done, and the scheduler then asks for the rest.
//!
//! Nothing here waits: the time is an argument, the clock is the fake's and
//! the backend is the fake's.

use std::time::{Duration, Instant};

use emuterra_session::Settings;
use emuterra_transfer::fake::{drive, FakeBackend, FakeClock};
use emuterra_transfer::{
    part_file_name, transfer_id, Engine, FileState, FileTask, Journal, JournalState, JournalTask,
    RestoreRefusal, RestoreResult, Side, SourceFacts, TransferDirection,
};

/// The size of one chunk, in bytes.
const CHUNK: u64 = 4096;
/// The number of chunks of the file.
const CHUNKS: u64 = 16;
/// The size of the file.
const SIZE: u64 = CHUNK * CHUNKS;
/// The number of chunks that were transferred before the program stopped.
const DONE: u64 = 7;

/// The origin of the fake clock.
fn at(millis: u64) -> Instant {
    Instant::now() + Duration::from_millis(millis)
}

/// The settings of a test.
///
/// The **atomic replace is off**, and the reason is that the resume's claim
/// is about the bytes: with the replace on, the engine writes to a part file
/// and renames it over the destination, and the part file of a killed run is
/// a file the fake would have to know about. With it off, the destination is
/// written directly and the bytes the killed run left there stay there.
fn settings() -> Settings {
    let mut settings = Settings::default();
    settings
        .set("transfer.max_files", "8")
        .expect("the key is in the schema");
    settings
        .set("transfer.adaptive.enabled", "false")
        .expect("the key is in the schema");
    settings
        .set("transfer.atomic_replace", "false")
        .expect("the key is in the schema");
    settings
        .set("transfer.max_memory_mb", "16")
        .expect("the key is in the schema");
    settings
}

/// The settings of the **part file**'s test.
///
/// The **atomic replace is on** — the bytes go to a part file and the part
/// file is renamed over the destination — and the part file's **name** is
/// what decides whether the resumed transfer finds the bytes the killed run
/// left. With the replace off there is no part file, and the claim this
/// file makes would be about nothing.
fn atomic_settings() -> Settings {
    let mut settings = Settings::default();
    settings
        .set("transfer.max_files", "8")
        .expect("the key is in the schema");
    settings
        .set("transfer.adaptive.enabled", "false")
        .expect("the key is in the schema");
    settings
        .set("transfer.atomic_replace", "true")
        .expect("the key is in the schema");
    settings
        .set("transfer.max_memory_mb", "16")
        .expect("the key is in the schema");
    settings
}

/// The bytes of a file of the given size — a pattern, so the content of the
/// file costs the test nothing.
fn content(size: u64) -> Vec<u8> {
    (0..size).map(|index| (index % 251) as u8).collect()
}

/// The journal of a transfer that was killed after seven of its sixteen
/// chunks.
fn journal() -> Journal {
    let mut task = JournalTask::new("t1", "web-1", "root@192.0.2.10:22")
        .with_paths("/local/a.bin", "/remote/a.bin")
        .with_source(SIZE, 7, CHUNK)
        .with_state(JournalState::Running)
        .with_direction(TransferDirection::ToLocal);
    for index in 0..DONE {
        task.mark_done(index);
    }
    let mut journal = Journal::new();
    journal.push(task);
    journal
}

/// The facts of the source, as they are now — the size and the modification
/// time, and both are the ones the journal recorded.
fn unchanged(_task: &JournalTask) -> Option<SourceFacts> {
    Some(SourceFacts {
        size: SIZE,
        mtime: 7,
    })
}

/// **The claim**: a resumed task asks the backend **only** for the chunks that
/// are still to do.
///
/// The file was cut into sixteen chunks and seven of them were transferred
/// before the program stopped. The journal says so, and the engine puts the
/// task back with those seven chunks **done** — so the nine that are left are
/// the nine the backend is asked for, and the seven that are done are never
/// asked for again.
///
/// The destination is the source **byte for byte**: the bytes the killed run
/// left there are still there, and the nine chunks that are written land
/// behind them.
#[test]
fn a_resumed_task_asks_only_for_the_pending_chunks() {
    let mut engine = Engine::new(&settings());
    let bytes = content(SIZE);
    // The part of the file that was already transferred is on the
    // destination, and the whole of it is on the source.
    let mut backend = FakeBackend::new()
        .with_file("/remote/a.bin", bytes.clone())
        .with_written("/local/a.bin", bytes[..(DONE * CHUNK) as usize].to_vec());
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));

    let results = engine.restore(&journal(), unchanged);

    // The task is in the engine again, and the journal's own answer says that
    // the chunks seven to fifteen are the work.
    let id = match &results[..] {
        [RestoreResult::Resumed { id, task, .. }] => {
            assert_eq!(
                task.pending,
                (DONE..CHUNKS).collect::<Vec<u64>>(),
                "the journal says the chunks that are left are the ones after the done ones"
            );
            assert_eq!(task.done_bytes, DONE * CHUNK, "the bytes that are done");
            *id
        }
        other => panic!("the task is resumed: {other:?}"),
    };

    drive(&mut engine, &mut backend, &mut clock);

    let asked: Vec<u64> = backend
        .reads
        .iter()
        .filter(|(task, _, _)| *task == id.0)
        .map(|(_, chunk, _)| *chunk)
        .collect();
    assert_eq!(
        asked,
        (DONE..CHUNKS).collect::<Vec<u64>>(),
        "the backend was asked for the pending chunks and for nothing else"
    );
    for chunk in 0..DONE {
        assert_eq!(
            backend.reads_of(id.0, chunk),
            0,
            "the chunk {chunk} was already transferred and is not asked for again"
        );
    }
    assert_eq!(
        backend.written("/local/a.bin"),
        Some(bytes.as_slice()),
        "the destination is the source, byte for byte: no chunk was lost and none was written twice"
    );
    assert!(
        matches!(
            engine.task(id).map(|task| task.state),
            Some(FileState::Done { .. })
        ),
        "the task is done: {:?}",
        engine.task(id).map(|task| task.state)
    );
}

/// A source that **changed** since the journal was written is not resumed.
///
/// The chunks that are done belong to the file as it was then, and a file
/// that is a byte longer is a different file: splicing the two together is
/// worse than starting again.
#[test]
fn a_changed_source_is_not_resumed() {
    let mut engine = Engine::new(&settings());

    let results = engine.restore(&journal(), |_task| {
        Some(SourceFacts {
            size: SIZE + 1,
            mtime: 7,
        })
    });

    match &results[..] {
        [RestoreResult::Refused {
            reason: RestoreRefusal::SizeChanged { was, now },
            ..
        }] => {
            assert_eq!(*was, SIZE, "the size the journal recorded");
            assert_eq!(*now, SIZE + 1, "the size the source has now");
        }
        other => panic!("the task is refused: {other:?}"),
    }
    assert!(
        engine.snapshot().is_empty(),
        "the engine holds no task: a refused transfer is not queued"
    );
}

/// A source that is **gone** is not resumed either.
#[test]
fn a_missing_source_is_not_resumed() {
    let mut engine = Engine::new(&settings());

    let results = engine.restore(&journal(), |_task| None);

    match &results[..] {
        [RestoreResult::Refused {
            reason: RestoreRefusal::Missing,
            ..
        }] => {}
        other => panic!("the task is refused: {other:?}"),
    }
    assert!(
        engine.snapshot().is_empty(),
        "the engine holds no task: a refused transfer is not queued"
    );
}

/// A **download** resumes from the other side.
///
/// The journal names the **local** and the **remote** path, and the direction
/// says which of them the bytes are read from. A download reads the local one
/// and writes the remote one — and a resume that got it wrong would move the
/// file the wrong way, so the direction is asked about here.
#[test]
fn a_download_resumes_from_the_local_path() {
    let mut engine = Engine::new(&settings());
    let bytes = content(SIZE);
    let mut backend = FakeBackend::new()
        .with_file("/local/a.bin", bytes.clone())
        .with_written("/remote/a.bin", bytes[..(DONE * CHUNK) as usize].to_vec());
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));

    let mut journal = journal();
    let task = journal.task_mut("t1").expect("the task is there");
    task.direction = TransferDirection::ToServer;
    task.local = "/local/a.bin".to_string();
    task.remote = "/remote/a.bin".to_string();

    let results = engine.restore(&journal, unchanged);
    let id = match &results[..] {
        [RestoreResult::Resumed { id, .. }] => *id,
        other => panic!("the task is resumed: {other:?}"),
    };

    drive(&mut engine, &mut backend, &mut clock);

    let asked: Vec<u64> = backend
        .reads
        .iter()
        .filter(|(task, _, _)| *task == id.0)
        .map(|(_, chunk, _)| *chunk)
        .collect();
    assert_eq!(
        asked,
        (DONE..CHUNKS).collect::<Vec<u64>>(),
        "the pending chunks and nothing else"
    );
    assert_eq!(
        backend.written("/remote/a.bin"),
        Some(bytes.as_slice()),
        "the remote destination is the source, byte for byte"
    );
    assert!(
        backend.written("/local/a.bin").is_none(),
        "the local file is the **source** of a download, and it is not written to"
    );
}

/// A task the **person** paused stays paused.
///
/// A transfer that was stopped on purpose before the program stopped is not
/// started again by a restart: the person stopped it, and only the person
/// starts it again.
#[test]
fn a_paused_task_stays_paused_after_a_restore() {
    let mut engine = Engine::new(&settings());
    let mut journal = journal();
    journal.task_mut("t1").expect("the task is there").state = JournalState::Paused;

    let results = engine.restore(&journal, unchanged);

    let id = match &results[..] {
        [RestoreResult::Resumed { id, .. }] => *id,
        other => panic!("the task is resumed: {other:?}"),
    };
    match engine.task(id).map(|task| task.state) {
        Some(FileState::Paused { reason, .. }) => assert!(
            reason.contains("paused"),
            "the reason says that the task is paused: {reason}"
        ),
        other => panic!("the task is paused: {other:?}"),
    }
    assert!(
        engine.is_idle(),
        "a paused task is idle: a driver that waited for it would wait for ever"
    );
}

/// The part file's name carries the **journal's task id**.
///
/// The part file belongs to the **transfer** and not to the **run**: a
/// resumed task writes into the part file the killed run left, and the
/// chunks that were already transferred are still in it. A part file named
/// after the engine's own number — which is new in every run — would leave
/// the resumed transfer writing into an empty file, and the destination
/// would be replaced with a file of holes.
///
/// The journal's id here is **not** the destination, so the test says which
/// of the two the name carries.
#[test]
fn the_part_file_carries_the_journals_task_id() {
    let mut engine = Engine::new(&atomic_settings());
    let mut journal = journal();
    journal.task_mut("t1").expect("the task is there").id = "task-7".to_string();

    let results = engine.restore(&journal, unchanged);
    let id = match &results[..] {
        [RestoreResult::Resumed { id, .. }] => *id,
        other => panic!("the task is resumed: {other:?}"),
    };

    // The task starts on the next tick, and the part file's name is decided
    // then.
    engine.handle(emuterra_transfer::Event::Tick, at(0));

    let write_path = engine.write_path(id).expect("the task is in the engine");
    assert_eq!(
        write_path,
        part_file_name("/local/a.bin", "task-7"),
        "the part file's name carries the journal's task id: {write_path}"
    );
    assert!(
        !write_path.ends_with(&format!(".emuterra-part-{}", id.0)),
        "the part file is not named after the engine's own number: {write_path}"
    );
}

/// The atomic replace is **on**, the journal holds **two** tasks, and each
/// destination is compared **byte for byte** with its source.
///
/// The part files are the ones the killed run left: the first seven chunks of
/// each file are in them, and the part files are named after the **journal's
/// task id** — the way the runner writes it, which is the destination's path.
/// A resumed task that wrote into a part file of its own would start from an
/// empty file, and the destination would be replaced with a file of holes:
/// seven chunks of zeros in front of the nine that were transferred.
#[test]
fn a_resumed_transfer_replaces_the_destination_with_the_source_bytes() {
    let mut engine = Engine::new(&atomic_settings());
    let mut backend = FakeBackend::new();
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));

    let mut journal = Journal::new();
    let mut sources: Vec<(String, String, Vec<u8>)> = Vec::new();
    for name in ["a.bin", "b.bin"] {
        let local = format!("/local/{name}");
        let remote = format!("/remote/{name}");
        let bytes = content(SIZE);
        let mut task = JournalTask::new(local.clone(), "web-1", "root@192.0.2.10:22")
            .with_paths(local.clone(), remote.clone())
            .with_source(SIZE, 7, CHUNK)
            .with_state(JournalState::Running)
            .with_direction(TransferDirection::ToLocal);
        for index in 0..DONE {
            task.mark_done(index);
        }
        journal.push(task);
        // The part file the killed run left: the bytes that were already
        // transferred are in it, and the part file's name carries the
        // journal's task id.
        let part = part_file_name(&local, &local);
        backend = backend
            .with_file(remote.clone(), bytes.clone())
            .with_written(part, bytes[..(DONE * CHUNK) as usize].to_vec());
        sources.push((remote, local, bytes));
    }

    let results = engine.restore(&journal, unchanged);
    assert_eq!(
        results.len(),
        2,
        "both of the journal's tasks are offered for the resume: {results:?}"
    );

    drive(&mut engine, &mut backend, &mut clock);

    for (remote, local, bytes) in &sources {
        let landed = backend
            .written(local)
            .map(<[u8]>::to_vec)
            .unwrap_or_default();
        assert_eq!(
            landed.len(),
            bytes.len(),
            "the destination {local} is the size of the source {remote}"
        );
        assert!(
            landed == *bytes,
            "the destination {local} is the source {remote}, byte for byte: the seven chunks the \
             killed run transferred are still there"
        );
        assert!(
            backend.written(&part_file_name(local, local)).is_none(),
            "the part file is renamed over the destination and is not there any more"
        );
    }
    for view in engine.snapshot() {
        assert!(
            matches!(view.state, FileState::Done { .. }),
            "the task is done: {:?}",
            view.state
        );
    }
}

// ---------------------------------------------------------------------------
// The part file's real size: the journal is a record, the file is the truth
// ---------------------------------------------------------------------------

/// The journal of a transfer that was killed after seven of its sixteen
/// chunks, with the **id the runner writes**: the destination and the source.
fn journal_with_the_runners_id() -> Journal {
    let mut task = JournalTask::new(
        transfer_id("/local/a.bin", "/remote/a.bin"),
        "web-1",
        "root@192.0.2.10:22",
    )
    .with_paths("/local/a.bin", "/remote/a.bin")
    .with_source(SIZE, 7, CHUNK)
    .with_state(JournalState::Running)
    .with_direction(TransferDirection::ToLocal);
    for index in 0..DONE {
        task.mark_done(index);
    }
    let mut journal = Journal::new();
    journal.push(task);
    journal
}

/// A resume whose part file is **not there** asks for every chunk.
///
/// The journal says seven of sixteen chunks are done, and the part file is
/// gone — deleted by hand, or never created because the program was killed
/// before it wrote anything.
///
/// The resume must not believe the journal: the chunks are not in the file,
/// and the file is the truth. The old code believed the journal, wrote the
/// nine chunks that were left at their offsets into a file that was not
/// there, and the file was **extended with zeros**: the destination's size
/// was exactly the source's size, so the shipped `length` verification
/// **passed** it, and the destination was replaced with a file of holes.
///
/// The claim is made on the **bytes**, not on the size: the default `length`
/// verification is not the thing that decides it.
#[test]
fn a_resume_whose_part_file_is_absent_asks_for_every_chunk() {
    let mut engine = Engine::new(&atomic_settings());
    let bytes = content(SIZE);
    let mut backend = FakeBackend::new().with_file("/remote/a.bin", bytes.clone());
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));

    let results = engine.restore(&journal_with_the_runners_id(), unchanged);
    let id = match &results[..] {
        [RestoreResult::Resumed { id, .. }] => *id,
        other => panic!("the task is resumed: {other:?}"),
    };

    drive(&mut engine, &mut backend, &mut clock);

    let asked: Vec<u64> = backend
        .reads
        .iter()
        .filter(|(task, _, _)| *task == id.0)
        .map(|(_, chunk, _)| *chunk)
        .collect();
    assert_eq!(
        asked,
        (0..CHUNKS).collect::<Vec<u64>>(),
        "every chunk was asked for: the part file was not there, so none of the journal's done \
         chunks were really done"
    );
    let landed = backend
        .written("/local/a.bin")
        .map(<[u8]>::to_vec)
        .unwrap_or_default();
    assert_eq!(
        landed, bytes,
        "the destination is the source, byte for byte: there is not one hole in it"
    );
    assert!(
        matches!(
            engine.task(id).map(|task| task.state),
            Some(FileState::Done { .. })
        ),
        "the task is done: {:?}",
        engine.task(id).map(|task| task.state)
    );
}

/// A resume whose part file is **short** asks for the chunks that are not
/// there.
///
/// The journal says seven of sixteen chunks are done and the part file holds
/// **two** of them: the journal was written with `fsync` and the part file
/// was not, so the bytes of five chunks were lost with the page cache.
///
/// The five chunks that are not in the file are asked for again, and the two
/// that are in it are left alone — they are the bytes the killed run
/// transferred, and they are wanted.
#[test]
fn a_resume_whose_part_file_is_short_asks_for_the_missing_chunks() {
    let mut engine = Engine::new(&atomic_settings());
    let bytes = content(SIZE);
    let part = part_file_name(
        "/local/a.bin",
        &transfer_id("/local/a.bin", "/remote/a.bin"),
    );
    let mut backend = FakeBackend::new()
        .with_file("/remote/a.bin", bytes.clone())
        .with_written(part, bytes[..(2 * CHUNK) as usize].to_vec());
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));

    let results = engine.restore(&journal_with_the_runners_id(), unchanged);
    let id = match &results[..] {
        [RestoreResult::Resumed { id, .. }] => *id,
        other => panic!("the task is resumed: {other:?}"),
    };

    drive(&mut engine, &mut backend, &mut clock);

    let asked: Vec<u64> = backend
        .reads
        .iter()
        .filter(|(task, _, _)| *task == id.0)
        .map(|(_, chunk, _)| *chunk)
        .collect();
    assert_eq!(
        asked,
        (2..CHUNKS).collect::<Vec<u64>>(),
        "the chunks that are not in the part file were asked for, and the two that are in it \
         were not"
    );
    let landed = backend
        .written("/local/a.bin")
        .map(<[u8]>::to_vec)
        .unwrap_or_default();
    assert_eq!(
        landed, bytes,
        "the destination is the source, byte for byte: the two chunks that were in the part file \
         are still there and the other fourteen are the source's"
    );
}

/// A part file that is **whole** keeps the chunks that are really in it.
///
/// The control of the two tests above: the part file holds all seven chunks
/// the journal says are done, and the resume asks for the nine that are left
/// and for nothing else.
#[test]
fn a_resume_whose_part_file_is_whole_asks_only_for_the_pending_chunks() {
    let mut engine = Engine::new(&atomic_settings());
    let bytes = content(SIZE);
    let part = part_file_name(
        "/local/a.bin",
        &transfer_id("/local/a.bin", "/remote/a.bin"),
    );
    let mut backend = FakeBackend::new()
        .with_file("/remote/a.bin", bytes.clone())
        .with_written(part, bytes[..(DONE * CHUNK) as usize].to_vec());
    let mut clock = FakeClock::new(at(0), Duration::from_millis(1));

    let results = engine.restore(&journal_with_the_runners_id(), unchanged);
    let id = match &results[..] {
        [RestoreResult::Resumed { id, .. }] => *id,
        other => panic!("the task is resumed: {other:?}"),
    };

    drive(&mut engine, &mut backend, &mut clock);

    let asked: Vec<u64> = backend
        .reads
        .iter()
        .filter(|(task, _, _)| *task == id.0)
        .map(|(_, chunk, _)| *chunk)
        .collect();
    assert_eq!(
        asked,
        (DONE..CHUNKS).collect::<Vec<u64>>(),
        "the seven chunks that are really in the part file were not asked for again"
    );
    let landed = backend
        .written("/local/a.bin")
        .map(<[u8]>::to_vec)
        .unwrap_or_default();
    assert_eq!(
        landed, bytes,
        "the destination is the source, byte for byte"
    );
}

// ---------------------------------------------------------------------------
// The identity of a transfer: unique in the journal, stable across the runs
// ---------------------------------------------------------------------------

/// Two transfers with the **same destination** have two part files.
///
/// The shell reaches it: `emt put a/x.txt b/x.txt host:/dest/` maps
/// both locals to the remote `/dest/x.txt`, because the remote name is the
/// local's `file_name()`. The two transfers are two transfers, and they must
/// not share one part file: the second one's first write would truncate the
/// file the first one is writing into, and the bytes would interleave.
///
/// The identity is the destination **and the source**, and the source is the
/// one fact about the two that does not change between the run that was
/// killed and the run that resumes it.
#[test]
fn two_transfers_with_the_same_destination_have_two_part_files() {
    let mut engine = Engine::new(&atomic_settings());

    let first = engine.enqueue(
        FileTask::new("/remote/a.bin", "/local/x.bin", SIZE).with_sides(Side::Remote, Side::Local),
    );
    let second = engine.enqueue(
        FileTask::new("/remote/b.bin", "/local/x.bin", SIZE).with_sides(Side::Remote, Side::Local),
    );

    engine.handle(emuterra_transfer::Event::Tick, at(0));

    let first_path = engine.write_path(first).expect("the task is in the engine");
    let second_path = engine
        .write_path(second)
        .expect("the task is in the engine");
    assert_ne!(
        first_path, second_path,
        "two transfers with the same destination have two part files: {first_path} and \
         {second_path}"
    );
}

/// A resume gives each task with the same destination **its own paths**.
///
/// The journal holds two tasks with the same destination and different
/// sources, and the ids are the ones the runner writes. The resume has to
/// give each of them its own part file — a journal whose id is the
/// destination alone would have two tasks with one id, and the journal's own
/// lookup (`Journal::task`) answers the **first** match, so the second task
/// would be given the first task's paths.
#[test]
fn a_resume_gives_each_task_with_the_same_destination_its_own_paths() {
    let mut engine = Engine::new(&atomic_settings());
    let mut journal = Journal::new();
    for (source, destination) in [
        ("/remote/a.bin", "/local/x.bin"),
        ("/remote/b.bin", "/local/x.bin"),
    ] {
        let mut task = JournalTask::new(
            transfer_id(destination, source),
            "web-1",
            "root@192.0.2.10:22",
        )
        .with_paths(destination, source)
        .with_source(SIZE, 7, CHUNK)
        .with_state(JournalState::Running)
        .with_direction(TransferDirection::ToLocal);
        for index in 0..DONE {
            task.mark_done(index);
        }
        journal.push(task);
    }

    // The journal's own lookup answers the **right** task for each id.
    let ids: Vec<String> = journal.tasks().iter().map(|task| task.id.clone()).collect();
    assert_ne!(
        ids[0], ids[1],
        "two tasks with the same destination have two ids: {ids:?}"
    );
    assert_eq!(
        journal.task(&ids[1]).map(|task| task.remote.clone()),
        Some("/remote/b.bin".to_string()),
        "the journal's lookup answers the second task and not the first"
    );

    let results = engine.restore(&journal, unchanged);
    assert_eq!(
        results.len(),
        2,
        "both of the tasks are resumed: {results:?}"
    );

    engine.handle(emuterra_transfer::Event::Tick, at(0));

    let paths: Vec<String> = results
        .iter()
        .filter_map(|result| match result {
            RestoreResult::Resumed { id, .. } => engine.write_path(*id),
            RestoreResult::Refused { .. } => None,
        })
        .collect();
    assert_eq!(paths.len(), 2, "both of the tasks have a path: {paths:?}");
    assert_ne!(
        paths[0], paths[1],
        "the two tasks have two part files: {paths:?}"
    );
}
