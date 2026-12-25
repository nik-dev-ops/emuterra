//! A session whose reader is gone must close its connection **even while the server is
//! flooding it**.
//!
//! The defect: 12 panes across 10 tabs were flooded with `yes | head -c 50M` and 9 tabs were
//! closed, and one connection stayed ESTABLISHED with 693 KB unread until the window exited.
//! The cause was in the driver: it was inside `enqueue`, waiting for room in the (full) inbox,
//! and that wait never looked at the command queue — so the `Stop` the connection's guard sent
//! when the last holder dropped was never read. The wait also never ended on its own, because
//! the driver holds a clone of the inbox's `Arc`, so the receiver was never "gone".
#![cfg(target_os = "linux")]

use crate::support;

use std::num::NonZeroU8;
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_sshcore::sync_session::SyncSession;
use emuterra_sshcore::{
    connect, AcceptAnyHostKey, AuthMethodKind, AuthPlanInput, ConnectConfig, ConnectLimits,
    ConnectRequest, Password, PasswordRequest, PasswordResponse, PasswordSource, PtyRequest,
    WindowSize,
};
use support::ServerOptions;

struct Fixed;

impl PasswordSource for Fixed {
    fn request(
        &mut self,
        _request: PasswordRequest<'_>,
    ) -> emuterra_sshcore::BoxFuture<'_, PasswordResponse<'_>> {
        Box::pin(async { PasswordResponse::Provided(Password::new("pw")) })
    }
}

/// ESTABLISHED TCP sockets whose local or remote port is `port` (both ends of the
/// loopback connection are in this process, so a connection counts twice).
fn established(port: u16) -> usize {
    let mut n = 0;
    for file in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let Ok(text) = std::fs::read_to_string(file) else {
            continue;
        };
        for line in text.lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 4 || cols[3] != "01" {
                continue;
            }
            let port_of = |addr: &str| {
                addr.rsplit(':')
                    .next()
                    .and_then(|p| u16::from_str_radix(p, 16).ok())
            };
            if port_of(cols[1]) == Some(port) || port_of(cols[2]) == Some(port) {
                n += 1;
            }
        }
    }
    n
}

async fn flooded_session(port_out: &mut u16) -> SyncSession {
    let server = support::start(ServerOptions {
        password: Some("pw".to_string()),
        // Far more than the inbox (16 chunks) and the channel window can hold.
        greeting: Some("x".repeat(12_000_000)),
        ..Default::default()
    })
    .await;
    *port_out = server.addr.port();
    // The server must outlive the test body.
    std::mem::forget(server);
    let mut passwords = Fixed;
    let connection = connect(ConnectRequest {
        config: ConnectConfig {
            host: "127.0.0.1".to_string(),
            port: *port_out,
            user: "root".to_string(),
            profile: emuterra_sshcore::AlgorithmProfile::Modern,
            compression: false,
            limits: ConnectLimits {
                connect_timeout: Duration::from_secs(5),
                handshake_timeout: None,
                keepalive_interval: None,
                keepalive_max: 3,
                inactivity_timeout: None,
                channel_window: 2_097_152,
                maximum_packet_size: 32_768,
            },
        },
        auth: AuthPlanInput {
            preferred: vec![AuthMethodKind::Password],
            publickey_allowed: false,
            identity_files: &[],
            identities_only: false,
            agent_available: false,
            max_attempts: NonZeroU8::new(3).expect("not zero"),
            password_prompts: NonZeroU8::new(3).expect("not zero"),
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
    .expect("the fixture accepts the password");
    let channel = connection.open_session().await.expect("a session channel");
    channel
        .request_pty(&PtyRequest::new("xterm", WindowSize::new(80, 24)))
        .await
        .expect("a pty");
    channel.shell().await.expect("a shell");
    let mut session =
        SyncSession::on_current_runtime_with_channel_and_connection(channel, connection);
    // What `emuterra_core::connect` does: the guard is what stops the driver.
    let (tx, _rx) = tokio::sync::oneshot::channel();
    let guard = session.connection_guard(tx);
    session.keep_alive(guard);
    session
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_flooded_session_that_is_dropped_closes_its_connection() {
    let mut port = 0;
    let session = flooded_session(&mut port).await;
    // Nobody reads: the inbox fills and the driver waits for room.
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert!(
        established(port) >= 2,
        "the connection is up before the drop"
    );

    drop(session);

    let deadline = Instant::now() + Duration::from_secs(2);
    while established(port) > 0 && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(
        established(port),
        0,
        "the connection of a dropped, flooded session is still ESTABLISHED"
    );
}
