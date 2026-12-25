//! `ssh.connect_timeout_ms` bounds the connect: a listener that accepts the
//! socket and never speaks is given up on after the configured time, for two
//! different values.

use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_core::connect::{
    connect, connect_timeout_from_settings, default_connect_timeout, ConnectOptions, WindowSize,
};
use emuterra_session::Settings;

fn resolved(port: u16, dir: &std::path::Path) -> emuterra_sshconf::ResolvedHost {
    let config = dir.join("config");
    std::fs::write(
        &config,
        format!("Host silent\n  HostName 127.0.0.1\n  Port {port}\n  User tester\n"),
    )
    .expect("the config");
    let parsed = emuterra_sshconf::IncludeLoader::parse(&config).0;
    emuterra_sshconf::resolve(&parsed, "silent")
}

fn gives_up_after(milliseconds: i64) -> Duration {
    let dir = std::env::temp_dir().join(format!(
        "emuterra-connect-timeout-{}-{milliseconds}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("the directory");
    // Bound and listening, never accepted: the kernel completes the TCP
    // handshake and nothing ever answers with an SSH banner.
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a loopback listener");
    let port = listener.local_addr().expect("the address").port();
    let mut settings = Settings::default();
    settings
        .set("ssh.connect_timeout_ms", &milliseconds.to_string())
        .expect("the key is in the schema");
    let options = ConnectOptions {
        connect_timeout: connect_timeout_from_settings(&settings),
        ..ConnectOptions::default()
    };
    let started = Instant::now();
    let outcome = connect(
        &resolved(port, &dir),
        WindowSize::new(80, 24),
        Box::new(emuterra_sshcore::NoPassword),
        Arc::new(emuterra_sshcore::AcceptAnyHostKey),
        None,
        options,
    );
    let elapsed = started.elapsed();
    assert!(outcome.is_err(), "a silent listener cannot give a session");
    drop(listener);
    let _ = std::fs::remove_dir_all(&dir);
    elapsed
}

#[test]
fn the_connect_gives_up_after_the_configured_time() {
    for milliseconds in [1_000_i64, 2_500] {
        let elapsed = gives_up_after(milliseconds);
        let wanted = Duration::from_millis(milliseconds as u64);
        let difference = elapsed.abs_diff(wanted);
        assert!(
            difference <= Duration::from_millis(500),
            "{milliseconds} ms configured, gave up after {elapsed:?}"
        );
    }
}

#[test]
fn the_default_is_the_schema_s_fifteen_seconds() {
    assert_eq!(default_connect_timeout(), Duration::from_millis(15_000));
    assert_eq!(
        connect_timeout_from_settings(&Settings::default()),
        Duration::from_millis(15_000)
    );
}
