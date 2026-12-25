//! The **loopback fixture** the benchmark of the design and the *first prompt*
//! example share.
//!
//! ## What it is
//!
//! A real SSH server on `127.0.0.1` — the fixture of `emuterra-sshcore`, the
//! same one the tests use — with a client that speaks to it over a socket.
//!
//! ## Why the server is **in this process**
//!
//! The rows are about the **protocol** and not about a function: a handshake
//! measured over `tokio::io::duplex` would measure the codec and nothing else,
//! and the row's own name says *local*, which is a network. The server is in
//! the process so that the measurement needs no host, no `~/.ssh` and no
//! network beyond the loopback.
//!
//! ## Why the file is **here** and not in `src/`
//!
//! The fixture is behind `emuterra-sshcore`'s `test-support` feature, so it is
//! never in a product's closure. A module in `src/` would have to be behind a
//! feature of **this** crate as well, and the feature would be one more thing
//! a product could switch on by accident. A file under `benches/` is compiled
//! only for a benchmark, and the example reaches it by `#[path]` — the same
//! arrangement `emuterra-sshfs` uses for its two benchmarks.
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
    ed25519_key, spawn, write_fixture, ServerOptions, TestServerHandle,
};
use emuterra_sshcore::{
    connect, AlgorithmProfile, AuthMethodKind, AuthPlanInput, BoxFuture, ConnectConfig,
    ConnectLimits, ConnectRequest, Connection, HostKeyContext, HostKeyEntry, HostKeyRejection,
    HostKeyVerifier,
};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The address the server listens on. **The loopback and nothing else.**
pub const LOOPBACK: &str = "127.0.0.1";

/// The user the client authenticates as.
pub const USER: &str = "tester";

/// The text the server sends when a shell is requested.
///
/// It exists so that the *first prompt* is a **fact** and not a guess: the
/// bytes that arrive are the ones the server wrote **after** it accepted the
/// shell request, so "the first prompt arrived" is measured, not inferred.
pub const GREETING: &str = "emuterra fixture server: this line crossed a real SSH connection.\r\n";

/// The verifier of the fixture's host key.
///
/// The server's key was made **a moment ago by this process**, and nothing
/// outside this process can reach the socket, so there is nobody to ask and
/// nothing to compare against. The verifier is written **here** and is not
/// the crate's own "accept anything" verifier: the repository's rule is that
/// **no front end trusts any key**, and it is checked on the sources
/// (`crates/emuterra-ui/tests/main_wiring.rs`) — a benchmark is not a front
/// end, and the rule is not weakened to let one through.
pub struct TheFixtureIsTheOnlyHost;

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
/// The client authenticates with the key on disk, so the password is not part
/// of the plan and a question about it would mean the plan was wrong. The
/// source therefore refuses, and a refusal that never arrives is invisible.
pub struct NoPasswordIsAsked;

impl emuterra_sshcore::PasswordSource for NoPasswordIsAsked {
    fn request(
        &mut self,
        _request: emuterra_sshcore::PasswordRequest<'_>,
    ) -> BoxFuture<'_, emuterra_sshcore::PasswordResponse<'_>> {
        Box::pin(async { emuterra_sshcore::PasswordResponse::Cancelled })
    }
}

/// The fixture: a server on the loopback and the files a client needs.
pub struct Fixture {
    /// The runtime the server and the client's tasks live on.
    pub runtime: Runtime,
    /// The port the server is on.
    pub port: u16,
    /// The private key the client offers, on disk.
    pub identity: PathBuf,
    /// The configuration whose host key is **known** and whose client key the
    /// server accepts — the one a session opens with, and the one the soak
    /// resolves its alias through.
    ///
    /// The benchmark and the *first prompt* example connect through
    /// [`Fixture::connect`] instead, so they do not read it; the soak example
    /// of `emuterra-ui` includes this file and does.
    #[allow(
        dead_code,
        reason = "read by the soak example of emuterra-ui, which includes this file; the two targets in this crate use connect()"
    )]
    pub session_config: PathBuf,
    /// The directory the fixture's files are in.
    pub dir: PathBuf,
    /// The server's handle — dropping it stops the server.
    #[allow(dead_code, reason = "it is kept for its Drop, not read")]
    server: TestServerHandle,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // The temporary tree is the fixture's own and goes with it.
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Fixture {
    /// Raises the server and writes the files a client needs.
    pub fn start(tag: &str) -> Fixture {
        let runtime = Runtime::new().expect("a runtime for the fixture");
        let dir = std::env::temp_dir().join(format!("emuterra-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the fixture's directory");

        let listener = runtime
            .block_on(async { TcpListener::bind((LOOPBACK, 0)).await })
            .expect("a listener on the loopback");
        let port = listener.local_addr().expect("the address").port();

        let host = ed25519_key();
        let client = ed25519_key();
        let files = write_fixture(&dir, port, USER, &host, &client).expect("the fixture's files");

        let server = runtime.block_on(spawn(
            ServerOptions {
                host_key: host.clone(),
                authorized_keys: vec![client.public_key().clone()],
                greeting: Some(GREETING.to_string()),
                ..Default::default()
            },
            listener,
        ));

        Fixture {
            runtime,
            port,
            identity: files.identity,
            session_config: files.session_config,
            dir,
            server,
        }
    }

    /// Opens a connection: the handshake and the authentication, and nothing
    /// else. The channel is opened by the caller, so a benchmark can time the
    /// two halves apart.
    pub async fn connect(&self) -> Connection {
        let mut passwords = NoPasswordIsAsked;
        let identity = vec![self.identity.clone()];
        connect(ConnectRequest {
            config: ConnectConfig {
                host: LOOPBACK.to_string(),
                port: self.port,
                user: USER.to_string(),
                profile: AlgorithmProfile::Modern,
                compression: false,
                limits: limits(),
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
            // The fixture's host key is **this process's own**: there is nobody
            // to ask, and nothing outside this process can be reached.
            host_key: Arc::new(TheFixtureIsTheOnlyHost),
            agent: None,
        })
        .await
        .expect("the connection to the fixture")
    }
}

/// The limits of the connection — the same shape the crate's own tests use.
pub fn limits() -> ConnectLimits {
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
