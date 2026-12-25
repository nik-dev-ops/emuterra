//! The synchronous face of an SSH channel, against a **real** server.
//!
//! `sync_session.rs` is the bridge between `russh`'s async world and the
//! synchronous render loop. A bridge like that is easy to write and easy to get
//! wrong in ways that never show up in a unit test: a channel that deadlocks, a
//! driver that stops draining, a `read` that blocks the window.
//!
//! So these tests do not mock anything. They connect, run a shell, and then use
//! the synchronous handle exactly the way `Session::pump` does.
//!
//! ## Which server, and how to run it
//!
//! ```text
//! cargo test -p emuterra-sshcore --test sync_bridge -- --ignored --nocapture
//! ```
//!
//! `--test-threads=1` is worth adding on a machine where two of these tests dial
//! the same server at once.

#![cfg(unix)]

// The one real server this project may test against, resolved out of the
// developer's own `~/.ssh/config`.
use crate::test_server;

use std::io::ErrorKind;
use std::num::NonZeroU8;
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_sshcore::sync_session::SyncSession;
use emuterra_sshcore::{
    connect, AcceptAnyHostKey, AlgorithmProfile, AuthMethodKind, AuthPlanInput, ConnectConfig,
    ConnectLimits, ConnectRequest, PasswordRequest, PasswordResponse, PasswordSource, PtyRequest,
    WindowSize,
};

struct NoPassword;

impl PasswordSource for NoPassword {
    fn request(
        &mut self,
        _request: PasswordRequest<'_>,
    ) -> emuterra_sshcore::BoxFuture<'_, PasswordResponse<'_>> {
        Box::pin(async move { PasswordResponse::Cancelled })
    }
}

/// Connect, open a PTY and a shell, and hand back the synchronous session.
async fn a_shell() -> SyncSession {
    let t = test_server::target_or_panic();
    let host = t.host;
    let user = t.user;
    let key = t.key.unwrap_or_else(|| {
        panic!(
            "`{alias}` names no IdentityFile and EMUTERRA_TEST_KEY is not set — this path is \
             key-only on purpose",
            alias = test_server::ALLOWED_ALIAS
        )
    });

    let mut passwords = NoPassword;
    let connection = connect(ConnectRequest {
        config: ConnectConfig {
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
        },
        auth: AuthPlanInput {
            preferred: vec![AuthMethodKind::PublicKey],
            publickey_allowed: true,
            identity_files: std::slice::from_ref(&key),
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
    .expect("the real server accepts the key");

    let channel = connection.open_session().await.expect("open_session");
    channel
        .request_pty(&PtyRequest::new("xterm-256color", WindowSize::new(80, 24)))
        .await
        .expect("request_pty");
    channel.shell().await.expect("shell");
    SyncSession::start(channel)
}

/// Read the way `Session::pump` does: `WouldBlock` is "nothing yet".
fn pump_until(s: &mut SyncSession, needle: &str, secs: u64) -> String {
    let deadline = Instant::now() + Duration::from_secs(secs);
    let mut buf = [0u8; 4096];
    let mut seen = Vec::new();
    while Instant::now() < deadline {
        match s.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                seen.extend_from_slice(&buf[..n]);
                if String::from_utf8_lossy(&seen).contains(needle) {
                    break;
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(20))
            }
            Err(e) => panic!("read failed: {e}"),
        }
    }
    String::from_utf8_lossy(&seen).into_owned()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a reachable SSH server; set EMUTERRA_TEST_HOST/USER/KEY"]
async fn the_sync_handle_carries_a_command_to_a_real_shell_and_back() {
    let mut s = a_shell().await;

    s.write(b"echo BRIDGE-OK\n").expect("the command is queued");
    let text = pump_until(&mut s, "BRIDGE-OK", 20);

    assert!(
        text.contains("BRIDGE-OK"),
        "the command never came back through the synchronous handle: {text:?}"
    );
    assert_eq!(
        s.dropped_chunks(),
        0,
        "a session this short must not drop anything"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a reachable SSH server; set EMUTERRA_TEST_HOST/USER/KEY"]
async fn read_never_blocks_which_is_the_whole_point() {
    let mut s = a_shell().await;
    let mut buf = [0u8; 1024];

    // Before anything has been said, `read` must answer immediately. A `read`
    // that blocked here would freeze the winit event loop, which is the whole
    // reason this type exists.
    let started = Instant::now();
    for _ in 0..50 {
        match s.read(&mut buf) {
            Ok(0) | Ok(_) => {}
            Err(e) => assert_eq!(e.kind(), ErrorKind::WouldBlock, "unexpected error {e}"),
        }
    }
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_millis(500),
        "50 reads took {elapsed:?}; they must not block"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a reachable SSH server; set EMUTERRA_TEST_HOST/USER/KEY"]
async fn a_resize_reaches_the_server_as_a_window_change() {
    let mut s = a_shell().await;
    // The server has to be asked for its size after the change; that is the only
    // way to know the `window-change` actually arrived, since the local side
    // obviously knows what it sent.
    s.resize(WindowSize::new(100, 30))
        .expect("resize is queued");
    s.write(b"stty size\n").expect("the command is queued");

    let text = pump_until(&mut s, "30 100", 20);
    assert!(
        text.contains("30 100"),
        "the remote shell does not see the new size: {text:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a reachable SSH server; set EMUTERRA_TEST_HOST/USER/KEY"]
async fn dropping_the_handle_closes_the_channel() {
    let mut s = a_shell().await;
    s.write(b"echo GONE\n").expect("queued");
    drop(s);
    // Nothing to assert beyond "this returns": a `Drop` that blocks or panics
    // would hang the test, which is the failure this covers.
}
