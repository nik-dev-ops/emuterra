//! The tunnels' **SSH side** — one connection per host — as tests.
//!
//! The tests run over the **in-process `russh` fixture**
//! (`emuterra-sshcore`'s `test-support`): a real SSH handshake, a real
//! authentication and a real `direct-tcpip` channel, over the **loopback**
//! and against **example names** (`web-1`, `db-1`). No host is dialled and no
//! file of the developer's own is read: the `ssh/config` these tests resolve
//! is written into a temporary directory of the test's own.
//!
//! The five claims are:
//!
//! 1. `one_authentication_for_five_tunnels_to_one_host`
//! 2. `a_tunnel_to_a_second_host_authenticates_again`
//! 3. `a_refused_password_is_a_permanent_failure`
//! 4. `a_dropped_connection_is_a_transient_failure`
//! 5. `a_local_forward_through_the_fixture_carries_the_bytes`
//!
//! Every wait is **bounded**: a test that hangs says nothing.

use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use emuterra_core::chain::Hop;
use emuterra_core::target::{ConfigTargetResolver, ConnectTarget, TargetProvider};
use emuterra_core::tunnels::{HostConnections, TokioStream};
use emuterra_session::Settings;
use emuterra_sshconf::ResolvedHost;
use emuterra_sshcore::test_support::{start, ServerOptions, TestServerHandle};
use emuterra_sshcore::{
    AcceptAnyHostKey, AddKeysPolicy, BoxFuture, Password, PasswordRequest, PasswordResponse,
    PasswordSource,
};
use emuterra_tunnels::local::{
    ForwardMetrics, ForwardTarget, Listener, LocalForward, LocalLimits, Timer,
};
use emuterra_tunnels::pump::{ClosedBy, Direction};
use emuterra_tunnels::FailureKind;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// The password the fixture accepts.
const PASSWORD: &str = "fixture-secret";

/// The name of the first host — an **example** name and not a real one.
const FIRST: &str = "web-1";

/// The name of the second host.
const SECOND: &str = "db-1";

/// Every wait in this file is bounded.
const BOUND: Duration = Duration::from_secs(10);

// ── the provider ────────────────────────────────────────────────────────────

/// The provider the tests use: the fixture's password and **every** host key
/// accepted.
struct TestProvider {
    password: String,
}

impl TestProvider {
    fn new(password: &str) -> Self {
        Self {
            password: password.to_string(),
        }
    }
}

impl TargetProvider for TestProvider {
    fn hop(&self, _target: &ConnectTarget, _resolved: &ResolvedHost) -> Hop {
        Hop {
            host_key: Arc::new(AcceptAnyHostKey),
            passwords: Box::new(FixedPassword {
                value: self.password.clone(),
            }),
            kbdint: None,
            passphrases: None,
            agent_forward: None,
            agent_add: None,
            add_keys: AddKeysPolicy::No,
            outcome: None,
        }
    }
}

/// A password source that always answers with the same value.
struct FixedPassword {
    value: String,
}

impl PasswordSource for FixedPassword {
    fn request(&mut self, _request: PasswordRequest<'_>) -> BoxFuture<'_, PasswordResponse<'_>> {
        // The value **stays in the source**: `PasswordResponse::Provided`
        // carries a `Password<'_>` that borrows for as long as the borrow of
        // the source lasts.
        let value: &str = &self.value;
        Box::pin(async move { PasswordResponse::Provided(Password::new(value)) })
    }
}

// ── the fixture's world ─────────────────────────────────────────────────────

/// The `ssh/config` the tests resolve: one `Host` block per host, written
/// into a directory of the test's own.
fn write_config(directory: &Path, hosts: &[(&str, SocketAddr)]) -> std::path::PathBuf {
    let mut text = String::new();
    for (name, address) in hosts {
        text.push_str(&format!(
            "Host {name}\n    HostName {}\n    Port {}\n    User tester\n",
            address.ip(),
            address.port()
        ));
    }
    let path = directory.join("config");
    std::fs::write(&path, text).expect("the config of the test");
    path
}

/// The fixture, with the password the tests know.
async fn fixture() -> TestServerHandle {
    start(ServerOptions {
        password: Some(PASSWORD.to_string()),
        ..Default::default()
    })
    .await
}

/// A **loopback echo server** — the far end of the tunnel.
///
/// The fixture's `direct-tcpip` really connects to the address the client
/// asked for, so the tunnel's other end is a plain TCP echo server and not a
/// second SSH server.
///
/// It is a **task of the runtime** and not a thread of its own: a blocking
/// task would keep the runtime alive when the test drops it, and the test
/// would hang at its end without saying anything.
fn echo_server() -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("the echo listener");
    let address = listener.local_addr().expect("the echo address");
    listener
        .set_nonblocking(true)
        .expect("the echo listener is non-blocking");
    let task = tokio::spawn(async move {
        let listener = tokio::net::TcpListener::from_std(listener).expect("the echo listener");
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                let mut buffer = [0u8; 4096];
                loop {
                    match stream.read(&mut buffer).await {
                        Ok(0) | Err(_) => return,
                        Ok(read) => {
                            if stream.write_all(&buffer[..read]).await.is_err() {
                                return;
                            }
                        }
                    }
                }
            });
        }
    });
    (address, task)
}

/// The registry, over a config and a provider.
fn registry(config: &Path, password: &str) -> HostConnections {
    HostConnections::new(
        Arc::new(ConfigTargetResolver::new(config)),
        Arc::new(TestProvider::new(password)),
    )
    .expect("the registry of the tunnels")
}

/// The address the tests say a channel comes from — the **originator**.
fn originator() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], 51234))
}

// ── the claims ──────────────────────────────────────────────────────────────

/// **N tunnels to one host authenticate once**.

#[test]
fn one_authentication_for_five_tunnels_to_one_host() {
    let runtime = tokio::runtime::Runtime::new().expect("the runtime of the test");
    runtime.block_on(async {
        let server = fixture().await;
        let (echo, _echo_task) = echo_server();
        let directory = tempfile::tempdir().expect("the directory of the test");
        let config = write_config(directory.path(), &[(FIRST, server.addr)]);
        let connections = registry(&config, PASSWORD);
        let target = ConnectTarget::named(FIRST);

        // Five client channels through one active tunnel to the **same** host.
        let opener = connections.opener(target);
        for _ in 0..5 {
            let channel = tokio::time::timeout(
                BOUND,
                opener.open_channel(&echo.ip().to_string(), echo.port(), originator()),
            )
            .await
            .expect("the channel did not open in time")
            .expect("the channel did not open");
            drop(channel);
        }

        assert_eq!(
            server.authentications(),
            1,
            "five tunnels to one host must authenticate once"
        );
        assert_eq!(
            server.connections(),
            1,
            "and they must share one connection"
        );
    });
}

/// Two terminal channels opened through the shared registry authenticate once.
#[test]
fn two_terminal_channels_share_one_authenticated_connection() {
    let runtime = tokio::runtime::Runtime::new().expect("the runtime of the test");
    runtime.block_on(async {
        let server = fixture().await;
        let directory = tempfile::tempdir().expect("the directory of the test");
        let config = write_config(directory.path(), &[(FIRST, server.addr)]);
        let connections = registry(&config, PASSWORD);
        let target = ConnectTarget::named(FIRST);
        let window = emuterra_core::connect::WindowSize::new(80, 24);

        let first = tokio::time::timeout(BOUND, connections.open_terminal_session(&target, window))
            .await
            .expect("the first terminal channel did not open in time")
            .expect("the first terminal channel did not open");
        let mut second =
            tokio::time::timeout(BOUND, connections.open_terminal_session(&target, window))
                .await
                .expect("the second terminal channel did not open in time")
                .expect("the second terminal channel did not open");

        assert_eq!(
            server.authentications(),
            1,
            "both tabs share one authentication"
        );
        assert_eq!(
            server.connections(),
            1,
            "both tabs share one SSH connection"
        );
        tokio::time::timeout(BOUND, async {
            while server.shell_requests() != 2 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("each tab must open its own shell channel");

        drop(first);
        assert_eq!(
            second
                .write(b"still open\n")
                .expect("the other tab remains writable"),
            11
        );
    });
}

/// A connection opened by the window's temporary connect runtime lives on the
/// pool runtime after that worker has returned.
#[test]
fn pooled_connection_outlives_temporary_connect_runtime() {
    let runtime = tokio::runtime::Runtime::new().expect("the runtime of the test");
    runtime.block_on(async {
        let server = fixture().await;
        let directory = tempfile::tempdir().expect("the directory of the test");
        let config = write_config(directory.path(), &[(FIRST, server.addr)]);
        let connections = Arc::new(registry(&config, PASSWORD));
        let target = ConnectTarget::named(FIRST);
        let window = emuterra_core::connect::WindowSize::new(80, 24);

        // The UI connect worker builds and drops a current-thread runtime for
        // each open. The pool must own russh's connection task beyond that call.
        let worker_connections = Arc::clone(&connections);
        let worker_target = target.clone();
        let first = std::thread::spawn(move || {
            let worker = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("the temporary connect runtime");
            worker.block_on(worker_connections.open_terminal_session(&worker_target, window))
        })
        .join()
        .expect("the connect worker")
        .expect("the first terminal channel opens");

        let second =
            tokio::time::timeout(BOUND, connections.open_terminal_session(&target, window))
                .await
                .expect("the pooled connection did not survive the worker runtime")
                .expect("a second terminal channel opens on the pooled connection");

        assert_eq!(server.authentications(), 1, "the pool authenticates once");
        assert_eq!(
            server.connections(),
            1,
            "the pool keeps one live connection"
        );
        tokio::time::timeout(BOUND, async {
            while server.shell_requests() != 2 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("both terminal channels reach the server");

        drop((first, second));
    });
}

/// A host key includes its authentication identity and complete jump chain.
#[test]
fn pool_keys_do_not_cross_identity_or_jump_chain_boundaries() {
    let directory = tempfile::tempdir().expect("the directory of the test");
    let config = directory.path().join("config");
    std::fs::write(
        &config,
        "Host direct-a\n    HostName 192.0.2.10\n    User tester\n    IdentityFile ~/.ssh/id_a\n\nHost direct-b\n    HostName 192.0.2.10\n    User tester\n    IdentityFile ~/.ssh/id_b\n\nHost via-a\n    HostName 192.0.2.10\n    User tester\n    IdentityFile ~/.ssh/id_a\n    ProxyJump bastion-a\n\nHost bastion-a\n    HostName 192.0.2.20\n    User tester\n\nHost bastion-b\n    HostName 192.0.2.21\n    User tester\n",
    )
    .expect("the config of the test");
    let resolver = ConfigTargetResolver::new(config);
    let direct_a = emuterra_core::target::TargetResolver::resolve(
        &resolver,
        &ConnectTarget::named("direct-a"),
    )
    .host;
    let direct_b = emuterra_core::target::TargetResolver::resolve(
        &resolver,
        &ConnectTarget::named("direct-b"),
    )
    .host;
    let via_a =
        emuterra_core::target::TargetResolver::resolve(&resolver, &ConnectTarget::named("via-a"))
            .host;
    let bastion_b = emuterra_core::target::TargetResolver::resolve(
        &resolver,
        &ConnectTarget::named("bastion-b"),
    )
    .host;

    let a = emuterra_core::tunnels::HostKey::of(&direct_a);
    let b = emuterra_core::tunnels::HostKey::of(&direct_b);
    assert_ne!(a, b, "different identity files must not share a connection");
    let mut compressed = direct_a.clone();
    compressed.compression = true;
    assert_ne!(
        a,
        emuterra_core::tunnels::HostKey::of(&compressed),
        "compression options must match before sharing a connection"
    );
    assert_ne!(
        emuterra_core::tunnels::HostKey::of_chain(&[bastion_b, via_a.clone()]),
        emuterra_core::tunnels::HostKey::of_chain(&[via_a]),
        "a different jump chain must not share a connection"
    );
}

/// A tunnel to a **second** host is a second connection.
#[test]
fn a_tunnel_to_a_second_host_authenticates_again() {
    let runtime = tokio::runtime::Runtime::new().expect("the runtime of the test");
    runtime.block_on(async {
        let first = fixture().await;
        let second = fixture().await;
        let (echo, _echo_task) = echo_server();
        let directory = tempfile::tempdir().expect("the directory of the test");
        let config = write_config(
            directory.path(),
            &[(FIRST, first.addr), (SECOND, second.addr)],
        );
        let connections = registry(&config, PASSWORD);

        for name in [FIRST, SECOND] {
            let opener = connections.opener(ConnectTarget::named(name));
            let channel = tokio::time::timeout(
                BOUND,
                opener.open_channel(&echo.ip().to_string(), echo.port(), originator()),
            )
            .await
            .expect("the channel did not open in time")
            .expect("the channel did not open");
            drop(channel);
        }

        assert_eq!(first.authentications(), 1, "the first host");
        assert_eq!(second.authentications(), 1, "the second host");
    });
}

/// A refused password is a **permanent** failure — it is not retried every
/// five minutes.
#[test]
fn a_refused_password_is_a_permanent_failure() {
    let runtime = tokio::runtime::Runtime::new().expect("the runtime of the test");
    runtime.block_on(async {
        let server = fixture().await;
        let directory = tempfile::tempdir().expect("the directory of the test");
        let config = write_config(directory.path(), &[(FIRST, server.addr)]);
        // The provider answers with the **wrong** password.
        let connections = registry(&config, "the-wrong-password");

        let failure = connections
            .connection(&ConnectTarget::named(FIRST))
            .await
            .expect_err("the refused password must not produce a connection");

        assert_eq!(failure.kind(), FailureKind::Permanent);
        assert!(
            !failure.may_be_retried(),
            "a refused password must not be retried"
        );
    });
}

/// A dropped connection is a **transient** failure.
#[test]
fn a_dropped_connection_is_a_transient_failure() {
    let runtime = tokio::runtime::Runtime::new().expect("the runtime of the test");
    runtime.block_on(async {
        let server = fixture().await;
        let (echo, _echo_task) = echo_server();
        let directory = tempfile::tempdir().expect("the directory of the test");
        let config = write_config(directory.path(), &[(FIRST, server.addr)]);
        let connections = registry(&config, PASSWORD);
        let opener = connections.opener(ConnectTarget::named(FIRST));

        // The tunnel is up: the channel opens.
        let channel = tokio::time::timeout(
            BOUND,
            opener.open_channel(&echo.ip().to_string(), echo.port(), originator()),
        )
        .await
        .expect("the channel did not open in time")
        .expect("the channel did not open");
        drop(channel);

        // The server goes away: the connection is dropped.
        drop(server);

        // The next channel cannot be opened, and the failure is the
        // **transient** one — the same attempt may work next time.
        let mut failure = None;
        for _ in 0..100 {
            let attempt = tokio::time::timeout(
                Duration::from_secs(5),
                opener.open_channel(&echo.ip().to_string(), echo.port(), originator()),
            )
            .await;
            match attempt {
                Ok(Ok(_)) => tokio::time::sleep(Duration::from_millis(20)).await,
                Ok(Err(error)) => {
                    failure = Some(error);
                    break;
                }
                // The attempt did not answer at all: the drop was not noticed
                // yet, and the next attempt asks again.
                Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
        let failure = failure.expect("the dropped connection was never noticed");
        assert_eq!(failure.kind(), FailureKind::Transient);
        assert!(failure.may_be_retried());
    });
}

/// The whole way: a **local forward** (`-L`) over the fixture carries the
/// bytes, and the **originator** is the accepted peer's own address.
#[test]
fn a_local_forward_through_the_fixture_carries_the_bytes() {
    let runtime = tokio::runtime::Runtime::new().expect("the runtime of the test");
    runtime.block_on(async {
        let server = fixture().await;
        let (echo, _echo_task) = echo_server();
        let directory = tempfile::tempdir().expect("the directory of the test");
        let config = write_config(directory.path(), &[(FIRST, server.addr)]);
        let connections = registry(&config, PASSWORD);
        let opener = connections.opener(ConnectTarget::named(FIRST));

        // The program's own listener — the loopback, and port `0`.
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("the listener of the forward");
        let address = listener.local_addr().expect("the address of the forward");
        let door = SocketListener { listener };

        let limits = LocalLimits::from_settings(&Settings::default());
        let metrics = CountingMetrics::default();
        let timer = TokioTimer;
        let target = ForwardTarget::new(echo.ip().to_string(), echo.port());

        // The forward runs for ever; the test drives it through the socket.
        let forward = tokio::spawn(async move {
            let _ = LocalForward::run(&door, &target, &opener, &limits, &metrics, &timer).await;
        });

        let mut client = tokio::time::timeout(BOUND, tokio::net::TcpStream::connect(address))
            .await
            .expect("the forward did not accept in time")
            .expect("the forward did not accept");

        client.write_all(b"hello tunnel").await.expect("the write");
        let mut answer = [0u8; 12];
        tokio::time::timeout(BOUND, client.read_exact(&mut answer))
            .await
            .expect("the bytes did not come back in time")
            .expect("the read");
        assert_eq!(&answer, b"hello tunnel");

        // The **originator** is the accepted peer's own address.
        let requests = server.direct_tcpip_requests();
        assert_eq!(requests.len(), 1, "one channel was opened");
        assert_eq!(
            requests[0].originator_address, "127.0.0.1",
            "the originator is the peer, not a hard-coded address"
        );
        assert_ne!(
            requests[0].originator_port, 0,
            "the originator carries the peer's port"
        );

        forward.abort();
    });
}

/// The store that refuses every write — the reason a person has to be told.
struct RefusingStore;

impl emuterra_secrets::SecretStore for RefusingStore {
    fn get(
        &self,
        _key: &emuterra_secrets::SecretKey,
    ) -> Result<Option<emuterra_secrets::Secret>, emuterra_secrets::SecretError> {
        Ok(None)
    }

    fn set(
        &self,
        _key: &emuterra_secrets::SecretKey,
        _secret: &emuterra_secrets::Secret,
    ) -> Result<(), emuterra_secrets::SecretError> {
        Err(emuterra_secrets::SecretError::Denied)
    }

    fn delete(
        &self,
        _key: &emuterra_secrets::SecretKey,
    ) -> Result<(), emuterra_secrets::SecretError> {
        Ok(())
    }

    fn list(&self) -> Result<Vec<emuterra_secrets::SecretKey>, emuterra_secrets::SecretError> {
        Ok(Vec::new())
    }

    fn service(&self) -> &str {
        "emuterra.test"
    }

    fn display_name(&self) -> &str {
        "the refusing store"
    }
}

/// The asker that is **never** asked: the test's provider answers the
/// password itself, and the handle is built for its commit alone.
struct NeverAsked;

impl emuterra_core::password::PasswordAsker for NeverAsked {
    fn ask(
        &self,
        _question: &emuterra_core::password::PasswordQuestion,
    ) -> emuterra_core::password::PasswordAnswer {
        emuterra_core::password::PasswordAnswer::Cancelled
    }
}

/// The provider whose hop carries an **outcome handle** over a store that
/// refuses the write — the shape the window's and the command line's own
/// providers have.
struct ReportingProvider;

impl TargetProvider for ReportingProvider {
    fn hop(&self, _target: &ConnectTarget, resolved: &ResolvedHost) -> Hop {
        let store: Arc<dyn emuterra_secrets::SecretStore> = Arc::new(RefusingStore);
        let cache = Arc::new(emuterra_core::password::SessionCache::new(
            Duration::from_secs(900),
        ));
        let (_source, outcome) = emuterra_core::password::KeyringPasswordSource::new(
            Arc::clone(&store),
            emuterra_core::password::PasswordPolicy::Always,
            cache,
            Arc::new(NeverAsked),
            Arc::new(|| false),
        );
        outcome.park(
            &emuterra_secrets::SecretKey::ssh(&resolved.hostname, resolved.port, &resolved.user),
            &emuterra_secrets::Secret::new(PASSWORD),
            true,
        );
        Hop {
            host_key: Arc::new(AcceptAnyHostKey),
            passwords: Box::new(FixedPassword {
                value: PASSWORD.to_string(),
            }),
            kbdint: None,
            passphrases: None,
            agent_forward: None,
            agent_add: None,
            add_keys: AddKeysPolicy::No,
            outcome: Some(outcome),
        }
    }
}

/// The design: **a store that refuses the write is said out loud** — the
/// tunnels' connection is opened on the tunnels' own worker, so the verdict
/// has to reach the front end through the registry. **A store that refuses
/// the write is said out loud** — the tunnels' connection is opened on the
/// tunnels' own worker, so the verdict has to reach the front end through
/// the registry.
///
/// Without this the failure reaches the log and nobody else, and the person
/// believes the password was remembered.
#[test]
fn a_store_that_refuses_the_tunnels_write_is_reported_to_the_front_end() {
    let runtime = tokio::runtime::Runtime::new().expect("the runtime of the test");
    runtime.block_on(async {
        let server = fixture().await;
        let (echo, _echo_task) = echo_server();
        let directory = tempfile::tempdir().expect("the directory of the test");
        let config = write_config(directory.path(), &[(FIRST, server.addr)]);
        let connections = HostConnections::new(
            Arc::new(ConfigTargetResolver::new(config)),
            Arc::new(ReportingProvider),
        )
        .expect("the registry of the tunnels");
        let opener = connections.opener(ConnectTarget::named(FIRST));

        // The channel opens: the host connection is made, and the password is
        // committed **after** it succeeded.
        let channel = tokio::time::timeout(
            BOUND,
            opener.open_channel(&echo.ip().to_string(), echo.port(), originator()),
        )
        .await
        .expect("the channel did not open in time")
        .expect("the channel did not open");
        drop(channel);

        let reports = connections.password_reports();
        assert_eq!(
            reports.len(),
            1,
            "the refusal is the front end's news: {reports:?}"
        );
        match &reports[0] {
            emuterra_core::password::PasswordSaveReport::StoreFailed {
                target,
                store,
                reason,
            } => {
                assert!(
                    target.starts_with("tester@"),
                    "the sentence names the credential: {target}"
                );
                assert_eq!(store, "the refusing store", "the store names itself");
                assert!(
                    reason.contains("refus") || reason.contains("denied"),
                    "the store's own reason is in the sentence: {reason}"
                );
                assert!(
                    !reason.contains(PASSWORD),
                    "the sentence carries the password: {reason}"
                );
            }
            other => panic!("the refusal is the report, not another one: {other:?}"),
        }

        // **Taken once**: a second read says nothing, so the sentence is not
        // said twice.
        assert!(
            connections.password_reports().is_empty(),
            "the report is read once"
        );
    });
}

// ── the doors the test drives ──────────────────────────────────────────────

/// The program's own listener, as the tunnels crate's [`Listener`].
struct SocketListener {
    listener: tokio::net::TcpListener,
}

impl Listener for SocketListener {
    type Accepted = TokioStream<tokio::net::TcpStream>;

    fn accept(&self) -> BoxFuture<'_, io::Result<(Self::Accepted, SocketAddr)>> {
        Box::pin(async move {
            let (stream, peer) = self.listener.accept().await?;
            Ok((TokioStream::new(stream), peer))
        })
    }
}

/// The timer the forward asks "later" through.
struct TokioTimer;

impl Timer for TokioTimer {
    fn sleep(&self, delay: Duration) -> impl std::future::Future<Output = ()> + Send + '_ {
        tokio::time::sleep(delay)
    }
}

/// The metrics the forward reports to — the counts are the traffic's proof.
#[derive(Default)]
struct CountingMetrics {
    opened: std::sync::atomic::AtomicUsize,
    failures: std::sync::atomic::AtomicUsize,
}

impl ForwardMetrics for CountingMetrics {
    fn on_open(&self) {
        self.opened
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    fn on_closed(&self, _closed_by: &ClosedBy) {}

    fn on_traffic(&self, _direction: Direction, _bytes: u64) {}

    fn on_failure(&self, _reason: &str) {
        self.failures
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// A host that never answers holds back its own callers only, and two callers
/// of one host still share one connection.
#[test]
fn a_silent_host_does_not_hold_back_the_connect_of_another() {
    let runtime = tokio::runtime::Runtime::new().expect("the runtime of the test");
    runtime.block_on(async {
        let server = fixture().await;
        // Accepts the connection and never says a word.
        let silent = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("the silent listener");
        let directory = tempfile::tempdir().expect("the directory of the test");
        let config = write_config(
            directory.path(),
            &[
                (FIRST, silent.local_addr().expect("the address")),
                (SECOND, server.addr),
            ],
        );
        let connections = Arc::new(registry(&config, PASSWORD));

        let waiting = Arc::clone(&connections);
        let first =
            tokio::spawn(async move { waiting.connection(&ConnectTarget::named(FIRST)).await });
        let _unanswered = tokio::time::timeout(BOUND, silent.accept())
            .await
            .expect("the first host is dialled")
            .expect("accept");

        let target = ConnectTarget::named(SECOND);
        let (one, two) = tokio::time::timeout(BOUND, async {
            tokio::join!(
                connections.connection(&target),
                connections.connection(&target)
            )
        })
        .await
        .expect("the second host does not wait for the first");
        let (one, two) = (one.expect("connected"), two.expect("connected"));
        assert!(Arc::ptr_eq(one.connection(), two.connection()));
        assert_eq!(connections.hosts().await, 1);
        first.abort();
    });
}
