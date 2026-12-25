//! `emt mcp --stdio` — the MCP server over the process's own streams.
//!
//! The **library** is `emuterra_ai::mcp`: JSON-RPC 2.0, the four methods, the
//! thirteen tools and the three resources, and the permission gate in front of
//! every call. This module is the **command** — the thin half that reads the
//! settings, builds the window bridge, opens the audit log and hands the
//! process's standard input and output to [`emuterra_ai::mcp::McpServer`].
//!
//! ## Why stdio and no socket
//!
//! The flag `--stdio` is required so that a person who typed `emt mcp`
//! without it gets the parser's usage fault instead of a server that waits on
//! a terminal.
//!
//! ## The window is over the socket
//!
//! The CLI is not the window. A tool that needs a live session is answered by
//! the **program**, over the IPC protocol: [`WindowBridge`] is the bridge, and
//! with no window there the transport's timeout answers "no window is running"
//! and not a hang. A process started from a shell with no window running
//! therefore refuses every session tool with that sentence.
//!
//! [`WindowBridge`]: emuterra_ai::mcp::window::WindowBridge
//!
//! ## The audit and the gate are the product's own
//!
//! The gate is [`PermissionSettings::from_settings`] — the same function the
//! window's panel and the library use, and not a second copy of the rules.
//! The audit is [`AuditWriter::from_settings`] at the path the paths resolve
//! (`ai.audit_path`, or the log directory's file). **Nothing is printed on
//! stderr but fault messages**: stdout is the protocol, and a note on stderr
//! would be noise in the client's own log.

use crate::{Ctx, EXIT_CONFIG, EXIT_GENERAL, EXIT_OK, EXIT_USAGE};
use emuterra_ai::audit::AuditWriter;
use emuterra_ai::mcp::{self, SystemClock};
use emuterra_ai::permission::PermissionSettings;
use std::io::BufReader;
use std::sync::Arc;

/// The command — reads the settings, opens the audit, and serves until the
/// peer closes its half of the pipe.
pub fn run(ctx: &Ctx) -> u8 {
    let settings = match ctx.settings() {
        Ok(settings) => settings,
        Err(e) => {
            eprintln!("✗ {e}");
            return EXIT_CONFIG;
        }
    };

    // **Whether the server may run at all** — `ai.mcp.enabled` and
    // `ai.mcp.transport` are read here, before the first byte of the
    // protocol: a server that started and then refused every call would be a
    // server that was never really on.
    if let Err(reason) = mcp::start_decision(&settings) {
        eprintln!("✗ {reason}");
        return EXIT_CONFIG;
    }

    let gate = PermissionSettings::from_settings(&settings);
    // The levels that let commands run unasked warn at start-up (on stderr:
    // stdout is the protocol's).
    for warning in gate.startup_warnings() {
        eprintln!("! {warning}");
    }
    let rules = emuterra_ai::command_rules::RuleSet::from_settings(&settings);
    let ai = emuterra_ai::AiSettings::from_settings(&settings);
    let audit_path = emuterra_session::Paths::resolve().ai_audit_file(&settings);
    let audit = AuditWriter::from_settings(audit_path, &settings);
    let clock = SystemClock;

    // **The window is over the socket**: a tool that needs a live session
    // asks the running window over `emuterra-ipc`, and with no window there
    // the answer is the refusal "no window is running" and not a hang. The
    // bridge owns no thread and opens no port; it is the MCP server's own
    // connection, made when a tool is called.
    let bridge = mcp::window::WindowBridge::from_settings(&settings);
    let server = mcp::McpServer::new(gate, &bridge)
        // The **person** the gate asks: the window's own confirmation
        // panel, over the same bridge. An `Execute` tool's handler asks
        // with the exact text (`send_input`), and the bridge's
        // `confirms_before_acting` keeps the gate from putting a second,
        // generic question in front of it.
        .with_asker(&bridge)
        .with_rules(rules)
        .with_redactor(emuterra_ai::redact::Redactor::from_settings(&settings))
        // The gate and the command rules follow the settings **file** on every
        // call: a level changed after this process started is in force on the
        // next call. A file that cannot be read now keeps the last good gate.
        .with_gate_source(Box::new(|| {
            let settings = ctx.settings().ok()?;
            Some((
                PermissionSettings::from_settings(&settings),
                emuterra_ai::command_rules::RuleSet::from_settings(&settings),
            ))
        }))
        .with_audit(&audit, &clock)
        .with_profile(ai.profile);

    // The **process's** streams and not `std::io::stdin()`/`stdout()` behind
    // a lock: the server reads a line, writes a line and flushes it, and the
    // peer is another program waiting for that line. A `BufReader` over the
    // locked input is the one buffering in the path; the output is the
    // `StdoutLock` the server writes through, and `write_frame` flushes it.
    let stdin = std::io::stdin();
    let mut reader = BufReader::new(stdin.lock());
    let stdout = std::io::stdout();
    let mut writer = stdout.lock();

    match server.serve(&mut reader, &mut writer) {
        Ok(()) => EXIT_OK,
        // The peer closed the pipe and the read failed: the client is gone,
        // and there is no one to say it to. The code is the general error
        // because an I/O failure on the process's own streams is a failure
        // and not a refusal of the settings.
        Err(e) => {
            eprintln!(
                "✗ {}",
                crate::i18n::t_with("cmd.mcp.no-streams", &[("why", &e.to_string())])
            );
            EXIT_GENERAL
        }
    }
}

// ---------------------------------------------------------------------------
// The client — the other half of the network transport
// ---------------------------------------------------------------------------

/// The **client** of the network MCP server: `emt mcp --url URL`.
///
/// ## What it does
///
/// It sends **one** JSON-RPC message to the listener and prints the answer.
/// The message is the method the `--method` flag names (`initialize` by
/// default) with the `--params` flag's JSON, if there is one.
///
/// ## The token
///
/// The bearer token comes from the **credential store** — the same store the
/// listener took it from, in the AI's own namespace. It is **never** printed
/// and never taken from the command line: a token on `argv` is in the shell's
/// history and in `ps` output.
///
/// A store that holds **no** token means the listener has not generated one
/// yet (it generates one per install when it starts): the client sends no
/// `Authorization` header, and the listener — which needs a token on every
/// bind, the loopback too — answers "401". A store that cannot be **read**
/// is a note and not a refusal: the client goes on without a token, and the
/// "401" says more than a refusal before the request was sent.
///
/// ## Why the command line could not do this before
///
/// Because the network transport was half a transport: the window could
/// start the listener and the command line could not reach it. This is the
/// client side, and it is the same protocol the stdio server speaks.
pub fn run_client(
    ctx: &Ctx,
    url: &str,
    method: Option<&str>,
    params: Option<&str>,
    stdin: bool,
) -> u8 {
    // The **token**: the AI's own store, opened the way every other command
    // opens it (the choice is the product's, not this command's). `--stdin`
    // lets the vault's master password come from a pipe, the same way the
    // other vault-reading commands take it — a script that runs the client
    // against a vault-backed store has no terminal to type it at.
    let unlocker: Arc<dyn emuterra_secrets::VaultUnlocker> =
        Arc::new(crate::store::TtyUnlocker::from_stdin_with(stdin));
    let selected = crate::store::selected(ctx, Arc::clone(&unlocker));
    let selection = emuterra_secrets::backend::Selection {
        backend: selected.backend,
        note: selected.note.clone(),
    };
    let store = emuterra_ai::AiStore::open(&selection, &crate::store::vault_path(ctx), unlocker);
    // The store is **unlocked** before the token is read: the vault asks for
    // its master password (`--stdin` pipes it), the keyring needs nothing. A
    // store that cannot be opened holds no readable token — the client says so
    // and goes on **without** one, the same as a read fault.
    let token = match store
        .store()
        .prepare()
        .map_err(|error| error.to_string())
        .and_then(|()| mcp::listen::stored_token(store.store().as_ref()))
    {
        Ok(token) => token,
        Err(reason) => {
            eprintln!(
                "{}",
                crate::i18n::t_with("cmd.mcp.no-token", &[("why", &reason)])
            );
            None
        }
    };

    let client = match mcp::client::Client::new(url, token) {
        Ok(client) => client,
        Err(reason) => {
            eprintln!("✗ {reason}");
            return EXIT_USAGE;
        }
    };

    // The **message**: the method the flag names, with the params the flag
    // carries. A params that is not JSON is a usage fault and is refused
    // before anything is sent.
    let method = method.unwrap_or("initialize");
    let mut message = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": method,
    });
    if let Some(params) = params {
        let value: serde_json::Value = match serde_json::from_str(params) {
            Ok(value) => value,
            Err(error) => {
                eprintln!(
                    "✗ {}",
                    crate::i18n::t_with("cmd.mcp.bad-params", &[("why", &error.to_string())])
                );
                return EXIT_USAGE;
            }
        };
        message["params"] = value;
    } else if method == "initialize" {
        // The handshake carries the revision this build speaks and the name
        // of the client — the same shape the stdio server's own test sends.
        message["params"] = serde_json::json!({
            "protocolVersion": mcp::protocol::PROTOCOL_REVISION,
            "capabilities": {},
            "clientInfo": { "name": "emuterra-cli", "version": env!("CARGO_PKG_VERSION") },
        });
    }

    match client.send(&message.to_string()) {
        Ok(answer) => {
            if answer.is_empty() {
                // A **notification** is answered with nothing, and a client
                // that printed an empty line would look like a fault.
                return EXIT_OK;
            }
            println!("{answer}");
            EXIT_OK
        }
        Err(reason) => {
            eprintln!("✗ {reason}");
            EXIT_GENERAL
        }
    }
}
