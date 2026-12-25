//! The **IPC round trip** — the design item 4.
//!
//! # What is proved here
//!
//! *"An IPC round-trip: launch an instance (a headless 'null GUI' build for
//! the test), send `OpenTab`, `ListTabs`, `Broadcast`, `Transfer pause` →
//! assert."* The item was **never** executed; this file executes it.
//!
//! The round trip is made with the **real `emuterra` binary** — the one a
//! person types — and not with the library the binary calls, because the
//! binary is what the item is about: the arguments, the exit code and the
//! text on the terminal are the contract a script sees.
//!
//! * `emt open web-1` opens a **tab** in the running window;
//! * `emt tabs` names that tab — and its **id**;
//! * `emt broadcast --all TEXT` writes the text into the window's panes;
//! * `emt close ID` closes the tab that `tabs` named.
//!
//! # The window under test
//!
//! It is the **real window** — `emuterra-ui`'s own application object, driven
//! through its own tick, which is the same code the event loop runs. The
//! **server is not duplicated**: the test starts the window's own `IpcServer`
//! over a socket of the test's own, and the shape of the harness is the one
//! of `crates/emuterra-ui/tests/ipc_commands.rs`.
//!
//! # What is *not* proved here
//!
//! The **display** is not there (this machine has none), so the window is
//! driven by hand; and **no host** is ever contacted — the window's connector
//! is a fake that opens a **local shell** and counts.
//!
//! # Why the file lives in the window's package
//!
//! It came from `emuterra-cli`'s `integration` target, and the only thing that
//! made that target build the renderer (`wgpu`) is the window it needs. The
//! window is the subject here, so the file moved to the window's package and
//! the command line's test graph lost the renderer — **the claim did not
//! change**: the round trip is still made with the **real `emuterra` binary**,
//! the one a person types, and never with the library it calls.
//!
//! Cargo names a test only its **own package's** binaries through
//! `CARGO_BIN_EXE_<name>`, and the command line is `emuterra-cli`'s, so
//! [`cli_binary`] finds the built binary next to the test's own executable and
//! `EMUTERRA_CLI_BIN` names it outright.

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use emuterra_ipc::Endpoint;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::ipc_server::{IpcServer, Wakeup, WindowPort};

/// The bound on one frame — the same number the schema gives
/// (`cli.ipc_max_message_bytes`).
const MAX_MESSAGE: u64 = 1024 * 1024;

/// How long a connection may say nothing.
const IDLE: Duration = Duration::from_secs(5);

/// How long the test waits for the window to answer.
///
/// **A hang guard and not a claim.** The command under test is a **process**,
/// and a process that is started on a machine whose antivirus scans every
/// new binary takes **seconds** to come up — measured on the machine this
/// was written on: `emt --version` alone took 7–14 s, while the IPC
/// round trip it carries took 105 ms. A bound of thirty seconds was a bound
/// a **loaded** machine could exceed, and the failure it produced ("the
/// command did not finish in time") was a fact about the machine and not
/// about the product. The waits themselves are **conditions** — the command
/// finished, the tab is there, the tab is gone — and this is only the bound
/// that turns a hang into a failure.
const PATIENCE: Duration = Duration::from_secs(180);

/// The **fake** connector's counter — the number of sessions the window
/// opened.
static OPENS: AtomicUsize = AtomicUsize::new(0);

/// Makes the socket's name differ from one harness to the next.
static NEXT_SOCKET: AtomicUsize = AtomicUsize::new(0);

/// This test binary's own **endpoint namespace**.
///
/// The command line **discovers** the window by probing endpoints, and
/// the window's endpoint is **machine-global**: a round trip that ran on a
/// machine with another window on it would be answered by that one instead of by
/// the window under test, and the result would be the machine's business
/// and not the code's.
///
/// The namespace puts this process — and the **command line** it starts,
/// which inherits the environment — in an endpoint namespace of its own.
fn endpoint_namespace() -> &'static str {
    static NAMESPACE: OnceLock<String> = OnceLock::new();
    NAMESPACE.get_or_init(|| {
        let value = format!("ipc-round-trip-{}", std::process::id());
        std::env::set_var(emuterra_ipc::NAMESPACE_ENV, &value);
        value
    })
}

/// The **command line's binary** — the one a person types.
///
/// The test is in the window's package, and Cargo sets `CARGO_BIN_EXE_<name>`
/// only for the binaries of the package **under test**; `emt` is
/// `emuterra-cli`'s. The path is therefore taken from the test executable's
/// own place in the target directory: a test binary is in
/// `<target>[/<triple>]/<profile>/deps/`, and the workspace's binaries are one
/// directory above it — which follows the profile (`dev`, `release`, `dist`)
/// and a `--target` triple without hard-coding either.
///
/// `EMUTERRA_CLI_BIN` overrides it. The override exists for a **focused** run
/// (`cargo test -p emuterra-ui`) that did not build the command line's package
/// at all; the workspace run of `ci/test.sh` builds every member and needs no
/// override.
fn cli_binary() -> PathBuf {
    if let Some(explicit) = std::env::var_os("EMUTERRA_CLI_BIN") {
        return PathBuf::from(explicit);
    }
    let here = std::env::current_exe().expect("a test knows its own executable");
    let profile_dir = here
        .parent()
        .and_then(|deps| deps.parent())
        .expect("a test binary lives in <target>/<profile>/deps");
    let binary = profile_dir.join(format!("emt{}", std::env::consts::EXE_SUFFIX));
    assert!(
        binary.is_file(),
        "the round trip is made with the **real** `emt` binary, and {} is not \
         there: build the command line's package (`cargo build -p emuterra-cli \
         --features trust`) or name the binary in `EMUTERRA_CLI_BIN`",
        binary.display()
    );
    binary
}

/// The window, its socket and the settings the commands read.
struct Harness {
    app: TerminalApp,
    /// The settings file the **binary** is given with `--config`.
    settings_path: PathBuf,
    /// The ssh config the binary is given with `--ssh-config` — a file that is
    /// not there, so that no host of the person's own config is ever read.
    ssh_config: PathBuf,
    /// The server's handle — kept so the socket is not closed under the test.
    _server: IpcServer,
    /// The temporary directory the socket is in.
    _dir: tempfile::TempDir,
}

impl Harness {
    /// A window with a socket of its own, in a temporary directory.
    fn new() -> Harness {
        Self::with_app(an_app())
    }

    /// A window whose one session is the deterministic placeholder grid.
    fn placeholder() -> Harness {
        Self::with_app(an_app_with(emuterra_ui::session::Session::placeholder(
            80, 24,
        )))
    }

    /// A window over the given session, with a socket of its own.
    fn with_app(app: TerminalApp) -> Harness {
        // The namespace comes **first**: it decides the name of every
        // endpoint this process — and the command line it starts — names.
        endpoint_namespace();
        let dir = tempfile::tempdir().expect("a temporary directory");
        // **A name of its own per harness.** On Windows the endpoint is the named pipe
        // `\\.\pipe\emuterra-<last component>`, a flat namespace shared by every test thread
        // of the process: two tests that both said `ipc.sock` talked to each other's window
        // (the two red tests on Windows after the second test was added).
        let unique = NEXT_SOCKET.fetch_add(1, Ordering::SeqCst);
        let socket = dir
            .path()
            .join(format!("ipc-{}-{unique}.sock", std::process::id()));
        let endpoint = Endpoint::resolve(&socket.to_string_lossy(), &dir.path().join("none.sock"));
        let settings_path = dir.path().join("settings.toml");
        let ssh_config = dir.path().join("no-such-config");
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
            ssh_config,
            _server: server,
            _dir: dir,
        }
    }

    /// Runs the **binary** and ticks the window until it is finished.
    ///
    /// The command waits for the window, and the window is ticked by the
    /// test's own thread — so the command runs as a **process of its own**
    /// while the window answers it.
    ///
    /// The `--timeout` is the harness's own: the window under test is **not**
    /// a window with an event loop, it is the application object ticked by
    /// this thread, and a tick of a **loaded** machine can take a second and
    /// a bit. The product's own bound (`cli.ipc_timeout_ms`, 2000) is a
    /// **person's shell** contract — a command line that waits forever is a
    /// command line nobody can use — and this test is not about that bound:
    /// it is about the round trip. The bound here is a hang guard, and it is
    /// generous on purpose.
    fn spawn_cli(&self, args: &[&str]) -> Child {
        Command::new(cli_binary())
            .args(["--config", &self.settings_path.to_string_lossy()])
            .args(["--ssh-config", &self.ssh_config.to_string_lossy()])
            .args(["--timeout", "30000"])
            .args(args)
            .env("NO_COLOR", "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the binary starts")
    }

    fn run(&mut self, args: &[&str]) -> Output {
        let child = self.spawn_cli(args);
        let (stdout, stderr, code) = self.wait_for(child);
        Output {
            stdout,
            stderr,
            code,
        }
    }

    /// Ticks the window until the process is finished, and reads its answer.
    fn wait_for(&mut self, mut child: Child) -> (String, String, i32) {
        let deadline = Instant::now() + PATIENCE;
        loop {
            self.app.tick();
            if let Some(status) = child.try_wait().expect("the process is there") {
                let output = child.wait_with_output().expect("the output is there");
                return (
                    String::from_utf8_lossy(&output.stdout).into_owned(),
                    String::from_utf8_lossy(&output.stderr).into_owned(),
                    status.code().unwrap_or(-1),
                );
            }
            assert!(
                Instant::now() < deadline,
                "the command did not finish in time"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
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

    /// Ticks the window until it has **that many** tabs.
    ///
    /// The answer of `open` says the request was **taken**, and the tab is
    /// opened by the window's own tick — so the test waits for the tab the
    /// way a person waits for it: by looking.
    fn settle_tabs(&mut self, count: usize) {
        let deadline = Instant::now() + PATIENCE;
        while Instant::now() < deadline {
            self.app.tick();
            if self.tab_ids().len() == count {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the window did not reach {count} tabs in time");
    }

    /// Ticks the window until a tab **with that title** is there, and answers
    /// with its id.
    ///
    /// The **count** of tabs is not the same thing as the tab the command
    /// opened: a tab that is there can still be carrying the title it was
    /// given a moment later, and a round trip that looked the tab up by its
    /// title has to wait for the title. The wait is the **condition** — the
    /// tab with that title is in the window's own list — and the bound is a
    /// hang guard.
    fn settle_tab_titled(&mut self, title: &str) -> u64 {
        let deadline = Instant::now() + PATIENCE;
        while Instant::now() < deadline {
            self.app.tick();
            if let Some(id) = self.app.list_tabs()["tabs"]
                .as_array()
                .expect("the tabs are there")
                .iter()
                .find_map(|tab| {
                    (tab["title"] == title)
                        .then(|| tab["id"].as_u64())
                        .flatten()
                })
            {
                return id;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the window did not open a tab titled {title:?} in time");
    }

    /// Ticks the window until the tab is **gone**.
    fn settle_gone(&mut self, id: u64) {
        let deadline = Instant::now() + PATIENCE;
        while Instant::now() < deadline {
            self.app.tick();
            if !self.tab_ids().contains(&id) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the tab {id} did not go away in time");
    }
}

/// What the binary said.
struct Output {
    stdout: String,
    stderr: String,
    code: i32,
}

/// The **window** — the real application object, with a fake connector.
///
/// The connector opens a **local shell** and counts, so that a test can say
/// "the request acted once" without guessing.
fn an_app() -> TerminalApp {
    an_app_with(emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"))
}

fn an_app_with(session: emuterra_ui::session::Session) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let app = TerminalApp::with_session(
        "emuterra",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    );
    app.on_open_session(move |_target, _bridge| {
        OPENS.fetch_add(1, Ordering::SeqCst);
        emuterra_ui::session::Session::spawn_local(80, 24)
            .map_err(|e| format!("the local shell did not start: {e:?}"))
    })
}

/// **The round trip** — `open`, `tabs`, `broadcast`, `close`, through the
/// **real binary** and over a **real socket**, with a **real window** behind
/// it.
#[test]
fn ipc_round_trip_open_tabs_broadcast_close() {
    let mut harness = Harness::new();

    // --- `open` -------------------------------------------------------------
    let opened = harness.run(&["open", "web-1"]);
    assert_eq!(
        opened.code, 0,
        "`emt open web-1` has to work: {}",
        opened.stderr
    );
    assert!(
        opened.stdout.contains("web-1"),
        "the answer names the host: {}",
        opened.stdout
    );

    // The window really opened a tab, and it opened **one**.
    harness.settle_tabs(2);
    let ids = harness.tab_ids();
    assert_eq!(ids.len(), 2, "the local shell and the host's tab: {ids:?}");

    // The tab the command opened is **there**, with the title it was given:
    // the wait is for the tab itself, not for a count of tabs.
    let id = harness.settle_tab_titled("web-1");

    // --- `tabs` -------------------------------------------------------------
    let listed = harness.run(&["--json", "tabs"]);
    assert_eq!(listed.code, 0, "`emt tabs` has to work: {}", listed.stderr);
    let value: serde_json::Value = serde_json::from_str(&listed.stdout).expect("the tabs' JSON");
    let tabs = value["tabs"].as_array().expect("the tabs are an array");
    assert!(
        tabs.iter()
            .any(|tab| tab["id"].as_u64() == Some(id) && tab["title"] == "web-1"),
        "the tab the command opened is in the list: {tabs:?}"
    );

    // --- `broadcast` --------------------------------------------------------
    let broadcast = harness.run(&["broadcast", "--all", "round-trip-marker\n"]);
    assert_eq!(
        broadcast.code, 0,
        "`emt broadcast` has to work: {}",
        broadcast.stderr
    );
    let panes = harness.app.pane_count();
    assert!(panes >= 2, "the window has more than one pane: {panes}");
    let deadline = Instant::now() + PATIENCE;
    loop {
        harness.app.tick();
        if (0..panes).all(|index| harness.app.pane_contains(index, "round-trip-marker")) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the text did not reach every pane"
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    // --- `close` ------------------------------------------------------------
    let closed = harness.run(&["close", &id.to_string()]);
    assert_eq!(closed.code, 0, "`emt close` has to work: {}", closed.stderr);
    harness.settle_gone(id);
    let after = harness.tab_ids();
    assert!(
        !after.contains(&id),
        "the tab is gone and the other one is still there: {after:?}"
    );
    assert_eq!(
        after.len(),
        1,
        "and only the local shell is left: {after:?}"
    );
}

/// `emt session run` and `emt session wait` reach the window
/// through the real binary and the real socket.
#[test]
fn session_run_and_wait_reach_the_window_through_the_binary() {
    let mut harness = Harness::placeholder();
    let id = harness.tab_ids()[0].to_string();

    // --- `session run` ------------------------------------------------------
    let child = harness.spawn_cli(&[
        "--json",
        "session",
        "run",
        &id,
        "--",
        "echo",
        "session-marker",
    ]);
    let deadline = Instant::now() + PATIENCE;
    while harness.app.pending_mcp_waits() == 0 {
        assert!(
            Instant::now() < deadline,
            "the window did not receive the session run"
        );
        harness.app.tick();
        std::thread::sleep(Duration::from_millis(2));
    }
    harness
        .app
        .active_session_mut()
        .expect("a session")
        .terminal_mut()
        .advance(
            b"\x1b]133;A\x1b\\\x1b]133;B\x1b\\echo session-marker\r\n\x1b]133;C\x1b\\session-marker-result\r\n\x1b]133;D;5\x1b\\",
        );
    let (stdout, stderr, code) = harness.wait_for(child);
    assert_eq!(code, 0, "session run failed: {stderr}");
    let value: serde_json::Value =
        serde_json::from_str(structured_lines(&stdout)).expect("session run answers JSON");
    assert_eq!(value["completed"], true, "{value}");
    assert_eq!(value["exit_code"], 5, "{value}");
    assert!(
        value["output"]
            .as_str()
            .is_some_and(|text| text.contains("session-marker-result")),
        "{value}"
    );

    // --- `session wait` -----------------------------------------------------
    let child = harness.spawn_cli(&[
        "--json",
        "session",
        "wait",
        &id,
        "--pattern",
        "WAITMARK",
        "--timeout-ms",
        "10000",
    ]);
    let deadline = Instant::now() + PATIENCE;
    while harness.app.pending_mcp_waits() == 0 {
        assert!(
            Instant::now() < deadline,
            "the window did not receive the session wait"
        );
        harness.app.tick();
        std::thread::sleep(Duration::from_millis(2));
    }
    harness
        .app
        .active_session_mut()
        .expect("a session")
        .terminal_mut()
        .advance(b"WAITMARK arrived\r\n");
    let (stdout, stderr, code) = harness.wait_for(child);
    assert_eq!(code, 0, "session wait failed: {stderr}");
    let value: serde_json::Value =
        serde_json::from_str(structured_lines(&stdout)).expect("session wait answers JSON");
    assert_eq!(value["reason"], "pattern", "{value}");
    assert!(
        value["output"]
            .as_str()
            .is_some_and(|text| text.contains("WAITMARK arrived")),
        "{value}"
    );
}

/// The JSON text of a command whose stdout may carry a notice before it.
fn structured_lines(text: &str) -> &str {
    let start = text.find('{').unwrap_or(0);
    &text[start..]
}

/// `emt open --new-window` reaches the running window as a request for a **new
/// window** of the process (the router makes it), over the real socket, with no host named.
#[test]
fn open_new_window_asks_the_window_for_a_new_window() {
    let mut harness = Harness::new();
    let opened = harness.run(&["open", "--new-window"]);
    assert_eq!(
        opened.code, 0,
        "`emt open --new-window` has to work: {}",
        opened.stderr
    );
    assert!(
        opened.stdout.contains("new window"),
        "the answer says what happened: {}",
        opened.stdout
    );
    assert!(
        matches!(
            harness.app.pane_request(),
            Some(emuterra_ui::windows::PaneRequest::NewWindow)
        ),
        "the window did not ask the router for a new window"
    );
    // No host and no tab: the window's own tab count did not change.
    assert_eq!(harness.tab_ids().len(), 1, "a tab was opened as well");

    // A host and `--new-window` together are a usage error, not a guess.
    let both = harness.run(&["open", "--new-window", "web-1"]);
    assert_ne!(both.code, 0, "a host with --new-window was accepted");
}
