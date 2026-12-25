//! **Journey** — *Open in Files* on a host.
//!
//! Two promises, over a real SSH and SFTP server on the loopback:
//!
//! * *Open in Files* on a host that is not connected connects it and the
//!   page's remote pane **lists the server's folder** — the browser follows the
//!   session that arrived, and not the terminal the page was opened over;
//! * *Open in Files* on a host that is **already connected** opens no tab: the
//!   page uses that session.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_sshcore::test_support::{
    ed25519_key, spawn, write_fixture, ServerOptions, SubsystemHandler, SubsystemRequest,
    TestServerHandle,
};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::session::Session;
use tokio::net::TcpListener;

/// The alias the fixture's configuration uses.
const ALIAS: &str = "fixture";

/// The folder the server serves.
const SERVED: &str = "out";

/// How long the window may take to reach an awaited state.
const BOUND: Duration = Duration::from_secs(60);

/// How long one poll waits.
const POLL: Duration = Duration::from_millis(5);

// ---------------------------------------------------------------------------
// The fixture
// ---------------------------------------------------------------------------

/// The **SSH fixture**: a real server on the loopback that speaks SFTP.
struct Fixture {
    runtime: Option<tokio::runtime::Runtime>,
    server: Option<TestServerHandle>,
    dir: PathBuf,
    root: PathBuf,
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
}

impl Drop for Fixture {
    fn drop(&mut self) {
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
            // The product's connector attaches the SFTP channel to the session.
            let stream = emuterra_core::sftp::open_sftp_stream_with(&opened.session, true)
                .map_err(|e| format!("no SFTP channel: {e:?}"))?;
            let mut session = Session::from_ssh(opened.session, 80, 24)
                .map_err(|e| format!("the session could not be built: {e}"))?;
            session.attach_sftp_stream(stream);
            session.set_chain(opened.chain);
            Ok(session)
        })
    })
}

/// Ticks until `ready` says yes — and the wait is **bounded**.
fn wait_until(app: &mut TerminalApp, what: &str, ready: impl Fn(&TerminalApp) -> bool) {
    let deadline = Instant::now() + BOUND;
    loop {
        app.tick();
        app.collect_opened();
        app.collect_sftp_events();
        if ready(app) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{what} within {BOUND:?}; the note is {:?}; sessions {}, remote_available {:?}, remote_state {:?}, page shown {}, sftp note {:?}",
            app.note(),
            app.session_tab_count(),
            app.files_tab().map(|t| t.remote_available),
            app.files_tab().map(|t| t.remote_state),
            app.files_page_is_shown(),
            app.sftp_note()
        );
        std::thread::sleep(POLL);
    }
}

/// Whether the page's remote pane has a remote side and has listed it.
fn remote_pane_listed(app: &TerminalApp) -> bool {
    let Some(tab) = app.files_tab() else {
        return false;
    };
    tab.remote_available && tab.remote_state == emuterra_ui::file_pane::ListingState::Ready
}

#[test]
fn open_in_files_connects_the_remote_pane_and_reuses_the_session() {
    let fixture = Fixture::new("open-in-files");
    std::fs::write(fixture.root.join(SERVED).join("hello.txt"), b"hi").expect("a served file");
    let settings = window_settings(&fixture);
    let mut app = a_window(&fixture.config, &settings);
    let sessions_before = app.session_tab_count();

    // 1. The host is not connected: the page opens, the host connects, and
    //    the remote pane lists the server.
    app.open_host_files(ALIAS);
    assert!(app.files_page_is_shown(), "the page opens at once");
    wait_until(
        &mut app,
        "the remote pane lists the server",
        remote_pane_listed,
    );
    assert!(app.files_page_is_shown(), "the page stays in front");
    assert_eq!(app.session_tab_count(), sessions_before + 1);

    // 2. The host is connected now: another *Open in Files* opens no tab.
    app.open_host_files(ALIAS);
    for _ in 0..20 {
        app.tick();
        app.collect_opened();
        std::thread::sleep(POLL);
    }
    assert_eq!(
        app.session_tab_count(),
        sessions_before + 1,
        "a second session tab was opened for a host that is already connected"
    );
    assert!(app.files_page_is_shown());
    assert!(remote_pane_listed(&app), "the remote pane lost its session");
}

/// *Open in Files* while a connect to the same host
/// was already running (started from the tree, the quick-connect row or the
/// socket) must not dial the host **again**. The second dial raced the first and one
/// of the two tabs ended as `! host`. A connect that is on its way is waited
/// for, whoever started it.
#[test]
fn open_in_files_does_not_dial_a_host_whose_connect_is_already_running() {
    let fixture = Fixture::new("open-in-files-race");
    std::fs::write(fixture.root.join(SERVED).join("hello.txt"), b"hi").expect("a served file");
    let settings = window_settings(&fixture);
    let mut app = a_window(&fixture.config, &settings);
    let sessions_before = app.session_tab_count();

    // A connect started elsewhere, and *Open in Files* on the same host before
    // it has arrived.
    app.open_host_by_name(ALIAS).expect("the connect starts");
    app.open_host_files(ALIAS);
    wait_until(
        &mut app,
        "the remote pane lists the server",
        remote_pane_listed,
    );
    for _ in 0..40 {
        app.tick();
        app.collect_opened();
        std::thread::sleep(POLL);
    }
    assert_eq!(
        app.session_tab_count(),
        sessions_before + 1,
        "the host was dialled twice: a duplicate tab"
    );
}
