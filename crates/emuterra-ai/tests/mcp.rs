//! The **MCP server**, as tests.
//!
//! Every test drives the server over **in-memory** pipes: a `Cursor` in and a
//! `Vec` out. There is **no process**, **no socket** and **no window** in this
//! file, and no test reaches the network.
//!
//! The claims are here, and each one says what it proves:
//! `the_handshake_names_the_protocol_version`, `the_tool_list_holds_seventeen_names`,
//! `the_resource_list_holds_three_names`, `send_input_without_permission_is_a_refusal`,
//! `a_read_only_tool_answers_under_auto_safe`, `the_stdio_transport_reads_one_frame_per_line`,
//! `the_socket_lives_only_in_the_listener` and
//! `a_tool_of_a_later_phase_is_listed_and_refused_with_its_phase`.

use std::fs;
use std::io::Cursor;
use std::sync::Mutex;

use emuterra_ai::audit::AuditWriter;
use emuterra_ai::mcp::protocol::PROTOCOL_REVISION;
use emuterra_ai::mcp::tools::{
    ActivityEvent, ActivityOutcome, ActivityPhase, Bridge, BridgeError, Explainer, SessionHost,
};
use emuterra_ai::mcp::{start_decision, Clock, McpServer};
use emuterra_ai::permission::{
    AskAnswer, AskRequest, Asker, PermissionSettings, Tool, TOOL_CLASSES,
};
use emuterra_session::settings::Settings;
use serde_json::{json, Value};

// ---------------------------------------------------------------------------
// The fixtures
// ---------------------------------------------------------------------------

/// The settings of a person who wrote nothing — the schema's own defaults.
fn default_settings() -> Settings {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    fs::write(&path, "").expect("an empty settings file");
    Settings::load(&path).expect("the empty file is a settings file")
}

/// The settings of a person who wrote the three keys of the gate.
fn settings_with(permission: &str, deny: &[&str], allow_hosts: &[&str]) -> Settings {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    let deny = deny
        .iter()
        .map(|name| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let hosts = allow_hosts
        .iter()
        .map(|name| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let text = format!(
        "ai.permission = \"{permission}\"\nai.mcp.deny = [{deny}]\nai.mcp.allow_hosts = [{hosts}]\n"
    );
    fs::write(&path, text).expect("the settings file");
    Settings::load(&path).expect("the file is a settings file")
}

/// A **program** that answers with fixed words and records what it was asked.
///
/// The recording is the instrument: a claim that the gate is in front of a
/// call is only true when the program **did not** see the call.
struct FakeBridge {
    calls: Mutex<Vec<String>>,
    /// The activity events the server reported.
    events: Mutex<Vec<ActivityEvent>>,
    /// Whether this bridge asks a person itself (the window's bridge does).
    confirms: bool,
    /// Whether the person **allows** what this bridge is asked to confirm.
    allows: bool,
    /// The sessions whose host the program knows: `Some(host)` is a remote
    /// host and `Some("")` is a local session; a session not listed is one
    /// whose host cannot be resolved.
    session_hosts: Mutex<Vec<(String, String)>>,
    /// The bookmark folder of a host.
    folders: Mutex<Vec<(String, String)>>,
}

impl FakeBridge {
    fn new() -> FakeBridge {
        FakeBridge {
            calls: Mutex::new(Vec::new()),
            events: Mutex::new(Vec::new()),
            confirms: false,
            allows: true,
            session_hosts: Mutex::new(Vec::new()),
            folders: Mutex::new(Vec::new()),
        }
    }

    /// The **window's** shape: the handler shows the exact-text panel itself.
    fn confirming() -> FakeBridge {
        FakeBridge {
            calls: Mutex::new(Vec::new()),
            events: Mutex::new(Vec::new()),
            confirms: true,
            allows: true,
            session_hosts: Mutex::new(Vec::new()),
            folders: Mutex::new(Vec::new()),
        }
    }

    /// The window's shape with a person who says **no**.
    fn refusing() -> FakeBridge {
        FakeBridge {
            calls: Mutex::new(Vec::new()),
            events: Mutex::new(Vec::new()),
            confirms: true,
            allows: false,
            session_hosts: Mutex::new(Vec::new()),
            folders: Mutex::new(Vec::new()),
        }
    }

    /// The program knows `host` lives in the bookmark folder `folder`.
    fn with_folder(self, host: &str, folder: &str) -> FakeBridge {
        self.folders
            .lock()
            .expect("the lock")
            .push((host.to_string(), folder.to_string()));
        self
    }

    /// The program knows this session runs on `host`.
    fn with_session_host(self, session: &str, host: &str) -> FakeBridge {
        self.session_hosts
            .lock()
            .expect("the lock")
            .push((session.to_string(), host.to_string()));
        self
    }

    /// The program knows this session is **local** (no remote host).
    fn with_local_session(self, session: &str) -> FakeBridge {
        self.session_hosts
            .lock()
            .expect("the lock")
            .push((session.to_string(), String::new()));
        self
    }

    fn session_host_of(&self, session: &str) -> SessionHost {
        match self
            .session_hosts
            .lock()
            .expect("the lock")
            .iter()
            .find(|(id, _)| id == session)
            .map(|(_, host)| host.clone())
        {
            Some(host) if host.is_empty() => SessionHost::Local,
            Some(host) => SessionHost::Remote(host),
            None => SessionHost::Unknown,
        }
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().expect("the lock").clone()
    }

    fn events(&self) -> Vec<ActivityEvent> {
        self.events.lock().expect("the lock").clone()
    }
}

impl Bridge for FakeBridge {
    fn activity(&self, event: &ActivityEvent) {
        self.events.lock().expect("the lock").push(event.clone());
    }

    fn confirms_before_acting(&self) -> bool {
        self.confirms
    }

    /// The window of these tests has every host open except `db-1`: they are
    /// about the levels. A host that is not open is `agent_permissions.rs`.
    fn host_is_open(&self, host: &str) -> bool {
        host != "db-1"
    }

    fn host_folder(&self, host: &str) -> Option<String> {
        self.folders
            .lock()
            .expect("the lock")
            .iter()
            .find(|(h, _)| h == host)
            .map(|(_, f)| f.clone())
    }

    fn session_host(&self, session: &str) -> SessionHost {
        self.session_host_of(session)
    }

    fn list_sessions(&self) -> Result<String, BridgeError> {
        self.calls
            .lock()
            .expect("the lock")
            .push("list_sessions".to_string());
        Ok("[{\"id\":\"session-1\",\"host\":\"web-1\"}]".to_string())
    }

    fn list_hosts(&self) -> Result<String, BridgeError> {
        self.calls
            .lock()
            .expect("the lock")
            .push("list_hosts".to_string());
        Ok("[{\"alias\":\"web-1\"},{\"alias\":\"db-1\"}]".to_string())
    }

    fn read_output(&self, session: &str, lines: i64) -> Result<String, BridgeError> {
        self.calls
            .lock()
            .expect("the lock")
            .push(format!("read_output {session} {lines}"));
        Ok(format!("the last {lines} lines of {session}"))
    }

    fn search_output(&self, session: &str, query: &str) -> Result<String, BridgeError> {
        self.calls
            .lock()
            .expect("the lock")
            .push(format!("search_output {session} {query}"));
        Ok(format!("the lines of {session} that say {query}"))
    }

    fn wait_output(
        &self,
        session: &str,
        pattern: Option<&str>,
        quiet_ms: Option<u64>,
        timeout_ms: Option<u64>,
    ) -> Result<String, BridgeError> {
        self.calls.lock().expect("the lock").push(format!(
            "wait_output {session} {pattern:?} {quiet_ms:?} {timeout_ms:?}"
        ));
        Ok(format!("new output of {session}"))
    }

    fn list_files(&self, session: &str, path: &str) -> Result<String, BridgeError> {
        self.calls
            .lock()
            .expect("the lock")
            .push(format!("list_files {session} {path}"));
        Ok(format!("the files of {session} at {path}"))
    }

    fn run_in_session(
        &self,
        session: &str,
        command: &str,
        timeout_ms: Option<u64>,
    ) -> Result<String, BridgeError> {
        self.calls
            .lock()
            .expect("the lock")
            .push(format!("run_in_session {session} {command} {timeout_ms:?}"));
        Ok(format!("the result of {command} in {session}"))
    }

    fn open_session(&self, host: &str) -> Result<String, BridgeError> {
        self.calls
            .lock()
            .expect("the lock")
            .push(format!("open_session {host}"));
        Ok(format!("the session on {host} is open"))
    }

    fn close_session(&self, session: &str) -> Result<String, BridgeError> {
        self.calls
            .lock()
            .expect("the lock")
            .push(format!("close_session {session}"));
        Ok(format!("the session {session} is closed"))
    }

    fn send_input(&self, session: &str, text: &str) -> Result<String, BridgeError> {
        self.calls
            .lock()
            .expect("the lock")
            .push(format!("send_input {session} {text}"));
        Ok(format!("the text is in {session}"))
    }

    fn list_tunnels(&self) -> Result<String, BridgeError> {
        self.calls
            .lock()
            .expect("the lock")
            .push("list_tunnels".to_string());
        Ok("[{\"name\":\"tunnel-1\"}]".to_string())
    }

    fn download_file(
        &self,
        session: &str,
        remote_path: &str,
        local_path: &str,
    ) -> Result<String, BridgeError> {
        self.calls.lock().expect("the lock").push(format!(
            "download_file {session} {remote_path} {local_path}"
        ));
        Ok(format!("{remote_path} is in {local_path}"))
    }

    fn upload_file(
        &self,
        session: &str,
        local_path: &str,
        remote_path: &str,
    ) -> Result<String, BridgeError> {
        self.calls
            .lock()
            .expect("the lock")
            .push(format!("upload_file {session} {local_path} {remote_path}"));
        Ok(format!("{local_path} is on {remote_path}"))
    }

    fn run_command(&self, host: &str, command: &str) -> Result<String, BridgeError> {
        self.calls
            .lock()
            .expect("the lock")
            .push(format!("run_command {host} {command}"));
        Ok(format!("{command} on {host}"))
    }

    fn confirm_with_reason(
        &self,
        tool: &str,
        text: &str,
        host: &str,
        reason: &str,
    ) -> Result<(), BridgeError> {
        if !reason.is_empty() {
            self.calls
                .lock()
                .expect("the lock")
                .push(format!("reason {reason}"));
        }
        self.confirm(tool, text, host)
    }

    fn confirm(&self, tool: &str, text: &str, host: &str) -> Result<(), BridgeError> {
        self.calls
            .lock()
            .expect("the lock")
            .push(format!("confirm {tool} {text} {host}"));
        if self.allows {
            Ok(())
        } else {
            Err(BridgeError::Refused {
                reason: "the person refused to allow it".to_string(),
            })
        }
    }
}

/// A **model** that answers with fixed words.
struct FakeExplainer;

impl Explainer for FakeExplainer {
    fn explain(&self, text: &str) -> Result<String, BridgeError> {
        Ok(format!("the explanation of {text}"))
    }
}

/// An **asker** that answers with a fixed answer and counts the questions.
struct RecordingAsker {
    answer: AskAnswer,
    asked: Mutex<Vec<String>>,
    requests: Mutex<Vec<AskRequest>>,
}

impl RecordingAsker {
    fn new(answer: AskAnswer) -> RecordingAsker {
        RecordingAsker {
            answer,
            asked: Mutex::new(Vec::new()),
            requests: Mutex::new(Vec::new()),
        }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().expect("the lock").clone()
    }

    fn requests(&self) -> Vec<AskRequest> {
        self.requests.lock().expect("the lock").clone()
    }
}

impl Asker for RecordingAsker {
    fn ask(&self, request: &AskRequest) -> AskAnswer {
        self.asked
            .lock()
            .expect("the lock")
            .push(request.tool.name().to_string());
        self.requests
            .lock()
            .expect("the lock")
            .push(request.clone());
        self.answer
    }
}

/// A **clock** that says the same time every time.
struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> String {
        "2026-10-22T09:00:00Z".to_string()
    }
}

/// The **gate** of a level, with no deny list and no host list.
fn gate(level: &str) -> PermissionSettings {
    PermissionSettings::from_settings(&settings_with(level, &[], &[]))
}

/// The **server** over a gate and a program.
fn server<'a>(level: &str, bridge: &'a (dyn Bridge + Sync)) -> McpServer<'a> {
    McpServer::new(gate(level), bridge)
}

/// **Asks** the server one method and returns the answer, parsed.
fn ask(server: &McpServer<'_>, method: &str, params: Value) -> Value {
    let frame = json!({
        "jsonrpc": "2.0",
        "id": 7,
        "method": method,
        "params": params,
    })
    .to_string();
    let answer = server
        .handle(&frame)
        .expect("a request with an id is answered");
    serde_json::from_str(&answer).expect("the answer is JSON")
}

/// **Calls** a tool and returns the answer, parsed.
fn call_tool(server: &McpServer<'_>, name: &str, arguments: Value) -> Value {
    ask(
        server,
        "tools/call",
        json!({ "name": name, "arguments": arguments }),
    )
}

/// The **text** of a tool's answer.
fn text_of(answer: &Value) -> String {
    answer["result"]["content"][0]["text"]
        .as_str()
        .expect("the answer carries text")
        .to_string()
}

/// Whether the answer is an **error** of the tool.
fn is_error(answer: &Value) -> bool {
    answer["result"]["isError"].as_bool().unwrap_or(false)
}

// ---------------------------------------------------------------------------
// The handshake
// ---------------------------------------------------------------------------

/// The handshake **names the protocol revision** this build advertises.
#[test]
fn the_handshake_names_the_protocol_version() {
    let bridge = FakeBridge::new();
    let server = server("ask", &bridge);

    let answer = ask(&server, "initialize", json!({}));
    assert_eq!(
        answer["result"]["protocolVersion"].as_str(),
        Some(PROTOCOL_REVISION),
        "the handshake names the revision the specification names"
    );
    assert_eq!(
        PROTOCOL_REVISION, "2025-06-18",
        "the revision is the one the specification's versioning page names"
    );
    assert_eq!(
        answer["result"]["serverInfo"]["name"].as_str(),
        Some("emuterra"),
        "the server names itself"
    );
    assert!(
        answer["result"]["serverInfo"]["version"].is_string(),
        "the server names its own version"
    );
}

/// The server answers a **ping** and **nothing else** it does not know.
#[test]
fn an_unknown_method_is_an_error() {
    let bridge = FakeBridge::new();
    let server = server("ask", &bridge);

    let answer = ask(&server, "there_is_no_such_method", json!({}));
    assert_eq!(
        answer["error"]["code"].as_i64(),
        Some(-32601),
        "an unknown method is the JSON-RPC's method-not-found"
    );
    assert_eq!(answer["id"].as_i64(), Some(7), "the id comes back");
}

// ---------------------------------------------------------------------------
// The registry
// ---------------------------------------------------------------------------

/// The tool list holds **seventeen** names.
#[test]
fn the_tool_list_holds_seventeen_names() {
    let bridge = FakeBridge::new();
    let server = server("ask", &bridge);

    let answer = ask(&server, "tools/list", json!({}));
    let tools = answer["result"]["tools"]
        .as_array()
        .expect("a list of tools");
    assert_eq!(tools.len(), 17, "there are seventeen tools: {tools:?}");

    let names: Vec<&str> = tools
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    let expected: Vec<&str> = TOOL_CLASSES.iter().map(|(tool, _)| tool.name()).collect();
    assert_eq!(
        names, expected,
        "the registry and the permission model's own table name the same tools"
    );

    for tool in tools {
        assert!(
            tool["description"]
                .as_str()
                .is_some_and(|text| !text.is_empty()),
            "every tool has a description: {tool}"
        );
        assert_eq!(
            tool["inputSchema"]["type"].as_str(),
            Some("object"),
            "every tool carries an input schema: {tool}"
        );
    }
}

/// The schema of `wait_output`: the session is required and the three waits
/// are optional integers. It is a `Read` tool and does not confirm itself.
#[test]
fn the_wait_output_schema_accepts_the_optional_arguments() {
    let spec = emuterra_ai::mcp::tools::spec_by_name("wait_output").expect("wait_output is listed");
    assert_eq!(spec.class(), emuterra_ai::permission::ToolClass::Read);
    assert!(
        !spec.confirms_itself,
        "wait_output reads and never confirms"
    );
    let schema = spec.schema_value();
    let required: Vec<&str> = schema["required"]
        .as_array()
        .expect("required is a list")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(required, vec!["session"], "only the session is required");
    for (key, kind) in [
        ("pattern", "string"),
        ("quiet_ms", "integer"),
        ("timeout_ms", "integer"),
    ] {
        assert_eq!(
            schema["properties"][key]["type"].as_str(),
            Some(kind),
            "{key} is in the schema"
        );
    }
    assert_eq!(schema["additionalProperties"].as_bool(), Some(false));
}

/// The `wait_output` handler reaches the bridge with the optional waits and
/// answers with the bridge's words; it is a read and asks nobody.
#[test]
fn the_fake_bridge_round_trips_wait_output() {
    let bridge = FakeBridge::new();
    let server1 = server("auto-safe", &bridge);
    let answer = call_tool(
        &server1,
        "wait_output",
        json!({
            "session": "3",
            "pattern": "READY",
            "quiet_ms": 250,
            "timeout_ms": 3000
        }),
    );
    assert!(!is_error(&answer), "the wait answers: {answer}");
    assert!(
        text_of(&answer).contains("new output of 3"),
        "the bridge's words: {answer}"
    );
    assert_eq!(
        bridge.calls(),
        vec!["wait_output 3 Some(\"READY\") Some(250) Some(3000)".to_string()],
        "the handler passes every argument to the bridge"
    );

    // The optional arguments may be omitted.
    let bridge = FakeBridge::new();
    let server2 = server("auto-safe", &bridge);
    let answer = call_tool(&server2, "wait_output", json!({"session": "3"}));
    assert!(!is_error(&answer), "the wait answers: {answer}");
    assert_eq!(
        bridge.calls(),
        vec!["wait_output 3 None None None".to_string()],
        "the absent waits reach the bridge as absent"
    );

    // The pattern may be absent but not empty.
    let bridge = FakeBridge::new();
    let server3 = server("auto-safe", &bridge);
    let answer = call_tool(
        &server3,
        "wait_output",
        json!({"session": "3", "pattern": "  "}),
    );
    assert_eq!(answer["error"]["code"].as_i64(), Some(-32602), "{answer}");
    assert!(bridge.calls().is_empty(), "the bridge was not asked");
}

/// The schema of `run_in_session`: session and command are required, the
/// timeout is optional, the class is `Execute` and it confirms itself.
#[test]
fn the_run_in_session_schema_requires_session_and_command() {
    let spec = emuterra_ai::mcp::tools::spec_by_name("run_in_session").expect("listed");
    assert_eq!(spec.class(), emuterra_ai::permission::ToolClass::Execute);
    assert!(
        spec.confirms_itself,
        "an Execute tool asks with the exact text"
    );
    let schema = spec.schema_value();
    let required: Vec<&str> = schema["required"]
        .as_array()
        .expect("required is a list")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(required, vec!["session", "command"]);
    assert_eq!(
        schema["properties"]["command"]["type"].as_str(),
        Some("string")
    );
    assert_eq!(
        schema["properties"]["timeout_ms"]["type"].as_str(),
        Some("integer")
    );
    assert_eq!(schema["additionalProperties"].as_bool(), Some(false));
}

/// `run_in_session` confirms its exact command through the bridge and then
/// runs it in the session; a refusal reaches nothing.
#[test]
fn the_fake_bridge_round_trips_run_in_session() {
    let bridge = FakeBridge::confirming();
    let run_server = server("auto", &bridge);
    let answer = call_tool(
        &run_server,
        "run_in_session",
        json!({"session": "session-1", "command": "ls -la", "timeout_ms": 5000}),
    );
    assert!(!is_error(&answer), "the call answers: {answer}");
    assert!(
        text_of(&answer).contains("the result of ls -la"),
        "{answer}"
    );
    assert_eq!(
        bridge.calls(),
        vec![
            "confirm run_in_session ls -la session-1".to_string(),
            "run_in_session session-1 ls -la Some(5000)".to_string(),
        ],
        "the exact command is confirmed before the session runs it"
    );

    let refusing = FakeBridge::refusing();
    let refuse_server = server("auto", &refusing);
    let answer = call_tool(
        &refuse_server,
        "run_in_session",
        json!({"session": "session-1", "command": "rm -rf /"}),
    );
    assert!(is_error(&answer), "the refusal is a tool error: {answer}");
    assert_eq!(
        refusing.calls(),
        vec!["confirm run_in_session rm -rf / session-1".to_string()],
        "a refused command never reaches the session"
    );
}

/// `run_in_session` refuses a command that is not **one line** — any C0 or C1
/// control, including `\r`, `\n` and ESC, is refused before the panel is shown
/// and before the bridge's `confirm` is called (SEC-B-2).
#[test]
fn run_in_session_refuses_a_command_with_a_control_character() {
    for (kind, bad) in [
        ("carriage return", "echo ok\rrm -rf /tmp/x"),
        ("newline", "echo ok\nrm -rf /tmp/x"),
        ("escape", "echo ok\u{1b}[2K"),
        ("c1 control", "echo ok\u{9b}31m"),
    ] {
        let bridge = FakeBridge::confirming();
        let run_server = server("auto", &bridge);
        let answer = call_tool(
            &run_server,
            "run_in_session",
            json!({ "session": "3", "command": bad }),
        );
        assert!(
            answer["error"].is_object(),
            "{kind}: the command is refused as an invalid argument: {answer}"
        );
        let message = answer["error"]["message"].as_str().unwrap_or_default();
        assert!(
            message.contains("one line"),
            "{kind}: the error says the command must be one line: {message}"
        );
        assert!(
            bridge.calls().is_empty(),
            "{kind}: the confirmation panel was never shown and the session never ran it: {:?}",
            bridge.calls()
        );
    }
}

/// The server reports each tool call's **activity**: a start, a finish and the
/// outcome the audit gets; an Execute tool's exact text travels with it.
#[test]
fn the_server_reports_call_start_and_finish_to_the_bridge() {
    // A read: allowed under auto-safe, no text.
    let bridge = FakeBridge::new();
    let read_server = server("auto-safe", &bridge);
    let answer = call_tool(
        &read_server,
        "read_output",
        json!({"session": "3", "lines": 5}),
    );
    assert!(!is_error(&answer), "{answer}");
    let events = bridge.events();
    assert_eq!(events.len(), 2, "a start and a finish: {events:?}");
    assert_eq!(events[0].tool, "read_output");
    assert_eq!(events[0].session.as_deref(), Some("3"));
    assert_eq!(events[0].phase, ActivityPhase::Started);
    assert_eq!(events[0].outcome, None);
    assert_eq!(events[0].text, None, "a read carries no executed text");
    assert_eq!(events[1].phase, ActivityPhase::Finished);
    assert_eq!(events[1].outcome, Some(ActivityOutcome::Allowed));

    // An Execute tool: its exact command travels with both events.
    let bridge = FakeBridge::confirming();
    let run_server = server("auto", &bridge);
    let answer = call_tool(
        &run_server,
        "run_in_session",
        json!({"session": "3", "command": "ls -la"}),
    );
    assert!(!is_error(&answer), "{answer}");
    let events = bridge.events();
    assert_eq!(events.len(), 2, "{events:?}");
    assert!(events.iter().all(|event| event.tool == "run_in_session"));
    assert!(events
        .iter()
        .all(|event| event.text.as_deref() == Some("ls -la")));
    assert_eq!(events[1].outcome, Some(ActivityOutcome::Allowed));

    // A refusal by the gate: only the finish, with `refused`.
    let bridge = FakeBridge::new();
    let denied_server = server("auto-safe", &bridge);
    let answer = call_tool(
        &denied_server,
        "send_input",
        json!({"session": "3", "text": "rm -rf /"}),
    );
    assert!(is_error(&answer), "{answer}");
    let events = bridge.events();
    assert_eq!(events.len(), 1, "no start for a refused call: {events:?}");
    assert_eq!(events[0].phase, ActivityPhase::Finished);
    assert_eq!(events[0].outcome, Some(ActivityOutcome::Refused));
    assert_eq!(events[0].text.as_deref(), Some("rm -rf /"));
}

/// A tool this build does not know is **not** a tool that is allowed.
#[test]
fn a_tool_that_is_not_there_is_an_error() {
    let bridge = FakeBridge::new();
    let server = server("ask", &bridge);

    let answer = call_tool(&server, "rm_rf_everything", json!({}));
    assert_eq!(
        answer["error"]["code"].as_i64(),
        Some(-32602),
        "the call names a tool that is not there"
    );
    assert!(
        answer["error"]["message"]
            .as_str()
            .is_some_and(|text| text.contains("rm_rf_everything")),
        "the message names the tool: {}",
        answer["error"]["message"]
    );
    assert!(
        bridge.calls().is_empty(),
        "the program was never asked: {:?}",
        bridge.calls()
    );
}

/// The resource list holds **three** names.
#[test]
fn the_resource_list_holds_three_names() {
    let bridge = FakeBridge::new();
    let server = server("ask", &bridge);

    let answer = ask(&server, "resources/list", json!({}));
    let resources = answer["result"]["resources"]
        .as_array()
        .expect("a list of resources");
    assert_eq!(
        resources.len(),
        3,
        "there are three resources: {resources:?}"
    );

    let uris: Vec<&str> = resources
        .iter()
        .filter_map(|resource| resource["uri"].as_str())
        .collect();
    assert_eq!(
        uris,
        vec![
            "emuterra://sessions",
            "emuterra://hosts",
            "emuterra://tunnels"
        ],
        "the three URIs are fixed"
    );
}

// ---------------------------------------------------------------------------
// The question names the resolved host and never cuts the request (SEC-B-3)
// ---------------------------------------------------------------------------

/// A generic `Ask` for a session tool names the **resolved host** of the
/// session in `AskRequest.host`, for every session-addressed tool.
#[test]
fn a_session_tool_question_names_the_session_host() {
    for tool in SESSION_TOOLS {
        let bridge = FakeBridge::new().with_session_host("3", "db-1");
        let asker = RecordingAsker::new(AskAnswer::Allow);
        let server = server("ask", &bridge).with_asker(&asker);
        let answer = call_session_tool(&server, tool, "3");
        assert!(
            !is_error(&answer),
            "{tool}: the allowed call answers: {answer}"
        );
        let requests = asker.requests();
        assert_eq!(
            requests.len(),
            1,
            "{tool}: one question was put: {requests:?}"
        );
        assert_eq!(
            requests[0].host.as_deref(),
            Some("db-1"),
            "{tool}: the question names the program's host, not the local machine: {:?}",
            requests[0]
        );
        assert!(
            requests[0].summary.contains("\"session\":\"3\"")
                && !requests[0].summary.contains("db-1"),
            "{tool}: the summary is the tool's own arguments: {}",
            requests[0].summary
        );
    }
}

/// A session whose host the program cannot resolve is named by its **session
/// id** in the question, never "the local machine".
#[test]
fn an_unknown_host_is_not_called_the_local_machine() {
    let bridge = FakeBridge::new();
    let asker = RecordingAsker::new(AskAnswer::Allow);
    let server = server("ask", &bridge).with_asker(&asker);
    let answer = call_tool(
        &server,
        "read_output",
        json!({ "session": "3", "lines": 5 }),
    );
    assert!(!is_error(&answer), "the allowed call answers: {answer}");
    let requests = asker.requests();
    assert_eq!(requests.len(), 1, "one question was put");
    assert_eq!(
        requests[0].host.as_deref(),
        Some("3"),
        "an unknown host is the session id, never the empty host that means the local machine: {:?}",
        requests[0]
    );
}

/// A request too long to be shown whole is **refused before asking**, never
/// silently cut; a request that fits is shown whole.
#[test]
fn an_over_long_request_is_refused_and_not_cut() {
    let bridge = FakeBridge::new().with_session_host("3", "db-1");
    let asker = RecordingAsker::new(AskAnswer::Allow);
    let refusing_server = server("ask", &bridge).with_asker(&asker);
    let long_query = "q".repeat(400);
    let answer = call_tool(
        &refusing_server,
        "search_output",
        json!({ "session": "3", "query": long_query }),
    );
    assert!(
        is_error(&answer),
        "the over-long request is refused: {answer}"
    );
    assert_eq!(
        text_of(&answer),
        "the request is too long to be shown for approval",
        "the refusal is the i18n sentence"
    );
    assert!(
        asker.requests().is_empty(),
        "the person was never asked: {:?}",
        asker.requests()
    );
    assert!(
        bridge.calls().is_empty(),
        "the program was never asked: {:?}",
        bridge.calls()
    );

    // Just under the limit: the whole request is shown, with its tail.
    let bridge = FakeBridge::new().with_session_host("3", "db-1");
    let asker = RecordingAsker::new(AskAnswer::Allow);
    let fitting_server = server("ask", &bridge).with_asker(&asker);
    let fits = "z".repeat(200);
    let answer = call_tool(
        &fitting_server,
        "search_output",
        json!({ "session": "3", "query": fits }),
    );
    assert!(!is_error(&answer), "the fitting request answers: {answer}");
    let requests = asker.requests();
    assert_eq!(requests.len(), 1, "the person is asked");
    assert!(
        requests[0].summary.contains(&fits) && !requests[0].summary.contains('…'),
        "the whole request is shown and its tail is present: {}",
        requests[0].summary
    );
}

// ---------------------------------------------------------------------------
// The gate
// ---------------------------------------------------------------------------

/// `send_input` **without permission is a refusal**.
///
/// The tool is `Execute`, so it asks under **every** level, and with **no
/// window** there is nobody to ask — so the answer is a refusal and the
/// program **never saw the call**.
#[test]
fn send_input_without_permission_is_a_refusal() {
    let bridge = FakeBridge::new();
    let server = server("ask", &bridge);

    let answer = call_tool(
        &server,
        "send_input",
        json!({ "session": "session-1", "text": "rm -rf /" }),
    );

    assert!(is_error(&answer), "the call is refused: {answer}");
    let text = text_of(&answer);
    assert!(text.contains("refused"), "the refusal says so: {text}");
    assert!(
        bridge.calls().is_empty(),
        "the text never reached the program: {:?}",
        bridge.calls()
    );
}

/// **A bridge that asks itself is asked once** — the window's confirmation.
///
/// The gate still sees `Ask`, but the exact-text panel is the handler's own
/// (`WindowBridge::send_input`), so the server does **not** put a second,
/// generic question in front of it. The proof is the call the fake recorded:
/// one `send_input`, no separate question.
#[test]
fn a_bridge_that_confirms_is_not_asked_twice() {
    let bridge = FakeBridge::confirming();
    let server = server("ask", &bridge);

    let answer = call_tool(
        &server,
        "send_input",
        json!({ "session": "session-1", "text": "ls -la" }),
    );
    assert!(
        !is_error(&answer),
        "the call is allowed after the click: {answer}"
    );
    assert_eq!(
        bridge.calls(),
        vec!["send_input session-1 ls -la".to_string()],
        "the handler asked, and the gate did not add a second question"
    );
}

/// A **read-only** tool answers under `auto-safe` — the level that allows
/// the read-only set.
#[test]
fn a_read_only_tool_answers_under_auto_safe() {
    let bridge = FakeBridge::new();
    let server = server("auto-safe", &bridge);

    let answer = call_tool(
        &server,
        "read_output",
        json!({ "session": "session-1", "lines": 20 }),
    );

    assert!(!is_error(&answer), "the call answers: {answer}");
    assert_eq!(
        text_of(&answer),
        "the last 20 lines of session-1",
        "the answer is the program's own"
    );
    assert_eq!(
        bridge.calls(),
        vec!["read_output session-1 20".to_string()],
        "the program was asked once"
    );
}

/// A tool in `ai.mcp.deny` is **refused by name** — and not asked about.
#[test]
fn a_denied_tool_is_refused_by_name() {
    let bridge = FakeBridge::new();
    let settings = PermissionSettings::from_settings(&settings_with("auto", &["list_hosts"], &[]));
    let server = McpServer::new(settings, &bridge);

    let answer = call_tool(&server, "list_hosts", json!({}));
    assert!(is_error(&answer), "the call is refused: {answer}");
    let text = text_of(&answer);
    assert!(
        text.contains("list_hosts") && text.contains("ai.mcp.deny"),
        "the refusal names the tool and the key: {text}"
    );
    assert!(
        bridge.calls().is_empty(),
        "the program was never asked: {:?}",
        bridge.calls()
    );
}

/// A host outside `ai.mcp.allow_hosts` is **refused**.
#[test]
fn a_host_outside_the_allow_list_is_refused() {
    let bridge = FakeBridge::new();
    let settings = PermissionSettings::from_settings(&settings_with("auto", &[], &["web-1"]));
    let server = McpServer::new(settings, &bridge);

    let answer = call_tool(&server, "open_session", json!({ "host": "db-1" }));
    assert!(is_error(&answer), "the call is refused: {answer}");
    let text = text_of(&answer);
    assert!(
        text.contains("db-1") && text.contains("ai.mcp.allow_hosts"),
        "the refusal names the host and the key: {text}"
    );
    assert!(
        bridge.calls().is_empty(),
        "the program was never asked: {:?}",
        bridge.calls()
    );
}

/// The person who says **yes** lets the call through — and the audit says
/// "allowed after approval".
#[test]
fn the_person_who_says_yes_lets_the_call_through() {
    let bridge = FakeBridge::new();
    let asker = RecordingAsker::new(AskAnswer::Allow);
    let server = server("ask", &bridge).with_asker(&asker);

    let answer = call_tool(
        &server,
        "send_input",
        json!({ "session": "session-1", "text": "ls -la" }),
    );

    assert!(!is_error(&answer), "the call answers: {answer}");
    assert_eq!(asker.asked(), vec!["send_input".to_string()], "it asked");
    assert_eq!(
        bridge.calls(),
        vec!["send_input session-1 ls -la".to_string()],
        "the program was asked once"
    );
}

/// The person who says **no** refuses the call — and the program never sees
/// it.
#[test]
fn the_person_who_says_no_refuses_the_call() {
    let bridge = FakeBridge::new();
    let asker = RecordingAsker::new(AskAnswer::Refuse);
    let server = server("ask", &bridge).with_asker(&asker);

    let answer = call_tool(
        &server,
        "send_input",
        json!({ "session": "session-1", "text": "ls -la" }),
    );

    assert!(is_error(&answer), "the call is refused: {answer}");
    assert!(
        text_of(&answer).contains("refused"),
        "the refusal says so: {}",
        text_of(&answer)
    );
    assert!(
        bridge.calls().is_empty(),
        "the program was never asked: {:?}",
        bridge.calls()
    );
}

/// `execute` asks under **every** level.
#[test]
fn execute_asks_under_every_level() {
    for level in ["ask", "auto-safe", "auto"] {
        let bridge = FakeBridge::new();
        let asker = RecordingAsker::new(AskAnswer::Refuse);
        let server = server(level, &bridge).with_asker(&asker);

        let answer = call_tool(
            &server,
            "send_input",
            json!({ "session": "session-1", "text": "ls" }),
        );

        assert!(
            is_error(&answer),
            "the level {level} refuses what the person refused: {answer}"
        );
        assert_eq!(
            asker.asked(),
            vec!["send_input".to_string()],
            "the level {level} asked"
        );
    }
}

/// The gate is **in front of every call**.
///
/// The mutation is the line that takes the gate out of the call; the test
/// that goes red is `send_input_without_permission_is_a_refusal`.
#[test]
fn the_gate_is_in_front_of_every_call() {
    // The permission model's own function is the gate — there is **one** of
    // them, and the server calls it.
    let bridge = FakeBridge::new();
    let server = server("ask", &bridge);
    assert_eq!(
        server.gate().permission,
        emuterra_ai::permission::Permission::Ask,
        "the gate is the schema's level"
    );

    // Every tool of the registry is decided by the gate — the seventeen are
    // the ones of `TOOL_CLASSES`, and the gate knows each of them.
    for (tool, _) in TOOL_CLASSES {
        let decision = server.gate().decide(*tool, None);
        assert!(
            matches!(
                decision,
                emuterra_ai::PermissionDecision::Allow
                    | emuterra_ai::PermissionDecision::Ask
                    | emuterra_ai::PermissionDecision::Refuse { .. }
            ),
            "the gate answers for {tool:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The four tools the window answers
// ---------------------------------------------------------------------------

/// The four tools the window answers are **listed** and **work**.
#[test]
fn the_four_window_tools_are_listed_and_work() {
    let bridge = FakeBridge::confirming();
    let server = server("auto", &bridge);

    let answer = ask(&server, "tools/list", json!({}));
    let listed: Vec<&str> = answer["result"]["tools"]
        .as_array()
        .expect("a list of tools")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();

    for name in [
        "run_command",
        "download_file",
        "upload_file",
        "list_tunnels",
    ] {
        assert!(
            listed.contains(&name),
            "the tool {name} is listed and not silently missing"
        );
    }

    // Each of them **reaches the program** and answers with its words.
    let answer = call_tool(&server, "list_tunnels", json!({}));
    assert!(!is_error(&answer), "the tunnels are listed: {answer}");
    assert!(text_of(&answer).contains("tunnel-1"), "{answer}");

    let answer = call_tool(
        &server,
        "download_file",
        json!({ "session": "3", "remote_path": "/etc/hosts", "local_path": "/tmp" }),
    );
    assert!(!is_error(&answer), "the file is downloaded: {answer}");

    let answer = call_tool(
        &server,
        "upload_file",
        json!({ "session": "3", "local_path": "/tmp/a.txt", "remote_path": "/tmp" }),
    );
    assert!(!is_error(&answer), "the file is uploaded: {answer}");

    let answer = call_tool(
        &server,
        "run_command",
        json!({ "host": "web-1", "command": "uptime" }),
    );
    assert!(!is_error(&answer), "the command runs: {answer}");

    let calls = bridge.calls();
    for expected in [
        "list_tunnels",
        "download_file 3 /etc/hosts /tmp",
        "upload_file 3 /tmp/a.txt /tmp",
        "run_command web-1 uptime",
    ] {
        assert!(
            calls.iter().any(|call| call == expected),
            "the program was asked: {expected} — {calls:?}"
        );
    }

    // No description calls a working tool unavailable.
    let answer = ask(&server, "tools/list", json!({}));
    let text = serde_json::to_string(&answer["result"]).expect("the payload is JSON");
    assert!(
        !text.contains("not built"),
        "nothing says `not built` any more: {text}"
    );
    let answer = call_tool(
        &server,
        "run_command",
        json!({ "host": "web-1", "command": "uptime" }),
    );
    assert!(
        !text_of(&answer).contains("not built"),
        "no answer says `not built` any more: {answer}"
    );
}

/// A tool that acts on the machine is **asked about first** — and a refusal
/// stops it: the program never sees the call.
#[test]
fn a_tool_that_acts_on_the_machine_is_asked_about_first() {
    let bridge = FakeBridge::refusing();
    let first = server("auto", &bridge);

    // `auto` lets a `Change` tool through — and the upload still asks.
    let answer = call_tool(
        &first,
        "upload_file",
        json!({ "session": "3", "local_path": "/tmp/a.txt", "remote_path": "/tmp" }),
    );
    assert!(is_error(&answer), "the upload is refused: {answer}");
    assert!(
        !bridge
            .calls()
            .iter()
            .any(|call| call.starts_with("upload_file")),
        "the file never left the machine: {:?}",
        bridge.calls()
    );
    assert!(
        bridge
            .calls()
            .iter()
            .any(|call| call == "confirm upload_file /tmp/a.txt → /tmp 3"),
        "the question showed the exact paths: {:?}",
        bridge.calls()
    );

    // The same for a command on a host.
    let bridge = FakeBridge::refusing();
    let second = server("auto", &bridge);
    let answer = call_tool(
        &second,
        "run_command",
        json!({ "host": "web-1", "command": "uptime" }),
    );
    assert!(is_error(&answer), "the command is refused: {answer}");
    assert!(
        !bridge
            .calls()
            .iter()
            .any(|call| call.starts_with("run_command")),
        "the command never ran: {:?}",
        bridge.calls()
    );
    assert!(
        bridge
            .calls()
            .iter()
            .any(|call| call == "confirm run_command uptime web-1"),
        "the question showed the exact command: {:?}",
        bridge.calls()
    );
}

// ---------------------------------------------------------------------------
// The transport
// ---------------------------------------------------------------------------

/// A reader that emits `line_bytes` copies of `a` and then `tail` — the
/// stream of a hostile 64 MiB stdio line without allocating 64 MiB in the
/// test process (SEC-B-7).
struct GeneratedReader {
    line_left: usize,
    tail: Vec<u8>,
    tail_at: usize,
}

impl GeneratedReader {
    fn new(line_bytes: usize, tail: &[u8]) -> GeneratedReader {
        GeneratedReader {
            line_left: line_bytes,
            tail: tail.to_vec(),
            tail_at: 0,
        }
    }
}

impl std::io::Read for GeneratedReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.line_left > 0 {
            let n = buf.len().min(self.line_left);
            buf[..n].fill(b'a');
            self.line_left -= n;
            return Ok(n);
        }
        let left = &self.tail[self.tail_at..];
        let n = buf.len().min(left.len());
        buf[..n].copy_from_slice(&left[..n]);
        self.tail_at += n;
        Ok(n)
    }
}

/// A 64 MiB stdio line **without a newline** is refused with a bounded read,
/// not held in memory and answered as if it were a frame (SEC-B-7).
#[test]
fn an_over_long_stdio_frame_without_a_newline_ends_the_session_with_an_error() {
    let bridge = FakeBridge::new();
    let server = server("ask", &bridge);
    let mut reader =
        std::io::BufReader::with_capacity(8 * 1024, GeneratedReader::new(64 * 1024 * 1024, &[]));
    let mut out: Vec<u8> = Vec::new();
    let error = server
        .serve(&mut reader, &mut out)
        .expect_err("an over-long line that never ends ends the session with an error");
    let message = error.to_string();
    assert!(
        message.contains(&emuterra_ai::mcp::listen::MAX_BODY_BYTES.to_string())
            && message.contains("newline"),
        "the error names the bound and the missing newline: {message}"
    );
    assert!(
        out.is_empty(),
        "no frame was answered from a line that never ended: {out:?}"
    );
}

/// An over-long stdio line **with** a newline answers a JSON-RPC parse error
/// and the server resynchronises at the newline and serves the next frame.
#[test]
fn an_over_long_stdio_frame_answers_a_parse_error_and_resynchronises() {
    let bridge = FakeBridge::new();
    let server = server("ask", &bridge);
    let next = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n";
    let mut tail = vec![b'\n'];
    tail.extend_from_slice(next.as_bytes());
    let mut reader =
        std::io::BufReader::with_capacity(8 * 1024, GeneratedReader::new(64 * 1024 * 1024, &tail));
    let mut out: Vec<u8> = Vec::new();
    server
        .serve(&mut reader, &mut out)
        .expect("the server resynchronised and kept serving");
    let text = String::from_utf8(out).expect("the answers are UTF-8");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "a parse error and the next answer: {text}");
    let first: Value = serde_json::from_str(lines[0]).expect("the first answer is JSON");
    assert_eq!(
        first["error"]["code"].as_i64(),
        Some(-32700),
        "the over-long frame is a JSON-RPC parse error: {first}"
    );
    assert!(
        first["id"].is_null(),
        "a frame that could not be read has no id: {first}"
    );
    let second: Value = serde_json::from_str(lines[1]).expect("the second answer is JSON");
    assert_eq!(
        second["id"].as_i64(),
        Some(1),
        "the next frame after the newline is answered: {second}"
    );
}

/// The stdio transport reads **one frame per line**.
#[test]
fn the_stdio_transport_reads_one_frame_per_line() {
    let bridge = FakeBridge::new();
    let server = server("ask", &bridge);

    let input = concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\",\"params\":{}}\n"
    );
    let mut reader = Cursor::new(input.as_bytes().to_vec());
    let mut out: Vec<u8> = Vec::new();

    server
        .serve(&mut reader, &mut out)
        .expect("the stream is served");

    let text = String::from_utf8(out).expect("the answer is UTF-8");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "two frames, two answers: {text}");

    let first: Value = serde_json::from_str(lines[0]).expect("the first answer is JSON");
    let second: Value = serde_json::from_str(lines[1]).expect("the second answer is JSON");
    assert_eq!(
        first["id"].as_i64(),
        Some(1),
        "the first answer is the first"
    );
    assert_eq!(
        second["id"].as_i64(),
        Some(2),
        "the second answer is the second"
    );
    assert!(
        text.ends_with('\n'),
        "every answer is a line and a line ends with a newline"
    );
}

/// A **notification** is never answered — not with a result and not with an
/// error.
#[test]
fn a_notification_is_never_answered() {
    let bridge = FakeBridge::new();
    let server = server("ask", &bridge);

    let frame = json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized",
    })
    .to_string();
    assert!(
        server.handle(&frame).is_none(),
        "a notification has no answer"
    );

    // A notification for a method this server does not know is **also**
    // unanswered.
    let frame = json!({
        "jsonrpc": "2.0",
        "method": "there_is_no_such_method",
    })
    .to_string();
    assert!(
        server.handle(&frame).is_none(),
        "a notification is never answered, not even wrongly"
    );
}

/// A frame that is **not JSON** is the JSON-RPC's parse error.
#[test]
fn a_frame_that_is_not_json_is_a_parse_error() {
    let bridge = FakeBridge::new();
    let server = server("ask", &bridge);

    let answer = server
        .handle("this is not json")
        .expect("an error is answered");
    let answer: Value = serde_json::from_str(&answer).expect("the answer is JSON");
    assert_eq!(
        answer["error"]["code"].as_i64(),
        Some(-32700),
        "the frame is not JSON"
    );
    assert!(
        answer["id"].is_null(),
        "the error has no id to answer: {answer}"
    );
}

/// A message that does not speak **JSON-RPC 2.0** is refused.
#[test]
fn a_message_that_is_not_json_rpc_two_is_refused() {
    let bridge = FakeBridge::new();
    let server = server("ask", &bridge);

    let frame = json!({
        "jsonrpc": "1.0",
        "id": 3,
        "method": "tools/list",
    })
    .to_string();
    let answer = server.handle(&frame).expect("an error is answered");
    let answer: Value = serde_json::from_str(&answer).expect("the answer is JSON");
    assert_eq!(
        answer["error"]["code"].as_i64(),
        Some(-32600),
        "the message is not a request of this protocol"
    );
}

// ---------------------------------------------------------------------------
// The resources
// ---------------------------------------------------------------------------

/// A resource is guarded like the **tool it names** — a resource is not the
/// way around the gate.
#[test]
fn a_resource_is_guarded_like_its_tool() {
    let bridge = FakeBridge::new();
    let server = server("ask", &bridge);

    // `emuterra://hosts` is a `Read` — it asks under `ask`, and with nobody
    // to ask it is refused.
    let answer = ask(
        &server,
        "resources/read",
        json!({ "uri": "emuterra://hosts" }),
    );
    assert!(
        answer["error"].is_object(),
        "the reading is refused: {answer}"
    );
    assert_eq!(
        answer["error"]["code"].as_i64(),
        Some(-32000),
        "a refusal is the server's own code"
    );
    assert!(
        bridge.calls().is_empty(),
        "the program was never asked: {:?}",
        bridge.calls()
    );

    // `emuterra://sessions` is `Meta` — it is allowed under `ask`.
    let answer = ask(
        &server,
        "resources/read",
        json!({ "uri": "emuterra://sessions" }),
    );
    assert!(
        answer["result"]["contents"][0]["text"].is_string(),
        "the reading answers: {answer}"
    );
    assert_eq!(
        answer["result"]["contents"][0]["uri"].as_str(),
        Some("emuterra://sessions"),
        "the answer names the resource"
    );
}

// ---------------------------------------------------------------------------
// No window
// ---------------------------------------------------------------------------

/// With **no window** the tool refuses with a sentence — and does not hang.
#[test]
fn with_no_window_the_tool_refuses_with_a_sentence() {
    let server = emuterra_ai::mcp::server_without_window(gate("auto-safe"));

    let answer = call_tool(
        &server,
        "read_output",
        json!({ "session": "session-1", "lines": 5 }),
    );
    assert!(is_error(&answer), "the call is refused: {answer}");
    assert_eq!(
        text_of(&answer),
        "no window is running",
        "the refusal is this exact sentence"
    );
}

/// `explain_output` without a **model** is refused — and the refusal says
/// so.
#[test]
fn explain_output_without_a_model_is_refused() {
    let bridge = FakeBridge::new();
    // `auto` — the level that allows `Egress` (a model's answer leaves the
    // machine). The gate is not what refuses this call: the **model** is
    // not there.
    let server = server("auto", &bridge);

    let answer = call_tool(
        &server,
        "explain_output",
        json!({ "text": "ls: no such file" }),
    );
    assert!(is_error(&answer), "the call is refused: {answer}");
    assert!(
        text_of(&answer).contains("model"),
        "the refusal names the model: {}",
        text_of(&answer)
    );
}

/// `explain_output` **with** a model answers.
#[test]
fn explain_output_with_a_model_answers() {
    let bridge = FakeBridge::new();
    let explainer = FakeExplainer;
    let server = server("auto", &bridge).with_explainer(&explainer);

    let answer = call_tool(
        &server,
        "explain_output",
        json!({ "text": "ls: no such file" }),
    );
    assert!(!is_error(&answer), "the call answers: {answer}");
    assert_eq!(
        text_of(&answer),
        "the explanation of ls: no such file",
        "the answer is the model's own"
    );
}

// ---------------------------------------------------------------------------
// The audit
// ---------------------------------------------------------------------------

/// The audit holds the **decision** and not the content.
#[test]
fn the_audit_records_the_decision_and_not_the_content() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("ai-audit.jsonl");
    let writer = AuditWriter::new(&path, true);

    let bridge = FakeBridge::new();
    let asker = RecordingAsker::new(AskAnswer::Allow);
    let clock = FixedClock;
    let server = server("ask", &bridge)
        .with_asker(&asker)
        .with_audit(&writer, &clock)
        .with_profile("default");

    let marker = "sk-marker-that-must-not-be-logged";
    call_tool(
        &server,
        "send_input",
        json!({ "session": "session-1", "text": marker }),
    );

    let bytes = fs::read_to_string(&path).expect("the audit file");
    assert!(
        !bytes.contains(marker),
        "the content is not in the audit: {bytes}"
    );
    assert!(bytes.contains("send_input"), "the tool is named: {bytes}");
    assert!(
        bytes.contains("allowed after approval"),
        "the decision is recorded: {bytes}"
    );
    assert!(
        bytes.contains("2026-10-22T09:00:00Z"),
        "the time is the clock's: {bytes}"
    );
}

// ---------------------------------------------------------------------------
// The settings
// ---------------------------------------------------------------------------

/// The two keys of the MCP server are read out of the **settings**.
#[test]
fn the_mcp_settings_are_read_out_of_the_schema() {
    assert!(
        start_decision(&default_settings()).is_ok(),
        "the schema's own defaults start the server"
    );

    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    fs::write(&path, "ai.mcp.enabled = false\n").expect("the settings file");
    let settings = Settings::load(&path).expect("the file is a settings file");
    let reason = start_decision(&settings).expect_err("the server is off");
    assert!(
        reason.contains("ai.mcp.enabled"),
        "the reason names the key: {reason}"
    );

    fs::write(&path, "ai.mcp.transport = \"listen\"\n").expect("the settings file");
    let settings = Settings::load(&path).expect("the file is a settings file");
    assert!(
        start_decision(&settings).is_ok(),
        "the network transport is built"
    );
}

// ---------------------------------------------------------------------------
// The socket
// ---------------------------------------------------------------------------

/// The **socket** lives in the listener and nowhere else.
///
/// The check is a **source scan** of the crate's own files: the socket is
/// opened in `mcp/listen.rs`. The stdio server opens no socket (the risk
/// register's R31), and the crate's HTTP client (`ureq`) is the **AI's**
/// edge and not the MCP server's.
///
/// The scan **excludes** the listener's own file, and the listener's own
/// rules are the subject of the tests in `mcp_listen.rs`: the loopback by
/// default, and a non-loopback address only with the opt-in and a token.
#[test]
fn the_socket_lives_only_in_the_listener() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    collect_rust_files(&root, &mut files);
    assert!(!files.is_empty(), "the crate's own files were found");

    let listener = root.join("mcp").join("listen.rs");
    for file in &files {
        if file == &listener {
            continue;
        }
        let text = fs::read_to_string(file).expect("the file is UTF-8");
        for needle in ["TcpListener", "TcpStream", "UdpSocket", ".bind("] {
            assert!(
                !text.contains(needle),
                "{} holds `{needle}` — the socket lives in the listener and nowhere else",
                file.display()
            );
        }
    }

    // The MCP module itself does not even name the network — apart from the
    // listener, which is the network.
    let mcp = root.join("mcp");
    let mut mcp_files: Vec<std::path::PathBuf> = Vec::new();
    collect_rust_files(&mcp, &mut mcp_files);
    assert!(
        !mcp_files.is_empty(),
        "the MCP module's own files were found"
    );
    for file in &mcp_files {
        if file == &listener {
            continue;
        }
        let text = fs::read_to_string(file).expect("the file is UTF-8");
        assert!(
            !text.contains("std::net"),
            "{} names the network — the socket lives in the listener and nowhere else",
            file.display()
        );
    }

    // And the listener **is** the network: it opens the socket.
    let text = fs::read_to_string(&listener).expect("the file is UTF-8");
    assert!(
        text.contains("TcpListener"),
        "the listener opens the socket"
    );
}

/// Every `.rs` file under a directory.
fn collect_rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rust_files(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            out.push(path);
        }
    }
}

// ---------------------------------------------------------------------------
// The tool names
// ---------------------------------------------------------------------------

/// The registry's names are the **permission model's** names — one table and
/// not two.
#[test]
fn the_registry_and_the_permission_model_agree() {
    for (tool, _) in TOOL_CLASSES {
        let spec = emuterra_ai::mcp::tools::spec_of(*tool).expect("the tool is in the registry");
        assert_eq!(spec.name(), tool.name(), "the name is the tool's own");
        assert_eq!(
            spec.class(),
            tool.class(),
            "the class is the permission model's own"
        );
    }
    assert_eq!(
        emuterra_ai::mcp::tools::names().len(),
        TOOL_CLASSES.len(),
        "the registry holds every tool of the table"
    );
    assert_eq!(
        Tool::from_name("send_input"),
        Some(Tool::SendInput),
        "a name names its tool"
    );
}

// ---------------------------------------------------------------------------
// The host of a session-addressed tool (SEC-B-1)
// ---------------------------------------------------------------------------

/// One session-addressed tool call, with the arguments that tool needs.
fn call_session_tool(server: &McpServer<'_>, tool: &str, session: &str) -> Value {
    match tool {
        "read_output" => call_tool(
            server,
            "read_output",
            json!({ "session": session, "lines": 5 }),
        ),
        "send_input" => call_tool(
            server,
            "send_input",
            json!({ "session": session, "text": "ls" }),
        ),
        "run_in_session" => call_tool(
            server,
            "run_in_session",
            json!({ "session": session, "command": "ls" }),
        ),
        other => panic!("the test does not drive `{other}`"),
    }
}

/// The three session-addressed tools the host rule is proved on at least.
const SESSION_TOOLS: [&str; 3] = ["read_output", "send_input", "run_in_session"];

/// The server over a gate with a host allow-list.
fn server_with_hosts<'a>(
    level: &str,
    allow_hosts: &[&str],
    bridge: &'a (dyn Bridge + Sync),
) -> McpServer<'a> {
    let settings = PermissionSettings::from_settings(&settings_with(level, &[], allow_hosts));
    McpServer::new(settings, bridge)
}

/// The gate refuses a session on a host outside a non-empty
/// `ai.mcp.allow_hosts` — for every session-addressed tool.
#[test]
fn allow_hosts_refuses_a_session_on_another_host() {
    for tool in SESSION_TOOLS {
        let bridge = FakeBridge::confirming().with_session_host("3", "db-1");
        let server = server_with_hosts("auto", &["web-1"], &bridge);
        let answer = call_session_tool(&server, tool, "3");
        assert!(
            is_error(&answer),
            "{tool} on db-1 is refused when only web-1 is allowed: {answer}"
        );
        let text = text_of(&answer);
        assert!(
            text.contains("db-1") && text.contains("ai.mcp.allow_hosts"),
            "{tool}: the refusal names the resolved host and the key: {text}"
        );
        assert!(
            bridge.calls().is_empty(),
            "{tool}: the program was never asked: {:?}",
            bridge.calls()
        );
    }
}

/// A client-supplied `host` argument is **ignored** for a session tool: the
/// host the gate checks is the program's own answer for the session.
#[test]
fn allow_hosts_ignores_a_client_host_argument() {
    for tool in SESSION_TOOLS {
        let bridge = FakeBridge::confirming().with_session_host("3", "db-1");
        let server = server_with_hosts("auto", &["web-1"], &bridge);
        let arguments = match tool {
            "read_output" => json!({
                "session": "3", "lines": 5, "host": "web-1"
            }),
            "send_input" => json!({
                "session": "3", "text": "ls", "host": "web-1"
            }),
            "run_in_session" => json!({
                "session": "3", "command": "ls", "host": "web-1"
            }),
            other => panic!("the test does not drive `{other}`"),
        };
        let answer = call_tool(&server, tool, arguments);
        assert!(
            is_error(&answer),
            "{tool}: the client host argument does not satisfy the allow-list: {answer}"
        );
        let text = text_of(&answer);
        assert!(
            text.contains("db-1") && text.contains("ai.mcp.allow_hosts"),
            "{tool}: the refusal names the program's host, not the client's: {text}"
        );
        assert!(
            bridge.calls().is_empty(),
            "{tool}: the program was never asked: {:?}",
            bridge.calls()
        );
    }
}

/// With a non-empty allow-list a session whose host the program cannot
/// resolve is **refused** — the rule fails closed.
#[test]
fn allow_hosts_refuses_a_session_whose_host_is_unknown() {
    for tool in SESSION_TOOLS {
        let bridge = FakeBridge::confirming();
        let server = server_with_hosts("auto", &["web-1"], &bridge);
        let answer = call_session_tool(&server, tool, "3");
        assert!(
            is_error(&answer),
            "{tool}: a session with an unknown host is refused: {answer}"
        );
        let text = text_of(&answer);
        assert!(
            text.contains("ai.mcp.allow_hosts"),
            "{tool}: the refusal names the key: {text}"
        );
        assert!(
            bridge.calls().is_empty(),
            "{tool}: the program was never asked: {:?}",
            bridge.calls()
        );
    }
}

/// A **local** session is allowed only when the allow-list contains the
/// literal `local`.
#[test]
fn allow_hosts_allows_a_local_session_only_when_local_is_listed() {
    for tool in SESSION_TOOLS {
        let refused = FakeBridge::confirming().with_local_session("3");
        let server = server_with_hosts("auto", &["web-1"], &refused);
        let answer = call_session_tool(&server, tool, "3");
        assert!(
            is_error(&answer),
            "{tool}: a local session is refused when `local` is not listed: {answer}"
        );
        let text = text_of(&answer);
        assert!(
            text.contains("local") && text.contains("ai.mcp.allow_hosts"),
            "{tool}: the refusal names the local host and the key: {text}"
        );
        assert!(
            refused.calls().is_empty(),
            "{tool}: the program was never asked: {:?}",
            refused.calls()
        );

        let allowed = FakeBridge::confirming().with_local_session("3");
        let server = server_with_hosts("auto", &["local"], &allowed);
        let answer = call_session_tool(&server, tool, "3");
        assert!(
            !is_error(&answer),
            "{tool}: a local session is allowed when `local` is listed: {answer}"
        );
        assert!(
            !allowed.calls().is_empty(),
            "{tool}: the program answered the allowed call: {:?}",
            allowed.calls()
        );
    }
}

/// An **empty** `ai.mcp.allow_hosts` allows every session — remote, local
/// or one whose host cannot be resolved.
#[test]
fn an_empty_allow_hosts_list_allows_every_session() {
    for tool in SESSION_TOOLS {
        let cases = [
            (
                "remote",
                FakeBridge::confirming().with_session_host("3", "db-1"),
            ),
            ("local", FakeBridge::confirming().with_local_session("3")),
            ("unknown", FakeBridge::confirming()),
        ];
        for (kind, bridge) in cases {
            let server = server_with_hosts("auto", &[], &bridge);
            let answer = call_session_tool(&server, tool, "3");
            assert!(
                !is_error(&answer),
                "{tool}: an empty list allows the {kind} session: {answer}"
            );
            assert!(
                !bridge.calls().is_empty(),
                "{tool}: the program answered the {kind} session: {:?}",
                bridge.calls()
            );
        }
    }
}

/// The audit line and the activity event carry the **resolved** host of the
/// session, never the client's absent or forged `host` argument.
#[test]
fn the_audit_and_activity_carry_the_resolved_session_host() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("ai-audit.jsonl");
    let writer = AuditWriter::new(&path, true);
    let bridge = FakeBridge::confirming().with_session_host("3", "db-1");
    let clock = FixedClock;
    let server = server_with_hosts("auto-safe", &[], &bridge)
        .with_audit(&writer, &clock)
        .with_profile("default");
    let answer = call_tool(
        &server,
        "read_output",
        json!({ "session": "3", "lines": 5, "host": "web-1" }),
    );
    assert!(!is_error(&answer), "{answer}");
    let bytes = fs::read_to_string(&path).expect("the audit file");
    assert!(
        bytes.contains("read_output on db-1"),
        "the audit names the resolved host: {bytes}"
    );
    assert!(
        !bytes.contains("web-1"),
        "the audit does not name the client's host: {bytes}"
    );
    let events = bridge.events();
    assert!(!events.is_empty(), "the activity was reported");
    assert!(
        events
            .iter()
            .all(|event| event.host.as_deref() == Some("db-1")),
        "the activity carries the resolved host: {events:?}"
    );
}

// ---------------------------------------------------------------------------
// The command levels
// ---------------------------------------------------------------------------

fn run(server: &McpServer<'_>, command: &str) -> Value {
    call_tool(
        server,
        "run_command",
        json!({ "host": "web-1", "command": command }),
    )
}

fn confirmed(bridge: &FakeBridge) -> bool {
    bridge.calls().iter().any(|c| c.starts_with("confirm "))
}

fn ran(bridge: &FakeBridge) -> bool {
    bridge.calls().iter().any(|c| c.starts_with("run_command "))
}

#[test]
fn under_ask_a_safe_command_is_still_confirmed() {
    for level in ["ask", "auto-safe", "auto"] {
        let bridge = FakeBridge::confirming();
        let server = server(level, &bridge);
        let answer = run(&server, "ls");
        assert!(!is_error(&answer), "{level}: {answer}");
        assert!(confirmed(&bridge), "{level}: it still asks");
    }
}

#[test]
fn auto_nondestructive_runs_safe_and_asks_for_the_rest() {
    let bridge = FakeBridge::confirming();
    let server = server("auto-nondestructive", &bridge);
    let answer = run(&server, "ls -la /var");
    assert!(!is_error(&answer), "{answer}");
    assert!(ran(&bridge) && !confirmed(&bridge), "safe runs unasked");

    let bridge = FakeBridge::confirming();
    let server = self::server("auto-nondestructive", &bridge);
    run(&server, "rm /tmp/x");
    assert!(confirmed(&bridge), "destructive asks");
    assert!(
        bridge
            .calls()
            .contains(&"reason Destructive: rm".to_string()),
        "the reason goes on the panel: {:?}",
        bridge.calls()
    );

    let bridge = FakeBridge::confirming();
    let server = self::server("auto-nondestructive", &bridge);
    run(&server, "somethingweird --x");
    assert!(confirmed(&bridge), "unknown asks");

    // A refused person stops a destructive command.
    let bridge = FakeBridge::refusing();
    let server = self::server("auto-nondestructive", &bridge);
    let answer = run(&server, "rm /tmp/x");
    assert!(is_error(&answer) && !ran(&bridge));
}

#[test]
fn auto_nondestructive_refuses_denied_without_a_question() {
    let bridge = FakeBridge::confirming();
    let asker = RecordingAsker::new(AskAnswer::Allow);
    let server = server("auto-nondestructive", &bridge).with_asker(&asker);
    let answer = run(&server, "sudo reboot");
    assert!(is_error(&answer), "{answer}");
    assert!(text_of(&answer).contains("deny"), "{}", text_of(&answer));
    assert!(bridge.calls().is_empty(), "{:?}", bridge.calls());
    assert!(asker.asked().is_empty());
}

#[test]
fn auto_all_runs_everything_but_denied_which_is_refused_with_no_question() {
    let bridge = FakeBridge::confirming();
    let asker = RecordingAsker::new(AskAnswer::Allow);
    let server = server("auto-all", &bridge).with_asker(&asker);
    assert!(!is_error(&run(&server, "rm -r /tmp/x")));
    assert!(!is_error(&run(&server, "somethingweird")));
    assert!(!confirmed(&bridge));
    let before = bridge.calls().len();
    let answer = run(&server, "DROP DATABASE prod");
    assert!(is_error(&answer), "{answer}");
    assert_eq!(
        bridge.calls().len(),
        before,
        "the denied command did not reach the program"
    );
    assert!(asker.asked().is_empty(), "no asker call");
}

#[test]
fn auto_all_destructive_allows_a_denied_command() {
    let bridge = FakeBridge::confirming();
    let server = server("auto-all-destructive", &bridge);
    let answer = run(&server, "rm -rf /");
    assert!(!is_error(&answer), "{answer}");
    assert!(ran(&bridge) && !confirmed(&bridge));
}

#[test]
fn the_tool_deny_list_and_host_list_apply_on_auto_all_destructive() {
    let bridge = FakeBridge::confirming();
    let gate = PermissionSettings::from_settings(&settings_with(
        "auto-all-destructive",
        &["run_command"],
        &[],
    ));
    let server = McpServer::new(gate, &bridge);
    assert!(is_error(&run(&server, "ls")));
    let gate =
        PermissionSettings::from_settings(&settings_with("auto-all-destructive", &[], &["db-1"]));
    let server = McpServer::new(gate, &bridge);
    assert!(is_error(&run(&server, "ls")), "web-1 is not allowed");
}

#[test]
fn send_input_and_run_in_session_follow_the_levels_too() {
    let bridge = FakeBridge::confirming().with_session_host("3", "web-1");
    let server = server("auto-all", &bridge);
    let answer = call_tool(
        &server,
        "send_input",
        json!({"session": "3", "text": "uptime\r"}),
    );
    assert!(!is_error(&answer), "{answer}");
    let answer = call_tool(
        &server,
        "run_in_session",
        json!({"session": "3", "command": "rm x"}),
    );
    assert!(!is_error(&answer), "{answer}");
    assert!(!confirmed(&bridge));
    let answer = call_tool(
        &server,
        "run_in_session",
        json!({"session": "3", "command": "mkfs /dev/sda"}),
    );
    assert!(is_error(&answer));
}

#[test]
fn the_audit_names_the_verdict_and_the_rule() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("ai-audit.jsonl");
    let writer = AuditWriter::new(&path, true);
    let bridge = FakeBridge::confirming();
    let clock = FixedClock;
    let server = server("auto-nondestructive", &bridge)
        .with_audit(&writer, &clock)
        .with_profile("default");
    run(&server, "rm /tmp/x");
    run(&server, "DROP DATABASE prod");
    run(&server, "ls");
    let bytes = fs::read_to_string(&path).expect("the audit file");
    assert!(bytes.contains("asked: destructive (rm)"), "{bytes}");
    assert!(bytes.contains("refused: deny (DROP DATABASE)"), "{bytes}");
    assert!(bytes.contains("allowed: safe"), "{bytes}");
}

#[test]
fn a_script_the_agent_uploads_is_classified_for_the_command_that_runs_it() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let safe = dir.path().join("report.sh");
    fs::write(&safe, "ls\ndf -h\n").expect("a script");
    let bad = dir.path().join("wipe.sql");
    fs::write(&bad, "DROP DATABASE prod;\n").expect("a script");
    let bridge = FakeBridge::confirming().with_session_host("3", "web-1");
    let server = server("auto-all", &bridge);

    let up = |file: &std::path::Path| {
        call_tool(
            &server,
            "upload_file",
            json!({
                "session": "3",
                "local_path": file.to_str().expect("utf-8 path"),
                "remote_path": "/tmp",
            }),
        )
    };
    // A safe script uploads without a question, and running it is safe.
    assert!(!is_error(&up(&safe)));
    assert!(!confirmed(&bridge));
    let answer = run(&server, "bash /tmp/report.sh");
    assert!(!is_error(&answer), "{answer}");
    // A script with DROP DATABASE is refused as an upload under auto-all.
    assert!(is_error(&up(&bad)));
    // A script that was never uploaded is Unknown: auto-all lets it run, but
    // auto-nondestructive asks.
    let bridge2 = FakeBridge::confirming().with_session_host("3", "web-1");
    let server2 = self::server("auto-nondestructive", &bridge2);
    run(&server2, "bash /tmp/other.sh");
    assert!(confirmed(&bridge2));
}

#[test]
fn a_folder_entry_of_host_permission_decides_for_the_hosts_in_it() {
    let mut gate = gate("ask");
    gate.host_permission = vec!["Prod=ask".to_string(), "Prod/Web=auto-all".to_string()];
    // web-1 is in Prod/Web: the deepest folder, auto-all, runs it unasked.
    let bridge = FakeBridge::confirming().with_folder("web-1", "Prod/Web/Eu");
    let server = McpServer::new(gate.clone(), &bridge);
    assert!(!is_error(&run(&server, "rm x")));
    assert!(ran(&bridge) && !confirmed(&bridge));
    // db-1 is in Prod only: ask, so the command is confirmed.
    let bridge = FakeBridge::confirming().with_folder("web-1", "Prod");
    let server = McpServer::new(gate.clone(), &bridge);
    run(&server, "ls");
    assert!(confirmed(&bridge));
    // A host that has no folder takes the general level.
    let bridge = FakeBridge::confirming();
    let server = McpServer::new(gate, &bridge);
    run(&server, "ls");
    assert!(confirmed(&bridge));
}

// ---------------------------------------------------------------------------
// The gate follows the settings while the server runs
// ---------------------------------------------------------------------------

/// What the settings say **now**: the level and the command deny rules, or
/// `None` for a settings file that cannot be read at this moment.
type Live = Mutex<Option<(String, String)>>;

fn live_gate(live: &Live) -> Option<(PermissionSettings, emuterra_ai::command_rules::RuleSet)> {
    let (level, deny) = live.lock().expect("the lock").clone()?;
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    fs::write(
        &path,
        format!("ai.permission = \"{level}\"\nai.mcp.rules.deny = [{deny}]\n"),
    )
    .expect("the settings file");
    let settings = Settings::load(&path).expect("the file is a settings file");
    Some((
        PermissionSettings::from_settings(&settings),
        emuterra_ai::command_rules::RuleSet::from_settings(&settings),
    ))
}

fn set_live(live: &Live, level: &str, deny: &str) {
    *live.lock().expect("the lock") = Some((level.to_string(), deny.to_string()));
}

#[test]
fn a_level_changed_after_the_start_is_in_force_on_the_next_call() {
    let live: Live = Mutex::new(None);
    set_live(&live, "ask", "\"mkfs\"");
    let bridge = FakeBridge::confirming().with_session_host("3", "web-1");
    let server = McpServer::new(live_gate(&live).expect("the gate").0, &bridge)
        .with_gate_source(Box::new(|| live_gate(&live)));
    let in_session = |command: &str| {
        call_tool(
            &server,
            "run_in_session",
            json!({"session": "3", "command": command}),
        )
    };
    // Ask: the exact text is confirmed first.
    assert!(!is_error(&in_session("ls")));
    assert!(confirmed(&bridge), "under ask the panel is shown");
    let before = bridge
        .calls()
        .iter()
        .filter(|c| c.starts_with("confirm "))
        .count();
    // The settings change to auto-all: no confirmation any more.
    set_live(&live, "auto-all", "\"mkfs\"");
    assert!(!is_error(&in_session("ls -la")));
    let after = bridge
        .calls()
        .iter()
        .filter(|c| c.starts_with("confirm "))
        .count();
    assert_eq!(before, after, "auto-all runs a non-denied command unasked");
    // And back: ask asks again.
    set_live(&live, "ask", "\"mkfs\"");
    assert!(!is_error(&in_session("pwd")));
    let again = bridge
        .calls()
        .iter()
        .filter(|c| c.starts_with("confirm "))
        .count();
    assert_eq!(after + 1, again, "ask asks again");
}

#[test]
fn a_deny_rule_added_at_run_time_is_honoured_on_the_next_call() {
    let live: Live = Mutex::new(None);
    set_live(&live, "auto-all", "\"mkfs\"");
    let bridge = FakeBridge::confirming();
    let server = McpServer::new(live_gate(&live).expect("the gate").0, &bridge)
        .with_gate_source(Box::new(|| live_gate(&live)));
    assert!(!is_error(&run(&server, "frobnicate --now")));
    set_live(&live, "auto-all", "\"mkfs\", \"frobnicate\"");
    assert!(
        is_error(&run(&server, "frobnicate --now")),
        "the new rule refuses"
    );
}

#[test]
fn an_unreadable_settings_file_keeps_the_last_good_gate() {
    let live: Live = Mutex::new(None);
    set_live(&live, "ask", "\"mkfs\"");
    let bridge = FakeBridge::confirming();
    let server = McpServer::new(live_gate(&live).expect("the gate").0, &bridge)
        .with_gate_source(Box::new(|| live_gate(&live)));
    set_live(&live, "auto-all", "\"mkfs\"");
    assert!(!is_error(&run(&server, "ls")));
    assert!(!confirmed(&bridge));
    // The file cannot be read: the last good gate (auto-all) stays, and it
    // is not replaced by a looser one; a gate never seen is the ask default.
    *live.lock().expect("the lock") = None;
    assert!(
        is_error(&run(&server, "mkfs /dev/sda")),
        "the rules are kept"
    );
    assert_eq!(server.gate().permission.as_str(), "auto-all");
}
