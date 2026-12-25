//! `ssh.keepalive_interval_secs` and `ssh.keepalive_retries` reach the CLI's
//! connects: the CLI's one settings loader hands
//! them to the core, the way `ssh.connect_timeout_ms` is handed over.
//!
//! The CLI used to get the schema default (30 s x 3) whatever the person set.
//! The keepalive is process-global, so this file holds **one** test.

// The **core** is behind the `trust` feature (`emuterra-core` is the edge that
// holds it), so a build without that feature has no `emuterra_core` to ask: the
// test is the core's own, and it needs the core.
#![cfg(feature = "trust")]

use emuterra_cli::Ctx;

#[test]
fn the_cli_loader_hands_the_keepalive_settings_to_the_core() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let file = dir.path().join("settings.toml");
    std::fs::write(
        &file,
        "ssh.keepalive_interval_secs = 7\nssh.keepalive_retries = 5\n",
    )
    .expect("the settings file");
    let ctx = Ctx {
        settings_path: Some(file),
        ..Ctx::default()
    };
    ctx.settings().expect("the settings load");
    assert_eq!(
        emuterra_core::connect::current_keepalive(),
        (Some(std::time::Duration::from_secs(7)), 5),
        "the CLI connects with the keepalive the settings ask for"
    );
}
