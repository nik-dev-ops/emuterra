//! The SFTP browser on a **real** connection — the channel it rides (L1/L2) and the
//! extra transports (L3).
//!
//! ## The six claims
//!
//! 1. `the_browser_uses_the_terminals_connection`.
//! 2. `a_refused_channel_shrinks_the_pool_and_says_why`.
//! 3. `a_third_transport_does_not_ask_for_the_password_again`.
//! 4. `the_server_budget_caps_extra_transports` — `transfer.multiconn.server_budget`
//!    bounds the extra transports **per host**.
//! 5. `sftp_subsystem_false_execs_the_server`.
//! 6. `a_host_key_refusal_stops_an_extra_transport`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use emuterra_core::host_key::{
    ChangedDecision, ChangedRequest, HostKeyDecider, KnownHostsVerifier, NoDecider,
    UnknownDecision, UnknownRequest,
};
use emuterra_core::password::{
    KeyringPasswordSourceFactory, PasswordAnswer, PasswordAsker, PasswordPolicy, PasswordQuestion,
    PasswordSourceFactory, SessionCache,
};
use emuterra_core::sftp::{open_sftp, ChannelPool, SftpOpenError, TransportPool};
use emuterra_core::{ConnectError, WindowSize};
use emuterra_secrets::{MemoryStore, Secret};
use emuterra_session::Settings;
use emuterra_sshconf::ResolvedHost;
use emuterra_sshcore::test_support::{
    ed25519_key, spawn, write_fixture, ServerOptions, SubsystemHandler, SubsystemRequest,
    TestServerHandle,
};
use emuterra_sshcore::{NoPassword, PrivateKey};
use emuterra_sshfs::test_server::{Faults, TestServer};
use emuterra_sshfs::RemotePath;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The alias the fixture's configuration uses.
const ALIAS: &str = "fixture";

/// The password the fixture's server accepts.
const PASSWORD: &str = "s3cret-fixture";

/// The file the SFTP server serves, so that a listing has something in it.
const FILE: &str = "hello.txt";

/// The handler that serves the **SFTP server** over the channel's stream.
///
/// The fixture knows nothing about SFTP: it hands the stream over and steps
/// back, which is what keeps `emuterra-sshcore` free of any dependency on
/// `emuterra-sshfs`.
fn sftp_handler(root: PathBuf) -> SubsystemHandler {
    Arc::new(move |request: SubsystemRequest| {
        let root = root.clone();
        // The handler is called inside the server's event loop, so the serving
        // has to happen in a task of its own.
        tokio::spawn(async move {
            let server = TestServer::new(root, Faults::default());
            server.serve(request.stream).await;
        });
    })
}

/// The keys of the fixture: the server's and the client's.
struct Keys {
    host: PrivateKey,
    client: PrivateKey,
}

/// Everything one test needs: the server, the files and the runtime.
struct Harness {
    runtime: Runtime,
    server: TestServerHandle,
    /// The directory the fixture's files live in.
    dir: PathBuf,
    /// The configuration that authenticates with the **key**.
    session_config: PathBuf,
    /// The configuration that authenticates with the **password**.
    password_config: PathBuf,
    /// The configuration whose `known_hosts` is **empty**.
    unknown_config: PathBuf,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Raises the fixture server and writes its files.
///
/// `options` is called with the keys and the SFTP root, so a test can say what
/// the server does — and the two ends cannot disagree about the host key,
/// because there is only one.
fn harness(options: impl FnOnce(&Keys, &Path) -> ServerOptions) -> Harness {
    let runtime = Runtime::new().expect("a runtime");
    let dir = std::env::temp_dir().join(format!(
        "emuterra-sftp-6-13-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the directory of the test");

    let sftp_root = dir.join("sftp-root");
    std::fs::create_dir_all(&sftp_root).expect("the SFTP root");
    std::fs::write(sftp_root.join(FILE), b"hello\n").expect("the file the server serves");

    let listener = runtime.block_on(async {
        TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("a listener on the loopback")
    });
    let port = listener.local_addr().expect("the address").port();

    let keys = Keys {
        host: ed25519_key(),
        client: ed25519_key(),
    };
    let files =
        write_fixture(&dir, port, "tester", &keys.host, &keys.client).expect("the fixture's files");
    let options = options(&keys, &sftp_root);
    let server = runtime.block_on(spawn(options, listener));

    Harness {
        runtime,
        server,
        dir,
        session_config: files.session_config,
        password_config: files.password_config,
        unknown_config: files.unknown_config,
    }
}

/// The host as the config resolves it.
fn resolve(config: &Path) -> ResolvedHost {
    let parsed = emuterra_sshconf::IncludeLoader::parse(config).0;
    emuterra_sshconf::resolve(&parsed, ALIAS)
}

/// The verifier that trusts a key the store has never seen, **without saving
/// it** — the decider of the test that needs a later connect to be refused.
struct ConnectOnceDecider;

impl HostKeyDecider for ConnectOnceDecider {
    fn unknown(&self, _request: &UnknownRequest) -> UnknownDecision {
        UnknownDecision::ConnectOnce
    }

    fn changed(&self, _request: &ChangedRequest) -> ChangedDecision {
        ChangedDecision::Cancel
    }
}

/// The asker that counts the questions and answers with the fixture's password.
struct CountingAsker {
    questions: AtomicUsize,
}

impl CountingAsker {
    fn new() -> Self {
        Self {
            questions: AtomicUsize::new(0),
        }
    }

    fn questions(&self) -> usize {
        self.questions.load(Ordering::SeqCst)
    }
}

impl PasswordAsker for CountingAsker {
    fn ask(&self, _question: &PasswordQuestion) -> PasswordAnswer {
        self.questions.fetch_add(1, Ordering::SeqCst);
        PasswordAnswer::Given {
            password: Secret::new(PASSWORD),
            remember: false,
        }
    }
}

/// The factory of password sources, over one cache and one asker.
fn factory(
    cache: &Arc<SessionCache>,
    asker: &Arc<CountingAsker>,
) -> Arc<KeyringPasswordSourceFactory> {
    Arc::new(KeyringPasswordSourceFactory::new(
        Arc::new(MemoryStore::new()),
        PasswordPolicy::Never,
        Arc::clone(cache),
        Arc::clone(asker) as Arc<dyn PasswordAsker>,
        Arc::new(|| false) as Arc<dyn Fn() -> bool + Send + Sync>,
    ))
}

/// The error of a result that must fail.
///
/// It is a function and not `expect_err` because the **success** type of the
/// SFTP client has no `Debug` — and a `Debug` on a client would print the
/// bytes of a session.
fn expect_error<T>(result: Result<T, SftpOpenError>, what: &str) -> SftpOpenError {
    match result {
        Ok(_) => panic!("{what}"),
        Err(error) => error,
    }
}

/// The settings of a test: the schema's own defaults, changed where the test
/// says so.
fn settings(changes: &[(&str, &str)]) -> Settings {
    let mut settings = Settings::default();
    for (key, value) in changes {
        settings
            .set(key, value)
            .unwrap_or_else(|error| panic!("the setting {key} could not be set: {error}"));
    }
    settings
}

/// The listing of the SFTP server's root.
async fn listing(client: &emuterra_core::sftp::SftpSession) -> Vec<String> {
    let mut names: Vec<String> = client
        .listdir(&RemotePath::from_text("/"))
        .await
        .expect("the listing")
        .iter()
        .map(|entry| entry.name.as_str().unwrap_or_default().to_string())
        .collect();
    names.sort();
    names
}

#[test]
fn the_browser_uses_the_terminals_connection() {
    let harness = harness(|keys, root| ServerOptions {
        host_key: keys.host.clone(),
        authorized_keys: vec![keys.client.public_key().clone()],
        subsystem: Some(sftp_handler(root.to_path_buf())),
        ..Default::default()
    });
    let config = harness.session_config.clone();
    let resolved = resolve(&config);

    // The terminal: a shell on the connection.
    let session = emuterra_core::connect(
        &resolved,
        WindowSize::default(),
        Box::new(NoPassword),
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        None,
        emuterra_core::connect::ConnectOptions::default(),
    )
    .expect("the terminal connects");
    assert_eq!(
        harness.server.authentications(),
        1,
        "the terminal must really authenticate — a session that came up without ever \
         asking proves nothing about the channel that comes after it"
    );

    // The browser: a channel on the **same** connection.
    let settings = settings(&[]);
    let client = harness
        .runtime
        .block_on(open_sftp(&session, &settings))
        .expect("the SFTP client opens on the terminal's connection");
    let names = harness.runtime.block_on(listing(&client));
    assert!(
        names.iter().any(|name| name == FILE),
        "the SFTP client must really speak the protocol: {names:?}"
    );

    assert_eq!(
        harness.server.authentications(),
        1,
        "the shell and the SFTP channel must be served by \
         ONE authentication, and the server counted {}",
        harness.server.authentications()
    );
}

#[test]
fn a_refused_channel_shrinks_the_pool_and_says_why() {
    // A server that takes **one** session channel: the shell takes it, and the
    // browser's channel is refused — the ordinary `MaxSessions` case.
    let harness = harness(|keys, root| ServerOptions {
        host_key: keys.host.clone(),
        authorized_keys: vec![keys.client.public_key().clone()],
        subsystem: Some(sftp_handler(root.to_path_buf())),
        max_channels: Some(1),
        ..Default::default()
    });
    let config = harness.session_config.clone();
    let resolved = resolve(&config);
    let session = emuterra_core::connect(
        &resolved,
        WindowSize::default(),
        Box::new(NoPassword),
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        None,
        emuterra_core::connect::ConnectOptions::default(),
    )
    .expect("the terminal connects");

    let settings = settings(&[]);
    let mut pool = ChannelPool::new(Arc::new(session), &settings);
    assert_eq!(
        pool.ceiling(),
        8,
        "the schema's own default of `transfer.max_channels`"
    );

    let error = expect_error(
        harness.runtime.block_on(pool.acquire(&settings)),
        "the server refuses the second channel",
    );
    let message = error.to_string();
    assert!(
        message.contains("ResourceShortage"),
        "the refusal must carry the reason the server gave: {message}"
    );

    // The pool **shrinks** and says why.
    assert_eq!(
        pool.ceiling(),
        0,
        "a refused channel shrinks the pool to the channels that do work"
    );
    let notes = pool.notes();
    assert!(
        notes
            .iter()
            .any(|note| note.contains("refused") && note.contains("ResourceShortage")),
        "the pool must say why it shrank: {notes:?}"
    );
    assert!(
        pool.refusal().is_some(),
        "the refusal must be readable after the fact"
    );

    // And the pool does not keep asking a server that has already said no.
    let again = expect_error(
        harness.runtime.block_on(pool.acquire(&settings)),
        "a pool that was refused does not ask again",
    );
    assert!(
        again.to_string().contains("refused"),
        "the second attempt must carry the same reason: {again}"
    );
}

#[test]
fn a_third_transport_does_not_ask_for_the_password_again() {
    let harness = harness(|keys, root| ServerOptions {
        host_key: keys.host.clone(),
        password: Some(PASSWORD.to_string()),
        subsystem: Some(sftp_handler(root.to_path_buf())),
        ..Default::default()
    });
    let config = harness.password_config.clone();
    let resolved = resolve(&config);

    let cache = Arc::new(SessionCache::new(Duration::from_secs(900)));
    let asker = Arc::new(CountingAsker::new());
    let factory = factory(&cache, &asker);

    // The terminal: the person is asked **once**.
    let (source, outcome) = factory.password_source();
    let _session = emuterra_core::connect(
        &resolved,
        WindowSize::default(),
        source,
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        None,
        emuterra_core::connect::ConnectOptions::default(),
    )
    .expect("the terminal connects");
    outcome.connected();
    assert_eq!(
        asker.questions(),
        1,
        "the terminal must really ask the person once"
    );

    // The extra transports: the **same** cache, so the person is not asked again.
    let settings = settings(&[]);
    let mut pool = TransportPool::new(
        resolved.clone(),
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        Arc::clone(&factory) as Arc<dyn PasswordSourceFactory>,
        &settings,
    );
    assert_eq!(pool.ceiling(), 2, "two extra transports by default");
    let first = harness
        .runtime
        .block_on(pool.acquire(&settings))
        .expect("the first extra transport");
    let second = harness
        .runtime
        .block_on(pool.acquire(&settings))
        .expect("the second extra transport");

    let names = harness.runtime.block_on(listing(&first));
    assert!(
        names.iter().any(|name| name == FILE),
        "the extra transport must really speak the protocol: {names:?}"
    );
    drop(second);

    assert_eq!(
        asker.questions(),
        1,
        "a third transport must not ask for the password \
         again — the person was asked {} time(s)",
        asker.questions()
    );
    assert_eq!(
        harness.server.authentications(),
        3,
        "the terminal and the two extra transports are three authentications"
    );
}

#[test]
fn the_server_budget_caps_extra_transports() {
    let harness = harness(|keys, root| ServerOptions {
        host_key: keys.host.clone(),
        authorized_keys: vec![keys.client.public_key().clone()],
        subsystem: Some(sftp_handler(root.to_path_buf())),
        ..Default::default()
    });
    let config = harness.session_config.clone();
    let resolved = resolve(&config);

    let cache = Arc::new(SessionCache::new(Duration::from_secs(900)));
    let asker = Arc::new(CountingAsker::new());
    let factory = factory(&cache, &asker);
    let (source, outcome) = factory.password_source();
    let _session = emuterra_core::connect(
        &resolved,
        WindowSize::default(),
        source,
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        None,
        emuterra_core::connect::ConnectOptions::default(),
    )
    .expect("the terminal connects");
    outcome.connected();

    // The program may open four, but the server is asked for **one**.
    let settings = settings(&[
        ("transfer.max_ssh_connections", "4"),
        ("transfer.multiconn.server_budget", "1"),
    ]);
    let mut pool = TransportPool::new(
        resolved.clone(),
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        factory as Arc<dyn PasswordSourceFactory>,
        &settings,
    );
    assert_eq!(
        pool.ceiling(),
        1,
        "the smaller of the two numbers is the one that binds"
    );
    harness
        .runtime
        .block_on(pool.acquire(&settings))
        .expect("the one extra transport the budget allows");
    let error = expect_error(
        harness.runtime.block_on(pool.acquire(&settings)),
        "the budget caps the extra transports",
    );
    assert!(
        error.to_string().contains("full"),
        "the refusal must say that the pool is full: {error}"
    );
    assert_eq!(
        harness.server.connections(),
        2,
        "the terminal and **one** extra transport — the budget is per host"
    );
}

#[test]
fn sftp_subsystem_false_execs_the_server() {
    let harness = harness(|keys, root| ServerOptions {
        host_key: keys.host.clone(),
        authorized_keys: vec![keys.client.public_key().clone()],
        subsystem: Some(sftp_handler(root.to_path_buf())),
        ..Default::default()
    });
    let config = harness.session_config.clone();
    let resolved = resolve(&config);
    let session = emuterra_core::connect(
        &resolved,
        WindowSize::default(),
        Box::new(NoPassword),
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        None,
        emuterra_core::connect::ConnectOptions::default(),
    )
    .expect("the terminal connects");

    let settings = settings(&[("ssh.sftp_subsystem", "false")]);
    let client = harness
        .runtime
        .block_on(open_sftp(&session, &settings))
        .expect("the SFTP client opens through exec");
    let names = harness.runtime.block_on(listing(&client));
    assert!(
        names.iter().any(|name| name == FILE),
        "the SFTP client must really speak the protocol: {names:?}"
    );
    let execs = harness.server.execs();
    assert!(
        execs.iter().any(|command| command.trim() == "sftp-server"),
        "the server must have been asked to run `sftp-server`: {execs:?}"
    );
    assert_eq!(
        harness.server.authentications(),
        1,
        "the exec fallback rides the terminal's connection too"
    );
}

#[test]
fn a_host_key_refusal_stops_an_extra_transport() {
    let harness = harness(|keys, root| ServerOptions {
        host_key: keys.host.clone(),
        password: Some(PASSWORD.to_string()),
        subsystem: Some(sftp_handler(root.to_path_buf())),
        ..Default::default()
    });
    // The configuration whose `known_hosts` is **empty**: the key is unknown,
    // and the first connect does not save it — so the extra transport meets
    // the very same unknown key again.
    let config = harness.unknown_config.clone();
    let resolved = resolve(&config);

    let cache = Arc::new(SessionCache::new(Duration::from_secs(900)));
    let asker = Arc::new(CountingAsker::new());
    let factory = factory(&cache, &asker);
    let (source, outcome) = factory.password_source();
    let _session = emuterra_core::connect(
        &resolved,
        WindowSize::default(),
        source,
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(ConnectOnceDecider),
        )),
        None,
        emuterra_core::connect::ConnectOptions::default(),
    )
    .expect("the terminal connects with an unknown key");
    outcome.connected();
    assert_eq!(
        harness.server.authentications(),
        1,
        "the terminal really authenticated"
    );

    let settings = settings(&[]);
    let mut pool = TransportPool::new(
        resolved.clone(),
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        factory as Arc<dyn PasswordSourceFactory>,
        &settings,
    );
    let error = expect_error(
        harness.runtime.block_on(pool.acquire(&settings)),
        "a refused host key stops the extra transport",
    );
    let SftpOpenError::Connection(ConnectError::HostKey { .. }) = &error else {
        panic!("the refusal must be a host-key refusal, not a transport string: {error}");
    };
    assert_eq!(
        harness.server.authentications(),
        1,
        "the refusal must happen **before** the authentication — the server counted {}",
        harness.server.authentications()
    );
    assert!(
        pool.refusal().is_some(),
        "the pool must record why the transport failed"
    );
}
