//! **Journey 5** — a person closes the tab **while a transfer is running**.
//!
//! ## What the day looks like
//!
//! 1. the window connects to the fixture and the **Files** page is open;
//! 2. the person starts a **transfer** of a big file — the page's own `F5`;
//! 3. the bytes are moving and the row says so;
//! 4. the person **closes the tab**;
//! 5. and the transfer **stops**: the row is cancelled, no byte moves any
//!    more, and the destination is left **whole**.
//!
//! ## Why the day ends this way
//!
//! A transfer that keeps running after the tab that started it is gone is a
//! transfer to a host nobody is looking at any more — and the destination on
//! the other side would be half written. The window must therefore stop the
//! worker **that session owned**, apply the engine's last snapshot to the
//! queue, and leave the destination whole.
//!
//! ## What is measured
//!
//! The bytes are read off the **served tree** and the row is read off the
//! window's own **queue**.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_sshcore::test_support::{
    ed25519_key, spawn, write_fixture, ServerOptions, SubsystemHandler, SubsystemRequest,
    TestServerHandle,
};
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::session::Session;
use emuterra_ui::transfer_queue::QueueState;
use tokio::net::TcpListener;

/// The alias the fixture's configuration uses.
const ALIAS: &str = "fixture";

/// The folder the server serves.
const SERVED: &str = "out";

/// The size of the file the person copies.
const BIG: usize = 16 * 1024 * 1024;

/// How long the window may take to reach an awaited state.
const BOUND: Duration = Duration::from_secs(60);

/// How long one poll waits.
const POLL: Duration = Duration::from_millis(5);

// ---------------------------------------------------------------------------
// The fixture
// ---------------------------------------------------------------------------

/// The **SSH fixture**: a real server on the loopback that speaks SFTP.
struct Fixture {
    /// Kept alive: the runtime owns the server's task.
    runtime: Option<tokio::runtime::Runtime>,
    /// Kept alive: the server exists only while the handle does.
    server: Option<TestServerHandle>,
    /// The test's own directory.
    dir: PathBuf,
    /// The tree the SFTP server serves.
    root: PathBuf,
    /// The configuration that authenticates with the key.
    config: PathBuf,
}

impl Fixture {
    fn new(tag: &str) -> Fixture {
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let dir = std::env::temp_dir().join(format!(
            "emuterra-ui-journey-{tag}-{}-{:?}",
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
                subsystem: Some(sftp_handler(root.clone())),
                ..Default::default()
            },
            listener,
        ));
        Fixture {
            runtime: Some(runtime),
            server: Some(server),
            dir,
            root,
            config: files.session_config,
        }
    }

    /// The bytes of the served tree.
    fn served_size(&self) -> u64 {
        std::fs::read_dir(self.root.join(SERVED))
            .expect("the served folder")
            .filter_map(|entry| entry.ok())
            .filter_map(|entry| entry.metadata().ok())
            .map(|meta| meta.len())
            .sum()
    }

    /// The names the server holds.
    fn served_names(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.root.join(SERVED))
            .expect("the served folder")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // The server and its runtime first: they hold the files of the tree
        // the server serves, and Windows will not remove a file that is open.
        drop(self.server.take());
        drop(self.runtime.take());
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The handler that serves the **SFTP server** over the channel's stream.
fn sftp_handler(root: PathBuf) -> SubsystemHandler {
    Arc::new(move |request: SubsystemRequest| {
        let root = root.clone();
        tokio::spawn(async move {
            let server = emuterra_sshfs::test_server::TestServer::new(root, Default::default());
            server.serve(request.stream).await;
        });
    })
}

// ---------------------------------------------------------------------------
// The window
// ---------------------------------------------------------------------------

/// The settings of the window under test.
fn window_settings(fixture: &Fixture) -> emuterra_session::Settings {
    let mut settings = emuterra_session::Settings::default();
    let journal = fixture.dir.join("transfers.json");
    // The hosts here are typed, not saved; the offer to save them is not what
    // this journey is about.
    settings
        .set("ssh.offer_save_typed", "false")
        .expect("the key is in the schema");
    settings
        .set("transfer.journal_path", &journal.to_string_lossy())
        .expect("the journal's path is a setting");
    settings
        .set("sftp.confirm_transfer", "false")
        .expect("the confirmation is a setting");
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
fn a_window(config: &Path, settings: &emuterra_session::Settings) -> TerminalApp {
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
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
    .with_settings(settings);
    let config = config.to_path_buf();
    let passwords = emuterra_ui::connect::PasswordSetup {
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        policy: emuterra_core::password::PasswordPolicy::Always,
        cache: Arc::new(emuterra_core::password::SessionCache::new(
            Duration::from_secs(900),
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
        .and_then(|opened| {
            let mut session = Session::from_ssh(opened.session, 80, 24)
                .map_err(|e| format!("the session could not be built: {e}"))?;
            session.set_chain(opened.chain);
            Ok(session)
        })
    })
}

/// A key, with the modifiers the test names and no others.
fn key(code: KeyCode, ctrl: bool, shift: bool) -> Key {
    Key {
        code,
        ctrl,
        shift,
        alt: false,
    }
}

/// Types `text` into the quick-connect row and presses *Enter* — the public
/// path into the connect, and no hit map.
fn start_a_connect(app: &mut TerminalApp) {
    app.focus_search_box();
    for character in ALIAS.chars() {
        assert!(
            app.filter_press(Key {
                code: KeyCode::Char(character),
                ctrl: false,
                shift: false,
                alt: false,
            }),
            "a character went to the row"
        );
    }
    assert!(
        app.filter_press(Key {
            code: KeyCode::Enter,
            ctrl: false,
            shift: false,
            alt: false,
        }),
        "Enter connects"
    );
}

/// Ticks until `ready` says yes — and the wait is **bounded**.
fn wait_until(app: &mut TerminalApp, what: &str, ready: impl Fn(&TerminalApp) -> bool) {
    let deadline = Instant::now() + BOUND;
    loop {
        app.tick();
        app.collect_opened();
        app.collect_queue_events();
        if ready(app) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{what} within {BOUND:?}; the note is {:?}",
            app.note()
        );
        std::thread::sleep(POLL);
    }
}

// ---------------------------------------------------------------------------
// The journey
// ---------------------------------------------------------------------------

/// The whole day, in one test: **the tab is closed while the transfer runs**.
#[test]
fn a_person_closes_the_tab_while_the_transfer_is_running() {
    let fixture = Fixture::new("close");
    let settings = window_settings(&fixture);
    let mut app = a_window(&fixture.config, &settings);

    // The file the person copies: big enough that the transfer is still
    // running when the tab goes. It is in a folder of its own, so the page's
    // local pane lists the one file the person picked.
    let local_dir = fixture.dir.join("local");
    std::fs::create_dir_all(&local_dir).expect("the local folder");
    let local = local_dir.join("big.bin");
    std::fs::write(&local, vec![7u8; BIG]).expect("the local file");

    let mut step = 0;

    // -- 1. the window connects ----------------------------------------------
    step += 1;
    println!("STEP {step}: the window connects to the fixture");
    let tabs_before = app.tab_titles().len();
    start_a_connect(&mut app);
    wait_until(&mut app, "the session did not open", |app| {
        app.tab_titles().len() > tabs_before
    });
    let pane = app.active_index().expect("the session's pane");
    assert!(
        app.pane_count() > 1,
        "the fixture's session is the window's own"
    );

    // -- 2. the Files page is open -------------------------------------------
    step += 1;
    println!("STEP {step}: the Files page is open, and the local folder is listed");
    app.open_files_tab();
    {
        let entries =
            emuterra_ui::transfer_queue::local_listing(&local_dir).expect("the local listing");
        let tab = app.files_tab_mut().expect("the tab");
        tab.local_path = local_dir.clone();
        tab.local.set_entries(entries);
        tab.remote_path = format!("/{SERVED}");
    }
    let local_rows = app.files_tab().expect("the tab").local.selection_len();
    assert_eq!(
        local_rows, 0,
        "nothing is selected yet: the person picks the file"
    );

    // -- 3. the person starts the transfer -----------------------------------
    step += 1;
    println!("STEP {step}: the person picks the file and presses F5");
    // The page's own key: `Ctrl+A` selects every row of the pane the keyboard
    // is in, and `F5` queues the selection.
    app.press(key(KeyCode::Char('a'), true, false));
    assert_eq!(
        app.files_tab().expect("the tab").local.selection_len(),
        1,
        "the file is selected"
    );
    app.press(key(KeyCode::F(5), false, false));
    wait_until(&mut app, "the transfer never started", |app| {
        app.files_tab()
            .map(|tab| !tab.queue.rows().is_empty())
            .unwrap_or(false)
    });

    // -- 4. the bytes are moving ---------------------------------------------
    step += 1;
    println!("STEP {step}: the bytes are moving");
    wait_until(&mut app, "the transfer never started running", |app| {
        app.files_tab()
            .map(|tab| {
                tab.queue
                    .rows()
                    .iter()
                    .any(|row| row.state == QueueState::Running && row.done > 0)
            })
            .unwrap_or(false)
    });
    let running = app
        .files_tab()
        .expect("the tab")
        .queue
        .rows()
        .iter()
        .find(|row| row.state == QueueState::Running)
        .cloned()
        .expect("the running row");
    assert!(
        running.total > 0,
        "the row knows the file's size: {running:?}"
    );
    let served_before = fixture.served_size();

    // -- 5. the person closes the tab ----------------------------------------
    step += 1;
    println!("STEP {step}: the person closes the tab");
    assert!(app.close_pane(pane), "the tab closed");

    // -- 6. the transfer stops ------------------------------------------------
    step += 1;
    println!("STEP {step}: the transfer stops");
    let row = app
        .files_tab()
        .expect("the tab")
        .queue
        .rows()
        .iter()
        .find(|row| row.name == "big.bin")
        .cloned()
        .expect("the row is still in the queue");
    assert_eq!(
        row.state,
        QueueState::Cancelled,
        "the engine's last snapshot is in the model: {row:?}"
    );
    let served = fixture.served_size();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        fixture.served_size(),
        served,
        "no byte moves after the tab is closed"
    );
    assert!(
        served <= served_before,
        "and the destination did not grow: {served} is more than {served_before}"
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

    println!("JOURNEY 5: {step} steps, and the transfer stopped with the tab");
}
