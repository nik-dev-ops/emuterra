//! A window with sessions on **two** loopback servers, so that a test can see
//! which of them an operation reached.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use emuterra_session::Settings;
use emuterra_sshcore::test_support::{
    ed25519_key, spawn, write_fixture, ServerOptions, TestServerHandle,
};
use emuterra_sshfs::test_server::{Faults, TestServer};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::session::Session;
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The alias the fixture's configuration names.
const ALIAS: &str = "fixture";

/// How long a test waits for something that happens over the loopback.
const BOUND: Duration = Duration::from_secs(30);

/// One server with the files it serves.
pub struct Host {
    /// The tab's title.
    pub name: &'static str,
    dir: TempDir,
    runtime: Runtime,
    config: PathBuf,
    _server: TestServerHandle,
}

impl Host {
    /// A server that serves a folder with `files`, each holding its host's
    /// name, and one file named after the host.
    pub fn serve(name: &'static str, files: &[&str]) -> Host {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let root = dir.path().join("root");
        std::fs::create_dir_all(&root).expect("the root");
        for file in files.iter().copied().chain([name]) {
            std::fs::write(root.join(file), format!("{name}\n")).expect("a served file");
        }
        let runtime = Runtime::new().expect("a runtime");
        let host_key = ed25519_key();
        let client_key = ed25519_key();
        let listener = runtime
            .block_on(TcpListener::bind(("127.0.0.1", 0)))
            .expect("a listener");
        let port = listener.local_addr().expect("the address").port();
        let served = root.clone();
        let handler: emuterra_sshcore::test_support::SubsystemHandler = std::sync::Arc::new(
            move |request: emuterra_sshcore::test_support::SubsystemRequest| {
                let root = served.clone();
                tokio::spawn(async move {
                    let server = TestServer::new(root, Faults::default());
                    server.serve(request.stream).await;
                });
            },
        );
        let server = runtime.block_on(spawn(
            ServerOptions {
                host_key: host_key.clone(),
                authorized_keys: vec![client_key.public_key().clone()],
                subsystem: Some(handler),
                ..Default::default()
            },
            listener,
        ));
        let files = write_fixture(dir.path(), port, "tester", &host_key, &client_key)
            .expect("the fixture files");
        Host {
            name,
            config: files.session_config,
            dir,
            runtime,
            _server: server,
        }
    }

    /// A served file, on this machine.
    pub fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join("root").join(name)
    }

    /// What a served file holds; empty when it is not there.
    pub fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.file(name)).unwrap_or_default()
    }

    /// Connects, and adds the session to the window as a new tab.
    pub fn connect(&self, app: &mut TerminalApp) {
        let session = self.session();
        app.add_pane(session, self.name.to_string());
    }

    /// A new connection to this server.
    pub fn session(&self) -> Session {
        let bridge = emuterra_ui::prompt::prompt_channel().0;
        let passwords = emuterra_ui::connect::PasswordSetup {
            store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
            policy: emuterra_core::password::PasswordPolicy::Always,
            cache: std::sync::Arc::new(emuterra_core::password::SessionCache::new(
                Duration::from_secs(900),
            )),
        };
        let opened = emuterra_ui::connect::open_with_known_hosts(
            &emuterra_ui::connect::ConnectTarget::named(ALIAS.to_string()),
            &self.config,
            &passwords,
            &bridge,
            emuterra_ui::connect::ConnectSettings::default(),
        )
        .unwrap_or_else(|error| panic!("the connection: {error}"));
        // The browser's channel, opened beside the shell as the window does.
        let stream = self
            .runtime
            .block_on(opened.session.open_sftp(true))
            .expect("the SFTP channel");
        let mut session = Session::from_ssh(opened.session, 80, 24).expect("a session");
        session.attach_sftp_stream(stream);
        session
    }
}

/// An editor for `sftp.editor`: it appends a line to the copy and ends.
pub fn an_editor(directory: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let path = directory.join("editor.cmd");
        std::fs::write(&path, "@echo off\r\necho edited>>\"%~1\"\r\n").expect("the editor");
        path
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = directory.join("editor.sh");
        std::fs::write(&path, "#!/bin/sh\necho edited >> \"$1\"\n").expect("the editor");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("mode");
        path
    }
}

/// A window over `settings`, with its edit copies under `cache`.
pub fn a_window(settings: Settings, cache: &Path) -> TerminalApp {
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = TerminalApp::with_session(
        "hosts",
        Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_tree(Vec::new(), "hosts".to_string())
    .with_settings(&settings);
    app.set_edit_cache_dir(cache.to_path_buf());
    app
}

/// Ticks the window until `ready`, or fails saying what the window says.
pub fn wait_until(
    app: &mut TerminalApp,
    what: &str,
    mut ready: impl FnMut(&mut TerminalApp) -> bool,
) {
    let deadline = Instant::now() + BOUND;
    loop {
        // What a frame does, without one.
        app.tick();
        app.collect_sftp_events();
        app.collect_sync_events();
        app.collect_edit_events();
        app.collect_queue_events();
        if ready(app) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{what}; the note is {:?} and the panel is {:?}",
            app.note(),
            app.modal_lines()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Shows the Files tab for the active session and waits for its listing; the
/// answer is the row of `name`.
pub fn files_row(app: &mut TerminalApp, host: &str, name: &str) -> usize {
    // The page over the session added last: the pane the person is at.
    let over = app.active_pane_index().and_then(|index| app.pane_id(index));
    app.open_files_tab_over(over);
    let (host, name) = (host.to_string(), name.to_string());
    let mut row = None;
    wait_until(app, "the remote listing did not arrive", |app| {
        let Some(tab) = app.files_tab_mut() else {
            return false;
        };
        let names: Vec<&str> = tab
            .remote
            .rows()
            .iter()
            .map(|row| row.entry.name.as_str())
            .collect();
        row = names.iter().position(|entry| *entry == name);
        names.contains(&host.as_str()) && row.is_some()
    });
    row.expect("the row")
}
