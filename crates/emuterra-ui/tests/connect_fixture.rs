//! The **three states** the photographs show, proved against the **fixture's own configuration
//! files**.
//!
//! ## Why this file exists
//!
//! The three connect screenshots are of a **real
//! connect**: a real TCP connection to `127.0.0.1`, a real key exchange, a real
//! authentication, and the window's own `open_with_known_hosts` deciding what to
//! do with the key the server presented.
//!
//! A picture is evidence of the **pixels**. It is not evidence that the connect
//! *reached* the panel: a staged dialog photographs exactly the same, and the
//! difference between the two is a whole chain — the configuration file, the
//! policy, the verifier, the bridge, the panel.
//!
//! So the chain is proved **here**, and the picture is taken of the same fixture.
//! The configuration files are written by **one** function
//! ([`emuterra_sshcore::test_support::write_fixture`]), which is what makes "the
//! same fixture" true rather than a resemblance: a test and a photograph that
//! described two different configurations would each be right about itself and
//! wrong together.
//!
//! ## What each phase asserts
//!
//! | Phase | The state | What must be true |
//! |---|---|---|
//! | 1 | the host key is not in `known_hosts` | the **host-key** panel opens, naming the host and the port |
//! | 2 | the key is known, the server wants a password | the **password** panel opens, masked, with the attempts left |
//! | 3 | the key is known and the client key is accepted | **no** panel, a session opens, and the fixture's greeting arrives in the pane |
//!
//! ## No wait in this file is a `sleep` without a bound
//!
//! Every wait is a `tick()` loop against the **named** deadline, because the
//! failure this file exists to catch is a connect that parks on a question
//! nobody answers, and an unbounded wait turns that into a hung suite.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use emuterra_sshcore::test_support::{ed25519_key, spawn, write_fixture, ServerOptions};
use emuterra_termcore::Key;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::session::Session;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// How long a **question** may take to reach the window's panel, and how long a
/// connect may take to come back after it was answered.
const ARRIVAL_BOUND: Duration = Duration::from_secs(10);

/// How long one `tick` waits before asking again.
const POLL: Duration = Duration::from_millis(5);

/// The alias the fixture's configurations use.
const ALIAS: &str = "fixture";

/// The password the fixture server accepts.
const PASSWORD: &str = "fixture-password";

/// The text the fixture server sends when a shell is requested.
const GREETING: &str = "fixture server";

/// A directory the test may write in, removed when it goes out of scope.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-fixture-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the directory of the test");
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `/` instead of `\`, so the paths written into `ssh/config` are the ones Windows
/// accepts too — this file runs on both.
fn config_value(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Settings without the offer to save a typed target, which these tests are
/// not about.
fn without_save_offer() -> emuterra_session::Settings {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("ssh.offer_save_typed", "false")
        .expect("the key is in the schema");
    settings
}

/// A window whose connector is **the product's** — `open_with_known_hosts`, the
/// function `main.rs` hands the window's `on_open_session`.
///
/// The store is a **`MemoryStore`**: the OS keychain is a side effect on the
/// user's machine, and a test must not have one.
fn a_window(config: &Path) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let app = TerminalApp::with_session(
        "emuterra",
        Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_settings(&without_save_offer());
    let config = config.to_path_buf();
    let passwords = emuterra_ui::connect::PasswordSetup {
        store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
        policy: emuterra_core::password::PasswordPolicy::Always,
        cache: std::sync::Arc::new(emuterra_core::password::SessionCache::new(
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
        .and_then(|opened| {
            let mut session = Session::from_ssh(opened.session, 80, 24)
                .map_err(|e| format!("the session could not be built: {e}"))?;
            session.set_chain(opened.chain);
            Ok(session)
        })
    })
}

fn a_sized_window(config: &Path) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = TerminalApp::with_session(
        "emuterra",
        Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_settings(&without_save_offer());
    app.set_window_size((816, 639));
    let config = config.to_path_buf();
    let passwords = emuterra_ui::connect::PasswordSetup {
        store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
        policy: emuterra_core::password::PasswordPolicy::Always,
        cache: std::sync::Arc::new(emuterra_core::password::SessionCache::new(
            std::time::Duration::from_secs(900),
        )),
    };
    app.on_open_session_with_size(move |target, bridge, size| {
        emuterra_ui::connect::open_with_known_hosts_size(
            target,
            &config,
            &passwords,
            &bridge,
            emuterra_ui::connect::ConnectSettings::default(),
            size,
        )
        .map_err(|e| e.to_string())
        .and_then(|opened| {
            let mut session = Session::from_ssh(opened.session, size.cols as u16, size.rows as u16)
                .map_err(|e| format!("the session could not be built: {e}"))?;
            session.set_chain(opened.chain);
            Ok(session)
        })
    })
}

fn typed(c: char) -> Key {
    Key {
        code: emuterra_termcore::KeyCode::Char(c),
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// A window whose connector is **the product's** and which hands the session
/// the **forwards of the host's own configuration** — the wiring `main.rs`
/// does.
fn a_window_with_forwards(config: &Path) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = TerminalApp::with_session(
        "emuterra",
        Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_settings(&without_save_offer());
    app.set_window_size((816, 639));
    let config = config.to_path_buf();
    let passwords = emuterra_ui::connect::PasswordSetup {
        store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
        policy: emuterra_core::password::PasswordPolicy::Always,
        cache: std::sync::Arc::new(emuterra_core::password::SessionCache::new(
            std::time::Duration::from_secs(900),
        )),
    };
    app.on_open_session_with_size(move |target, bridge, size| {
        emuterra_ui::connect::open_with_known_hosts_size(
            target,
            &config,
            &passwords,
            &bridge,
            emuterra_ui::connect::ConnectSettings::default(),
            size,
        )
        .map_err(|e| e.to_string())
        .and_then(|opened| {
            let forwards = opened.forwards.clone();
            let mut session = Session::from_ssh(opened.session, size.cols as u16, size.rows as u16)
                .map_err(|e| format!("the session could not be built: {e}"))?;
            session.set_chain(opened.chain);
            session.set_config_forwards(forwards);
            Ok(session)
        })
    })
}

/// Types `ALIAS` into the quick-connect row and presses `Enter`, which is the
/// public path into `start_connecting` and needs no hit map.
fn start_a_connect(app: &mut TerminalApp) {
    app.focus_search_box();
    for c in ALIAS.chars() {
        assert!(app.filter_press(typed(c)), "a character went to the row");
    }
    assert!(
        app.filter_press(Key {
            code: emuterra_termcore::KeyCode::Enter,
            shift: false,
            ctrl: false,
            alt: false,
        }),
        "Enter connects"
    );
}

/// Ticks until `ready` says yes, or fails with the bound and the window's own state.
fn wait_until(app: &mut TerminalApp, what: &str, ready: impl Fn(&TerminalApp) -> bool) {
    let deadline = Instant::now() + ARRIVAL_BOUND;
    loop {
        app.tick();
        if ready(app) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{what} within {ARRIVAL_BOUND:?}; the note is {:?} and the panel is {:?}",
            app.note(),
            app.modal_lines()
        );
        std::thread::sleep(POLL);
    }
}

/// The panel's rows as text, joined — so an assertion can ask "does it say X".
fn panel_text(app: &TerminalApp) -> String {
    let mut out = app.modal_lines();
    // An open expander's rows are part of what the panel says.
    for row in app.modal_rows() {
        if let emuterra_ui::modal::ModalRow::Expander {
            open: true, rows, ..
        } = row
        {
            out.extend(rows.iter().map(emuterra_ui::modal::ModalRow::text));
        }
    }
    out.join("\n")
}

/// How many tabs the window has. Tab 0 is the pinned Home tab, so a session
/// adds exactly one.
fn tab_count(app: &TerminalApp) -> usize {
    app.tab_titles().len()
}

/// The depth bound of a `ProxyJump` chain — the schema's own value.
///
/// The fixture has no chain, so the bound is never reached.

#[test]
fn the_three_configurations_the_photographs_use_produce_the_three_states() {
    let dir = TempDir::new("states");
    let runtime = Runtime::new().expect("a runtime");

    // The **server** and the **files**, written by the same function the example
    // that takes the pictures uses.
    let host_key = ed25519_key();
    let client_key = ed25519_key();
    let listener = runtime
        .block_on(TcpListener::bind(("127.0.0.1", 0)))
        .expect("a listener");
    let port = listener.local_addr().expect("the address").port();
    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key: host_key.clone(),
            password: Some(PASSWORD.to_string()),
            authorized_keys: vec![client_key.public_key().clone()],
            greeting: Some(format!(
                "{GREETING}: this line crossed a real connection.\r\n"
            )),
            ..Default::default()
        },
        listener,
    ));
    let files = write_fixture(&dir.0, port, "tester", &host_key, &client_key)
        .expect("the fixture files are written");

    let mut app = a_window(&files.unknown_config);
    let tabs_before = tab_count(&app);
    start_a_connect(&mut app);
    wait_until(
        &mut app,
        "the unknown-host dialog did not open",
        TerminalApp::modal_is_open,
    );
    // The policy is behind "Show details": open it the way a person does.
    {
        let named = |n: winit::keyboard::NamedKey| {
            emuterra_ui::app::key_from(
                winit::keyboard::Key::Named(n),
                winit::keyboard::ModifiersState::empty(),
            )
        };
        // Tab walks every control now: until the link has the keyboard.
        for _ in 0..12 {
            let on_link = !app.modal_close_focused()
                && matches!(
                    app.modal_rows().get(app.modal_focus()),
                    Some(emuterra_ui::modal::ModalRow::Expander { .. })
                );
            if on_link {
                break;
            }
            assert!(
                app.modal_press(named(winit::keyboard::NamedKey::Tab)),
                "Tab"
            );
        }
        assert!(
            app.modal_press(emuterra_ui::app::key_from(
                winit::keyboard::Key::Character(" ".into()),
                winit::keyboard::ModifiersState::empty(),
            )),
            "Space opens the Details expander"
        );
        app.tick();
    }
    let text = panel_text(&app);
    assert!(
        text.contains(&format!("127.0.0.1:{port}")),
        "the panel must name the host and the port it is about: {text}"
    );
    assert!(
        text.contains("StrictHostKeyChecking is set to ask."),
        "and the policy, which is why the program is asking at all: {text}"
    );
    assert!(
        text.contains("Accept and save"),
        "and it must offer to remember the key: {text}"
    );
    assert_eq!(
        tab_count(&app),
        tabs_before,
        "and no session opened: the connect is waiting for an answer"
    );
    drop(app);

    let mut app = a_window(&files.password_config);
    let tabs_before = tab_count(&app);
    start_a_connect(&mut app);
    wait_until(
        &mut app,
        "the password dialog did not open",
        TerminalApp::modal_is_open,
    );
    // The panel is named by the catalogue's **key** and not by a sentence copied
    // into this test: The translator is asked directly, so another test's global
    // install cannot move the answer.
    assert_eq!(
        app.modal_title(),
        emuterra_session::i18n::Translator::for_language("en").t("password-dialog.title"),
        "the panel must be the password one — the host key was known, so the \\
         unknown-host panel would mean the store was not read"
    );
    let text = panel_text(&app);
    assert!(
        text.contains(&format!("127.0.0.1:{port}")),
        "the panel must name the host: {text}"
    );
    assert!(
        !text.contains(PASSWORD),
        "and the password itself must be nowhere near the panel: {text}"
    );
    assert_eq!(
        tab_count(&app),
        tabs_before,
        "and no session opened: the connect is waiting for the password"
    );
    drop(app);

    let mut app = a_sized_window(&files.session_config);
    let expected_size = app.active_ssh_window_size();
    let tabs_before = tab_count(&app);
    start_a_connect(&mut app);
    wait_until(&mut app, "the session did not open", |app| {
        tab_count(app) > tabs_before
    });
    assert!(
        !app.modal_is_open(),
        "nothing is asked when the key is known and the client key is accepted: {:?}",
        app.modal_lines()
    );
    // The **greeting**: a byte that crossed the connection. A session that came
    // up is proved by the tab; a session that carried the server's own words is
    // proved by the pane, and only the second one proves the connection works.
    let pane = app.active_index().expect("an active pane");
    wait_until(
        &mut app,
        "the fixture's greeting never arrived in the pane",
        |app| app.pane_contains(pane, GREETING),
    );
    assert!(
        server.attempts() >= 1,
        "the server saw at least one authentication request"
    );
    let pty = server.last_pty().expect("the server received pty-req");
    assert_eq!(pty.cols, expected_size.cols);
    assert_eq!(pty.rows, expected_size.rows);
    assert_eq!(pty.width_px, expected_size.width_px.unwrap());
    assert_eq!(pty.height_px, expected_size.height_px.unwrap());
}

/// **A host whose configuration carries a forward connects**.
///
/// The window used to **refuse** such a host by name — `TargetError::
/// ForwardsNotStarted` — because the window started none of the forwards. The
/// build honours the directives, so the window starts them: the refusal is
/// gone, and the session opens.
///
/// The window of this test has **no tunnel runtime** (the binary installs the
/// SSH-backed one), and it says so — on the strip — while the session opens
/// anyway: a forward that cannot run is not a broken session.
#[test]
fn a_host_whose_configuration_carries_a_forward_connects() {
    let dir = TempDir::new("forwards");
    let runtime = Runtime::new().expect("a runtime");
    let host_key = ed25519_key();
    let client_key = ed25519_key();
    let listener = runtime
        .block_on(TcpListener::bind(("127.0.0.1", 0)))
        .expect("a listener");
    let port = listener.local_addr().expect("the address").port();
    let _server = runtime.block_on(spawn(
        ServerOptions {
            host_key: host_key.clone(),
            password: Some(PASSWORD.to_string()),
            authorized_keys: vec![client_key.public_key().clone()],
            greeting: Some(format!(
                "{GREETING}: this line crossed a real connection.\r\n"
            )),
            ..Default::default()
        },
        listener,
    ));
    let files = write_fixture(&dir.0, port, "tester", &host_key, &client_key)
        .expect("the fixture files are written");

    // The **same** configuration, with a forward in it.
    let config = dir.path("with-forward.config");
    let text = std::fs::read_to_string(&files.session_config).expect("the configuration");
    std::fs::write(
        &config,
        format!("{text}    LocalForward 18080 127.0.0.1:80\n"),
    )
    .expect("the configuration is written");

    let mut app = a_window_with_forwards(&config);
    let tabs_before = tab_count(&app);
    start_a_connect(&mut app);
    wait_until(&mut app, "the session did not open", |app| {
        tab_count(app) > tabs_before
    });
    let pane = app.active_index().expect("an active pane");
    wait_until(
        &mut app,
        "the fixture's greeting never arrived in the pane",
        |app| app.pane_contains(pane, GREETING),
    );
    // The window **says** that it cannot run the forwards — this window has no
    // tunnel runtime — and the session is open all the same.
    wait_until(
        &mut app,
        "the strip did not say that the forwards could not run",
        |app| app.note().contains("forwards"),
    );
}

/// The configuration files are **the same ones** the photographs use, and they
/// name the loopback and the example alias — nothing else.
#[test]
fn the_fixture_writes_only_the_loopback_and_the_example_names() {
    let dir = TempDir::new("names");
    let host_key = ed25519_key();
    let client_key = ed25519_key();
    let files = write_fixture(&dir.0, 2222, "tester", &host_key, &client_key)
        .expect("the fixture files are written");
    for name in [
        "unknown.config",
        "password.config",
        "session.config",
        "known_hosts",
    ] {
        let text = std::fs::read_to_string(dir.path(name)).expect("the file is written");
        assert!(
            text.contains("127.0.0.1") || text.contains("[127.0.0.1]:2222"),
            "{name} must name the loopback: {text}"
        );
        assert!(
            !text.contains("192.168.") && !text.contains("10.") && !text.contains("172.16."),
            "{name} must name no other address: {text}"
        );
        assert!(
            text.contains("fixture") || text.contains("[127.0.0.1]"),
            "{name} must name the example alias: {text}"
        );
    }
    assert!(files.session_config.ends_with("session.config"));
    let _ = config_value(&files.identity);
}

// ── the remote listing over the IPC ──────────────────────────

/// The file the **SFTP server** serves, so that a listing has something in it.
const REMOTE_FILE: &str = "hello.txt";

/// The handler that serves the **SFTP server** over the channel's stream.
///
/// The fixture knows nothing about SFTP: it hands the stream over and steps
/// back, which is what keeps `emuterra-sshcore` free of any dependency on
/// `emuterra-sshfs`.
fn sftp_handler(root: PathBuf) -> emuterra_sshcore::test_support::SubsystemHandler {
    std::sync::Arc::new(
        move |request: emuterra_sshcore::test_support::SubsystemRequest| {
            let root = root.clone();
            // The handler is called inside the server's event loop, so the
            // serving has to happen in a task of its own.
            tokio::spawn(async move {
                let server = emuterra_sshfs::test_server::TestServer::new(
                    root,
                    emuterra_sshfs::test_server::Faults::default(),
                );
                server.serve(request.stream).await;
            });
        },
    )
}

/// The window's **own** socket, and a client that asks it a question.
struct Ipc {
    endpoint: emuterra_ipc::Endpoint,
    _server: emuterra_ui::ipc_server::IpcServer,
    _dir: tempfile::TempDir,
}

impl Ipc {
    /// Binds a socket of its own, in a temporary directory, and hands the
    /// window back with the socket's bridge in it.
    fn bind(app: TerminalApp) -> (TerminalApp, Ipc) {
        let dir = tempfile::tempdir().expect("a temporary directory");
        // On Windows the endpoint is a **named pipe** and its name is the
        // **file name** of the path — so the name carries the directory's own
        // name, and two tests never bind one pipe.
        let unique = dir
            .path()
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        let socket = dir.path().join(format!("{unique}-ipc.sock"));
        let endpoint = emuterra_ipc::Endpoint::resolve(
            &socket.to_string_lossy(),
            &dir.path().join("none.sock"),
        );
        let prompts = app.prompt_bridge().expect("the window has a prompt bridge");
        let wakeup = emuterra_ui::ipc_server::Wakeup::default();
        let (server, bridge) = emuterra_ui::ipc_server::IpcServer::start(
            endpoint.clone(),
            1024 * 1024,
            256,
            Duration::from_secs(30),
            wakeup.clone(),
            prompts,
        )
        .expect("the socket is bound");
        let app = app.with_ipc(bridge, wakeup);
        (
            app,
            Ipc {
                endpoint,
                _server: server,
                _dir: dir,
            },
        )
    }
}

/// The IPC's **remote** listing answers with the server's own directory.
///
/// The window refused this for every remote session. Here the listing is asked
/// for **over the window's own socket**, against the **loopback fixture** with
/// a real SSH connection and a real SFTP server, and the answer carries the
/// server's own file.
#[test]
fn the_ipc_lists_a_remote_session_s_directory() {
    let fixture = Listing::serve("remote-list", &[REMOTE_FILE]);
    let mut app = fixture.window();
    let session = app.connect_the_fixture();
    let value = app.list_the_remote(session, "/");
    let entries = value["entries"].as_array().expect("the entries are there");
    let names: Vec<&str> = entries
        .iter()
        .filter_map(|entry| entry["name"].as_str())
        .collect();
    assert!(
        names.contains(&REMOTE_FILE),
        "the server's own file is in the listing: {names:?}"
    );
    let file = entries
        .iter()
        .find(|entry| entry["name"] == REMOTE_FILE)
        .expect("the file");
    assert_eq!(
        file["dir"],
        serde_json::json!(false),
        "and it is a file, not a directory"
    );
}

/// A fixture's SFTP server, the window over it, and the socket the listing is
/// asked on.
struct Listing {
    /// The test's own directory; the served folder is in it.
    _dir: TempDir,
    /// The runtime the server runs on — it has to outlive the window.
    _runtime: Runtime,
    /// The fixture's configuration files.
    files: emuterra_sshcore::test_support::FixtureFiles,
    /// The server: dropping it takes the port with it.
    _server: emuterra_sshcore::test_support::TestServerHandle,
}

impl Listing {
    /// A server that serves a folder holding `names`, all of them files.
    fn serve(tag: &str, names: &[&str]) -> Listing {
        Listing::with(tag, |root| {
            for name in names {
                std::fs::write(root.join(name), b"hello").expect("the file is written");
            }
        })
    }

    /// A server whose folder is filled by the caller — the shape the 1 001-entry
    /// boundary needs.
    fn filled(tag: &str, fill: impl Fn(&Path)) -> Listing {
        Listing::with(tag, fill)
    }

    fn with(tag: &str, fill: impl Fn(&Path)) -> Listing {
        let dir = TempDir::new(tag);
        let runtime = Runtime::new().expect("a runtime");
        let root = dir.path("root");
        std::fs::create_dir_all(&root).expect("the root is made");
        fill(&root);
        let host_key = ed25519_key();
        let client_key = ed25519_key();
        let listener = runtime
            .block_on(TcpListener::bind(("127.0.0.1", 0)))
            .expect("a listener");
        let port = listener.local_addr().expect("the address").port();
        let _server = runtime.block_on(spawn(
            ServerOptions {
                host_key: host_key.clone(),
                password: Some(PASSWORD.to_string()),
                authorized_keys: vec![client_key.public_key().clone()],
                subsystem: Some(sftp_handler(root.clone())),
                ..Default::default()
            },
            listener,
        ));
        let files = write_fixture(&dir.0, port, "tester", &host_key, &client_key)
            .expect("the fixture files are written");
        Listing {
            _dir: dir,
            _runtime: runtime,
            files,
            _server,
        }
    }

    /// The window with the product's own connector, and the socket it answers
    /// on.
    fn window(&self) -> Fixture {
        let (mut app, ipc) = Ipc::bind(a_window(&self.files.session_config));
        let local_session = emuterra_ui::ipc_server::WindowPort::list_tabs(&mut app)["tabs"]
            .as_array()
            .expect("the tabs are there")
            .first()
            .and_then(|tab| tab["id"].as_u64())
            .map(|id| id.to_string())
            .expect("the window has its own local tab");
        Fixture {
            app,
            ipc,
            local_session,
        }
    }
}

/// The window, its socket, and the two questions every listing test asks.
struct Fixture {
    app: TerminalApp,
    ipc: Ipc,
    /// The id of the window's **first** tab — the local shell the window was
    /// built with.
    local_session: String,
}

impl Fixture {
    /// Connects the fixture's alias and answers the **session's** tab — the id
    /// the IPC's own commands name.
    fn connect_the_fixture(&mut self) -> u64 {
        let tabs_before = tab_count(&self.app);
        start_a_connect(&mut self.app);
        wait_until(&mut self.app, "the session did not open", |app| {
            tab_count(app) > tabs_before
        });
        let listed = emuterra_ui::ipc_server::WindowPort::list_tabs(&mut self.app);
        let tabs = listed["tabs"].as_array().expect("the tabs are there");
        tabs.iter()
            .find(|tab| tab["title"] == ALIAS)
            .and_then(|tab| tab["id"].as_u64())
            .expect("the session's tab")
    }

    /// Asks the socket for a listing, and hands back the JSON it answered with.
    fn list_the_remote(&mut self, session: u64, path: &str) -> serde_json::Value {
        let endpoint = self.ipc.endpoint.clone();
        let path = path.to_string();
        let client = std::thread::spawn(move || {
            let mut client =
                emuterra_ipc::Client::new(endpoint, Duration::from_secs(30), 0, 1024 * 1024);
            client.call(emuterra_ipc::Command::ListFiles {
                session: session.to_string(),
                path,
            })
        });
        let deadline = Instant::now() + ARRIVAL_BOUND;
        let answer = loop {
            self.app.tick();
            if client.is_finished() {
                break client.join().expect("the client thread did not panic");
            }
            assert!(
                Instant::now() < deadline,
                "the remote listing did not answer in time"
            );
            std::thread::sleep(POLL);
        };
        let answer = answer.expect("the call answered");
        let data = match &answer.response {
            emuterra_ipc::Response::Ok(data) => data,
            other => panic!("the listing was refused: {other:?}"),
        };
        match data {
            emuterra_ipc::ResponseData::Json(value) => value.clone(),
            other => panic!("the answer is not JSON: {other:?}"),
        }
    }
}

/// **A listing the window cut says that it was cut**.
///
/// The B7 listing was answered on a worker and then **cut** to the window's
/// own `LIST_FILES_MAX_ENTRIES` — but the `truncated` flag in the answer was
/// the **server's**, and the server had cut nothing: its own row limit is
/// `transfer.file_list_limit`, two hundred thousand. A folder of 1 001 names
/// therefore answered a thousand of them and said that the answer was the
/// whole folder. A script or an assistant that reads `truncated: false` draws
/// the conclusion that a name it does not see is **not there**.
///
/// One fixture per count: the listing goes over the **session's own**
/// connection, and the three counts the finding names — one under the bound,
/// exactly on it, one over it — are three questions of three servers, so that
/// no answer can be the other folder's.
#[test]
fn the_ipc_says_when_a_remote_listing_is_cut() {
    let bound = emuterra_ui::app::LIST_FILES_MAX_ENTRIES;
    for count in [bound - 1, bound, bound + 1] {
        let fixture = Listing::filled(&format!("remote-list-{count}"), move |root| {
            for index in 0..count {
                std::fs::write(root.join(format!("f{index:05}.txt")), b"x").expect("the file");
            }
        });
        let mut app = fixture.window();
        let session = app.connect_the_fixture();
        let value = app.list_the_remote(session, "/");
        let entries = value["entries"].as_array().expect("a list");
        let whole = count <= bound;
        assert_eq!(
            entries.len(),
            if whole { count } else { bound },
            "a folder of {count} names was answered with {} entries",
            entries.len()
        );
        assert_eq!(
            value["truncated"],
            serde_json::json!(!whole),
            "a folder of {count} names against the window's bound of {bound}: {} entries, truncated {}",
            entries.len(),
            value["truncated"]
        );
        let names: Vec<&str> = entries
            .iter()
            .filter_map(|entry| entry["name"].as_str())
            .collect();
        assert_eq!(
            names.first().copied(),
            Some("f00000.txt"),
            "the answer begins with the folder's first name: {names:?}"
        );
        assert_eq!(
            names.last().copied(),
            Some(format!("f{:05}.txt", entries.len() - 1).as_str()),
            "and ends with the name the answer stops at: {names:?}"
        );
    }
}

/// The bytes one `ListFiles` answer's entry list may carry.
///
/// The bound the window calls its own. It is written out here because the
/// test is about the answer being **cut and said**: a test that read the
/// bound out of the same constant the code applies could not tell a cut
/// listing from a folder that simply happened to be smaller.
const ANSWER_MAX_BYTES: usize = 64 * 1024;

/// **The folder of long names is cut by the bytes, and says so.**
///
/// A thousand entries of ordinary names are forty kilobytes; a thousand names
/// a hundred and twenty bytes long are a hundred kilobytes, and a frame the
/// peer will not take is not a cut answer but a refused one. The bound is on
/// the **bytes** as well as the count, and the flag is the same flag: an
/// answer that left names out is a cut answer however it was cut.
#[test]
fn a_listing_of_long_names_is_cut_by_the_bytes_and_says_so() {
    let bound = emuterra_ui::app::LIST_FILES_MAX_ENTRIES;
    // (One hundred and twenty bytes and not two hundred: a Windows path is
    // allowed two hundred and sixty of them, and the test's own directory is
    // already most of the way there.)
    let long = "n".repeat(120);
    let long_len = long.len();
    let fixture = Listing::filled("remote-list-bytes", move |root| {
        for index in 0..bound {
            std::fs::write(root.join(format!("{long}{index:04}")), b"x").expect("the file");
        }
    });
    let mut app = fixture.window();
    let session = app.connect_the_fixture();

    let value = app.list_the_remote(session, "/");
    let entries = value["entries"].as_array().expect("a list");
    assert!(
        entries.len() < bound,
        "{} entries of {}-byte names fit under {} bytes without a word about it",
        entries.len(),
        long_len,
        ANSWER_MAX_BYTES
    );
    assert_eq!(
        value["truncated"],
        serde_json::json!(true),
        "the listing the bytes cut says so: {} entries, truncated {}",
        entries.len(),
        value["truncated"]
    );
    let text = serde_json::to_string(&value).expect("the answer is JSON");
    assert!(
        text.len() < ANSWER_MAX_BYTES + 4096,
        "and the answer is one the socket will take: {} bytes",
        text.len()
    );
}

/// **The local folder says so too.**
///
/// The window's own filesystem read carried **no** `truncated` key at all and
/// stopped at the bound, so the completeness of a local listing was not
/// answerable either. The two halves of `ListFiles` are one rule now, and the
/// local half is the cheap one to walk through the whole boundary.
#[test]
fn a_local_listing_says_whether_the_window_cut_it() {
    let bound = emuterra_ui::app::LIST_FILES_MAX_ENTRIES;
    let dir = TempDir::new("local-list-says");
    for count in [bound - 1, bound, bound + 1] {
        let folder = dir.path(&format!("f{count}"));
        std::fs::create_dir_all(&folder).expect("the folder is made");
        for index in 0..count {
            std::fs::write(folder.join(format!("n{index:05}")), b"x").expect("the file");
        }
        let fixture = Listing::serve("local-list-window", &[REMOTE_FILE]);
        let mut app = fixture.window();
        let session = app.local_session.clone();
        let value = emuterra_ui::ipc_server::WindowPort::list_files(
            &mut app.app,
            &session,
            &folder.to_string_lossy(),
        )
        .expect("the folder is listed");
        let entries = value["entries"].as_array().expect("a list");
        let whole = count <= bound;
        assert_eq!(
            entries.len(),
            if whole { count } else { bound },
            "a local folder of {count} names was answered with {} entries",
            entries.len()
        );
        assert_eq!(
            value["truncated"],
            serde_json::json!(!whole),
            "a local folder of {count} names, bound {bound}: {} entries, truncated {}",
            entries.len(),
            value["truncated"]
        );
    }
}
