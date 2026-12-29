//! The **steerable runner** — the window's queue drives the engine it owns.
//!
//! ## What is under test
//!
//! Three claims, and each of them is about the **journal** — the one file
//! the CLI's `emt transfer ls` and `emt transfer resume` read:
//!
//! * a task **paused in the window** is paused **for everybody**: the journal
//!   says `Paused`, and a paused task is one a resume offers;
//! * the queue **leaves a record when the window is killed**: the journal
//!   file holds the task **while the transfer is still running**, and not
//!   only when the run ends;
//! * the queue and `emt transfer ls` **agree** — the queue's rows and
//!   the journal's tasks are one answer.
//!
//! ## The fixture
//!
//! **No host**, no `~/.ssh` and no network beyond the loopback.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_core::host_key::{KnownHostsVerifier, NoDecider};
use emuterra_core::transfer::{
    Direction, RemoteWay, TransferFile, TransferRequest, TransferRunner,
};
use emuterra_session::Settings;
use emuterra_sshconf::ResolvedHost;
use emuterra_sshcore::test_support::{
    ed25519_key, spawn, write_fixture, LatencyRelay, ServerOptions, SubsystemHandler,
    SubsystemRequest, TestServerHandle,
};
use emuterra_sshcore::NoPassword;
use emuterra_sshfs::test_server::{Faults, TestServer};
use emuterra_sshfs::RemotePath;
use emuterra_transfer::engine::FileState;
use emuterra_transfer::journal::{Journal, JournalState};
use emuterra_transfer::verify::Verify;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The alias the fixture's configuration uses.
const ALIAS: &str = "fixture";

/// The directory the SFTP server serves.
const SERVED: &str = "srv";

/// The handler that serves the **SFTP server** over the channel's stream.
fn sftp_handler(
    root: PathBuf,
    stats: Arc<std::sync::Mutex<Vec<Arc<emuterra_sshfs::test_server::Stats>>>>,
) -> SubsystemHandler {
    Arc::new(move |request: SubsystemRequest| {
        let root = root.clone();
        let stats = Arc::clone(&stats);
        tokio::spawn(async move {
            let server = TestServer::new(root, Faults::default());
            stats
                .lock()
                .expect("the server stats lock")
                .push(server.stats());
            server.serve(request.stream).await;
        });
    })
}

/// Everything one test needs: the server, the files and the runtime.
struct Harness {
    #[allow(dead_code, reason = "the runtime has to be kept alive with the server")]
    runtime: Runtime,
    #[allow(dead_code, reason = "the server has to be kept alive with the runtime")]
    server: TestServerHandle,
    /// The relay in front of the server — the **link** of a slow network.
    #[allow(dead_code, reason = "the relay has to be kept alive with the server")]
    relay: Option<LatencyRelay>,
    dir: PathBuf,
    config: PathBuf,
    stats: Arc<std::sync::Mutex<Vec<Arc<emuterra_sshfs::test_server::Stats>>>>,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Raises the fixture server and writes its files.
fn harness() -> Harness {
    harness_over(None)
}

/// Raises the fixture server **behind a relay** — a link with a round trip.
///
/// The relay is the delay of a WAN link: the client talks to the relay and
/// the relay talks to the server, and every round trip pays the delay twice.
fn slow_harness(one_way: Duration) -> Harness {
    harness_over(Some(one_way))
}

/// The fixture, with or without a relay in front of it.
fn harness_over(one_way: Option<Duration>) -> Harness {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let runtime = Runtime::new().expect("a runtime");
    let dir = std::env::temp_dir().join(format!(
        "emuterra-core-queue-6-19-{}-{:?}-{}",
        std::process::id(),
        std::thread::current().id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the directory of the test");

    let root = dir.join("served");
    std::fs::create_dir_all(root.join(SERVED)).expect("the served directory");

    let listener = runtime.block_on(async {
        TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("a listener on the loopback")
    });
    let port = listener.local_addr().expect("the address").port();

    // The relay sits **in front** of the server, and the fixture's
    // configuration points at the relay: the client pays the delay.
    let relay = one_way.map(|delay| {
        runtime
            .block_on(LatencyRelay::start(port, delay))
            .expect("the relay")
    });
    let client_port = relay.as_ref().map(|relay| relay.port()).unwrap_or(port);

    let host = ed25519_key();
    let client = ed25519_key();
    let stats = Arc::new(std::sync::Mutex::new(Vec::new()));
    let files =
        write_fixture(&dir, client_port, "tester", &host, &client).expect("the fixture's files");
    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key: host.clone(),
            authorized_keys: vec![client.public_key().clone()],
            subsystem: Some(sftp_handler(root.clone(), Arc::clone(&stats))),
            ..Default::default()
        },
        listener,
    ));

    Harness {
        runtime,
        server,
        relay,
        dir,
        config: files.session_config,
        stats,
    }
}

/// The host as the config resolves it.
fn resolve(config: &Path) -> ResolvedHost {
    let parsed = emuterra_sshconf::IncludeLoader::parse(config).0;
    emuterra_sshconf::resolve(&parsed, ALIAS)
}

/// The settings of the test: the schema's own defaults, and a journal that
/// is written **every time** — the interval is the product's, and the test
/// asks about the record, not about the interval.
fn settings() -> Settings {
    let mut settings = Settings::default();
    settings
        .set("transfer.adaptive.enabled", "false")
        .expect("the key is in the schema");
    settings
        .set("transfer.chunk_size_kb", "256")
        .expect("the key is in the schema");
    // The journal's **interval** — the shortest time between two writes —
    // is the schema's own, and the schema's **minimum** is 100 ms.
    settings
        .set("transfer.journal_interval_ms", "100")
        .expect("the key is in the schema");
    settings
}

/// The bytes of a file.
fn content(size: usize) -> Vec<u8> {
    (0..size).map(|index| (index % 251) as u8).collect()
}

/// The runner over the fixture's channel.
fn runner(
    harness: &Harness,
    settings: &Settings,
    journal: &Path,
) -> TransferRunner<emuterra_core::transfer::SftpStream> {
    let resolved = resolve(&harness.config);
    let stream = emuterra_core::transfer::open_channel(
        &resolved,
        Box::new(NoPassword),
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        settings,
    )
    .expect("the SFTP channel opens");
    TransferRunner::new(settings, stream)
        .expect("the runner")
        .with_journal(journal)
}

/// One upload of a file of the test's own making.
fn request(local: PathBuf, remote: &str, size: u64) -> TransferRequest {
    TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction: Direction::Upload,
        files: vec![TransferFile {
            local,
            remote: RemotePath::new(format!("/{SERVED}/{remote}").into_bytes()),
            size,
            mtime: 0,
        }],
        trees: Vec::new(),
        verify: Verify::Length,
    }
}

/// A task **paused in the window** is paused **for everybody**.
///
/// The window's queue pauses a task; the **journal** says so, and the
/// journal is the file the CLI's `emt transfer ls` reads — so the two
/// are one answer, and a resume offers the task.
#[test]
fn a_task_paused_in_the_window_is_paused_for_everybody() {
    let harness = harness();
    let settings = settings();
    let journal_path = harness.dir.join("transfers.json");

    let local = harness.dir.join("up.bin");
    let bytes = content(4096);
    std::fs::write(&local, &bytes).expect("the local file");

    let mut runner = runner(&harness, &settings, &journal_path);
    let ids = runner.enqueue(&request(local, "paused.bin", bytes.len() as u64));
    assert_eq!(ids.len(), 1, "one task was queued");

    // The person pauses it in the window.
    assert!(runner.pause_task(ids[0]), "the task was paused");

    // State changes are written immediately; only progress snapshots use
    // the journal interval.

    // The **journal** — the one file the CLI reads — says *paused*.
    let journal = runner.journal();
    assert_eq!(journal.tasks().len(), 1);
    assert_eq!(
        journal.tasks()[0].state,
        JournalState::Paused,
        "the journal says the task is paused"
    );
    assert!(
        journal.tasks()[0].state.is_resumable(),
        "and a paused task is one a resume offers"
    );

    // And the **file** says it too: the record a killed window leaves
    // behind is on the disk, not only in the runner's memory.
    let on_disk = emuterra_transfer::journal::load(&journal_path, std::time::SystemTime::now())
        .expect("the journal file reads");
    assert_eq!(on_disk.tasks().len(), 1);
    assert_eq!(
        on_disk.tasks()[0].state,
        JournalState::Paused,
        "the file on the disk says the task is paused"
    );
}

/// The queue **leaves a record when the window is killed**.
///
/// The journal used to be written **only when a run ended**, so the file
/// held the final states and `emt transfer resume` found nothing in
/// every real scenario. The record is written **while** the queue lives now
/// — and a task that is waiting is a task a resume offers.
#[test]
fn the_queue_leaves_a_record_when_the_window_is_killed() {
    let harness = harness();
    let settings = settings();
    let journal_path = harness.dir.join("transfers.json");

    let local = harness.dir.join("up.bin");
    let bytes = content(4096);
    std::fs::write(&local, &bytes).expect("the local file");

    let mut runner = runner(&harness, &settings, &journal_path);
    runner.enqueue(&request(local, "killed.bin", bytes.len() as u64));

    // **No** run: the window is killed here, with the task still queued.
    let on_disk = emuterra_transfer::journal::load(&journal_path, std::time::SystemTime::now())
        .expect("the journal file reads");
    assert_eq!(
        on_disk.tasks().len(),
        1,
        "the record of the queued task is on the disk, before any run ended"
    );
    assert!(
        on_disk.tasks()[0].state.is_resumable(),
        "and it is offered for a resume: {:?}",
        on_disk.tasks()[0].state
    );
}

/// An idle worker can write an empty snapshot before it receives its first
/// enqueue. The first task still has to replace that snapshot immediately,
/// even while the journal interval is open.
#[test]
fn an_enqueue_is_written_after_an_empty_idle_snapshot() {
    let harness = harness();
    let mut settings = settings();
    settings
        .set("transfer.journal_interval_ms", "60000")
        .expect("the key is in the schema");
    let journal_path = harness.dir.join("transfers.json");

    let local = harness.dir.join("up.bin");
    let bytes = content(4096);
    std::fs::write(&local, &bytes).expect("the local file");

    let mut runner = runner(&harness, &settings, &journal_path);
    assert!(
        !runner.step_one(Instant::now()),
        "an empty worker step has no pending work"
    );
    assert!(
        emuterra_transfer::journal::load(&journal_path, std::time::SystemTime::now())
            .expect("the empty journal reads")
            .tasks()
            .is_empty(),
        "the idle snapshot starts empty"
    );

    runner.enqueue(&request(local, "first-task.bin", bytes.len() as u64));
    let journal = emuterra_transfer::journal::load(&journal_path, std::time::SystemTime::now())
        .expect("the journal file reads");
    assert_eq!(
        journal.tasks().len(),
        1,
        "the first enqueue replaces the idle snapshot before the interval: {:?}",
        journal.tasks()
    );

    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    while runner.step_one(Instant::now()) {
        assert!(Instant::now() < deadline, "the queued transfer finishes");
    }
    let journal = emuterra_transfer::journal::load(&journal_path, std::time::SystemTime::now())
        .expect("the completed journal reads");
    assert_eq!(
        journal.tasks()[0].state,
        JournalState::Done,
        "the queue flushes its final state without waiting for the interval"
    );
}

/// A batch transfer publishes acknowledged chunk progress while it is still
/// running, so a second process can read the journal before the final flush.
#[test]
fn a_batch_run_persists_partial_progress_while_it_is_running() {
    let harness = slow_harness(Duration::from_millis(40));
    let mut settings = parallel_settings(1, 1);
    settings
        .set("transfer.journal_interval_ms", "100")
        .expect("the journal interval is configurable");
    let journal_path = harness.dir.join("live-progress.json");
    let local = harness.dir.join("live-progress.bin");
    let bytes = content(8 * 1024 * 1024);
    std::fs::write(&local, &bytes).expect("the local file");

    let mut runner = runner_over_lanes(&harness, &settings, &journal_path);
    let observed = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reader = {
        let path = journal_path.clone();
        let observed = Arc::clone(&observed);
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                if let Ok(journal) =
                    emuterra_transfer::journal::load(&path, std::time::SystemTime::now())
                {
                    for task in journal.tasks() {
                        if task.state == JournalState::Running {
                            observed
                                .fetch_max(task.done_bytes(), std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        })
    };

    let report = runner.run(&request(local, "live-progress.bin", bytes.len() as u64));
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    reader.join().expect("the journal reader exits");

    assert!(report.all_done(), "the transfer completes: {report:?}");
    assert!(
        observed.load(std::sync::atomic::Ordering::Relaxed) > 0,
        "a second reader sees acknowledged bytes in the running journal row"
    );
    let journal = emuterra_transfer::journal::load(&journal_path, std::time::SystemTime::now())
        .expect("the completed journal is readable");
    let task = journal.tasks().first().expect("the row remains journaled");
    assert_eq!(
        task.phase,
        emuterra_transfer::journal::JournalPhase::Transferring
    );
    assert_eq!(task.phase_done, bytes.len() as u64);
    assert_eq!(task.phase_total, bytes.len() as u64);
}

/// Pipelined verification stops at the known file boundary rather than
/// sending a full 32-request window for a tiny file.
#[test]
fn remote_hash_reads_only_the_known_small_file_length() {
    let harness = harness();
    let settings = parallel_settings(1, 1);
    let journal_path = harness.dir.join("small-verified.json");
    let local = harness.dir.join("small-verified.bin");
    let bytes = content(1024);
    std::fs::write(&local, &bytes).expect("the local file");

    let mut transfer = request(local, "small-verified.bin", bytes.len() as u64);
    transfer.verify = Verify::Full;
    let mut runner = runner_over_lanes(&harness, &settings, &journal_path);
    let report = runner.run(&transfer);

    assert!(
        report.all_done(),
        "the verified transfer completes: {report:?}"
    );
    let reads = harness
        .stats
        .lock()
        .expect("the server stats lock")
        .iter()
        .map(|stats| stats.reads.load(std::sync::atomic::Ordering::SeqCst))
        .sum::<usize>();
    assert_eq!(
        reads, 1,
        "the verifier reads the one KiB file once instead of issuing out-of-range reads"
    );
}

/// Full verification reads the remote file back through a bounded SFTP
/// pipeline; it must not wait for one network round trip per request.
#[test]
fn full_remote_verification_pipelines_readback_requests() {
    let one_way = Duration::from_millis(40);
    let harness = slow_harness(one_way);
    let mut settings = parallel_settings(1, 1);
    settings
        .set("transfer.chunk_size_kb", "4096")
        .expect("the chunk size is configurable");
    settings
        .set("transfer.timeout.stall_ms", "60000")
        .expect("the fixture's measured transfer has a bounded stall window");
    let journal_path = harness.dir.join("verified.json");
    let local = harness.dir.join("verified.bin");
    let bytes = content(4 * 1024 * 1024);
    std::fs::write(&local, &bytes).expect("the local file");

    let mut runner = runner_over_lanes(&harness, &settings, &journal_path);
    let mut transfer = request(local, "verified.bin", bytes.len() as u64);
    transfer.verify = Verify::Full;
    let started = Instant::now();
    let report = runner.run(&transfer);
    let elapsed = started.elapsed();

    assert!(
        report.all_done(),
        "the verified transfer completes: {report:?}"
    );
    assert!(
        elapsed < Duration::from_secs(5),
        "full verification completes in bounded pipeline time ({elapsed:?}), not one RTT per read"
    );
}

/// The queue and `emt transfer ls` **agree** — the **journal** is the
/// one answer.
#[test]
fn the_queue_and_transfer_ls_agree() {
    let harness = harness();
    let settings = settings();
    let journal_path = harness.dir.join("transfers.json");

    let local = harness.dir.join("up.bin");
    let bytes = content(4096);
    std::fs::write(&local, &bytes).expect("the local file");

    let mut runner = runner(&harness, &settings, &journal_path);
    let ids = runner.enqueue(&request(local, "agree.bin", bytes.len() as u64));
    assert!(runner.pause_task(ids[0]));

    // The **queue's** rows — the engine's own snapshot — and the **journal's**
    // tasks: one answer, two readers.
    let snapshot = runner.snapshot();
    assert_eq!(snapshot.len(), 1, "the queue holds one task");
    let journal = runner.journal();
    assert_eq!(journal.tasks().len(), 1, "and the journal holds one task");
    assert_eq!(
        snapshot[0].source,
        journal.tasks()[0].local,
        "the two name the same file: {} and {}",
        snapshot[0].source,
        journal.tasks()[0].local
    );
    assert_eq!(
        journal.tasks()[0].state,
        JournalState::Paused,
        "and the state is the one the window put there"
    );
}

/// Cancelling **one** task leaves the others alone.
#[test]
fn cancel_one_leaves_the_others() {
    let harness = harness();
    let settings = settings();
    let journal_path = harness.dir.join("transfers.json");

    let local = harness.dir.join("up.bin");
    let bytes = content(4096);
    std::fs::write(&local, &bytes).expect("the local file");

    let mut runner = runner(&harness, &settings, &journal_path);
    let mut request = request(local.clone(), "one.bin", bytes.len() as u64);
    request.files.push(TransferFile {
        local: local.clone(),
        remote: RemotePath::new(format!("/{SERVED}/two.bin").into_bytes()),
        size: bytes.len() as u64,
        mtime: 0,
    });
    let ids = runner.enqueue(&request);
    assert_eq!(ids.len(), 2, "two tasks were queued");

    assert!(runner.cancel_task(ids[0]), "the first was cancelled");
    let snapshot = runner.snapshot();
    assert!(
        matches!(
            snapshot[0].state,
            emuterra_transfer::engine::FileState::Cancelled
        ),
        "the first task is cancelled"
    );
    assert!(
        !matches!(
            snapshot[1].state,
            emuterra_transfer::engine::FileState::Cancelled
        ),
        "and the other one is exactly as it was"
    );
}

/// The journal file as a restarted program reads it.
fn journal_on_disk(path: &std::path::Path) -> emuterra_transfer::journal::Journal {
    let bytes = std::fs::read(path).expect("the journal file");
    emuterra_transfer::journal::Journal::from_bytes(&bytes).expect("the journal parses")
}

/// A cancelled task that is **removed** leaves the queue and the journal for
/// good: a new enqueue shows only the new task, and the file a restarted
/// window (and `emt transfer ls`) reads does not hold the removed one.
#[test]
fn a_removed_cancelled_task_does_not_come_back() {
    let harness = harness();
    let settings = settings();
    let journal_path = harness.dir.join("transfers.json");

    let local = harness.dir.join("up.bin");
    let bytes = content(4096);
    std::fs::write(&local, &bytes).expect("the local file");

    let mut runner = runner(&harness, &settings, &journal_path);
    let ids = runner.enqueue(&request(local.clone(), "gone.bin", bytes.len() as u64));
    assert!(runner.cancel_task(ids[0]));
    assert_eq!(journal_on_disk(&journal_path).tasks().len(), 1);

    assert!(
        runner.forget_task(ids[0]),
        "a cancelled task can be removed"
    );
    assert!(runner.snapshot().is_empty(), "the queue no longer holds it");
    assert!(
        journal_on_disk(&journal_path).tasks().is_empty(),
        "and the journal on disk no longer holds it"
    );

    let fresh = runner.enqueue(&request(local, "new.bin", bytes.len() as u64));
    let snapshot = runner.snapshot();
    assert_eq!(snapshot.len(), 1, "only the new task: {snapshot:?}");
    assert_eq!(snapshot[0].id, fresh[0]);
    let on_disk = journal_on_disk(&journal_path);
    assert_eq!(
        on_disk.tasks().len(),
        1,
        "the restart sees only the new task"
    );
    assert!(on_disk.tasks()[0].remote.ends_with("new.bin"));
}

/// A task that is still moving cannot be removed — Cancel is the way.
#[test]
fn a_live_task_is_not_removed() {
    let harness = harness();
    let settings = settings();
    let journal_path = harness.dir.join("transfers.json");
    let local = harness.dir.join("up.bin");
    let bytes = content(4096);
    std::fs::write(&local, &bytes).expect("the local file");
    let mut runner = runner(&harness, &settings, &journal_path);
    let ids = runner.enqueue(&request(local, "live.bin", bytes.len() as u64));
    assert!(!runner.forget_task(ids[0]));
    assert_eq!(runner.snapshot().len(), 1);
}

// ---------------------------------------------------------------------------
// The journal of **several** writers
// ---------------------------------------------------------------------------

/// A request with **this** host's store key as its target.
///
/// The journal is the file of **every** host that shares it, and the merge
/// is keyed by the target the request carries — so a test of two hosts must
/// name the two targets, and a test of two sessions of one host must name
/// one target twice.
fn request_to(local: PathBuf, remote: &str, size: u64, target: &str) -> TransferRequest {
    let mut request = request(local, remote, size);
    request.target = target.to_string();
    request
}

/// The **journal** of both hosts, written by both of them **at the same
/// time**.
///
/// The read-merge-write used to hold the process lock only around the
/// **read**: two workers could read the same old journal and write `A+old`
/// and `B+old`, and the last writer deleted the other's current recovery
/// record — atomic replacement makes the file whole, it does not make the
/// merge one.
#[test]
fn two_hosts_writing_the_journal_at_the_same_time_keep_both_records() {
    const ROUNDS: usize = 40;
    const SIZE: usize = 4096;
    let first = harness();
    let second = harness();
    let settings = settings();
    // **One** journal file, **two** hosts — the two fixture servers answer
    // to two store keys, and every writer shares the one file.
    let journal = first.dir.join("transfers.json");
    let start = Arc::new(std::sync::Barrier::new(2));

    let mut writers = Vec::new();
    for (index, (dir, config)) in [(&first.dir, &first.config), (&second.dir, &second.config)]
        .into_iter()
        .enumerate()
    {
        let start = Arc::clone(&start);
        let dir = dir.clone();
        let config = config.clone();
        let journal = journal.clone();
        let settings = settings.clone();
        let target = format!("root@192.0.2.{}:22", index + 10);
        writers.push(
            std::thread::Builder::new()
                .name(format!("journal-writer-{index}"))
                .spawn(move || {
                    // The runner is **this thread's**: it rides its own
                    // channel to its own server, and the other thread's
                    // writer is a stranger to it — exactly the two-host
                    // shape of the window's per-host workers.
                    let resolved = resolve(&config);
                    let stream = emuterra_core::transfer::open_channel(
                        &resolved,
                        Box::new(NoPassword),
                        Arc::new(KnownHostsVerifier::new(
                            &resolved,
                            true,
                            Arc::new(NoDecider),
                        )),
                        &settings,
                    )
                    .expect("the SFTP channel opens");
                    let mut runner = TransferRunner::new(&settings, stream)
                        .expect("the runner")
                        .with_journal(&journal);
                    for round in 0..ROUNDS {
                        let name = format!("host{}-{round}.bin", index + 10);
                        let local = dir.join(&name);
                        std::fs::write(&local, content(SIZE)).expect("the local file");
                        start.wait();
                        assert_eq!(
                            runner
                                .enqueue(&request_to(local, &name, SIZE as u64, &target,))
                                .len(),
                            1,
                            "the task is queued"
                        );
                        let deadline = Instant::now() + Duration::from_secs(120);
                        loop {
                            let step_started = Instant::now();
                            let busy = runner.step_one(Instant::now());
                            assert!(
                                step_started.elapsed() < Duration::from_secs(1),
                                "a runner sharing the journal must not stall on a save"
                            );
                            if !busy {
                                break;
                            }
                            assert!(Instant::now() < deadline, "the run of {name} finishes");
                        }
                    }
                })
                .expect("the writer thread"),
        );
    }
    for writer in writers {
        writer.join().expect("the writer finished");
    }

    // Reload and assert **both** hosts' records: every file of every round,
    // with the state the flush left and the bitmap the bytes earned.
    let found = emuterra_transfer::journal::load(&journal, std::time::SystemTime::now())
        .expect("the journal reads");
    let mut seen = std::collections::BTreeSet::new();
    for task in found.tasks() {
        assert!(
            seen.insert((task.target.clone(), task.id.clone())),
            "the journal carries no duplicate record: {} at {}",
            task.id,
            task.target
        );
    }
    for index in 10..12 {
        let dir = if index == 10 { &first.dir } else { &second.dir };
        for round in 0..ROUNDS {
            let name = format!("host{index}-{round}.bin");
            let local = dir.join(&name);
            let id = emuterra_transfer::transfer_id(
                &format!("/{SERVED}/{name}"),
                &local.to_string_lossy(),
            );
            let task = found
                .tasks()
                .iter()
                .find(|task| task.id == id && task.target == format!("root@192.0.2.{index}:22"))
                .unwrap_or_else(|| {
                    panic!(
                        "the journal still carries {id} at host {index}: {} tasks survived of {}\nfirst tasks: {:?}",
                        found.tasks().len(),
                        2 * ROUNDS,
                        found
                            .tasks()
                            .iter()
                            .take(3)
                            .map(|task| (task.id.clone(), task.target.clone()))
                            .collect::<Vec<_>>(),
                    )
                });
            assert_eq!(
                task.state,
                JournalState::Done,
                "the record of {id} is the **flushed** one, not a stale snapshot"
            );
            assert_eq!(
                task.done_bytes(),
                SIZE as u64,
                "the bitmap of {id} says the whole file moved"
            );
        }
    }
    assert_eq!(
        found.tasks().len(),
        2 * ROUNDS,
        "the file is the record of **both** hosts and not of the last writer"
    );
}

/// The journal of a runner with **no** tasks is empty — and that is not a
/// fault.
#[test]
fn a_queue_with_no_tasks_has_an_empty_journal() {
    let harness = harness();
    let settings = settings();
    let journal_path = harness.dir.join("transfers.json");
    let runner = runner(&harness, &settings, &journal_path);
    assert!(runner.journal().tasks().is_empty());
    assert!(runner.snapshot().is_empty());
    let _ = Journal::new();
}

/// **Two sessions of one host** keep their journal records.
///
/// The merge used to treat "every task whose target equals one of my
/// targets" as this worker's own property — but two panes opened for the
/// same host have the same target by definition, so each worker's write
/// erased the other's recovery record even under a perfect transactional
/// lock. Ownership is the **durable operation** — the transfer id inside
/// the connection identity — and never a whole host's task set.
#[test]
fn two_sessions_of_one_host_keep_their_journal_records() {
    let harness = harness();
    let settings = settings();
    let journal_path = harness.dir.join("transfers.json");
    // The **same** connection identity twice — the two panes of one host.
    let target = "tester@192.0.2.10:22";

    let mut first = runner(&harness, &settings, &journal_path);
    let local_a = harness.dir.join("session-a.bin");
    let bytes = content(4096);
    std::fs::write(&local_a, &bytes).expect("the first session's file");
    first.enqueue(&request_to(
        local_a.clone(),
        "session-a.bin",
        bytes.len() as u64,
        target,
    ));

    let mut second = runner(&harness, &settings, &journal_path);
    let local_b = harness.dir.join("session-b.bin");
    std::fs::write(&local_b, &bytes).expect("the second session's file");
    second.enqueue(&request_to(
        local_b.clone(),
        "session-b.bin",
        bytes.len() as u64,
        target,
    ));

    let found = emuterra_transfer::journal::load(&journal_path, std::time::SystemTime::now())
        .expect("the journal reads");
    let expected = |name: &str, local: &Path| {
        emuterra_transfer::transfer_id(&format!("/{SERVED}/{name}"), &local.to_string_lossy())
    };
    assert!(
        found.task(&expected("session-a.bin", &local_a)).is_some(),
        "the first session's record survived the second session's write: {:?}",
        found
            .tasks()
            .iter()
            .map(|task| task.id.clone())
            .collect::<Vec<_>>()
    );
    assert!(
        found.task(&expected("session-b.bin", &local_b)).is_some(),
        "and the second session's own record is there too"
    );

    // The first worker finishes its run **after** the second one wrote:
    // its flush is the truth about its own task and may not drop the
    // other's.
    let deadline = Instant::now() + Duration::from_secs(120);
    while first.step_one(Instant::now()) {
        assert!(
            Instant::now() < deadline,
            "the first session's run finishes"
        );
    }
    let found = emuterra_transfer::journal::load(&journal_path, std::time::SystemTime::now())
        .expect("the journal reads");
    assert_eq!(
        found.tasks().len(),
        2,
        "one host with two workers is two records and not one"
    );
    assert!(
        found.task(&expected("session-b.bin", &local_b)).is_some(),
        "the other session's task is still offered after the first worker's flush"
    );
}

// ---------------------------------------------------------------------------
// The files that move at the same time
// ---------------------------------------------------------------------------

/// The settings of the queue that moves **several** files at once.
///
/// The two numbers are the **floor** and the **ceiling** of the flight: the
/// floor is `transfer.parallel_files` — the number of files the queue starts
/// with — and the ceiling is `transfer.max_files`, the hard limit.
fn parallel_settings(parallel: usize, ceiling: usize) -> Settings {
    let mut settings = Settings::default();
    settings
        .set("transfer.parallel_files", &parallel.to_string())
        .expect("the key is in the schema");
    settings
        .set("transfer.max_files", &ceiling.to_string())
        .expect("the key is in the schema");
    settings
        .set("transfer.chunk_size_kb", "256")
        .expect("the key is in the schema");
    settings
        .set("transfer.journal_interval_ms", "100")
        .expect("the key is in the schema");
    settings
}

/// The runner over **every** channel the settings ask for.
///
/// The channels are the **lanes** of the queue: one file in flight on each of
/// them, so the files move at the same time.
fn runner_over_lanes(
    harness: &Harness,
    settings: &Settings,
    journal: &Path,
) -> TransferRunner<emuterra_core::transfer::SftpStream> {
    let resolved = resolve(&harness.config);
    let way = emuterra_core::transfer::open_remote(
        &resolved,
        Box::new(NoPassword),
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        settings,
        emuterra_core::scp::SftpMode::Sftp,
        false,
    )
    .expect("the remote opens");
    let RemoteWay::Sftp { streams, .. } = way else {
        panic!("the fixture serves SFTP");
    };
    let mut streams = streams.into_iter();
    let first = streams.next().expect("the first channel");
    let mut runner = TransferRunner::new(settings, first).expect("the runner");
    for stream in streams {
        runner.add_lane(stream).expect("the lane opens");
    }
    runner.with_journal(journal)
}

/// A request of **several** files — the queue's own work.
fn request_of(files: Vec<(PathBuf, String, u64)>) -> TransferRequest {
    TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction: Direction::Upload,
        files: files
            .into_iter()
            .map(|(local, remote, size)| TransferFile {
                local,
                remote: RemotePath::new(format!("/{SERVED}/{remote}").into_bytes()),
                size,
                mtime: 0,
            })
            .collect(),
        trees: Vec::new(),
        verify: Verify::Length,
    }
}

/// The **eight small files** of the claim: they are written on this machine
/// and their names are handed to the request.
fn eight_files(harness: &Harness, tag: &str) -> Vec<(PathBuf, String, u64)> {
    let bytes = content(4096);
    (0..8)
        .map(|index| {
            let name = format!("{tag}-{index}.bin");
            let local = harness.dir.join(&name);
            std::fs::write(&local, &bytes).expect("the local file");
            (local, name, bytes.len() as u64)
        })
        .collect()
}

/// One run of the queue over the slow link, **counted**.
#[derive(Debug)]
struct Moved {
    /// The wall clock of the whole run — printed, never asserted. A test
    /// process that runs alongside the rest of the target's tests cannot tell
    /// a queue that overlaps its files from a machine that is busy, and the
    /// two runs of one claim do not happen under the same load.
    span: Duration,
    /// The most files the queue had **moving at one instant**.
    peak: usize,
    /// The most of those that rode **different SFTP channels** at that
    /// instant — which is what makes them move at the same time and not one
    /// after the other on one line.
    peak_channels: usize,
    /// The queue's own sum of the files' times: the time it spent busy,
    /// however many files it spent that time on.
    busy: Duration,
    /// The bytes that reached the served directory.
    landed: u64,
}

impl Moved {
    /// **How many files the run moved at the same time, on average.**
    ///
    /// The queue's own busy time over the span the run took. It is a **ratio
    /// of two measurements of one run on one machine**, and that is the whole
    /// reason it is here: a machine that is three times slower is three times
    /// slower on both sides of the division, so the answer says what the queue
    /// did and not what the suite was doing around it. One file after another
    /// answers `1.0`; three that really move together answer near `3.0`; three
    /// that the transport queues one behind the other fall back toward `1.0`
    /// whatever the wall clock says.
    fn overlap(&self) -> f64 {
        let span = self.span.as_secs_f64();
        if span <= f64::EPSILON {
            return 0.0;
        }
        self.busy.as_secs_f64() / span
    }
}

/// Move the eight files over a link with `one_way` of delay each way, `lanes`
/// files at a time, and count what the queue did.
///
/// The queue is driven the way the **window** drives it — `enqueue`, then one
/// action at a time — because the state between two actions is the
/// measurement: `FileState::Running` names the file that is moving and the
/// channel it moves on, `FileState::Done` how long it took. Nothing here
/// asks the machine how fast it was going.
fn move_eight_files(one_way: Duration, lanes: usize) -> Moved {
    let harness = slow_harness(one_way);
    let settings = parallel_settings(lanes, lanes);
    move_eight_with_settings(&harness, &settings, lanes, one_way)
}

fn move_eight_with_settings(
    harness: &Harness,
    settings: &Settings,
    lanes: usize,
    one_way: Duration,
) -> Moved {
    let journal = harness.dir.join(format!("queue-{lanes}.json"));
    let mut runner = runner_over_lanes(harness, settings, &journal);
    let files = eight_files(harness, &format!("lane{lanes}"));
    let started = Instant::now();
    runner.enqueue(&request_of(files));

    let mut peak = 0usize;
    let mut peak_channels = 0usize;
    // The walk is bounded: a queue that never comes to rest is the failure
    // this row would report as a red, and 240 s is an order of magnitude
    // beyond what the eight files owe the link even one at a time (375 ms a
    // round trip, a few of them a file). It bounds a **hang**; it does not
    // bound a speed.
    let deadline = started + Duration::from_secs(240);
    while runner.step_one(Instant::now()) {
        let mut moving: Vec<usize> = runner
            .snapshot()
            .iter()
            .filter_map(|file| match file.state {
                FileState::Running { channel, .. } => Some(channel),
                _ => None,
            })
            .collect();
        let files_now = moving.len();
        moving.sort_unstable();
        moving.dedup();
        peak = peak.max(files_now);
        peak_channels = peak_channels.max(moving.len());
        assert!(
            Instant::now() < deadline,
            "the queue of eight files over a {} ms link never came to rest",
            one_way.mul_f64(2.0).as_millis()
        );
    }
    let span = started.elapsed();

    // Every file is done, the engine's own per-file time is in its row, and
    // the bytes are on the server — the run moved something.
    let mut busy = Duration::ZERO;
    let mut landed = 0u64;
    for file in runner.snapshot() {
        match file.state {
            FileState::Done { elapsed, bytes } => {
                busy += elapsed;
                landed += bytes;
            }
            other => panic!("{} is {other:?}, not done", file.destination),
        }
    }
    Moved {
        span,
        peak,
        peak_channels,
        busy,
        landed,
    }
}

/// The queue moves **several files at the same time**.
///
/// The claim of the row: on a link with a 375 ms round trip, eight small
/// files take **less than half** the time when three move at once as they take
/// one after the other, because the files that are in flight together pay the
/// round trip **together**.
///
/// ## Why the measurement is not the two clocks
///
/// An earlier version of this test timed both runs and compared them, and it
/// failed for a reason that had nothing to do with the queue: it measured
/// `parallel × 2 <= serial` with two clocks taken one after the other while
/// the whole target ran a test per core, and the run that opens three channels
/// and three worker threads is the one a busy scheduler punishes. What the
/// claim is actually made of is **overlap**, and overlap is a count: how many
/// files the queue holds in flight at the same instant, on how many channels,
/// and how much of the run's time the queue was busy with more than one of
/// them. All three are read from the queue's own state, and the ratio of busy
/// time to span is a comparison of one run with itself.
#[test]
fn several_files_move_at_the_same_time() {
    // The half of the round trip: 187 ms each way is 375 ms in total.
    let one_way = Duration::from_millis(187);
    //
    // The two runs are independent (a harness, a server and a journal of their
    // own each) and each is latency-bound, so they run side by side: the test
    // takes as long as the slower run instead of the sum of both. What is
    // compared below is each run's own overlap, so running them at the same time
    // changes no number the assertions read.
    let (serial, parallel) = std::thread::scope(|scope| {
        let serial = scope.spawn(|| move_eight_files(one_way, 1));
        let parallel = move_eight_files(one_way, 3);
        (serial.join().expect("the one-lane run finishes"), parallel)
    });

    // **The same work either way.** Eight files of 4096 bytes, each one
    // verified by the engine and each one really on the server.
    assert_eq!(
        serial.landed, 32_768,
        "one at a time moved the eight files: {} bytes landed",
        serial.landed
    );
    assert_eq!(
        parallel.landed, 32_768,
        "three at a time moved the same eight files: {} bytes landed",
        parallel.landed
    );

    // **One at a time is one at a time**: the queue never had two files
    // moving at once, and never needed more than the one channel it opened.
    assert!(
        serial.peak <= 1,
        "with `transfer.parallel_files = 1` the queue had {} files moving at the \
         same instant on {} channels: the floor of the flight is the setting, and \
         the comparison below is worth nothing if it is not",
        serial.peak,
        serial.peak_channels,
    );

    // **Three at a time is three files on the link at one instant, each on a
    // channel of its own.** Two files queued together on one channel are the
    // regression this names: the rows say `Running` and the line carries them
    // one after the other, and no wall clock can tell that story from the
    // honest one on a machine that is busy.
    assert!(
        parallel.peak >= 3,
        "with three lanes the queue never had more than {} files moving at the same \
         instant ({} on different channels): the settings asked for three at a time",
        parallel.peak,
        parallel.peak_channels,
    );
    assert!(
        parallel.peak_channels >= 3,
        "{} files moved at the same instant but only {} channels carried them: the \
         queue spread the flight over lanes it did not open",
        parallel.peak,
        parallel.peak_channels,
    );

    // **The speed, counted as the overlap that buys it.** Less than half the
    // time is what twice the files moving at once gives a latency-bound link,
    // and the overlap says that directly: the queue's own busy time over the
    // span it took, of one run, against the same number of the other.
    let serial_overlap = serial.overlap();
    let parallel_overlap = parallel.overlap();
    let serial_busy = serial.busy;
    let serial_span = serial.span;
    let parallel_busy = parallel.busy;
    let parallel_span = parallel.span;
    assert!(
        parallel_overlap >= 2.0 * serial_overlap,
        "one at a time moved {serial_overlap:.2} files per unit of its own time \
         ({serial_busy:?} of the queue's own time against {serial_span:?} of the run) and \
         three at a time only {parallel_overlap:.2} ({parallel_busy:?} against {parallel_span:?}): \
         three files at a time must move at least twice as many files at once as one \
         file at a time does, which is what 'less than half the time' is made of",
    );
    eprintln!(
        "eight files over a 375 ms round trip: {:?} with three at a time ({:.2} files at \
         once, peak {} on {} channels), {:?} one at a time ({:.2} files at once, peak {}) \
         — the clocks are printed; the claim is the overlap",
        parallel.span,
        parallel.overlap(),
        parallel.peak,
        parallel.peak_channels,
        serial.span,
        serial.overlap(),
        serial.peak,
    );
}

/// The shipped defaults start three small files and leave one more lane for
/// the adaptive controller to use on a good link.
#[test]
fn default_small_file_flight_starts_with_three_channels() {
    let settings = Settings::default();
    assert_eq!(
        settings.int_or_default("transfer.max_files"),
        4,
        "the per-host ceiling leaves room for one adaptive step"
    );
    assert_eq!(
        settings.int_or_default("transfer.parallel_files"),
        3,
        "three small files start together without waiting for an adaptive sample"
    );

    let harness = slow_harness(Duration::from_millis(100));
    let moved = move_eight_with_settings(&harness, &settings, 4, Duration::from_millis(100));
    assert_eq!(moved.landed, 8 * 4096, "all eight files arrive");
    assert!(moved.peak >= 3, "three files overlap: {moved:?}");
    assert!(
        moved.peak_channels >= 3,
        "every in-flight file has a separate SFTP channel: {moved:?}"
    );
}

/// The **failure of one file** does not stop the others.
///
/// The queue is a queue: a file that cannot be read is that file's fault, and
/// the files beside it are moved anyway.
#[test]
fn the_failure_of_one_file_does_not_stop_the_others() {
    let harness = harness();
    let settings = parallel_settings(3, 3);
    let journal = harness.dir.join("failed.json");
    let mut runner = runner_over_lanes(&harness, &settings, &journal);

    let bytes = content(4096);
    let mut files = Vec::new();
    for index in 0..4 {
        let name = format!("ok-{index}.bin");
        let local = harness.dir.join(&name);
        std::fs::write(&local, &bytes).expect("the local file");
        files.push((local, name, bytes.len() as u64));
    }
    // The file that is **not there**: the read fails, and only that file
    // fails.
    files.push((
        harness.dir.join("missing.bin"),
        "missing.bin".to_string(),
        bytes.len() as u64,
    ));

    let report = runner.run(&request_of(files));
    assert_eq!(report.files.len(), 5, "every file has a row");
    assert_eq!(report.failures().len(), 1, "one file failed");
    assert!(
        report.failures()[0].name.contains("missing.bin"),
        "and it is the file that was not there: {:?}",
        report.failures()[0].name
    );
    assert!(
        report.files.iter().filter(|file| file.done > 0).count() == 4,
        "the other four files moved: {:?}",
        report
            .files
            .iter()
            .map(|file| (&file.name, file.done))
            .collect::<Vec<_>>()
    );
}

/// A **cancellation** stops every file — **in flight**, not only queued.
///
/// The person says stop while the bytes are moving, and every file stops:
/// the files that are in flight and the files that are waiting. The link is
/// slow on purpose, so the cancel lands **while a lane is carrying bytes** —
/// a cancel before the first step would prove queued cancellation only.
#[test]
fn a_cancellation_stops_every_file() {
    // A 200 ms round trip: a file needs several of them, so the cancel below
    // lands while the lanes are still carrying bytes.
    let harness = slow_harness(Duration::from_millis(100));
    let settings = parallel_settings(3, 3);
    let journal = harness.dir.join("cancelled.json");
    let mut runner = runner_over_lanes(&harness, &settings, &journal);

    let files = eight_files(&harness, "cancelled");
    let ids = runner.enqueue(&request_of(files));
    assert_eq!(ids.len(), 8, "eight files were queued");

    // **Drive until bytes really move**: a file has done more than zero, so
    // the lanes are in flight and not merely queued.
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut in_flight = false;
    while Instant::now() < deadline {
        runner.step_one(Instant::now());
        if runner.snapshot().iter().any(|view| view.done > 0) {
            in_flight = true;
            break;
        }
    }
    assert!(
        in_flight,
        "bytes moved before the cancel — the transfer was really in flight"
    );

    let stopped = runner.cancel_all_tasks();
    assert_eq!(stopped.len(), 8, "every file was stopped");

    // The queue comes to rest: the lanes' last answers are taken in, and no
    // row is left transferring.
    let deadline = Instant::now() + Duration::from_secs(30);
    while runner.step_one(Instant::now()) {
        assert!(
            Instant::now() < deadline,
            "the cancelled queue comes to rest"
        );
    }

    let snapshot = runner.snapshot();
    assert_eq!(snapshot.len(), 8, "every file has a row");
    let mut cancelled = 0;
    for view in &snapshot {
        match &view.state {
            emuterra_transfer::engine::FileState::Cancelled => cancelled += 1,
            // A file whose last chunk landed before the cancel was read is
            // done — the cancel stops what is still moving.
            emuterra_transfer::engine::FileState::Done { .. } => {}
            other => panic!("the file {:?} is stopped, not {other:?}", view.source),
        }
    }
    assert!(
        cancelled >= 1,
        "the cancel stopped files that were in flight: {snapshot:?}"
    );

    // The **journal** says the same — the record a killed window leaves.
    let journal = runner.journal();
    assert_eq!(journal.tasks().len(), 8, "every file is in the record");
    assert!(
        journal
            .tasks()
            .iter()
            .all(|task| matches!(task.state, JournalState::Cancelled | JournalState::Done)),
        "the record holds only stopped files: {:?}",
        journal
            .tasks()
            .iter()
            .map(|task| &task.state)
            .collect::<Vec<_>>()
    );
}
