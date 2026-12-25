//! The **MCP tools over the window**.
//!
//! Every test here drives the bridge over an **in-process** transport: no
//! socket, no process and no window. The transport is the seam — the real one
//! is `emuterra_ipc::Client`, and the fake one records what was asked and
//! answers with a value — so the claims are about the **commands** the bridge
//! sends and the **answers** it gives back.
//!
//! The claims are `the_window_answers_the_session_tools`,
//! `with_no_window_the_tool_refuses_with_a_sentence`,
//! `the_read_output_command_asks_for_the_lines`,
//! `the_new_commands_are_in_the_protocol` and
//! `send_input_reaches_the_pane_only_after_the_window_confirms`.

use std::cell::RefCell;
use std::io::Cursor;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emuterra_ai::mcp::tools::{Bridge, BridgeError, NO_WINDOW};
use emuterra_ai::mcp::window::{ClientTransport, Transport, WindowBridge};
use emuterra_ipc::{
    read_frame, write_frame, Answer, Command, Endpoint, IpcError, Request, ResponseData,
    BUILT_COMMANDS, PROTOCOL_VERSION,
};
use serde_json::{json, Value};

/// The bound on one in-test call. A tool that hangs has to fail the test, not
/// the test run.
const WAIT: Duration = Duration::from_secs(5);

/// A successful answer carrying a value.
fn ok(value: Value) -> Result<Answer, IpcError> {
    Ok(Answer::ok_value(1, value))
}

/// A transport that answers with a **function** and records what it was
/// asked, in order.
struct Scripted<F: Fn(&Command) -> Result<Answer, IpcError>> {
    calls: Rc<RefCell<Vec<Command>>>,
    answer: F,
}

impl<F: Fn(&Command) -> Result<Answer, IpcError>> Transport for Scripted<F> {
    fn call(&self, command: Command, _timeout: Duration) -> Result<Answer, IpcError> {
        self.calls.borrow_mut().push(command.clone());
        (self.answer)(&command)
    }
}

/// The tab list every scripted answer starts from.
fn tabs_answer() -> Value {
    json!({
        "tabs": [{ "id": 3, "title": "web-1", "host": "web-1", "panes": 1 }]
    })
}

/// **The window answers the session tools** — each of the eight reaches the
/// command it names, and the answer is the window's own text.
#[test]
fn the_window_answers_the_session_tools() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&calls);
    let transport = Scripted {
        calls: recorded,
        answer: |command: &Command| match command {
            Command::ListTabs => ok(tabs_answer()),
            Command::ReadOutput { session, lines } => ok(json!({
                "session": session,
                "text": format!("the last {lines} lines"),
            })),
            Command::SearchOutput { session, query } => ok(json!({
                "session": session,
                "matches": [format!("{query} is here")],
            })),
            Command::WaitOutput {
                session,
                pattern,
                quiet_ms,
                timeout_ms,
            } => ok(json!({
                "session": session,
                "pattern": pattern,
                "quiet_ms": quiet_ms,
                "timeout_ms": timeout_ms,
                "output": "waited",
                "reason": "pattern",
                "truncated": false,
            })),
            Command::RunInSession {
                session,
                command,
                timeout_ms,
            } => ok(json!({
                "session": session,
                "command": command,
                "timeout_ms": timeout_ms,
                "output": "ran",
                "completed": true,
                "truncated": false,
            })),
            Command::ListFiles { session, path } => ok(json!({
                "session": session,
                "path": path,
                "entries": [],
            })),
            Command::OpenTab { hosts, focus, .. } => ok(json!({
                "opened": hosts.len(),
                "focused": focus,
            })),
            Command::CloseTab { id } => ok(json!({ "closed": id })),
            Command::Confirm { .. } => ok(json!({ "allowed": true })),
            Command::Broadcast { target, text } => ok(json!({
                "panes": 1,
                "target": target,
                "text": text,
            })),
            other => panic!(
                "the bridge asked for `{}`, which is not a tool",
                other.name()
            ),
        },
    };
    let bridge = WindowBridge::new(transport, WAIT);

    // The list, and the text is the window's JSON.
    let sessions = bridge.list_sessions().expect("the list answers");
    assert!(
        sessions.contains("\"host\":\"web-1\""),
        "the answer is the window's own: {sessions}"
    );

    let output = bridge.read_output("3", 20).expect("the output answers");
    assert!(output.contains("the last 20 lines"), "{output}");

    let searched = bridge
        .search_output("3", "error")
        .expect("the search answers");
    assert!(searched.contains("error is here"), "{searched}");

    let files = bridge.list_files("3", "/tmp").expect("the listing answers");
    assert!(files.contains("\"path\":\"/tmp\""), "{files}");

    let opened = bridge.open_session("web-1").expect("the tab opens");
    assert!(opened.contains("\"opened\":1"), "{opened}");

    let closed = bridge.close_session("3").expect("the tab closes");
    assert!(closed.contains("\"closed\":3"), "{closed}");

    let typed = bridge.send_input("3", "ls").expect("the text is sent");
    assert!(typed.contains("\"panes\":1"), "{typed}");

    // The host list is read from the local bookmark store, not from IPC.
    let dir = tempfile::tempdir().expect("a temporary bookmark directory");
    let settings = dir.path().join("settings.toml");
    let bookmarks = dir.path().join("bookmarks.toml");
    std::fs::write(&settings, "").expect("settings file");
    std::fs::write(
        &bookmarks,
        r#"[[bookmark]]
name = "wsl"
hostname = "192.0.2.1"
port = 22
user = "fixture"
auth = { mode = "key", remember = false }
legacy_algorithms = false
note = ""
tags = []
tunnels = []
"#,
    )
    .expect("bookmark file");
    let local_bridge = WindowBridge::new(
        Scripted {
            calls: Rc::clone(&calls),
            answer: |_| panic!("list_hosts must not use the IPC transport"),
        },
        WAIT,
    )
    .with_bookmark_paths(bookmarks, settings);
    let hosts = local_bridge
        .list_hosts()
        .expect("local bookmark list answers");
    assert!(hosts.contains("wsl"), "the bookmark is listed: {hosts}");
    assert_eq!(
        calls.borrow().len(),
        9,
        "list_hosts does not ask the window"
    );

    let calls = calls.borrow();
    let names: Vec<&str> = calls.iter().map(Command::name).collect();
    assert_eq!(
        names,
        vec![
            "ListTabs",     // list_sessions
            "ReadOutput",   // read_output
            "SearchOutput", // search_output
            "ListFiles",    // list_files
            "OpenTab",      // open_session
            "CloseTab",     // close_session
            "ListTabs",     // send_input: the host of the session
            "Confirm",      // send_input: the person is asked
            "Broadcast",    // send_input: only after the answer
        ],
        "each tool reaches the command it names: {names:?}"
    );

    match &calls[4] {
        Command::OpenTab { hosts, focus, .. } => {
            assert_eq!(hosts, &vec!["web-1".to_string()], "the host is the tool's");
            assert!(!*focus, "the session the tool opened must not steal focus");
        }
        other => panic!("open_session is OpenTab: {other:?}"),
    }
    match &calls[7] {
        Command::Confirm {
            tool, text, host, ..
        } => {
            assert_eq!(tool, "send_input");
            assert_eq!(text, "ls");
            assert_eq!(host, "web-1", "the panel names where the text goes");
        }
        other => panic!("send_input asks first: {other:?}"),
    }
    match &calls[8] {
        Command::Broadcast { target, text } => {
            assert_eq!(
                target.as_deref(),
                Some("3"),
                "the named session is the target"
            );
            assert_eq!(text, "ls", "the same text after the answer");
        }
        other => panic!("send_input writes after the answer: {other:?}"),
    }
}

/// `wait_output` reaches the window as `WaitOutput` with the optional waits
/// and never asks the person: it is a read.
#[test]
fn wait_output_asks_the_window_with_the_arguments() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&calls);
    let transport = Scripted {
        calls: recorded,
        answer: |command: &Command| match command {
            Command::WaitOutput { .. } => ok(json!({
                "output": "done",
                "reason": "pattern",
                "truncated": false,
            })),
            other => panic!("wait_output asked for {}", other.name()),
        },
    };
    let bridge = WindowBridge::new(transport, WAIT);
    let answer = bridge
        .wait_output("3", Some("READY"), Some(200), Some(2000))
        .expect("wait_output answers");
    assert!(answer.contains("done"), "{answer}");
    let calls = calls.borrow();
    assert_eq!(calls.len(), 1, "one command, no confirmation: {calls:?}");
    match &calls[0] {
        Command::WaitOutput {
            session,
            pattern,
            quiet_ms,
            timeout_ms,
        } => {
            assert_eq!(session, "3");
            assert_eq!(pattern.as_deref(), Some("READY"));
            assert_eq!(*quiet_ms, Some(200));
            assert_eq!(*timeout_ms, Some(2000));
        }
        other => panic!("wait_output is WaitOutput: {other:?}"),
    }
}

/// `run_in_session` asks the window with `RunInSession` and the long bound;
/// the exact-text confirmation belongs to the tool handler's `Confirm`.
#[test]
fn run_in_session_asks_the_window() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&calls);
    let transport = Scripted {
        calls: recorded,
        answer: |command: &Command| match command {
            Command::RunInSession { .. } => ok(json!({
                "output": "ran",
                "completed": true,
                "truncated": false,
            })),
            other => panic!("run_in_session asked for {}", other.name()),
        },
    };
    let bridge = WindowBridge::new(transport, WAIT);
    let answer = bridge
        .run_in_session("3", "ls -la", Some(9000))
        .expect("run_in_session answers");
    assert!(answer.contains("ran"), "{answer}");
    let calls = calls.borrow();
    let names: Vec<&str> = calls.iter().map(Command::name).collect();
    assert_eq!(names, vec!["RunInSession"], "{names:?}");
    match &calls[0] {
        Command::RunInSession {
            session,
            command,
            timeout_ms,
        } => {
            assert_eq!(session, "3");
            assert_eq!(command, "ls -la");
            assert_eq!(*timeout_ms, Some(9000));
        }
        other => panic!("the run is RunInSession: {other:?}"),
    }
}

/// The bridge forwards an activity event to the window as `McpActivity`.
#[test]
fn activity_is_forwarded_as_mcp_activity() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&calls);
    let transport = Scripted {
        calls: recorded,
        answer: |command: &Command| match command {
            Command::McpActivity { .. } => ok(json!({"recorded": true})),
            other => panic!("activity asked for {}", other.name()),
        },
    };
    let bridge = WindowBridge::new(transport, WAIT);
    bridge.activity(&emuterra_ai::mcp::tools::ActivityEvent {
        tool: "run_in_session".to_string(),
        session: Some("3".to_string()),
        host: None,
        phase: emuterra_ai::mcp::tools::ActivityPhase::Finished,
        outcome: Some(emuterra_ai::mcp::tools::ActivityOutcome::Allowed),
        text: Some("ls -la".to_string()),
        note: Some("asked: destructive (rm)".to_string()),
    });
    let calls = calls.borrow();
    assert_eq!(calls.len(), 1, "one event: {calls:?}");
    match &calls[0] {
        Command::McpActivity {
            tool,
            session,
            phase,
            outcome,
            text,
            note,
            ..
        } => {
            assert_eq!(note.as_deref(), Some("asked: destructive (rm)"));
            assert_eq!(tool, "run_in_session");
            assert_eq!(session.as_deref(), Some("3"));
            assert_eq!(phase, "finish");
            assert_eq!(outcome.as_deref(), Some("allowed"));
            assert_eq!(text.as_deref(), Some("ls -la"));
        }
        other => panic!("activity is McpActivity: {other:?}"),
    }
}

/// `list_hosts` exposes only its public six-field host projection, never the
/// bookmark's credential path, sealed macro, note or tunnel configuration.
#[test]
fn list_hosts_returns_only_the_six_public_host_fields() {
    let dir = tempfile::tempdir().expect("a temporary bookmark directory");
    let settings = dir.path().join("settings.toml");
    let bookmarks = dir.path().join("bookmarks.toml");
    std::fs::write(&settings, "").expect("settings file");
    std::fs::write(
        &bookmarks,
        r#"[[bookmark]]
name = "fixture-host"
group = "fixture-group"
alias = "fixture-alias"
hostname = "192.0.2.44"
port = 2222
user = "fixture-user"
auth = { mode = "key", remember = false }
legacy_algorithms = false
identity_file = "/private/fixture-identity-marker"
startup_macro = "sealed-startup-marker"
note = "private-note-marker"
tags = ["fixture"]

[[bookmark.tunnels]]
name = "private-tunnel-marker"
kind = "local"
bind = "127.0.0.1:private-bind-marker"
local_port = 32017
remote_host = "tunnel-only.invalid"
remote_port = 32018
autostart = false
label = "private-tunnel-label"
"#,
    )
    .expect("bookmark file");
    let bridge = WindowBridge::new(
        Scripted {
            calls: Rc::new(RefCell::new(Vec::new())),
            answer: |_| panic!("list_hosts must not use the IPC transport"),
        },
        WAIT,
    )
    .with_bookmark_paths(bookmarks, settings);

    let hosts = bridge.list_hosts().expect("local bookmark list answers");
    let hosts: Value = serde_json::from_str(&hosts).expect("list_hosts returns JSON");
    let rows = hosts.as_array().expect("host list is an array");
    assert_eq!(rows.len(), 1);
    let host = rows[0].as_object().expect("host is a JSON object");
    let keys: std::collections::BTreeSet<&str> = host.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        std::collections::BTreeSet::from(["name", "alias", "group", "hostname", "port", "user"]),
        "MCP receives exactly the six approved host fields"
    );
    assert_eq!(host["name"], "fixture-host");
    assert_eq!(host["alias"], "fixture-alias");
    assert_eq!(host["group"], "fixture-group");
    assert_eq!(host["hostname"], "192.0.2.44");
    assert_eq!(host["port"], 2222);
    assert_eq!(host["user"], "fixture-user");

    let serialized = hosts.to_string();
    for private_value in [
        "/private/fixture-identity-marker",
        "sealed-startup-marker",
        "private-note-marker",
        "private-tunnel-marker",
        "private-bind-marker",
        "tunnel-only.invalid",
        "private-tunnel-label",
    ] {
        assert!(
            !serialized.contains(private_value),
            "host list leaked `{private_value}`: {serialized}"
        );
    }
}

/// **With no window the tool refuses with the sentence** — and it does not
/// hang. Every session tool is checked, and every call is given a deadline on
/// the test's side as well as the transport's.
#[test]
fn with_no_window_the_tool_refuses_with_a_sentence() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    // A socket that nothing listens on: connect fails at once on both
    // platforms, and the bridge must turn that into the refusal.
    let endpoint = Endpoint::Unix(dir.path().join("no-window.sock"));
    let bookmarks = dir.path().join("bookmarks.toml");
    let settings = dir.path().join("settings.toml");
    std::fs::write(&bookmarks, "").expect("empty bookmark file");
    std::fs::write(&settings, "").expect("empty settings file");
    let bridge = Arc::new(
        WindowBridge::new(
            ClientTransport::new(endpoint, 0, 1024 * 1024),
            Duration::from_millis(100),
        )
        .with_bookmark_paths(bookmarks, settings),
    );

    // Every tool that needs the window — the same eight `the_window_answers…`
    // drives, because "no window" must be the answer of **all** of them.
    type ToolCall = Box<dyn FnOnce() -> Result<String, BridgeError> + Send>;
    let mut calls: Vec<(&'static str, ToolCall)> = Vec::new();
    {
        let b = Arc::clone(&bridge);
        calls.push(("list_sessions", Box::new(move || b.list_sessions())));
    }
    {
        let b = Arc::clone(&bridge);
        calls.push(("read_output", Box::new(move || b.read_output("3", 5))));
    }
    {
        let b = Arc::clone(&bridge);
        calls.push(("search_output", Box::new(move || b.search_output("3", "x"))));
    }
    {
        let b = Arc::clone(&bridge);
        calls.push(("list_files", Box::new(move || b.list_files("3", "."))));
    }
    {
        let b = Arc::clone(&bridge);
        calls.push(("open_session", Box::new(move || b.open_session("web-1"))));
    }
    {
        let b = Arc::clone(&bridge);
        calls.push(("close_session", Box::new(move || b.close_session("3"))));
    }
    {
        let b = Arc::clone(&bridge);
        calls.push(("send_input", Box::new(move || b.send_input("3", "ls"))));
    }

    for (name, call) in calls {
        let (done, answered) = channel();
        std::thread::spawn(move || {
            let _ = done.send(call());
        });
        let result = answered
            .recv_timeout(WAIT)
            .unwrap_or_else(|_| panic!("the tool `{name}` hung with no window — it must refuse"));
        let error = result.expect_err("the tool refuses with no window");
        assert_eq!(
            error.to_string(),
            NO_WINDOW,
            "`{name}` refuses with the fixed sentence, and it was {error}"
        );
        assert!(
            matches!(error, BridgeError::NoWindow),
            "`{name}` says **why**: nobody is there, not a broken window"
        );
    }

    // The host list comes from the local bookmark file, not the absent window.
    assert_eq!(bridge.list_hosts().expect("local bookmark list"), "[]");
}

/// **`read_output` asks for the lines** — the number the tool was given, not
/// a default and not a clamp of the bridge's own.
#[test]
fn the_read_output_command_asks_for_the_lines() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&calls);
    let transport = Scripted {
        calls: recorded,
        answer: |_: &Command| ok(json!({ "text": "output" })),
    };
    let bridge = WindowBridge::new(transport, WAIT);

    bridge.read_output("3", 20).expect("the call answers");
    bridge.read_output("4", 1).expect("the call answers");
    bridge.read_output("5", 500).expect("the call answers");

    assert_eq!(
        *calls.borrow(),
        vec![
            Command::ReadOutput {
                session: "3".to_string(),
                lines: 20,
            },
            Command::ReadOutput {
                session: "4".to_string(),
                lines: 1,
            },
            Command::ReadOutput {
                session: "5".to_string(),
                lines: 500,
            },
        ],
        "the command carries the session and the number of lines"
    );
}

/// **The new commands are in the protocol**.
#[test]
fn the_new_commands_are_in_the_protocol() {
    let exact = "printf 'two  spaces'  \r\n";
    let commands = vec![
        Command::ReadOutput {
            session: "3".to_string(),
            lines: 20,
        },
        Command::SearchOutput {
            session: "3".to_string(),
            query: "no such file".to_string(),
        },
        Command::ListFiles {
            session: "3".to_string(),
            path: "/tmp".to_string(),
        },
        Command::Confirm {
            tool: "send_input".to_string(),
            text: exact.to_string(),
            host: "web-1".to_string(),
            reason: String::new(),
            rule: String::new(),
        },
    ];

    for command in commands {
        let name = command.name();
        assert!(
            BUILT_COMMANDS.contains(&name),
            "`{name}` is a built command of this protocol"
        );
        assert!(command.is_built(), "`{name}` is built and not reserved");
        assert!(
            command.not_built_answer(1).is_none(),
            "`{name}` has no not-built answer"
        );

        // One request through a real frame: the wire form is the command's.
        let request = Request {
            v: PROTOCOL_VERSION,
            id: 7,
            cmd: command.clone(),
        };
        let mut bytes = Vec::new();
        write_frame(&mut bytes, &request, 1024 * 1024).expect("the request fits");
        let read: Request =
            read_frame(&mut Cursor::new(bytes), 1024 * 1024).expect("the request reads back");
        assert_eq!(read.cmd, command, "`{name}` round-trips through a frame");

        if let Command::Confirm { text, .. } = &read.cmd {
            assert_eq!(
                text, exact,
                "the confirmation's text is byte for byte — no normalisation, no line ending"
            );
        }
    }

    let request = Request {
        v: PROTOCOL_VERSION,
        id: 9,
        cmd: Command::Confirm {
            tool: "send_input".to_string(),
            text: "ls".to_string(),
            host: "web-1".to_string(),
            reason: String::new(),
            rule: String::new(),
        },
    };
    let wire: Value = serde_json::to_value(&request).expect("the request is JSON");
    assert_eq!(wire["cmd"], "Confirm");
    assert_eq!(wire["args"]["tool"], "send_input");
    assert_eq!(wire["args"]["text"], "ls");
    assert_eq!(wire["args"]["host"], "web-1");
}

/// A transport that **stops at the confirmation** until the test releases it,
/// and records every command it saw.
struct Gated {
    calls: Arc<Mutex<Vec<Command>>>,
    /// Fires when the `Confirm` has arrived: the panel is up and the test can
    /// look at what has been sent so far.
    at_confirm: Mutex<Option<Sender<()>>>,
    /// The person's answer, sent by the test.
    release: Mutex<Receiver<bool>>,
}

impl Transport for Gated {
    fn call(&self, command: Command, _timeout: Duration) -> Result<Answer, IpcError> {
        self.calls.lock().expect("the calls").push(command.clone());
        match command {
            Command::ListTabs => ok(tabs_answer()),
            Command::Confirm { .. } => {
                if let Some(at_confirm) = self.at_confirm.lock().expect("the gate").take() {
                    let _ = at_confirm.send(());
                }
                let allowed = self
                    .release
                    .lock()
                    .expect("the answer")
                    .recv()
                    .expect("the test answers the panel");
                ok(json!({ "allowed": allowed }))
            }
            Command::Broadcast { .. } => ok(json!({ "panes": 1 })),
            other => panic!("unexpected command `{}`", other.name()),
        }
    }
}

/// **`send_input` reaches the pane only after the window confirms** — the
/// recording transport sees **zero** bytes before *Allow* and the exact text
/// after, and a refused panel sends nothing at all.
#[test]
fn send_input_reaches_the_pane_only_after_the_window_confirms() {
    // A text that a normalising transport would change: two spaces, a
    // trailing space and a carriage return. It must arrive as typed.
    let exact = "echo 'two  spaces' \r";

    let calls = Arc::new(Mutex::new(Vec::new()));
    let (confirm_seen, at_confirm) = channel();
    let (answer, release) = channel();
    let bridge = WindowBridge::new(
        Gated {
            calls: Arc::clone(&calls),
            at_confirm: Mutex::new(Some(confirm_seen)),
            release: Mutex::new(release),
        },
        WAIT,
    );

    let (done, finished) = channel();
    let text = exact.to_string();
    std::thread::spawn(move || {
        let _ = done.send(bridge.send_input("3", &text));
    });

    // The panel is up. **Nothing that carries the text to the pane** has been
    // sent: the only command with the text is the `Confirm` itself.
    at_confirm
        .recv_timeout(WAIT)
        .expect("the person is asked before anything is sent");
    {
        let calls = calls.lock().expect("the calls");
        assert!(
            !calls
                .iter()
                .any(|command| matches!(command, Command::Broadcast { .. })),
            "zero bytes reach the pane before *Allow*: {calls:?}"
        );
        assert_eq!(
            calls
                .iter()
                .filter(|command| matches!(command, Command::Confirm { .. }))
                .count(),
            1,
            "the text was shown once, in the confirmation: {calls:?}"
        );
    }

    // *Allow*.
    answer
        .send(true)
        .expect("the panel is waiting for an answer");
    finished
        .recv_timeout(WAIT)
        .expect("the call answers after *Allow*")
        .expect("the person allowed the text");

    let calls = calls.lock().expect("the calls");
    let sent: Vec<&Command> = calls
        .iter()
        .filter(|command| matches!(command, Command::Broadcast { .. }))
        .collect();
    assert_eq!(sent.len(), 1, "the text is sent once: {calls:?}");
    match sent[0] {
        Command::Broadcast { target, text } => {
            assert_eq!(
                target.as_deref(),
                Some("3"),
                "the named session is the target"
            );
            assert_eq!(text, exact, "the exact text, byte for byte");
        }
        other => panic!("the text is a broadcast: {other:?}"),
    }
    // The confirmation showed the same bytes.
    match calls
        .iter()
        .find(|command| matches!(command, Command::Confirm { .. }))
        .expect("the confirmation is in the log")
    {
        Command::Confirm {
            tool, text, host, ..
        } => {
            assert_eq!(tool, "send_input");
            assert_eq!(text, exact, "the panel showed the exact text");
            assert_eq!(host, "web-1", "the panel named the host");
        }
        other => panic!("the confirmation is a Confirm: {other:?}"),
    }
}

/// **A refused confirmation sends nothing** — and the refusal is a sentence.
#[test]
fn a_refused_confirmation_sends_nothing() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let (answer, release) = channel();
    let bridge = WindowBridge::new(
        Gated {
            calls: Arc::clone(&calls),
            at_confirm: Mutex::new(None),
            release: Mutex::new(release),
        },
        WAIT,
    );

    // `at_confirm` is `None`: the test answers as soon as the transport asks,
    // and the answer is already waiting in the buffered channel.
    let (done, finished) = channel();
    std::thread::spawn(move || {
        // The answer is in the channel before the transport asks for it.
        let _ = done.send(bridge.send_input("3", "rm -rf /tmp/example"));
    });
    answer.send(false).expect("the panel takes the answer");

    let error = finished
        .recv_timeout(WAIT)
        .expect("the call answers")
        .expect_err("the person refused");
    assert!(
        matches!(&error, BridgeError::Refused { reason } if reason.contains("refused")),
        "the refusal is a sentence: {error}"
    );
    assert_eq!(error.to_string(), "the person refused to send the text");
    assert!(
        !calls
            .lock()
            .expect("the calls")
            .iter()
            .any(|command| matches!(command, Command::Broadcast { .. })),
        "a refused confirmation reaches no pane"
    );
}

/// **A session id that is not a number is refused** before any call.
#[test]
fn a_session_that_is_not_an_id_is_refused() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&calls);
    let transport = Scripted {
        calls: recorded,
        answer: |_: &Command| panic!("no command is sent for a bad id"),
    };
    let bridge = WindowBridge::new(transport, WAIT);

    let error = bridge
        .close_session("session-1")
        .expect_err("the id is not a number");
    assert!(
        matches!(&error, BridgeError::Refused { reason } if reason.contains("session-1")),
        "the refusal names the id: {error}"
    );
    assert!(calls.borrow().is_empty(), "nothing was asked");
}

/// The answer that is **not** a value is a fault — a secret never becomes a
/// tool's text.
#[test]
fn a_secret_answer_is_not_a_tool_answer() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let transport = Scripted {
        calls,
        answer: |_: &Command| {
            Ok(Answer::ok(
                1,
                ResponseData::Secret(emuterra_ipc::SecretAnswer::new("MARKER-SECRET-123")),
            ))
        },
    };
    let bridge = WindowBridge::new(transport, WAIT);

    let error = bridge
        .list_sessions()
        .expect_err("a secret is not a session list");
    assert!(
        matches!(&error, BridgeError::Failed { reason } if reason.contains("secret")),
        "the fault says what happened: {error}"
    );
    assert!(
        !error.to_string().contains("MARKER-SECRET-123"),
        "the secret is not printed: {error}"
    );
}

/// **The gate's question is the window's panel too**: a read under `ask`
/// asks through `Confirm`, the summary is its text, and a refusal is a
/// refusal.
#[test]
fn the_bridge_answers_the_gates_question_through_the_panel() {
    use emuterra_ai::mcp::window::WindowBridge;
    use emuterra_ai::permission::{AskAnswer, AskRequest, Asker, Tool, ToolClass};

    let calls = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&calls);
    let transport = Scripted {
        calls,
        answer: move |command: &Command| match command {
            Command::Confirm {
                tool, text, host, ..
            } => {
                assert_eq!(tool, "read_output");
                assert_eq!(text, "read_output {\"session\":\"3\"}");
                assert_eq!(host, "web-1");
                ok(json!({ "allowed": true }))
            }
            other => panic!("unexpected command `{}`", other.name()),
        },
    };
    let bridge = WindowBridge::new(transport, WAIT);
    let request = AskRequest {
        tool: Tool::from_name("read_output").expect("the tool"),
        class: ToolClass::Read,
        host: Some("web-1".to_string()),
        summary: "read_output {\"session\":\"3\"}".to_string(),
        reason: String::new(),
        rule: String::new(),
    };
    assert_eq!(bridge.ask(&request), AskAnswer::Allow);
    assert_eq!(recorded.borrow().len(), 1, "one question, one panel");

    // The person says no: the bridge's answer is the refusal.
    let transport = Scripted {
        calls: Rc::new(RefCell::new(Vec::new())),
        answer: |_command: &Command| ok(json!({ "allowed": false })),
    };
    let bridge = WindowBridge::new(transport, WAIT);
    assert_eq!(bridge.ask(&request), AskAnswer::Refuse);
}

// ---------------------------------------------------------------------------
// The four tools that were reserved
// ---------------------------------------------------------------------------

/// The bound the tests use for one frame.
const MAX_MESSAGE: u64 = 1024 * 1024;

/// The endpoint of this test's own, in a temporary directory.
///
/// On Unix it is a socket file; on Windows it is a named pipe whose name
/// carries the process's id, so that two tests running at the same time do
/// not meet.
/// The number of endpoints handed out, so that two tests never share one.
#[cfg(windows)]
static ENDPOINTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The endpoint of this test's own, in a temporary directory.
///
/// On Unix it is a socket file; on Windows it is a named pipe whose name
/// carries the process's id, so that two tests running at the same time do
/// not meet.
fn endpoint_in(_dir: &tempfile::TempDir) -> Endpoint {
    #[cfg(unix)]
    {
        Endpoint::Unix(_dir.path().join("ipc.sock"))
    }
    #[cfg(windows)]
    {
        let number = ENDPOINTS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Endpoint::Pipe(format!(
            r"\\.\pipe\emuterra-ai-test-{}-{number}",
            std::process::id()
        ))
    }
}

/// **The four reserved tools reach the window** — over a **real** IPC
/// server, in this process.
///
/// The fixture is the window's own half: a server that answers the four
/// commands the way the window answers them (its Tunnels panel, its transfer
/// queue, its `Exec` and its confirmation panel). The claims are about the
/// **commands** the bridge sends and the **answers** it gives back.
#[test]
fn the_four_reserved_tools_reach_the_window() {
    let dir = tempfile::TempDir::new().expect("a temporary directory");
    let endpoint = endpoint_in(&dir);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&seen);
    let server = emuterra_ipc::Server::bind(&endpoint, MAX_MESSAGE, 16, Duration::from_secs(10))
        .expect("the server binds");
    std::thread::spawn(move || {
        server.accept_loop(move |request| {
            recorded
                .lock()
                .expect("the commands")
                .push(request.cmd.clone());
            match &request.cmd {
                Command::Tunnel { op, .. } => {
                    Answer::ok_value(request.id, json!({ "op": op, "tunnels": [] }))
                }
                Command::Transfer { op, args } => {
                    Answer::ok_value(request.id, json!({ "op": op, "args": args, "queued": [7] }))
                }
                Command::Exec { host, cmd } => Answer::ok_value(
                    request.id,
                    json!({ "host": host, "cmd": cmd, "stdout": "ok\n", "code": 0 }),
                ),
                Command::Confirm { .. } => Answer::ok_value(request.id, json!({ "allowed": true })),
                other => Answer::err(
                    request.id,
                    emuterra_ipc::ErrorCode::NotFound,
                    format!("`{}` is not one of these tools", other.name()),
                ),
            }
        })
    });

    let bridge = WindowBridge::new(
        ClientTransport::new(endpoint, 0, MAX_MESSAGE),
        Duration::from_secs(5),
    );

    // The tunnels are the window's Tunnels panel.
    let tunnels = bridge.list_tunnels().expect("the tunnels answer");
    assert!(tunnels.contains("\"op\":\"ls\""), "{tunnels}");

    // A download is the window's transfer queue, on the session's own tab.
    let downloaded = bridge
        .download_file("3", "/etc/hosts", "/tmp")
        .expect("the download is queued");
    assert!(downloaded.contains("\"queued\""), "{downloaded}");

    // An upload is the same queue, the other way round.
    let uploaded = bridge
        .upload_file("3", "/tmp/a.txt", "/tmp")
        .expect("the upload is queued");
    assert!(uploaded.contains("\"queued\""), "{uploaded}");

    // A command on a host is the window's own `Exec`.
    let ran = bridge
        .run_command("web-1", "uptime")
        .expect("the command runs");
    assert!(ran.contains("\"stdout\":\"ok\\n\""), "{ran}");

    // The **commands** are the mapping the four tools name, in order.
    let commands = seen.lock().expect("the commands").clone();
    let names: Vec<&str> = commands.iter().map(Command::name).collect();
    assert_eq!(
        names,
        vec!["Tunnel", "Transfer", "Transfer", "Exec"],
        "each of the four reaches the command it names: {names:?}"
    );
    match &commands[1] {
        Command::Transfer { op, args } => {
            assert_eq!(op, "get", "a download is a `get`");
            assert_eq!(
                args,
                &vec![
                    "@3".to_string(),
                    "/etc/hosts".to_string(),
                    "/tmp".to_string()
                ],
                "the queue runs on the session's own tab"
            );
        }
        other => panic!("download_file is a `get`: {other:?}"),
    }
    match &commands[2] {
        Command::Transfer { op, args } => {
            assert_eq!(op, "put", "an upload is a `put`");
            assert_eq!(
                args,
                &vec![
                    "@3".to_string(),
                    "/tmp/a.txt".to_string(),
                    "/tmp".to_string()
                ],
                "the file goes up and the directory comes last"
            );
        }
        other => panic!("upload_file is a `put`: {other:?}"),
    }
    match &commands[3] {
        Command::Exec { host, cmd } => {
            assert_eq!(host, "web-1");
            assert_eq!(cmd, "uptime");
        }
        other => panic!("run_command is the `Exec` command: {other:?}"),
    }
}

/// **The upload asks the person first** — and a refused panel answers a
/// refusal.
///
/// The question is the window's own panel, and it shows the **exact** text:
/// a file that leaves the machine is a thing a person decides.
#[test]
fn an_upload_asks_the_person_first() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&calls);
    let transport = Scripted {
        calls: recorded,
        answer: |command: &Command| match command {
            Command::Confirm {
                tool, text, host, ..
            } => {
                assert_eq!(tool, "upload_file");
                assert_eq!(text, "/tmp/a.txt → /tmp");
                assert_eq!(host, "web-1");
                ok(json!({ "allowed": false }))
            }
            other => panic!("unexpected command `{}`", other.name()),
        },
    };
    let bridge = WindowBridge::new(transport, WAIT);
    let refused = bridge
        .confirm("upload_file", "/tmp/a.txt → /tmp", "web-1")
        .expect_err("the person refused");
    assert!(
        matches!(&refused, BridgeError::Refused { reason } if reason.contains("refused")),
        "the refusal is a sentence: {refused}"
    );
    let calls = calls.borrow();
    assert_eq!(
        calls.len(),
        1,
        "the panel was the only thing that happened: {calls:?}"
    );
}

/// **The command asks the person first** — the exact command, on the host.
#[test]
fn a_command_asks_the_person_first() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&calls);
    let transport = Scripted {
        calls: recorded,
        answer: |command: &Command| match command {
            Command::Confirm {
                tool, text, host, ..
            } => {
                assert_eq!(tool, "run_command");
                assert_eq!(text, "uptime");
                assert_eq!(host, "web-1");
                ok(json!({ "allowed": true }))
            }
            other => panic!("unexpected command `{}`", other.name()),
        },
    };
    let bridge = WindowBridge::new(transport, WAIT);
    bridge
        .confirm("run_command", "uptime", "web-1")
        .expect("the person allowed it");
    let calls = calls.borrow();
    let names: Vec<&str> = calls.iter().map(Command::name).collect();
    assert_eq!(names, vec!["Confirm"], "the panel was asked: {names:?}");
}

/// The window bridge reports a host's **bookmark folder** (its group), found
/// by name or by alias, so a folder entry of `ai.mcp.host_permission` can match
/// — and the whole path reaches the server's gate.
#[test]
fn the_bridge_reports_the_bookmark_folder_of_a_host() {
    let dir = tempfile::tempdir().expect("a temporary bookmark directory");
    let settings = dir.path().join("settings.toml");
    let bookmarks = dir.path().join("bookmarks.toml");
    std::fs::write(&settings, "").expect("settings file");
    std::fs::write(
        &bookmarks,
        r#"[[bookmark]]
name = "web-one"
alias = "web-1"
group = "Prod/Web"
hostname = "192.0.2.10"
port = 22
user = "fixture"
auth = { mode = "key", remember = false }
legacy_algorithms = false
note = ""
tags = []
tunnels = []

[[bookmark]]
name = "loose"
hostname = "192.0.2.11"
port = 22
user = "fixture"
auth = { mode = "key", remember = false }
legacy_algorithms = false
note = ""
tags = []
tunnels = []
"#,
    )
    .expect("bookmark file");
    let bridge = WindowBridge::new(
        Scripted {
            calls: Rc::new(RefCell::new(Vec::new())),
            answer: |_| panic!("the folder is read from the bookmark file"),
        },
        WAIT,
    )
    .with_bookmark_paths(bookmarks, settings);
    use emuterra_ai::mcp::tools::Bridge;
    assert_eq!(bridge.host_folder("web-1").as_deref(), Some("Prod/Web"));
    assert_eq!(bridge.host_folder("web-one").as_deref(), Some("Prod/Web"));
    assert_eq!(bridge.host_folder("loose"), None);
    assert_eq!(bridge.host_folder("nobody"), None);

    // Through the server: the folder entry decides for the host, and the
    // command runs unasked under `auto-all` for that folder only.
    let gate = emuterra_ai::permission::PermissionSettings {
        permission: emuterra_ai::permission::Permission::Ask,
        deny: vec![],
        allow_hosts: vec![],
        host_permission: vec!["Prod=auto-all".to_string()],
        grants: Vec::new(),
    };
    assert_eq!(
        gate.effective_permission(Some("web-1"), bridge.host_folder("web-1").as_deref()),
        emuterra_ai::permission::Permission::AutoAll
    );
    assert_eq!(
        gate.effective_permission(Some("loose"), bridge.host_folder("loose").as_deref()),
        emuterra_ai::permission::Permission::Ask
    );
}
