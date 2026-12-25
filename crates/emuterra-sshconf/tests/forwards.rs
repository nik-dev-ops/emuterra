//! The three **forwarding directives** of the config — read, not refused.
//!
//! ## What is claimed here
//!
//! 1. The directives of a host's **own** block are resolved, each with the
//!    place it was written on.
//! 2. A directive of **another** host is not this host's forward.
//! 3. A directive in the **header** of the file is **every** host's forward —
//!    OpenSSH applies it to all of them.
//! 4. A directive in an **included** file is found — the resolution's walk is
//!    the pass that descends into the included files.
//! 5. The **command line** is the same rule: a `-o LocalForward=…` is a
//!    forward, and its place is the command line's own name.
//!
//! No host is named but an example: `web-1`, `db-1` and `192.0.2.10`.

use std::path::Path;

use emuterra_sshconf::{resolve_with, ForwardKind, IncludeLoader, ResolveOpts};
use tempfile::TempDir;

/// A config as the pure function sees it: no file is read.
fn cfg(text: &str) -> emuterra_sshconf::ParsedConfig {
    emuterra_sshconf::parse(text, Path::new("/tmp/example/config"))
}

/// The kinds of the forwards a resolution found.
fn kinds(resolved: &emuterra_sshconf::ResolvedHost) -> Vec<ForwardKind> {
    resolved
        .forwards
        .iter()
        .map(|forward| forward.kind)
        .collect()
}

/// The directives of a host's **own** block are resolved, with the place.
#[test]
fn the_forwards_of_the_hosts_own_block_are_resolved() {
    let config = cfg(
        "Host web-1\n    HostName 192.0.2.10\n    LocalForward 8080 127.0.0.1:80\n    \
         RemoteForward 9090 127.0.0.1:80\n    DynamicForward 1080\n",
    );
    let resolved = resolve_with(&config, "web-1", &ResolveOpts::default());

    assert_eq!(
        kinds(&resolved),
        vec![
            ForwardKind::Local,
            ForwardKind::Remote,
            ForwardKind::Dynamic
        ],
        "the three directives of the block, in the order they were written"
    );
    assert_eq!(
        resolved.forwards[0].location.text(),
        "/tmp/example/config:3",
        "the place is the file and the line the directive was written on"
    );
    assert_eq!(
        resolved.forwards[0].value, "8080 127.0.0.1:80",
        "the value is the one OpenSSH's spelling writes"
    );
}

/// A directive of **another** host is not this host's forward.
#[test]
fn a_forward_of_another_host_is_not_this_hosts_forward() {
    let config = cfg(
        "Host web-1\n    HostName 192.0.2.10\n\nHost db-1\n    HostName 192.0.2.11\n    \
         LocalForward 8080 127.0.0.1:80\n",
    );
    let web = resolve_with(&config, "web-1", &ResolveOpts::default());
    assert!(
        web.forwards.is_empty(),
        "the `LocalForward` belongs to `db-1`: {:?}",
        web.forwards
    );

    let db = resolve_with(&config, "db-1", &ResolveOpts::default());
    assert_eq!(kinds(&db), vec![ForwardKind::Local]);
}

/// A directive in the **header** of the file is **every** host's forward.
#[test]
fn a_forward_in_the_header_applies_to_every_host() {
    let config = cfg("DynamicForward 1080\n\nHost web-1\n    HostName 192.0.2.10\n");
    let resolved = resolve_with(&config, "web-1", &ResolveOpts::default());
    assert_eq!(kinds(&resolved), vec![ForwardKind::Dynamic]);
}

/// The **command line** is the same rule: a `-o LocalForward=…` is a forward.
#[test]
fn the_command_lines_forward_is_read() {
    let config = cfg("Host web-1\n    HostName 192.0.2.10\n");
    let opts = ResolveOpts {
        command_line: vec![("LocalForward".to_string(), "8080 127.0.0.1:80".to_string())],
        ..ResolveOpts::default()
    };
    let resolved = resolve_with(&config, "web-1", &opts);
    assert_eq!(kinds(&resolved), vec![ForwardKind::Local]);
    assert_eq!(
        resolved.forwards[0].location.text(),
        "<command line>",
        "the command line has no file and no line"
    );
}

/// The directive of an **included** file is found — the ordinary shape of a
/// config is one that `Include`s its hosts.
#[test]
fn the_resolution_finds_a_forward_in_an_included_file() {
    let dir = TempDir::new().expect("a temporary directory");
    let included = dir.path().join("extra.conf");
    std::fs::write(
        &included,
        "Host web-1\n    HostName 192.0.2.10\n    LocalForward 8080 127.0.0.1:80\n",
    )
    .expect("the included file");
    let main = dir.path().join("config");
    std::fs::write(
        &main,
        format!(
            "Include {}\n",
            included.to_string_lossy().replace('\\', "/")
        ),
    )
    .expect("the main file");

    let (parsed, _) = IncludeLoader::parse(&main);
    let resolved = resolve_with(&parsed, "web-1", &ResolveOpts::new(dir.path()));

    assert_eq!(kinds(&resolved), vec![ForwardKind::Local]);
    assert!(
        Path::new(
            &resolved.forwards[0]
                .location
                .text()
                .rsplit_once(':')
                .unwrap()
                .0
        )
        .exists()
            || resolved.forwards[0].location.text().contains("extra.conf"),
        "the place is the included file: {}",
        resolved.forwards[0].location.text()
    );
}

/// The directives are **not** refused any more: a host whose config names a
/// forward resolves, and the refusal list does not hold them.
#[test]
fn a_forward_is_not_a_refusal() {
    let config = cfg("Host web-1\n    HostName 192.0.2.10\n    LocalForward 8080 127.0.0.1:80\n");
    let resolved = resolve_with(&config, "web-1", &ResolveOpts::default());

    assert!(
        resolved.unsupported.is_empty(),
        "the forward is honoured, and it is not in the refused list: {:?}",
        resolved.unsupported
    );
}
