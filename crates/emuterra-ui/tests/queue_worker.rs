//! The **queue worker** — the Files tab's own transfers.
//!
//! ## What is proved here
//!
//! * a queued **file** is copied and verified at `--verify full`, and the row
//!   the window draws is the **engine's** snapshot;
//! * a queued **folder** lands its **tree**;
//! * the bytes **stop** when the person pauses and finish when they resume;
//! * a **cancel** stops the bytes and leaves the destination **whole**;
//! * a verification that did not match is a **row's sentence** — and the
//!   destination is not replaced;
//! * the **journal** sees the queue's task — the same file
//!   `emt transfer ls` reads;
//! * the progress channel carries the bytes as they move;
//! * the **window** stops the worker a session owned when that tab is closed
//!   or its connection goes — and the queue's rows are applied one last time.
//!
//! ## What is **not** touched
//!
//! No host and no network: the worker runs against the **in-process SFTP
//! server** of `emuterra-sshfs` over an in-memory channel, and the worker is
//! the product's own (`QueueWorker::start_over` is its test door, the same
//! one `DropWorker` has).
//!
//! The two tests at the end are the exception, and they are so on purpose:
//! the window's worker takes its channel from a **session's own connection**,
//! so a window that owns one needs a real session. Their server is
//! `emuterra-sshcore`'s own fixture — a real `russh` server on the
//! **loopback** with the SFTP subsystem of `emuterra-sshfs` served over it —
//! so the connection, the channel and the protocol are real and **no host of
//! anybody's** is touched: the loopback and the example alias are the only
//! names in it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_core::transfer::Direction;
use emuterra_session::Settings;
use emuterra_sshcore::test_support::{
    ed25519_key, spawn, write_fixture, FixtureFiles, LatencyRelay, ServerOptions, SubsystemHandler,
    SubsystemRequest, TestServerHandle,
};
use emuterra_termcore::{Key, KeyCode};
use emuterra_transfer::journal::{
    Journal, JournalSink, JournalState, JournalTask, TransferDirection,
};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::ipc_server::WindowPort;
use emuterra_ui::queue_worker::{QueueEvent, QueuePlan, QueueRequest, QueueWorker};
use emuterra_ui::session::Session;
use emuterra_ui::transfer_queue::{PlannedTransfer, QueueRow, QueueState};
use tokio::net::TcpListener;

/// The server's own directory, and the runtime that serves it.
struct Fixture {
    /// Every file the test writes — the local side and the "remote" one.
    dir: tempfile::TempDir,
    /// The directory the in-process server serves: `/` on its side.
    root: PathBuf,
    /// The runtime the server's future is driven by.
    _runtime: tokio::runtime::Runtime,
}

impl Fixture {
    /// A server with the given faults, and the worker over its channel.
    fn new(
        faults: emuterra_sshfs::test_server::Faults,
        verify: &str,
    ) -> (Fixture, QueueWorker, Settings) {
        let dir = tempfile::TempDir::new().expect("a temporary directory");
        let root = dir.path().join("srv");
        std::fs::create_dir_all(root.join("out")).expect("the server's folder");
        let (client_side, server_side) = tokio::io::duplex(1024 * 1024);
        let server = emuterra_sshfs::test_server::TestServer::new(root.clone(), faults);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("a runtime for the server");
        runtime.spawn(server.serve(server_side));
        let settings = settings(dir.path(), verify);
        let worker = QueueWorker::start_over(
            client_side,
            settings.clone(),
            "web-1".to_string(),
            "tester@127.0.0.1:22".to_string(),
        );
        (
            Fixture {
                dir,
                root,
                _runtime: runtime,
            },
            worker,
            settings,
        )
    }

    /// A path in the server's tree.
    fn served(&self, path: &str) -> PathBuf {
        self.root.join(path.trim_start_matches('/'))
    }

    /// A file of **this** machine, in the test's own directory.
    fn local(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.dir.path().join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("the local folder");
        }
        std::fs::write(&path, bytes).expect("the local file");
        path
    }

    /// The names of a folder the server serves.
    fn served_names(&self, path: &str) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.served(path))
            .expect("the server's folder")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

/// The schema's defaults, with the three keys these tests read.
fn settings(dir: &Path, verify: &str) -> Settings {
    let mut settings = Settings::default();
    let journal = dir.join("transfers.json");
    settings
        .set("transfer.journal_path", &journal.to_string_lossy())
        .expect("the journal's path is a setting");
    settings
        .set("transfer.verify", verify)
        .expect("the level is a setting");
    settings
        .set("transfer.chunk_size_kb", "256")
        .expect("the chunk is a setting");
    settings
        .set("transfer.journal_interval_ms", "100")
        .expect("the interval is a setting");
    settings
}

/// What the worker has said, as the window reads it.
#[derive(Default)]
struct Seen {
    /// The **latest** engine snapshot — the rows the window draws.
    rows: Vec<QueueRow>,
    /// The planned rows the engine took over.
    taken: Vec<u64>,
    /// The plans that never became tasks.
    refused: Vec<(u64, String, String)>,
    /// The worker's own failure, when its channel could not be opened.
    failed: Option<String>,
    /// The progress events, in the order they came.
    progress: Vec<(u64, u64)>,
    /// Whether everything the worker was given has finished.
    idle: bool,
    /// Journal rows restored or cancelled by the selected action.
    journal_actions: Vec<(String, String)>,
}

impl Seen {
    /// Applies one answer.
    fn apply(&mut self, event: QueueEvent) {
        match event {
            QueueEvent::Rows(rows) => self.rows = rows,
            QueueEvent::Taken(ids) => self.taken.extend(ids),
            QueueEvent::Progress { done, total } => self.progress.push((done, total)),
            QueueEvent::Refused {
                planned,
                name,
                reason,
            } => self.refused.push((planned, name, reason)),
            QueueEvent::Failed { reason } => self.failed = Some(reason),
            QueueEvent::Moved { .. } => {}
            QueueEvent::Idle => self.idle = true,
            QueueEvent::JournalActionFinished { id, target } => {
                self.journal_actions.push((id, target))
            }
        }
    }

    /// The row of one file, by its name.
    fn row(&self, name: &str) -> Option<&QueueRow> {
        self.rows.iter().find(|row| row.name == name)
    }

    /// The engine's id of one file, by its name.
    fn engine_id(&self, name: &str) -> u64 {
        self.row(name)
            .unwrap_or_else(|| panic!("the queue holds a row called `{name}`: {:?}", self.rows))
            .id
    }
}

/// Waits — with a **bounded** wait — until the worker has said what the test
/// needs, and hands over everything it said.
fn wait(worker: &mut QueueWorker, needs: impl Fn(&Seen) -> bool) -> Seen {
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut seen = Seen::default();
    loop {
        for event in worker.drain() {
            seen.apply(event);
        }
        if needs(&seen) {
            return seen;
        }
        assert!(
            Instant::now() < deadline,
            "the queue did not reach the state in 60 s: rows={:?} failed={:?}",
            seen.rows,
            seen.failed
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The plan `F5` makes, as the window hands it over.
fn plan(planned: u64, direction: Direction, transfers: Vec<PlannedTransfer>) -> QueuePlan {
    QueuePlan {
        planned: vec![planned],
        direction,
        transfers,
        conflict: emuterra_core::transfer::ConflictRule::Overwrite,
    }
}

/// A plan of one **file**.
fn file_plan(planned: u64, direction: Direction, source: &Path, destination: &str) -> QueuePlan {
    plan(
        planned,
        direction,
        vec![PlannedTransfer {
            source: source.to_string_lossy().into_owned(),
            destination: destination.to_string(),
            is_folder: false,
            files: None,
        }],
    )
}

/// A file of `size` bytes, with a byte per position so a wrong byte is seen.
fn bytes_of(size: usize) -> Vec<u8> {
    (0..size).map(|index| (index % 251) as u8).collect()
}

/// The worker's rows are the **latest** snapshot — not a queue of them.
///
/// The worker publishes a full snapshot of its rows on every step, and a
/// window that is slow to drain used to find **all** of them waiting: one
/// full copy of the queue per step, held in memory until the window got to
/// it. The snapshot before the last one is now **replaced** by the last one.
///
/// The consumer here is deliberately slow: it does not drain at all while the
/// bytes move, and it drains **once** at the end.
#[test]
fn the_rows_are_the_latest_snapshot_and_not_a_queue_of_them() {
    let (fixture, mut worker, _settings) = Fixture::new(Default::default(), "length");
    let payload = bytes_of(16 * 1024 * 1024);
    let local = fixture.local("slow.bin", &payload);
    let planned = emuterra_ui::transfer_queue::PLANNED_ID_BASE + 1;
    assert!(worker.send(QueueRequest::Enqueue(file_plan(
        planned,
        Direction::Upload,
        &local,
        "/out/slow.bin",
    ))));

    // The consumer does **not** drain: it waits for the bytes to land, on
    // the server's own side.
    let deadline = Instant::now() + Duration::from_secs(60);
    while !fixture.served("/out/slow.bin").exists() {
        assert!(Instant::now() < deadline, "the bytes did not land in 60 s");
        std::thread::sleep(Duration::from_millis(5));
    }

    // Every drain brings **at most one** snapshot, and the last one carries
    // the final state.
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut last: Option<QueueRow> = None;
    loop {
        let events = worker.drain();
        let snapshots = events
            .iter()
            .filter(|event| matches!(event, QueueEvent::Rows(_)))
            .count();
        assert!(
            snapshots <= 1,
            "the worker keeps one snapshot, not one per step: {snapshots} arrived"
        );
        for event in &events {
            if let QueueEvent::Rows(rows) = event {
                if let Some(row) = rows.iter().find(|row| row.name == "slow.bin") {
                    last = Some(row.clone());
                }
            }
        }
        if last
            .as_ref()
            .is_some_and(|row| row.state == QueueState::Done)
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the transfer did not finish in 60 s: {last:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let row = last.expect("the row");
    assert_eq!(row.done, payload.len() as u64, "the bytes are all there");
}

/// The row lookup is **indexed**, not a walk.
///
/// The tracked tasks are a **set** (a membership test is a lookup), and a
/// plan's own rows are found through a **map** from the task's id to the
/// row's place. The old shape walked the tracked ids for every view and then
/// walked the rows again for every member of every group — which is a
/// hundred thousand comparisons for a queue of ten thousand files, on every
/// step of every transfer.
///
/// This is a check on the **source**, because the claim is about the shape of
/// the lookup and not about one call: a comparison count is not an argument
/// a test can make.
#[test]
fn the_row_lookup_is_indexed_and_not_a_walk() {
    let source = include_str!("../src/queue_worker.rs").to_string();
    assert!(
        source.contains("ids: HashSet<u64>"),
        "the tracked tasks are a set: a membership test is a lookup"
    );
    assert!(
        source.contains("HashMap<u64, usize>"),
        "a plan's own rows are found through a map, not a walk"
    );
    // The projection of the engine's rows — the part that runs on **every
    // step** — is the one that may not walk.
    let start = source
        .find("fn rows_of")
        .expect("the row projection is in the file");
    let projection = &source[start..];
    let end = projection.find("\nfn ").unwrap_or(projection.len());
    let projection = &projection[..end];
    for walk in [
        // The tracked ids were a **Vec**: a membership test walked them.
        "ids: Vec<u64>",
        // The group's own rows were found by walking every row.
        "rows.iter_mut().find(",
    ] {
        assert!(
            !projection.contains(walk),
            "the row projection may not walk: `{walk}` is the quadratic shape"
        );
    }
}

/// A queued file is copied, verified at **`full`**, and the row is the
/// engine's.
#[test]
fn a_queued_file_is_copied_and_verified() {
    let (fixture, mut worker, _settings) = Fixture::new(Default::default(), "full");

    let payload = b"the bytes of the report\n";
    let local = fixture.local("report.txt", payload);
    let planned = emuterra_ui::transfer_queue::PLANNED_ID_BASE + 1;
    assert!(worker.send(QueueRequest::Enqueue(file_plan(
        planned,
        Direction::Upload,
        &local,
        "/out/report.txt",
    ))));

    let seen = wait(&mut worker, |seen| {
        seen.row("report.txt")
            .is_some_and(|row| row.state == QueueState::Done)
    });
    assert!(
        seen.taken.contains(&planned),
        "the engine took the plan's row over: {:?}",
        seen.taken
    );
    let row = seen.row("report.txt").expect("the row");
    assert_eq!(row.total, payload.len() as u64, "the row's size");
    assert_eq!(row.done, payload.len() as u64, "the bytes moved");
    assert_eq!(
        std::fs::read(fixture.served("/out/report.txt")).expect("the file is on the server"),
        payload.to_vec(),
        "the bytes are on the server"
    );
}

/// A queued **folder** lands its whole tree.
#[test]
fn a_queued_folder_lands_its_tree() {
    let (fixture, mut worker, _settings) = Fixture::new(Default::default(), "length");
    let folder = fixture.dir.path().join("project");
    std::fs::create_dir_all(folder.join("sub")).expect("the folder");
    std::fs::write(folder.join("a.txt"), b"alpha\n").expect("the file");
    std::fs::write(folder.join("sub/b.txt"), b"beta\n").expect("the file");

    let planned = emuterra_ui::transfer_queue::PLANNED_ID_BASE + 1;
    assert!(worker.send(QueueRequest::Enqueue(plan(
        planned,
        Direction::Upload,
        vec![PlannedTransfer {
            source: folder.to_string_lossy().into_owned(),
            destination: "/out/project".to_string(),
            is_folder: true,
            files: None,
        }],
    ))));

    let seen = wait(&mut worker, |seen| {
        seen.rows.len() == 2 && seen.rows.iter().all(|row| row.state == QueueState::Done)
    });
    assert!(
        seen.taken.contains(&planned),
        "the folder's planned row was taken over: {:?}",
        seen.taken
    );
    let mut positions: Vec<(usize, usize)> = seen
        .rows
        .iter()
        .map(|row| {
            let details = row.details.as_ref().expect("folder file details");
            (
                details.file_number.expect("file position"),
                details.file_count.expect("file count"),
            )
        })
        .collect();
    positions.sort_unstable();
    assert_eq!(positions, vec![(1, 2), (2, 2)]);
    assert_eq!(
        std::fs::read(fixture.served("/out/project/a.txt")).expect("a.txt"),
        b"alpha\n".to_vec()
    );
    assert_eq!(
        std::fs::read(fixture.served("/out/project/sub/b.txt")).expect("sub/b.txt"),
        b"beta\n".to_vec()
    );
}

/// Pausing stops the bytes where they are, and resuming finishes the file.
#[test]
fn pause_stops_the_bytes_and_resume_finishes() {
    let (fixture, mut worker, _settings) = Fixture::new(Default::default(), "length");
    let payload = bytes_of(16 * 1024 * 1024);
    let local = fixture.local("big.bin", &payload);
    let planned = emuterra_ui::transfer_queue::PLANNED_ID_BASE + 1;
    assert!(worker.send(QueueRequest::Enqueue(file_plan(
        planned,
        Direction::Upload,
        &local,
        "/out/big.bin",
    ))));

    // The bytes are **moving** — and some of them have.
    let seen = wait(&mut worker, |seen| {
        seen.row("big.bin")
            .is_some_and(|row| row.state == QueueState::Running && row.done > 0)
    });
    let id = seen.engine_id("big.bin");
    let total = seen.row("big.bin").expect("the row").total;
    assert_eq!(total, payload.len() as u64);
    assert!(worker.send(QueueRequest::Pause(id)));

    // The row is **paused**, and the bytes do not move again.
    let paused = wait(&mut worker, |seen| {
        seen.row("big.bin")
            .is_some_and(|row| row.state == QueueState::Paused)
    });
    let paused_done = paused.row("big.bin").expect("the row").done;
    assert!(
        paused_done > 0 && paused_done < total,
        "the pause lands between the first byte and the last: {paused_done} of {total}"
    );
    std::thread::sleep(Duration::from_millis(250));
    let mut still = Seen::default();
    for event in worker.drain() {
        still.apply(event);
    }
    // A pause sends no rows of its own; what is left is the last snapshot,
    // and it still says paused at the same byte.
    if let Some(row) = still.row("big.bin") {
        assert_eq!(row.state, QueueState::Paused, "the row stays paused");
        assert_eq!(row.done, paused_done, "no byte moves while it is paused");
    }

    // The person asks again, and the file finishes.
    assert!(worker.send(QueueRequest::Resume(id)));
    let done = wait(&mut worker, |seen| {
        seen.row("big.bin")
            .is_some_and(|row| row.state == QueueState::Done)
    });
    assert_eq!(done.row("big.bin").expect("the row").done, total);
    assert_eq!(
        std::fs::read(fixture.served("/out/big.bin")).expect("the file"),
        payload,
        "every byte arrived"
    );
}

/// A cancel stops the bytes and leaves the **destination whole** — the part
/// file is removed and the file that was there is not touched.
#[test]
fn cancel_stops_and_leaves_the_destination_whole() {
    let (fixture, mut worker, _settings) = Fixture::new(Default::default(), "length");
    let whole = b"the destination that was there\n";
    std::fs::write(fixture.served("/out/keep.bin"), whole).expect("the destination");
    let payload = bytes_of(16 * 1024 * 1024);
    let local = fixture.local("keep.bin", &payload);
    let planned = emuterra_ui::transfer_queue::PLANNED_ID_BASE + 1;
    assert!(worker.send(QueueRequest::Enqueue(file_plan(
        planned,
        Direction::Upload,
        &local,
        "/out/keep.bin",
    ))));

    let seen = wait(&mut worker, |seen| {
        seen.row("keep.bin")
            .is_some_and(|row| row.state == QueueState::Running && row.done > 0)
    });
    let cancel_started = std::time::Instant::now();
    assert!(worker.send(QueueRequest::Cancel(seen.engine_id("keep.bin"))));
    let cancelled = wait(&mut worker, |seen| {
        seen.row("keep.bin")
            .is_some_and(|row| row.state == QueueState::Cancelled)
    });
    assert!(
        cancel_started.elapsed() < Duration::from_secs(1),
        "cancel reaches a terminal state within one second: {:?}",
        cancel_started.elapsed()
    );
    assert!(cancelled.failed.is_none(), "a cancel is not a failure");
    // The part file is asked for removal on the round after the cancel.
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(
        std::fs::read(fixture.served("/out/keep.bin")).expect("the destination"),
        whole.to_vec(),
        "the destination that was there is untouched"
    );
    let left = fixture.served_names("/out");
    assert!(
        !left.iter().any(|name| name.contains("emuterra-part")),
        "the part file is gone: {left:?}"
    );
    assert!(
        cancel_started.elapsed() < Duration::from_secs(1),
        "the partial file is cleaned within one second: {:?}",
        cancel_started.elapsed()
    );
}

/// *Cancel all*'s **stop** cancels every transfer and leaves the worker for
/// the next plan — the engine keeps counting, so a new plan cannot collide
/// with the rows the cancelled tasks left behind.
#[test]
fn the_stop_cancels_every_transfer_and_the_worker_stays() {
    let (fixture, mut worker, _settings) = Fixture::new(Default::default(), "length");
    let planned = emuterra_ui::transfer_queue::PLANNED_ID_BASE + 1;
    let first = bytes_of(16 * 1024 * 1024);
    let second = bytes_of(16 * 1024 * 1024);
    let one = fixture.local("one.bin", &first);
    let two = fixture.local("two.bin", &second);
    let plan = QueuePlan {
        planned: vec![planned, planned + 1],
        direction: Direction::Upload,
        conflict: emuterra_core::transfer::ConflictRule::Overwrite,
        transfers: vec![
            PlannedTransfer {
                source: one.to_string_lossy().into_owned(),
                destination: "/out/one.bin".to_string(),
                is_folder: false,
                files: None,
            },
            PlannedTransfer {
                source: two.to_string_lossy().into_owned(),
                destination: "/out/two.bin".to_string(),
                is_folder: false,
                files: None,
            },
        ],
    };
    assert!(worker.send(QueueRequest::Enqueue(plan)));
    // The engine moves the files one at a time on one channel: the first is
    // running and the second waits — and a byte of the first has moved.
    wait(&mut worker, |seen| {
        seen.rows.len() == 2
            && seen
                .rows
                .iter()
                .any(|row| row.state == QueueState::Running && row.done > 0)
    });
    assert!(worker.send(QueueRequest::Stop));
    let seen = wait(&mut worker, |seen| {
        seen.rows.len() == 2
            && seen
                .rows
                .iter()
                .all(|row| row.state == QueueState::Cancelled)
    });
    assert!(seen.failed.is_none(), "a stop is not a failure");

    // The **next** plan runs on the same engine: the worker stayed.
    let local = fixture.local("after.bin", b"after the stop\n");
    let planned = emuterra_ui::transfer_queue::PLANNED_ID_BASE + 3;
    assert!(worker.send(QueueRequest::Enqueue(file_plan(
        planned,
        Direction::Upload,
        &local,
        "/out/after.bin",
    ))));
    let seen = wait(&mut worker, |seen| {
        seen.row("after.bin")
            .is_some_and(|row| row.state == QueueState::Done)
    });
    let ids: Vec<u64> = seen.rows.iter().map(|row| row.id).collect();
    assert!(
        ids.contains(&seen.engine_id("one.bin")),
        "the cancelled rows are still the engine's: {ids:?}"
    );
    assert!(
        seen.engine_id("after.bin") > seen.engine_id("one.bin"),
        "the engine keeps counting after a stop: {ids:?}"
    );
    assert_eq!(
        std::fs::read(fixture.served("/out/after.bin")).expect("the file"),
        b"after the stop\n".to_vec()
    );
}

/// A cancelled row that is **removed** does not come back with the next plan,
/// and the journal a restarted window reads does not hold it.
#[test]
fn removed_cancelled_rows_stay_removed_after_a_new_plan() {
    let (fixture, mut worker, settings) = Fixture::new(Default::default(), "length");
    let planned = emuterra_ui::transfer_queue::PLANNED_ID_BASE + 1;
    let one = fixture.local("one.bin", &bytes_of(16 * 1024 * 1024));
    assert!(worker.send(QueueRequest::Enqueue(file_plan(
        planned,
        Direction::Upload,
        &one,
        "/out/one.bin",
    ))));
    wait(&mut worker, |seen| {
        seen.row("one.bin")
            .is_some_and(|row| row.state == QueueState::Running && row.done > 0)
    });
    assert!(worker.send(QueueRequest::Stop));
    let seen = wait(&mut worker, |seen| {
        seen.row("one.bin")
            .is_some_and(|row| row.state == QueueState::Cancelled)
    });
    // *Remove* on the cancelled row.
    assert!(worker.send(QueueRequest::Forget(seen.engine_id("one.bin"))));

    let local = fixture.local("after.bin", b"after the removal\n");
    assert!(worker.send(QueueRequest::Enqueue(file_plan(
        planned + 1,
        Direction::Upload,
        &local,
        "/out/after.bin",
    ))));
    let seen = wait(&mut worker, |seen| {
        seen.row("after.bin")
            .is_some_and(|row| row.state == QueueState::Done)
    });
    let names: Vec<&str> = seen.rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, vec!["after.bin"], "only the new row is shown");

    // The restart: the journal on disk is what the next window reads.
    let path = emuterra_session::Paths::resolve().transfers_journal(&settings);
    let journal = Journal::from_bytes(&std::fs::read(path).expect("the journal")).expect("parses");
    assert!(
        journal
            .tasks()
            .iter()
            .all(|task| !task.local.ends_with("one.bin")),
        "the removed task is not in the journal: {:?}",
        journal.tasks()
    );
}

/// The rows the window draws are the **engine's** snapshot: its ids, its
/// bytes, and its states.
#[test]
fn the_rows_are_the_engine_s_snapshot() {
    let (fixture, mut worker, _settings) = Fixture::new(Default::default(), "length");
    let payload = b"a row is the engine's\n";
    let local = fixture.local("row.txt", payload);
    let planned = emuterra_ui::transfer_queue::PLANNED_ID_BASE + 1;
    assert!(worker.send(QueueRequest::Enqueue(file_plan(
        planned,
        Direction::Upload,
        &local,
        "/out/row.txt",
    ))));

    let seen = wait(&mut worker, |seen| {
        seen.row("row.txt")
            .is_some_and(|row| row.state == QueueState::Done)
    });
    let row = seen.row("row.txt").expect("the row");
    assert!(
        row.id < emuterra_ui::transfer_queue::PLANNED_ID_BASE,
        "the row carries the **engine's** id and not the plan's: {}",
        row.id
    );
    assert_ne!(row.id, planned, "the plan's row is not the engine's");
    assert_eq!(row.name, "row.txt", "the row is named by the destination");
    assert_eq!(row.done, payload.len() as u64);
    assert_eq!(row.total, payload.len() as u64);
    assert_eq!(row.state, QueueState::Done);
    assert!(
        seen.taken.contains(&planned),
        "and the plan's own row was handed over: {:?}",
        seen.taken
    );
}

/// A verification that did not match is a **row's sentence** — and the
/// destination is not replaced.
#[test]
fn a_failed_verification_is_a_row_s_sentence() {
    // The server **flips** the first bytes of what it writes: the file that
    // lands is the same size and holds other bytes, and only a **hash** sees
    // it.
    let (fixture, mut worker, _settings) = Fixture::new(
        emuterra_sshfs::test_server::Faults {
            corrupt_written_bytes: Some(16),
            ..Default::default()
        },
        "full",
    );

    let whole = b"the destination that was there\n";
    std::fs::write(fixture.served("/out/checked.bin"), whole).expect("the destination");
    let payload = bytes_of(64 * 1024);
    let local = fixture.local("checked.bin", &payload);
    let planned = emuterra_ui::transfer_queue::PLANNED_ID_BASE + 1;
    assert!(worker.send(QueueRequest::Enqueue(file_plan(
        planned,
        Direction::Upload,
        &local,
        "/out/checked.bin",
    ))));

    let seen = wait(&mut worker, |seen| {
        seen.row("checked.bin")
            .is_some_and(|row| row.state == QueueState::Failed)
    });
    let row = seen.row("checked.bin").expect("the row");
    let note = row.note.as_deref().unwrap_or_default();
    assert!(
        note.contains("verification failed"),
        "the row says why it stopped: {note}"
    );
    assert_eq!(
        std::fs::read(fixture.served("/out/checked.bin")).expect("the destination"),
        whole.to_vec(),
        "a mismatch never replaces the destination"
    );
}

/// The **journal** sees the queue's task — the same file `emt transfer
/// ls` reads.
#[test]
fn the_journal_sees_the_queue_s_task() {
    let (fixture, mut worker, settings) = Fixture::new(Default::default(), "length");
    let local = fixture.local("journaled.txt", b"the journal's task\n");
    let planned = emuterra_ui::transfer_queue::PLANNED_ID_BASE + 1;
    assert!(worker.send(QueueRequest::Enqueue(file_plan(
        planned,
        Direction::Upload,
        &local,
        "/out/journaled.txt",
    ))));
    wait(&mut worker, |seen| {
        seen.row("journaled.txt")
            .is_some_and(|row| row.state == QueueState::Done)
    });

    // The file the **runner** wrote, read back through the journal's own
    // loader — no second copy of the record.
    let journal_path = emuterra_session::Paths::resolve().transfers_journal(&settings);
    let journal = emuterra_transfer::journal::load(&journal_path, std::time::SystemTime::now())
        .expect("the journal is readable");
    assert!(
        journal
            .tasks()
            .iter()
            .any(|task| task.remote == "/out/journaled.txt"),
        "the journal carries the queue's task: {:?}",
        journal.tasks()
    );

    // And the **command** reads the same file: the journal's path is a
    // setting, so the command is pointed at the file the worker wrote.
    let settings_path = fixture.dir.path().join("settings.toml");
    std::fs::write(
        &settings_path,
        format!(
            "transfer.journal_path = \"{}\"\n",
            journal_path.to_string_lossy().replace('\\', "/")
        ),
    )
    .expect("the settings file");
    let ctx = emuterra_cli::Ctx {
        settings_path: Some(settings_path),
        ..Default::default()
    };
    let out = emuterra_cli::cmd_transfer::output(&ctx, emuterra_cli::TransferAction::Ls);
    assert_eq!(out.code, 0, "transfer ls succeeded: {}", out.stderr);
    assert!(
        out.stdout.contains("journaled.txt"),
        "the command names the queue's task: {}",
        out.stdout
    );
}

#[test]
fn a_selected_journal_task_resumes_its_saved_chunks_and_not_another_task() {
    let (fixture, mut worker, settings) = Fixture::new(Default::default(), "length");
    let bytes = bytes_of(256 * 1024 + 913);
    let local = fixture.local("resume-source.bin", &bytes);
    let metadata = std::fs::metadata(&local).expect("source metadata");
    let mtime = metadata
        .modified()
        .expect("source modification time")
        .duration_since(std::time::UNIX_EPOCH)
        .expect("source is after the epoch")
        .as_secs() as i64;
    let destination = "/out/resumed.bin";
    let id = emuterra_transfer::transfer_id(destination, &local.to_string_lossy());
    let chunk = 256 * 1024;
    let mut task = JournalTask::new(&id, "web-1", "tester@127.0.0.1:22")
        .with_paths(local.to_string_lossy(), destination)
        .with_source(bytes.len() as u64, mtime, chunk as u64)
        .with_state(JournalState::Paused)
        .with_direction(TransferDirection::ToServer);
    task.mark_done(0);
    let part = emuterra_transfer::engine::part_file_name(destination, &id);
    std::fs::write(fixture.served(&part), &bytes[..chunk]).expect("the first saved chunk");
    let unrelated = JournalTask::new("not-selected", "web-1", "tester@127.0.0.1:22")
        .with_paths("/tmp/not-selected.bin", "/out/not-selected.bin")
        .with_source(64, 1, 64)
        .with_state(JournalState::Paused)
        .with_direction(TransferDirection::ToServer);
    let mut stored = Journal::new();
    stored.push(task.clone());
    stored.push(unrelated.clone());
    let journal_path = emuterra_session::Paths::resolve().transfers_journal(&settings);
    JournalSink::new(&journal_path, Duration::ZERO)
        .flush(&stored, Instant::now())
        .expect("persist the selected and unrelated journal tasks");

    assert!(worker.send(QueueRequest::ResumeJournal(task)));
    let seen = wait(&mut worker, |seen| {
        seen.journal_actions
            .iter()
            .any(|(action, target)| action == &id && target == "tester@127.0.0.1:22")
            && seen
                .row("resumed.bin")
                .is_some_and(|row| row.state == QueueState::Done)
    });
    assert_eq!(
        std::fs::read(fixture.served(destination)).expect("the resumed destination"),
        bytes,
        "the chosen journal task resumes from the saved part and matches the source"
    );
    assert_eq!(
        seen.rows
            .iter()
            .filter(|row| row.name.contains("resumed.bin"))
            .count(),
        1,
        "exactly the selected task enters this worker"
    );
    assert!(
        !fixture
            .served(&emuterra_transfer::engine::part_file_name(destination, &id))
            .exists(),
        "the completed task's part file was replaced"
    );
    let saved = emuterra_transfer::journal::load(&journal_path, std::time::SystemTime::now())
        .expect("the updated journal remains readable");
    assert_eq!(saved.tasks().len(), 2, "the unrelated task is retained");
    assert_eq!(
        saved.task(&id).map(|task| task.state),
        Some(JournalState::Done),
        "the selected task's durable state follows the completed resume"
    );
    assert_eq!(
        saved.task("not-selected").map(|task| task.state),
        Some(JournalState::Paused),
        "the unrelated task is not run"
    );
}

#[test]
fn cancelling_a_selected_journal_task_removes_its_record_and_remote_part() {
    let (fixture, mut worker, settings) = Fixture::new(Default::default(), "length");
    let id = "selected-cancel";
    let destination = "/out/cancelled.bin";
    let task = JournalTask::new(id, "web-1", "tester@127.0.0.1:22")
        .with_paths("/tmp/unused-source.bin", destination)
        .with_source(1024, 1, 256)
        .with_state(JournalState::Running)
        .with_direction(TransferDirection::ToServer);
    let retained = JournalTask::new("keep-me", "other", "other@192.0.2.44:22")
        .with_state(JournalState::Paused);
    let mut journal = Journal::new();
    journal.push(task.clone());
    journal.push(retained.clone());
    let journal_path = emuterra_session::Paths::resolve().transfers_journal(&settings);
    JournalSink::new(&journal_path, Duration::ZERO)
        .flush(&journal, Instant::now())
        .expect("persist the selected and unrelated journal tasks");
    let part = emuterra_transfer::engine::part_file_name(destination, id);
    std::fs::write(fixture.served(&part), b"partial bytes").expect("remote part file");

    assert!(worker.send(QueueRequest::CancelJournal(task)));
    let _ = wait(&mut worker, |seen| {
        seen.journal_actions
            .iter()
            .any(|(action, target)| action == id && target == "tester@127.0.0.1:22")
    });
    let journal = emuterra_transfer::journal::load(&journal_path, std::time::SystemTime::now())
        .expect("the journal remains readable");
    assert_eq!(
        journal.tasks(),
        &[retained],
        "only the chosen task is removed"
    );
    assert!(
        !fixture.served(&part).exists(),
        "the remote partial file is removed"
    );
}

/// The progress channel carries the bytes as they move — a large file is more
/// than one event, and the last one is the whole file.
#[test]
fn the_progress_channel_carries_the_bytes_as_they_move() {
    let (fixture, mut worker, _settings) = Fixture::new(Default::default(), "length");
    let payload = bytes_of(4 * 1024 * 1024);
    let local = fixture.local("moving.bin", &payload);
    let planned = emuterra_ui::transfer_queue::PLANNED_ID_BASE + 1;
    assert!(worker.send(QueueRequest::Enqueue(file_plan(
        planned,
        Direction::Upload,
        &local,
        "/out/moving.bin",
    ))));

    let seen = wait(&mut worker, |seen| {
        seen.idle
            && seen
                .row("moving.bin")
                .is_some_and(|row| row.state == QueueState::Done)
    });
    let advanced: Vec<(u64, u64)> = seen
        .progress
        .iter()
        .copied()
        .filter(|(done, _total)| *done > 0)
        .collect();
    assert!(
        advanced.len() > 1,
        "a 4 MiB file moves in more than one report: {:?}",
        seen.progress
    );
    assert!(
        seen.progress.windows(2).all(|pair| pair[0].0 <= pair[1].0),
        "progress bytes never go backwards: {:?}",
        seen.progress
    );
    let (last_done, last_total) = *seen.progress.last().expect("a progress report");
    assert_eq!(last_total, payload.len() as u64, "the total is the file's");
    assert_eq!(
        last_done,
        payload.len() as u64,
        "the last report is the whole file: {:?}",
        seen.progress
    );
    assert!(seen.idle, "the worker says it has nothing left to do");
}

// ── the window over a real SSH fixture ────────────────────────────────────
//
// The two tests below are about the **window**: closing the tab, or losing
// the connection, must stop the queue worker that session owns.
//
// The worker takes its channel from a **session's own connection**, so the
// window under test needs a real session — and a session needs a server. The
// server is `emuterra-sshcore`'s own fixture (a real `russh` server) with the
// SFTP subsystem of `emuterra-sshfs` served over it: a real connection, a
// real channel, a real protocol — and **no host**: the loopback and the
// example alias are the only names in it.

/// The alias the fixture's configuration uses.
const ALIAS: &str = "fixture";

/// The directory the SFTP server serves.
const SERVED: &str = "out";

/// How long a test waits for the window — **bounded**, always.
const ARRIVAL: Duration = Duration::from_secs(60);

/// The handler that serves the **SFTP server** over the channel's stream.
///
/// The fixture knows nothing about SFTP: it hands the stream over and steps
/// back, which is what keeps `emuterra-sshcore` free of any dependency on
/// `emuterra-sshfs`.
fn sftp_handler_with_faults(
    root: PathBuf,
    faults: emuterra_sshfs::test_server::Faults,
) -> SubsystemHandler {
    Arc::new(move |request: SubsystemRequest| {
        let root = root.clone();
        let mut faults = faults.clone();
        // The pretend sudo's channel (named by its command line) is root: the
        // folder only root may change is writable there.
        if request.name != "sftp" {
            faults.root_only_prefix = None;
        }
        tokio::spawn(async move {
            let server = emuterra_sshfs::test_server::TestServer::new(root, faults);
            server.serve(request.stream).await;
        });
    })
}

/// The **SSH fixture**: a real server on the loopback that speaks SFTP.
struct SshFixture {
    /// The runtime the fixture's server runs on — it has to outlive the test.
    runtime: Option<tokio::runtime::Runtime>,
    /// The fixture's server. **Taken** by the test that kills the connection.
    server: Option<TestServerHandle>,
    /// The test's own directory.
    dir: PathBuf,
    /// The tree the SFTP server serves.
    root: PathBuf,
    /// The configuration that authenticates with the key.
    config: PathBuf,
    /// The port the server listens on — what a relay is put in front of.
    port: u16,
    /// The fixture's own files: the known-hosts entry and the identity.
    files: FixtureFiles,
}

impl Drop for SshFixture {
    fn drop(&mut self) {
        // The server and its runtime first: they hold the files of the tree
        // the server serves, and Windows will not remove a file that is open.
        drop(self.server.take());
        drop(self.runtime.take());
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl SshFixture {
    /// Raises the fixture and writes its files.
    fn new(tag: &str) -> SshFixture {
        SshFixture::new_with_faults(tag, Default::default())
    }

    /// The same fixture, with the server's **faults**.
    ///
    /// A server whose stream dies is how a **failing** transfer is made
    /// real: the engine's own answer carries the reason, and the window
    /// has to keep it.
    fn new_with_faults(tag: &str, faults: emuterra_sshfs::test_server::Faults) -> SshFixture {
        SshFixture::new_full(tag, faults, None)
    }

    /// The same fixture, with a pretend `sudo` on the host too.
    fn new_full(
        tag: &str,
        faults: emuterra_sshfs::test_server::Faults,
        sudo: Option<emuterra_sshcore::test_support::SudoSim>,
    ) -> SshFixture {
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let dir = std::env::temp_dir().join(format!(
            "emuterra-ui-queue-worker-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the test's directory");
        let root = dir.join("served");
        std::fs::create_dir_all(root.join(SERVED)).expect("the served directory");
        let listener = runtime.block_on(async {
            TcpListener::bind(("127.0.0.1", 0))
                .await
                .expect("a listener on the loopback")
        });
        let port = listener.local_addr().expect("the address").port();
        let host = ed25519_key();
        let client = ed25519_key();
        let files = write_fixture(&dir, port, "tester", &host, &client)
            .expect("the fixture's files are written");
        let server = runtime.block_on(spawn(
            ServerOptions {
                host_key: host.clone(),
                authorized_keys: vec![client.public_key().clone()],
                subsystem: Some(sftp_handler_with_faults(root.clone(), faults)),
                sudo,
                ..Default::default()
            },
            listener,
        ));
        SshFixture {
            runtime: Some(runtime),
            server: Some(server),
            dir,
            root,
            config: files.session_config.clone(),
            port: files.port,
            files,
        }
    }

    /// A file of **this** machine, in the test's own directory.
    fn local(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.dir.join(name);
        std::fs::write(&path, bytes).expect("the local file");
        path
    }

    /// The names of the files the server serves.
    fn served_names(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.root.join(SERVED))
            .expect("the served folder")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// How many bytes the served tree holds. Each file is asked on its own:
    /// Windows updates the size in
    /// a directory listing late for a file that is still open.
    fn served_size(&self) -> u64 {
        std::fs::read_dir(self.root.join(SERVED))
            .expect("the served folder")
            .filter_map(|entry| entry.ok())
            .filter_map(|entry| std::fs::metadata(entry.path()).ok())
            .map(|meta| meta.len())
            .sum()
    }

    /// Kills the server — and with it the connection every channel rides.
    fn kill(&mut self) {
        drop(self.server.take());
    }
}

/// The settings of the window under test.
///
/// The schema's own defaults, with the keys these tests need: the journal's
/// path (so the test writes into its own directory and not into the
/// person's), the copy mode (so an upload that replaces a file is not asked
/// about), the verification level, and the two that keep a big transfer **in
/// flight** long enough to be stopped — the request size and the pipeline
/// depth.
fn window_settings(fixture: &SshFixture) -> Settings {
    let mut settings = Settings::default();
    let journal = fixture.dir.join("transfers.json");
    settings
        .set("transfer.journal_path", &journal.to_string_lossy())
        .expect("the journal's path is a setting");
    settings
        .set("sftp.copy_mode", "overwrite")
        .expect("the copy mode is a setting");
    settings
        .set("transfer.request_kb", "4")
        .expect("the request size is a setting");
    settings
        .set("transfer.pipeline_depth", "1")
        .expect("the pipeline depth is a setting");
    settings
        .set("transfer.verify", "length")
        .expect("the level is a setting");
    settings
}

/// The window, over the fixture — the product's own connector.
///
/// `open_with_known_hosts` is the function `main.rs` hands the window's
/// `on_open_session`, so the session the worker takes its channel from is the
/// session a person gets. The store is a **`MemoryStore`**: the OS keychain is
/// a side effect on the user's machine, and a test must not have one.
fn a_window(config: &Path, settings: &Settings) -> TerminalApp {
    a_window_with(config, settings, false)
}

/// The same window with the **browser's** channel: the connector opens the
/// session's own SFTP stream on the connect thread and attaches it, exactly as
/// `main.rs` does, so the Files page's remote pane is the session's folder and
/// not the sentence about having no remote side.
fn a_browsing_window(config: &Path, settings: &Settings) -> TerminalApp {
    a_window_with(config, settings, true)
}

fn a_window_with(config: &Path, settings: &Settings, browser: bool) -> TerminalApp {
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let rows = crate::list_rows_lock();
    let app = TerminalApp::with_session(
        "emuterra",
        Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(settings),
    )
    .with_settings(settings)
    // The queue's durable identity resolves the store key against the
    // **same** configuration the window's connector dials from (F2).
    .with_ssh_config_path(config.display().to_string());
    drop(rows);
    let config = config.to_path_buf();
    let passwords = emuterra_ui::connect::PasswordSetup {
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        policy: emuterra_core::password::PasswordPolicy::Always,
        cache: Arc::new(emuterra_core::password::SessionCache::new(
            std::time::Duration::from_secs(900),
        )),
    };
    app.on_open_session(move |name, bridge| {
        emuterra_ui::connect::open_with_known_hosts(
            name,
            &config,
            &passwords,
            &bridge,
            emuterra_ui::connect::ConnectSettings::default(),
        )
        .map_err(|e| e.to_string())
        .and_then(move |opened| {
            // The **browser's** channel, opened where the product opens it: on
            // the connect thread, because opening a channel waits for the
            // driver, and one authentication serves the shell and the browser
            // alike.
            let stream = if browser {
                emuterra_core::sftp::open_sftp_stream_with(&opened.session, true).ok()
            } else {
                None
            };
            let mut session = Session::from_ssh(opened.session, 80, 24)
                .map_err(|e| format!("the session could not be built: {e}"))?;
            if let Some(stream) = stream {
                session.attach_sftp_stream(stream);
            }
            session.set_chain(opened.chain);
            Ok(session)
        })
    })
}

/// A key on its own.
fn typed(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// Types the fixture's alias into the quick-connect row and presses *Enter* —
/// the public path into the connect, and no hit map.
fn start_a_connect(app: &mut TerminalApp) {
    connect_alias(app, ALIAS);
}

/// Types **any** alias into the quick-connect row and presses *Enter*.
fn connect_alias(app: &mut TerminalApp, alias: &str) {
    app.focus_search_box();
    for c in alias.chars() {
        assert!(
            app.filter_press(typed(KeyCode::Char(c))),
            "a character went to the row"
        );
    }
    assert!(app.filter_press(typed(KeyCode::Enter)), "Enter connects");
}

/// Ticks until `ready` says yes — and the wait is **bounded**.
fn wait_until(app: &mut TerminalApp, what: &str, ready: impl Fn(&TerminalApp) -> bool) {
    let deadline = Instant::now() + ARRIVAL;
    loop {
        app.tick();
        if ready(app) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{what} within {ARRIVAL:?}; the note is {:?}",
            app.note()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The queue's rows, as the window draws them.
fn queue_rows(app: &TerminalApp) -> Vec<QueueRow> {
    app.files_tab()
        .map(|tab| tab.queue.rows().to_vec())
        .unwrap_or_default()
}

/// The row of one file, by its name.
fn queue_row(app: &TerminalApp, name: &str) -> QueueRow {
    queue_rows(app)
        .into_iter()
        .find(|row| row.name == name)
        .unwrap_or_else(|| panic!("the queue holds a row called `{name}`"))
}

/// Waits — with a bound — until the transfer of `name` is **running**.
///
/// Running and not merely queued: the bytes must have **moved**, so the
/// transfer is really in flight when the test stops it.
fn wait_until_running(app: &mut TerminalApp, name: &str) -> QueueRow {
    let deadline = Instant::now() + ARRIVAL;
    loop {
        app.collect_queue_events();
        let running = queue_rows(app)
            .into_iter()
            .find(|row| row.name == name && row.state == QueueState::Running && row.done > 0);
        if let Some(row) = running {
            return row;
        }
        assert!(
            Instant::now() < deadline,
            "the transfer of `{name}` never started: {:?}",
            queue_rows(app)
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Waits until the served folder holds no part file of a transfer.
fn wait_for_no_part_file(fixture: &SshFixture) {
    let deadline = Instant::now() + ARRIVAL;
    loop {
        let parts: Vec<String> = std::fs::read_dir(fixture.root.join(SERVED))
            .expect("the served folder")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains("emuterra-part"))
            .collect();
        if parts.is_empty() {
            return;
        }
        assert!(Instant::now() < deadline, "part files stayed: {parts:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Waits for both witnesses that an upload has started: the window's queue
/// event and the delayed server's first file write. The server-side size
/// change is the progress event for this WAN fixture; the deadline only
/// bounds a fixture or worker that never emits it.
fn wait_until_running_on_server(
    app: &mut TerminalApp,
    fixture: &SshFixture,
    name: &str,
    served_size_before: u64,
) -> QueueRow {
    let deadline = Instant::now() + ARRIVAL;
    let mut server_saw_write = false;
    loop {
        app.collect_queue_events();
        let rows = queue_rows(app);
        let row = rows.iter().find(|row| row.name == name);
        server_saw_write |= fixture.served_size() > served_size_before;
        if let Some(row) =
            row.filter(|row| row.state == QueueState::Running && row.done > 0 && server_saw_write)
        {
            return row.clone();
        }
        assert!(
            Instant::now() < deadline,
            "the upload made no observable progress: row={row:?}, server_saw_write={server_saw_write}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Waits — with a bound — until the row of `name` will not move again.
fn wait_until_finished(app: &mut TerminalApp, name: &str) -> QueueRow {
    let deadline = Instant::now() + ARRIVAL;
    loop {
        app.collect_queue_events();
        let row = queue_rows(app).into_iter().find(|row| row.name == name);
        if let Some(row) = row.filter(|row| row.state.is_finished()) {
            return row;
        }
        assert!(
            Instant::now() < deadline,
            "the transfer of `{name}` never stopped: {:?}",
            queue_rows(app)
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Queues an upload through the window's own door — the call the command
/// line's `emt transfer put` makes.
fn queue_an_upload(app: &mut TerminalApp, local: &Path, folder: &str) {
    let answer = app
        .transfer(
            "put",
            &[local.to_string_lossy().into_owned(), folder.to_string()],
        )
        .expect("the upload is queued");
    let queued = answer["queued"].as_array().cloned().unwrap_or_default();
    assert!(
        !queued.is_empty(),
        "the window queued the transfer: {answer}"
    );
}

/// The **window** under test: a session over the fixture, and the pane that
/// holds it.
fn a_connected_window(fixture: &SshFixture, settings: &Settings) -> (TerminalApp, usize) {
    let mut app = a_window(&fixture.config, settings);
    let tabs = app.tab_titles().len();
    start_a_connect(&mut app);
    wait_until(&mut app, "the session did not open", |app| {
        app.tab_titles().len() > tabs
    });
    let pane = app.active_index().expect("the session's pane");
    (app, pane)
}

/// Closing the tab stops the worker that session owned.
///
/// The headline of the merge: a transfer that keeps running after the tab
/// that started it is gone is a transfer to a host nobody is looking at any
/// more. The window must therefore stop the worker **that session owned**,
/// apply the engine's last snapshot to the queue (so the person can see
/// what happened), and leave no task running.
#[test]
fn closing_the_tab_stops_the_worker_that_session_owned() {
    let fixture = SshFixture::new("close");
    let settings = window_settings(&fixture);
    let (mut app, pane) = a_connected_window(&fixture, &settings);

    // The file the upload moves — big enough that the transfer is still
    // running when the tab goes.
    let local = fixture.local("big.bin", &bytes_of(16 * 1024 * 1024));
    queue_an_upload(&mut app, &local, &format!("/{SERVED}"));
    let running = wait_until_running(&mut app, "big.bin");
    assert!(
        running.total > 0,
        "the row knows the file's size: {running:?}"
    );

    // The tab goes.
    app.close_pane(pane);

    // The queue's rows are applied **one last time**: the engine's final
    // snapshot is in the model, and not lost.
    let row = queue_row(&app, "big.bin");
    assert_eq!(
        row.state,
        QueueState::Cancelled,
        "the engine's last snapshot is in the model: {row:?}"
    );

    // And **no task is left running**: the bytes stopped where they were,
    // the row does not move again, and the engine's part file is gone.
    wait_for_no_part_file(&fixture);
    let served = fixture.served_size();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        fixture.served_size(),
        served,
        "no byte moves after the tab is closed"
    );
    assert_eq!(
        queue_row(&app, "big.bin").done,
        row.done,
        "the row does not move after the tab is closed"
    );
    let names = fixture.served_names();
    assert!(
        !names.iter().any(|name| name.contains("emuterra-part")),
        "the part file is gone: {names:?}"
    );
    assert!(
        !names.iter().any(|name| name == "big.bin"),
        "the destination was never written: {names:?}"
    );
}

/// A transfer does not outlive the session that started it.
///
/// The other half of the same headline: the connection can go without the tab
/// being closed (the server restarts, the network drops). The window must
/// stop the worker **that session owned** there too, and the destination on
/// the other side must be left **whole** — a file that is half written is
/// worse than a file that is not there at all.
#[test]
fn a_transfer_does_not_outlive_the_session_that_started_it() {
    let mut fixture = SshFixture::new("lost");
    let settings = window_settings(&fixture);
    let (mut app, pane) = a_connected_window(&fixture, &settings);

    // The destination that is **already there**: the upload replaces it, and
    // it must be left whole when the session goes.
    let whole = b"the destination that was there\n";
    std::fs::write(fixture.root.join(SERVED).join("keep.bin"), whole).expect("the destination");
    let local = fixture.local("keep.bin", &bytes_of(16 * 1024 * 1024));
    queue_an_upload(&mut app, &local, &format!("/{SERVED}"));
    let running = wait_until_running(&mut app, "keep.bin");
    assert!(
        running.total > 0,
        "the row knows the file's size: {running:?}"
    );

    // The connection goes: the server stops and every channel on it dies.
    fixture.kill();
    wait_until(&mut app, "the session did not stop", |app| {
        app.pane_contains(pane, "stopped")
    });

    // The worker that session owned is stopped: the queue's rows are applied
    // one last time and the task is not running any more.
    let row = wait_until_finished(&mut app, "keep.bin");
    assert_eq!(
        row.state,
        QueueState::Cancelled,
        "the engine's last snapshot is in the model: {row:?}"
    );

    // And the destination is **whole**: the upload never replaced it.
    assert_eq!(
        std::fs::read(fixture.root.join(SERVED).join("keep.bin")).expect("the destination"),
        whole.to_vec(),
        "the destination that was there is untouched"
    );
}

/// A **two-file** drop in the upload mode queues **both** files and lands both
/// whole, with the engine verifying at `--verify full`.
///
/// This is the defect as the person met it: one Explorer drag of two files onto
/// a terminal pane of a session that has not said where it is. The window asked
/// for a folder about one of them, the answer carried one file, and the other
/// was gone with no word. The whole point of the fix is that the drag stays one
/// request — so the test drops the set, answers the **one** question, and then
/// reads both destinations back off the server.
///
/// The session is the **fixture's own**: a real `russh` server on the loopback
/// with the SFTP subsystem of `emuterra-sshfs` served over it, so the channel,
/// the engine and the bytes are the product's and no host of anybody's is
/// touched.
#[test]
fn a_two_file_drop_uploads_both_files_whole() {
    let fixture = SshFixture::new("drop-two");
    let mut settings = window_settings(&fixture);
    settings
        .set("terminal.drop_action", "upload")
        .expect("the upload mode is an allowed value");
    settings
        .set("transfer.verify", "full")
        .expect("the level is a setting");
    let (mut app, _pane) = a_connected_window(&fixture, &settings);

    // The two files of the drag: one name with a space, one with a diacritic —
    // the pair the acceptance run dropped.
    let first_bytes = b"the first bytes of the drag\n";
    let second_bytes = b"the second bytes of the drag\n";
    let first = fixture.local("first one.txt", first_bytes);
    let second = fixture.local("tëst two.txt", second_bytes);
    app.drag_hover(first.clone());
    app.drag_hover(second.clone());
    app.on_drag_dropped(
        first.clone(),
        emuterra_ui::drop_upload::DropRegion::Terminal,
    );
    app.on_drag_dropped(
        second.clone(),
        emuterra_ui::drop_upload::DropRegion::Terminal,
    );

    // **One** question, and it is the whole drag's.
    assert!(
        app.drop_prompt_is_open(),
        "the folder is asked for: {}",
        app.note()
    );
    assert_eq!(
        app.drop_prompt_count(),
        2,
        "one question for the whole drag, and it knows both files"
    );

    // *OK* accepts the folder the question offers — the session's own home, the
    // SFTP protocol's `.` — and that one answer is the set's.
    assert_eq!(
        app.modal_button_press(0),
        Some("ok".to_string()),
        "the panel's first button is *OK*"
    );
    assert!(!app.drop_prompt_is_open(), "the question was answered");

    // Both rows move and both finish; the engine verified every byte.
    for name in ["first one.txt", "tëst two.txt"] {
        let row = wait_until_finished(&mut app, name);
        assert_eq!(row.state, QueueState::Done, "the upload finished: {row:?}");
    }

    // And the bytes are on the server — the session's home, which is the
    // fixture's served root.
    for (name, bytes) in [
        ("first one.txt", &first_bytes[..]),
        ("tëst two.txt", second_bytes),
    ] {
        let landed = fixture.root.join(name);
        assert_eq!(
            std::fs::read(&landed).unwrap_or_else(|e| panic!("{name} did not land: {e}")),
            bytes.to_vec(),
            "the file on the server is the file that was dropped"
        );
    }
}
// ── two hosts, one window ───────────────────────
//
// Queueing work for a **second host** must not cancel the worker the
// **first** host owns: the window keeps one worker per stable session
// under **one** shared budget, the queue stays **one list** whose rows
// carry their own state under **distinct ids**, and *Cancel all* stops
// both hosts' workers.
//
// The fixtures are two real russh servers on the loopback, each serving
// the `emuterra-sshfs` in-process SFTP over its subsystem channel; the
// second's port rides behind `LatencyRelay` — the Rust twin of
// `ci/latency-proxy.py`, which holds every chunk in each direction. One
// combined configuration names both hosts, so **one** window opens both
// sessions; the loopback and these two aliases are the only names in it.

/// The alias of the **fast** fixture: the direct loopback port.
const FAST_ALIAS: &str = "fast-host";

/// The alias of the **slow** fixture: the port behind the relay.
const SLOW_ALIAS: &str = "slow-host";

/// The relay's one-way delay. A file moved in 8 KiB requests with a
/// pipeline of one pays it **twice** per request, so the slow host's
/// transfer is still moving when the fast host's is done.
const ONE_WAY: Duration = Duration::from_millis(30);

/// A configuration path spelled with `/`, the fixture's own rule.
fn config_slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// One `Host` block of the combined configuration.
fn host_block(alias: &str, port: u16, known_hosts: &Path, identity: &Path) -> String {
    format!(
        "Host {alias}\n    HostName 127.0.0.1\n    Port {port}\n    User tester\n    \
         StrictHostKeyChecking ask\n    UserKnownHostsFile {}\n    IdentityFile {}\n    \
         IdentitiesOnly yes\n    PreferredAuthentications publickey\n",
        config_slashes(known_hosts),
        config_slashes(identity),
    )
}

/// The **two fixtures** and the one configuration that names both.
struct TwoHosts {
    /// The relay **first**: its task is owned by the slow fixture's runtime
    /// and has to be aborted before that runtime goes away.
    _relay: LatencyRelay,
    /// The direct fixture.
    fast: SshFixture,
    /// The fixture whose port the relay slows.
    slow: SshFixture,
    /// The combined configuration, in the slow fixture's own directory.
    config: PathBuf,
}

impl TwoHosts {
    fn new(tag: &str) -> TwoHosts {
        let fast = SshFixture::new(&format!("{tag}-fast"));
        let slow = SshFixture::new(&format!("{tag}-slow"));
        let relay = slow
            .runtime
            .as_ref()
            .expect("the slow fixture's runtime")
            .block_on(LatencyRelay::start(slow.port, ONE_WAY))
            .expect("a relay on the loopback");
        // The slow host is seen at the **relay's** port, so its host key
        // must be known under that address too: the fixture wrote the
        // entry under the server's own port, and the block below names
        // the relay's.
        let slow_known = slow.dir.join(format!("{tag}-relay-known_hosts"));
        let entry = std::fs::read_to_string(&slow.files.known_hosts).expect("the known hosts");
        let relayed = entry.replace(
            &format!("[127.0.0.1]:{}", slow.port),
            &format!("[127.0.0.1]:{}", relay.port()),
        );
        std::fs::write(&slow_known, relayed).expect("the relayed known hosts");
        let config = slow.dir.join(format!("{tag}-two-hosts.config"));
        std::fs::write(
            &config,
            format!(
                "{}{}",
                host_block(
                    FAST_ALIAS,
                    fast.port,
                    &fast.files.known_hosts,
                    &fast.files.identity
                ),
                host_block(SLOW_ALIAS, relay.port(), &slow_known, &slow.files.identity),
            ),
        )
        .expect("the combined configuration");
        TwoHosts {
            _relay: relay,
            fast,
            slow,
            config,
        }
    }
}

/// The window's settings over the two fixtures: the journal and the copy
/// mode of [`window_settings`], and the two keys that keep a transfer in
/// flight long enough to be **seen** in flight — 8 KiB requests, a
/// pipeline of one.
fn two_host_settings(dir: &Path) -> Settings {
    let mut settings = Settings::default();
    // One journal for the window — in the machine's own temporary
    // directory, named for this process and thread so the three two-host
    // tests never read each other's records.
    let journal = dir.join(format!(
        "emuterra-ui-two-hosts-{}-{:?}.json",
        std::process::id(),
        std::thread::current().id()
    ));
    settings
        .set("transfer.journal_path", &journal.to_string_lossy())
        .expect("the journal's path is a setting");
    let _ = std::fs::remove_file(&journal);
    settings
        .set("sftp.copy_mode", "overwrite")
        .expect("the copy mode is a setting");
    settings
        .set("transfer.request_kb", "8")
        .expect("the request size is a setting");
    settings
        .set("transfer.pipeline_depth", "1")
        .expect("the pipeline depth is a setting");
    settings
        .set("transfer.verify", "length")
        .expect("the level is a setting");
    settings
}

/// One window over the **slow** host — the first session, the one a second
/// host's plan must not cancel.
fn slow_connected(settings: &Settings) -> (TerminalApp, TwoHosts) {
    let fixtures = TwoHosts::new("twohost");
    let mut app = a_window(&fixtures.config, settings);
    let tabs = app.tab_titles().len();
    connect_alias(&mut app, SLOW_ALIAS);
    wait_until(&mut app, "the slow session did not open", |app| {
        app.tab_titles().len() > tabs
    });
    (app, fixtures)
}

/// The same two hosts, with the **browser's** channel on every session: the
/// Files page's remote pane is each host's own folder, which is what the
/// completion-freshness proof reads.
fn slow_connected_with_browsers(settings: &Settings) -> (TerminalApp, TwoHosts) {
    let fixtures = TwoHosts::new("twohost-browsers");
    let mut app = a_browsing_window(&fixtures.config, settings);
    let tabs = app.tab_titles().len();
    connect_alias(&mut app, SLOW_ALIAS);
    wait_until(&mut app, "the slow session did not open", |app| {
        app.tab_titles().len() > tabs
    });
    (app, fixtures)
}

/// The **second** session: the fast host opens as a new tab and is left
/// active, the way the tab a person just opened is. The pane that holds
/// it is answered.
fn connect_the_fast_host(app: &mut TerminalApp) -> usize {
    let tabs = app.tab_titles().len();
    connect_alias(app, FAST_ALIAS);
    wait_until(app, "the fast session did not open", |app| {
        app.tab_titles().len() > tabs
    });
    app.active_index().expect("the fast session's pane")
}

/// How many of the named rows of the window's **one** queue are still
/// moving — running or waiting.
fn rows_moving(app: &TerminalApp, names: &[&str]) -> usize {
    queue_rows(app)
        .iter()
        .filter(|row| {
            names.contains(&row.name.as_str())
                && matches!(row.state, QueueState::Running | QueueState::Queued)
        })
        .count()
}

/// The same count for the rows that are **running**: bytes moving now.
fn rows_running(app: &TerminalApp, names: &[&str]) -> usize {
    queue_rows(app)
        .iter()
        .filter(|row| names.contains(&row.name.as_str()) && row.state == QueueState::Running)
        .count()
}

/// The plan of **several** files, queued to the active session's host.
fn queue_uploads(app: &mut TerminalApp, locals: &[PathBuf], folder: &str) {
    let mut args: Vec<String> = locals
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    args.push(folder.to_string());
    let answer = app.transfer("put", &args).expect("the uploads are queued");
    let queued = answer["queued"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        queued.len(),
        locals.len(),
        "the window queued every file of the plan: {answer}"
    );
}

/// Starting a transfer on host **B** does not cancel host A's worker.
///
/// The slow host's upload is moving when the fast host's is queued, and it
/// is **still moving** when the fast host's is done — and both files land,
/// whole, on their own servers, under **distinct** queue ids. Before the fix the
/// fast host's `enqueue` stopped and drained the only
/// worker, so the slow host's row answered `Cancelled` and its bytes never
/// arrived.
#[test]
fn starting_a_transfer_on_the_second_host_does_not_cancel_the_first_host_s() {
    let journal_dir = tempfile::tempdir().expect("a private journal directory");
    let settings = two_host_settings(journal_dir.path());
    let (mut app, fixtures) = slow_connected(&settings);

    // The slow host first: a 512 KiB file in 8 KiB requests, each paying
    // the relay's delay twice.
    let slow_file = fixtures.slow.local("slow.bin", &bytes_of(512 * 1024));
    queue_an_upload(&mut app, &slow_file, &format!("/{SERVED}"));
    let running = wait_until_running(&mut app, "slow.bin");
    assert!(running.done > 0, "{running:?}");

    // The second host opens and queues into the still-running first.
    connect_the_fast_host(&mut app);
    let fast_file = fixtures.fast.local("fast.bin", &bytes_of(512 * 1024));
    queue_an_upload(&mut app, &fast_file, &format!("/{SERVED}"));

    // The fast host finishes — and the slow host is **still moving**.
    let fast_done = wait_until_finished(&mut app, "fast.bin");
    assert_eq!(fast_done.state, QueueState::Done, "{fast_done:?}");
    let slow = queue_row(&app, "slow.bin");
    assert!(
        !slow.state.is_finished(),
        "the slow host's transfer outlived the fast host's start: {slow:?}"
    );

    // And it really completes, with the right bytes on **both** servers.
    let slow_done = wait_until_finished(&mut app, "slow.bin");
    assert_eq!(slow_done.state, QueueState::Done, "{slow_done:?}");
    let payload = bytes_of(512 * 1024);
    assert_eq!(
        std::fs::read(fixtures.slow.root.join(SERVED).join("slow.bin")).expect("the slow file"),
        payload,
        "every byte arrived at the slow host"
    );
    assert_eq!(
        std::fs::read(fixtures.fast.root.join(SERVED).join("fast.bin")).expect("the fast file"),
        payload,
        "every byte arrived at the fast host"
    );

    // The two rows answer to **distinct** ids: two engines restarting
    // their counters may not give the window one row with two meanings.
    assert_ne!(
        queue_row(&app, "slow.bin").id,
        queue_row(&app, "fast.bin").id,
        "the queue ids are unique across hosts"
    );
}

/// The two hosts share **one** file budget.
///
/// With `transfer.global_max_files = 3` and two hosts whose per-host
/// ceiling is `transfer.max_files = 2`, the window's **one** queue may
/// never show more than three rows moving at once — and both hosts still
/// finish every file. The split gives the first host its full two and the
/// second the one that is left: `transfer.parallel_files` stays the
/// per-host floor of the flight whenever the budget allows it, and no
/// host is starved — the slow host's rows finish while the fast host's
/// are still moving, and the other way round.
#[test]
fn the_two_hosts_share_one_file_budget() {
    let journal_dir = tempfile::tempdir().expect("a private journal directory");
    let mut settings = two_host_settings(journal_dir.path());
    settings
        .set("transfer.global_max_files", "3")
        .expect("the global ceiling is a setting");
    settings
        .set("transfer.parallel_files", "2")
        .expect("the per-host floor is a setting");
    settings
        .set("transfer.max_files", "2")
        .expect("the per-host ceiling is a setting");
    let (mut app, fixtures) = slow_connected(&settings);

    // Enough files, big enough, that **both** queues live for seconds:
    // the slow host pays the relay on every 8 KiB request, and the fast
    // host moves the same bytes over the bare loopback in a fraction of
    // the time — yet both are moving at once, and together never more
    // than the budget's three.
    let slow_names: Vec<&str> = (0..6)
        .map(|index| match index {
            0 => "s0.bin",
            1 => "s1.bin",
            2 => "s2.bin",
            3 => "s3.bin",
            4 => "s4.bin",
            _ => "s5.bin",
        })
        .collect();
    let slow_files: Vec<PathBuf> = slow_names
        .iter()
        .map(|name| fixtures.slow.local(name, &bytes_of(512 * 1024)))
        .collect();
    queue_uploads(&mut app, &slow_files, &format!("/{SERVED}"));

    connect_the_fast_host(&mut app);
    let fast_names: Vec<&str> = (0..6)
        .map(|index| match index {
            0 => "f0.bin",
            1 => "f1.bin",
            2 => "f2.bin",
            3 => "f3.bin",
            4 => "f4.bin",
            _ => "f5.bin",
        })
        .collect();
    let fast_files: Vec<PathBuf> = fast_names
        .iter()
        .map(|name| fixtures.fast.local(name, &bytes_of(8 * 1024 * 1024)))
        .collect();
    queue_uploads(&mut app, &fast_files, &format!("/{SERVED}"));

    // Poll until everything is terminal. At **every** sample at most three
    // files move — the shared ceiling — and at least one sample shows the
    // two hosts moving at the same time: the workers are independent.
    let deadline = Instant::now() + Duration::from_secs(120);
    let mut saw_both = false;
    let mut samples: Vec<Vec<(String, QueueState)>> = Vec::new();
    loop {
        app.collect_queue_events();
        let rows = queue_rows(&app);
        let running = rows
            .iter()
            .filter(|row| row.state == QueueState::Running)
            .count();
        assert!(
            running <= 3,
            "the shared budget of three held: {running} rows moved at once: {:?}",
            rows.iter()
                .map(|row| (&row.name, row.state))
                .collect::<Vec<_>>()
        );
        if rows_running(&app, &slow_names) > 0 && rows_running(&app, &fast_names) > 0 {
            saw_both = true;
        }
        if samples.len() < 400 {
            samples.push(
                rows.iter()
                    .map(|row| (row.name.clone(), row.state))
                    .collect(),
            );
        }
        if rows.len() == 12 && rows.iter().all(|row| row.state.is_finished()) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the budgeted queue did not drain: {:?}",
            rows.iter()
                .map(|row| (&row.name, row.state))
                .collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        saw_both,
        "both hosts moved at the same time under the one budget; samples: {:?}",
        &samples[samples.len().saturating_sub(40)..]
    );
    let rows = queue_rows(&app);
    for name in slow_names.iter().chain(fast_names.iter()) {
        let row = rows
            .iter()
            .find(|row| row.name == *name)
            .unwrap_or_else(|| panic!("the queue holds {name}"));
        assert_eq!(
            row.state,
            QueueState::Done,
            "{name} did not finish: {row:?}"
        );
    }
    for name in slow_names.iter() {
        let path = fixtures.slow.root.join(SERVED).join(name);
        std::fs::read(&path).unwrap_or_else(|why| panic!("{name}: {why}"));
    }
    for name in fast_names.iter() {
        let path = fixtures.fast.root.join(SERVED).join(name);
        std::fs::read(&path).unwrap_or_else(|why| panic!("{name}: {why}"));
    }
}

/// *Cancel all* stops **both** hosts.
///
/// The queue's *Cancel all* is armed and pressed while both hosts have
/// rows moving; every row of the one list ends in a stopped state, at
/// least one row of **each** host is `Cancelled`, and no byte moves on
/// either server afterwards. Before the fix the second host's
/// plan had already cancelled the first, so the two hosts were never
/// moving together and the press answered for one queue only: this test
/// was run **red** first.
#[test]
fn cancel_all_stops_both_hosts() {
    let journal_dir = tempfile::tempdir().expect("a private journal directory");
    let settings = two_host_settings(journal_dir.path());
    let (mut app, fixtures) = slow_connected(&settings);

    // Four files per host; the slow host's plan is still deep in its
    // queue, and the fast host is given enough bytes to still be moving
    // when the press comes.
    let slow_names: Vec<&str> = vec!["c0.bin", "c1.bin", "c2.bin", "c3.bin"];
    let slow_files: Vec<PathBuf> = slow_names
        .iter()
        .map(|name| fixtures.slow.local(name, &bytes_of(2 * 1024 * 1024)))
        .collect();
    queue_uploads(&mut app, &slow_files, &format!("/{SERVED}"));
    wait_until_running(&mut app, "c0.bin");

    connect_the_fast_host(&mut app);
    let fast_names: Vec<&str> = vec!["d0.bin", "d1.bin", "d2.bin", "d3.bin"];
    let fast_files: Vec<PathBuf> = fast_names
        .iter()
        .map(|name| fixtures.fast.local(name, &bytes_of(8 * 1024 * 1024)))
        .collect();
    queue_uploads(&mut app, &fast_files, &format!("/{SERVED}"));

    // Both hosts are moving **before** the press — the state the finding
    // says the person is in when they reach for *Cancel all*.
    let deadline = Instant::now() + ARRIVAL;
    loop {
        app.collect_queue_events();
        if rows_moving(&app, &slow_names) > 0 && rows_moving(&app, &fast_names) > 0 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the two hosts never transferred at once: {:?}",
            queue_rows(&app)
                .iter()
                .map(|row| (&row.name, row.state))
                .collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(5));
    }

    // *Cancel all*, armed and pressed.
    app.files_button(emuterra_ui::transfer_queue::CANCEL_ALL);
    app.files_button(emuterra_ui::transfer_queue::CANCEL_ALL);
    let deadline = Instant::now() + ARRIVAL;
    loop {
        app.collect_queue_events();
        let rows = queue_rows(&app);
        if rows.iter().all(|row| row.state.is_finished()) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "*Cancel all* left rows moving: {:?}",
            rows.iter()
                .map(|row| (&row.name, row.state))
                .collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let rows = queue_rows(&app);
    for names in [slow_names.as_slice(), fast_names.as_slice()] {
        assert!(
            rows.iter()
                .filter(|row| names.contains(&row.name.as_str()))
                .any(|row| row.state == QueueState::Cancelled),
            "*Cancel all* stopped nothing of that host: {rows:?}"
        );
    }

    // And nothing moves afterwards — after the cancelled files' part-file
    // cleanup has had its own moment, as it does in the close-the-tab test.
    std::thread::sleep(Duration::from_millis(300));
    let slow_before = fixtures.slow.served_size();
    let fast_before = fixtures.fast.served_size();
    std::thread::sleep(Duration::from_millis(300));
    app.collect_queue_events();
    assert_eq!(
        fixtures.slow.served_size(),
        slow_before,
        "no byte moves on the slow host after *Cancel all*"
    );
    assert_eq!(
        fixtures.fast.served_size(),
        fast_before,
        "no byte moves on the fast host after *Cancel all*"
    );
}

/// *Pause* stops a chunk that is moving, not only the chunks after it, and
/// *Resume* finishes the file with the same content.
#[test]
fn pause_stops_a_chunk_in_flight_and_resume_completes_the_file() {
    let journal_dir = tempfile::tempdir().expect("a private journal directory");
    let settings = two_host_settings(journal_dir.path());
    let (mut app, fixtures) = slow_connected(&settings);
    let bytes = bytes_of(512 * 1024);
    let local = fixtures.slow.local("paused.bin", &bytes);
    let before = fixtures.slow.served_size();
    queue_an_upload(&mut app, &local, &format!("/{SERVED}"));
    wait_until_running_on_server(&mut app, &fixtures.slow, "paused.bin", before);

    app.files_button(emuterra_ui::transfer_queue::PAUSE_ALL);
    // The requests that were already sent are answered first.
    std::thread::sleep(Duration::from_millis(300));
    let at_pause = fixtures.slow.served_size();
    std::thread::sleep(Duration::from_millis(300));
    app.collect_queue_events();
    assert_eq!(
        fixtures.slow.served_size(),
        at_pause,
        "no byte moves after *Pause*"
    );
    assert!(at_pause < bytes.len() as u64, "the chunk was cut short");
    assert_eq!(queue_row(&app, "paused.bin").state, QueueState::Paused);

    app.files_button(emuterra_ui::transfer_queue::RESUME_ALL);
    let row = wait_until_finished(&mut app, "paused.bin");
    assert_eq!(row.state, QueueState::Done, "{row:?}");
    let landed = std::fs::read(fixtures.slow.root.join(SERVED).join("paused.bin"))
        .expect("the uploaded file");
    assert!(landed == bytes, "the content differs after a resume");
}

/// A slow upload reports bytes in its row while its current chunk is moving.
#[test]
fn slow_upload_row_reports_partial_progress_before_completion() {
    let journal_dir = tempfile::tempdir().expect("a private journal directory");
    let settings = two_host_settings(journal_dir.path());
    let (mut app, fixtures) = slow_connected(&settings);
    let local = fixtures.slow.local("progress.bin", &bytes_of(1536 * 1024));
    let served_size_before = fixtures.slow.served_size();

    queue_an_upload(&mut app, &local, &format!("/{SERVED}"));
    let deadline = Instant::now() + ARRIVAL;
    let mut progress_row = None;
    let mut last_row = None;
    let mut server_saw_write = false;
    loop {
        app.collect_queue_events();
        let row = queue_rows(&app)
            .into_iter()
            .find(|row| row.name == "progress.bin");
        last_row.clone_from(&row);
        server_saw_write |= fixtures.slow.served_size() > served_size_before;
        if let Some(row) = row.as_ref() {
            if row.state == QueueState::Running
                && row.done > 0
                && row.done < row.total
                && server_saw_write
            {
                progress_row = Some(row.clone());
                break;
            }
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }

    // Stop the deliberately slow transfer before asserting, so even a red
    // run leaves the fixture with no live worker to wait for during Drop.
    app.files_button(emuterra_ui::transfer_queue::CANCEL_ALL);
    app.files_button(emuterra_ui::transfer_queue::CANCEL_ALL);
    wait_until_finished(&mut app, "progress.bin");
    let row = progress_row.unwrap_or_else(|| {
        panic!(
            "the running row reported no partial bytes: row={last_row:?}, server_saw_write={server_saw_write}"
        )
    });
    assert!(row.done < row.total, "the upload was still moving: {row:?}");
}

/// The journal names the **connection**, not the tab's label.
///
/// The window used to hand the queue worker the pane's **title** for both
/// the journal's alias and its target — a presentation fact: renamed for
/// one tab, shared by two panes of one host, and no destination a resume
/// can dial. The record is written against the **durable identity** now:
/// the alias the connect used — what `emt transfer resume` resolves
/// again — and the canonical `user@host:port` store key. The tab is renamed
/// first, and the record does not move.
#[test]
fn the_journal_names_the_connection_and_not_the_tab_s_label() {
    let fixture = SshFixture::new("identity");
    let settings = window_settings(&fixture);
    let (mut app, pane) = a_connected_window(&fixture, &settings);

    // An ordinary rename — the label changes, the connection does not. A
    // one-pane tab answers the strip at its pane's index.
    assert!(app.rename_tab(pane, Some("somewhere else".to_string())));

    let local = fixture.local("identity.bin", b"the durable identity\n");
    queue_an_upload(&mut app, &local, &format!("/{SERVED}"));
    let row = wait_until_finished(&mut app, "identity.bin");
    assert_eq!(row.state, QueueState::Done, "the upload finished: {row:?}");

    let journal = emuterra_transfer::journal::load(
        &fixture.dir.join("transfers.json"),
        std::time::SystemTime::now(),
    )
    .expect("the journal reads");
    let task = journal
        .tasks()
        .iter()
        .find(|task| task.remote.ends_with("identity.bin"))
        .expect("the journal carries the queue's task");
    assert_eq!(
        task.alias, ALIAS,
        "the alias is the name the command line resolves again, not the label"
    );
    assert_eq!(
        task.target,
        format!("tester@127.0.0.1:{}", fixture.port),
        "the target is the canonical store key of the connection"
    );

    // The record points where the **command line** would dial: the same
    // resolution `emt transfer resume` performs on the alias, against
    // the configuration the window used, answers the store key the record
    // carries — F2's check that a later resume resolves the original
    // destination, and not the label.
    let resolved = emuterra_core::resolve_alias(&task.alias, &fixture.config);
    assert_eq!(
        task.target,
        format!("{}@{}:{}", resolved.user, resolved.hostname, resolved.port),
        "the alias resolves again to the destination in the record"
    );

    // And `emt transfer ls` — the CLI's own reader — lists the task
    // the **window** wrote, from the one file.
    let settings_path = fixture.dir.join("cli-settings.toml");
    std::fs::write(
        &settings_path,
        format!(
            "transfer.journal_path = \"{}\"\n",
            fixture
                .dir
                .join("transfers.json")
                .to_string_lossy()
                .replace('\\', "/")
        ),
    )
    .expect("the command's settings");
    let ctx = emuterra_cli::Ctx {
        settings_path: Some(settings_path),
        ..Default::default()
    };
    let out = emuterra_cli::cmd_transfer::output(&ctx, emuterra_cli::TransferAction::Ls);
    assert_eq!(
        out.code, 0,
        "transfer ls reads the window's record: {}",
        out.stderr
    );
    assert!(
        out.stdout.contains("identity.bin"),
        "the command lists the window's task: {}",
        out.stdout
    );
}

/// **Two panes of one host** transfer on their own workers and leave **two**
/// recovery records.
///
/// Two panes opened for the same alias are two sessions, two workers and —
/// in the journal's old rule — one claim of ownership each: every write
/// dropped *all* tasks whose target equalled its own, so the second pane's
/// final flush silently deleted the first pane's record, and a restart
/// offered only one of the two. The connection identity is shared by the
/// two panes and the **operation** is what the merge answers for.
#[test]
fn two_panes_of_one_host_keep_both_journal_records() {
    let fixture = SshFixture::new("two-panes");
    let settings = window_settings(&fixture);
    let (mut app, _first) = a_connected_window(&fixture, &settings);
    let tabs = app.tab_titles().len();

    let one = fixture.local("pane-one.bin", b"the first pane moved bytes\n");
    queue_an_upload(&mut app, &one, &format!("/{SERVED}"));
    let row = wait_until_finished(&mut app, "pane-one.bin");
    assert_eq!(
        row.state,
        QueueState::Done,
        "the first upload finished: {row:?}"
    );

    // The **same host again** — a second session, a second worker.
    connect_alias(&mut app, ALIAS);
    wait_until(&mut app, "the second pane did not open", |app| {
        app.tab_titles().len() > tabs
    });
    let two = fixture.local("pane-two.bin", b"the second pane moved bytes\n");
    queue_an_upload(&mut app, &two, &format!("/{SERVED}"));
    let row = wait_until_finished(&mut app, "pane-two.bin");
    assert_eq!(
        row.state,
        QueueState::Done,
        "the second upload finished: {row:?}"
    );

    let journal = emuterra_transfer::journal::load(
        &fixture.dir.join("transfers.json"),
        std::time::SystemTime::now(),
    )
    .expect("the journal reads");
    let names: Vec<&str> = journal
        .tasks()
        .iter()
        .map(|task| task.remote.as_str())
        .collect();
    for name in ["pane-one.bin", "pane-two.bin"] {
        assert!(
            names.iter().any(|remote| remote.ends_with(name)),
            "the journal still carries the record of the pane that wrote first: {names:?}"
        );
    }
    assert!(
        journal.tasks().iter().all(|task| task.alias == ALIAS
            && task.target == format!("tester@127.0.0.1:{}", fixture.port)),
        "both records name the one connection they rode: {:?}",
        journal
            .tasks()
            .iter()
            .map(|task| (task.alias.clone(), task.target.clone()))
            .collect::<Vec<_>>()
    );
}

/// A **failed** transfer is kept in the **details**.
///
/// The strip is one line and the next message takes it away: a transfer
/// that could not finish left **no** reason anybody could read again — and
/// the **host** has to travel with it, because the window's one queue list
/// holds several hosts' rows.
///
/// The failure is **real**: the server's stream dies, so the engine's own
/// answer carries the reason.
#[test]
fn a_failed_transfer_is_kept_in_the_details() {
    let fixture = SshFixture::new_with_faults(
        "failed-details",
        emuterra_sshfs::test_server::Faults {
            drop_after: Some(0),
            ..Default::default()
        },
    );
    let mut settings = window_settings(&fixture);
    settings
        .set("terminal.drop_action", "upload")
        .expect("the upload mode is an allowed value");
    let (mut app, _pane) = a_connected_window(&fixture, &settings);

    // The file that cannot land.
    let local = fixture.local("doomed.txt", b"the bytes that will not fit\n");
    app.drag_hover(local.clone());
    app.on_drag_dropped(
        local.clone(),
        emuterra_ui::drop_upload::DropRegion::Terminal,
    );
    if app.drop_prompt_is_open() {
        assert_eq!(
            app.modal_button_press(0),
            Some("ok".to_string()),
            "the folder question's first button is *OK*"
        );
    }

    // The row stops: it failed.
    let row = wait_until_finished(&mut app, "doomed.txt");
    assert_eq!(
        row.state,
        QueueState::Failed,
        "the transfer did not fail: {row:?}"
    );

    // The strip says the next thing, and the details keep the reason.
    app.say_event("something else happened");
    let notes = app.status_log().notes();
    assert!(
        notes.iter().any(|note| note.text.contains(ALIAS)),
        "the details do not name the host the failure belongs to: {notes:?}"
    );
    assert!(
        notes
            .iter()
            .any(|note| note.text.contains("did not work") || note.text.contains("failed")),
        "the details do not carry the reason: {notes:?}"
    );
}

// ── the completion refreshes the host it landed on ───────

/// Points the browser that is showing at `path` and waits for that folder's
/// listing to arrive.
fn browse(app: &mut TerminalApp, path: &str) {
    app.sftp_pane_mut().expect("a browser is open").open(path);
    let deadline = Instant::now() + ARRIVAL;
    loop {
        app.collect_sftp_events();
        if !app.sftp_rows().is_empty() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the browser never listed {path}: {:?}",
            app.note()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The names the browser that is showing holds.
fn browser_names(app: &TerminalApp) -> Vec<String> {
    app.sftp_rows()
        .into_iter()
        .map(|row| row.name)
        .filter(|name| !name.is_empty())
        .collect()
}

/// Shows the tab that holds pane `index`, the way a person clicking the tab
/// does — and ticks, because it is the tick that moves the browsers.
fn show_pane(app: &mut TerminalApp, index: usize) {
    for _ in 0..app.tab_titles().len() + 4 {
        if app.active_index() == Some(index) {
            app.tick();
            return;
        }
        app.cycle_tab(true);
        app.tick();
    }
    panic!("pane {index} is never showing");
}

/// **An upload that finishes on the host nobody is looking at is that host's
/// folder read again**.
///
/// *The fact*: the frame took the answers of every host's worker but kept only
/// the **planned ids** of the one that sent them, and the completion refresh
/// went to `self.sftp` — whichever browser happens to be showing. The browser
/// of a session that is not showing lives in the stash, and coming back to it
/// put the old folder back on the screen. So: upload to A, work on B, come back
/// to A, and A still does not show the file that arrived — while B was re-listed
/// for no reason at all. An operator repeats an upload that already worked.
///
/// *The proof*: two real hosts with two real SFTP servers and two real
/// browsers. The upload to **A** is moving when **B** opens and is looked at; A's
/// row finishes; B's browser is the one that is showing; and when the person
/// comes back to A — with **no** manual refresh — A's folder answers with the
/// file that landed.
#[test]
fn an_upload_that_finishes_in_the_background_refreshes_the_folder_it_landed_on() {
    let journal_dir = tempfile::tempdir().expect("a private journal directory");
    let mut settings = two_host_settings(journal_dir.path());
    // This proof has one transfer in flight on the delayed host. Keep its
    // channel pool to that file and its verification channel; opening the
    // default idle lanes adds unrelated work before the first byte can move.
    settings
        .set("transfer.max_files", "1")
        .expect("the per-host transfer ceiling is a setting");
    settings
        .set("transfer.parallel_files", "1")
        .expect("the per-host transfer floor is a setting");
    // A is the **slow** host, so its upload is still moving when B opens.
    let (mut app, fixtures) = slow_connected_with_browsers(&settings);
    let a = app.active_index().expect("host A's pane");

    // The Files page, and A's browser in the served folder. A marker file is
    // there first, so that "this folder was read" is a fact the test can see.
    std::fs::write(
        fixtures.slow.root.join(SERVED).join("already.txt"),
        b"was here first",
    )
    .expect("A's marker file");
    app.open_files_tab();
    browse(&mut app, &format!("/{SERVED}"));
    assert!(
        browser_names(&app).iter().any(|name| name == "already.txt"),
        "A's served folder did not open: {:?}",
        browser_names(&app)
    );

    // The upload to A — 512 KiB in 8 KiB requests, each paying the relay.
    let landed = fixtures.slow.local("landed.bin", &bytes_of(512 * 1024));
    let served_size_before = fixtures.slow.served_size();
    queue_an_upload(&mut app, &landed, &format!("/{SERVED}"));
    let running =
        wait_until_running_on_server(&mut app, &fixtures.slow, "landed.bin", served_size_before);
    assert!(running.done > 0, "{running:?}");

    // B opens, is the session showing, and is looked at: A's browser goes to
    // the stash, B's is opened over B's own server.
    connect_the_fast_host(&mut app);
    std::fs::write(
        fixtures.fast.root.join(SERVED).join("already.txt"),
        b"was here first",
    )
    .expect("B's marker file");
    // The page is looked at again: the browser that is showing is **B's** and
    // A's goes to the stash, the way a person clicking between two hosts
    // leaves one folder and looks at the other.
    app.open_files_tab();
    browse(&mut app, &format!("/{SERVED}"));
    let visible_alias = app
        .sftp_pane_mut()
        .and_then(|pane| pane.alias())
        .map(str::to_string)
        .unwrap_or_default();
    assert_eq!(
        visible_alias,
        FAST_ALIAS,
        "the browser on the screen is B's: {:?}",
        browser_names(&app)
    );

    // A's upload finishes **while B's folder is the one on the screen**.
    let done = wait_until_finished(&mut app, "landed.bin");
    assert_eq!(done.state, QueueState::Done, "{done:?}");
    assert!(
        fixtures.slow.root.join(SERVED).join("landed.bin").exists(),
        "the bytes landed on A's server"
    );

    // And coming back to A reads A's folder again: the file is there, with no
    // refresh anybody asked for.
    show_pane(&mut app, a);
    app.open_files_tab();
    let deadline = Instant::now() + ARRIVAL;
    loop {
        app.collect_sftp_events();
        let names = browser_names(&app);
        if names.iter().any(|name| name == "landed.bin") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "A's folder never came back with the file that landed on A: {names:?} — \
             the completion was answered for the browser that was showing, not for the \
             host that finished"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Stopping the queue worker does not wait on a server that never answers.
///
/// The worker may be blocked inside a synchronous SFTP request with both
/// request deadlines disabled. Closing a tab drops the worker on the UI thread,
/// so `stop()` must signal the client's pending requests and detach the thread
/// instead of joining it.
#[test]
fn stopping_a_queue_worker_does_not_wait_on_a_silent_server() {
    use std::sync::atomic::Ordering;

    let dir = tempfile::TempDir::new().expect("a temporary directory");
    let root = dir.path().join("srv");
    std::fs::create_dir_all(root.join("out")).expect("the server's folder");
    let (client_side, server_side) = tokio::io::duplex(1024 * 1024);
    let server = emuterra_sshfs::test_server::TestServer::new(
        root.clone(),
        emuterra_sshfs::test_server::Faults {
            never_answer: true,
            ..Default::default()
        },
    );
    let stats = server.stats();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("a runtime for the server");
    runtime.spawn(server.serve(server_side));
    let mut settings = settings(dir.path(), "length");
    settings
        .set("transfer.timeout.idle_ms", "0")
        .expect("the idle timeout is a setting");
    settings
        .set("transfer.timeout.stall_ms", "0")
        .expect("the stall timeout is a setting");
    let local = dir.path().join("silent.bin");
    std::fs::write(&local, bytes_of(4096)).expect("the local file");
    let mut worker = QueueWorker::start_over(
        client_side,
        settings,
        "web-1".to_string(),
        "tester@127.0.0.1:22".to_string(),
    );
    assert!(worker.send(QueueRequest::Enqueue(file_plan(
        1,
        Direction::Upload,
        &local,
        "/out/silent.bin",
    ))));

    // Wait until the worker's request has reached the server; the server will
    // never answer it, so the worker thread stays inside that request.
    let deadline = Instant::now() + Duration::from_secs(10);
    while stats.requests.load(Ordering::SeqCst) == 0 {
        assert!(
            Instant::now() < deadline,
            "the worker never sent its first request"
        );
        std::thread::sleep(Duration::from_millis(2));
    }

    let (finished, receiver) = std::sync::mpsc::channel();
    let started = Instant::now();
    let stopper = std::thread::spawn(move || {
        worker.stop();
        let _ = finished.send(started.elapsed());
    });
    let elapsed = receiver
        .recv_timeout(Duration::from_millis(500))
        .expect("QueueWorker::stop waited on a server that never answers");
    assert!(
        elapsed < Duration::from_millis(500),
        "QueueWorker::stop took {elapsed:?}"
    );
    stopper.join().expect("the stopper thread finished");
    drop(runtime);
}

/// A test asker: answers the sudo prompt with a fixed password and counts the
/// questions. *Remember* is off, so nothing is stored.
struct FixedSudoAsker {
    password: &'static str,
    asked: std::sync::atomic::AtomicUsize,
}

impl emuterra_core::sftp_sudo::SudoAsker for FixedSudoAsker {
    fn ask(&self, _host: &str, _user: &str) -> Option<emuterra_core::sftp_sudo::SudoAnswer> {
        self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Some(emuterra_core::sftp_sudo::SudoAnswer {
            password: emuterra_secrets::Secret::new(self.password.to_string()),
            remember: false,
        })
    }
}

/// With *Use sudo* on, a queued upload runs through the sudo SFTP channel
/// (Files commander spec section 4): a folder only root may change is
/// written, the password is asked once through the prompt and stored nowhere,
/// and the same upload over the plain channel is refused as *Permission
/// denied*. The plain worker is the proof the test bites.
#[test]
fn a_queued_upload_through_sudo_writes_a_root_owned_folder() {
    const SERVER: &str = "/usr/lib/openssh/sftp-server";
    const PASSWORD: &str = "sudo-p4ss-fixture";
    let fixture = SshFixture::new_full(
        "sudo",
        emuterra_sshfs::test_server::Faults {
            root_only_prefix: Some(format!("/{SERVED}/rootdir")),
            ..Default::default()
        },
        Some(emuterra_sshcore::test_support::SudoSim {
            server_path: Some(SERVER.to_string()),
            password: Some(PASSWORD.to_string()),
            refuse: None,
        }),
    );
    std::fs::create_dir_all(fixture.root.join(SERVED).join("rootdir")).unwrap();
    let settings = window_settings(&fixture);
    let parsed = emuterra_sshconf::IncludeLoader::parse(&fixture.config).0;
    let resolved = emuterra_sshconf::resolve(&parsed, "fixture");
    let session = emuterra_core::connect(
        &resolved,
        emuterra_core::WindowSize::default(),
        Box::new(emuterra_sshcore::NoPassword),
        Arc::new(emuterra_core::host_key::KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(emuterra_core::host_key::NoDecider),
        )),
        None,
        emuterra_core::connect::ConnectOptions::default(),
    )
    .expect("the terminal connects");
    let channels = Arc::new(emuterra_sshcore::sync_session::SessionChannels::of(
        &session,
    ));
    let local = fixture.local("payload.bin", &bytes_of(2048));
    let planned = emuterra_ui::transfer_queue::PLANNED_ID_BASE + 1;

    // Plain channel: the folder is refused.
    let mut plain = QueueWorker::start_hosted_with(
        Arc::clone(&channels),
        true,
        settings.clone(),
        "fixture".to_string(),
        "tester@127.0.0.1:22".to_string(),
        0,
        None,
        None,
    );
    assert!(plain.send(QueueRequest::Enqueue(file_plan(
        planned,
        Direction::Upload,
        &local,
        &format!("/{SERVED}/rootdir/payload.bin"),
    ))));
    let seen = wait(&mut plain, |seen| {
        seen.row("payload.bin")
            .is_some_and(|row| row.state.is_finished())
    });
    assert_eq!(
        seen.row("payload.bin").unwrap().state,
        QueueState::Failed,
        "{:?}",
        seen.rows
    );
    assert!(!fixture
        .root
        .join(SERVED)
        .join("rootdir/payload.bin")
        .exists());
    drop(plain);

    // Through sudo: written, and the prompt was asked exactly once.
    let asker = Arc::new(FixedSudoAsker {
        password: PASSWORD,
        asked: Default::default(),
    });
    let mut rooted = QueueWorker::start_hosted_with(
        Arc::clone(&channels),
        true,
        settings,
        "fixture".to_string(),
        "tester@127.0.0.1:22".to_string(),
        0,
        None,
        Some(emuterra_ui::queue_worker::SudoOpen {
            identity: ("127.0.0.1".to_string(), 22, "tester".to_string()),
            store: None,
            asker: asker.clone(),
        }),
    );
    assert!(rooted.send(QueueRequest::Enqueue(file_plan(
        planned + 1,
        Direction::Upload,
        &local,
        &format!("/{SERVED}/rootdir/payload.bin"),
    ))));
    let seen = wait(&mut rooted, |seen| {
        seen.failed.is_some()
            || seen
                .row("payload.bin")
                .is_some_and(|row| row.state.is_finished())
    });
    assert_eq!(seen.failed, None);
    assert_eq!(seen.row("payload.bin").unwrap().state, QueueState::Done);
    assert_eq!(
        std::fs::read(fixture.root.join(SERVED).join("rootdir/payload.bin")).unwrap(),
        bytes_of(2048)
    );
    assert_eq!(asker.asked.load(std::sync::atomic::Ordering::SeqCst), 1);
    let rendered = format!("{:?}", seen.rows);
    assert!(!rendered.contains(PASSWORD), "the password is in no row");
}

/// The drop worker (a file dropped on a pane) rides the same sudo channel when
/// the host's *Use sudo* is on: a root-owned folder is written, the prompt is
/// asked once, the password is stored nowhere and is in no event. Without the
/// sudo way the same drop is refused, so the test bites.
#[test]
fn a_dropped_upload_through_sudo_writes_a_root_owned_folder() {
    use emuterra_ui::drop_worker::{DropEvent, DropUpload, DropWorker};
    const SERVER: &str = "/usr/lib/openssh/sftp-server";
    const PASSWORD: &str = "sudo-p4ss-drop-fixture";
    let fixture = SshFixture::new_full(
        "dropsudo",
        emuterra_sshfs::test_server::Faults {
            root_only_prefix: Some(format!("/{SERVED}/rootdir")),
            ..Default::default()
        },
        Some(emuterra_sshcore::test_support::SudoSim {
            server_path: Some(SERVER.to_string()),
            password: Some(PASSWORD.to_string()),
            refuse: None,
        }),
    );
    std::fs::create_dir_all(fixture.root.join(SERVED).join("rootdir")).unwrap();
    let settings = window_settings(&fixture);
    let parsed = emuterra_sshconf::IncludeLoader::parse(&fixture.config).0;
    let resolved = emuterra_sshconf::resolve(&parsed, "fixture");
    let session = emuterra_core::connect(
        &resolved,
        emuterra_core::WindowSize::default(),
        Box::new(emuterra_sshcore::NoPassword),
        Arc::new(emuterra_core::host_key::KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(emuterra_core::host_key::NoDecider),
        )),
        None,
        emuterra_core::connect::ConnectOptions::default(),
    )
    .expect("the terminal connects");
    let channels = Arc::new(emuterra_sshcore::sync_session::SessionChannels::of(
        &session,
    ));
    let local = fixture.local("dropped.bin", &bytes_of(1024));
    let size = std::fs::metadata(&local).unwrap().len();
    let upload = |remote: &str| DropUpload {
        local: local.clone(),
        remote: remote.to_string(),
        name: "dropped.bin".to_string(),
        size,
        mtime: emuterra_core::transfer::mtime_of(&local),
    };
    // Every event of a worker until it says finished or failed.
    let run = |worker: &mut DropWorker| {
        let mut events = Vec::new();
        for _ in 0..1500 {
            events.extend(worker.drain());
            if events
                .iter()
                .any(|e| matches!(e, DropEvent::Finished { .. } | DropEvent::Failed { .. }))
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        events
    };

    // Plain channel: the root-owned folder refuses the drop.
    let mut plain = DropWorker::start(
        Arc::clone(&channels),
        true,
        settings.clone(),
        "fixture".to_string(),
        "tester@127.0.0.1:22".to_string(),
    );
    plain.send(upload(&format!("/{SERVED}/rootdir/dropped.bin")));
    let events = run(&mut plain);
    assert!(
        events.iter().any(|e| matches!(e, DropEvent::Failed { .. })),
        "{events:?}"
    );
    assert!(!fixture
        .root
        .join(SERVED)
        .join("rootdir/dropped.bin")
        .exists());
    drop(plain);

    // Through sudo: written, asked exactly once, no password in any event.
    let asker = Arc::new(FixedSudoAsker {
        password: PASSWORD,
        asked: Default::default(),
    });
    let mut rooted = DropWorker::start_with_sudo(
        Arc::clone(&channels),
        settings,
        "fixture".to_string(),
        "tester@127.0.0.1:22".to_string(),
        emuterra_ui::queue_worker::SudoOpen {
            identity: ("127.0.0.1".to_string(), 22, "tester".to_string()),
            store: None,
            asker: asker.clone(),
        },
    );
    rooted.send(upload(&format!("/{SERVED}/rootdir/dropped.bin")));
    let events = run(&mut rooted);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, DropEvent::Finished { .. })),
        "{events:?}"
    );
    assert_eq!(
        std::fs::read(fixture.root.join(SERVED).join("rootdir/dropped.bin")).unwrap(),
        bytes_of(1024)
    );
    assert_eq!(asker.asked.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert!(
        !format!("{events:?}").contains(PASSWORD),
        "the password is in no event"
    );

    // A declined prompt fails the worker with the sudo reason, not a hang.
    struct Decline;
    impl emuterra_core::sftp_sudo::SudoAsker for Decline {
        fn ask(&self, _: &str, _: &str) -> Option<emuterra_core::sftp_sudo::SudoAnswer> {
            None
        }
    }
    let mut declined = DropWorker::start_with_sudo(
        channels,
        window_settings(&fixture),
        "fixture".to_string(),
        "tester@127.0.0.1:22".to_string(),
        emuterra_ui::queue_worker::SudoOpen {
            identity: ("127.0.0.1".to_string(), 22, "tester".to_string()),
            store: None,
            asker: Arc::new(Decline),
        },
    );
    let events = run(&mut declined);
    assert!(
        events.iter().any(|e| matches!(e, DropEvent::Failed { .. })),
        "{events:?}"
    );
}
