//! The **window's half** of the IPC protocol.
//!
//! # What is proved here
//!
//! The socket is the way a **second program** tells this window to open a
//! tab, close one, broadcast and quit — and it is the way a person is asked
//! for a secret. Everything here goes over a **real socket** with a **real**
//! window behind it, because the properties that matter are the ones a
//! socket has and a function call does not:
//!
//! * a request is **size-bounded** and a client that says nothing costs
//!   **its own connection** and nothing else;
//! * a **retry** acts **once**;
//! * a **secret** is redacted in every `Debug` and in the log;
//! * a **slow handler** — the masked panel — does not cost the other clients
//!   their answer;
//! * the **socket** is the authority before a lock is taken over.
//!
//! # What is *not* proved here
//!
//! The **real window** needs a display server, and this machine has none, so
//! the window under test is the window's **own** application object driven
//! through its own tick — the same code the event loop runs. The two tests
//! that are about the **process** (the hand-over and the exit 9) run the
//! **real binary**, because that is where the decision is made.

use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};
// Used only by the two Unix-socket tests (the raw socket has no Windows twin here).
#[cfg(unix)]
use std::io::{Read as _, Write as _};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_ipc::{Answer, Client, Command, Endpoint, IpcError, Request, Response, Server};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::ipc_server::{IpcServer, Wakeup};
use emuterra_ui::transport::{Transport, TransportExit};

/// The bound on one frame — the same number the schema gives
/// (`cli.ipc_max_message_bytes`).
const MAX_MESSAGE: u64 = 1024 * 1024;

/// How long a connection may say nothing.
const IDLE: Duration = Duration::from_secs(5);

/// The marker that must never appear in a log or in a `Debug`.
const MARKER: &str = "MARKER-SECRET-123";

/// The **fakes** the window needs: a local shell, a font, the bindings and
/// the chrome — all the schema's own.
fn an_app(opens: Arc<AtomicUsize>, session: emuterra_ui::session::Session) -> TerminalApp {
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
    // The **connector**: a fake one that opens a local shell and **counts**,
    // so that a test can say "the request acted once" without guessing.
    app.on_open_session(move |_target, _bridge| {
        opens.fetch_add(1, Ordering::SeqCst);
        emuterra_ui::session::Session::spawn_local(80, 24)
            .map_err(|e| format!("the local shell did not start: {e:?}"))
    })
}

/// The endpoint a test's window listens on, and the `cli.ipc_path` it is made
/// from — the **platform's** transport.
///
/// Unix: a socket file in the test's own directory. Windows: a **named pipe**
/// (`Endpoint::resolve` is the product's one rule, and the test and the window
/// both go through it), whose name is only the **file name** of the configured
/// path. The name therefore carries the temporary directory's own name — two
/// tests that both named `ipc.sock` in their own directories would bind one
/// pipe (Windows makes a second instance of a pipe of the same name) and each
/// test's window would answer the other's requests.
fn endpoint_in(dir: &Path) -> (Endpoint, PathBuf) {
    let unique = dir
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    let socket = dir.join(format!("{unique}-ipc.sock"));
    let endpoint = Endpoint::resolve(&socket.display().to_string(), &socket);
    (endpoint, socket)
}

/// The window, its socket and the counters the tests read.
struct Harness {
    app: TerminalApp,
    /// The endpoint the server listens on. The two raw-transport tests connect
    /// to it directly; they are Unix-only (a named pipe has no `UnixStream`),
    /// so on Windows the field is stored and never read.
    #[cfg_attr(
        windows,
        allow(dead_code, reason = "the raw-socket tests that read it are Unix-only")
    )]
    endpoint: Endpoint,
    /// The server's handle — kept so the socket is not closed under the test.
    _server: IpcServer,
    /// How many times a session was opened.
    opens: Arc<AtomicUsize>,
    /// The temporary directory the socket is in.
    _dir: tempfile::TempDir,
}

impl Harness {
    /// A window with a socket of its own, in a temporary directory.
    fn new() -> Harness {
        Harness::with_session(
            emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        )
    }

    /// A window whose session has **no program behind it** — the deterministic
    /// grid a `ReadOutput` test needs, with no shell prompt racing the lines it
    /// writes (the Windows `cmd` prompt did exactly that).
    fn placeholder() -> Harness {
        Harness::with_session(emuterra_ui::session::Session::placeholder(80, 24))
    }

    fn with_session(session: emuterra_ui::session::Session) -> Harness {
        Harness::with_session_and_macros(session, None)
    }

    fn with_session_and_macros(
        session: emuterra_ui::session::Session,
        macros: Option<&Path>,
    ) -> Harness {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let (endpoint, _socket) = endpoint_in(dir.path());
        let opens = Arc::new(AtomicUsize::new(0));
        let mut app = an_app(opens.clone(), session);
        if let Some(macros) = macros {
            app = app.with_macro_dir(macros);
        }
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
            endpoint,
            _server: server,
            opens,
            _dir: dir,
        }
    }

    /// Drives the window until the client is answered, and returns the answer.
    fn call(&mut self, command: Command) -> Answer {
        // The id is **unique per request**: the client's own counter starts
        // at one in every process, and the window's dedup table is shared by
        // every client of the socket.
        self.call_with_id(unique_id(), command)
    }

    /// The same, with an id of the caller's choosing — a **retry** is the
    /// same id sent twice.
    fn call_with_id(&mut self, id: u64, command: Command) -> Answer {
        let endpoint = self.endpoint.clone();
        let handle = std::thread::spawn(move || {
            let mut client = Client::new(endpoint, IDLE, 0, MAX_MESSAGE);
            client.call_with_id(id, command)
        });
        self.wait_for(handle)
    }

    /// Runs the window's own tick until the client has its answer.
    ///
    /// The tick is the window's own step — the same one the event loop runs
    /// every frame — and it is what drains the requests that arrived.
    fn wait_for(&mut self, handle: std::thread::JoinHandle<Result<Answer, IpcError>>) -> Answer {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            self.app.tick();
            if handle.is_finished() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the window did not answer in time"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        handle
            .join()
            .expect("the client thread did not panic")
            .expect("the call failed")
    }

    /// Waits until the window has **opened** the sessions that were asked for.
    fn settle(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            self.app.tick();
            if session_tabs(&self.app) > 1 {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// The payload of an answer, as the JSON it is.
fn data(answer: &Answer) -> serde_json::Value {
    match &answer.response {
        Response::Ok(emuterra_ipc::ResponseData::Json(value)) => value.clone(),
        other => panic!("the answer is not a value: {other:?}"),
    }
}

/// The **tabs** of a `ListTabs` answer.
fn tabs(answer: &Answer) -> Vec<serde_json::Value> {
    data(answer)["tabs"]
        .as_array()
        .expect("the answer carries the tabs")
        .clone()
}

/// The **IPC opens what the quick-connect row opens**.
///
/// The two are the same act, and the proof is that the window ends up in the
/// **same state** either way: the same number of tabs, with the same titles.
#[test]
fn open_tab_opens_what_the_quick_connect_row_opens() {
    // The **socket's** way.
    let mut over_ipc = Harness::new();
    let answer = over_ipc.call(Command::OpenTab {
        hosts: vec!["web-1".to_string()],
        layout: None,
        focus: true,
        title: None,
    });
    assert!(matches!(answer.response, Response::Ok(_)), "{answer:?}");
    over_ipc.settle();

    // The **row's** way: the same name, typed into the row and pressed with
    // `Enter`.
    let opens = Arc::new(AtomicUsize::new(0));
    let mut over_the_row = an_app(
        opens.clone(),
        emuterra_ui::session::Session::placeholder(80, 24),
    );
    over_the_row.focus_search_box();
    for c in "web-1".chars() {
        assert!(
            over_the_row.filter_press(typed(c)),
            "a character went to the row"
        );
    }
    over_the_row.filter_press(enter());
    let deadline = Instant::now() + Duration::from_secs(20);
    while session_tabs(&over_the_row) < 2 && Instant::now() < deadline {
        over_the_row.tick();
        std::thread::sleep(Duration::from_millis(5));
    }

    assert_eq!(
        session_tabs(&over_ipc.app),
        session_tabs(&over_the_row),
        "the two ways open the same number of tabs"
    );
    let ipc_titles = tab_titles(&mut over_ipc.app);
    let row_titles = tab_titles(&mut over_the_row);
    assert_eq!(ipc_titles, row_titles, "and the same tabs: {ipc_titles:?}");
    assert!(
        ipc_titles.iter().any(|title| title == "web-1"),
        "the host's tab is there: {ipc_titles:?}"
    );
}

/// How many **session** tabs the window has — the Home tab is not one.
fn session_tabs(app: &TerminalApp) -> usize {
    app.tab_titles().iter().filter(|tab| !tab.home).count()
}

/// The titles of the window's tabs, in order.
///
/// Asked through the **same** function the socket asks — so the comparison is
/// between two answers of one question and not between two questions.
fn tab_titles(app: &mut TerminalApp) -> Vec<String> {
    use emuterra_ui::ipc_server::WindowPort;
    let listed = app.list_tabs();
    listed["tabs"]
        .as_array()
        .expect("the tabs are there")
        .iter()
        .map(|tab| tab["title"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The JSON an `Ok` answer carries — a refusal fails the test with its text.
fn ok_json(answer: &Answer) -> serde_json::Value {
    match &answer.response {
        Response::Ok(emuterra_ipc::ResponseData::Json(value)) => value.clone(),
        other => panic!("expected an Ok answer, got {other:?}"),
    }
}

/// `Transfer ls` returns the rows the queue holds, and `pause`/`resume`/
/// `cancel` act on the row with that id (the queue buttons' own calls).
#[test]
fn transfer_ls_and_the_row_operations_act_on_the_queue() {
    let mut harness = Harness::new();
    harness.app.open_files_tab();
    harness
        .app
        .files_tab_mut()
        .expect("the Files tab is open")
        .queue
        .push(emuterra_ui::transfer_queue::QueueRow {
            id: 41,
            name: "report.txt".to_string(),
            done: 10,
            total: 100,
            state: emuterra_ui::transfer_queue::QueueState::Running,
            ascii: false,
            note: None,
            host: None,
            details: None,
        });
    let listed = ok_json(&harness.call(Command::Transfer {
        op: "ls".to_string(),
        args: vec![],
    }));
    let rows = listed["transfers"].as_array().expect("the rows are a list");
    assert_eq!(rows.len(), 1, "{listed}");
    assert_eq!(rows[0]["id"], 41);
    assert_eq!(rows[0]["name"], "report.txt");
    assert_eq!(rows[0]["done"], 10);
    assert_eq!(rows[0]["total"], 100);
    assert_eq!(rows[0]["state"], "transferring");

    for (op, state) in [
        ("pause", "paused"),
        ("resume", "queued"),
        ("cancel", "cancelled"),
    ] {
        let answer = harness.call(Command::Transfer {
            op: op.to_string(),
            args: vec!["41".to_string()],
        });
        assert!(
            matches!(answer.response, Response::Ok(_)),
            "{op}: {answer:?}"
        );
        let listed = ok_json(&harness.call(Command::Transfer {
            op: "ls".to_string(),
            args: vec![],
        }));
        assert_eq!(listed["transfers"][0]["state"], state, "after {op}");
    }
}

/// An unknown id, an unknown op and a `put` with no remote side are refused
/// with a sentence, and a refusal makes no row.
#[test]
fn transfer_refuses_what_it_cannot_do() {
    let mut harness = Harness::new();
    for (op, args) in [
        ("pause", vec!["999"]),
        ("cancel", vec![]),
        ("frobnicate", vec![]),
        ("put", vec!["/tmp/a.txt", "/srv"]),
        ("get", vec!["/srv/a.txt", "/tmp"]),
        ("put", vec!["/tmp/a.txt"]),
    ] {
        let answer = harness.call(Command::Transfer {
            op: op.to_string(),
            args: args.iter().map(|a| a.to_string()).collect(),
        });
        match &answer.response {
            Response::Err { code, message } => {
                assert_eq!(*code, emuterra_ipc::ErrorCode::Refused, "{op}");
                assert!(!message.is_empty(), "{op} says why");
            }
            other => panic!("{op} {args:?} was not refused: {other:?}"),
        }
    }
    let listed = ok_json(&harness.call(Command::Transfer {
        op: "ls".to_string(),
        args: vec![],
    }));
    assert!(
        listed["transfers"].as_array().expect("a list").is_empty(),
        "a refusal made a row: {listed}"
    );
}

/// `Tunnel ls` answers the (empty) panel and `start`/`stop` of a tunnel that
/// is not there are refused.
#[test]
fn tunnel_ls_answers_and_an_unknown_tunnel_is_refused() {
    let mut harness = Harness::new();
    let listed = ok_json(&harness.call(Command::Tunnel {
        op: "ls".to_string(),
        args: vec![],
    }));
    assert!(listed["tunnels"].as_array().expect("a list").is_empty());
    for op in ["start", "stop"] {
        let answer = harness.call(Command::Tunnel {
            op: op.to_string(),
            args: vec!["no-such".to_string()],
        });
        assert!(
            matches!(
                answer.response,
                Response::Err {
                    code: emuterra_ipc::ErrorCode::Refused,
                    ..
                }
            ),
            "{op}: {answer:?}"
        );
    }
}

/// **No IPC command opens a page**.
///
/// The rule the slice carries is "a command that opened a modal now opens the
/// **page**" — and the IPC has **no** command that opened a modal: its
/// sixteen names are terminal commands, and the four that are **reserved**
/// (`Exec`, `ParallelRun`, `Transfer`, `Tunnel`) are terminal commands too.
/// The two that ask a person (`SecretPrompt` and `Confirm`) go through the
/// window's own **prompt bridge**, and a prompt is a **question** — it stays
/// a modal.
///
/// The **absence** is the decision on the record: this test says that the
/// IPC's commands open no page and no sheet, so a command added later that
/// opens one fails here.
#[test]
fn no_ipc_command_opens_a_page() {
    let mut harness = Harness::new();

    // The commands the window's half of the port answers.
    harness.call(Command::ListTabs);
    harness.call(Command::Status);
    // The **open** command: it opens a **tab** — a session — and not a page.
    // The answer says it acted, so the command was not refused before it could
    // have opened anything.
    let opened = harness.call(Command::OpenTab {
        hosts: vec!["web-1".to_string()],
        layout: None,
        focus: true,
        title: None,
    });
    assert!(
        matches!(opened.response, Response::Ok(_)),
        "the open command did not act: {opened:?}"
    );
    harness.call(Command::Ping);
    harness.call(Command::Broadcast {
        target: None,
        text: "hello".to_string(),
    });
    harness.call(Command::ReadOutput {
        session: "no-such-session".to_string(),
        lines: 1,
    });
    harness.call(Command::SearchOutput {
        session: "no-such-session".to_string(),
        query: "x".to_string(),
    });
    harness.call(Command::ListFiles {
        session: "no-such-session".to_string(),
        path: "/".to_string(),
    });

    // The window's **own** question: is there a panel on the screen at all?
    //
    // The two questions below are the page's and the sheet's, and they are
    // asked too — but the **first** one is the one that catches a page whose
    // tab was pushed out of the strip by a session tab that opened after it:
    // the page's *index* moved, the page's **content** did not, and a test
    // that only asked "is the page showing?" would have said no and passed.
    assert!(
        !harness.app.panel_is_open(),
        "an IPC command opened a panel"
    );
    assert!(
        !harness.app.form_page_is_shown(),
        "an IPC command opened a page"
    );
    assert!(
        !harness.app.modal_is_open(),
        "an IPC command opened a sheet"
    );
}

/// The IPC opens a tab, and the tab is **one**.
///
/// The `OpenTab` of a **retry** — the same id sent twice — must act **once**:
/// the client reuses the id, and a window that acted twice would open two
/// tabs for one request.
#[test]
fn a_retried_open_opens_one_tab() {
    let mut harness = Harness::new();
    let command = Command::OpenTab {
        hosts: vec!["web-1".to_string()],
        layout: None,
        focus: true,
        title: None,
    };
    let first = harness.call_with_id(7, command.clone());
    assert!(matches!(first.response, Response::Ok(_)), "{first:?}");
    // **The same id again**: the retry.
    let second = harness.call_with_id(7, command);
    assert!(matches!(second.response, Response::Ok(_)), "{second:?}");
    harness.settle();

    assert_eq!(
        harness.opens.load(Ordering::SeqCst),
        1,
        "the retry acted again"
    );
    assert_eq!(
        session_tabs(&harness.app),
        2,
        "the local shell and the one tab that was opened"
    );
}

/// The ids `ListTabs` reports are the ids `CloseTab` takes.
#[test]
fn list_tabs_reports_the_ids_close_tab_takes() {
    let mut harness = Harness::new();
    harness.call(Command::OpenTab {
        hosts: vec!["web-1".to_string()],
        layout: None,
        focus: true,
        title: None,
    });
    harness.settle();

    let listed = tabs(&harness.call(Command::ListTabs));
    assert_eq!(listed.len(), 2, "the local shell and the host: {listed:?}");
    let first = listed[0]["id"].as_u64().expect("the tab has an id");
    let second = listed[1]["id"].as_u64().expect("the tab has an id");
    assert_ne!(first, second, "the two tabs have two ids");
    assert_eq!(
        listed[1]["title"].as_str(),
        Some("web-1"),
        "and the title is the host's: {listed:?}"
    );

    // **Close** the tab the list named.
    let closed = harness.call(Command::CloseTab { id: second });
    assert!(matches!(closed.response, Response::Ok(_)), "{closed:?}");
    let after = tabs(&harness.call(Command::ListTabs));
    assert_eq!(after.len(), 1, "the tab is gone: {after:?}");
    assert_eq!(
        after[0]["id"].as_u64(),
        Some(first),
        "and the other tab is still there, with its own id"
    );
}

/// The `Quit` command asks the window to close.
///
/// The window may ask, but only the **router** may take a window out of the
/// process — so the command's answer is "the window was asked", and the flag
/// is the window's own.
#[test]
fn quit_asks_the_window_to_close() {
    let mut harness = Harness::new();
    let answer = harness.call(Command::Quit);
    assert!(matches!(answer.response, Response::Ok(_)), "{answer:?}");
    assert!(
        harness.app.wants_to_close(),
        "the window was asked to close"
    );
}

/// A client that connects and says **nothing** does not block the window.
#[test]
#[cfg(unix)]
fn a_client_that_connects_and_sends_nothing_does_not_block_the_window() {
    let mut harness = Harness::new();
    // A raw connection that says nothing at all and stays open.
    let silent = connect_silently(&harness.endpoint);
    // The window is asked something else, and it answers.
    let answer = harness.call(Command::Ping);
    assert!(
        matches!(answer.response, Response::Ok(_)),
        "the window answered the other client: {answer:?}"
    );
    // And the silent connection is still there — it was **its own** cost and
    // nobody else's.
    drop(silent);
}

/// A frame that declares **too much** is refused, and the window carries on.
///
/// The length is checked **before** the body is read, so a client cannot make
/// the window allocate what it says it will send. The window's own answer to
/// such a client is **silence** — the connection is closed — and the other
/// clients are answered as usual.
#[test]
#[cfg(unix)]
fn an_oversized_frame_is_refused_and_the_window_carries_on() {
    let mut harness = Harness::new();
    let Endpoint::Unix(path) = harness.endpoint.clone() else {
        panic!("this test is a Unix one");
    };
    let mut stream = std::os::unix::net::UnixStream::connect(&path).expect("the socket answers");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("the timeout is set");
    // A frame that declares **four times** the bound.
    let declared = (MAX_MESSAGE * 4) as u32;
    stream
        .write_all(&declared.to_le_bytes())
        .expect("the length prefix is written");
    // The body is never sent: the refusal happens after four bytes.
    let mut answer = [0u8; 1];
    let read = stream.read(&mut answer).unwrap_or(0);
    assert_eq!(read, 0, "the window answered an oversized frame");

    // And the window is still there for everybody else.
    let answer = harness.call(Command::Ping);
    assert!(
        matches!(answer.response, Response::Ok(_)),
        "the window carried on: {answer:?}"
    );
}

/// A **silent** connection: connected, and saying nothing. (Unix: the raw socket.
/// On Windows the transport is a named pipe, and these two tests are not run there.)
#[cfg(unix)]
fn connect_silently(endpoint: &Endpoint) -> std::os::unix::net::UnixStream {
    let Endpoint::Unix(path) = endpoint else {
        panic!("this test is a Unix one");
    };
    let stream = std::os::unix::net::UnixStream::connect(path).expect("the socket answers");
    stream
        .set_read_timeout(Some(Duration::from_millis(50)))
        .expect("the timeout is set");
    stream
}

/// A broadcast over the socket **never** sends `Ctrl+C` to every pane.
///
/// The rule is the keyboard's own: `Ctrl+C` asks the program in **one** pane
/// to stop, and a broadcast that stopped three programs at once would be an
/// accident the person never asked for.
#[test]
fn broadcast_over_ipc_never_sends_ctrl_c_to_all() {
    let mut harness = Harness::new();
    harness.call(Command::OpenTab {
        hosts: vec!["web-1".to_string()],
        layout: None,
        focus: true,
        title: None,
    });
    harness.settle();
    assert!(
        session_tabs(&harness.app) >= 2,
        "there are two panes to write to"
    );

    // An ordinary text goes to **every** pane.
    let ordinary = harness.call(Command::Broadcast {
        target: None,
        text: "hello".to_string(),
    });
    assert_eq!(data(&ordinary)["panes"].as_u64(), Some(2), "{ordinary:?}");

    // The interrupt goes to the **focused** pane alone.
    let interrupt = harness.call(Command::Broadcast {
        target: None,
        text: "\u{3}".to_string(),
    });
    assert_eq!(
        data(&interrupt)["panes"].as_u64(),
        Some(1),
        "the interrupt reached every pane: {interrupt:?}"
    );
}

/// `PlayMacro` starts a stored macro on a tab, and the pane receives its bytes;
/// an unknown macro and an unknown tab are `not_found` answers.
#[test]
fn play_macro_over_ipc_starts_the_macro_and_refuses_the_unknown() {
    let macros = tempfile::tempdir().expect("a temporary directory");
    let store = emuterra_session::macros::MacroStore::new(macros.path());
    store
        .save(&emuterra_session::macros::Macro::with_steps(
            "greet",
            vec![emuterra_session::macros::Step::Keys(
                b"echo MARKER-PLAYED\r".to_vec(),
            )],
        ))
        .expect("the macro is saved");
    let mut harness = Harness::with_session_and_macros(
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        Some(macros.path()),
    );
    let tab = tabs(&harness.call(Command::ListTabs))[0]["id"]
        .as_u64()
        .expect("the tab has an id");

    // Unknown macro and unknown tab: `not_found`, and nothing starts.
    for command in [
        Command::PlayMacro {
            name: "nope".to_string(),
            tab: None,
        },
        Command::PlayMacro {
            name: "greet".to_string(),
            tab: Some(tab + 1000),
        },
    ] {
        let answer = harness.call(command);
        assert!(
            matches!(
                &answer.response,
                Response::Err {
                    code: emuterra_ipc::ErrorCode::NotFound,
                    ..
                }
            ),
            "{answer:?}"
        );
    }

    let answer = harness.call(Command::PlayMacro {
        name: "greet".to_string(),
        tab: Some(tab),
    });
    assert_eq!(data(&answer)["started"], "greet", "{answer:?}");
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        harness.app.tick();
        let text = data(&harness.call(Command::ReadOutput {
            session: tab.to_string(),
            lines: 50,
        }))["text"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if text.contains("MARKER-PLAYED") {
            break;
        }
        assert!(Instant::now() < deadline, "the macro's bytes never arrived");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The **masked panel** opens, and the answer is **redacted** everywhere.
///
/// The panel is the window's own: the field is masked, and the answer is a
/// [`emuterra_ipc::SecretAnswer`] whose `Debug` prints `«redacted»`.
#[test]
fn a_secret_prompt_opens_a_masked_panel_and_the_answer_is_redacted_in_the_log() {
    let mut harness = Harness::new();
    let endpoint = harness.endpoint.clone();
    let handle = std::thread::spawn(move || {
        let mut client = Client::new(endpoint, Duration::from_secs(20), 0, MAX_MESSAGE);
        client.call(Command::SecretPrompt {
            prompt: "web-1's password: ".to_string(),
            confirm: false,
        })
    });

    // The **panel** is up: the window was asked, and it shows a masked field.
    let deadline = Instant::now() + Duration::from_secs(20);
    while harness.app.open_prompt_id().is_none() {
        assert!(Instant::now() < deadline, "the panel did not open");
        harness.app.tick();
        std::thread::sleep(Duration::from_millis(2));
    }
    let text = harness.app.modal_lines();
    assert!(
        text.iter().any(|row| row.contains("web-1's password")),
        "the panel says what was asked: {text:?}"
    );
    // **Masked**: the field is a bullet field, and the panel's own projection
    // does not carry what was typed.
    let masked = harness.app.modal_rows().iter().any(
        |row| matches!(row, emuterra_ui::modal::ModalRow::Input { field, .. } if field.is_masked()),
    );
    assert!(
        masked,
        "the field is masked: {:?}",
        harness.app.modal_rows()
    );

    // The **answer**: typed into the panel and sent back.
    for c in MARKER.chars() {
        assert!(harness.app.modal_press(typed(c)), "a character went in");
    }
    assert!(harness.app.modal_press(enter()), "Enter answers the panel");

    let answer = harness.wait_for(handle);
    match &answer.response {
        Response::Ok(emuterra_ipc::ResponseData::Secret(secret)) => {
            assert_eq!(secret.expose(), MARKER, "the peer got the secret");
            let text = format!("{secret:?}");
            assert!(text.contains("«redacted»"), "{text}");
            assert!(!text.contains(MARKER), "{text}");
        }
        other => panic!("the answer is not a secret: {other:?}"),
    }
    // The **log**: the answer is in no log line, and the check has a positive
    // control so that it cannot pass on an empty buffer.
    let (collector, buffer) = Collector::new();
    let _ = tracing::subscriber::set_global_default(collector);
    tracing::callsite::rebuild_interest_cache();
    tracing::warn!(answer = ?answer, "the secret answer");
    let text = buffer.lock().expect("THE BUFFER IS LOCKED").clone();
    assert!(!text.contains(MARKER), "the secret is in the log: {text}");
    assert!(text.contains("«redacted»"), "the log has the event: {text}");
}

/// SEC-B-8b: the window's own wait for a person typing a secret is a
/// human-scale bound, not `cli.ipc_timeout_ms` (two seconds): an answer typed
/// at three seconds is accepted.
#[test]
fn a_secret_typed_after_three_seconds_is_accepted() {
    let mut harness = Harness::new();
    let endpoint = harness.endpoint.clone();
    let handle = std::thread::spawn(move || {
        let mut client = Client::new(endpoint, Duration::from_secs(20), 0, MAX_MESSAGE);
        client.call(Command::SecretPrompt {
            prompt: "web-1's password: ".to_string(),
            confirm: false,
        })
    });

    let deadline = Instant::now() + Duration::from_secs(20);
    while harness.app.open_prompt_id().is_none() {
        assert!(Instant::now() < deadline, "the panel did not open");
        harness.app.tick();
        std::thread::sleep(Duration::from_millis(2));
    }
    // The person is slow: three seconds pass with the panel open.
    let slow = Instant::now() + Duration::from_secs(3);
    while Instant::now() < slow {
        harness.app.tick();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        harness.app.open_prompt_id().is_some(),
        "the panel is still open after three seconds"
    );
    for c in MARKER.chars() {
        assert!(harness.app.modal_press(typed(c)), "a character went in");
    }
    assert!(harness.app.modal_press(enter()), "Enter answers the panel");

    let answer = harness.wait_for(handle);
    match &answer.response {
        Response::Ok(emuterra_ipc::ResponseData::Secret(secret)) => {
            assert_eq!(secret.expose(), MARKER, "the late answer was accepted");
        }
        other => panic!("the late answer was not accepted: {other:?}"),
    }
}

/// The window answers a **second** client while the masked panel is open.
///
/// The panel is a **slow handler** — the person is still typing — and it must
/// not cost the other clients their answer.
#[test]
fn the_window_answers_a_second_client_while_a_secret_prompt_is_open() {
    let mut harness = Harness::new();
    let endpoint = harness.endpoint.clone();
    let handle = std::thread::spawn(move || {
        let mut client = Client::new(endpoint, Duration::from_secs(20), 0, MAX_MESSAGE);
        client.call(Command::SecretPrompt {
            prompt: "web-1's password: ".to_string(),
            confirm: false,
        })
    });

    // The panel is up, and **nobody has answered it**.
    let deadline = Instant::now() + Duration::from_secs(20);
    while harness.app.open_prompt_id().is_none() {
        assert!(Instant::now() < deadline, "the panel did not open");
        harness.app.tick();
        std::thread::sleep(Duration::from_millis(2));
    }

    // The **second** client asks something else, and it is answered.
    let answer = harness.call(Command::Ping);
    assert!(
        matches!(answer.response, Response::Ok(_)),
        "the second client was answered while the panel was open: {answer:?}"
    );
    assert!(
        !handle.is_finished(),
        "and the secret is still waiting for the person"
    );

    // The panel is answered at last, so the thread is not left behind.
    harness.app.modal_press(enter());
    let _ = harness.wait_for(handle);
}

// ── The MCP waits in a session ────────────────────

/// Spawns a `WaitOutput` client and ticks the window until the wait is
/// registered, returning the client handle.
fn start_wait_output(
    harness: &mut Harness,
    session: String,
    pattern: Option<String>,
    quiet_ms: Option<u64>,
    timeout_ms: Option<u64>,
) -> std::thread::JoinHandle<Result<Answer, IpcError>> {
    let endpoint = harness.endpoint.clone();
    let id = unique_id();
    let handle = std::thread::spawn(move || {
        let mut client = Client::new(endpoint, Duration::from_secs(20), 0, MAX_MESSAGE);
        client.call_with_id(
            id,
            Command::WaitOutput {
                session,
                pattern,
                quiet_ms,
                timeout_ms,
            },
        )
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    while harness.app.pending_mcp_waits() == 0 {
        assert!(
            Instant::now() < deadline,
            "the window did not register the wait"
        );
        harness.app.tick();
        std::thread::sleep(Duration::from_millis(2));
    }
    handle
}

/// The session id of the harness's placeholder tab.
fn session_id_of(harness: &mut Harness) -> String {
    let tabs = tabs(&harness.call(Command::ListTabs));
    tabs[0]["id"]
        .as_u64()
        .expect("the tab has an id")
        .to_string()
}

/// A transport that keeps every byte the window writes to the program.
struct RecordingTransport {
    written: Arc<Mutex<Vec<u8>>>,
}

impl Transport for RecordingTransport {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written
            .lock()
            .expect("the recording transport's lock")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// A window over a recording transport, and the bytes it wrote.
fn recording_harness() -> (Harness, Arc<Mutex<Vec<u8>>>) {
    let written = Arc::new(Mutex::new(Vec::new()));
    let session = emuterra_ui::session::Session::from_transport(
        Box::new(RecordingTransport {
            written: written.clone(),
        }),
        80,
        24,
    );
    (Harness::with_session(session), written)
}

/// Spawns a `RunInSession` client and ticks until the window registered the
/// wait, returning the client handle.
fn start_run_in_session(
    harness: &mut Harness,
    session: String,
    command: &str,
    timeout_ms: Option<u64>,
) -> std::thread::JoinHandle<Result<Answer, IpcError>> {
    let endpoint = harness.endpoint.clone();
    let id = unique_id();
    let command = command.to_string();
    let handle = std::thread::spawn(move || {
        let mut client = Client::new(endpoint, Duration::from_secs(20), 0, MAX_MESSAGE);
        client.call_with_id(
            id,
            Command::RunInSession {
                session,
                command,
                timeout_ms,
            },
        )
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    while harness.app.pending_mcp_waits() == 0 {
        assert!(
            Instant::now() < deadline,
            "the window did not register the wait"
        );
        harness.app.tick();
        std::thread::sleep(Duration::from_millis(2));
    }
    handle
}

/// At most four long commands wait together (SEC-B-8): a fifth is refused
/// **at once** with "busy, try again" while four `WaitOutput` calls wait, and
/// an ordinary `ListTabs` still answers because four workers stay free.
#[test]
fn a_fifth_long_command_is_refused_at_once_and_ordinary_commands_still_answer() {
    let mut harness = Harness::placeholder();
    let session = session_id_of(&mut harness);
    let mut waits = Vec::new();
    for _ in 0..emuterra_ui::ipc_server::MAX_LONG_COMMANDS {
        waits.push(start_wait_output(
            &mut harness,
            session.clone(),
            None,
            Some(600_000),
            Some(600_000),
        ));
        // The helper returns once *any* wait is registered; tick until this
        // one is too, so the count (not a sleep) orders the four starts.
        let wanted = waits.len();
        let deadline = Instant::now() + Duration::from_secs(20);
        while harness.app.pending_mcp_waits() < wanted {
            assert!(
                Instant::now() < deadline,
                "the window did not register wait {wanted}"
            );
            harness.app.tick();
            std::thread::yield_now();
        }
    }
    assert_eq!(
        harness.app.pending_mcp_waits(),
        emuterra_ui::ipc_server::MAX_LONG_COMMANDS,
        "four waits are registered in the window"
    );

    let started = Instant::now();
    let fifth = harness.call(Command::WaitOutput {
        session: session.clone(),
        pattern: None,
        quiet_ms: Some(600_000),
        timeout_ms: Some(600_000),
    });
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "the fifth wait is refused at once, not after its timeout: {:?}",
        started.elapsed()
    );
    match &fifth.response {
        Response::Err {
            code: emuterra_ipc::ErrorCode::Refused,
            message,
        } => assert!(
            message.contains("busy, try again"),
            "the refusal says busy, try again: {message}"
        ),
        other => panic!("the fifth long command is refused: {other:?}"),
    }
    assert_eq!(
        harness.app.pending_mcp_waits(),
        emuterra_ui::ipc_server::MAX_LONG_COMMANDS,
        "the fifth never reached the window"
    );

    let listed = harness.call(Command::ListTabs);
    assert!(
        matches!(listed.response, Response::Ok(_)),
        "an ordinary command still answers while four long commands wait: {listed:?}"
    );

    // Release the four waits through the window's own clock.
    let future = Instant::now() + Duration::from_secs(601);
    harness.app.tick_mcp_waits_at(future);
    for handle in waits {
        let answer = harness.wait_for(handle);
        assert_eq!(
            data(&answer)["reason"],
            "timeout",
            "the held wait ends at its own timeout: {answer:?}"
        );
    }
}

/// `wait_output` answers when the pattern appears in new output, and returns
/// the new text and which condition ended the wait.
#[test]
fn wait_output_answers_on_the_pattern() {
    let mut harness = Harness::placeholder();
    let session = session_id_of(&mut harness);
    let handle = start_wait_output(
        &mut harness,
        session.clone(),
        Some("MAGICMARKER".to_string()),
        Some(60_000),
        Some(60_000),
    );
    harness
        .app
        .active_session_mut()
        .expect("a session")
        .terminal_mut()
        .advance(b"first line\r\n");
    harness.app.tick();
    assert!(!handle.is_finished(), "no pattern yet");
    harness
        .app
        .active_session_mut()
        .expect("a session")
        .terminal_mut()
        .advance(b"the magicmarker is here\r\n");
    let answer = harness.wait_for(handle);
    let value = data(&answer);
    assert_eq!(value["reason"], "pattern", "{value}");
    assert_eq!(value["truncated"], false, "{value}");
    let output = value["output"].as_str().expect("the output");
    assert!(output.contains("first line"), "{output}");
    assert!(output.contains("the magicmarker is here"), "{output}");
    assert!(
        !output.contains("first line\r"),
        "lines are joined without CR"
    );
}

/// `wait_output` answers when the output goes quiet for `quiet_ms`.
#[test]
fn wait_output_answers_when_the_output_goes_quiet() {
    let mut harness = Harness::placeholder();
    let session = session_id_of(&mut harness);
    let handle = start_wait_output(&mut harness, session, None, Some(100), Some(60_000));
    harness
        .app
        .active_session_mut()
        .expect("a session")
        .terminal_mut()
        .advance(b"some quiet output\r\n");
    let answer = harness.wait_for(handle);
    let value = data(&answer);
    assert_eq!(value["reason"], "quiet", "{value}");
    assert!(
        value["output"]
            .as_str()
            .is_some_and(|text| text.contains("some quiet output")),
        "{value}"
    );
}

/// `wait_output` answers when the timeout hits, with what arrived so far.
#[test]
fn wait_output_answers_on_the_timeout() {
    let mut harness = Harness::placeholder();
    let session = session_id_of(&mut harness);
    let handle = start_wait_output(
        &mut harness,
        session,
        Some("NEVER-ARRIVES".to_string()),
        Some(60_000),
        Some(100),
    );
    harness
        .app
        .active_session_mut()
        .expect("a session")
        .terminal_mut()
        .advance(b"partial output\r\n");
    let answer = harness.wait_for(handle);
    let value = data(&answer);
    assert_eq!(value["reason"], "timeout", "{value}");
    assert!(
        value["output"]
            .as_str()
            .is_some_and(|text| text.contains("partial output")),
        "{value}"
    );
}

/// `wait_output`'s answer is bounded by `READ_OUTPUT_MAX_LINES` and says it
/// was cut.
#[test]
fn wait_output_bounds_its_answer() {
    let mut harness = Harness::placeholder();
    let session = session_id_of(&mut harness);
    let handle = start_wait_output(&mut harness, session, None, Some(100), Some(60_000));
    let mut bytes = Vec::new();
    for line in 0..(emuterra_ui::app::READ_OUTPUT_MAX_LINES + 50) {
        bytes.extend_from_slice(format!("BOUND-{line}\r\n").as_bytes());
    }
    harness
        .app
        .active_session_mut()
        .expect("a session")
        .terminal_mut()
        .advance(&bytes);
    let answer = harness.wait_for(handle);
    let value = data(&answer);
    assert_eq!(value["truncated"], true, "the bound was reached: {value}");
    let output = value["output"].as_str().expect("the output");
    assert!(
        output.lines().count() <= emuterra_ui::app::READ_OUTPUT_MAX_LINES,
        "the answer carries at most the bound"
    );
    assert!(
        output.len() <= emuterra_ui::app::READ_OUTPUT_MAX_BYTES,
        "the answer is bounded in bytes"
    );
}

/// `run_in_session` types the command + Enter into the pane and completes on
/// the next OSC 133 finish mark, with the exit code from `D;<n>`.
#[test]
fn run_in_session_types_the_command_and_completes_on_osc133_with_exit_code() {
    let (mut harness, written) = recording_harness();
    let session = session_id_of(&mut harness);
    let handle = start_run_in_session(&mut harness, session, "ls -la", Some(60_000));
    {
        let bytes = written.lock().expect("the lock");
        assert_eq!(
            bytes.as_slice(),
            b"ls -la\r",
            "the command and Enter, and nothing else, reached the pane"
        );
    }
    harness
        .app
        .active_session_mut()
        .expect("a session")
        .terminal_mut()
        .advance(
            b"\x1b]133;A\x1b\\\x1b]133;B\x1b\\ls -la\r\n\x1b]133;C\x1b\\hello\r\n\x1b]133;D;7\x1b\\\x1b]133;A\x1b\\$ ",
        );
    let answer = harness.wait_for(handle);
    let value = data(&answer);
    assert_eq!(value["completed"], true, "{value}");
    assert_eq!(
        value["exit_code"], 7,
        "the exit code is the D mark's: {value}"
    );
    assert_eq!(value["truncated"], false, "{value}");
    let output = value["output"].as_str().expect("the output");
    assert!(
        output.contains("hello"),
        "the output is in the answer: {output}"
    );
}

/// `run_in_session` completes when the output goes quiet and there are no
/// OSC 133 marks.
#[test]
fn run_in_session_completes_when_output_goes_quiet() {
    let (mut harness, _written) = recording_harness();
    let session = session_id_of(&mut harness);
    let handle = start_run_in_session(&mut harness, session, "echo quiet", Some(60_000));
    harness
        .app
        .active_session_mut()
        .expect("a session")
        .terminal_mut()
        .advance(b"quiet output\r\n");
    let answer = harness.wait_for(handle);
    let value = data(&answer);
    assert_eq!(value["completed"], true, "{value}");
    assert!(
        value.get("exit_code").is_none(),
        "quiet completion has no exit code: {value}"
    );
    assert!(
        value["output"]
            .as_str()
            .is_some_and(|text| text.contains("quiet output")),
        "{value}"
    );
}

/// `run_in_session` answers `completed:false` with what arrived when the
/// timeout hits.
#[test]
fn run_in_session_times_out_with_completed_false() {
    let (mut harness, _written) = recording_harness();
    let session = session_id_of(&mut harness);
    let handle = start_run_in_session(&mut harness, session, "sleep 10", Some(150));
    harness
        .app
        .active_session_mut()
        .expect("a session")
        .terminal_mut()
        .advance(b"partial\r\n");
    let answer = harness.wait_for(handle);
    let value = data(&answer);
    assert_eq!(value["completed"], false, "{value}");
    assert!(
        value["output"]
            .as_str()
            .is_some_and(|text| text.contains("partial")),
        "{value}"
    );
}

/// `run_in_session` bounds and truncates a long answer.
#[test]
fn run_in_session_bounds_and_truncates_its_output() {
    let (mut harness, _written) = recording_harness();
    let session = session_id_of(&mut harness);
    let handle = start_run_in_session(&mut harness, session, "long", Some(60_000));
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"\x1b]133;A\x1b\\\x1b]133;B\x1b\\long\r\n\x1b]133;C\x1b\\");
    for line in 0..(emuterra_ui::app::READ_OUTPUT_MAX_LINES + 50) {
        bytes.extend_from_slice(format!("MANY-{line}\r\n").as_bytes());
    }
    bytes.extend_from_slice(b"\x1b]133;D;0\x1b\\");
    harness
        .app
        .active_session_mut()
        .expect("a session")
        .terminal_mut()
        .advance(&bytes);
    let answer = harness.wait_for(handle);
    let value = data(&answer);
    assert_eq!(value["completed"], true, "{value}");
    assert_eq!(value["truncated"], true, "the bound was reached: {value}");
    let output = value["output"].as_str().expect("the output");
    assert!(
        output.lines().count() <= emuterra_ui::app::READ_OUTPUT_MAX_LINES,
        "at most the line bound"
    );
    assert!(
        output.len() <= emuterra_ui::app::READ_OUTPUT_MAX_BYTES,
        "at most the byte bound"
    );
}

/// `run_in_session` refuses an unknown session before typing anything.
#[test]
fn run_in_session_refuses_an_unknown_session() {
    let (mut harness, written) = recording_harness();
    let answer = harness.call(Command::RunInSession {
        session: "99999999".to_string(),
        command: "ls".to_string(),
        timeout_ms: None,
    });
    assert!(
        matches!(answer.response, Response::Err { .. }),
        "the unknown session is refused: {answer:?}"
    );
    assert!(
        written.lock().expect("the lock").is_empty(),
        "nothing was typed into any pane"
    );
    assert_eq!(
        harness.app.pending_mcp_waits(),
        0,
        "no wait was left behind"
    );
}

/// An MCP call marks its tab with the agent badge and the status strip
/// with `MCP: <tool> on <session>`; the mark lingers after the call and the
/// activity log keeps the finished call.
#[test]
fn an_mcp_call_marks_the_tab_and_the_status_strip() {
    let mut harness = Harness::placeholder();
    let id = session_id_of(&mut harness);
    let answer = harness.call(Command::McpActivity {
        tool: "read_output".to_string(),
        session: Some(id.clone()),
        host: None,
        phase: "start".to_string(),
        outcome: None,
        text: None,
        note: None,
    });
    assert!(matches!(answer.response, Response::Ok(_)), "{answer:?}");

    let tabs = harness.app.tab_titles();
    assert!(
        tabs.iter().any(|tab| !tab.home && tab.agent),
        "the session tab wears the agent badge: {tabs:?}"
    );
    let facts = emuterra_ui::chrome::status_facts(&harness.app.status_strip(""));
    assert!(
        facts.iter().any(
            |fact| matches!(fact, emuterra_ui::chrome::StatusFact::Message(text)
            if text.contains("MCP: read_output") && text.contains(&id))
        ),
        "the status strip names the tool and the session: {facts:?}"
    );

    // The call finishes: the record is kept and the badge lingers.
    harness.call(Command::McpActivity {
        tool: "read_output".to_string(),
        session: Some(id.clone()),
        host: None,
        phase: "finish".to_string(),
        outcome: Some("allowed".to_string()),
        text: None,
        note: None,
    });
    assert_eq!(
        harness.app.mcp_activity().records().len(),
        1,
        "the finished call is in the activity log"
    );
    assert!(
        harness
            .app
            .tab_titles()
            .iter()
            .any(|tab| !tab.home && tab.agent),
        "the badge lingers after the call"
    );
    let facts = emuterra_ui::chrome::status_facts(&harness.app.status_strip(""));
    assert!(
        !facts.iter().any(
            |fact| matches!(fact, emuterra_ui::chrome::StatusFact::Message(text)
            if text.contains("MCP: read_output"))
        ),
        "the status strip says only what is in flight: {facts:?}"
    );

    // The linger ends after `ai.mcp.badge_linger_ms` (5 s by default).
    harness
        .app
        .tick_mcp_activity_at(Instant::now() + Duration::from_secs(10));
    assert!(
        !harness
            .app
            .tab_titles()
            .iter()
            .any(|tab| !tab.home && tab.agent),
        "the badge goes when the linger is over"
    );
}

/// The View menu's AI agent activity panel lists the calls, with an
/// Execute tool's exact text redacted and on one line.
#[test]
fn the_activity_panel_opens_from_the_view_menu() {
    let mut harness = Harness::placeholder();
    let id = session_id_of(&mut harness);
    harness.call(Command::McpActivity {
        tool: "run_in_session".to_string(),
        session: Some(id.clone()),
        host: None,
        phase: "start".to_string(),
        outcome: None,
        text: Some("password=secret-marker".to_string()),
        note: None,
    });
    harness.call(Command::McpActivity {
        tool: "run_in_session".to_string(),
        session: Some(id),
        host: None,
        phase: "finish".to_string(),
        outcome: Some("allowed".to_string()),
        text: Some("password=secret-marker".to_string()),
        note: None,
    });
    let opened = harness.app.run_chrome_action_value(
        "menu-view.ai-agent-activity",
        emuterra_ui::chrome::ChromeAction::ShowMcpActivity,
    );
    assert!(opened, "the View row opens the panel");
    assert!(harness.app.modal_is_open(), "a panel is open");
    assert_eq!(
        harness.app.modal_title(),
        emuterra_session::tr!("mcp-activity.title"),
        "the panel's title"
    );
    let lines = harness.app.modal_lines();
    let joined = lines.join("\n");
    assert!(joined.contains("run_in_session"), "{joined}");
    assert!(joined.contains("«redacted»"), "{joined}");
    assert!(!joined.contains("secret-marker"), "{joined}");
    assert!(
        lines.iter().all(|line| !line.contains('\n')),
        "every row is one line: {lines:?}"
    );
}

/// An `open_session` from MCP does not steal the user's focus.
#[test]
fn mcp_open_session_does_not_steal_focus() {
    let mut harness = Harness::new();
    let before = harness.app.active_tab();
    let answer = harness.call(Command::OpenTab {
        hosts: vec!["web-2".to_string()],
        layout: None,
        focus: false,
        title: None,
    });
    assert!(matches!(answer.response, Response::Ok(_)), "{answer:?}");
    let deadline = Instant::now() + Duration::from_secs(20);
    while harness.app.session_tab_count() < 2 {
        assert!(Instant::now() < deadline, "the tab did not open");
        harness.app.tick();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(
        harness.app.active_tab(),
        before,
        "the tab the owner was in stays active"
    );
}

/// The tick that carries a pending wait returns at once: the wait never
/// sleeps on the UI thread.
#[test]
fn the_ipc_tick_answers_a_wait_without_blocking() {
    let mut harness = Harness::placeholder();
    let session = session_id_of(&mut harness);
    let handle = start_wait_output(
        &mut harness,
        session,
        Some("NEVER-ARRIVES".to_string()),
        Some(60_000),
        Some(200),
    );
    let started = Instant::now();
    for _ in 0..5 {
        harness.app.tick();
    }
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "the tick blocked for {:?}",
        started.elapsed()
    );
    assert!(
        !handle.is_finished(),
        "the wait is still pending after the ticks"
    );
    // Let the short timeout answer it so the client thread finishes.
    let answer = harness.wait_for(handle);
    assert_eq!(data(&answer)["reason"], "timeout", "{answer:?}");
}

// ── The MCP bridge's commands ──────────────────────────

/// The **window's own lines** are the answer to `ReadOutput` — the command the
/// MCP tool `read_output` sends.
#[test]
fn read_output_answers_the_window_s_own_lines() {
    // A **placeholder** session: no program, so no shell prompt can race the
    // two lines the test writes. The window, the IPC server and `ReadOutput`
    // are the product's; only the fixture's shell is absent.
    let mut harness = Harness::placeholder();

    // Put two marked lines into the session's grid. The terminal is the
    // window's own, so this is the text a person would see.
    let session = harness
        .app
        .active_session_mut()
        .expect("the window has a session");
    session
        .terminal_mut()
        .advance(b"MARKER-ONE\r\nMARKER-TWO\r\n");

    let tabs = tabs(&harness.call(Command::ListTabs));
    let id = tabs[0]["id"].as_u64().expect("the tab has an id");
    let answer = harness.call(Command::ReadOutput {
        session: id.to_string(),
        lines: 100,
    });
    let value = data(&answer);
    let text = value["text"].as_str().expect("the answer carries text");
    assert!(
        text.contains("MARKER-ONE") && text.contains("MARKER-TWO"),
        "the window's own lines come back: {text}"
    );

    // **The number of lines is the command's**: one line is the last line.
    let answer = harness.call(Command::ReadOutput {
        session: id.to_string(),
        lines: 1,
    });
    let value = data(&answer);
    let text = value["text"].as_str().expect("the answer carries text");
    assert_eq!(
        text, "MARKER-TWO",
        "the last line only, and no line ending added"
    );
}

/// A **small read** of a session with a huge history is **bounded**.
///
/// The IPC path runs on the **window's tick**, so a read that copied the whole
/// scrollback to answer "the last line" was the window's frame time. The read
/// walks the history **backwards** and stops when the tail is full, and the
/// number of history lines it looked at is what proves it.
#[test]
fn a_one_line_read_of_a_large_history_looks_at_no_history_at_all() {
    let mut harness = Harness::placeholder();

    // A **large history**: twenty thousand lines, and then enough newlines to
    // scroll the screen's own lines into the history — so the last line is in
    // the **history** and the screen is blank.
    {
        let session = harness
            .app
            .active_session_mut()
            .expect("the window has a session");
        let mut bytes = Vec::new();
        for line in 0..20_000u32 {
            bytes.extend_from_slice(format!("LINE-{line}\r\n").as_bytes());
        }
        session.terminal_mut().advance(&bytes);
        session
            .terminal_mut()
            .advance(b"\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n");
    }

    let tabs = tabs(&harness.call(Command::ListTabs));
    let id = tabs[0]["id"].as_u64().expect("the tab has an id");

    // **The answer is the same one as before**: the last line of the history.
    let answer = harness.call(Command::ReadOutput {
        session: id.to_string(),
        lines: 1,
    });
    let value = data(&answer);
    let text = value["text"].as_str().expect("the answer carries text");
    assert_eq!(text, "LINE-19999", "the last line of the history");

    // **And the work is bounded**: the read looked at a handful of history
    // lines, not at twenty thousand.
    let (tail, inspected) = harness
        .app
        .output_tail_of(&id.to_string(), 1)
        .expect("the tail of the session");
    assert_eq!(tail, "LINE-19999", "the tail is the same text");
    assert!(
        inspected <= 8,
        "a one-line read looked at {inspected} history lines — the copy is back"
    );
}

/// The **search** answers a bounded amount of text and says so.
///
/// The line count alone does not bound the answer: one line of a log can be a
/// megabyte long. The answer is bounded by the bytes too, and the bound is
/// checked **before** the JSON is built.
#[test]
fn the_search_answer_is_bounded_by_the_bytes_and_says_it_was_cut() {
    // A **wide** session: a row of a thousand columns, so that the **bytes** of
    // the matches are what the bound bites on and not their count.
    let mut harness = Harness::with_session(emuterra_ui::session::Session::placeholder(1000, 24));

    // A few very long lines that all match the query.
    {
        let session = harness
            .app
            .active_session_mut()
            .expect("the window has a session");
        let mut bytes = Vec::new();
        for line in 0..200u32 {
            let long = format!("HIT-{line}-{}", "X".repeat(990));
            bytes.extend_from_slice(format!("{long}\r\n").as_bytes());
        }
        session.terminal_mut().advance(&bytes);
    }

    // The history is re-laid at the width it is read at, in pieces that fit
    // in a frame (the termcore's own rule), and the rows that are in flight
    // are not readable yet. The search walks the history, so it must not walk
    // it while the re-lay is running: a row that is not there yet is a row
    // the answer does not count, and the answer would say that nothing was
    // cut.
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let ready = harness
            .app
            .active_session()
            .map(|session| {
                let terminal = session.terminal();
                let cols = terminal.grid().cols();
                terminal.scrollback().laid_at().is_some()
                    && terminal
                        .scrollback()
                        .iter()
                        .all(|line| !line.text(line.visible(cols)).trim().is_empty())
            })
            .unwrap_or(false);
        if ready {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the history did not become readable"
        );
        harness.app.tick();
        std::thread::sleep(Duration::from_millis(5));
    }

    let tabs = tabs(&harness.call(Command::ListTabs));
    let id = tabs[0]["id"].as_u64().expect("the tab has an id");
    let answer = harness.call(Command::SearchOutput {
        session: id.to_string(),
        query: "hit-".to_string(),
    });
    let value = data(&answer);
    let matches = value["matches"]
        .as_array()
        .expect("the answer carries matches");
    let text = serde_json::to_string(&value).expect("the answer is JSON");
    assert!(
        text.len() <= emuterra_ui::app::SEARCH_OUTPUT_MAX_BYTES + 1024,
        "the answer is {} bytes — the bound was not applied",
        text.len()
    );
    assert!(
        matches.len() <= emuterra_ui::app::SEARCH_OUTPUT_MAX_LINES,
        "the answer carries {} lines",
        matches.len()
    );
    assert_eq!(
        value["truncated"].as_bool(),
        Some(true),
        "the answer was cut and did not say so"
    );
}

/// The **confirmation panel** shows the tool's **exact** text and its default
/// button is *Refuse*; only *Allow* allows.
#[test]
fn a_confirmation_panel_shows_the_exact_text_and_defaults_to_refuse() {
    let exact = "echo 'two  spaces' \r";

    // **The default**: `Enter` on the panel refuses, and the answer says so.
    let mut harness = Harness::new();
    let endpoint = harness.endpoint.clone();
    let text = exact.to_string();
    let id = unique_id();
    let handle = std::thread::spawn(move || {
        let mut client = Client::new(endpoint, Duration::from_secs(20), 0, MAX_MESSAGE);
        client.call_with_id(
            id,
            Command::Confirm {
                tool: "send_input".to_string(),
                text,
                host: "web-1".to_string(),
                reason: String::new(),
                rule: String::new(),
            },
        )
    });

    // The panel is up, and the rows say what the tool is and would send.
    let deadline = Instant::now() + Duration::from_secs(20);
    while harness.app.open_prompt_id().is_none() {
        assert!(Instant::now() < deadline, "the panel did not open");
        harness.app.tick();
        std::thread::sleep(Duration::from_millis(2));
    }
    let lines = harness.app.modal_lines();
    // The panel draws the text through the visible renderer (SEC-B-2): the raw
    // carriage return is shown as `␍`, and the raw text still travels unchanged.
    let rendered = "echo 'two  spaces' \u{240D}";
    assert!(
        lines.iter().any(|line| line.ends_with(rendered)),
        "the exact text is one row through the visible renderer: {lines:?}"
    );
    assert!(
        !lines.iter().any(|line| line.contains('\r')),
        "no raw carriage return is drawn: {lines:?}"
    );
    assert!(exact.contains('\r'), "the original text is still raw");
    assert!(
        lines.iter().any(|line| line.contains("send_input")),
        "the tool is named: {lines:?}"
    );
    assert!(
        lines.iter().any(|line| line.contains("web-1")),
        "the host is named: {lines:?}"
    );

    assert!(harness.app.modal_press(enter()), "Enter answers the panel");
    let answer = harness.wait_for(handle);
    assert_eq!(
        data(&answer)["allowed"].as_bool(),
        Some(false),
        "the default button refuses: {answer:?}"
    );

    // **The other answer**: move to *Allow* with `Right`, and the person's
    // answer is `true`.
    let endpoint = harness.endpoint.clone();
    let text = exact.to_string();
    let id = unique_id();
    let handle = std::thread::spawn(move || {
        let mut client = Client::new(endpoint, Duration::from_secs(20), 0, MAX_MESSAGE);
        client.call_with_id(
            id,
            Command::Confirm {
                tool: "send_input".to_string(),
                text,
                host: "web-1".to_string(),
                reason: String::new(),
                rule: String::new(),
            },
        )
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    while harness.app.open_prompt_id().is_none() {
        assert!(Instant::now() < deadline, "the panel did not open");
        harness.app.tick();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(harness.app.modal_press(right()), "Right moves to *Allow*");
    assert!(harness.app.modal_press(enter()), "Enter answers the panel");
    let answer = harness.wait_for(handle);
    assert_eq!(
        data(&answer)["allowed"].as_bool(),
        Some(true),
        "the person allowed the text: {answer:?}"
    );
}

/// The `Right` key — the button row's move to the next button.
fn right() -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Right,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

// ── The process: the hand-over and the exit code ──────────────────────────

/// The **fake window** the process talks to: a socket of its own that records
/// what it was asked.
struct FakeWindow {
    /// The `cli.ipc_path` the endpoint was made from — the settings name it.
    socket: PathBuf,
    seen: Arc<Mutex<Vec<Command>>>,
}

impl FakeWindow {
    fn new(dir: &Path) -> FakeWindow {
        let (endpoint, socket) = endpoint_in(dir);
        let seen: Arc<Mutex<Vec<Command>>> = Arc::new(Mutex::new(Vec::new()));
        let recorder = Arc::clone(&seen);
        let server = Server::bind(&endpoint, MAX_MESSAGE, 256, IDLE).expect("the socket is bound");
        std::thread::spawn(move || {
            server.accept_loop(move |request: Request| {
                recorder
                    .lock()
                    .expect("THE LOCK IS NOT POISONED")
                    .push(request.cmd.clone());
                match request.cmd {
                    Command::OpenTab { hosts, .. } => Answer::ok(
                        request.id,
                        emuterra_ipc::ResponseData::Json(
                            serde_json::json!({ "opened": hosts.len() }),
                        ),
                    ),
                    other => Answer::ok(
                        request.id,
                        emuterra_ipc::ResponseData::Json(
                            serde_json::json!({ "command": other.name() }),
                        ),
                    ),
                }
            })
        });
        FakeWindow { socket, seen }
    }

    fn seen(&self) -> Vec<Command> {
        self.seen.lock().expect("THE LOCK IS NOT POISONED").clone()
    }
}

/// The settings a second instance reads, in a directory of its own.
///
/// The path is written as a **TOML basic string**, so a Windows path's
/// backslashes are escaped: an unescaped `C:\Users` is not a TOML escape and
/// the file does not parse.
fn settings_in(dir: &Path, socket: &Path, mode: &str) -> std::path::PathBuf {
    let file = dir.join("settings.toml");
    let text = format!(
        "[general]\nsingle_instance = \"{mode}\"\n\n[cli]\nipc_path = \"{}\"\n",
        socket.display().to_string().replace('\\', "\\\\")
    );
    std::fs::write(&file, text).expect("the settings are written");
    file
}

/// The **binary**, with the environment a test controls.
fn the_binary(dir: &std::path::Path, args: &[&str]) -> std::process::Command {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_emuterra-gui"));
    command
        .arg("--capture-dir")
        .arg(dir)
        .args(args)
        // The runtime directory is **ours**: the lock file is written there,
        // and it must not be written into the machine's own.
        .env("XDG_RUNTIME_DIR", dir)
        // The person's own hosts are not read: the config is the demo one.
        .env(
            "EMUTERRA_SSH_CONFIG",
            "/home/user/git/emuterra/ci/fixtures/demo/no-such-config",
        );
    command
}

/// A second instance **hands the command line over** and exits.
///
/// The hand-over is the `OpenTab` the running window is asked for — and the
/// process exits **0**, because it did what it was asked to do.
#[test]
fn a_second_instance_hands_over_and_exits() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let window = FakeWindow::new(dir.path());
    settings_in(dir.path(), &window.socket, "reuse");

    let output = the_binary(dir.path(), &["web-1"]).output_within(Duration::from_secs(90));
    assert_eq!(
        output.status.code(),
        Some(0),
        "the second instance exited with {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    // The **hand-over**: the host on the command line went to the window that
    // is running.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let seen = window.seen();
        if seen
            .iter()
            .any(|command| matches!(command, Command::OpenTab { hosts, .. } if hosts == &["web-1".to_string()]))
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the hand-over did not happen: {seen:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// `general.single_instance = "error"` exits **9**.
#[test]
fn single_instance_error_exits_9() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let window = FakeWindow::new(dir.path());
    settings_in(dir.path(), &window.socket, "error");

    let output = the_binary(dir.path(), &["web-1"]).output_within(Duration::from_secs(90));
    assert_eq!(
        output.status.code(),
        Some(9),
        "the exit code is 9: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        !String::from_utf8_lossy(&output.stderr).is_empty(),
        "and it says why"
    );
}

/// The **socket** is the authority before a lock is taken over.
///
/// The lock file names a pid that is **not running** — the shape a window that
/// was killed leaves behind — and the socket **answers**. The window asks the
/// socket first, so it hands over and exits; it does not take the lock over,
/// and the file is left exactly as it was.
#[test]
fn the_socket_is_the_authority_before_a_lock_is_taken_over() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let window = FakeWindow::new(dir.path());
    settings_in(dir.path(), &window.socket, "reuse");

    // The **stale lock**: a pid that cannot be running.
    let runtime = dir.path().join("emuterra");
    std::fs::create_dir_all(&runtime).expect("the runtime directory is made");
    let lock = runtime.join("emuterra.lock");
    std::fs::write(&lock, "4000000\n").expect("the lock file is written");

    let output = the_binary(dir.path(), &["web-1"]).output_within(Duration::from_secs(90));
    assert_eq!(
        output.status.code(),
        Some(0),
        "the socket answered and the instance handed over: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    // The hand-over happened, so the socket was the authority.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if !window.seen().is_empty() {
            break;
        }
        assert!(Instant::now() < deadline, "the hand-over did not happen");
        std::thread::sleep(Duration::from_millis(10));
    }
    // And the lock file was **not** taken over: it still says what it said.
    assert_eq!(
        std::fs::read_to_string(&lock).expect("the lock file is there"),
        "4000000\n",
        "the lock was taken over, and the socket was not asked first"
    );
}

// ── The keys ────────────────────────────────────────────────────────────────

/// An id that no other request of this machine carries.
///
/// The client's own counter starts at **one** in every process, and the
/// window's dedup table is **shared by every client of the socket**: two
/// clients that both start at one would have their second requests answered
/// from the first's answers.
fn unique_id() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_nanos() as u64)
        .unwrap_or(0);
    nanos ^ (u64::from(std::process::id()) << 32)
}

/// A character key.
fn typed(c: char) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char(c),
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// The `Enter` key.
fn enter() -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Enter,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

// ── The log subscriber ─────────────────────────────────────────────────────

/// A subscriber that **formats** every field and writes it into a buffer.
///
/// The property proven is not the output of a formatter but the **catching of
/// the fields**: `?value` always ends up in `Visit::record_debug`, and that is
/// the point at which the `Debug` of a secret becomes `«redacted»`.
struct Collector {
    output: Arc<Mutex<String>>,
    next_span: std::sync::atomic::AtomicU64,
}

impl Collector {
    fn new() -> (Self, Arc<Mutex<String>>) {
        let output = Arc::new(Mutex::new(String::new()));
        (
            Self {
                output: Arc::clone(&output),
                next_span: std::sync::atomic::AtomicU64::new(1),
            },
            output,
        )
    }

    fn line(&self, compose: impl FnOnce(&mut String)) {
        let mut buffer = self.output.lock().expect("THE BUFFER IS LOCKED");
        compose(&mut buffer);
        buffer.push('\n');
    }
}

impl tracing::Subscriber for Collector {
    fn enabled(&self, _meta: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, attrs: &tracing::span::Attributes<'_>) -> tracing::Id {
        self.line(|output| {
            let _ = write!(output, "span {} {{", attrs.metadata().name());
            attrs.record(&mut visitor(output));
            output.push('}');
        });
        tracing::Id::from_u64(
            self.next_span
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        )
    }

    fn record(&self, _span: &tracing::Id, values: &tracing::span::Record<'_>) {
        self.line(|output| {
            output.push_str("span.record {");
            values.record(&mut visitor(output));
            output.push('}');
        });
    }

    fn record_follows_from(&self, _span: &tracing::Id, _follows: &tracing::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let meta = event.metadata();
        self.line(|output| {
            let _ = write!(output, "{} {}: ", meta.level(), meta.target());
            event.record(&mut visitor(output));
        });
    }

    fn enter(&self, _span: &tracing::Id) {}

    fn exit(&self, _span: &tracing::Id) {}
}

/// The visitor that writes every field into the buffer.
fn visitor(output: &mut String) -> Visitor<'_> {
    Visitor { output }
}

/// The visitor of [`Collector`].
struct Visitor<'a> {
    output: &'a mut String,
}

impl tracing::field::Visit for Visitor<'_> {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        use std::fmt::Write;
        let _ = write!(self.output, "{}={:?} ", field.name(), value);
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        use std::fmt::Write;
        let _ = write!(self.output, "{}={value} ", field.name());
    }
}

// ---------------------------------------------------------------------------
// The `Exec` command
// ---------------------------------------------------------------------------

/// A **runner** that answers with fixed words — the window's own seam.
///
/// The real runner is the core crate's SSH runner; this one says what it was
/// asked and what it printed, so that the test is about the window's half and
/// not about a host.
#[derive(Default)]
struct FakeRunner {
    calls: Mutex<Vec<(String, String)>>,
}

impl FakeRunner {
    /// What it was asked to run, and where.
    fn calls(&self) -> Vec<(String, String)> {
        self.calls.lock().expect("the calls").clone()
    }
}

impl emuterra_ui::parallel_dialog::HostRunner for FakeRunner {
    fn run(
        &self,
        request: emuterra_parallel::TaskRequest,
        sink: &mut dyn emuterra_parallel::OutputSink,
        _cancel: &dyn emuterra_parallel::CancelSignal,
    ) -> Result<u32, emuterra_parallel::RunError> {
        self.calls
            .lock()
            .expect("the calls")
            .push((request.target.alias().to_string(), request.command.clone()));
        sink.stdout(b"hello\n");
        Ok(0)
    }
}

/// The window with a **runner** and the **host** it runs on — the `Exec`
/// command's own two facts.
fn with_runner(harness: Harness, alias: &str, runner: Arc<FakeRunner>) -> Harness {
    let facts = emuterra_session::filter::HostFacts {
        alias: alias.to_string(),
        user: "root".to_string(),
        group: String::new(),
        port: "22".to_string(),
        hostname: "10.0.0.1".to_string(),
        tags: Vec::new(),
    };
    let mut harness = harness;
    harness.app = harness
        .app
        .with_host_facts(vec![facts])
        .on_parallel_runner(runner);
    harness
}

/// **`Exec` runs a command on a host** — the window's own answer, with the
/// output the command printed.
///
/// The work happens **off the window's tick**: the tick hands the work over
/// and the worker answers, so a command that takes a minute does not freeze
/// the window that is asked about it.
#[test]
fn the_exec_command_runs_a_command_on_a_host() {
    let runner = Arc::new(FakeRunner::default());
    let mut harness = with_runner(Harness::new(), "web-1", Arc::clone(&runner));

    let answer = harness.call(Command::Exec {
        host: "web-1".to_string(),
        cmd: "uptime".to_string(),
    });
    let payload = ok_json(&answer);
    assert_eq!(payload["stdout"], "hello\n", "the output is the answer");
    assert_eq!(payload["stderr"], "", "the two streams are apart");
    assert_eq!(payload["code"], 0, "the exit code is the remote's");
    assert_eq!(
        runner.calls(),
        vec![("web-1".to_string(), "uptime".to_string())],
        "the command ran on the host it named"
    );
}

/// **A host the window does not know is refused** — and the answer says why.
#[test]
fn the_exec_command_refuses_a_host_that_is_not_there() {
    let runner = Arc::new(FakeRunner::default());
    let mut harness = with_runner(Harness::new(), "web-1", Arc::clone(&runner));

    let answer = harness.call(Command::Exec {
        host: "no-such-host".to_string(),
        cmd: "uptime".to_string(),
    });
    assert!(
        matches!(
            answer.response,
            Response::Err {
                code: emuterra_ipc::ErrorCode::Refused,
                ..
            }
        ),
        "the unknown host is refused: {answer:?}"
    );
    assert!(
        runner.calls().is_empty(),
        "nothing ran: {:?}",
        runner.calls()
    );
}

/// Runs a child to its end **within a bound**, and kills it past the bound.
///
/// A second instance that failed to hand over opens a window of its own and
/// never exits: a test that waited for it would hang until the gate's bound
/// and leave a window behind. The bound turns that into a failure that names
/// what happened.
trait OutputWithin {
    fn output_within(&mut self, bound: Duration) -> std::process::Output;
}

impl OutputWithin for std::process::Command {
    fn output_within(&mut self, bound: Duration) -> std::process::Output {
        let mut child = self
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("the binary runs");
        let deadline = Instant::now() + bound;
        loop {
            if child.try_wait().expect("the child can be asked").is_some() {
                return child.wait_with_output().expect("the output reads");
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!(
                    "the binary did not exit within {bound:?}: a second instance that does not \
                     hand over opens a window of its own"
                );
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// A question nobody answers is answered "no answer" once its server-side bound
/// passes (SEC-B-8), so the worker that asked is not held for ever.
#[test]
fn an_unanswered_question_with_a_deadline_is_cancelled() {
    let (bridge, _inbox) = emuterra_ui::prompt::prompt_channel();
    let reply = bridge.ask_woken_timeout(
        emuterra_ui::prompt::PromptRequest::Secret {
            prompt: "Password".to_string(),
            confirm: false,
        },
        || {},
        Duration::from_millis(50),
    );
    assert!(
        matches!(reply, emuterra_ui::prompt::PromptReply::Cancelled),
        "the unanswered question is answered with no answer: {reply:?}"
    );
}

/// An activity event carries the command rule's verdict and rule to the
/// window's list.
#[test]
fn an_activity_event_with_a_note_is_listed_with_the_note() {
    let mut harness = Harness::placeholder();
    let answer = harness.call(Command::McpActivity {
        tool: "run_command".to_string(),
        session: None,
        host: Some("web-1".to_string()),
        phase: "finish".to_string(),
        outcome: Some("allowed".to_string()),
        text: Some("rm /tmp/x".to_string()),
        note: Some("asked: destructive (rm)".to_string()),
    });
    assert!(matches!(answer.response, Response::Ok(_)), "{answer:?}");
    let records = harness.app.mcp_activity().records();
    let detail = records.back().expect("a record").detail();
    assert!(detail.contains("asked: destructive (rm)"), "{detail}");
}

/// The screen is the grid's rows and the cursor, and a named key is pressed
/// as the keyboard would press it.
#[test]
fn the_screen_is_read_and_a_named_key_is_pressed() {
    let mut harness = Harness::placeholder();
    let session = session_id_of(&mut harness);
    harness
        .app
        .active_session_mut()
        .expect("a session")
        .terminal_mut()
        .advance(b"\x1b[2J\x1b[3;5Hmenu\x1b[1;1H");
    let answer = harness.call(Command::ReadScreen {
        session: session.clone(),
    });
    let value = data(&answer);
    assert_eq!(value["rows"][2], "    menu", "{value}");
    assert_eq!(value["cursor"], serde_json::json!({ "row": 0, "col": 0 }));

    let pressed = harness.call(Command::SendKey {
        session: session.clone(),
        key: "ctrl+c".to_string(),
    });
    assert!(matches!(pressed.response, Response::Ok(_)), "{pressed:?}");
    let unknown = harness.call(Command::SendKey {
        session,
        key: "hello".to_string(),
    });
    assert!(!matches!(unknown.response, Response::Ok(_)), "{unknown:?}");
}

/// Output that came **between** an input and the wait is not lost, and only
/// the first wait after the input counts it.
#[test]
fn the_first_wait_after_an_input_starts_at_the_input() {
    let mut harness = Harness::placeholder();
    let session = session_id_of(&mut harness);
    harness.call(Command::Broadcast {
        target: Some(session.clone()),
        text: "x".to_string(),
    });
    harness
        .app
        .active_session_mut()
        .expect("a session")
        .terminal_mut()
        .advance(b"early answer\r\n");
    // The first wait is over as soon as it is registered, so it goes through
    // the plain call and not through the helper that watches for it.
    let mut wait = || {
        let answer = harness.call(Command::WaitOutput {
            session: session.clone(),
            pattern: Some("early answer".to_string()),
            quiet_ms: Some(50),
            timeout_ms: Some(5_000),
        });
        data(&answer)["reason"].clone()
    };
    assert_eq!(wait(), "pattern");
    assert_eq!(wait(), "quiet", "the second wait starts anew");
}
