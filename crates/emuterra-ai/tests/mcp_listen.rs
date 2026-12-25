//! The **MCP server over the network** — the Streamable HTTP transport, as
//! tests.
//!
//! * `the_listener_answers_the_handshake_over_http` — an HTTP client gets the
//!   same handshake the stdio server gives.
//! * `the_listener_lists_the_tools_and_calls_one` — the same seventeen tools,
//!   and a tool call goes through the same gate.
//! * `a_non_loopback_bind_without_a_token_is_refused` — the bind is refused.
//! * `a_wrong_token_is_refused` — the request is refused.
//! * `a_loopback_request_without_a_token_is_refused` — the loopback is not
//!   an open door: every bind needs the token.
//! * `a_foreign_origin_is_refused` — a browser `Origin` is refused (`403`).
//! * `a_wrong_host_is_refused` — a `Host` that is not the bound address is
//!   refused (`403`) — the DNS-rebinding check.
//! * `a_pending_confirmation_does_not_block_other_clients` — one client's
//!   confirmation holds its own connection and nobody else's.
//! * `a_slow_client_does_not_hold_the_listener` — a quiet connection does
//!   not hold the next client.
//! * `too_many_connections_are_refused` — the server is bounded (`503`).
//!
//! Every test here is on the **loopback** and in the process's own memory:
//! the listener binds `127.0.0.1:0` (the system's own port), the client is
//! a hand-written HTTP/1.1 request over a `TcpStream`, and the token is a
//! `MemoryStore`. No test reaches the network, and no
//! test binds an address a machine outside this one could reach.

use std::fs;
use std::io::{BufRead, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use emuterra_ai::mcp::listen::{self, Listener, Plan, MAX_CONCURRENT_CONNECTIONS};
use emuterra_ai::mcp::protocol::{PROTOCOL_REVISION, SERVER_NAME};
use emuterra_ai::mcp::tools::{Bridge, BridgeError};
use emuterra_ai::mcp::McpServer;
use emuterra_ai::permission::{AskAnswer, AskRequest, Asker, PermissionSettings};
use emuterra_secrets::{MemoryStore, Secret, SecretStore};
use emuterra_session::settings::Settings;
use serde_json::{json, Value};

// ---------------------------------------------------------------------------
// The fixtures
// ---------------------------------------------------------------------------

/// The settings of a person who wrote the two keys of the listener.
///
/// The address is `127.0.0.1:0` — the **loopback**, and the system's own
/// port, so two tests never fight over one number.
fn settings_with_listen(text: &str) -> Settings {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    let body = format!("ai.mcp.transport = \"listen\"\n{text}");
    fs::write(&path, body).expect("the settings file");
    Settings::load(&path).expect("the file is a settings file")
}

/// A **program** that answers with fixed words and records what it was asked.
///
/// The recording is **shared** with the test: the program lives on the
/// listener's thread, and the test asks afterwards what it was asked.
struct FakeBridge {
    calls: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl FakeBridge {
    /// The program, and the record of what it was asked.
    fn new() -> (FakeBridge, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        (
            FakeBridge {
                calls: std::sync::Arc::clone(&calls),
            },
            calls,
        )
    }

    /// Records one call.
    fn record(&self, call: String) {
        self.calls.lock().expect("the lock").push(call);
    }
}

impl Bridge for FakeBridge {
    fn confirms_before_acting(&self) -> bool {
        false
    }

    fn list_sessions(&self) -> Result<String, BridgeError> {
        self.record("list_sessions".to_string());
        Ok("[{\"id\":\"session-1\",\"host\":\"web-1\"}]".to_string())
    }

    fn list_hosts(&self) -> Result<String, BridgeError> {
        self.record("list_hosts".to_string());
        Ok("[{\"alias\":\"web-1\"}]".to_string())
    }

    fn read_output(&self, session: &str, lines: i64) -> Result<String, BridgeError> {
        self.record(format!("read_output {session} {lines}"));
        Ok(format!("the last {lines} lines of {session}"))
    }

    fn search_output(&self, session: &str, query: &str) -> Result<String, BridgeError> {
        self.record(format!("search_output {session} {query}"));
        Ok(format!("the lines of {session} that say {query}"))
    }

    fn wait_output(
        &self,
        session: &str,
        pattern: Option<&str>,
        quiet_ms: Option<u64>,
        timeout_ms: Option<u64>,
    ) -> Result<String, BridgeError> {
        self.record(format!(
            "wait_output {session} {pattern:?} {quiet_ms:?} {timeout_ms:?}"
        ));
        Ok(format!("new output of {session}"))
    }

    fn list_files(&self, session: &str, path: &str) -> Result<String, BridgeError> {
        self.record(format!("list_files {session} {path}"));
        Ok(format!("the files of {session} at {path}"))
    }

    fn run_in_session(
        &self,
        session: &str,
        command: &str,
        timeout_ms: Option<u64>,
    ) -> Result<String, BridgeError> {
        self.record(format!("run_in_session {session} {command} {timeout_ms:?}"));
        Ok(format!("the result of {command} in {session}"))
    }

    fn list_tunnels(&self) -> Result<String, BridgeError> {
        self.record("list_tunnels".to_string());
        Ok("[]".to_string())
    }

    fn download_file(
        &self,
        session: &str,
        remote_path: &str,
        local_path: &str,
    ) -> Result<String, BridgeError> {
        self.record(format!(
            "download_file {session} {remote_path} {local_path}"
        ));
        Ok("the file was downloaded".to_string())
    }

    fn upload_file(
        &self,
        session: &str,
        local_path: &str,
        remote_path: &str,
    ) -> Result<String, BridgeError> {
        self.record(format!("upload_file {session} {local_path} {remote_path}"));
        Ok("the file was uploaded".to_string())
    }

    fn run_command(&self, host: &str, command: &str) -> Result<String, BridgeError> {
        self.record(format!("run_command {host} {command}"));
        Ok(format!("{command} on {host}"))
    }

    fn open_session(&self, host: &str) -> Result<String, BridgeError> {
        self.record(format!("open_session {host}"));
        Ok(format!("the session on {host} is open"))
    }

    fn close_session(&self, session: &str) -> Result<String, BridgeError> {
        self.record(format!("close_session {session}"));
        Ok(format!("the session {session} is closed"))
    }

    fn send_input(&self, session: &str, text: &str) -> Result<String, BridgeError> {
        self.record(format!("send_input {session} {text}"));
        Ok(format!("the text was sent to {session}"))
    }
}

/// The **gate** of a level that asks nothing and refuses nothing.
fn gate(level: &str) -> PermissionSettings {
    PermissionSettings::from_settings(&settings_with_listen(&format!(
        "ai.permission = \"{level}\"\n"
    )))
}

/// Starts a **listener** on the loopback and returns its address.
///
/// The server is built **inside** the thread, so the program it answers with
/// lives as long as the thread does.
fn start_listener(plan: Plan, token: Option<String>, level: &str, bridge: FakeBridge) -> String {
    let listener = Listener::bind(&plan, token).expect("the listener binds");
    let address = listener.local_addr().expect("the address").to_string();
    let gate = gate(level);
    std::thread::spawn(move || {
        let server = McpServer::new(gate, &bridge);
        let _ = listener.serve(&server);
    });
    address
}

/// The plan of a person who wrote the two keys of the listener.
fn plan_of(settings: &Settings) -> Plan {
    listen::plan(settings)
        .expect("the plan is a plan")
        .expect("the plan is not empty")
}

/// One HTTP request, by hand — the client is the test's own.
///
/// The request is a **POST** with a JSON body, and the answer is the status
/// and the body.
fn post(address: &str, body: &str, token: Option<&str>) -> (u16, String) {
    let mut headers = vec![
        ("Host", address.to_string()),
        ("Content-Type", "application/json".to_string()),
        ("Connection", "close".to_string()),
    ];
    if let Some(token) = token {
        headers.push(("Authorization", format!("Bearer {token}")));
    }
    post_with_headers(address, body, &headers)
}

/// One HTTP request with the **exact headers** the test names — the door
/// the Origin and Host refusals are asked through.
fn post_with_headers(address: &str, body: &str, headers: &[(&str, String)]) -> (u16, String) {
    let mut stream = TcpStream::connect(address).expect("the listener accepts the connection");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("the read timeout is set");
    let mut request = format!("POST /mcp HTTP/1.1\r\nContent-Length: {}\r\n", body.len());
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    request.push_str(body);
    stream
        .write_all(request.as_bytes())
        .expect("the request is written");
    let mut answer = String::new();
    stream
        .read_to_string(&mut answer)
        .expect("the answer is read");
    let (head, body) = answer
        .split_once("\r\n\r\n")
        .expect("the answer has a head and a body");
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .expect("the answer carries a status");
    (status, body.to_string())
}

// ---------------------------------------------------------------------------
// The handshake over HTTP
// ---------------------------------------------------------------------------

/// The **handshake** over HTTP is the handshake over stdio.
#[test]
fn the_listener_answers_the_handshake_over_http() {
    let settings = settings_with_listen("ai.mcp.listen = \"127.0.0.1:0\"\n");
    let plan = plan_of(&settings);
    assert!(!plan.remote, "the address is the loopback");
    assert!(
        plan.token_required,
        "the loopback needs a token too — a web page can reach it"
    );
    let address = start_listener(
        plan,
        Some("the-right-token".to_string()),
        "auto",
        FakeBridge::new().0,
    );

    let (status, body) = post(
        &address,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": PROTOCOL_REVISION },
        })
        .to_string(),
        Some("the-right-token"),
    );
    assert_eq!(status, 200, "the handshake is answered: {body}");
    let answer: Value = serde_json::from_str(&body).expect("the answer is JSON");
    assert_eq!(
        answer["result"]["protocolVersion"], PROTOCOL_REVISION,
        "the protocol version is the server's own: {body}"
    );
    assert_eq!(
        answer["result"]["serverInfo"]["name"], SERVER_NAME,
        "the server names itself: {body}"
    );
    assert!(
        answer["result"]["capabilities"]["tools"].is_object(),
        "the tools are offered: {body}"
    );
}

/// The **tool list** over HTTP is the seventeen tools, and a **tool call**
/// goes through the same gate as over stdio.
#[test]
fn the_listener_lists_the_tools_and_calls_one() {
    let settings = settings_with_listen("ai.mcp.listen = \"127.0.0.1:0\"\n");
    let plan = plan_of(&settings);
    let (bridge, calls) = FakeBridge::new();
    let address = start_listener(plan, Some("the-right-token".to_string()), "auto", bridge);

    let (status, body) = post(
        &address,
        &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }).to_string(),
        Some("the-right-token"),
    );
    assert_eq!(status, 200, "the tools are listed: {body}");
    let answer: Value = serde_json::from_str(&body).expect("the answer is JSON");
    let tools = answer["result"]["tools"]
        .as_array()
        .expect("the answer carries the tools");
    assert_eq!(tools.len(), 17, "the seventeen tools are listed: {body}");
    assert!(
        tools.iter().any(|tool| tool["name"] == "list_sessions"),
        "the list names a tool: {body}"
    );

    let (status, body) = post(
        &address,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "list_sessions", "arguments": {} },
        })
        .to_string(),
        Some("the-right-token"),
    );
    assert_eq!(status, 200, "the call is answered: {body}");
    let answer: Value = serde_json::from_str(&body).expect("the answer is JSON");
    let text = answer["result"]["content"][0]["text"]
        .as_str()
        .expect("the answer carries text");
    assert!(
        text.contains("session-1"),
        "the program's answer is in it: {text}"
    );
    assert!(
        !answer["result"]["isError"].as_bool().unwrap_or(false),
        "the call was not an error: {body}"
    );
    assert_eq!(
        calls.lock().expect("the lock").clone(),
        vec!["list_sessions".to_string()],
        "the program was asked once — the gate let the call through"
    );
}

// ---------------------------------------------------------------------------
// The token
// ---------------------------------------------------------------------------

/// A **non-loopback** bind needs the opt-in **and** a token — and the bind
/// without the token is refused.
#[test]
fn a_non_loopback_bind_without_a_token_is_refused() {
    // The **settings** refuse it first: without `ai.mcp.allow_remote` the
    // address is not one the server may bind.
    let settings = settings_with_listen("ai.mcp.listen = \"0.0.0.0:7737\"\n");
    let reason = listen::plan(&settings).expect_err("the plan is refused");
    assert!(
        reason.contains("ai.mcp.allow_remote"),
        "the reason names the opt-in: {reason}"
    );

    // With the opt-in the plan is a **remote** one, and the token is
    // required. `allow_remote` alone is not enough: the listener is plain
    // HTTP, so the cleartext acknowledgement is required as well.
    let settings =
        settings_with_listen("ai.mcp.listen = \"0.0.0.0:7737\"\nai.mcp.allow_remote = true\n");
    let reason = listen::plan(&settings).expect_err("cleartext is not acknowledged");
    assert!(
        reason.contains("ai.mcp.allow_remote_cleartext"),
        "the reason names the second consent: {reason}"
    );
    let settings = settings_with_listen(
        "ai.mcp.listen = \"0.0.0.0:7737\"\nai.mcp.allow_remote = true\nai.mcp.allow_remote_cleartext = true\n",
    );
    let plan = plan_of(&settings);
    assert!(plan.remote, "the address is not the loopback");
    assert!(plan.token_required, "a remote bind needs a token");

    // And the **bind** without a token is refused — the listener does not
    // open the port.
    let reason = Listener::bind(&plan, None).expect_err("the bind is refused");
    assert!(
        reason.contains("bearer token"),
        "the reason names the token: {reason}"
    );
}

/// A **wrong token** is refused, and the right one is not.
#[test]
fn a_wrong_token_is_refused() {
    let settings = settings_with_listen("ai.mcp.listen = \"127.0.0.1:0\"\n");
    let plan = plan_of(&settings);
    let address = start_listener(
        plan,
        Some("the-right-token".to_string()),
        "auto",
        FakeBridge::new().0,
    );

    let (status, body) = post(
        &address,
        &json!({ "jsonrpc": "2.0", "id": 4, "method": "ping" }).to_string(),
        Some("the-wrong-token"),
    );
    assert_eq!(status, 401, "the wrong token is refused: {body}");

    let (status, body) = post(
        &address,
        &json!({ "jsonrpc": "2.0", "id": 5, "method": "ping" }).to_string(),
        Some("the-right-token"),
    );
    assert_eq!(status, 200, "the right token is accepted: {body}");
}

/// A **loopback** request without a token is refused — the loopback is not
/// an open door: a web page in a browser reaches `127.0.0.1` too, and the
/// MCP transport's security notes name exactly that attack (DNS rebinding
/// and cross-site requests).
#[test]
fn a_loopback_request_without_a_token_is_refused() {
    let settings = settings_with_listen("ai.mcp.listen = \"127.0.0.1:0\"\n");
    let plan = plan_of(&settings);
    assert!(
        plan.token_required,
        "the plan requires a token on the loopback too"
    );
    let address = start_listener(
        plan,
        Some("the-right-token".to_string()),
        "auto",
        FakeBridge::new().0,
    );

    let (status, body) = post(
        &address,
        &json!({ "jsonrpc": "2.0", "id": 6, "method": "tools/list" }).to_string(),
        None,
    );
    assert_eq!(status, 401, "no token is refused on the loopback: {body}");
}

/// A request with a **browser Origin** is refused — even with the right
/// token. The server has no browser clients, so an `Origin` header is a
/// cross-site request (or a rebinding page) and is refused with `403`, the
/// status the MCP transport's security notes name.
#[test]
fn a_foreign_origin_is_refused() {
    let settings = settings_with_listen("ai.mcp.listen = \"127.0.0.1:0\"\n");
    let plan = plan_of(&settings);
    let address = start_listener(
        plan,
        Some("the-right-token".to_string()),
        "auto",
        FakeBridge::new().0,
    );

    let headers = vec![
        ("Host", address.clone()),
        ("Content-Type", "application/json".to_string()),
        ("Authorization", "Bearer the-right-token".to_string()),
        ("Origin", "https://evil.example".to_string()),
    ];
    let (status, body) = post_with_headers(
        &address,
        &json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/list" }).to_string(),
        &headers,
    );
    assert_eq!(status, 403, "a browser Origin is refused: {body}");
}

/// A request whose **Host** is not the bound address is refused — the DNS
/// rebinding half of the same attack: the page's name resolves to the
/// loopback, but the `Host` header still carries the attacker's name.
#[test]
fn a_wrong_host_is_refused() {
    let settings = settings_with_listen("ai.mcp.listen = \"127.0.0.1:0\"\n");
    let plan = plan_of(&settings);
    let address = start_listener(
        plan,
        Some("the-right-token".to_string()),
        "auto",
        FakeBridge::new().0,
    );
    let port = address.rsplit_once(':').expect("the address has a port").1;

    let headers = vec![
        ("Host", format!("evil.example:{port}")),
        ("Content-Type", "application/json".to_string()),
        ("Authorization", "Bearer the-right-token".to_string()),
    ];
    let (status, body) = post_with_headers(
        &address,
        &json!({ "jsonrpc": "2.0", "id": 8, "method": "tools/list" }).to_string(),
        &headers,
    );
    assert_eq!(status, 403, "a foreign Host is refused: {body}");

    // The loopback's **own names** are accepted: `localhost` and the
    // address itself, with the bound port.
    for host in [format!("localhost:{port}"), address.clone()] {
        let headers = vec![
            ("Host", host),
            ("Content-Type", "application/json".to_string()),
            ("Authorization", "Bearer the-right-token".to_string()),
        ];
        let (status, body) = post_with_headers(
            &address,
            &json!({ "jsonrpc": "2.0", "id": 9, "method": "ping" }).to_string(),
            &headers,
        );
        assert_eq!(status, 200, "the loopback's own Host is accepted: {body}");
    }
}

/// The token is **generated per install** and kept in the credential store —
/// and the store holds it under the reference the key reference names.
#[test]
fn the_token_is_generated_once_and_kept_in_the_store() {
    let store = MemoryStore::new();
    let first = listen::ensure_token(&store).expect("a token is generated");
    let second = listen::ensure_token(&store).expect("the token is found");
    assert_eq!(first, second, "the token is the one the store holds");
    assert_eq!(first.len(), 64, "the token is thirty-two bytes of hex");

    let key = listen::token_key();
    assert_eq!(key.service, "emuterra.ai", "the service is the AI's own");
    assert_eq!(key.user, "mcp.token", "the user is the MCP's own");
    let secret: Secret = store
        .get(&key)
        .expect("the store is read")
        .expect("the key is there");
    assert_eq!(secret.expose(), first, "the store holds the token");

    // The token is **not** in the settings, and the reference the store
    // answers with is the one the key reference module names.
    let settings = settings_with_listen("ai.mcp.listen = \"127.0.0.1:0\"\n");
    assert!(
        !settings.str_or_default("ai.mcp.listen").contains(&first),
        "the token is not in the settings"
    );
}

// ---------------------------------------------------------------------------
// The client — the other half of the same transport
// ---------------------------------------------------------------------------

/// The **client** of this crate reaches the listener over the network.
///
/// A listener that no client can reach is half a transport.
/// The client is `emuterra_ai::mcp::client`, and this test is the pair: the
/// client's own request against the listener's own answer.
#[test]
fn the_client_reaches_the_listener_over_the_network() {
    let settings = settings_with_listen("ai.mcp.listen = \"127.0.0.1:0\"\n");
    let plan = plan_of(&settings);
    let address = start_listener(
        plan,
        Some("the-right-token".to_string()),
        "auto",
        FakeBridge::new().0,
    );

    let client = emuterra_ai::mcp::client::Client::new(
        &format!("http://{address}"),
        Some("the-right-token".to_string()),
    )
    .expect("the URL of the listener");
    let answer = client
        .send(
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": { "protocolVersion": PROTOCOL_REVISION },
            })
            .to_string(),
        )
        .expect("the listener answers");

    let answer: Value = serde_json::from_str(&answer).expect("the answer is JSON");
    assert_eq!(
        answer["result"]["protocolVersion"], PROTOCOL_REVISION,
        "the protocol version is the server's own: {answer}"
    );
    assert_eq!(
        answer["result"]["serverInfo"]["name"], SERVER_NAME,
        "the server names itself: {answer}"
    );
}

/// The client carries the **bearer token** the store holds — and a wrong
/// token is refused, exactly as it is for the hand-written client above.
#[test]
fn the_client_carries_the_bearer_token() {
    let settings = settings_with_listen("ai.mcp.listen = \"127.0.0.1:0\"\n");
    let plan = plan_of(&settings);
    let address = start_listener(
        plan,
        Some("the-right-token".to_string()),
        "auto",
        FakeBridge::new().0,
    );

    // The right token: the answer is the handshake.
    let client = emuterra_ai::mcp::client::Client::new(
        &format!("http://{address}"),
        Some("the-right-token".to_string()),
    )
    .expect("the URL of the listener");
    let answer = client
        .send(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }).to_string())
        .expect("the listener answers");
    let answer: Value = serde_json::from_str(&answer).expect("the answer is JSON");
    assert!(
        answer["result"]["tools"].is_array(),
        "the tools are listed: {answer}"
    );

    // The wrong token: the listener refuses it, and the client says so.
    let client = emuterra_ai::mcp::client::Client::new(
        &format!("http://{address}"),
        Some("the-wrong-token".to_string()),
    )
    .expect("the URL of the listener");
    let error = client
        .send(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }).to_string())
        .expect_err("the wrong token is refused");
    assert!(
        error.contains("401"),
        "the refusal names the status: {error}"
    );

    // **No token at all** is refused the same way — the loopback is not an
    // open door, and the CLI client that carries the store's token is the
    // one that works.
    let client = emuterra_ai::mcp::client::Client::new(&format!("http://{address}"), None)
        .expect("the URL of the listener");
    let error = client
        .send(&json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" }).to_string())
        .expect_err("no token is refused on the loopback");
    assert!(
        error.contains("401"),
        "the refusal names the status: {error}"
    );
}

// ---------------------------------------------------------------------------
// The connections that do not block one another
// ---------------------------------------------------------------------------

/// An **asker** that holds the confirmation until the test releases it —
/// the window's panel with nobody in front of it yet.
struct BlockingAsker {
    entered: Arc<AtomicBool>,
    release: Arc<(Mutex<bool>, Condvar)>,
}

impl Asker for BlockingAsker {
    fn ask(&self, _request: &AskRequest) -> AskAnswer {
        self.entered.store(true, Ordering::SeqCst);
        let (lock, cvar) = &*self.release;
        let mut released = lock.lock().expect("the lock");
        while !*released {
            released = cvar.wait(released).expect("the lock");
        }
        AskAnswer::Allow
    }
}

/// A **pending confirmation** does not block the other clients.
///
/// One client's tool call waits for the person's answer; a second client's
/// handshake must be answered **while the first is still waiting** — the
/// confirmation is one connection's business and not the whole server's.
#[test]
fn a_pending_confirmation_does_not_block_other_clients() {
    let settings = settings_with_listen("ai.mcp.listen = \"127.0.0.1:0\"\n");
    let plan = plan_of(&settings);
    let listener =
        Listener::bind(&plan, Some("the-right-token".to_string())).expect("the listener binds");
    let address = listener.local_addr().expect("the address").to_string();
    let gate = gate("ask");
    let bridge = FakeBridge::new().0;
    let entered = Arc::new(AtomicBool::new(false));
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let asker = BlockingAsker {
        entered: Arc::clone(&entered),
        release: Arc::clone(&release),
    };
    std::thread::spawn(move || {
        let server = McpServer::new(gate, &bridge).with_asker(&asker);
        let _ = listener.serve(&server);
    });

    // The **first** client: a tool call that asks, and waits.
    let waiting_address = address.clone();
    let waiting = std::thread::spawn(move || {
        post(
            &waiting_address,
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "read_output",
                    "arguments": { "session": "session-1", "lines": 5 },
                },
            })
            .to_string(),
            Some("the-right-token"),
        )
    });

    // Wait until the confirmation is **pending**.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !entered.load(Ordering::SeqCst) {
        assert!(
            Instant::now() < deadline,
            "the confirmation never became pending"
        );
        std::thread::sleep(Duration::from_millis(5));
    }

    // The **second** client: answered while the first one waits.
    let (status, body) = post(
        &address,
        &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }).to_string(),
        Some("the-right-token"),
    );
    assert_eq!(
        status, 200,
        "the second client is answered while a confirmation is pending: {body}"
    );

    // Release the first client: its own answer arrives too.
    {
        let (lock, cvar) = &*release;
        *lock.lock().expect("the lock") = true;
        cvar.notify_all();
    }
    let (status, body) = waiting.join().expect("the waiting client");
    assert_eq!(status, 200, "the confirmed call is answered: {body}");
}

/// A 64 MiB header line **without a newline** is refused with `431` after
/// at most `MAX_HEAD_BYTES + 1` bytes are read — before the line ends
/// (SEC-B-7): the listener answers while the client is still keeping the
/// line open, and does not hold the whole line in memory.
#[test]
fn an_over_long_header_line_is_refused_before_it_ends() {
    let settings = settings_with_listen("ai.mcp.listen = \"127.0.0.1:0\"\n");
    let plan = plan_of(&settings);
    let address = start_listener(
        plan,
        Some("the-right-token".to_string()),
        "auto",
        FakeBridge::new().0,
    );
    let stream = TcpStream::connect(&address).expect("the listener accepts the connection");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("the read timeout is set");
    let mut writer = stream.try_clone().expect("the stream clones");
    let (sent_tx, sent_rx) = std::sync::mpsc::channel();
    let (finished_tx, finished_rx) = std::sync::mpsc::channel();
    let header = format!("GET / HTTP/1.1\r\nHost: {address}\r\nX: ");
    let writer_thread = std::thread::spawn(move || {
        writer
            .write_all(header.as_bytes())
            .expect("the request line is written");
        let chunk = vec![b'a'; 64 * 1024];
        let mut left = 64 * 1024 * 1024usize;
        while left > 0 {
            let n = left.min(chunk.len());
            if writer.write_all(&chunk[..n]).is_err() {
                break;
            }
            left -= n;
        }
        // Keep the connection open until the test has seen the refusal: an
        // unbounded reader would still be waiting for the newline.
        let _ = sent_tx.send(());
        let _ = finished_rx.recv_timeout(Duration::from_secs(10));
        let _ = writer.shutdown(std::net::Shutdown::Write);
    });
    let mut stream = stream;
    let mut buf = [0u8; 256];
    let read = stream
        .read(&mut buf)
        .expect("the refusal is written before the line ends");
    let answer = String::from_utf8_lossy(&buf[..read]).to_string();
    assert!(
        answer.starts_with("HTTP/1.1 431"),
        "the over-long header is refused with 431: {answer}"
    );
    let _ = sent_rx.recv_timeout(Duration::from_secs(10));
    let _ = finished_tx.send(());
    let _ = writer_thread.join();
    // The next request on a fresh connection is still answered.
    let (status, body) = post(
        &address,
        &json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string(),
        Some("the-right-token"),
    );
    assert_eq!(status, 200, "the listener keeps serving: {body}");
}

/// A client that **opens a connection and says nothing** does not hold the
/// listener: the next client is answered at once, and the quiet one is
/// dropped by its own timeout later.
#[test]
fn a_slow_client_does_not_hold_the_listener() {
    let settings = settings_with_listen("ai.mcp.listen = \"127.0.0.1:0\"\n");
    let plan = plan_of(&settings);
    let address = start_listener(
        plan,
        Some("the-right-token".to_string()),
        "auto",
        FakeBridge::new().0,
    );

    // The **quiet** client: a connection, and not one byte on it.
    let _quiet = TcpStream::connect(&address).expect("the connection is accepted");

    // The **next** client is answered without waiting for the quiet one.
    let (status, body) = post(
        &address,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": PROTOCOL_REVISION },
        })
        .to_string(),
        Some("the-right-token"),
    );
    assert_eq!(status, 200, "the quiet client holds nobody: {body}");
}

/// More connections than the server serves at once are **refused** with
/// `503` — a bounded server, not one that a flood of quiet connections can
/// fill without an answer.
#[test]
fn too_many_connections_are_refused() {
    let settings = settings_with_listen("ai.mcp.listen = \"127.0.0.1:0\"\n");
    let plan = plan_of(&settings);
    let address = start_listener(
        plan,
        Some("the-right-token".to_string()),
        "auto",
        FakeBridge::new().0,
    );

    // Fill every slot with a connection that says nothing.
    let mut quiet = Vec::new();
    for _ in 0..MAX_CONCURRENT_CONNECTIONS {
        quiet.push(TcpStream::connect(&address).expect("the connection is accepted"));
    }

    // The next connection is refused — the accept loop has taken the quiet
    // ones by now; a short bounded wait covers the scheduling.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let mut stream = TcpStream::connect(&address).expect("the connection is accepted");
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("the read timeout is set");
        let body = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}";
        let request = format!(
            "POST /mcp HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer the-right-token\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream
            .write_all(request.as_bytes())
            .expect("the request is written");
        let mut answer = String::new();
        match stream.read_to_string(&mut answer) {
            Ok(_) => {
                assert!(
                    answer.starts_with("HTTP/1.1 503"),
                    "the overflow connection is refused with 503: {answer}"
                );
                break;
            }
            Err(_) => {
                assert!(
                    Instant::now() < deadline,
                    "the overflow connection was never answered"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The address, after the process that held it is gone
// ---------------------------------------------------------------------------

/// The port the parent names for its child.
///
/// It is a **fixed** number, not `:0`: the whole question of the row is
/// whether the address one start held is free for the **next** one, and a
/// start that took whatever the system offered proves nothing about the port
/// the person wrote in `ai.mcp.listen`.
const CHILD_PORT_KEY: &str = "EMUTERRA_TEST_MCP_PORT";

/// The word the child says once the listener is up.
const CHILD_READY: &str = "listening";

/// A port of this test's own: the loopback, and a number the machine handed
/// out a moment ago and has not handed to anybody else yet.
fn a_port_of_ones_own() -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("the loopback binds");
    let port = listener.local_addr().expect("the address").port();
    drop(listener);
    port
}

/// The **child**: it binds the address the parent named with the product's own
/// listener, and ends when the parent closes the pipe.
///
/// Nothing here releases the port by hand and nothing here is a stand-in: the
/// listener is moved into `serve`, exactly as `mcp_host::start` moves it into
/// the thread it spawns, and it is the **end of the process** that takes the
/// address away. That is the situation the row asks about — the window has
/// closed, and the port the person named must be there for the next one.
#[test]
#[ignore = "the child half of the address-release test: it runs as a process of its own"]
fn the_child_holds_the_address_until_its_parent_ends_it() {
    let Some(port) = std::env::var(CHILD_PORT_KEY).ok() else {
        eprintln!("the helper runs only as the child of its own test");
        return;
    };
    let settings = settings_with_listen(&format!("ai.mcp.listen = \"127.0.0.1:{port}\"\n"));
    let plan = plan_of(&settings);
    let address = start_listener(
        plan,
        Some("the-child-token".to_string()),
        "auto",
        FakeBridge::new().0,
    );
    println!("{CHILD_READY} {address}");
    std::io::stdout().flush().expect("the line is written");

    // The parent's half of the pipe closing **is** the end of the app. The
    // child returns, the harness ends the process, and the operating system
    // takes back everything the listener held.
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
}

/// Reads the child's `listening <address>` line, with a bound.
///
/// The harness writes its own lines to the same pipe, so the reader takes the
/// first one that starts with the word and ignores the rest.
fn the_address_the_child_named(child: &mut std::process::Child) -> String {
    let stdout = child
        .stdout
        .take()
        .expect("the child's standard output is a pipe");
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = std::io::BufReader::new(stdout);
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap_or(0) > 0 {
            let _ = sender.send(line.trim().to_string());
            line.clear();
        }
    });
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let waited = deadline.saturating_duration_since(Instant::now());
        assert!(
            !waited.is_zero(),
            "the child never said it was listening on the address it was given"
        );
        let Ok(line) = receiver.recv_timeout(waited) else {
            continue;
        };
        if let Some(address) = line.strip_prefix(&format!("{CHILD_READY} ")) {
            return address.to_string();
        }
    }
}

/// The address a Windows process listened **and served** on is free again once
/// that process is gone — and the next start takes the very same number.
///
/// **What this proves, and what it does not.** Both binds are the product's own
/// `Listener::bind`, the request is a real HTTP round trip that the child
/// answers over the loopback, and the release is a **process exit** — not a
/// `drop` inside a live process, which would prove the less interesting half.
/// The loop runs it twice on one port, because the row's claim is about the
/// restart, and one clean turn could be luck. What is **not** proved here is
/// the window's own shutdown order and the `-D` listener on the panel: those are
/// the `presented` half this row still names.
#[test]
fn the_address_is_free_again_after_the_process_that_held_it_exits() {
    let port = a_port_of_ones_own();
    let plan_of_the_address = || {
        let settings = settings_with_listen(&format!(
            "ai.mcp.listen = \"127.0.0.1:{port}\"
"
        ));
        plan_of(&settings)
    };

    for generation in 1..=2 {
        let mut child = Command::new(std::env::current_exe().expect("this test binary"))
            .args([
                "mcp_listen::the_child_holds_the_address_until_its_parent_ends_it",
                "--exact",
                "--ignored",
                "--nocapture",
            ])
            .env(CHILD_PORT_KEY, port.to_string())
            .env("NO_COLOR", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the child starts");

        let address = the_address_the_child_named(&mut child);
        assert_eq!(
            address,
            format!("127.0.0.1:{port}"),
            "generation {generation}: the child bound the address it was handed"
        );

        // The address is the child's, and it **answers**: the same handshake the
        // person's own MCP client sends.
        let (status, body) = post(
            &address,
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": { "protocolVersion": PROTOCOL_REVISION },
            })
            .to_string(),
            Some("the-child-token"),
        );
        assert_eq!(status, 200, "generation {generation} answers: {body}");

        // While that process lives, the number is **taken** — the control that
        // makes the bind below worth something.
        let refused = Listener::bind(&plan_of_the_address(), Some("the-child-token".to_string()));
        assert!(
            refused.is_err(),
            "generation {generation}: the address was free while its process still ran"
        );

        // The app ends: the child's input closes, its process leaves, and the
        // connection this request just used goes with it.
        drop(child.stdin.take());
        let ended = child.wait().expect("the child finishes");
        assert!(
            ended.success(),
            "the child of generation {generation} ended badly: {ended}"
        );

        // And the next start takes **the same number**, with the product's own
        // bind — the second turn of the loop is the restart the row is about.
        let reborn = Listener::bind(&plan_of_the_address(), Some("the-child-token".to_string()))
            .unwrap_or_else(|reason| {
                panic!(
                    "generation {generation}: `127.0.0.1:{port}` was not given back by the                      process that served on it: {reason}"
                )
            });
        assert_eq!(
            reborn.local_addr().expect("the bound address").port(),
            port,
            "the address came back under the number the settings name"
        );
        drop(reborn);
    }
}
