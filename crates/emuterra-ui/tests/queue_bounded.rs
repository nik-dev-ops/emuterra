//! The queue worker's **bounded work**.
//!
//! # What is proved here
//!
//! The window asks every worker for its answers on **every frame**, and a
//! window that is slow to draw used to leave a **queue** of answers behind:
//!
//! * the **progress** — the bytes that move — went through the answer
//!   channel, so a queue of ten thousand small files left ten thousand
//!   progress answers waiting, and the answer the window finally read was
//!   the **oldest** one;
//! * the **retained** work grew with the queue: the worker kept the rows of
//!   the transfers that were **finished**, and rebuilt that whole list on
//!   every publication;
//! * the window's own list of the rows that were **planned** and not yet
//!   answered was copied for **every** answer.
//!
//! The answers are now **coalesced** (the progress is one slot, the latest
//! value), the finished tasks are **forgotten**, and the publications have a
//! **cadence**.
//!
//! # What is **not** touched
//!
//! No host and no network: the worker runs against the **in-process SFTP
//! server** of `emuterra-sshfs` over an in-memory channel — the same door
//! the queue worker's own tests use.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use emuterra_core::transfer::Direction;
use emuterra_session::Settings;
use emuterra_ui::queue_worker::{QueueEvent, QueuePlan, QueueRequest, QueueWorker};
use emuterra_ui::transfer_queue::{
    Destination, FilesTab, PlannedTransfer, QueueDetails, QueuePhase, QueueRow, QueueState,
    RetryPlan, TransferQueue, PLANNED_ID_BASE, RETRY_PLANS_MAX,
};

/// The server's own directory, and the runtime that serves it.
struct Fixture {
    /// Every file the test writes — the local side and the "remote" one.
    dir: tempfile::TempDir,
    /// The directory the server serves: `/` on its side.
    root: PathBuf,
    /// The runtime the server's future is driven by.
    _runtime: tokio::runtime::Runtime,
}

impl Fixture {
    /// A server and the worker over its channel.
    fn new() -> (Fixture, QueueWorker, Settings) {
        let dir = tempfile::TempDir::new().expect("a temporary directory");
        let root = dir.path().join("srv");
        std::fs::create_dir_all(root.join("out")).expect("the server's folder");
        let (client_side, server_side) = tokio::io::duplex(4 * 1024 * 1024);
        let server = emuterra_sshfs::test_server::TestServer::new(
            root.clone(),
            emuterra_sshfs::test_server::Faults::default(),
        );
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("a runtime for the server");
        runtime.spawn(server.serve(server_side));
        let settings = settings(dir.path());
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
}

/// The schema's defaults, with the keys this test reads.
fn settings(dir: &Path) -> Settings {
    let mut settings = Settings::default();
    let journal = dir.join("transfers.json");
    settings
        .set("transfer.journal_path", &journal.to_string_lossy())
        .expect("the journal's path is a setting");
    settings
        .set("transfer.verify", "length")
        .expect("the level is a setting");
    settings
        .set("transfer.chunk_size_kb", "256")
        .expect("the chunk is a setting");
    settings
        .set("transfer.journal_interval_ms", "100")
        .expect("the interval is a setting");
    settings
}

/// How many files the slow consumer's queue holds.
const FILES: usize = 200;

/// The bytes of one tiny file.
fn tiny(index: usize) -> Vec<u8> {
    (0..16).map(|byte| (index + byte) as u8).collect()
}

/// **The answers that are waiting stay bounded, whatever the queue's size.**
///
/// The progress — the bytes that move — went through the answer channel, so
/// a queue of two hundred small files left two hundred progress answers
/// waiting for a window that was slow to draw, and the answer the window
/// finally read was the **oldest** one. The progress is **coalesced** now:
/// one slot, the latest value.
#[test]
fn the_answers_that_wait_stay_bounded_with_a_slow_consumer() {
    let (fixture, worker, _settings) = Fixture::new();

    // The files are **tiny** and there are **many** of them: the queue is
    // deep and the bytes are few.
    let mut transfers = Vec::new();
    let mut planned_ids = Vec::new();
    for index in 0..FILES {
        let local = fixture.local(&format!("tiny-{index}.bin"), &tiny(index));
        transfers.push(PlannedTransfer {
            source: local.to_string_lossy().into_owned(),
            destination: format!("/out/tiny-{index}.bin"),
            is_folder: false,
            files: None,
        });
        planned_ids.push(PLANNED_ID_BASE + 1 + index as u64);
    }
    let plan = QueuePlan {
        planned: planned_ids,
        direction: Direction::Upload,
        transfers,
        conflict: emuterra_core::transfer::ConflictRule::Overwrite,
    };
    assert!(worker.send(QueueRequest::Enqueue(plan)));

    // The consumer does **not** drain: it waits for the bytes to land, on
    // the server's own side.
    let deadline = Instant::now() + Duration::from_secs(120);
    while !fixture.served("/out/tiny-199.bin").exists() {
        assert!(Instant::now() < deadline, "the bytes did not land in 120 s");
        std::thread::sleep(Duration::from_millis(5));
    }

    // **The bound**: the answers that are waiting are a handful — not one
    // per file, and not one per chunk.
    let pending = worker.pending_event_count();
    assert!(
        pending <= 8,
        "a slow window leaves {pending} answers waiting for a queue of \
         {FILES} files — the bound is 8"
    );
}

/// **The worker's own retained rows stay bounded, whatever the queue's size.**
///
/// The worker kept the rows of the transfers that were **finished** and
/// rebuilt that whole list on every publication: the retained work grew with
/// the queue. The finished tasks are **forgotten** now — the window's own
/// list keeps them, and the journal keeps the history.
#[test]
fn the_retained_rows_stay_bounded_after_the_queue_is_done() {
    let (fixture, mut worker, _settings) = Fixture::new();

    let mut transfers = Vec::new();
    let mut planned_ids = Vec::new();
    for index in 0..FILES {
        let local = fixture.local(&format!("tiny-{index}.bin"), &tiny(index));
        transfers.push(PlannedTransfer {
            source: local.to_string_lossy().into_owned(),
            destination: format!("/out/tiny-{index}.bin"),
            is_folder: false,
            files: None,
        });
        planned_ids.push(PLANNED_ID_BASE + 1 + index as u64);
    }
    let plan = QueuePlan {
        planned: planned_ids,
        direction: Direction::Upload,
        transfers,
        conflict: emuterra_core::transfer::ConflictRule::Overwrite,
    };
    assert!(worker.send(QueueRequest::Enqueue(plan)));

    // The consumer drains until the queue is **done**, and keeps the last
    // snapshot the worker published.
    let deadline = Instant::now() + Duration::from_secs(120);
    let mut rows = Vec::new();
    let mut done = 0usize;
    loop {
        for event in worker.drain() {
            match event {
                QueueEvent::Rows(snapshot) => rows = snapshot,
                QueueEvent::Idle => done += 1,
                _ => {}
            }
        }
        if done > 0 {
            break;
        }
        assert!(Instant::now() < deadline, "the queue did not end in 120 s");
        std::thread::sleep(Duration::from_millis(5));
    }
    // One more drain: the publication that follows the forgetting.
    std::thread::sleep(Duration::from_millis(300));
    for event in worker.drain() {
        if let QueueEvent::Rows(snapshot) = event {
            rows = snapshot;
        }
    }

    assert!(
        rows.len() <= emuterra_ui::queue_worker::FINISHED_ROWS_TAIL + 8,
        "the worker still holds {} rows for a queue of {FILES} finished \
         files — the bound is the tail of {} rows and the live ones",
        rows.len(),
        emuterra_ui::queue_worker::FINISHED_ROWS_TAIL
    );
    // And the bytes really moved: the last file is on the server's side.
    assert!(
        fixture.served("/out/tiny-199.bin").exists(),
        "the files were really transferred"
    );
}

/// **The progress is still delivered — coalesced, not lost.**
///
/// The coalescing must not swallow the progress: the window still learns
/// that the bytes moved, and it learns the **latest** value.
#[test]
fn the_progress_is_delivered_and_it_is_the_latest_value() {
    let (fixture, mut worker, _settings) = Fixture::new();
    let local = fixture.local("one.bin", &tiny(1));
    let plan = QueuePlan {
        planned: vec![PLANNED_ID_BASE + 1],
        direction: Direction::Upload,
        transfers: vec![PlannedTransfer {
            source: local.to_string_lossy().into_owned(),
            destination: "/out/one.bin".to_string(),
            is_folder: false,
            files: None,
        }],
        conflict: emuterra_core::transfer::ConflictRule::Overwrite,
    };
    assert!(worker.send(QueueRequest::Enqueue(plan)));

    let deadline = Instant::now() + Duration::from_secs(60);
    let mut progress = Vec::new();
    let mut states = Vec::new();
    loop {
        for event in worker.drain() {
            match event {
                QueueEvent::Progress { done, total } => progress.push((done, total)),
                QueueEvent::Rows(rows) => {
                    for row in rows {
                        states.push(row.state);
                    }
                }
                _ => {}
            }
        }
        if states.contains(&QueueState::Done) {
            break;
        }
        assert!(Instant::now() < deadline, "the file did not arrive in 60 s");
        std::thread::sleep(Duration::from_millis(5));
    }

    assert!(
        !progress.is_empty(),
        "the window still hears that the bytes moved"
    );
    let (done, total) = *progress.last().expect("a progress value");
    assert_eq!(done, total, "the last value is the whole file");
}

fn tracked_row(id: u64, state: QueueState, phase: QueuePhase, done: u64) -> QueueRow {
    QueueRow {
        id,
        name: format!("file-{id}.bin"),
        done,
        total: done.max(1000),
        state,
        ascii: false,
        note: None,
        host: None,
        details: Some(QueueDetails {
            phase,
            phase_done: done,
            phase_total: 1000,
            ..QueueDetails::default()
        }),
    }
}

/// Finished and removed rows release their speed and ETA sample maps.
#[test]
fn finished_rows_release_their_sample_maps() {
    let mut queue = TransferQueue::new();
    let active: Vec<QueueRow> = (1..=1000)
        .map(|id| tracked_row(id, QueueState::Running, QueuePhase::Transferring, id))
        .collect();
    queue.set_rows(active.clone());
    assert!(
        queue.retained_sample_ids() >= 1000,
        "live rows keep their samples while they move"
    );

    // Rows that leave the snapshot release their entries too.
    queue.set_rows(active[..10].to_vec());
    assert_eq!(
        queue.retained_sample_ids(),
        10,
        "ids gone from the snapshot are pruned"
    );

    // A terminal row releases its entries once its duration is recorded.
    queue.set_rows(active.clone());
    let done: Vec<QueueRow> = (1..=1000)
        .map(|id| tracked_row(id, QueueState::Done, QueuePhase::Verifying, 1000))
        .collect();
    queue.merge(done);
    assert_eq!(
        queue.retained_sample_ids(),
        0,
        "finished rows keep no sample maps"
    );

    // Removing a live row releases its entries immediately.
    let subset: Vec<QueueRow> = (1..=100)
        .map(|id| tracked_row(id, QueueState::Running, QueuePhase::Transferring, id))
        .collect();
    queue.set_rows(subset);
    for id in 1..=50 {
        assert!(queue.remove(id));
    }
    assert_eq!(
        queue.retained_sample_ids(),
        50,
        "removed rows keep no sample maps"
    );
}

fn plans(ids: &[u64], transfers: Vec<PlannedTransfer>) -> Vec<RetryPlan> {
    ids.iter()
        .zip(transfers)
        .map(|(id, transfer)| RetryPlan {
            id: *id,
            direction: Direction::Upload,
            transfer,
            owner: None,
            host: "alpha".to_string(),
            destination: Destination::new("/remote"),
        })
        .collect()
}

/// Retry plans stay bounded and are cleared with the rows they belong to.
#[test]
fn retry_plans_stays_bounded() {
    let mut tab = FilesTab::from_settings(&Default::default());
    let count = RETRY_PLANS_MAX * 4;
    let transfers: Vec<PlannedTransfer> = (0..count)
        .map(|index| PlannedTransfer {
            source: format!("/local/file-{index}.bin"),
            destination: format!("/remote/file-{index}.bin"),
            is_folder: false,
            files: None,
        })
        .collect();
    let ids = tab.enqueue_ids(transfers.clone());
    assert_eq!(ids.len(), count);
    tab.remember_retry_plans(plans(&ids, transfers));
    assert!(
        tab.retry_plans.len() <= RETRY_PLANS_MAX,
        "retry plans grew to {} entries for {count} transfers",
        tab.retry_plans.len()
    );

    // Clear done drops the rows and their plans.
    for row in tab.queue.rows_mut() {
        row.state = QueueState::Done;
    }
    let cleared = tab.clear_done_ids();
    assert_eq!(cleared.len(), count);
    assert!(
        tab.retry_plans.is_empty(),
        "Clear done released the retry plans"
    );

    // Forgetting a live row releases its plan.
    let two: Vec<PlannedTransfer> = (0..2)
        .map(|index| PlannedTransfer {
            source: format!("/local/two-{index}.bin"),
            destination: format!("/remote/two-{index}.bin"),
            is_folder: false,
            files: None,
        })
        .collect();
    let ids = tab.enqueue_ids(two.clone());
    tab.remember_retry_plans(plans(&ids, two));
    assert_eq!(tab.retry_plans.len(), 2);
    assert!(tab.queue.remove(ids[0]));
    tab.prune_retry_plans();
    assert_eq!(tab.retry_plans.len(), 1, "a forgotten row loses its plan");
    assert!(
        tab.retry_plan_for(ids[1]).is_some(),
        "the live row keeps its plan"
    );
}

/// Merging a snapshot costs in proportion to its rows: twice the rows, about
/// twice the time, and not four times.
#[test]
fn merging_a_snapshot_is_linear_in_its_rows() {
    let cost = |count: u64| -> Duration {
        let rows: Vec<QueueRow> = (1..=count)
            .map(|id| QueueRow {
                id,
                name: "file.bin".to_string(),
                done: 0,
                total: 1,
                state: QueueState::Queued,
                ascii: false,
                note: None,
                host: None,
                details: None,
            })
            .collect();
        let mut queue = TransferQueue::default();
        queue.merge(rows.clone());
        (0..5)
            .map(|_| {
                let snapshot = rows.clone();
                let started = Instant::now();
                queue.merge(snapshot);
                started.elapsed()
            })
            .min()
            .expect("five runs")
    };
    let (small, large) = (cost(8_000), cost(32_000));
    assert!(
        large < small * 9,
        "4x the rows took {large:?} against {small:?}"
    );
}
