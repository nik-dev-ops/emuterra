//! Closing a tab closes **every** connection the tab owns, even while the server is
//! flooding it.
//!
//! The defect: 12 panes across 10 tabs were flooded with `yes | head -c 50M`, nine tabs were
//! closed, and one connection stayed ESTABLISHED with 693 KB unread until the window
//! exited. The cause is in `emuterra-sshcore`'s driver (see
//! `crates/emuterra-sshcore/tests/driver_stop_flood.rs`); this is the same claim made through
//! the window: tabs open over the loopback fixture, the fixture floods them, the window stops
//! reading, the tabs are closed, and no connection of the fixture's port may remain.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use emuterra_sshcore::test_support::{ed25519_key, spawn, write_private_key, ServerOptions};
use emuterra_termcore::Key;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::session::Session;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;
use winit::keyboard::NamedKey;

/// How long a **question** may take to reach the window's panel, and how long a
/// connect may take to come back after it was answered.
///
/// **Five seconds**, like `tests/prompt.rs`'s `RELEASE_BOUND` and for the same
/// reason: the assertion is about a thread being released, not about how fast. A
/// bound tuned to this machine's idle speed would fail on a loaded runner for a
/// reason that has nothing to do with the trust decision.
const ARRIVAL_BOUND: Duration = Duration::from_secs(5);

/// How long one `tick` waits before asking again. Small, because the loop's bound
/// is the assertion and this is only the polling interval.
const POLL: Duration = Duration::from_millis(5);

/// The alias both tests connect through. `known_hosts` is keyed by the address that
/// was dialled, and that is what OpenSSH records.
const ALIAS: &str = "loopback";

/// The host the config names, which is what the dialog and the note show.
const HOST: &str = "127.0.0.1";

// -- fixtures ------------------------------------------------------------------

/// A directory the test may write in, removed when it goes out of scope.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-hkd-{tag}-{}-{:?}",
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

/// An ephemeral port that is then given up, so two servers can bind **the same** one.
///
/// It has to be the same port.
fn a_free_port() -> u16 {
    let probe = std::net::TcpListener::bind((HOST, 0)).expect("a probe listener");
    let port = probe.local_addr().expect("the probe address").port();
    drop(probe);
    port
}

/// Binds `port`, retrying while the previous server's socket is still being closed.
///
/// `TestServerHandle::drop` **aborts** the runner task rather than joining it, so
/// the listener can be held for a moment after the handle is gone. A fixed sleep
/// would be either too short (a flaky test) or too long (every run pays it); the
/// retry stops as soon as it works.
fn bind(runtime: &Runtime, port: u16) -> TcpListener {
    runtime.block_on(async {
        for attempt in 0..100u32 {
            match TcpListener::bind((HOST, port)).await {
                Ok(listener) => return listener,
                Err(e) if attempt == 99 => panic!("{HOST}:{port} never became free: {e}"),
                Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
        unreachable!("the loop returns or panics")
    })
}

/// Writes an empty store and a config naming it, and answers
/// `(config, known_hosts)`.
///
/// The identity is **not** written here: `write_private_key` takes the key by
/// reference and that key's type is `russh`'s, which this crate may not name. So the
/// caller writes it and passes the path, and nothing about the key's type ever
/// appears in this file.
///
/// ## `StrictHostKeyChecking` is written out rather than inherited
///
/// It is `ask` by default, but a fixture whose premise is in a parser default
/// nobody reading this file would know about is a fixture that stops testing
/// anything the day the default changes. Two tests depend on it directly: under
/// `ask` a changed key reaches the decider and "Connect anyway" is not drawn, and
/// under `no` both of those are the other way round.
fn write_the_wires(dir: &TempDir, port: u16, identity: &Path, strict: &str) -> (PathBuf, PathBuf) {
    let known_hosts = dir.path("known_hosts");
    std::fs::write(&known_hosts, "").expect("an empty store");

    let config = dir.path("config");
    std::fs::write(
        &config,
        format!(
            "Host {ALIAS}\n    HostName {HOST}\n    Port {port}\n    User tester\n    \
             IdentityFile {identity}\n    UserKnownHostsFile {known_hosts}\n    \
             StrictHostKeyChecking {strict}\n",
            identity = config_value(identity),
            known_hosts = config_value(&known_hosts),
        ),
    )
    .expect("the config is written");

    (config, known_hosts)
}

// -- the window ----------------------------------------------------------------

/// A window whose connector is **the product's** — `open_with_known_hosts`, the
/// function `main.rs` hands the window's `on_open_session`.
///
/// Not a copy of it: the whole point of this file is that the code path a double
/// click takes and the code path this test takes are the same call, and a copy
/// would let them drift the moment one of them changed.
///
/// The password half is wired the way the product wires it — a store, a policy and
/// a session cache — with a **`MemoryStore`**, because the OS keychain is a side
/// effect on the user's machine and a test must not have one. These hosts
/// authenticate with a key, so the password side is never asked.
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
    );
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

fn typed(c: char) -> Key {
    Key {
        code: emuterra_termcore::KeyCode::Char(c),
        shift: false,
        ctrl: false,
        alt: false,
    }
}

fn named(n: NamedKey) -> Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(n),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// Types `ALIAS` into the quick-connect row and presses `Enter`, which is the public
/// path into `start_connecting` and needs no hit map.
fn start_a_connect(app: &mut TerminalApp) {
    app.focus_search_box();
    for c in ALIAS.chars() {
        assert!(app.filter_press(typed(c)), "a character went to the row");
    }
    assert!(app.filter_press(named(NamedKey::Enter)), "Enter connects");
}

/// Ticks until `ready` says yes, or fails with the bound and the window's own state.
///
/// The note and the tab titles are in the panic because "no panel appeared within
/// five seconds" is a symptom and the state it happened in is the diagnosis: a
/// closed bridge, a connector that returned before asking, a name that resolved to
/// nothing.
fn wait_until(app: &mut TerminalApp, what: &str, ready: impl Fn(&TerminalApp) -> bool) {
    let deadline = Instant::now() + ARRIVAL_BOUND;
    loop {
        app.tick();
        if ready(app) {
            return;
        }
        assert!(Instant::now() < deadline, "{what} within {ARRIVAL_BOUND:?}");
        std::thread::sleep(POLL);
    }
}

fn established(port: u16) -> usize {
    let mut n = 0;
    for file in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let Ok(text) = std::fs::read_to_string(file) else {
            continue;
        };
        for line in text.lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 4 || cols[3] != "01" {
                continue;
            }
            let port_of = |addr: &str| {
                addr.rsplit(':')
                    .next()
                    .and_then(|p| u16::from_str_radix(p, 16).ok())
            };
            if port_of(cols[1]) == Some(port) || port_of(cols[2]) == Some(port) {
                n += 1;
            }
        }
    }
    n
}

fn remote_panes(app: &TerminalApp) -> usize {
    app.pane_host_names().iter().filter(|h| h.is_some()).count()
}

#[test]
fn closing_flooded_tabs_leaves_no_connection_open() {
    let dir = TempDir::new("flood");
    let runtime = Runtime::new().expect("a runtime");
    let port = a_free_port();
    let user_key = ed25519_key();
    let identity = dir.path("id_ed25519");
    write_private_key(&identity, &user_key).expect("the identity file is written");
    let (config, _known_hosts) = write_the_wires(&dir, port, &identity, "no");
    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key: ed25519_key(),
            authorized_keys: vec![user_key.public_key().clone()],
            // A flood: far more than the inbox and the channel window hold.
            greeting: Some("x".repeat(40_000_000)),
            ..Default::default()
        },
        bind(&runtime, port),
    ));

    let mut app = a_window(&config);
    // Three tabs, one connection each.
    for n in 1..=3 {
        start_a_connect(&mut app);
        wait_until(&mut app, "the tab connects", |a| remote_panes(a) >= n);
    }
    // The window stops reading now: the fixture's greeting fills every inbox.
    std::thread::sleep(Duration::from_millis(800));
    assert!(
        established(port) >= 2 * 3,
        "three connections are up before the close: {}",
        established(port)
    );

    // Close every ssh pane (highest index first), the way closing the tabs does.
    let hosts = app.pane_host_names();
    for index in (0..hosts.len()).rev() {
        if hosts[index].is_some() {
            app.close_pane(index);
        }
    }

    let deadline = Instant::now() + Duration::from_secs(2);
    while established(port) > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(25));
    }
    let left = established(port);
    drop(server);
    assert_eq!(left, 0, "a closed tab left a connection ESTABLISHED");
}
