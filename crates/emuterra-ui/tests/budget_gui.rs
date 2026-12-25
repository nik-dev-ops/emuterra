//! The three GUI budget rows that a headless window can measure: `gui_filemanager_first_paint`,
//! `gui_open_close_rss_growth` and `gui_transfer_1gib_rss`.
//!
//! Every test here is `#[ignore]`d: a number is only a measurement when it comes
//! from the **release** profile, and a 1 GiB transfer does not belong in a unit
//! run. Run them one at a time, as `docs/budgets.md` says:
//!
//! ```text
//! cargo test --release -p emuterra-ui --test budget_gui -- --ignored --nocapture --test-threads=1
//! ```
//!
//! Each test prints `BUDGET <id> <value> <unit>` and asserts the row's bound.
//! `EMUTERRA_BUDGET_OUT=<dir>` also writes `<dir>/<id>.json`.
#![cfg(any(target_os = "linux", windows))]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use emuterra_core::transfer::Direction;
use emuterra_session::Settings;
// The two window types are used by the **Linux** measurements only, and an
// import that the platform does not use is a warning the Windows clippy gate
// (`-D warnings`) fails on. The gate is `#[cfg(target_os = "linux")]`, so the
// import is there where it is used and gone where it is not.
#[cfg(target_os = "linux")]
use emuterra_ui::app::TerminalApp;
#[cfg(target_os = "linux")]
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::queue_worker::{QueueEvent, QueuePlan, QueueRequest, QueueWorker};
use emuterra_ui::transfer_queue::PlannedTransfer;

#[cfg(target_os = "linux")]
const SIZE: (u32, u32) = (1400, 900);

#[cfg(target_os = "linux")]
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

#[cfg(target_os = "linux")]
fn an_app(settings: &Settings) -> TerminalApp {
    TerminalApp::new(
        "emuterra",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::from_settings(settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(settings).expect("the default bindings parse"),
        60,
        ChromeConfig::from_settings(settings),
    )
}

/// Prints the row's number and, when asked, writes it as a file.
fn report(id: &str, value: f64, unit: &str, detail: &str) {
    println!("BUDGET {id} {value:.3} {unit} ({detail})");
    if let Some(dir) = std::env::var_os("EMUTERRA_BUDGET_OUT") {
        let json = format!(
            "{{\n  \"id\": \"{id}\",\n  \"value\": {value:.3},\n  \"unit\": \"{unit}\",\n  \"detail\": \"{detail}\"\n}}\n"
        );
        std::fs::create_dir_all(&dir).expect("the output directory");
        std::fs::write(Path::new(&dir).join(format!("{id}.json")), json).expect("the file");
    }
}

/// A `Vm*` line of `/proc/self/status`, in MiB.
#[cfg(target_os = "linux")]
fn status_mib(key: &str) -> f64 {
    let text = std::fs::read_to_string("/proc/self/status").expect("/proc/self/status");
    let line = text
        .lines()
        .find(|l| l.starts_with(key))
        .unwrap_or_else(|| panic!("no {key} line"));
    let kib: f64 = line
        .split_whitespace()
        .nth(1)
        .and_then(|n| n.parse().ok())
        .expect("a number");
    kib / 1024.0
}

/// RSS from `/proc/self/statm` (resident pages), in bytes.
#[cfg(target_os = "linux")]
fn rss_bytes() -> u64 {
    let text = std::fs::read_to_string("/proc/self/statm").expect("/proc/self/statm");
    let pages: u64 = text
        .split_whitespace()
        .nth(1)
        .and_then(|n| n.parse().ok())
        .expect("resident pages");
    pages * 4096
}

/// The working set in MiB, from the process's own counters — the Windows reader
/// for the memory budget (`GetProcessMemoryInfo` via `emuterra-ptyx`), where there is no
/// `/proc` and no resettable peak, so the transfer loop samples it.
#[cfg(windows)]
fn ws_mib() -> f64 {
    emuterra_ptyx::working_set_bytes().expect("the working set reads") as f64 / (1024.0 * 1024.0)
}

/// **`gui_filemanager_first_paint`** — the action that opens the Files page, with
/// the folder already read once, to the end of the first frame that draws it.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "a measurement: run in release, see the file's header"]
fn gui_filemanager_first_paint() {
    // A local folder with a listing: the Files page reads the local pane.
    let dir = tempfile::TempDir::new().expect("a folder");
    for n in 0..200 {
        std::fs::write(
            dir.path().join(format!("file-{n:03}.txt")),
            vec![b'x'; n * 10],
        )
        .expect("a file");
    }
    let mut settings = Settings::default();
    settings
        .set("sftp.local_start_dir", &dir.path().to_string_lossy())
        .expect("the start folder is a setting");
    let mut app = an_app(&settings);
    app.refresh_hits(SIZE);
    // The first open reads the folder; it is the warm-up, not the number.
    app.open_files_tab();
    let _ = app.paint_frame(SIZE);
    assert!(app.files_page_is_shown(), "the Files page is showing");

    let mut samples = Vec::new();
    for _ in 0..20 {
        app.refresh_hits(SIZE);
        // Close the page's tab: the Files tab (and its listing) stays, so the
        // next open is the cached one.
        assert!(app.close_files_tab());
        let _ = app.paint_frame(SIZE);
        let start = Instant::now();
        app.open_files_tab();
        let _ = app.paint_frame(SIZE);
        samples.push(start.elapsed().as_secs_f64() * 1000.0);
        assert!(app.files_page_is_shown());
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = (samples[9] + samples[10]) / 2.0;
    report(
        "gui_filemanager_first_paint",
        median,
        "ms",
        &format!(
            "median of 20, min {:.3}, max {:.3}",
            samples[0], samples[19]
        ),
    );
    assert!(median < 100.0, "first paint {median} ms is over 100 ms");
}

/// **`gui_open_close_rss_growth`** — 200 open/close cycles of a **local shell**
/// tab, RSS after a 10-cycle warm-up against RSS after the 200.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "a measurement: run in release, see the file's header"]
fn gui_open_close_rss_growth() {
    let settings = Settings::default();
    let mut app = an_app(&settings);
    app.refresh_hits(SIZE);
    let cycle = |app: &mut TerminalApp| {
        assert!(app.open_local_tab(), "a local shell opens");
        let _ = app.paint_frame(SIZE);
        assert!(app.close_pane(app.pane_count() - 1), "the pane closes");
        let _ = app.paint_frame(SIZE);
    };
    for _ in 0..10 {
        cycle(&mut app);
    }
    std::thread::sleep(Duration::from_millis(200));
    let before = rss_bytes();
    for _ in 0..200 {
        cycle(&mut app);
    }
    std::thread::sleep(Duration::from_millis(200));
    let after = rss_bytes();
    assert_eq!(app.pane_count(), 0, "every tab was closed");
    let growth = (after as f64 - before as f64) / before as f64 * 100.0;
    report(
        "gui_open_close_rss_growth",
        growth,
        "%",
        &format!("rss {before} -> {after} bytes over 200 local-shell cycles"),
    );
    assert!(growth < 1.0, "RSS grew {growth} %");
}

/// **`gui_transfer_1gib_rss`** — one 1 GiB upload through the window's queue
/// worker, over the in-process SFTP server (the same process: its share is in the
/// number).
#[test]
#[ignore = "a measurement: run in release, see the file's header"]
fn gui_transfer_1gib_rss() {
    const GIB: u64 = 1 << 30;
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/budget-fixture");
    let _ = std::fs::remove_dir_all(&base);
    let root = base.join("srv");
    std::fs::create_dir_all(root.join("out")).expect("the server's folder");
    // A sparse source: the fixture holds no 1 GiB in memory or on disk.
    let source = base.join("big.bin");
    std::fs::File::create(&source)
        .and_then(|f| f.set_len(GIB))
        .expect("a sparse 1 GiB file");

    let (client_side, server_side) = tokio::io::duplex(1024 * 1024);
    let server = emuterra_sshfs::test_server::TestServer::new(root.clone(), Default::default());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("a runtime");
    runtime.spawn(server.serve(server_side));
    let mut settings = Settings::default();
    settings
        .set(
            "transfer.journal_path",
            &base.join("transfers.json").to_string_lossy(),
        )
        .unwrap();
    assert_eq!(settings.str_or_default("transfer.max_memory_mb"), "256");
    let mut worker = QueueWorker::start_over(
        client_side,
        settings,
        "web-1".to_string(),
        "tester@127.0.0.1:22".to_string(),
    );

    // The peak is read from the moment the transfer is asked for. Linux resets
    // VmHWM and reads it back at the end; Windows has no resettable peak, so the
    // working set is sampled in the loop below (the reader is by the process's
    // own counters).
    #[cfg(target_os = "linux")]
    let rss_before = {
        std::fs::write("/proc/self/clear_refs", "5").expect("reset the peak");
        status_mib("VmRSS")
    };
    #[cfg(windows)]
    let rss_before = ws_mib();
    #[cfg(windows)]
    let mut peak = rss_before;
    assert!(worker.send(QueueRequest::Enqueue(QueuePlan {
        planned: vec![emuterra_ui::transfer_queue::PLANNED_ID_BASE + 1],
        direction: Direction::Upload,
        transfers: vec![PlannedTransfer {
            source: source.to_string_lossy().into_owned(),
            destination: "/out/big.bin".to_string(),
            is_folder: false,
            files: None,
        }],
        conflict: emuterra_core::transfer::ConflictRule::Overwrite,
    })));
    let start = Instant::now();
    let deadline = start + Duration::from_secs(900);
    let mut done = false;
    let mut failure = None;
    while !done {
        for event in worker.drain() {
            match event {
                QueueEvent::Idle => done = true,
                QueueEvent::Failed { reason } => failure = Some(reason),
                QueueEvent::Refused { reason, .. } => failure = Some(reason),
                _ => {}
            }
        }
        assert!(failure.is_none(), "the queue failed: {failure:?}");
        assert!(Instant::now() < deadline, "the transfer took over 900 s");
        #[cfg(windows)]
        {
            let now = ws_mib();
            if now > peak {
                peak = now;
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let seconds = start.elapsed().as_secs_f64();
    #[cfg(target_os = "linux")]
    let peak = status_mib("VmHWM");
    let landed = std::fs::metadata(root.join("out/big.bin"))
        .expect("the file landed")
        .len();
    assert_eq!(landed, GIB, "the whole GiB landed");
    let grown = peak - rss_before;
    report(
        "gui_transfer_1gib_rss",
        grown,
        "MiB",
        &format!(
            "peak {peak:.1} MiB, before {rss_before:.1} MiB, {seconds:.1} s, server in-process"
        ),
    );
    drop(worker);
    drop(runtime);
    let _ = std::fs::remove_dir_all(&base);
    assert!(
        grown < 264.0,
        "the transfer's peak growth {grown} MiB is over 264"
    );
}
