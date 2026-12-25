//! The queue worker in **SCP mode** (`QueueWorker::start_scp`): the plan runs
//! file by file over exec channels against the streaming test server, a
//! missing source is a refusal, and a failed row says SCP cannot resume.

#![cfg(unix)]

#[path = "../../emuterra-core/tests/support/scp_fixture.rs"]
mod scp_fixture;

use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_core::transfer::Direction;
use emuterra_ui::queue_worker::{QueueEvent, QueuePlan, QueueRequest, QueueWorker};
use emuterra_ui::transfer_queue::{PlannedTransfer, QueueRow, QueueState};
use scp_fixture::fixture;

fn wait_idle(worker: &mut QueueWorker) -> (Vec<QueueEvent>, Vec<QueueRow>) {
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut events = Vec::new();
    let mut rows = Vec::new();
    while Instant::now() < deadline {
        for event in worker.drain() {
            match &event {
                QueueEvent::Rows(r) => rows = r.clone(),
                QueueEvent::Idle => {
                    events.push(event);
                    return (events, rows);
                }
                _ => {}
            }
            events.push(event);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the SCP queue did not go idle: {events:?}");
}

#[test]
fn the_scp_queue_uploads_downloads_and_refuses() {
    let f = fixture("queue-scp");
    let local = f.root.parent().unwrap().join("local");
    std::fs::create_dir_all(&local).unwrap();
    std::fs::write(local.join("a.bin"), vec![1u8; 50_000]).unwrap();
    let remote = f.root.to_str().unwrap().to_string();
    let mut worker = QueueWorker::start_scp(
        Arc::new(f.channels.clone()),
        emuterra_session::Settings::default(),
    );
    let planned = |source: String, destination: String| PlannedTransfer {
        source,
        destination,
        is_folder: false,
        files: None,
    };
    assert!(worker.send(QueueRequest::Enqueue(QueuePlan {
        planned: vec![1, 2],
        direction: Direction::Upload,
        transfers: vec![
            planned(
                local.join("a.bin").to_string_lossy().into_owned(),
                format!("{remote}/a.bin")
            ),
            planned(
                local.join("nope").to_string_lossy().into_owned(),
                format!("{remote}/nope")
            ),
        ],
        conflict: emuterra_core::transfer::ConflictRule::Overwrite,
    })));
    let (events, rows) = wait_idle(&mut worker);
    assert!(events
        .iter()
        .any(|e| matches!(e, QueueEvent::Refused { planned: 2, .. })));
    assert!(events
        .iter()
        .any(|e| matches!(e, QueueEvent::Taken(ids) if ids == &vec![1])));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].state, QueueState::Done, "{rows:?}");
    assert_eq!(
        std::fs::metadata(f.root.join("a.bin")).unwrap().len(),
        50_000
    );

    // Download it.
    assert!(worker.send(QueueRequest::Enqueue(QueuePlan {
        planned: vec![3],
        direction: Direction::Download,
        transfers: vec![planned(
            format!("{remote}/a.bin"),
            local.join("down.bin").to_string_lossy().into_owned()
        )],
        conflict: emuterra_core::transfer::ConflictRule::Overwrite,
    })));
    let (_events, rows) = wait_idle(&mut worker);
    assert!(rows.iter().all(|r| r.state == QueueState::Done), "{rows:?}");
    assert_eq!(
        std::fs::metadata(local.join("down.bin")).unwrap().len(),
        50_000
    );
    // An upload into a folder that is not there fails, and the row says SCP
    // cannot resume.
    assert!(worker.send(QueueRequest::Enqueue(QueuePlan {
        planned: vec![4],
        direction: Direction::Upload,
        transfers: vec![planned(
            local.join("a.bin").to_string_lossy().into_owned(),
            format!("{remote}/no-such-dir/x.bin")
        )],
        conflict: emuterra_core::transfer::ConflictRule::Overwrite,
    })));
    let (_events, rows) = wait_idle(&mut worker);
    let failed = rows
        .iter()
        .find(|r| r.state == QueueState::Failed)
        .expect("the upload into a missing folder fails");
    assert!(
        failed
            .note
            .as_deref()
            .is_some_and(|note| note.contains("SCP cannot resume")),
        "{failed:?}"
    );
    worker.stop();
}

#[test]
fn scp_queue_applies_one_conflict_rule_to_every_row_in_a_batch() {
    let f = fixture("queue-scp-conflict-batch");
    let local = f.root.parent().unwrap().join("local");
    std::fs::create_dir_all(&local).unwrap();
    std::fs::write(local.join("a.bin"), b"new-a").unwrap();
    std::fs::write(local.join("b.bin"), b"new-b").unwrap();
    std::fs::write(f.root.join("a.bin"), b"old-a").unwrap();
    std::fs::write(f.root.join("b.bin"), b"old-b").unwrap();
    let remote = f.root.to_str().unwrap().to_string();
    let transfers = ["a.bin", "b.bin"]
        .into_iter()
        .map(|name| PlannedTransfer {
            source: local.join(name).to_string_lossy().into_owned(),
            destination: format!("{remote}/{name}"),
            is_folder: false,
            files: None,
        })
        .collect();
    let mut worker = QueueWorker::start_scp(
        Arc::new(f.channels.clone()),
        emuterra_session::Settings::default(),
    );
    assert!(worker.send(QueueRequest::Enqueue(QueuePlan {
        planned: vec![11, 12],
        direction: Direction::Upload,
        transfers,
        conflict: emuterra_core::transfer::ConflictRule::Skip,
    })));
    let (_events, rows) = wait_idle(&mut worker);
    assert!(
        rows.iter().all(|row| row.state == QueueState::Done),
        "{rows:?}"
    );
    assert_eq!(std::fs::read(f.root.join("a.bin")).unwrap(), b"old-a");
    assert_eq!(std::fs::read(f.root.join("b.bin")).unwrap(), b"old-b");
    worker.stop();
}

#[test]
fn cancel_stops_the_running_scp_file_and_leaves_only_the_part_file() {
    let f = fixture("queue-scp-cancel");
    let local = f.root.parent().unwrap().join("local");
    std::fs::create_dir_all(&local).unwrap();
    // A sparse 512 MiB file: it cannot finish before the cancel arrives.
    let big = std::fs::File::create(local.join("big.bin")).unwrap();
    big.set_len(512 * 1024 * 1024).unwrap();
    drop(big);
    let remote = f.root.to_str().unwrap().to_string();
    let mut worker = QueueWorker::start_scp(
        Arc::new(f.channels.clone()),
        emuterra_session::Settings::default(),
    );
    assert!(worker.send(QueueRequest::Enqueue(QueuePlan {
        planned: vec![1],
        direction: Direction::Upload,
        transfers: vec![PlannedTransfer {
            source: local.join("big.bin").to_string_lossy().into_owned(),
            destination: format!("{remote}/big.bin"),
            is_folder: false,
            files: None,
        }],
        conflict: emuterra_core::transfer::ConflictRule::Overwrite,
    })));
    // Wait for the row to run, then cancel it.
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut running = None;
    while running.is_none() && Instant::now() < deadline {
        for event in worker.drain() {
            if let QueueEvent::Rows(rows) = event {
                running = rows
                    .iter()
                    .find(|r| r.state == QueueState::Running)
                    .map(|r| r.id);
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let id = running.expect("the row ran");
    assert!(worker.send(QueueRequest::Cancel(id)));
    let (_events, rows) = wait_idle(&mut worker);
    assert_eq!(rows[0].state, QueueState::Cancelled, "{rows:?}");
    assert!(
        !f.root.join("big.bin").exists(),
        "the final name is not made"
    );
    let left: Vec<String> = std::fs::read_dir(&f.root)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        left.iter().all(|n| n.starts_with("big.bin.emuterra-part-")),
        "{left:?}"
    );
    worker.stop();
}

/// Enqueues a sparse 512 MiB upload and returns the worker, its id and the
/// remote folder.
fn start_big(name: &str) -> (scp_fixture::Fixture, QueueWorker, u64) {
    let f = fixture(name);
    let local = f.root.parent().unwrap().join("local");
    std::fs::create_dir_all(&local).unwrap();
    let big = std::fs::File::create(local.join("big.bin")).unwrap();
    big.set_len(512 * 1024 * 1024).unwrap();
    drop(big);
    let remote = f.root.to_str().unwrap().to_string();
    let mut worker = QueueWorker::start_scp(
        Arc::new(f.channels.clone()),
        emuterra_session::Settings::default(),
    );
    assert!(worker.send(QueueRequest::Enqueue(QueuePlan {
        planned: vec![1],
        direction: Direction::Upload,
        transfers: vec![PlannedTransfer {
            source: local.join("big.bin").to_string_lossy().into_owned(),
            destination: format!("{remote}/big.bin"),
            is_folder: false,
            files: None,
        }],
        conflict: emuterra_core::transfer::ConflictRule::Overwrite,
    })));
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut running = None;
    while running.is_none() && Instant::now() < deadline {
        for event in worker.drain() {
            if let QueueEvent::Rows(rows) = event {
                running = rows
                    .iter()
                    .find(|r| r.state == QueueState::Running)
                    .map(|r| r.id);
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let id = running.expect("the row ran");
    (f, worker, id)
}

#[test]
fn a_running_scp_file_reports_its_bytes_before_the_end() {
    let (_f, mut worker, _id) = start_big("queue-scp-progress");
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut seen = Vec::new();
    while seen.len() < 2 && Instant::now() < deadline {
        for event in worker.drain() {
            if let QueueEvent::Rows(rows) = event {
                if let Some(r) = rows.iter().find(|r| r.state == QueueState::Running) {
                    if r.done > 0 && seen.last() != Some(&r.done) {
                        seen.push(r.done);
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        seen.len() >= 2 && seen.windows(2).all(|w| w[0] < w[1]),
        "{seen:?}"
    );
    assert!(seen.iter().all(|done| *done < 512 * 1024 * 1024));
    worker.stop();
}

#[test]
fn pause_stops_the_running_scp_file_and_resume_starts_it_from_byte_zero() {
    let (f, mut worker, id) = start_big("queue-scp-pause");
    assert!(worker.send(QueueRequest::Pause(id)));
    let (_events, rows) = wait_idle(&mut worker);
    assert_eq!(rows[0].state, QueueState::Paused, "{rows:?}");
    assert_eq!(rows[0].done, 0);
    assert!(
        rows[0]
            .note
            .as_deref()
            .is_some_and(|n| n.contains("starts again from the beginning")),
        "{rows:?}"
    );
    assert!(!f.root.join("big.bin").exists());
    // Resume re-queues it: the row runs again from the start.
    assert!(worker.send(QueueRequest::Resume(id)));
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut ran_again = false;
    while !ran_again && Instant::now() < deadline {
        for event in worker.drain() {
            if let QueueEvent::Rows(rows) = event {
                ran_again |= rows.iter().any(|r| r.state == QueueState::Running);
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(ran_again);
    worker.stop();
}
