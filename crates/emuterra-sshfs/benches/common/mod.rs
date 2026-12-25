//! The **loopback fixture** the two benchmarks of the design share.
//!
//! ## What it is
//!
//! A real SSH connection over the loopback: a `russh` server (the fixture of
//! `emuterra-sshcore`) with the **SFTP subsystem** served over it by this
//! crate's own in-process SFTP server, and a client that opens the channel
//! and speaks the protocol.
//!
//! ## Why it is not a mock
//!
//! The rows are about the protocol and not about a function: a listing of ten
//! thousand names and a copy of a hundred megabytes are measured **through**
//! the packets, over a socket, with the key exchange and the channel in
//! between. A benchmark over `tokio::io::duplex` would measure the codec and
//! nothing else — and the row's name says *loopback*, which is a network.
//!
//! ## What is **not** here
//!
//! No host, no `~/.ssh`, no network beyond `127.0.0.1`, and no key that is
//! anybody's: the server and the client are given a key that this process
//! makes and that exists only while it runs.

use std::num::NonZeroU8;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use emuterra_sshcore::test_support::{
    ed25519_key, spawn, write_fixture, ServerOptions, SubsystemHandler, SubsystemRequest,
    TestServerHandle,
};
use emuterra_sshcore::{
    connect, AlgorithmProfile, AuthMethodKind, AuthPlanInput, BoxFuture, ConnectConfig,
    ConnectLimits, ConnectRequest, Connection, HostKeyContext, HostKeyEntry, HostKeyRejection,
    HostKeyVerifier,
};
use emuterra_sshfs::test_server::{Faults, TestServer};
use emuterra_sshfs::{ClientConfig, SftpClient};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The address the server listens on. **The loopback and nothing else.**
const LOOPBACK: &str = "127.0.0.1";

/// The user the client authenticates as.
const USER: &str = "tester";

/// The client of one connection: the SFTP protocol **and** the connection it
/// rides.
///
/// The connection is kept beside the client because dropping it closes the
/// session: a benchmark that measured a client whose connection had gone
/// would measure a client talking to nobody.
pub struct Session {
    /// The SFTP client, started and ready.
    pub client: SftpClient<emuterra_sshcore::ChannelStream>,
    /// The connection the channel is on. Dropping it ends the session.
    #[allow(dead_code, reason = "it is kept for its Drop, not read")]
    pub connection: Connection,
}

/// The verifier of the fixture's host key.
///
/// The server's key was made **a moment ago by this process**, and nothing
/// outside this process can reach the socket, so there is nobody to ask and
/// nothing to compare against. The verifier is written **here** and is not
/// the crate's own "accept anything" verifier: the repository's rule is that
/// **no front end trusts any key**, and it is checked on the sources
/// (`crates/emuterra-ui/tests/main_wiring.rs`) — a benchmark is not a front
/// end, and the rule is not weakened to let one through.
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
///
/// The client authenticates with the key on disk, so the password is not
/// part of the plan and a question about it would mean the plan was wrong.
/// The source therefore refuses, and a refusal that never arrives is
/// invisible.
struct NoPasswordIsAsked;

impl emuterra_sshcore::PasswordSource for NoPasswordIsAsked {
    fn request(
        &mut self,
        _request: emuterra_sshcore::PasswordRequest<'_>,
    ) -> BoxFuture<'_, emuterra_sshcore::PasswordResponse<'_>> {
        Box::pin(async { emuterra_sshcore::PasswordResponse::Cancelled })
    }
}

/// The fixture: a server on the loopback, a directory it serves and the files
/// a client needs to reach it.
pub struct Loopback {
    /// The runtime the server and the client's reader task live on.
    pub runtime: Runtime,
    /// The directory the served tree is in.
    pub root: PathBuf,
    /// The port the server is on.
    pub port: u16,
    /// The private key the client offers, on disk.
    pub identity: PathBuf,
    /// The server's handle — dropping it stops the server.
    #[allow(dead_code, reason = "it is kept for its Drop, not read")]
    server: TestServerHandle,
}

impl Drop for Loopback {
    fn drop(&mut self) {
        // The temporary tree is the fixture's own and goes with it.
        if let Some(root) = self.root.parent() {
            let _ = std::fs::remove_dir_all(root);
        }
    }
}

impl Loopback {
    /// Raises the server and writes the files a client needs.
    ///
    /// `files` is the number of files the served directory holds — the
    /// listing benchmark needs ten thousand of them, and the copy benchmark
    /// needs none.
    pub fn start(tag: &str, files: usize) -> Loopback {
        let runtime = Runtime::new().expect("a runtime for the fixture");
        let dir =
            std::env::temp_dir().join(format!("emuterra-sshfs-bench-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the fixture's directory");
        let root = dir.join("served");
        std::fs::create_dir_all(&root).expect("the served directory");

        // The files of the listing: the names are the point, so they are
        // **many** and they are **short**.
        for index in 0..files {
            let path = root.join(format!("file-{index:06}.dat"));
            std::fs::write(&path, b"x").expect("a file of the listing");
        }

        let listener = runtime
            .block_on(async { TcpListener::bind((LOOPBACK, 0)).await })
            .expect("a listener on the loopback");
        let port = listener.local_addr().expect("the address").port();

        let host = ed25519_key();
        let client = ed25519_key();
        let files_written =
            write_fixture(&dir, port, USER, &host, &client).expect("the fixture's files");

        // The handler that serves the SFTP server over the channel's stream.
        // The fixture knows nothing about SFTP: it hands the stream over and
        // steps back, which is what keeps `emuterra-sshcore` free of any
        // dependency on `emuterra-sshfs`.
        let served = root.clone();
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

        Loopback {
            runtime,
            root,
            port,
            identity: files_written.identity,
            server,
        }
    }

    /// Opens a connection and starts the SFTP client on its channel.
    pub fn session(&self) -> Session {
        self.runtime.block_on(async {
            let mut passwords = NoPasswordIsAsked;
            let identity = vec![self.identity.clone()];
            let connection = connect(ConnectRequest {
                config: ConnectConfig {
                    host: LOOPBACK.to_string(),
                    port: self.port,
                    user: USER.to_string(),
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
                // The fixture's host key is **this process's own**: there is
                // nobody to ask, and nothing outside this process can be
                // reached.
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
            let config = ClientConfig::from_settings(&emuterra_session::Settings::default());
            let (client, _server) = SftpClient::start(stream, config)
                .await
                .expect("the SFTP handshake");
            Session { client, connection }
        })
    }
}

/// The limits of the connection — the same shape the crate's own tests use.
fn limits() -> ConnectLimits {
    ConnectLimits {
        connect_timeout: Duration::from_secs(10),
        handshake_timeout: None,
        keepalive_interval: None,
        keepalive_max: 3,
        inactivity_timeout: None,
        channel_window: 2_097_152,
        maximum_packet_size: 32_768,
    }
}
