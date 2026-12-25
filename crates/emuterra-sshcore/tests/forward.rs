//! The forwarded channel, the stream door and the remote forward — against a
//! real connection over `loopback`.
//!
//! Every test in this file opens a TCP connection to a `russh::server` that is
//! raised in the same process (`support::start`). There are no mocks at the
//! level of the network: the kex, the signatures and the packets go through
//! `russh` on both sides.
//!
//! ## What is proved here
//!
//! * the **inbound** channel of a remote forward reaches the forward that
//!   registered it;
//! * A channel that belongs to **no** forward is **refused**.
//! * a remote forward on port `0` reports the port the **server** chose;
//! * cancelling a forward stops the server from listening on it;
//! * the **originator** of a `direct-tcpip` channel reaches the server.
//!
//! No real host is involved: the server is in this process and the addresses
//! are the loopback and RFC 5737's.

use crate::support;

use std::num::NonZeroU8;
use std::sync::Arc;
use std::time::Duration;

use emuterra_sshcore::{
    connect, AcceptAnyHostKey, AuthMethodKind, ConnectConfig, ConnectLimits, ConnectRequest,
    Connection, Password, PasswordRequest, PasswordResponse, PasswordSource,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use support::{ServerOptions, TestServerHandle};

/// The password the "user" enters; the marker is checked so that it does not
/// leak into the log.
const SECRET: &str = "MARKER-SECRET-123";

/// The address of the **originator** a local forward hands to the server.
///
/// RFC 5737's documentation range: it is never dialled, it only says who the
/// client says it is.
const ORIGINATOR: &str = "192.0.2.10:5555";

/// How long a test waits for the server to do something.
const WAIT: Duration = Duration::from_secs(5);

fn limits() -> ConnectLimits {
    ConnectLimits {
        connect_timeout: Duration::from_secs(5),
        handshake_timeout: None,
        keepalive_interval: None,
        keepalive_max: 3,
        inactivity_timeout: None,
        channel_window: 2_097_152,
        maximum_packet_size: 32_768,
    }
}

fn config(addr: std::net::SocketAddr) -> ConnectConfig {
    ConnectConfig {
        host: addr.ip().to_string(),
        port: addr.port(),
        user: "root".to_string(),
        profile: emuterra_sshcore::AlgorithmProfile::Modern,
        compression: false,
        limits: limits(),
    }
}

/// The seam that returns a fixed password.
struct FixedPassword {
    value: String,
}

impl PasswordSource for FixedPassword {
    fn request(
        &mut self,
        _request: PasswordRequest<'_>,
    ) -> emuterra_sshcore::BoxFuture<'_, PasswordResponse<'_>> {
        Box::pin(async move { PasswordResponse::Provided(Password::new(&self.value)) })
    }
}

const PASSWORD_ONLY: &[AuthMethodKind] = &[AuthMethodKind::Password];

fn auth_input<'a>() -> emuterra_sshcore::AuthPlanInput<'a> {
    emuterra_sshcore::AuthPlanInput {
        preferred: PASSWORD_ONLY.to_vec(),
        publickey_allowed: false,
        identity_files: &[],
        identities_only: false,
        agent_available: false,
        max_attempts: NonZeroU8::new(3).expect("not zero"),
        password_prompts: NonZeroU8::new(1).expect("not zero"),
        default_identity_files: &[],
    }
}

/// Connects to the fixture with a password.
async fn connect_to(server: &TestServerHandle) -> Connection {
    let mut passwords = FixedPassword {
        value: SECRET.to_string(),
    };
    connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(),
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
    .expect("the connection to the fixture")
}

/// Waits until the fixture has recorded the outcome of the unsolicited
/// channel.
async fn wait_for_the_unsolicited(server: &TestServerHandle) -> String {
    let deadline = std::time::Instant::now() + WAIT;
    loop {
        let recorded = server.unsolicited_forwarded();
        if let Some(line) = recorded.first() {
            return line.clone();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the server never said what happened to the unsolicited channel"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Waits until the port refuses a connection.
async fn wait_until_refused(address: std::net::SocketAddr) {
    let deadline = std::time::Instant::now() + WAIT;
    loop {
        match tokio::net::TcpStream::connect(address).await {
            Err(_) => return,
            Ok(stream) => {
                // The listener was still open: the connection is closed at once
                // so that the fixture does not wait for a client that says
                // nothing.
                drop(stream);
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the port is still being served"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn the_inbound_forwarded_channel_reaches_the_registered_forward() {
    let server = support::start(ServerOptions {
        password: Some(SECRET.to_string()),
        remote_forward: true,
        ..Default::default()
    })
    .await;
    let connection = connect_to(&server).await;

    let port = connection
        .tcpip_forward("127.0.0.1", 0)
        .await
        .expect("the remote forward");
    let mut receiver = connection
        .forward_receiver("127.0.0.1", port)
        .expect("the receiver of the forward");

    // Somebody connects to the **server's** listener: the server opens the
    // inbound channel towards the client.
    let mut peer = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("the connection to the server's listener");
    let peer_address = peer.local_addr().expect("the address of the peer");

    let forwarded = tokio::time::timeout(WAIT, receiver.recv())
        .await
        .expect("the inbound channel did not arrive")
        .expect("the forward's channel was dropped");
    assert_eq!(
        forwarded.originator, peer_address,
        "the originator is the peer that connected, not something the client made up"
    );

    // The channel carries bytes: what the client writes reaches the peer.
    const TEXT: &[u8] = b"through-the-forward";
    let mut stream = forwarded.stream;
    stream
        .write_all(TEXT)
        .await
        .expect("the write on the channel");
    let mut answer = vec![0u8; TEXT.len()];
    peer.read_exact(&mut answer)
        .await
        .expect("the read on the peer");
    assert_eq!(&answer, TEXT);
}

#[tokio::test]
async fn an_unsolicited_forwarded_channel_is_refused() {
    let server = support::start(ServerOptions {
        password: Some(SECRET.to_string()),
        unsolicited_forwarded: true,
        ..Default::default()
    })
    .await;
    let connection = connect_to(&server).await;

    // A session channel is the fixture's cue to push a channel that belongs to
    // no forward.
    connection
        .open_session()
        .await
        .expect("the session channel");

    let line = wait_for_the_unsolicited(&server).await;
    assert!(
        line.starts_with("refused"),
        "the unsolicited channel was not refused: {line}"
    );
    assert!(
        line.contains("AdministrativelyProhibited"),
        "the refusal is not the protocol's own: {line}"
    );
}

#[tokio::test]
async fn a_remote_forward_on_port_zero_reports_the_chosen_port() {
    let server = support::start(ServerOptions {
        password: Some(SECRET.to_string()),
        remote_forward: true,
        ..Default::default()
    })
    .await;
    let connection = connect_to(&server).await;

    let port = connection
        .tcpip_forward("127.0.0.1", 0)
        .await
        .expect("the remote forward");
    assert_ne!(port, 0, "the server chose no port");
    assert_eq!(
        server.remote_forwards(),
        vec![("127.0.0.1".to_string(), port)],
        "the server listens where it says it listens"
    );

    // The port is served: the person has to be able to give it to the other
    // side.
    let peer = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("the chosen port is not served");
    drop(peer);
}

#[tokio::test]
async fn a_cancelled_forward_stops_the_server_listening() {
    let server = support::start(ServerOptions {
        password: Some(SECRET.to_string()),
        remote_forward: true,
        ..Default::default()
    })
    .await;
    let connection = connect_to(&server).await;

    let port = connection
        .tcpip_forward("127.0.0.1", 0)
        .await
        .expect("the remote forward");
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));

    connection
        .cancel_tcpip_forward("127.0.0.1", port)
        .await
        .expect("the cancel of the remote forward");
    assert_eq!(
        server.remote_forwards_cancelled(),
        vec![("127.0.0.1".to_string(), port)],
        "the server was not asked to cancel"
    );

    wait_until_refused(address).await;
}

#[tokio::test]
async fn the_originator_reaches_the_server() {
    let server = support::start(ServerOptions {
        password: Some(SECRET.to_string()),
        ..Default::default()
    })
    .await;
    let connection = connect_to(&server).await;

    // The target the server connects to: a listener of the test.
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("the listener of the test");
    let target = listener.local_addr().expect("the address of the listener");

    let originator: std::net::SocketAddr = ORIGINATOR.parse().expect("the originator");
    let mut stream = connection
        .open_direct_tcpip_from("127.0.0.1", target.port(), originator)
        .await
        .expect("the direct-tcpip channel");

    let requests = server.direct_tcpip_requests();
    assert_eq!(requests.len(), 1, "the request was not recorded");
    assert_eq!(requests[0].host, "127.0.0.1");
    assert_eq!(requests[0].port, u32::from(target.port()));
    assert_eq!(
        requests[0].originator_address, "192.0.2.10",
        "the originator address is not the one the client sent"
    );
    assert_eq!(requests[0].originator_port, 5555);

    // The stream door is a **stream**: the bytes go through it.
    let (mut accepted, _) = listener.accept().await.expect("the accept");
    stream.write_all(b"hello").await.expect("the write");
    let mut answer = [0u8; 5];
    accepted.read_exact(&mut answer).await.expect("the read");
    assert_eq!(&answer, b"hello");
}
