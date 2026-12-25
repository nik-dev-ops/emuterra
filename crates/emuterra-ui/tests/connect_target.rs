//! The **window** and the **core** resolve the same host.
//!
//! The claim is one word long — *the same* — and it is the one the design
//! rests on: the window and the CLI open their sessions through the
//! core's [`emuterra_core::open_target`], so the host they connect to is the
//! host the core resolved. Two resolvers would be two answers to "which host
//! is `web-1`", and the difference would show up as a session that connects to
//! a different machine than the one the window showed.
//!
//! The assertions are **against the values written by hand**, and not only
//! against each other: two functions that were wrong in the same way would
//! agree, and the agreement would prove nothing.

use std::fs;
use std::path::{Path, PathBuf};

use emuterra_ui::connect::ConnectTarget;

/// The address the fixture's config names — RFC 5737's documentation range.
const HOST: &str = "192.0.2.10";

/// A directory the test may write in, removed when it goes out of scope.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-ui-t57-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("the directory of the test");
        Self(dir)
    }

    /// The directory itself.
    fn root(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A config with one host in it.
fn a_config(dir: &Path) -> PathBuf {
    let config = dir.join("config");
    fs::write(
        &config,
        format!(
            "Host web-1\n    HostName {HOST}\n    Port 2222\n    User deploy\n    \
             StrictHostKeyChecking ask\n"
        ),
    )
    .expect("the config is written");
    config
}

#[test]
fn the_window_and_the_core_resolve_the_same_host() {
    let dir = TempDir::new();
    let config = a_config(dir.root());
    let target = ConnectTarget::named("web-1");

    let window = emuterra_ui::connect::resolve_target(&target, &config);
    let core = emuterra_core::resolve_target(&target, &config);

    assert_eq!(
        window, core,
        "the window and the core must resolve the **same** host: they are two \
         users of one resolver, and two answers would be two hosts"
    );
    // The values, written out by hand: two functions that were wrong in the
    // same way would agree.
    assert_eq!(window.hostname, HOST, "the host name is the config's");
    assert_eq!(window.port, 2222, "the port is the config's");
    assert_eq!(window.user, "deploy", "the user is the config's");
}

#[test]
fn the_overrides_replace_the_configs_values_in_both() {
    let dir = TempDir::new();
    let config = a_config(dir.root());
    let target = ConnectTarget {
        name: "web-1".to_string(),
        port: Some(2200),
        user: Some("someone".to_string()),
        policy: None,
        command_line: vec![],
    };

    let window = emuterra_ui::connect::resolve_target(&target, &config);
    let core = emuterra_core::resolve_target(&target, &config);

    assert_eq!(window, core, "the two resolvers must agree");
    assert_eq!(
        window.port, 2200,
        "the port the person gave replaces the config's value"
    );
    assert_eq!(
        window.user, "someone",
        "the user the person gave replaces the config's value"
    );
}

#[test]
fn the_type_is_the_cores() {
    // The window's target **is** the core's target — not a copy of it and not
    // a wrapper around it. Two types with the same four fields are two answers
    // to "what is a connect for", and the CLI has to build one.
    let target: emuterra_core::ConnectTarget = ConnectTarget::named("web-1");
    let back: ConnectTarget = target.clone();
    assert_eq!(back, target, "the same type in both directions");
}
