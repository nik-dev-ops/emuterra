//! `emt mcp --stdio` — the MCP server as a **process**.
//!
//! ## What is proved here
//!
//! 1. **The binary speaks the protocol on its own streams.** A JSON-RPC
//!    `initialize` written to standard input is answered on standard output,
//!    and the request's `id` comes back with it.
//! 2. **The answer names the protocol revision the library names** — the
//!    test does not copy the revision, it asks `emuterra_ai::mcp` for it, so a
//!    new revision is one edit and not two.
//! 3. **Nothing but the answer is on the streams.** Standard error holds no
//!    fault when the server is healthy, and standard output holds exactly one
//!    frame.
//! 4. **The process ends when its peer closes the pipe** — a server that kept
//!    waiting would make this test hang, and a hang is a failure.
//!
//! ## What it does not prove
//!
//! The library's four methods, the thirteen tools, the gate and the audit are
//! `emuterra_ai`'s own tests. This test is the **half the CLI owns**: that
//! `run` reads the settings, starts the library and hands it the process's
//! real stdin and stdout.
//!
//! The settings are a temporary configuration directory and the ssh config is
//! the gallery's deliberate non-config, so the test never reads the machine's
//! own files. No host is contacted: the handshake is a local pipe.

#![cfg(feature = "ai")]

use std::io::Write;
use std::process::Stdio;

use emuterra_ai::mcp::protocol::PROTOCOL_REVISION;

/// The master password of the test's **temporary** vault — never the machine's
/// own credential store.
const MASTER: &str = "master-of-the-mcp-test";

/// An unlocker that answers with the test's master password, so the fixture
/// can create the temporary vault and the command line can open it.
struct FixedMaster(&'static str);

impl emuterra_secrets::VaultUnlocker for FixedMaster {
    fn ask(
        &self,
        _path: &std::path::Path,
        _what: emuterra_secrets::Ask,
        _last_error: Option<&str>,
    ) -> Result<emuterra_secrets::UnlockAnswer, String> {
        Ok(emuterra_secrets::UnlockAnswer {
            master: emuterra_secrets::Secret::new(self.0.to_string()),
            repeat: Some(emuterra_secrets::Secret::new(self.0.to_string())),
        })
    }
}

/// The **initialize** handshake, as a client writes it.
#[test]
fn mcp_stdio_answers_initialize_as_a_process() {
    let home = tempfile::TempDir::new().expect("a temporary directory");
    let mut child = crate::test_profile::cli()
        .args(["mcp", "--stdio"])
        .arg("--ssh-config")
        .arg(gallery_config())
        .env("NO_COLOR", "1")
        .env("XDG_CONFIG_HOME", home.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("emuterra starts");

    let request = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": PROTOCOL_REVISION,
            "capabilities": {},
            "clientInfo": { "name": "the-cli-test", "version": "0.0.0" }
        }
    });
    child
        .stdin
        .as_mut()
        .expect("the pipe is open")
        .write_all(format!("{request}\n").as_bytes())
        .expect("the request is written");
    // The peer closes its half: the server must answer the request it has and
    // then end, and not wait for a byte that will never come.
    drop(child.stdin.take());

    let output = child.wait_with_output().expect("emuterra ends");
    let text = String::from_utf8_lossy(&output.stdout);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(0),
        "the server ended cleanly: {text}{errors}"
    );

    let frames: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert_eq!(
        frames.len(),
        1,
        "exactly one answer on standard output: {text}"
    );
    let answer: serde_json::Value = serde_json::from_str(frames[0]).expect("the answer is JSON");
    assert_eq!(answer["jsonrpc"], "2.0");
    assert_eq!(answer["id"], 1, "the request's own id comes back");
    assert_eq!(
        answer["result"]["protocolVersion"], PROTOCOL_REVISION,
        "the library's revision is the answer's"
    );
    assert!(
        answer["result"]["capabilities"]["tools"].is_object(),
        "the handshake names the tools capability: {answer}"
    );
    assert!(
        errors.is_empty(),
        "a healthy server writes no fault: {errors}"
    );
}

/// The path of the gallery's deliberate non-config, so that the process never
/// reads a real ssh config.
fn gallery_config() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("ci")
        .join("fixtures")
        .join("demo")
        .join("no-such-config")
}

// ---------------------------------------------------------------------------
// The client — the command line reaches the network listener
// ---------------------------------------------------------------------------

/// A program that answers nothing — the client only asks for the **tool
/// list**, and that needs no window.
struct NoWindow;

impl emuterra_ai::mcp::tools::Bridge for NoWindow {
    fn list_sessions(&self) -> Result<String, emuterra_ai::mcp::tools::BridgeError> {
        Err(emuterra_ai::mcp::tools::BridgeError::NoWindow)
    }
    fn list_hosts(&self) -> Result<String, emuterra_ai::mcp::tools::BridgeError> {
        Err(emuterra_ai::mcp::tools::BridgeError::NoWindow)
    }
    fn list_tunnels(&self) -> Result<String, emuterra_ai::mcp::tools::BridgeError> {
        Err(emuterra_ai::mcp::tools::BridgeError::NoWindow)
    }
    fn download_file(
        &self,
        _session: &str,
        _remote_path: &str,
        _local_path: &str,
    ) -> Result<String, emuterra_ai::mcp::tools::BridgeError> {
        Err(emuterra_ai::mcp::tools::BridgeError::NoWindow)
    }
    fn upload_file(
        &self,
        _session: &str,
        _local_path: &str,
        _remote_path: &str,
    ) -> Result<String, emuterra_ai::mcp::tools::BridgeError> {
        Err(emuterra_ai::mcp::tools::BridgeError::NoWindow)
    }
    fn run_command(
        &self,
        _host: &str,
        _command: &str,
    ) -> Result<String, emuterra_ai::mcp::tools::BridgeError> {
        Err(emuterra_ai::mcp::tools::BridgeError::NoWindow)
    }
    fn read_output(
        &self,
        _session: &str,
        _lines: i64,
    ) -> Result<String, emuterra_ai::mcp::tools::BridgeError> {
        Err(emuterra_ai::mcp::tools::BridgeError::NoWindow)
    }
    fn search_output(
        &self,
        _session: &str,
        _pattern: &str,
    ) -> Result<String, emuterra_ai::mcp::tools::BridgeError> {
        Err(emuterra_ai::mcp::tools::BridgeError::NoWindow)
    }
    fn wait_output(
        &self,
        _session: &str,
        _pattern: Option<&str>,
        _quiet_ms: Option<u64>,
        _timeout_ms: Option<u64>,
    ) -> Result<String, emuterra_ai::mcp::tools::BridgeError> {
        Err(emuterra_ai::mcp::tools::BridgeError::NoWindow)
    }
    fn list_files(
        &self,
        _session: &str,
        _path: &str,
    ) -> Result<String, emuterra_ai::mcp::tools::BridgeError> {
        Err(emuterra_ai::mcp::tools::BridgeError::NoWindow)
    }
    fn run_in_session(
        &self,
        _session: &str,
        _command: &str,
        _timeout_ms: Option<u64>,
    ) -> Result<String, emuterra_ai::mcp::tools::BridgeError> {
        Err(emuterra_ai::mcp::tools::BridgeError::NoWindow)
    }
    fn open_session(&self, _host: &str) -> Result<String, emuterra_ai::mcp::tools::BridgeError> {
        Err(emuterra_ai::mcp::tools::BridgeError::NoWindow)
    }
    fn close_session(
        &self,
        _session: &str,
    ) -> Result<String, emuterra_ai::mcp::tools::BridgeError> {
        Err(emuterra_ai::mcp::tools::BridgeError::NoWindow)
    }
    fn send_input(
        &self,
        _session: &str,
        _input: &str,
    ) -> Result<String, emuterra_ai::mcp::tools::BridgeError> {
        Err(emuterra_ai::mcp::tools::BridgeError::NoWindow)
    }
}

/// The **client** of the command line reaches the **listener** over the
/// network.
///
/// The window starts the listener, and the command line has to reach it. Here the listener is raised in this process and the command
/// line — a **separate process** — talks to it over the loopback.
#[test]
fn the_mcp_client_reaches_the_listener_over_the_network() {
    let home = tempfile::TempDir::new().expect("a temporary directory");
    let settings_path = home.path().join("settings.toml");
    std::fs::write(
        &settings_path,
        "ai.mcp.transport = \"listen\"\nai.mcp.listen = \"127.0.0.1:0\"\nsecrets.backend = \"vault\"\n",
    )
    .expect("the settings are written");
    let settings =
        emuterra_session::Settings::load(&settings_path).expect("the file is a settings file");
    let plan = emuterra_ai::mcp::listen::plan(&settings)
        .expect("the plan is a plan")
        .expect("the plan is not empty");

    // The bearer token lives in the **vault of this temporary directory** —
    // the same store the command line reads. The listener writes it
    // (`ensure_token`) and the client reads it (`stored_token`); the test never
    // touches the machine's own credential store.
    let vault_path = home.path().join("vault.dat");
    let selection = emuterra_secrets::Selection {
        backend: emuterra_secrets::Backend::Vault,
        note: None,
    };
    let store = emuterra_secrets::open_store(
        &selection,
        emuterra_ai::SERVICE_AI,
        &vault_path,
        std::sync::Arc::new(FixedMaster(MASTER)),
    );
    store
        .prepare()
        .expect("the temporary vault is created and unlocked");
    let token = emuterra_ai::mcp::listen::ensure_token(store.as_ref())
        .expect("the bearer token is generated and stored");
    let listener =
        emuterra_ai::mcp::listen::Listener::bind(&plan, Some(token)).expect("the listener binds");
    let address = listener.local_addr().expect("the address").to_string();
    let gate = emuterra_ai::permission::PermissionSettings::from_settings(&settings);
    std::thread::spawn(move || {
        let server = emuterra_ai::mcp::McpServer::new(gate, &NoWindow);
        let _ = listener.serve(&server);
    });

    let mut child = crate::test_profile::cli()
        .args([
            "mcp",
            "--url",
            &format!("http://{address}"),
            "--method",
            "tools/list",
        ])
        .arg("--ssh-config")
        .arg(gallery_config())
        .arg("--config")
        .arg(&settings_path)
        .arg("--vault")
        .arg(&vault_path)
        .arg("--stdin")
        .env("NO_COLOR", "1")
        .env("XDG_CONFIG_HOME", home.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("emuterra starts");
    // The vault's master password, piped the way `--stdin` says.
    child
        .stdin
        .take()
        .expect("the child's stdin is a pipe")
        .write_all(format!("{MASTER}\n").as_bytes())
        .expect("the master password is piped");
    let output = child.wait_with_output().expect("emuterra ends");

    let text = String::from_utf8_lossy(&output.stdout);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(0),
        "the client ended well: {text}{errors}"
    );
    let answer: serde_json::Value = serde_json::from_str(text.trim()).expect("the answer is JSON");
    let tools = answer["result"]["tools"]
        .as_array()
        .expect("the answer carries the tools");
    assert_eq!(tools.len(), 17, "the seventeen tools are listed: {text}");
    assert!(
        tools.iter().any(|tool| tool["name"] == "list_sessions"),
        "the list names a tool: {text}"
    );
}

/// The command needs a **transport**: neither `--stdio` nor `--url` is a
/// server that waits on a terminal.
#[test]
fn the_mcp_command_without_a_transport_is_a_usage_fault() {
    let home = tempfile::TempDir::new().expect("a temporary directory");
    let output = crate::test_profile::cli()
        .arg("mcp")
        .arg("--ssh-config")
        .arg(gallery_config())
        .env("NO_COLOR", "1")
        .env("XDG_CONFIG_HOME", home.path())
        .stdin(Stdio::null())
        .output()
        .expect("emuterra starts");
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "a usage fault: {errors}");
    assert!(
        errors.contains("--url"),
        "the sentence says what to do: {errors}"
    );
}

/// **The stdio server follows the settings file.** A tool denied in the file
/// after the process started is refused on the next call, and a file that
/// cannot be read keeps the last good gate (it never falls to a looser one).
#[test]
fn mcp_stdio_follows_the_settings_file_while_it_runs() {
    use std::io::{BufRead, BufReader};

    let home = tempfile::TempDir::new().expect("a temporary directory");
    let config = home.path().join("settings.toml");
    std::fs::write(&config, "ai.mcp.deny = []\n").expect("the settings file");
    let mut child = crate::test_profile::cli()
        .args(["mcp", "--stdio"])
        .arg("--ssh-config")
        .arg(gallery_config())
        .arg("--config")
        .arg(&config)
        .env("NO_COLOR", "1")
        .env("XDG_CONFIG_HOME", home.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("emuterra starts");
    let mut stdin = child.stdin.take().expect("the pipe is open");
    let mut stdout = BufReader::new(child.stdout.take().expect("the pipe is open"));
    let mut call = |id: u32| -> String {
        let request = serde_json::json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": "list_sessions", "arguments": {}}
        });
        writeln!(stdin, "{request}").expect("the request is written");
        stdin.flush().expect("the request is flushed");
        let mut line = String::new();
        stdout.read_line(&mut line).expect("an answer");
        line
    };

    let first = call(1);
    assert!(
        !first.contains("ai.mcp.deny"),
        "not denied at the start: {first}"
    );
    std::fs::write(&config, "ai.mcp.deny = [\"list_sessions\"]\n").expect("the settings file");
    let second = call(2);
    assert!(
        second.contains("ai.mcp.deny"),
        "denied by the file written after the start: {second}"
    );
    // An unreadable file: the last good gate stays.
    std::fs::write(&config, "this is = = not toml [\n").expect("the settings file");
    let third = call(3);
    assert!(
        third.contains("ai.mcp.deny"),
        "the last good gate is kept: {third}"
    );
    drop(stdin);
    let _ = child.wait();
}
