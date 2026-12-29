//! *Use sudo* on the Files page itself, over a **fake SFTP transport** (no SSH).
//!
//! `TerminalApp::with_queue_stream_opener` hands the window's queue workers the
//! two ends of a `tokio::io::duplex` whose far end is the in-process SFTP server
//! of `emuterra-sshfs`, and records which channel (plain or sudo) each worker
//! was opened on. A gate in the opener keeps the first transfer slow: the worker
//! is busy until the test lets the channel open.
//!
//! The scene: a transfer is slow, *Use sudo* is switched on, the status line
//! says "sudo applies to the next transfer" (the catalog's own sentence), the
//! transfer ends, and the next queued transfer is opened on the sudo channel.

use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_session::Settings;
use emuterra_sshfs::test_server::{Faults, TestServer};
use emuterra_termgpu::{Faces, RenderMetrics};
use emuterra_ui::app::{Bindings, TerminalApp};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::queue_worker::{QueueStream, QueueStreamOpener};
use emuterra_ui::transfer_queue::QueueState;

/// A terminal window over a local shell, with the journal in a scratch folder.
fn an_app(scratch: &std::path::Path) -> TerminalApp {
    let mut settings = Settings::default();
    settings
        .set(
            "transfer.journal_path",
            &scratch.join("transfers.json").to_string_lossy(),
        )
        .expect("the journal's path is a setting");
    settings
        .set("sftp.copy_mode", "overwrite")
        .expect("the copy mode is a setting");
    settings
        .set("transfer.verify", "length")
        .expect("the level is a setting");
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        RenderMetrics::for_test(),
        Faces::single(emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads")),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_tree(Vec::new(), "hosts".to_string())
    .with_settings(&settings)
}

/// The fake transport: which channel each opened worker rode, and a gate that
/// holds the first open until the test releases it.
struct Fake {
    opened: Arc<Mutex<Vec<bool>>>,
    release: Sender<()>,
    opener: QueueStreamOpener,
    _runtime: Arc<tokio::runtime::Runtime>,
}

fn fake_transport(root: &std::path::Path) -> Fake {
    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("a runtime for the fake server"),
    );
    let opened = Arc::new(Mutex::new(Vec::<bool>::new()));
    let (release, gate) = channel::<()>();
    let gate = Arc::new(Mutex::new(Some(gate)));
    let root = root.to_path_buf();
    let (log, rt) = (Arc::clone(&opened), Arc::clone(&runtime));
    let opener: QueueStreamOpener = Arc::new(move |sudo| {
        // The first channel opens only when the test says so: that worker is
        // busy meanwhile, which is what a slow transfer looks like to the window.
        if let Some(gate) = gate.lock().unwrap().take() {
            gate.recv_timeout(Duration::from_secs(60))
                .map_err(|_| "the gate was never opened".to_string())?;
        }
        log.lock().unwrap().push(sudo);
        let (client_side, server_side) = tokio::io::duplex(256 * 1024);
        rt.spawn(TestServer::new(&root, Faults::default()).serve(server_side));
        Ok(vec![Box::new(client_side) as Box<dyn QueueStream>])
    });
    Fake {
        opened,
        release,
        opener,
        _runtime: runtime,
    }
}

fn pump_until(app: &mut TerminalApp, what: &str, done: impl Fn(&mut TerminalApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        app.collect_queue_events();
        if done(app) {
            return;
        }
        if Instant::now() >= deadline {
            let rows = app
                .files_tab_mut()
                .map(|tab| format!("{:?}", tab.queue.rows()))
                .unwrap_or_default();
            panic!(
                "not reached in 60 s: {what}; note={:?} rows={rows}",
                app.note()
            );
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn row_state(app: &mut TerminalApp, name: &str) -> Option<QueueState> {
    app.files_tab_mut().and_then(|tab| {
        tab.queue
            .rows()
            .iter()
            .find(|row| row.name == name)
            .map(|row| row.state)
    })
}

#[test]
fn use_sudo_switched_on_mid_transfer_applies_to_the_next_transfer_on_the_files_page() {
    let scratch = tempfile::tempdir().expect("a scratch folder");
    let served = tempfile::tempdir().expect("the served folder");
    std::fs::create_dir_all(served.path().join("out")).unwrap();
    let local = scratch.path().join("slow.bin");
    let next = scratch.path().join("next.bin");
    std::fs::write(&local, vec![7u8; 4096]).unwrap();
    std::fs::write(&next, vec![9u8; 4096]).unwrap();

    let fake = fake_transport(served.path());
    let mut app = an_app(scratch.path()).with_queue_stream_opener(fake.opener.clone());
    app.open_files_tab();

    // A slow transfer: its worker is open but its channel is not yet.
    assert!(app.enqueue_upload_for_test(&local.to_string_lossy(), "/out/slow.bin"));
    app.collect_queue_events();
    assert_ne!(
        row_state(&mut app, "slow.bin"),
        Some(QueueState::Done),
        "the transfer is still waiting for its channel"
    );

    // Use sudo is switched on while it runs; the next transfer is queued.
    app.set_host_sudo_for_test(true);
    assert!(app.enqueue_upload_for_test(&next.to_string_lossy(), "/out/next.bin"));
    let sentence = emuterra_session::tr!("status.sudo-next-transfer");
    assert_eq!(
        sentence,
        "sudo applies to the next transfer: the queue is still running"
    );
    assert_eq!(
        app.note(),
        sentence,
        "the status line says which account the next transfer uses"
    );
    assert!(
        fake.opened.lock().unwrap().is_empty(),
        "nothing was opened on the sudo channel yet"
    );

    // The slow transfer ends, on the channel it started with.
    fake.release.send(()).unwrap();
    pump_until(&mut app, "the first transfer ends", |app| {
        row_state(app, "slow.bin") == Some(QueueState::Done)
    });
    pump_until(&mut app, "the queued transfer ends", |app| {
        row_state(app, "next.bin") == Some(QueueState::Done)
    });
    assert_eq!(
        *fake.opened.lock().unwrap(),
        vec![false],
        "the running worker kept its channel for both transfers"
    );
    assert!(served.path().join("out/slow.bin").exists());

    // The queue is idle: the next transfer is opened on the sudo channel.
    assert!(app.enqueue_upload_for_test(&next.to_string_lossy(), "/out/next2.bin"));
    pump_until(&mut app, "the next transfer ends", |app| {
        row_state(app, "next2.bin") == Some(QueueState::Done)
    });
    assert_eq!(
        *fake.opened.lock().unwrap(),
        vec![false, true],
        "the next worker rides the sudo channel"
    );
    assert!(served.path().join("out/next2.bin").exists());
}

/// A close that would cancel transfers asks and counts them, with the question
/// about sessions turned off.
#[test]
fn a_close_names_the_transfers_it_would_cancel() {
    use emuterra_ui::chrome::ChromeAction;
    for action in [
        ChromeAction::CloseTab,
        ChromeAction::CloseAllTabs,
        ChromeAction::Quit,
    ] {
        let scratch = tempfile::tempdir().expect("a scratch folder");
        let served = tempfile::tempdir().expect("the served folder");
        let local = scratch.path().join("slow.bin");
        std::fs::write(&local, vec![7u8; 4096]).unwrap();
        let fake = fake_transport(served.path());
        let mut app = an_app(scratch.path())
            .with_confirm_close_with_sessions(false)
            .with_queue_stream_opener(fake.opener.clone());
        app.open_files_tab();
        for name in ["/one.bin", "/two.bin"] {
            assert!(app.enqueue_upload_for_test(&local.to_string_lossy(), name));
        }
        app.collect_queue_events();
        app.select_tab(emuterra_ui::tabs::tab_of_session(app.home_tab(), 0));

        app.run_chrome_action_value("close", action);

        assert!(app.modal_is_open(), "{action:?} did not ask");
        let text = app.modal_lines().join("\n");
        assert!(
            text.contains("2 unfinished transfers will be cancelled"),
            "{action:?}: {text}"
        );
    }
}
