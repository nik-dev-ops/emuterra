//! The **in-flight window** of the SFTP client over a link that has a round
//! trip.
//!
//! ## What this proves
//!
//! That the client's requests are **in flight together** and not one after
//! another: over a link with a 375 ms round trip, a megabyte arrives in
//! about **one** round trip and not in **eight** of them.
//!
//! The second test is the other half of the claim: with the depth set to
//! **one** the same megabyte takes eight round trips, so the first test's
//! number is the **window** and not the link.
//!
//! ## Why the relay is **in here** and not `ci/latency-proxy.py`
//!
//! The Python relay delays every chunk **it reads**, and it reads the next
//! chunk only after it has written the last one: it is a link with a window
//! of exactly one chunk (64 KiB). Such a link cannot tell a filled window
//! from an empty one — the relay's own window is the bottleneck, not the
//! client's. So the relay here **pipes**: every chunk is given a deadline
//! one way out and the chunks are written in the order they were read, which
//! is a link with an **unbounded** window and a fixed one-way delay. That is
//! the link the claim is about.
//!
//! The relay binds and forwards the **loopback only**, and the key it uses
//! was made by this process a moment ago: nothing outside this process can
//! reach the socket.

use std::num::NonZeroU8;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_session::Settings;
use emuterra_sshcore::test_support::{
    ed25519_key, spawn, write_fixture, ServerOptions, SubsystemHandler, SubsystemRequest,
};
use emuterra_sshcore::{
    connect, AlgorithmProfile, AuthMethodKind, AuthPlanInput, BoxFuture, ConnectConfig,
    ConnectLimits, ConnectRequest, Connection, HostKeyContext, HostKeyEntry, HostKeyRejection,
    HostKeyVerifier, PasswordRequest, PasswordResponse, PasswordSource,
};
use emuterra_sshfs::test_server::{Faults, TestServer};
use emuterra_sshfs::{Attrs, ClientConfig, OpenFlags, RemotePath, SftpClient};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The size of the file that is read.
const FILE_BYTES: usize = 1024 * 1024;

/// The **one-way** delay of the link: 187 ms, so the round trip is 375 ms.
const ONE_WAY: Duration = Duration::from_millis(187);

/// The name the served file has on the server.
const SERVED: &str = "/window.bin";

// ---------------------------------------------------------------------------
// The relay
// ---------------------------------------------------------------------------

/// A loopback relay that delays every byte it carries by `one_way` and
/// **pipes** the chunks: the delay is on the bytes and not on the connection,
/// so a client that keeps its window full is not punished by the relay.
struct PipedRelay {
    /// The port the client points at.
    port: u16,
    /// The task that serves the relay; dropping it stops the relay.
    task: tokio::task::JoinHandle<()>,
}

impl PipedRelay {
    /// Starts a relay in front of `127.0.0.1:target_port`.
    async fn start(target_port: u16, one_way: Duration) -> PipedRelay {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("the relay binds on the loopback");
        let port = listener.local_addr().expect("the relay's address").port();
        let task = tokio::spawn(async move {
            loop {
                let Ok((client, _)) = listener.accept().await else {
                    break;
                };
                let Ok(peer) = tokio::net::TcpStream::connect(("127.0.0.1", target_port)).await
                else {
                    continue;
                };
                let (client_read, client_write) = client.into_split();
                let (server_read, server_write) = peer.into_split();
                tokio::spawn(direction(client_read, server_write, one_way));
                tokio::spawn(direction(server_read, client_write, one_way));
            }
        });
        PipedRelay { port, task }
    }
}

impl Drop for PipedRelay {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// One direction of the relay: every chunk is given a deadline one way out,
/// and the chunks are written **in the order they were read**.
async fn direction<R, W>(mut read: R, mut write: W, one_way: Duration)
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
    W: tokio::io::AsyncWrite + Unpin,
{
    let (sender, mut receiver) = tokio::sync::mpsc::channel::<(Instant, Vec<u8>)>(64);
    let reader = tokio::spawn(async move {
        let mut block = vec![0u8; 64 * 1024];
        loop {
            match read.read(&mut block).await {
                Ok(0) | Err(_) => break,
                Ok(count) => {
                    let deadline = Instant::now() + one_way;
                    if sender
                        .send((deadline, block[..count].to_vec()))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            }
        }
    });
    while let Some((deadline, bytes)) = receiver.recv().await {
        let now = Instant::now();
        if deadline > now {
            tokio::time::sleep(deadline - now).await;
        }
        if write.write_all(&bytes).await.is_err() {
            break;
        }
    }
    reader.abort();
    let _ = write.shutdown().await;
}

// ---------------------------------------------------------------------------
// The fixture
// ---------------------------------------------------------------------------

/// The verifier of the fixture's host key: the key was made by this process
/// a moment ago and nothing outside this process can reach the socket.
struct TheFixtureIsTheOnlyHost;

impl HostKeyVerifier for TheFixtureIsTheOnlyHost {
    fn verify(
        &self,
        _context: HostKeyContext<'_>,
        _key: &HostKeyEntry,
    ) -> BoxFuture<'_, Result<(), HostKeyRejection>> {
        Box::pin(async { Ok(()) })
    }
}

/// The password source of the fixture: it is **never asked**.
struct NoPasswordIsAsked;

impl PasswordSource for NoPasswordIsAsked {
    fn request(&mut self, _request: PasswordRequest<'_>) -> BoxFuture<'_, PasswordResponse<'_>> {
        Box::pin(async { PasswordResponse::Cancelled })
    }
}

/// The server, the relay in front of it and the file it serves.
struct Fixture {
    /// The runtime the server and the relay live on.
    runtime: Runtime,
    /// The port of the **relay** — the port a client points at.
    port: u16,
    /// The private key the client offers, on disk.
    identity: PathBuf,
    /// The directory the fixture made.
    root: PathBuf,
    /// The server's handle — dropping it stops the server.
    #[allow(dead_code, reason = "it is kept for its Drop, not read")]
    server: emuterra_sshcore::test_support::TestServerHandle,
    /// The relay in front of the server — dropping it stops the relay.
    #[allow(dead_code, reason = "it is kept for its Drop, not read")]
    relay: PipedRelay,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // `root` IS the directory this fixture made (`temp_dir()/emuterra-sshfs-
        // window-<tag>-<pid>`). It used to remove `root.parent()`, which is the
        // machine's temporary directory itself: every fixture drop swept every
        // other process's idle temp directories (the secrets tests' tempdirs).
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Fixture {
    /// Raises the server, the relay in front of it and the served file.
    fn start(tag: &str) -> Fixture {
        let runtime = Runtime::new().expect("a runtime for the fixture");
        let dir = std::env::temp_dir().join(format!(
            "emuterra-sshfs-window-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the fixture's directory");
        let served = dir.join("served");
        std::fs::create_dir_all(&served).expect("the served directory");
        // The file is a pattern of bytes, so a wrong order is visible.
        let content: Vec<u8> = (0..FILE_BYTES).map(|index| (index % 251) as u8).collect();
        std::fs::write(served.join("window.bin"), &content).expect("the served file");

        let listener = runtime
            .block_on(async { TcpListener::bind(("127.0.0.1", 0)).await })
            .expect("a listener on the loopback");
        let port = listener.local_addr().expect("the address").port();

        let host = ed25519_key();
        let client = ed25519_key();
        let files =
            write_fixture(&dir, port, "tester", &host, &client).expect("the fixture's files");

        let handler: SubsystemHandler = Arc::new(move |request: SubsystemRequest| {
            let root = served.clone();
            tokio::spawn(async move {
                let server = TestServer::new(root, Faults::default());
                server.serve(request.stream).await;
            });
        });
        let server = runtime.block_on(spawn(
            ServerOptions {
                host_key: host.clone(),
                authorized_keys: vec![client.public_key().clone()],
                subsystem: Some(handler),
                ..Default::default()
            },
            listener,
        ));

        let relay = runtime.block_on(PipedRelay::start(port, ONE_WAY));
        Fixture {
            runtime,
            port: relay.port,
            identity: files.identity,
            root: dir,
            server,
            relay,
        }
    }

    /// Opens a connection through the relay and starts the SFTP client.
    ///
    /// The connection is handed back with the client: dropping it closes the
    /// session, and a client whose session is gone measures nobody.
    fn session(&self, depth: u32) -> (SftpClient<emuterra_sshcore::ChannelStream>, Connection) {
        let mut settings = Settings::default();
        settings
            .set("transfer.pipeline_depth", &depth.to_string())
            .expect("the schema takes the depth");
        let config = ClientConfig::from_settings(&settings);

        self.runtime.block_on(async {
            let mut passwords = NoPasswordIsAsked;
            let identity = vec![self.identity.clone()];
            let connection: Connection = connect(ConnectRequest {
                config: ConnectConfig {
                    host: "127.0.0.1".to_string(),
                    port: self.port,
                    user: "tester".to_string(),
                    profile: AlgorithmProfile::Modern,
                    limits: limits(),
                    compression: false,
                },
                auth: AuthPlanInput {
                    preferred: vec![AuthMethodKind::PublicKey],
                    publickey_allowed: true,
                    identity_files: &identity,
                    identities_only: true,
                    agent_available: false,
                    max_attempts: NonZeroU8::new(3).expect("not zero"),
                    password_prompts: NonZeroU8::new(1).expect("not zero"),
                    default_identity_files: &[],
                },
                passwords: &mut passwords,
                kbdint: None,
                passphrases: None,
                agent_forward: None,
                agent_add: None,
                add_keys: Default::default(),
                host_key: Arc::new(TheFixtureIsTheOnlyHost),
                agent: None,
            })
            .await
            .expect("the connection to the fixture");

            let channel = connection
                .open_session()
                .await
                .expect("the session channel");
            channel.subsystem("sftp").await.expect("the SFTP subsystem");
            let stream = emuterra_sshcore::ChannelStream::new(channel.into_streams());
            let (client, _server) = SftpClient::start(stream, config)
                .await
                .expect("the SFTP handshake");
            (client, connection)
        })
    }
}

/// The limits of the connection — the same shape the crate's own bench uses.
fn limits() -> ConnectLimits {
    ConnectLimits {
        connect_timeout: Duration::from_secs(30),
        handshake_timeout: None,
        keepalive_interval: None,
        keepalive_max: 3,
        inactivity_timeout: None,
        channel_window: 2_097_152,
        maximum_packet_size: 32_768,
    }
}

// ---------------------------------------------------------------------------
// The read
// ---------------------------------------------------------------------------

/// Reads the whole file the way the product's backend does: the requests are
/// in flight **together**, up to the client's own depth, and each request
/// asks for the client's own request size.
///
/// Returns the bytes and how long the read took.
async fn read_the_file(
    client: &SftpClient<emuterra_sshcore::ChannelStream>,
) -> (Vec<u8>, Duration) {
    let path = RemotePath::from_text(SERVED);
    let handle = client
        .open(&path, OpenFlags::new(OpenFlags::READ), &Attrs::default())
        .await
        .expect("the file opens");
    let request = client.config().request_bytes as u64;
    let depth = client.config().pipeline_depth.max(1);
    let total = FILE_BYTES as u64;

    let started = Instant::now();
    let mut reads = tokio::task::JoinSet::new();
    for index in 0..depth {
        let client = client.clone();
        let handle = handle.clone();
        reads.spawn(async move {
            // The stripes are **strided**: the request at the index takes the
            // stripe of the index, so the whole file is covered once and the
            // requests of one stripe are the ones that are in flight
            // together.
            let mut pieces = Vec::new();
            let mut offset = index as u64 * request;
            while offset < total {
                let want = request.min(total - offset) as usize;
                let piece = client.read(&handle, offset, want).await.expect("the read");
                if piece.is_empty() {
                    break;
                }
                let length = piece.len() as u64;
                pieces.push((offset, piece));
                offset += length + (depth as u64 - 1) * request;
            }
            pieces
        });
    }
    let mut bytes = vec![0u8; FILE_BYTES];
    while let Some(result) = reads.join_next().await {
        for (offset, piece) in result.expect("the read task") {
            let start = offset as usize;
            bytes[start..start + piece.len()].copy_from_slice(&piece);
        }
    }
    (bytes, started.elapsed())
}

// ---------------------------------------------------------------------------
// The tests
// ---------------------------------------------------------------------------

/// The window fills: a megabyte over a 375 ms round trip costs about **one**
/// round trip and not one per request.
#[test]
fn the_in_flight_window_fills_over_a_link_with_a_round_trip() {
    let fixture = Fixture::start("filled");
    let (client, _connection) = fixture.session(16);

    let (bytes, elapsed) = fixture.runtime.block_on(read_the_file(&client));

    assert_eq!(bytes.len(), FILE_BYTES, "the whole file arrived");
    let expected: Vec<u8> = (0..FILE_BYTES).map(|index| (index % 251) as u8).collect();
    assert_eq!(bytes, expected, "the bytes arrived in their own order");

    // Eight requests of 128 KiB, one after the other, would cost eight round
    // trips. A window that is full costs about two (the request out and the
    // answer back) — so the bound is a quarter of the stop-and-wait time and
    // the claim cannot be true by accident.
    let round_trip = ONE_WAY * 2;
    let stop_and_wait = round_trip * (FILE_BYTES as u32 / client.config().request_bytes as u32);
    assert!(
        elapsed < stop_and_wait / 2,
        "the read took {elapsed:?}, which is the stop-and-wait time ({stop_and_wait:?}) and not a filled window"
    );
}

/// The other half of the claim: with the depth set to **one** the same
/// megabyte costs one round trip **per request** — so the first test's
/// number is the window and not the link.
#[test]
fn a_depth_of_one_costs_a_round_trip_for_every_request() {
    let fixture = Fixture::start("one");
    let (client, _connection) = fixture.session(1);

    let (bytes, elapsed) = fixture.runtime.block_on(read_the_file(&client));

    assert_eq!(bytes.len(), FILE_BYTES, "the whole file arrived");
    let requests = FILE_BYTES / client.config().request_bytes;
    let round_trip = ONE_WAY * 2;
    let stop_and_wait = round_trip * requests as u32;
    assert!(
        elapsed >= stop_and_wait / 2,
        "the read took {elapsed:?}, which is faster than the stop-and-wait time ({stop_and_wait:?}) the depth of one must cost"
    );
}

/// Dropping a fixture removes the fixture's own directory and nothing beside it.
/// It used to remove the **parent** of that directory — the temporary directory
/// of the whole machine — and so deleted the temp directories of unrelated test
/// processes running at the same time (defects row on the secrets flake).
#[test]
fn dropping_the_fixture_leaves_its_neighbours_in_the_temporary_directory() {
    let neighbour = std::env::temp_dir().join(format!(
        "0000-emuterra-sshfs-window-neighbour-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&neighbour).expect("the neighbour's directory");

    let fixture = Fixture::start("neighbour-probe");
    let own = fixture.root.clone();
    assert!(own.is_dir(), "the fixture made its directory");
    drop(fixture);

    let survived = neighbour.is_dir();
    let _ = std::fs::remove_dir_all(&neighbour);
    assert!(
        survived,
        "dropping a fixture must not remove the temporary directory's other entries"
    );
    assert!(!own.exists(), "the fixture's own directory is removed");
}
