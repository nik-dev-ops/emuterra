//! The journal: the record a killed transfer leaves behind, and the resume that
//! reads it.
//!
//! The claims here are one test each:
//! `resume_after_a_kill_skips_exactly_the_done_chunks`,
//! `a_corrupt_journal_is_set_aside_not_deleted`, `a_changed_source_is_not_resumed`,
//! `the_journal_is_written_at_most_once_per_interval`,
//! `the_journal_holds_no_secret`, `the_journal_path_setting_is_honoured` and
//! `the_direction_s_names_are_the_format_s_own_and_say_where_the_bytes_end`.
//!
//! Every test writes into a `tempfile` directory: no test of this file
//! touches a file of the machine it runs on.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use emuterra_session::{Paths, Settings};
use emuterra_transfer::journal::{
    load, set_aside_path, Journal, JournalError, JournalSettings, JournalSink, JournalState,
    JournalTask, SourceFacts, TransferDirection, JOURNAL_VERSION,
};

/// The chunk size the tests cut their files with.
const CHUNK: u64 = 64;

/// The moment the tests pretend the source was changed.
const MTIME: i64 = 1_792_577_700;

/// A source file of `size` bytes, with a byte in every position.
fn source(size: usize) -> Vec<u8> {
    (0..size).map(|i| (i % 251) as u8).collect()
}

/// A journal task for `bytes` on `web-1`, with nothing done.
fn task_for(bytes: &[u8], id: &str) -> JournalTask {
    JournalTask::new(id, "web-1", "root@192.0.2.10:22")
        .with_paths("/tmp/source.bin", "/srv/destination.bin")
        .with_source(bytes.len() as u64, MTIME, CHUNK)
        .with_state(JournalState::Running)
}

/// The facts of a source that has not changed.
fn facts(size: usize) -> Option<SourceFacts> {
    Some(SourceFacts {
        size: size as u64,
        mtime: MTIME,
    })
}

/// A transfer that was **killed** after seven of sixteen chunks.
///
/// The chunks are copied by hand here for the same reason: the copy is the
/// part of the engine, and the journal is what these tests are about.
fn killed_after_seven_chunks(dir: &Path, bytes: &[u8]) -> (PathBuf, Journal) {
    let mut journal = Journal::new();
    let mut task = task_for(bytes, "t1");
    let mut done = 0usize;
    for index in 0..7u64 {
        let offset = (index * CHUNK) as usize;
        let len = CHUNK as usize;
        done += len;
        task.mark_done(index);
        assert!(offset + len <= bytes.len());
    }
    assert_eq!(done, 7 * CHUNK as usize);
    journal.push(task);

    let path = dir.join("transfers.json");
    let mut sink = JournalSink::new(&path, Duration::from_millis(1000));
    let now = Instant::now();
    assert!(
        sink.write(&journal, now).expect("the journal writes"),
        "the first write is never refused: the interval is measured from the \
         last write, and there was none"
    );
    (path, journal)
}

/// The chunks a resume asks for, in order.
fn pending(plan: &emuterra_transfer::RestorePlan, id: &str) -> Vec<u64> {
    plan.resumed()
        .into_iter()
        .find(|task| task.id == id)
        .expect("the task is resumed")
        .pending
        .clone()
}

/// A killed transfer resumes **at the chunk**, and the file is byte for byte
/// the one that went in.
#[test]
fn resume_after_a_kill_skips_exactly_the_done_chunks() {
    let bytes = source(16 * CHUNK as usize);
    let dir = tempfile::tempdir().expect("a temporary directory");
    let (path, _journal) = killed_after_seven_chunks(dir.path(), &bytes);

    // The program starts again and reads the journal off the disk.
    let loaded = load(&path, UNIX_EPOCH).expect("the journal reads");
    assert_eq!(loaded.v, JOURNAL_VERSION);
    assert_eq!(loaded.tasks().len(), 1);

    // The source has not changed, so the task is resumed.
    let plan = loaded.restore(|_task| facts(bytes.len()));
    let asked = pending(&plan, "t1");
    assert_eq!(
        asked,
        (7u64..16).collect::<Vec<u64>>(),
        "the resume asks for exactly the chunks that were not done — the eight \
         that were, and only those, are skipped"
    );

    // The transfer finishes: the chunks that were asked for are copied.
    let mut destination = vec![0u8; bytes.len()];
    for index in 0..7u64 {
        let offset = (index * CHUNK) as usize;
        destination[offset..offset + CHUNK as usize]
            .copy_from_slice(&bytes[offset..offset + CHUNK as usize]);
    }
    for index in asked {
        let offset = (index * CHUNK) as usize;
        let end = (offset + CHUNK as usize).min(bytes.len());
        destination[offset..end].copy_from_slice(&bytes[offset..end]);
    }
    assert_eq!(
        destination, bytes,
        "the file that comes out is byte for byte the file that went in"
    );
}

/// A journal that does not parse is **set aside**, never deleted.
///
/// The file is the only record of what the machine was doing, and a person
/// may want to look at it; and the program must be able to start again, so
/// the bad file is renamed out of the way and the error names both paths.
#[test]
fn a_corrupt_journal_is_set_aside_not_deleted() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("transfers.json");
    let garbage = b"{ this is not a journal";
    std::fs::write(&path, garbage).expect("the bad file is written");

    let when = UNIX_EPOCH + Duration::from_secs(1_792_577_700);
    match load(&path, when) {
        Err(JournalError::Corrupt {
            path: reported,
            set_aside,
            detail,
        }) => {
            assert_eq!(
                reported, path,
                "the error names the file that did not parse"
            );
            assert_eq!(
                set_aside,
                set_aside_path(&path, when),
                "the file is renamed with the stamp of the moment"
            );
            assert!(
                set_aside
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("transfers.json.bad-"),
                "the name carries the '.bad-' marker: {}",
                set_aside.display()
            );
            assert!(!detail.is_empty(), "the error says what the parser said");
        }
        other => panic!("a file that does not parse must be reported: {other:?}"),
    }

    assert!(
        !path.exists(),
        "the file is not where it was: it was renamed, not left to be read again"
    );
    let set_aside = dir.path().join("transfers.json.bad-20261021-101500");
    assert!(
        set_aside.exists(),
        "the file that did not parse is still on disk, under its new name: {}",
        set_aside.display()
    );
    assert_eq!(
        std::fs::read(&set_aside).expect("the set-aside file reads"),
        garbage,
        "the set-aside file holds the bytes that did not parse — nothing was \
         rewritten and nothing was lost"
    );
}

/// A source that **changed** is not resumed.
///
/// The chunks that are done belong to the file as it was. Splicing the old
/// chunks onto the new file would produce a file that is neither.
#[test]
fn a_changed_source_is_not_resumed() {
    let bytes = source(16 * CHUNK as usize);
    let dir = tempfile::tempdir().expect("a temporary directory");
    let (path, _journal) = killed_after_seven_chunks(dir.path(), &bytes);
    let loaded = load(&path, UNIX_EPOCH).expect("the journal reads");

    // The size changed.
    let plan = loaded.restore(|_| {
        Some(SourceFacts {
            size: 999,
            mtime: MTIME,
        })
    });
    assert!(
        plan.resumed().is_empty(),
        "a source whose size changed is not resumed: {:?}",
        plan.refused()
    );
    match &plan.refused()[0].1 {
        emuterra_transfer::RestoreRefusal::SizeChanged { was, now } => {
            assert_eq!(*was, bytes.len() as u64);
            assert_eq!(*now, 999);
        }
        other => panic!("the reason must name the size: {other:?}"),
    }

    // The modification time changed.
    let plan = loaded.restore(|_| {
        Some(SourceFacts {
            size: bytes.len() as u64,
            mtime: MTIME + 1,
        })
    });
    match &plan.refused()[0].1 {
        emuterra_transfer::RestoreRefusal::MtimeChanged { was, now } => {
            assert_eq!(*was, MTIME);
            assert_eq!(*now, MTIME + 1);
        }
        other => panic!("the reason must name the modification time: {other:?}"),
    }

    // The source is gone.
    let plan = loaded.restore(|_| None);
    match &plan.refused()[0].1 {
        emuterra_transfer::RestoreRefusal::Missing => {}
        other => panic!("the reason must name the missing source: {other:?}"),
    }
}

/// The journal is written **at most once per interval**.
///
/// A transfer that writes the journal on every chunk would spend more time
/// writing the journal than transferring; and the interval is measured from
/// the **last write**, not from the last call, so a refused call does not
/// push the next write away.
#[test]
fn the_journal_is_written_at_most_once_per_interval() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("transfers.json");
    let mut sink = JournalSink::new(&path, Duration::from_millis(1000));
    let mut journal = Journal::new();
    journal.push(task_for(&source(16), "t1"));

    let start = Instant::now();
    assert!(
        sink.write(&journal, start).expect("the first write"),
        "the first write is never refused"
    );
    assert_eq!(sink.writes(), 1);

    assert!(
        !sink
            .write(&journal, start + Duration::from_millis(500))
            .expect("the refused write is not a fault"),
        "half an interval later the journal is not written again"
    );
    assert!(
        !sink
            .write(&journal, start + Duration::from_millis(999))
            .expect("the refused write is not a fault"),
        "the interval is not shortened by a refused call"
    );
    assert_eq!(sink.writes(), 1, "the refused calls wrote nothing");

    assert!(
        sink.write(&journal, start + Duration::from_millis(1000))
            .expect("the write after the interval"),
        "the interval has passed, so the journal is written"
    );
    assert_eq!(sink.writes(), 2);

    // The file holds the journal, and **no temporary file is left behind** —
    // the write is atomic, and a temporary file that survived would be a file
    // nobody can explain.
    let written = std::fs::read(&path).expect("the journal is on disk");
    let back = Journal::from_bytes(&written).expect("the journal reads back");
    assert_eq!(back, journal);
    let leftovers: Vec<String> = std::fs::read_dir(dir.path())
        .expect("the directory reads")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| name != "transfers.json")
        .collect();
    assert!(
        leftovers.is_empty(),
        "the atomic write leaves no temporary file behind: {leftovers:?}"
    );
}

/// The journal holds **no secret**.
///
/// It names the host by its alias and by its resolved `user@host:port` — a
/// **store key**, which the program shows on the screen in other places — and
/// never a value. The marker is the one the repository's own tests use.
#[test]
fn the_journal_holds_no_secret() {
    const MARKER: &str = "MARKER-SECRET-123";

    // A host whose store holds a password.
    struct Host {
        alias: String,
        target: String,
        password: String,
    }
    let host = Host {
        alias: "web-1".to_string(),
        target: "root@192.0.2.10:22".to_string(),
        password: MARKER.to_string(),
    };

    // The journal is built from the host's **name** and its **key** — the
    // password is not one of the things it is given.
    let mut journal = Journal::new();
    journal.push(
        JournalTask::new("t1", host.alias.clone(), host.target.clone())
            .with_paths("/tmp/source.bin", "/srv/destination.bin")
            .with_source(1024, MTIME, CHUNK)
            .with_state(JournalState::Running),
    );

    let bytes = journal.to_bytes().expect("the journal writes");
    let text = String::from_utf8(bytes.clone()).expect("the journal is text");
    assert!(
        !text.contains(&host.password),
        "the password the store holds must not be in the journal's bytes"
    );
    assert!(
        !text.to_lowercase().contains("password"),
        "the journal has no field a password could go into: {text}"
    );

    // The keys of the document are exactly the ones the task has — a field
    // added later that carried a value would fail this.
    let value: serde_json::Value = serde_json::from_slice(&bytes).expect("the journal is json");
    let task = value
        .get("tasks")
        .and_then(|tasks| tasks.get(0))
        .expect("the task is in the document");
    let mut keys: Vec<&str> = task
        .as_object()
        .expect("the task is an object")
        .keys()
        .map(|k| k.as_str())
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec![
            "alias",
            "chunk_size",
            // **The direction** — which of the two paths the bytes are read
            // from. It is two words and it carries no secret: the value is a
            // name, not a password, and the assertion above says the whole
            // document holds neither the marker nor the word "password".
            "direction",
            "done",
            "id",
            "local",
            "mtime",
            // **The phase and its rate**: which part of the job is running —
            // moving the bytes or verifying them — how far that part is, and
            // its speed, so a second reader (`transfer ls`) shows an honest
            // rate during verification. Numbers and a phase name only: no
            // secret can travel in them.
            "phase",
            "phase_done",
            "phase_total",
            "remote",
            "size",
            "speed_bps",
            "state",
            "target",
        ],
        "the task holds exactly these fields — a new one has to be argued for"
    );
}

/// The journal's **path** is the one the setting names.
///
/// `transfer.journal_path` is empty by default, and then the journal is
/// `<cache>/transfers.json`.
#[test]
fn the_journal_path_setting_is_honoured() {
    let paths = Paths {
        config: PathBuf::from("/tmp/emuterra-config"),
        data: PathBuf::from("/tmp/emuterra-data"),
        cache: PathBuf::from("/tmp/emuterra-cache"),
        portable_base: None,
    };

    // The default: the cache directory.
    let settings = Settings::default();
    assert_eq!(
        paths.transfers_journal(&settings),
        PathBuf::from("/tmp/emuterra-cache/transfers.json"),
        "an empty setting means the cache directory's own file"
    );

    // A named file.
    let mut changed = Settings::default();
    changed
        .set("transfer.journal_path", "/tmp/emuterra-cache/other.json")
        .expect("the key is in the schema");
    assert_eq!(
        paths.transfers_journal(&changed),
        PathBuf::from("/tmp/emuterra-cache/other.json"),
        "the setting names the file"
    );
}

/// The interval comes from the schema, and a journal that is not there is an
/// **empty** journal — not a fault.
#[test]
fn the_interval_is_read_from_the_schema_and_a_missing_journal_is_empty() {
    let settings = Settings::default();
    assert_eq!(
        JournalSettings::from_settings(&settings).interval,
        Duration::from_millis(1000),
        "the schema's own default is 1000 ms"
    );

    let mut changed = Settings::default();
    changed
        .set("transfer.journal_interval_ms", "250")
        .expect("the key is in the schema");
    assert_eq!(
        JournalSettings::from_settings(&changed).interval,
        Duration::from_millis(250),
        "the reader follows the settings"
    );

    let dir = tempfile::tempdir().expect("a temporary directory");
    let journal = load(&dir.path().join("nothing-here.json"), UNIX_EPOCH)
        .expect("a journal that is not there is not a fault");
    assert!(
        journal.tasks().is_empty(),
        "a program that has never transferred anything has no tasks"
    );
}

/// The direction's **words** say what happened (journal version 2): a file that
/// went to the server is `"upload"`, one that came back is `"download"`.
/// Version 1 wrote them crossed, and a version 1 file is read with the words
/// swapped, so a resume still moves the file the right way.
#[test]
fn the_direction_s_words_say_what_happened_and_version_1_is_read_swapped() {
    assert_eq!(
        serde_json::to_string(&TransferDirection::ToServer).expect("a direction serialises"),
        "\"upload\"",
        "the bytes are read here and written on the server: an upload"
    );
    assert_eq!(
        serde_json::to_string(&TransferDirection::ToLocal).expect("a direction serialises"),
        "\"download\"",
        "the bytes are read on the server and written here: a download"
    );
    assert_eq!(
        TransferDirection::default(),
        TransferDirection::ToLocal,
        "a task with no direction reads as the server-to-here shape"
    );
    let mut journal = Journal::new();
    journal.push(
        JournalTask::new("a", "web-1", "user@web-1:22").with_direction(TransferDirection::ToServer),
    );
    let text = String::from_utf8(journal.to_bytes().expect("writes")).unwrap();
    assert!(text.contains("\"v\": 2") && text.contains("\"direction\": \"upload\""));

    // A version 1 file: `"download"` meant to-server, `"upload"` meant to-local.
    let v1 = text
        .replace("\"v\": 2", "\"v\": 1")
        .replace("\"upload\"", "\"download\"");
    let read = Journal::from_bytes(v1.as_bytes()).expect("version 1 is read");
    assert_eq!(read.tasks()[0].direction, TransferDirection::ToServer);
    assert_eq!(read.v, 2, "and it is a version 2 journal from then on");
}

/// The journal's **version** is in the file, and a file of another version is
/// left where it is.
///
/// A file of another version parses: it is not a corrupt file, and renaming it
/// away would throw away a file a newer program could read.
#[test]
fn another_version_is_left_where_it_is() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("transfers.json");
    let bytes = br#"{"v":99,"tasks":[]}"#;
    std::fs::write(&path, bytes).expect("the file is written");

    match load(&path, UNIX_EPOCH) {
        Err(JournalError::UnsupportedVersion { found, expected }) => {
            assert_eq!(found, 99);
            assert_eq!(expected, JOURNAL_VERSION);
        }
        other => panic!("another version must be reported as such: {other:?}"),
    }
    assert!(
        path.exists(),
        "the file is left where it is: it parses, and a newer program may read it"
    );
}

/// A journal of a **newer** version is ignored and kept: the writer refuses to
/// replace it, once, and the bytes stay.
#[test]
fn a_newer_journal_is_never_overwritten() {
    use emuterra_transfer::journal::{Journal, JournalSink};
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("transfers.json");
    let bytes = br#"{"v":3,"tasks":[],"from_the_future":true}"#;
    std::fs::write(&path, bytes).expect("the file is written");

    assert!(matches!(
        load(&path, UNIX_EPOCH),
        Err(JournalError::UnsupportedVersion { found: 3, .. })
    ));
    let mut sink = JournalSink::new(path.clone(), std::time::Duration::ZERO);
    let now = std::time::Instant::now();
    assert!(matches!(
        sink.flush(&Journal::new(), now),
        Err(JournalError::UnsupportedVersion { found: 3, .. })
    ));
    // The later writes are quiet: one note, not one per flush.
    assert!(!sink.flush(&Journal::new(), now).expect("quiet"));
    assert_eq!(std::fs::read(&path).expect("kept"), bytes);
}

// ---------------------------------------------------------------------------
// The journal **transaction**
// ---------------------------------------------------------------------------

/// One writer's tasks: `count` of them, all named after the writer.
///
/// The **targets differ per writer on purpose**: while the merge still
/// drops a whole target, a test of the *transaction* must not also be a
/// test of the *ownership rule*, and two writers over one target would say
/// so in the same red.
fn writer_tasks(writer: &str, count: usize) -> Journal {
    let mut journal = Journal::new();
    for index in 0..count {
        journal.push(
            JournalTask::new(
                format!("{writer}-{index}"),
                writer,
                format!("{writer}@192.0.2.10:22"),
            )
            .with_paths(
                format!("/fixture/{writer}/{index}.local"),
                format!("/fixture/{writer}/{index}.remote"),
            )
            .with_state(JournalState::Running),
        );
    }
    journal
}

#[test]
fn removing_a_journal_task_requires_its_target_and_preserves_other_tasks() {
    let mut journal = Journal::new();
    let removed = task_for(b"selected", "selected-id");
    let retained = JournalTask::new("same-id", "other", "other@192.0.2.10:22")
        .with_state(JournalState::Paused);
    journal.push(removed.clone());
    journal.push(retained.clone());

    assert!(journal
        .remove_task("selected-id", "wrong@192.0.2.10:22")
        .is_none());
    assert_eq!(journal.tasks().len(), 2);
    assert_eq!(
        journal.remove_task("selected-id", &removed.target),
        Some(removed)
    );
    assert_eq!(journal.tasks(), &[retained]);
}

/// A transaction reads, merges and replaces **under one lock**: two threads
/// of one program, released by one barrier onto one journal file, lose
/// nothing.
#[test]
fn a_transaction_holds_the_whole_read_merge_write() {
    const ROUNDS: usize = 32;
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("transfers.json");
    let start = std::sync::Arc::new(std::sync::Barrier::new(2));

    let writers: Vec<_> = ["left", "right"]
        .into_iter()
        .map(|writer| {
            let path = path.clone();
            let start = std::sync::Arc::clone(&start);
            let writer = writer.to_string();
            std::thread::spawn(move || {
                let mut sink = JournalSink::new(path, Duration::ZERO);
                let mut mine;
                for round in 1..=ROUNDS {
                    mine = writer_tasks(&writer, round);
                    // Both threads enter the transaction together.
                    start.wait();
                    let found = mine.clone();
                    sink.transact(Instant::now(), true, |disk| {
                        Some(emuterra_transfer::journal::merge_journal(&disk, &found))
                    })
                    .expect("the transaction writes");
                }
            })
        })
        .collect();
    for writer in writers {
        writer.join().expect("the writer finished");
    }

    let found = load(&path, UNIX_EPOCH).expect("the journal reads");
    // The whole answer of both writers survived — **both** writers' last
    // snapshot, task for task, and not the merged half of whoever wrote
    // second.
    for writer in ["left", "right"] {
        for index in 0..ROUNDS {
            let id = format!("{writer}-{index}");
            assert!(
                found.task(&id).is_some(),
                "the transaction of {writer} round {index} is in the file: {} tasks of {}",
                found.tasks().len(),
                2 * ROUNDS
            );
        }
    }
    assert_eq!(
        found.tasks().len(),
        2 * ROUNDS,
        "two writers are one file and not two wishes"
    );
}

/// The throttle is checked **before** the read: a transaction the interval
/// refuses never touches the file at all — no bytes read, no merge decided,
/// nothing written (F1, the throttle's half).
#[test]
fn a_refused_transaction_reads_nothing() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("transfers.json");
    let other = writer_tasks("other", 3);
    std::fs::write(&path, other.to_bytes().expect("bytes")).expect("the file");

    let mut sink = JournalSink::new(path.clone(), Duration::from_secs(60));
    // The first write marks the interval; the second is inside it.
    let now = Instant::now();
    sink.transact(now, true, |_| Some(writer_tasks("mine", 1)))
        .expect("the first transaction writes");
    let before = std::fs::read(&path).expect("the journal reads");
    let mut decided = false;
    sink.transact(Instant::now(), false, |disk| {
        decided = true;
        Some(disk)
    })
    .expect("the refused transaction is not a fault");
    assert!(
        !decided,
        "the interval refused the write **before** the read"
    );
    assert_eq!(
        std::fs::read(&path).expect("untouched"),
        before,
        "and the file is as it was"
    );
    assert_eq!(sink.writes(), 1, "one write, not one read-and-nothing");
}

/// **Two processes** — the window's worker and the command line — are one
/// transaction and not a lost update (F1, the cross-process half).
///
/// The child is the same test binary run with `--ignored`; it writes its
/// half of the file while the parent writes the other, through the journal's
/// own transaction, and the lock file of `emuterra-fsutil` is what keeps the
/// two of them out of each other's read-merge-write.
#[test]
fn a_second_process_shares_the_journal_transaction() {
    const ROUNDS: usize = 20;
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("transfers.json");
    let started = dir.path().join("child-started");

    let mut child = std::process::Command::new(std::env::current_exe().expect("this binary"))
        .args([
            "journal::a_transaction_holds_the_whole_read_merge_write_child",
            "--exact",
            "--ignored",
            "--nocapture",
        ])
        .env("EMUTERRA_JOURNAL_UNDER_TEST", &path)
        .env("EMUTERRA_JOURNAL_STARTED", &started)
        .env("EMUTERRA_JOURNAL_WRITER", "child")
        .env("EMUTERRA_JOURNAL_ROUNDS", ROUNDS.to_string())
        .stdout(std::process::Stdio::null())
        .spawn()
        .expect("the child starts");

    // The child says when it is up; the parent starts writing then, and the
    // two of them are in the file **at the same time**.
    let deadline = Instant::now() + Duration::from_secs(30);
    while !started.exists() {
        assert!(
            Instant::now() < deadline,
            "the child never began its writes"
        );
        std::thread::sleep(Duration::from_millis(2));
    }

    let mut sink = JournalSink::new(path.clone(), Duration::ZERO);
    for round in 1..=ROUNDS {
        let mine = writer_tasks("parent", round);
        sink.transact(Instant::now(), true, |disk| {
            Some(emuterra_transfer::journal::merge_journal(&disk, &mine))
        })
        .expect("the parent's transaction writes");
    }
    let status = child.wait().expect("the child finished");
    assert!(status.success(), "the child's half of the race succeeded");

    let found = load(&path, UNIX_EPOCH).expect("the journal reads");
    for writer in ["parent", "child"] {
        for index in 0..ROUNDS {
            assert!(
                found.task(&format!("{writer}-{index}")).is_some(),
                "the file still carries every task of {writer}: {} tasks survived",
                found.tasks().len()
            );
        }
    }
    assert_eq!(
        found.tasks().len(),
        2 * ROUNDS,
        "two processes are one file"
    );
}

/// The **child** half: an ignored test that the parent above runs as another
/// process, writing its tasks through the same transaction.
#[test]
#[ignore = "the child half of the two-process journal test"]
fn a_transaction_holds_the_whole_read_merge_write_child() {
    let path = std::env::var("EMUTERRA_JOURNAL_UNDER_TEST").expect("the journal path");
    let writer = std::env::var("EMUTERRA_JOURNAL_WRITER").unwrap_or_else(|_| "child".to_string());
    let rounds: usize = std::env::var("EMUTERRA_JOURNAL_ROUNDS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(8);
    let mut sink = JournalSink::new(PathBuf::from(path), Duration::ZERO);
    std::fs::write(
        std::env::var("EMUTERRA_JOURNAL_STARTED").expect("the started marker"),
        b"started",
    )
    .expect("the marker is written");
    for round in 1..=rounds {
        let mine = writer_tasks(&writer, round);
        sink.transact(Instant::now(), true, |disk| {
            Some(emuterra_transfer::journal::merge_journal(&disk, &mine))
        })
        .expect("the child's transaction writes");
    }
}

#[test]
fn merging_old_duplicate_journal_tasks_keeps_one_copy() {
    let task = JournalTask::new("same-id", "fixture", "root@192.0.2.10:22")
        .with_paths("/tmp/a", "/srv/a")
        .with_state(JournalState::Running);
    let mut found = Journal::new();
    found.push(task.clone());
    found.push(task);

    let merged = emuterra_transfer::journal::merge_journal(&found, &Journal::new());
    assert_eq!(
        merged.tasks().len(),
        1,
        "duplicate journal entries collapse"
    );
}

/// Only a queued, running or paused task is offered a resume: a cancelled one
/// is over (CLI `transfer resume` reads this answer).
#[test]
fn a_cancelled_or_failed_task_is_not_resumable() {
    use emuterra_transfer::journal::JournalState;
    assert!(JournalState::Paused.is_resumable());
    assert!(JournalState::Queued.is_resumable());
    assert!(!JournalState::Cancelled.is_resumable());
    assert!(!JournalState::Failed.is_resumable());
    assert!(!JournalState::Done.is_resumable());
}

/// A write to one journal does not hold up a write to **another**. A forced write
/// waits a tenth of a second and is then dropped, so one lock over every file lost the
/// record of a journal nobody else was writing.
#[test]
fn a_busy_journal_does_not_hold_up_another_one() {
    let dir = tempfile::tempdir().expect("a directory");
    let busy = dir.path().join("busy.json");
    let free = dir.path().join("free.json");
    let (entered, is_inside) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let holder = std::thread::spawn(move || {
        JournalSink::new(busy, Duration::ZERO).transact(Instant::now(), true, |_| {
            entered.send(()).expect("the test waits for this");
            let _ = released.recv();
            None
        })
    });
    is_inside
        .recv()
        .expect("the first journal is being written");
    let written = JournalSink::new(free, Duration::ZERO).try_transact(Instant::now(), true, Some);
    release.send(()).expect("the holder is still there");
    holder
        .join()
        .expect("the holder ends")
        .expect("the holder had nothing to write");
    assert!(
        written.expect("the other journal can be written"),
        "the write was dropped because another journal was busy"
    );
}
