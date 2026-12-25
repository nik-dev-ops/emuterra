//! The **forwards of a session** — the config's directives and the command
//! line's flags.
//!
//! ## Why this module exists
//!
//! Because `emt ssh` and `emt exec` are **two commands with one
//! rule**, and the rule is the product's: a forward that a session asks for
//! runs **for the life of the session**, it is bound by the **same** bind
//! rules as the panel's tunnels, and its host is trusted and asked for
//! **exactly** like the session's host.
//!
//! So the reading of the two spellings, the check of the bind and the
//! starting of the runtime live **here**, and the two commands call them.

use std::path::Path;
use std::sync::Arc;

use emuterra_core::forwards::{Forward, SessionForwards};
use emuterra_core::target::TargetProvider;
use emuterra_secrets::SecretStore;
use emuterra_session::Settings;

use crate::ssh_args::ForwardFlag;

/// The forwards of a session — the **config's** directives and the **command
/// line's** flags.
///
/// ## Why they are **added** to each other
///
/// OpenSSH's command line **adds** a forward to the ones the config names —
/// it does not replace them. So `ssh -L 9000:db:5432 web-1` on a host whose
/// config says `LocalForward 8080 web:80` runs **both**.
///
/// The order is the **config's** first and the **command line's** after it,
/// because that is the order they were read in.
pub fn collect(
    config: &[emuterra_sshconf::forwards::ForwardDirective],
    flags: &[ForwardFlag],
) -> Result<Vec<Forward>, String> {
    let mut forwards = Vec::new();
    for directive in config {
        forwards.push(emuterra_core::forwards::parse_directive(directive)?);
    }
    for flag in flags {
        let forward =
            emuterra_core::forwards::parse_flag(flag.kind(), &flag.spec, &flag.sentence())
                .map_err(|reason| format!("{}: {reason}", flag.sentence()))?;
        forwards.push(forward);
    }
    Ok(forwards)
}

/// Starts the forwards of a session and says what happened to them.
///
/// The **bind** is checked **before** anything is opened: the rule is the
/// panel's own, and the answer is the person's `--expose`.
pub fn start(
    host: &str,
    forwards: &[Forward],
    config_path: &Path,
    provider: Arc<dyn TargetProvider>,
    settings: &Settings,
    store: Arc<dyn SecretStore>,
    expose: bool,
) -> Result<SessionForwards, String> {
    for forward in forwards {
        emuterra_core::forwards::check_bind(forward, settings, expose)
            .map_err(|reason| format!("{}: {reason}", forward.source))?;
    }

    // The **proxy's** password: `tunnels.socks_auth` decides whether the
    // proxy asks for one, and a proxy that asks for a password nobody can
    // give serves nobody — so it is refused with the key it needs.
    let auth = emuterra_tunnels::SocksAuth::from_settings(settings);
    let has_proxy = forwards
        .iter()
        .any(|forward| forward.kind == emuterra_tunnels::model::TunnelKind::Dynamic);
    if auth == emuterra_tunnels::SocksAuth::Password && has_proxy {
        let key = emuterra_secrets::SecretKey::socks(host);
        if store.get(&key).ok().flatten().is_none() {
            return Err(format!(
                "the proxy asks for a password and there is none stored under `socks {host}`"
            ));
        }
    }

    let connections = Arc::new(
        emuterra_core::HostConnections::new(
            Arc::new(emuterra_core::ConfigTargetResolver::new(config_path)),
            provider,
        )
        .map_err(|error| format!("the forwards' connections could not be opened: {error}"))?,
    );
    // The proxy's **door** to the store: the key is built from the tunnel's
    // name, and a session's proxy has no name of the person's own — the
    // session's own name is the one.
    let verifier = Arc::new(emuterra_core::CoreSocksVerifier::new(
        Arc::clone(&store),
        host,
        host,
    ));
    let running = emuterra_core::forwards::start(
        forwards.to_vec(),
        host,
        connections,
        settings,
        verifier,
        expose,
    )?;
    for report in running.reports() {
        eprintln!("emuterra: {}", report.sentence());
    }
    Ok(running)
}
