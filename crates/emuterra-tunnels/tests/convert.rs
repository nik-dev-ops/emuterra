//! The **conversion** from a stored tunnel into the model — as tests.
//!
//! Every claim here is a claim about a **person's file**: what happens when
//! they wrote something the program cannot run, and what happens when they
//! wrote something it can.

use emuterra_session::bookmarks::TunnelSpec as StoredTunnel;
use emuterra_tunnels::convert::{from_stored, ConvertError, KINDS};
use emuterra_tunnels::TunnelKind;

/// A stored tunnel, with the fields a person wrote.
fn stored(kind: &str, local_port: u16, remote_host: &str, remote_port: u16) -> StoredTunnel {
    StoredTunnel {
        name: "postgres".to_string(),
        kind: kind.to_string(),
        bind: "127.0.0.1".to_string(),
        local_port,
        remote_host: remote_host.to_string(),
        remote_port,
        autostart: true,
        label: "postgres".to_string(),
        exit_on_failure: true,
        gateway_ports: true,
        socks_user: "socks-user".to_string(),
        passthrough: Default::default(),
    }
}

#[test]
fn a_stored_local_tunnel_becomes_a_model_tunnel() {
    let _watch = emuterra_tunnels::stall::watch();
    let spec = from_stored(&stored("local", 15432, "localhost", 5432), "web-1").unwrap();

    assert_eq!(spec.kind, TunnelKind::Local);
    assert_eq!(spec.name, "postgres");
    assert_eq!(
        spec.session, "web-1",
        "the tunnel rides the host it was converted for"
    );
    assert_eq!(spec.bind, "127.0.0.1");
    assert_eq!(spec.port, 15432, "the port the listener binds");
    assert_eq!(spec.target_host.as_deref(), Some("localhost"));
    assert_eq!(spec.target_port, Some(5432));
    assert!(spec.autostart);
    assert!(spec.exit_on_failure);
    assert!(spec.gateway_ports);
}

#[test]
fn an_unknown_kind_is_refused_with_the_field() {
    let _watch = emuterra_tunnels::stall::watch();
    let error = from_stored(&stored("locl", 15432, "localhost", 5432), "web-1").unwrap_err();

    let ConvertError::UnknownKind {
        field,
        value,
        allowed,
    } = &error
    else {
        panic!("a kind this build does not know is refused: {error:?}");
    };
    assert_eq!(*field, "kind", "the error names the field");
    assert_eq!(value, "locl", "the error carries what the file said");
    assert_eq!(
        allowed,
        &["local", "remote", "dynamic"],
        "the kinds are named"
    );
    assert!(
        error.to_string().contains("kind"),
        "the message names the field: {error}"
    );
}

#[test]
fn port_zero_is_refused_for_a_local_forward() {
    let _watch = emuterra_tunnels::stall::watch();
    let error = from_stored(&stored("local", 0, "localhost", 5432), "web-1").unwrap_err();

    let ConvertError::PortZero { field } = &error else {
        panic!("a port of zero is refused: {error:?}");
    };
    assert_eq!(*field, "local_port", "the error names the field");
}

#[test]
fn port_zero_is_refused_for_a_dynamic_forward() {
    let _watch = emuterra_tunnels::stall::watch();
    let error = from_stored(&stored("dynamic", 0, "", 0), "web-1").unwrap_err();
    assert!(
        matches!(
            error,
            ConvertError::PortZero {
                field: "local_port"
            }
        ),
        "a SOCKS5 listener needs a port of its own: {error:?}"
    );
}

#[test]
fn port_zero_is_allowed_for_a_remote_forward() {
    let _watch = emuterra_tunnels::stall::watch();
    // The **server** chooses the port and tells the client which one it
    // took, so a port of zero is a request and not a fault.
    let spec = from_stored(&stored("remote", 0, "localhost", 5432), "web-1").unwrap();
    assert_eq!(spec.kind, TunnelKind::Remote);
    assert_eq!(spec.port, 0, "the server chooses the port");
    assert_eq!(spec.target_host.as_deref(), Some("localhost"));
    assert_eq!(spec.target_port, Some(5432));
}

#[test]
fn an_empty_target_is_refused() {
    let _watch = emuterra_tunnels::stall::watch();
    let error = from_stored(&stored("local", 15432, "   ", 5432), "web-1").unwrap_err();

    let ConvertError::EmptyTarget { field } = &error else {
        panic!("an empty target is refused: {error:?}");
    };
    assert_eq!(*field, "remote_host", "the error names the field");
}

#[test]
fn a_dynamic_tunnel_has_no_target() {
    let _watch = emuterra_tunnels::stall::watch();
    // The SOCKS5 client names its own target, so there is nothing to refuse.
    let spec = from_stored(&stored("dynamic", 1080, "", 0), "web-1").unwrap();
    assert_eq!(spec.kind, TunnelKind::Dynamic);
    assert_eq!(spec.port, 1080);
    assert_eq!(spec.target_host, None);
    assert_eq!(spec.target_port, None);
}

#[test]
fn the_three_kinds_are_the_ones_the_file_may_name() {
    let _watch = emuterra_tunnels::stall::watch();
    assert_eq!(KINDS, ["local", "remote", "dynamic"].as_slice());
    for kind in KINDS {
        let port = if kind == "remote" { 0 } else { 15432 };
        let target = if kind == "dynamic" { "" } else { "localhost" };
        let spec = from_stored(&stored(kind, port, target, 5432), "web-1")
            .unwrap_or_else(|error| panic!("the kind {kind} converts: {error}"));
        // The **letter** is OpenSSH's own (`-L`, `-R`, `-D`); the **word** is
        // the file's (`local`, `remote`, `dynamic`) — the two spellings are
        // both the program's, and neither is a copy of the other.
        assert_eq!(
            spec.kind.letter(),
            kind.chars().next().unwrap().to_ascii_uppercase()
        );
    }
}

#[test]
fn the_name_of_the_kind_is_not_a_case_sensitive_trap() {
    let _watch = emuterra_tunnels::stall::watch();
    // A person who writes `Local` in a file means the same thing as `local`.
    let spec = from_stored(&stored("Local", 15432, "localhost", 5432), "web-1").unwrap();
    assert_eq!(spec.kind, TunnelKind::Local);
}
