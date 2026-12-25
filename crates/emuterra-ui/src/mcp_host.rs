//! The **MCP server over the network**, hosted by the window.
//!
//! ## Who hosts it
//!
//! **The window.** The server answers questions about the window's own
//! sessions, and the window is the program that holds them. A second
//! program — the MCP client — reaches it over the network, and the tools are
//! answered by the **window** over the IPC protocol, exactly as they are when
//! the server speaks over stdio (`emt mcp --stdio`): the same
//! [`WindowBridge`], the same gate and the same confirmation panel.
//!
//! ## When it is on
//!
//! The **settings** decide, and the reader is
//! [`emuterra_ai::mcp::listen::plan`]:
//!
//! * `ai.mcp.transport = "listen"` — the network transport;
//! * `ai.mcp.listen` — the address, and an **empty** address is **off**
//!   (the state the product is in today);
//! * `ai.mcp.allow_remote` — the explicit opt-in for an address that is
//!   **not** the loopback, which also needs a bearer token.
//!
//! ## The token
//!
//! **Every** bind needs a bearer token — the loopback too, because a web
//! page in a browser reaches `127.0.0.1` as easily as any other address.
//! The token is **generated per install** and kept in the **credential
//! store** — never in the settings file, which `config list` prints. The
//! token is a secret and it is not printed here either: the window says
//! that it is listening and where, and the token is read from the store by
//! the program that needs it.

use std::sync::{Arc, RwLock};

use emuterra_ai::audit::AuditWriter;
use emuterra_ai::mcp::listen::{self, Listener};
use emuterra_ai::mcp::window::WindowBridge;
use emuterra_ai::mcp::{McpServer, SystemClock};
use emuterra_ai::permission::PermissionSettings;
use emuterra_secrets::SecretStore;
use emuterra_session::settings::Settings;

/// The address the window's MCP server is listening on.
///
/// A `RwLock` and not an argument: the server is started **once**, when the
/// window starts, and the strip reads the address on every frame. The
/// window has one MCP server and one strip, and a value that both read is
/// not a value that has to be copied into both.
static LISTENING: RwLock<Option<String>> = RwLock::new(None);

/// The address the window's MCP server is listening on — `None` when it is
/// not listening.
///
/// This is what the **status strip** shows: the window is listening, and
/// where.
/// The permission level the status strip warns about, when the assistant may
/// act without asking (`auto`, `auto-all`, `auto-all-destructive`).
static WARNING_LEVEL: RwLock<Option<&'static str>> = RwLock::new(None);

/// The gate and the command rules in force, as the settings last said them.
/// The listener's server asks for them before every call, so a change made in
/// the Settings page reaches it without a restart.
static LIVE_GATE: RwLock<Option<(PermissionSettings, emuterra_ai::command_rules::RuleSet)>> =
    RwLock::new(None);

/// The gate and rules the settings last set, if any were set.
fn live_gate() -> Option<(PermissionSettings, emuterra_ai::command_rules::RuleSet)> {
    LIVE_GATE.read().ok().and_then(|held| held.clone())
}

/// **A settings write reaches the running server**: the gate and the command
/// rules the listener decides with are replaced, and the status strip names the
/// new level. Call it after a write to an `ai.*` key.
pub fn refresh(settings: &Settings) -> Vec<String> {
    if let Ok(mut held) = LIVE_GATE.write() {
        *held = Some((
            PermissionSettings::from_settings(settings),
            emuterra_ai::command_rules::RuleSet::from_settings(settings),
        ));
    }
    announce(settings)
}

/// The level the strip names, if one is in force.
pub fn warning_level() -> Option<&'static str> {
    WARNING_LEVEL.read().ok().and_then(|level| *level)
}

/// **The start-up warning**: when the level of `ai.permission` (or of a
/// `ai.mcp.host_permission` entry) lets the assistant act without asking, the
/// full sentence goes to the log and the strip names the level for as long as
/// the window runs. Returns the sentences written.
pub fn announce(settings: &Settings) -> Vec<String> {
    if !settings.bool_or_default("ai.mcp.enabled") {
        if let Ok(mut level) = WARNING_LEVEL.write() {
            *level = None;
        }
        return Vec::new();
    }
    let gate = PermissionSettings::from_settings(settings);
    let warnings = gate.startup_warnings();
    for warning in &warnings {
        eprintln!("{warning}");
    }
    let levels =
        std::iter::once(gate.permission).chain(gate.host_permission.iter().filter_map(|entry| {
            entry
                .rsplit_once('=')
                .and_then(|(_, level)| emuterra_ai::permission::Permission::from_name(level.trim()))
        }));
    // The strongest level in force names the strip.
    let strongest = levels
        .filter_map(|level| match level {
            emuterra_ai::permission::Permission::Auto => Some((1, level.as_str())),
            emuterra_ai::permission::Permission::AutoAll => Some((2, level.as_str())),
            emuterra_ai::permission::Permission::AutoAllDestructive => Some((3, level.as_str())),
            _ => None,
        })
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, name)| name);
    if let Ok(mut level) = WARNING_LEVEL.write() {
        *level = strongest;
    }
    warnings
}

pub fn listening() -> Option<String> {
    LISTENING.read().ok().and_then(|address| address.clone())
}

/// Starts the window's MCP server, if the settings ask for one.
///
/// Returns the address it bound, or `None` when there is no server to start
/// (the transport is not `listen`, the address is empty) or when it could
/// not be started (the reason is printed — the window says why it is not
/// listening, because a person who asked for a listener and got silence has
/// no way to tell a refusal from a fault).
pub fn start(settings: &Settings, store: Arc<dyn SecretStore>) -> Option<String> {
    let plan = match listen::plan(settings) {
        Ok(Some(plan)) => plan,
        Ok(None) => return None,
        Err(reason) => {
            eprintln!("the MCP server is not listening: {reason}");
            return None;
        }
    };

    // The **token**: every bind needs one — the loopback too, because a web
    // page reaches it as easily as any other address. It is generated per
    // install and kept in the credential store, so the next start finds the
    // same token and the clients that were told it still work.
    let token = match listen::ensure_token(store.as_ref()) {
        Ok(token) => Some(token),
        Err(reason) => {
            eprintln!("the MCP server is not listening: {reason}");
            return None;
        }
    };

    let listener = match Listener::bind(&plan, token) {
        Ok(listener) => listener,
        Err(reason) => {
            eprintln!("the MCP server is not listening: {reason}");
            return None;
        }
    };
    let address = match listener.local_addr() {
        Ok(address) => address.to_string(),
        Err(error) => {
            eprintln!("the MCP server is not listening: {error}");
            return None;
        }
    };

    // **The window is the program** the tools are answered by, and it is
    // reached over the IPC protocol — the same bridge, the same gate and the
    // same confirmation panel that the stdio server uses.
    let bridge = WindowBridge::from_settings(settings);
    let gate = PermissionSettings::from_settings(settings);
    let rules = emuterra_ai::command_rules::RuleSet::from_settings(settings);
    if let Ok(mut held) = LIVE_GATE.write() {
        *held = Some((gate.clone(), rules.clone()));
    }
    let audit = AuditWriter::from_settings(
        emuterra_session::Paths::resolve().ai_audit_file(settings),
        settings,
    );
    let profile = emuterra_ai::AiSettings::from_settings(settings).profile;
    let clock = SystemClock;
    let redactor = emuterra_ai::redact::Redactor::from_settings(settings);
    std::thread::spawn(move || {
        let server = McpServer::new(gate, &bridge)
            .with_asker(&bridge)
            .with_rules(rules)
            .with_redactor(redactor)
            .with_gate_source(Box::new(live_gate))
            .with_audit(&audit, &clock)
            .with_profile(profile);
        let _ = listener.serve(&server);
    });

    if let Ok(mut listening) = LISTENING.write() {
        *listening = Some(address.clone());
    }
    Some(address)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The strip level and the live gate are process-wide: the tests that
    /// write them take turns.
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn settings(text: &str) -> Settings {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, text).expect("the settings file");
        Settings::load(&path).expect("the settings")
    }

    /// The levels that act without asking warn in the log and name themselves
    /// on the status strip; the others leave the strip alone.
    /// A settings write reaches the running server's gate and the strip.
    #[test]
    fn a_write_replaces_the_live_gate_and_the_strip_level() {
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        refresh(&settings("ai.permission = \"ask\"\n"));
        let (gate, _) = live_gate().expect("a gate is held");
        assert_eq!(gate.permission.as_str(), "ask");
        assert_eq!(warning_level(), None);
        refresh(&settings(
            "ai.permission = \"auto-all\"\nai.mcp.rules.deny = [\"frobnicate\"]\n",
        ));
        let (gate, rules) = live_gate().expect("a gate is held");
        assert_eq!(gate.permission.as_str(), "auto-all");
        assert_eq!(warning_level(), Some("auto-all"));
        assert_eq!(
            rules,
            emuterra_ai::command_rules::RuleSet::from_settings(&settings(
                "ai.mcp.rules.deny = [\"frobnicate\"]\n"
            ))
        );
    }

    #[test]
    fn the_strip_and_the_log_name_a_level_that_acts_unasked() {
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let facts = || crate::chrome::status_facts(&Default::default());
        let named = |level: &str| {
            facts().iter().any(|fact| {
                matches!(fact, crate::chrome::StatusFact::Message(m)
                    if m.contains(level) && m.contains("MCP"))
            })
        };
        for (level, warns, strip) in [
            ("ask", 0, None),
            ("auto-nondestructive", 0, None),
            ("auto", 1, Some("auto")),
            ("auto-all", 1, Some("auto-all")),
            ("auto-all-destructive", 1, Some("auto-all-destructive")),
        ] {
            let warnings = announce(&settings(&format!("ai.permission = \"{level}\"\n")));
            assert_eq!(warnings.len(), warns, "{level}");
            assert_eq!(warning_level(), strip, "{level}");
            if let Some(strip) = strip {
                assert!(named(strip), "the strip names {strip}");
            }
        }
        // A host entry that is stronger than the general level names the strip.
        announce(&settings(
            "ai.permission = \"ask\"\nai.mcp.host_permission = [\"web-1=auto-all\"]\n",
        ));
        assert_eq!(warning_level(), Some("auto-all"));
        // The MCP server off: no warning.
        assert!(announce(&settings(
            "ai.permission = \"auto-all\"\nai.mcp.enabled = false\n"
        ))
        .is_empty());
        announce(&settings(""));
        assert_eq!(warning_level(), None);
    }
}
