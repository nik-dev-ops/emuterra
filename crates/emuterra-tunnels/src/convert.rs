//! Converting a **stored** tunnel into the **model**.
//!
//! ## Why a conversion and not one type
//!
//! The **file** and the **model** are two different things, and they are two
//! different types on purpose:
//!
//! * the **stored** tunnel ([`emuterra_session::bookmarks::TunnelSpec`]) is
//!   **what a person wrote**: its `kind` is a word (`"local"`), its ports are
//!   two fields (`local_port` and `remote_port`), and it may carry keys this
//!   build does not know;
//! * the **model** ([`crate::model::TunnelSpec`]) is **what the program can
//!   run**: its kind is an **enum** ([`crate::model::TunnelKind`]), its port is
//!   one number, and it has no field a key could hide in.
//!
//! A file that a person edits by hand and a program that must not be told to
//! do something impossible are two different shapes, so there is a conversion
//! between them — and the conversion **refuses** what it cannot honour, with
//! the **field** named. A tunnel that cannot be run is a fault with an
//! address, not a tunnel that silently does nothing.
//!
//! ## What the stored fields mean
//!
//! One rule, for all three kinds:
//!
//! * `bind` is the address the tunnel's **listener** binds — on this machine
//!   for `local` and `dynamic`, on the **server** for `remote`;
//! * `local_port` is the port that listener binds;
//! * `remote_host` and `remote_port` are the address the **far end** connects
//!   to — for `local` the server connects to it, for `remote` the server
//!   connects to it as well, and for `dynamic` there is none (the SOCKS5
//!   client names its own target).
//!
//! ## What is refused
//!
//! * a `kind` this build does not know — the field is named;
//! * **port `0`** for `local` and `dynamic`: a listener on port zero is a listener
//!   on a port the **operating system** chooses, and the person who wrote the file
//!   asked for a port. For `remote` a port of zero is **allowed**: the *server*
//!   chooses it and tells the client which one it took;
//! * an **empty target** where a target is required (`local` and `remote`).
//!
//! ## What the model does not carry
//!
//! `label` and `socks_user` are the **person's** words about the tunnel and the
//! **SOCKS5** user name; the model has no field for either. They are not lost: the
//! **file** keeps them (`serde(default)` and the `passthrough` of the stored type),
//! and the SOCKS5 server reads the user name from the stored tunnel when it asks
//! the server for one.

use emuterra_session::bookmarks::TunnelSpec as StoredTunnel;

use crate::model::{TunnelKind, TunnelSpec};

/// The kinds a stored tunnel may name.
pub const KINDS: [&str; 3] = ["local", "remote", "dynamic"];

/// Why a stored tunnel could not be turned into a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConvertError {
    /// The `kind` is not one this build knows.
    UnknownKind {
        /// The field that holds it.
        field: &'static str,
        /// What the file said.
        value: String,
        /// The kinds this build knows.
        allowed: Vec<String>,
    },
    /// The port is `0` where a port has to be named.
    PortZero {
        /// The field that holds it.
        field: &'static str,
    },
    /// The target is empty where a target has to be named.
    EmptyTarget {
        /// The field that holds it.
        field: &'static str,
    },
}

impl std::fmt::Display for ConvertError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConvertError::UnknownKind {
                field,
                value,
                allowed,
            } => write!(
                f,
                "the tunnel's `{field}` is `{value}`, and this build knows {}",
                allowed.join(", ")
            ),
            ConvertError::PortZero { field } => write!(
                f,
                "the tunnel's `{field}` is 0, and a listener needs a port of its own"
            ),
            ConvertError::EmptyTarget { field } => write!(
                f,
                "the tunnel's `{field}` is empty, and the far end needs an address"
            ),
        }
    }
}

impl std::error::Error for ConvertError {}

/// The kind a stored tunnel names.
fn kind_of(stored: &StoredTunnel) -> Result<TunnelKind, ConvertError> {
    match stored.kind.trim().to_ascii_lowercase().as_str() {
        "local" => Ok(TunnelKind::Local),
        "remote" => Ok(TunnelKind::Remote),
        "dynamic" => Ok(TunnelKind::Dynamic),
        _ => Err(ConvertError::UnknownKind {
            field: "kind",
            value: stored.kind.clone(),
            allowed: KINDS.iter().map(|k| (*k).to_string()).collect(),
        }),
    }
}

/// Turns a stored tunnel into the model, for the session of `host`.
///
/// `host` is the **alias** of the session the tunnel rides: the model names
/// its host by the alias, because the alias is what the person sees in the
/// panel and what the resolution understands.
///
/// The refusals are the ones in the module's header, and each of them names
/// the **field** it is about — a person who wrote `kind = "locl"` has to be
/// told *which* field, and not that "the tunnel is invalid".
pub fn from_stored(stored: &StoredTunnel, host: &str) -> Result<TunnelSpec, ConvertError> {
    let kind = kind_of(stored)?;

    let mut spec = TunnelSpec::new(stored.name.clone(), kind, host).with_bind(stored.bind.clone());

    // The port the **listener** binds.
    //
    // For `local` and `dynamic` the listener is on this machine and a port of
    // zero is the operating system's choice, not the person's: it is refused.
    // For `remote` the listener is on the **server**, and a port of zero asks
    // the server to choose one — which is what OpenSSH's `-R 0:` means and
    // what the server's answer then names.
    if kind == TunnelKind::Remote {
        spec = spec.with_port(stored.local_port);
    } else {
        if stored.local_port == 0 {
            return Err(ConvertError::PortZero {
                field: "local_port",
            });
        }
        spec = spec.with_port(stored.local_port);
    }

    // The target: where the far end connects to.
    //
    // A `dynamic` tunnel has **no** target — the SOCKS5 client names its own
    // — and the other two have one, and an empty one is refused.
    if kind != TunnelKind::Dynamic {
        let target_host = stored.remote_host.trim();
        if target_host.is_empty() {
            return Err(ConvertError::EmptyTarget {
                field: "remote_host",
            });
        }
        spec = spec.with_target(target_host, stored.remote_port);
    }

    spec = spec
        .with_autostart(stored.autostart)
        .with_exit_on_failure(stored.exit_on_failure)
        .with_gateway_ports(stored.gateway_ports);

    Ok(spec)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stored(kind: &str, local_port: u16, remote_host: &str) -> StoredTunnel {
        StoredTunnel {
            name: "postgres".to_string(),
            kind: kind.to_string(),
            bind: "127.0.0.1".to_string(),
            local_port,
            remote_host: remote_host.to_string(),
            remote_port: 5432,
            autostart: true,
            label: "postgres".to_string(),
            exit_on_failure: true,
            gateway_ports: true,
            socks_user: "socks-user".to_string(),
            passthrough: Default::default(),
        }
    }

    #[test]
    fn the_three_kinds_are_converted() {
        let _watch = crate::stall::watch();
        assert_eq!(
            from_stored(&stored("local", 15432, "localhost"), "web-1")
                .unwrap()
                .kind,
            TunnelKind::Local
        );
        assert_eq!(
            from_stored(&stored("remote", 0, "localhost"), "web-1")
                .unwrap()
                .kind,
            TunnelKind::Remote
        );
        assert_eq!(
            from_stored(&stored("dynamic", 1080, ""), "web-1")
                .unwrap()
                .kind,
            TunnelKind::Dynamic
        );
    }
}
