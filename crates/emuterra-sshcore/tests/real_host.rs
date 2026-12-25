//! A connection to a **real, current** server, with a **key**. Deliberately
//! skipped (`#[ignore]`).
//!
//! `connect.rs` runs a real `russh` server in-process, which proves the
//! negotiation and the algorithms. It cannot prove two things this file can:
//!
//!  1. that `sshcore` talks to a **real OpenSSH** — its banner, its key exchange
//!     choices, its rekeying — rather than only to a server that behaves the way
//!     the tests assume; and
//!
//! `legacy_real.rs` is the same idea for a legacy server (OpenSSH 4.3) and
//! cannot be run from here at all: that network is not routed. This one can.
//!
//! ## Which server, and why it is not written here
//!
//! That is also why no host name and no address appear in this file:
//! `crates/emuterra-secrets/tests/no_real_hosts.rs` fails the build when one does.
//!
//! ## How to run it
//!
//! ```text
//! cargo test -p emuterra-sshcore --test real_host -- --ignored --nocapture
//! ```
//!
//! `EMUTERRA_TEST_PORT`, `EMUTERRA_TEST_USER` and `EMUTERRA_TEST_KEY` may override
//! what the config resolved, because a developer's own machine is not obliged to
//! keep them.
//!
//! `EMUTERRA_TEST_PASSWORD` is **not** used: this path is key-only, and a test
//! that can fall back to a password is a test that stops testing the key. No
//! secret is written into the tree, and the key path is an input, not a constant.

#![cfg(unix)]

// The one real server this project may test against, resolved out of the
// developer's own `~/.ssh/config`.
use crate::test_server;

use std::num::NonZeroU8;
use std::sync::Arc;
use std::time::Duration;

use emuterra_sshcore::{
    connect, AcceptAnyHostKey, AlgorithmProfile, AuthMethodKind, AuthMethodUsed, AuthPlanInput,
    ConnectConfig, ConnectLimits, ConnectRequest, PasswordRequest, PasswordResponse,
    PasswordSource, WindowSize,
};

/// A password source that refuses. If anything asks for a password the test must
/// fail loudly rather than quietly succeed by another route.
struct NoPassword;

impl PasswordSource for NoPassword {
    fn request(
        &mut self,
        _request: PasswordRequest<'_>,
    ) -> emuterra_sshcore::BoxFuture<'_, PasswordResponse<'_>> {
        // `Cancelled` rather than an invented variant: the seam has exactly two
        // answers, and "this test authenticates with a key only" is a
        // cancellation. A password prompt here means the key was not offered or
        // not accepted, which the assertion at the call site then says plainly.
        Box::pin(async move { PasswordResponse::Cancelled })
    }
}

#[tokio::test]
#[ignore = "needs `test-server` reachable; see the doc block"]
async fn a_real_openssh_server_accepts_the_key_from_the_config() {
    let t = test_server::target_or_panic();
    let host = t.host;
    let port = t.port;
    let user = t.user;
    let key_path = t.key.unwrap_or_else(|| {
        panic!(
            "`{alias}` names no IdentityFile and EMUTERRA_TEST_KEY is not set — this path is \
             key-only on purpose",
            alias = test_server::ALLOWED_ALIAS
        )
    });
    assert!(
        key_path.exists(),
        "the IdentityFile `{}` does not exist on this machine",
        key_path.display()
    );

    let config = ConnectConfig {
        host: host.clone(),
        port,
        user: user.clone(),
        profile: AlgorithmProfile::Modern,
        compression: false,
        limits: ConnectLimits {
            connect_timeout: Duration::from_secs(10),
            handshake_timeout: None,
            keepalive_interval: None,
            keepalive_max: 3,
            inactivity_timeout: None,
            channel_window: 2_097_152,
            maximum_packet_size: 32_768,
        },
    };

    let mut passwords = NoPassword;
    let connection = connect(ConnectRequest {
        config,
        auth: AuthPlanInput {
            preferred: vec![AuthMethodKind::PublicKey],
            publickey_allowed: true,
            identity_files: std::slice::from_ref(&key_path),
            identities_only: true,
            agent_available: false,
            max_attempts: NonZeroU8::new(2).expect("not zero"),
            password_prompts: NonZeroU8::new(1).expect("not zero"),
            default_identity_files: &[],
        },
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the real server accepts the configured key");

    // Print what the server actually was. A test that only says "ok" cannot be
    // used afterwards to say *which* OpenSSH it was.
    println!("auth_banner    = {:?}", connection.info().auth_banner);
    println!("auth_method    = {:?}", connection.info().auth_method);
    println!("attempts       = {}", connection.info().attempts);

    // The identification string is **not** assertable, and the reason is worth
    // keeping in the test rather than only in a doc comment: russh 0.64 keeps it
    // on `client::Session::remote_sshid()`, and no `Handler` method receives a
    // `&mut client::Session`, so a handler cannot see it. What *is* assertable is
    // that the session authenticated and that the key was the method.
    println!(
        "note: the SSH identification string is not exposed by russh 0.64 to a handler; \
         see ConnectionInfo::auth_banner"
    );
    assert!(
        matches!(
            connection.info().auth_method,
            AuthMethodUsed::PublicKeyFile(_)
        ),
        "the key was not what authenticated us: {:?}",
        connection.info().auth_method
    );
}

/// The same server, and then the part a terminal actually needs: a PTY and a
/// shell, with the answer read back.
///
/// `connect` alone proves the handshake; a terminal is a channel with a shell
/// on it.
#[tokio::test]
#[ignore = "needs `test-server` reachable; see the doc block"]
async fn a_real_server_runs_a_command_and_answers() {
    let t = test_server::target_or_panic();
    let host = t.host;
    let user = t.user;
    let key_path = t.key.unwrap_or_else(|| {
        panic!(
            "`{alias}` names no IdentityFile and EMUTERRA_TEST_KEY is not set — this path is \
             key-only on purpose",
            alias = test_server::ALLOWED_ALIAS
        )
    });

    let config = ConnectConfig {
        host,
        port: t.port,
        user,
        profile: AlgorithmProfile::Modern,
        compression: false,
        limits: ConnectLimits {
            connect_timeout: Duration::from_secs(10),
            handshake_timeout: None,
            keepalive_interval: None,
            keepalive_max: 3,
            inactivity_timeout: None,
            channel_window: 2_097_152,
            maximum_packet_size: 32_768,
        },
    };
    let mut passwords = NoPassword;
    let connection = connect(ConnectRequest {
        config,
        auth: AuthPlanInput {
            preferred: vec![AuthMethodKind::PublicKey],
            publickey_allowed: true,
            identity_files: std::slice::from_ref(&key_path),
            identities_only: true,
            agent_available: false,
            max_attempts: NonZeroU8::new(2).expect("not zero"),
            password_prompts: NonZeroU8::new(1).expect("not zero"),
            default_identity_files: &[],
        },
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("connect");

    let mut channel = connection.open_session().await.expect("open_session");
    channel
        .request_pty(&emuterra_sshcore::PtyRequest::new(
            "xterm-256color",
            WindowSize::new(80, 24),
        ))
        .await
        .expect("request_pty");
    channel.shell().await.expect("shell");
    channel
        .write(b"echo EMUTERRA-SSH-OK; id -un; hostname\n")
        .await
        .expect("write to the shell");

    // Read until the marker shows up or the channel ends. A deadline, because a
    // test that waits forever teaches nothing.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    let mut seen = Vec::new();
    while tokio::time::Instant::now() < deadline {
        match tokio::time::timeout(Duration::from_millis(500), channel.next_event()).await {
            Ok(Some(event)) => {
                if let emuterra_sshcore::ChannelEvent::Data(data) = event {
                    seen.extend_from_slice(&data);
                    if String::from_utf8_lossy(&seen).contains("EMUTERRA-SSH-OK") {
                        break;
                    }
                }
            }
            Ok(None) => break,
            Err(_) => continue, // nothing yet; the deadline decides
        }
    }

    let text = String::from_utf8_lossy(&seen);
    println!("--- what the remote shell answered ---\n{text}\n---");
    assert!(
        text.contains("EMUTERRA-SSH-OK"),
        "the remote shell never echoed the command back; it said: {text:?}"
    );
    let user = std::env::var("EMUTERRA_TEST_USER").unwrap_or_else(|_| "root".to_string());
    assert!(
        text.contains("root") || text.contains(&user),
        "`id -un` did not answer: {text:?}"
    );
}
