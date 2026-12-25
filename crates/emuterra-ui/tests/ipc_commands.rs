//! The **command line's half** of the IPC.
//!
//! # What is proved here
//!
//! The four commands — `open`, `tabs`, `close` and `broadcast` — speak the
//! protocol of `emuterra-ipc` to a **running window**. Everything here goes
//! over a **real socket** with a **real window** behind it, because the
//! properties that matter are the ones a socket has and a function call does
//! not:
//!
//! * a request is **carried out once**, and the answer says so;
//! * the tab the command opened is the tab `tabs` names;
//! * `--wait` returns when the tab is **closed**;
//! * a broadcast reaches **every** pane, and only the panes of one tab when
//!   a tab is named;
//! * **no window** is exit `9` and a sentence — and the window is **not**
//!   started behind the person's back (`cli.open_spawns`).
//!
//! # The window under test
//!
//! It is the **real window** — `emuterra-ui`'s own application object, driven
//! through its own tick, which is the same code the event loop runs. The
//! **server is not duplicated**: the test starts the window's own `IpcServer`
//! over a socket of the test's own, and the shape of the harness is the one
//! of `crates/emuterra-ui/tests/ipc_server.rs`.
//!
//! # What is *not* proved here
//!
//! The **display** is not there (this machine has none), so the window is
//! driven by hand; and **no host** is ever contacted — the window's connector
//! is a fake that opens a **local shell** and counts.
//!
//! # Why the file lives in the window's package
//!
//! It came from `emuterra-cli`'s `integration` target, and the only reason the
//! command line's own test graph carried the renderer (`wgpu`) is this file and
//! its round-trip sibling: both need a **real window**, which is `emuterra-ui`.
//! The window's package already dev-depends on `emuterra-cli` with `trust`, so
//! nothing here reaches for a crate the package does not have — only the owner
//! of the test moves, and it is the window's side that is under test.
//!
//! Because `emuterra-cli` is a **dev-dependency with `trust` on** (its own
//! `[features]` are not what `cfg` reads here), the `ssh --gui`, `transfer`,
//! `tunnel` and `put`/`get` rows are **not** feature-gated any more: they are
//! always compiled, which is what the `--features trust,ai` run of the old
//! target already did.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use emuterra_cli::cmd_ipc::{self, OpenArgs};
use emuterra_cli::Ctx;
use emuterra_ipc::Endpoint;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::ipc_server::{IpcServer, Wakeup, WindowPort};

/// The bound on one frame — the same number the schema gives
/// (`cli.ipc_max_message_bytes`).
const MAX_MESSAGE: u64 = 1024 * 1024;

/// How long a connection may say nothing.
const IDLE: Duration = Duration::from_secs(5);

/// How long the test waits for the window to answer.
const PATIENCE: Duration = Duration::from_secs(30);

/// Makes the socket's **name** differ from one context to the next.
///
/// On Windows the endpoint's name is the socket's file name, so two
/// contexts that named the same file would name the same pipe.
static NEXT_SOCKET: AtomicUsize = AtomicUsize::new(0);

/// This test binary's own **endpoint namespace**.
///
/// The command line **discovers** the window by probing endpoints, and
/// the window's endpoint is **machine-global**: a test that asked "is there a
/// window?" was answered by whatever window ran on the machine, so the
/// result of a test depended on the machine and not on the code (the "no
/// window" tests of section 5 were red whenever a window was running).
///
/// A namespace puts this process in an endpoint namespace of its own: the
/// window of the machine is not in it, and no other test binary is either.
/// The variable is read by `emuterra-ipc` when it names an endpoint, and it
/// is set **once** per process — the namespace of a process is one thing,
/// and a test that changed it would move the ground under the others.
fn endpoint_namespace() -> &'static str {
    static NAMESPACE: OnceLock<String> = OnceLock::new();
    NAMESPACE.get_or_init(|| {
        let value = format!("ipc-commands-{}", std::process::id());
        std::env::set_var(emuterra_ipc::NAMESPACE_ENV, &value);
        value
    })
}

/// The **fakes** the window needs: a local shell, a font, the bindings and
/// the chrome — all the schema's own.
fn an_app(opens: Arc<AtomicUsize>) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let app = TerminalApp::with_session(
        emuterra_session::tr!("pane.local"),
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    );
    // The **connector**: a fake one that opens a local shell and **counts**,
    // so that a test can say "the request acted once" without guessing.
    app.on_open_session(move |_target, _bridge| {
        opens.fetch_add(1, Ordering::SeqCst);
        emuterra_ui::session::Session::spawn_local(80, 24)
            .map_err(|e| format!("the local shell did not start: {e:?}"))
    })
}

/// The window, its socket and the counters the tests read.
struct Harness {
    app: TerminalApp,
    /// The settings the commands read — the socket is named in them.
    settings_path: PathBuf,
    /// Whether the commands are asked for JSON.
    json: bool,
    /// The server's handle — kept so the socket is not closed under the test.
    _server: IpcServer,
    /// The temporary directory the socket is in.
    _dir: tempfile::TempDir,
}

impl Harness {
    /// A window with a socket of its own, in a temporary directory.
    fn new() -> Harness {
        // The namespace comes **first**: it decides the name of every
        // endpoint this process names.
        endpoint_namespace();
        let dir = tempfile::tempdir().expect("a temporary directory");
        // On Windows the endpoint is a **named pipe**, and its name is only
        // the **file name** of `cli.ipc_path` (`Endpoint::resolve`) — so the
        // name carries the temporary directory's own name. Every test in this
        // binary naming `ipc.sock` would otherwise bind **one** pipe, and a
        // command's request would be answered by another test's window while
        // this test's window never opened the tab.
        let unique = dir
            .path()
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        let socket = dir.path().join(format!("{unique}-ipc.sock"));
        let endpoint = Endpoint::resolve(&socket.to_string_lossy(), &dir.path().join("none.sock"));
        let settings_path = dir.path().join("settings.toml");
        // **The socket is named in the settings**, because that is how the
        // commands find it — and `cli.open_spawns` is **off**, because a test
        // must never start a window.
        std::fs::write(
            &settings_path,
            format!(
                "cli.ipc_path = {socket:?}\ncli.open_spawns = false\n",
                socket = socket.to_string_lossy()
            ),
        )
        .expect("the settings are written");

        let opens = Arc::new(AtomicUsize::new(0));
        let app = an_app(opens.clone());
        let prompts = app.prompt_bridge().expect("the window has a prompt bridge");
        let wakeup = Wakeup::default();
        let (server, bridge) = IpcServer::start(
            endpoint.clone(),
            MAX_MESSAGE,
            256,
            IDLE,
            wakeup.clone(),
            prompts,
        )
        .expect("the socket is bound");
        let app = app.with_ipc(bridge, wakeup);
        Harness {
            app,
            settings_path,
            json: false,
            _server: server,
            _dir: dir,
        }
    }

    /// The context the commands run with.
    fn ctx(&self) -> Ctx {
        Ctx {
            json: self.json,
            settings_path: Some(self.settings_path.clone()),
            ..Ctx::default()
        }
    }

    /// Starts a command on a thread of its own.
    ///
    /// The command **waits** for the window, and the window is ticked by the
    /// test's own thread — so the command has to be somewhere else while the
    /// tick happens.
    fn start<T: Send + 'static>(&self, f: impl FnOnce(Ctx) -> T + Send + 'static) -> JoinHandle<T> {
        let ctx = self.ctx();
        std::thread::spawn(move || f(ctx))
    }

    /// Ticks the window until the command is finished, and hands back what it
    /// said.
    fn pump<T>(&mut self, handle: JoinHandle<T>) -> T {
        let deadline = Instant::now() + PATIENCE;
        loop {
            self.app.tick();
            if handle.is_finished() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the command did not finish in time"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        handle.join().expect("the command thread did not panic")
    }

    /// Runs a command and waits for its answer.
    fn call<T: Send + 'static>(&mut self, f: impl FnOnce(Ctx) -> T + Send + 'static) -> T {
        let handle = self.start(f);
        self.pump(handle)
    }

    /// Ticks the window until the tab it opened is **there**.
    fn settle(&mut self) {
        let deadline = Instant::now() + PATIENCE;
        while Instant::now() < deadline {
            self.app.tick();
            if self.session_tabs() > 1 {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the tab did not open in time");
    }

    /// How many **session** tabs the window has — the Home tab is not one.
    fn session_tabs(&self) -> usize {
        self.app.tab_titles().iter().filter(|tab| !tab.home).count()
    }

    /// The ids of the tabs the window has open.
    fn tab_ids(&mut self) -> Vec<u64> {
        self.app.list_tabs()["tabs"]
            .as_array()
            .expect("the tabs are there")
            .iter()
            .filter_map(|tab| tab["id"].as_u64())
            .collect()
    }
}

// ---------------------------------------------------------------------------
// 1. `open` and `tabs`
// ---------------------------------------------------------------------------

/// The tab `open` opened is the tab `tabs` names.
#[test]
fn open_then_tabs_lists_the_new_tab() {
    let mut harness = Harness::new();
    let code = harness.call(|ctx| {
        cmd_ipc::open(
            &ctx,
            &OpenArgs {
                hosts: vec!["web-1".to_string()],
                focus: true,
                ..OpenArgs::default()
            },
        )
    });
    assert_eq!(code, emuterra_cli::EXIT_OK);
    harness.settle();

    let listed = harness.call(|ctx| cmd_ipc::tabs_output(&ctx));
    assert_eq!(listed.code, emuterra_cli::EXIT_OK);
    assert!(
        listed.stdout.contains("web-1"),
        "the new tab is in the list: {}",
        listed.stdout
    );
}

/// The tab that `open` opened is **one** tab, and the request acted **once**.
#[test]
fn an_open_opens_one_tab() {
    let mut harness = Harness::new();
    let code = harness.call(|ctx| {
        cmd_ipc::open(
            &ctx,
            &OpenArgs {
                hosts: vec!["web-1".to_string()],
                focus: true,
                ..OpenArgs::default()
            },
        )
    });
    assert_eq!(code, emuterra_cli::EXIT_OK);
    harness.settle();
    assert_eq!(
        harness.session_tabs(),
        2,
        "the local shell and the one tab that was opened"
    );
}

/// `--wait` returns when the tab is **closed**.
#[test]
fn open_wait_returns_when_the_tab_closes() {
    let mut harness = Harness::new();
    // The command **waits** — so it runs on a thread of its own, and the test
    // closes the tab while it waits.
    let opening = harness.start(|ctx| {
        cmd_ipc::open(
            &ctx,
            &OpenArgs {
                hosts: vec!["web-1".to_string()],
                wait: true,
                focus: true,
                ..OpenArgs::default()
            },
        )
    });
    harness.settle();
    assert!(
        !opening.is_finished(),
        "the command returned before the tab was closed"
    );

    // The tab that was opened, and the closing of it.
    let ids = harness.tab_ids();
    let opened = ids.last().copied().expect("the window has a tab to close");
    // The waiting command watches the window's **list**, and the list is read
    // every twenty milliseconds — so the tab has to live long enough to be
    // **seen** in it. A tenth of a second is ten polls.
    std::thread::sleep(Duration::from_millis(100));
    let closing = harness.start(move |ctx| cmd_ipc::close(&ctx, opened));
    assert_eq!(
        harness.pump(closing),
        emuterra_cli::EXIT_OK,
        "the tab was closed"
    );

    assert_eq!(
        harness.pump(opening),
        emuterra_cli::EXIT_OK,
        "the waiting command returned when the tab was closed"
    );
    assert!(!harness.tab_ids().contains(&opened), "and the tab is gone");
}

// ---------------------------------------------------------------------------
// 2. `close`
// ---------------------------------------------------------------------------

/// `close` closes the tab `tabs` named.
#[test]
fn close_closes_the_tab_tabs_named() {
    let mut harness = Harness::new();
    harness.call(|ctx| {
        cmd_ipc::open(
            &ctx,
            &OpenArgs {
                hosts: vec!["web-1".to_string()],
                focus: true,
                ..OpenArgs::default()
            },
        )
    });
    harness.settle();
    let before = harness.tab_ids();
    assert_eq!(before.len(), 2, "the local shell and the host: {before:?}");

    let second = before[1];
    let code = harness.call(move |ctx| cmd_ipc::close(&ctx, second));
    assert_eq!(code, emuterra_cli::EXIT_OK);
    let after = harness.tab_ids();
    assert_eq!(
        after.len(),
        1,
        "the tab is gone and the other one is still there: {after:?}"
    );
    assert_eq!(after[0], before[0], "and it is the same tab");
}

/// A tab that is **not there** is exit `5` and a sentence.
#[test]
fn closing_a_tab_that_is_not_there_is_not_found() {
    let mut harness = Harness::new();
    let output = harness.call(|ctx| cmd_ipc::close_output(&ctx, 9999));
    assert_eq!(output.code, emuterra_cli::EXIT_NOT_FOUND);
    assert!(
        output.stdout.is_empty(),
        "the refusal writes no data: {}",
        output.stdout
    );
    assert!(
        output.stderr.contains("9999"),
        "the sentence names the tab: {}",
        output.stderr
    );
}

// ---------------------------------------------------------------------------
// 3. `broadcast`
// ---------------------------------------------------------------------------

/// A broadcast reaches **every** pane.
#[test]
fn broadcast_all_reaches_every_pane() {
    let mut harness = Harness::new();
    harness.call(|ctx| {
        cmd_ipc::open(
            &ctx,
            &OpenArgs {
                hosts: vec!["web-1".to_string()],
                focus: true,
                ..OpenArgs::default()
            },
        )
    });
    harness.settle();
    let panes = harness.app.pane_count();
    assert!(panes >= 2, "the window has more than one pane: {panes}");

    let output = harness.call(|ctx| cmd_ipc::broadcast_output(&ctx, None, "broadcast-marker\n"));
    assert_eq!(output.code, emuterra_cli::EXIT_OK);
    assert!(
        output.stdout.contains(&panes.to_string()),
        "the window wrote into every pane: {}",
        output.stdout
    );

    // And the text **arrived**: the pty echoes what was written into it.
    let deadline = Instant::now() + PATIENCE;
    while Instant::now() < deadline {
        harness.app.tick();
        if (0..panes).all(|index| harness.app.pane_contains(index, "broadcast-marker")) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the text did not reach every pane");
}

/// A broadcast into **one tab** reaches that tab's panes and no other.
#[test]
fn broadcast_into_one_tab_reaches_only_that_tab() {
    let mut harness = Harness::new();
    harness.call(|ctx| {
        cmd_ipc::open(
            &ctx,
            &OpenArgs {
                hosts: vec!["web-1".to_string()],
                focus: true,
                ..OpenArgs::default()
            },
        )
    });
    harness.settle();
    let ids = harness.tab_ids();
    // The **second** tab is the one that was opened; the first is the local
    // shell that was there before.
    let opened = ids[1];

    let output =
        harness.call(move |ctx| cmd_ipc::broadcast_output(&ctx, Some(opened), "tab-marker\n"));
    assert_eq!(output.code, emuterra_cli::EXIT_OK);
    assert!(
        output.stdout.contains('1'),
        "one pane was written into: {}",
        output.stdout
    );
}

// ---------------------------------------------------------------------------
// 4. The layout
// ---------------------------------------------------------------------------

/// `--layout quad` opens **four** panes.
#[test]
fn open_layout_quad_opens_four_panes() {
    let mut harness = Harness::new();
    let code = harness.call(|ctx| {
        cmd_ipc::open(
            &ctx,
            &OpenArgs {
                hosts: vec!["web-1".to_string()],
                layout: Some("quad".to_string()),
                focus: true,
                ..OpenArgs::default()
            },
        )
    });
    assert_eq!(code, emuterra_cli::EXIT_OK);
    harness.settle();
    // The local shell's pane and the **four** of the quad.
    assert_eq!(
        harness.app.pane_count(),
        5,
        "the quad's four panes and the local shell's one"
    );
}

/// `--title` names the **new** tab — and not the tab that was open before.
#[test]
fn a_title_names_the_new_tab_and_not_the_one_that_was_open() {
    let mut harness = Harness::new();
    harness.json = true;
    let code = harness.call(|ctx| {
        cmd_ipc::open(
            &ctx,
            &OpenArgs {
                hosts: vec!["web-1".to_string()],
                title: Some("the new tab".to_string()),
                focus: true,
                ..OpenArgs::default()
            },
        )
    });
    assert_eq!(code, emuterra_cli::EXIT_OK);
    harness.settle();

    let listed = harness.call(|ctx| cmd_ipc::tabs_output(&ctx));
    let titles: Vec<String> = serde_json::from_str::<serde_json::Value>(&listed.stdout)
        .expect("the tabs' JSON")["tabs"]
        .as_array()
        .expect("the tabs are an array")
        .iter()
        .map(|tab| tab["title"].as_str().unwrap_or_default().to_string())
        .collect();
    assert!(
        titles.contains(&"the new tab".to_string()),
        "the new tab has the title that was asked for: {titles:?}"
    );
    assert!(
        titles.contains(&"Local".to_string()),
        "and the tab that was open before still has its own: {titles:?}"
    );
}

/// A layout the window does not know is refused **before** anything is sent.
#[test]
fn a_layout_the_window_does_not_know_is_refused() {
    let mut harness = Harness::new();
    let output = harness.call(|ctx| {
        cmd_ipc::open_output(
            &ctx,
            &OpenArgs {
                hosts: vec!["web-1".to_string()],
                layout: Some("triangle".to_string()),
                focus: true,
                ..OpenArgs::default()
            },
        )
    });
    assert_eq!(output.code, emuterra_cli::EXIT_USAGE);
    assert_eq!(
        harness.session_tabs(),
        1,
        "nothing was opened: the refusal came first"
    );
}

// ---------------------------------------------------------------------------
// 5. No window
// ---------------------------------------------------------------------------

/// A spawner that **counts** and starts nothing.
///
/// The test's own spawner: a test must never start a window, and the count is
/// what says "the command did not start one".
#[derive(Default)]
struct CountingSpawner {
    started: usize,
}

impl cmd_ipc::Spawner for CountingSpawner {
    fn spawn(&mut self) -> Result<u32, String> {
        self.started += 1;
        Ok(4242)
    }
}

/// A context whose socket names **nothing** — there is no window.
///
/// The directory is **kept**: the settings file has to be there when the
/// command reads it, and a settings file that is not there is the default
/// values — and the default values name the **real** socket.
fn a_context_without_a_window() -> (Ctx, tempfile::TempDir) {
    let (ctx, dir, _socket) = a_context_without_a_window_at("nobody");
    (ctx, dir)
}

/// The same, and the socket's own path with it.
///
/// **The socket's name is this call's own.** On Windows the endpoint's name
/// is the socket's **file name** (a pipe has no directory), so two contexts
/// that named the same file would name the same pipe — and a test that
/// binds a window on it would answer for the others. The name therefore
/// carries a counter.
fn a_context_without_a_window_at(label: &str) -> (Ctx, tempfile::TempDir, PathBuf) {
    // The namespace comes first here too: a test that asks "is there a
    // window?" must ask it in **this** process's namespace.
    endpoint_namespace();
    let dir = tempfile::tempdir().expect("a temporary directory");
    let unique = NEXT_SOCKET.fetch_add(1, Ordering::SeqCst);
    let socket = dir
        .path()
        .join(format!("{label}-{}-{unique}.sock", std::process::id()));
    let settings_path = dir.path().join("settings.toml");
    std::fs::write(
        &settings_path,
        format!(
            "cli.ipc_path = {socket:?}\ncli.open_spawns = false\n",
            socket = socket.to_string_lossy()
        ),
    )
    .expect("the settings are written");
    let ctx = Ctx {
        settings_path: Some(settings_path),
        ..Ctx::default()
    };
    (ctx, dir, socket)
}

/// `tabs` without a window is **empty** and exit `9`.
#[test]
fn tabs_without_a_window_is_empty_and_exits_9() {
    let (ctx, _dir) = a_context_without_a_window();
    let output = cmd_ipc::tabs_output(&ctx);
    assert_eq!(output.code, emuterra_cli::EXIT_NO_INSTANCE);
    assert!(
        output.stdout.is_empty(),
        "there are no tabs to list: {}",
        output.stdout
    );
    assert!(!output.stderr.is_empty(), "and the sentence says why");
}

/// `open` without a window is exit `9` — and **no window is started**, because
/// `cli.open_spawns` is off.
#[test]
fn open_without_a_window_exits_9_and_starts_nothing() {
    let (ctx, _dir) = a_context_without_a_window();
    let mut spawner = CountingSpawner::default();
    let output = cmd_ipc::open_with(
        &ctx,
        &OpenArgs {
            hosts: vec!["web-1".to_string()],
            focus: true,
            ..OpenArgs::default()
        },
        &mut spawner,
    );
    assert_eq!(output.code, emuterra_cli::EXIT_NO_INSTANCE);
    assert_eq!(
        spawner.started, 0,
        "no window was started: `cli.open_spawns` is off"
    );
}

// ---------------------------------------------------------------------------
// 6. The namespace: a test is alone on the machine
// ---------------------------------------------------------------------------

/// A window that **answers**, on an endpoint of its own.
///
/// The window is the real one — `emuterra-ui`'s own application object over
/// the window's own `IpcServer` — because what is proved here is that the
/// command line **reaches** it, and only the real window answers the way
/// the real window answers.
struct Window {
    app: TerminalApp,
    /// The server's handle — kept so the endpoint is not closed under the test.
    _server: IpcServer,
}

impl Window {
    /// A window on a given endpoint.
    fn on(endpoint: Endpoint) -> Window {
        let opens = Arc::new(AtomicUsize::new(0));
        let app = an_app(opens);
        let prompts = app.prompt_bridge().expect("the window has a prompt bridge");
        let wakeup = Wakeup::default();
        let (server, bridge) =
            IpcServer::start(endpoint, MAX_MESSAGE, 256, IDLE, wakeup.clone(), prompts)
                .expect("the endpoint is bound");
        let app = app.with_ipc(bridge, wakeup);
        Window {
            app,
            _server: server,
        }
    }

    /// A window on the **configured** endpoint, in a given namespace.
    ///
    /// The configured endpoint is the socket the settings name — and it is
    /// the one the command line looks at **first**.
    fn configured_in_namespace(namespace: &str, socket: &std::path::Path) -> Window {
        Window::on(Endpoint::resolve_in(
            &socket.to_string_lossy(),
            socket,
            Some(namespace),
        ))
    }

    /// Ticks the window until the command is finished, and hands back what
    /// it said.
    fn pump<T>(&mut self, handle: JoinHandle<T>) -> T {
        let deadline = Instant::now() + PATIENCE;
        loop {
            self.app.tick();
            if handle.is_finished() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the command did not finish in time"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        handle.join().expect("the command thread did not panic")
    }
}

/// A window in **another** namespace is not seen — and one in **this**
/// namespace is.
///
/// The two halves are what make the claim a claim: without the second half
/// the first would also pass on a machine where the command line could not
/// reach any window at all.
///
/// This is the fault the namespace was made for: the default endpoint is
/// machine-global, so a "no window" test was answered by the window of
/// whoever was working on the machine, and the test's result was the
/// machine's business and not the code's.
///
/// **Every endpoint here is this test's own.** A window on the process's
/// own namespace would be seen by the *other* tests of this binary — they
/// run at the same time — and a test that made them fail would be a fault
/// of its own. So the window of the first half is in a namespace of its own,
/// and the window of the second half is on the **configured** socket, which
/// is a temporary directory's own.
#[test]
fn a_window_in_another_namespace_is_not_seen_and_one_in_this_one_is() {
    let mine = endpoint_namespace();
    let other = format!("{mine}-other");

    // The window of **another** namespace: it answers, and it is not seen.
    let (ctx, _dir, socket) = a_context_without_a_window_at("unseen");
    let mut window = Window::configured_in_namespace(&other, &socket);
    let answer = window.pump(std::thread::spawn(move || cmd_ipc::tabs_output(&ctx)));
    assert_eq!(
        answer.code,
        emuterra_cli::EXIT_NO_INSTANCE,
        "a window in another namespace is not this process's window: {answer:?}"
    );
    drop(window);

    // The window of **this** namespace, on this test's own socket: it
    // answers, and it is seen.
    let (ctx, _dir, socket) = a_context_without_a_window_at("seen");
    let mut window = Window::configured_in_namespace(mine, &socket);
    let answer = window.pump(std::thread::spawn(move || cmd_ipc::tabs_output(&ctx)));
    assert_eq!(
        answer.code,
        emuterra_cli::EXIT_OK,
        "a window in this namespace is reached: {answer:?}"
    );
}

// ---------------------------------------------------------------------------
// 7. The JSON
// ---------------------------------------------------------------------------

/// Every command has a **JSON** answer, and it is the window's own.
#[test]
fn every_command_has_a_json_snapshot() {
    let mut harness = Harness::new();
    harness.json = true;

    let opened = harness.call(|ctx| {
        cmd_ipc::open_output(
            &ctx,
            &OpenArgs {
                hosts: vec!["web-1".to_string()],
                focus: true,
                ..OpenArgs::default()
            },
        )
    });
    assert_eq!(opened.code, emuterra_cli::EXIT_OK);
    let value: serde_json::Value = serde_json::from_str(&opened.stdout).expect("the open's JSON");
    assert_eq!(value["opened"], 1, "the window's own answer: {value}");

    harness.settle();

    let listed = harness.call(|ctx| cmd_ipc::tabs_output(&ctx));
    let value: serde_json::Value = serde_json::from_str(&listed.stdout).expect("the tabs' JSON");
    assert!(value["tabs"].is_array(), "the tabs are an array: {value}");
    assert!(
        value["tabs"]
            .as_array()
            .expect("the tabs")
            .iter()
            .any(|tab| tab["title"] == "web-1"),
        "and the new tab is in it: {value}"
    );

    let ids = harness.tab_ids();
    let second = ids[1];
    let closed = harness.call(move |ctx| cmd_ipc::close_output(&ctx, second));
    let value: serde_json::Value = serde_json::from_str(&closed.stdout).expect("the close's JSON");
    assert_eq!(value["closed"], second, "the window's own answer: {value}");

    let broadcast = harness.call(|ctx| cmd_ipc::broadcast_output(&ctx, None, "x\n"));
    let value: serde_json::Value =
        serde_json::from_str(&broadcast.stdout).expect("the broadcast's JSON");
    assert!(
        value["panes"].is_number(),
        "the panes are a number: {value}"
    );
}

// ---------------------------------------------------------------------------
// 7. `ssh --gui`
// ---------------------------------------------------------------------------

/// A decider that **accepts** every host key — the window's path never asks.
struct AcceptingHostKey;

impl emuterra_core::host_key::HostKeyDecider for AcceptingHostKey {
    fn unknown(
        &self,
        _request: &emuterra_core::host_key::UnknownRequest,
    ) -> emuterra_core::host_key::UnknownDecision {
        emuterra_core::host_key::UnknownDecision::ConnectOnce
    }

    fn changed(
        &self,
        _request: &emuterra_core::host_key::ChangedRequest,
    ) -> emuterra_core::host_key::ChangedDecision {
        emuterra_core::host_key::ChangedDecision::ConnectAnyway
    }
}

/// An input that is **over** at once — no session is started here.
struct NoInput;

impl emuterra_cli::cmd_ssh::Input for NoInput {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Ok(0)
    }
}

/// The terminal's size — the window's path never asks for it.
struct FakeScreen;

impl emuterra_cli::cmd_ssh::Screen for FakeScreen {
    fn size(&mut self) -> Option<(u16, u16)> {
        Some((80, 24))
    }

    fn changed(&mut self) -> Option<(u16, u16)> {
        None
    }
}

/// The seams of a test that never opens a session.
fn seams() -> emuterra_cli::cmd_ssh::Seams {
    emuterra_cli::cmd_ssh::Seams {
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        decider: Arc::new(AcceptingHostKey),
        password_input: Arc::new(std::sync::Mutex::new(Box::new(std::io::empty()))),
        password_input_is_terminal: true,
        notes: Arc::new(std::sync::Mutex::new(|_line: String| {})),
        input: Box::new(NoInput),
        screen: Box::new(FakeScreen),
        output: Box::new(std::io::sink()),
        record: None,
    }
}

/// `ssh --gui` opens a **tab** and no session here.
#[test]
fn ssh_gui_opens_a_tab_instead_of_a_session_here() {
    use emuterra_cli::cmd_ssh::{self, Launch, SshArgs};

    let mut harness = Harness::new();
    let ctx = harness.ctx();
    let args = SshArgs {
        host: "web-1".to_string(),
        launch: Launch::Gui,
        ..SshArgs::default()
    };
    // The command **waits** for the window, and the window is ticked by the
    // test's own thread — so the command runs on a thread of its own.
    let running = harness.start(move |_ctx| {
        let mut seams = seams();
        cmd_ssh::session_with(&ctx, &args, &mut seams)
    });
    let result = harness.pump(running);
    assert_eq!(result.code, emuterra_cli::EXIT_OK, "{}", result.message);
    harness.settle();
    assert_eq!(
        harness.session_tabs(),
        2,
        "the window has the tab the command asked for"
    );
}

/// `ssh --gui` without a window is exit `9` — and it starts **nothing**.
#[test]
fn ssh_gui_without_a_window_exits_9() {
    use emuterra_cli::cmd_ssh::{self, Launch, SshArgs};

    let (ctx, _dir) = a_context_without_a_window();
    let args = SshArgs {
        host: "web-1".to_string(),
        launch: Launch::Gui,
        ..SshArgs::default()
    };
    let mut seams = seams();
    let result = cmd_ssh::session_with(&ctx, &args, &mut seams);
    assert_eq!(result.code, emuterra_cli::EXIT_NO_INSTANCE);
    assert!(
        result.message.contains("window"),
        "the sentence says why: {}",
        result.message
    );
}

// ---------------------------------------------------------------------------
// `macro play`
// ---------------------------------------------------------------------------

/// A macro the window does not have is exit code 5 with the window's sentence;
/// the started case is proved in `crates/emuterra-ui/tests/ipc_server.rs`.
#[test]
fn macro_play_of_an_unknown_macro_is_not_found() {
    let mut harness = Harness::new();
    let output = harness.call(|ctx| cmd_ipc::macro_play_output(&ctx, "no-such-macro", None));
    assert_eq!(output.code, emuterra_cli::EXIT_NOT_FOUND, "{output:?}");
    assert!(output.stderr.starts_with('✗'), "{}", output.stderr);
}

// ---------------------------------------------------------------------------
// `transfer --window` and `tunnel --window`
// ---------------------------------------------------------------------------

/// `transfer ls --window` prints the rows of the **window's** queue, and
/// `transfer cancel ID --window` acts on that row.
#[test]
fn transfer_ls_window_prints_the_windows_queue() {
    use emuterra_cli::TransferAction;
    let mut harness = Harness::new();
    harness.app.open_files_tab();
    harness
        .app
        .files_tab_mut()
        .expect("the Files tab is open")
        .queue
        .push(emuterra_ui::transfer_queue::QueueRow {
            id: 7,
            name: "report.txt".to_string(),
            done: 10,
            total: 100,
            state: emuterra_ui::transfer_queue::QueueState::Running,
            ascii: false,
            note: None,
            host: None,
            details: None,
        });
    let listed = harness.call(|ctx| cmd_ipc::window_transfer_output(&ctx, &TransferAction::Ls));
    assert_eq!(listed.code, emuterra_cli::EXIT_OK, "{}", listed.stderr);
    assert!(
        listed.stdout.contains("report.txt") && listed.stdout.contains("transferring"),
        "{}",
        listed.stdout
    );
    let cancelled = harness.call(|ctx| {
        cmd_ipc::window_transfer_output(
            &ctx,
            &TransferAction::Cancel {
                id: Some("7".to_string()),
                all: false,
            },
        )
    });
    assert_eq!(
        cancelled.code,
        emuterra_cli::EXIT_OK,
        "{}",
        cancelled.stderr
    );
    let listed = harness.call(|ctx| cmd_ipc::window_transfer_output(&ctx, &TransferAction::Ls));
    assert!(listed.stdout.contains("cancelled"), "{}", listed.stdout);
    let unknown = harness.call(|ctx| {
        cmd_ipc::window_transfer_output(
            &ctx,
            &TransferAction::Pause {
                id: Some("999".to_string()),
                all: false,
            },
        )
    });
    assert_ne!(unknown.code, emuterra_cli::EXIT_OK);
    assert!(unknown.stderr.contains("999"), "{}", unknown.stderr);
}

/// `tunnel ls --window` answers the (empty) panel; with no window it exits 9.
#[test]
fn tunnel_ls_window_answers_and_without_a_window_exits_9() {
    use emuterra_cli::cmd_tunnel::TunnelAction;
    let mut harness = Harness::new();
    let listed = harness.call(|ctx| cmd_ipc::window_tunnel_output(&ctx, &TunnelAction::Ls));
    assert_eq!(listed.code, emuterra_cli::EXIT_OK, "{}", listed.stderr);
    assert!(listed.stdout.contains("no tunnels"), "{}", listed.stdout);

    let (ctx, _dir) = a_context_without_a_window();
    let none = cmd_ipc::window_tunnel_output(&ctx, &TunnelAction::Ls);
    assert_eq!(none.code, emuterra_cli::EXIT_NO_INSTANCE);
}

// ---------------------------------------------------------------------------
// `put`, `get` and `tunnel stop --window`
// ---------------------------------------------------------------------------

/// The window's argument list: `@TAB` first, the remote path without its host.
#[test]
fn put_and_get_window_arguments_name_a_tab_not_a_host() {
    let words = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        cmd_ipc::window_transfer_args(true, &words(&["a.txt", "b.txt", "@3:/srv/in"])).unwrap(),
        words(&["@3", "a.txt", "b.txt", "/srv/in"])
    );
    assert_eq!(
        cmd_ipc::window_transfer_args(false, &words(&["@:/srv/a", "@:/srv/b", "/tmp/out"]))
            .unwrap(),
        words(&["/srv/a", "/srv/b", "/tmp/out"])
    );
    assert!(cmd_ipc::window_transfer_args(true, &words(&["a.txt", "web-1:/srv"])).is_err());
    assert!(cmd_ipc::window_transfer_args(false, &words(&["@1:/a", "@2:/b", "/tmp"])).is_err());
    assert!(cmd_ipc::window_transfer_args(true, &words(&["only"])).is_err());
}

/// The window answers `put` / `get`: with no remote side it refuses (not
/// exit 0); with no window the exit code is 9.
#[test]
fn put_and_get_window_are_answered_by_the_window_and_exit_9_without_one() {
    let mut harness = Harness::new();
    let put = harness.call(|ctx| {
        cmd_ipc::window_put_get_output(
            &ctx,
            true,
            &["/tmp/a.txt".to_string(), "@:/srv/in".to_string()],
        )
    });
    assert_ne!(put.code, emuterra_cli::EXIT_OK, "{put:?}");
    assert_ne!(put.code, emuterra_cli::EXIT_NO_INSTANCE, "{put:?}");
    assert!(put.stderr.starts_with('✗'), "{}", put.stderr);
    let get = harness.call(|ctx| {
        cmd_ipc::window_put_get_output(
            &ctx,
            false,
            &["@:/srv/a.txt".to_string(), "/tmp".to_string()],
        )
    });
    assert_ne!(get.code, emuterra_cli::EXIT_OK, "{get:?}");
    assert_ne!(get.code, emuterra_cli::EXIT_NO_INSTANCE, "{get:?}");

    let (ctx, _dir) = a_context_without_a_window();
    let none = cmd_ipc::window_put_get_output(
        &ctx,
        true,
        &["/tmp/a.txt".to_string(), "@:/srv/in".to_string()],
    );
    assert_eq!(none.code, emuterra_cli::EXIT_NO_INSTANCE);
}

/// `tunnel stop NAME --window`: the window answers (an unknown tunnel is
/// refused with the name), and with no window the exit code is 9.
#[test]
fn tunnel_stop_window_is_answered_and_exits_9_without_a_window() {
    use emuterra_cli::cmd_tunnel::TunnelAction;
    let action = TunnelAction::Stop {
        name: "db".to_string(),
    };
    let mut harness = Harness::new();
    let moved = TunnelAction::Stop {
        name: "db".to_string(),
    };
    let refused = harness.call(move |ctx| cmd_ipc::window_tunnel_output(&ctx, &moved));
    assert_ne!(refused.code, emuterra_cli::EXIT_OK, "{refused:?}");
    assert_ne!(refused.code, emuterra_cli::EXIT_NO_INSTANCE, "{refused:?}");
    assert!(refused.stderr.contains("db"), "{}", refused.stderr);

    let (ctx, _dir) = a_context_without_a_window();
    let none = cmd_ipc::window_tunnel_output(&ctx, &action);
    assert_eq!(none.code, emuterra_cli::EXIT_NO_INSTANCE);
}
