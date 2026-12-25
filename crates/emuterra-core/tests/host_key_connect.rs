//! Three claims, and each one is a different instrument:
//!
//! 1. **A trusted host connects.** A session comes up through
//!    `emuterra_core::connect_by_alias`, with a real `russh::server`, a real kex and
//!    a real public-key authentication against a key the server authorises — and the
//!    key the server showed is now in the user's `known_hosts`.
//! 2. **A changed key is refused before authentication.** The server counts every
//!    authentication request it receives; the count must be **zero**. This is what
//!    distinguishes "the connect was refused" from "the connect was made and then
//!    closed", and a refusal after authentication would already have handed the
//!    server a signed request.
//! 3. **The error carries both fingerprints.**
//!
//! Nothing here names `russh`: `emuterra-core` must not depend on it, and the two
//! host keys are therefore held as values whose type is inferred, with the
//! fingerprint computed through [`HostKeyEntry`], which `sshcore` re-exports.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use emuterra_core::host_key::{
    ChangedDecision, ChangedRequest, HostKeyDecider, KnownHostsVerifier, NoDecider,
    UnknownDecision, UnknownRequest,
};
use emuterra_core::known_hosts::{KnownHosts, Lookup};
use emuterra_core::{ConnectError, WindowSize};
use emuterra_sshconf::ResolvedHost;
use emuterra_sshcore::test_support::{ed25519_key, spawn, write_private_key, ServerOptions};
use emuterra_sshcore::{HostKeyEntry, HostKeyRejection, NoPassword};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The alias both phases connect through. `known_hosts` is keyed by the address that
/// was dialled, and that is what OpenSSH records.
const ALIAS: &str = "loopback";

/// The fingerprint of a host key, in the form `known_hosts` and the error speak.
///
/// A macro rather than a function, because a function needs the key's type in its
/// signature and that type is `russh`'s — which this crate must not name.
macro_rules! fingerprint {
    ($key:expr) => {
        HostKeyEntry::new($key.public_key().clone()).fingerprint_sha256
    };
}

/// A directory the test may write in, removed when it goes out of scope.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-tm27-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("the directory of the test");
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// `/` instead of `\`, so the paths written into `ssh/config` are the ones Windows
/// accepts too — this test runs on both.
fn config_value(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// An ephemeral port that is then given up, so both phases can bind **the same**
/// one.
///
/// It has to be the same port.
fn a_free_port() -> u16 {
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a probe listener");
    let port = probe.local_addr().expect("the probe address").port();
    drop(probe);
    port
}

/// Binds `port`, retrying while the previous server's socket is still being closed.
///
/// `TestServerHandle::drop` **aborts** the runner task rather than joining it, so the
/// listener can be held for a moment after the handle is gone. A fixed sleep would be
/// either too short (a flaky test) or too long (every run pays it); the retry stops
/// as soon as it works.
fn bind(runtime: &Runtime, port: u16) -> TcpListener {
    runtime.block_on(async {
        for attempt in 0..100u32 {
            match TcpListener::bind(("127.0.0.1", port)).await {
                Ok(listener) => return listener,
                Err(e) if attempt == 99 => panic!("127.0.0.1:{port} never became free: {e}"),
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(20)).await,
            }
        }
        unreachable!("the loop returns or panics")
    })
}

/// A decider that trusts a host the store has never seen, and **refuses** a changed
/// one.
struct TrustUnknownOnly;

impl HostKeyDecider for TrustUnknownOnly {
    fn unknown(&self, _request: &UnknownRequest) -> UnknownDecision {
        UnknownDecision::TrustAndSave
    }

    fn changed(&self, _request: &ChangedRequest) -> ChangedDecision {
        ChangedDecision::Cancel
    }
}

/// The verifier `connect_by_alias` is about to be given, built from the same
/// `ResolvedHost` the connect itself resolves.
fn verifier(resolved: &ResolvedHost, decider: Arc<dyn HostKeyDecider>) -> Arc<KnownHostsVerifier> {
    Arc::new(KnownHostsVerifier::new(resolved, true, decider))
}

/// Starts a server and hands the handle back, so the caller decides when it dies.
fn raise_and_keep(
    runtime: &Runtime,
    port: u16,
    options: ServerOptions,
) -> emuterra_sshcore::test_support::TestServerHandle {
    let listener = bind(runtime, port);
    runtime.block_on(spawn(options, listener))
}

#[test]
fn t_m2_7_a_changed_host_key_is_refused_before_authentication() {
    let dir = TempDir::new("changed");
    let runtime = Runtime::new().expect("a runtime");
    let port = a_free_port();

    // The user's identity, on disk: `connect` authenticates with the files the
    // config names, so a session needs a real key file and not a key in memory.
    let user_key = ed25519_key();
    let identity = dir.path("id_ed25519");
    write_private_key(&identity, &user_key).expect("the identity file is written");

    let known_hosts = dir.path("known_hosts");
    fs::write(&known_hosts, "").expect("an empty store");
    let config = dir.path("config");
    fs::write(
        &config,
        format!(
            "Host {ALIAS}\n    HostName 127.0.0.1\n    Port {port}\n    User tester\n    \
             IdentityFile {identity}\n    UserKnownHostsFile {known_hosts}\n    \
             StrictHostKeyChecking ask\n",
            identity = config_value(&identity),
            known_hosts = config_value(&known_hosts),
        ),
    )
    .expect("the config is written");

    // Resolved once, from the file on disk — the same source `connect_by_alias`
    // reads, so the verifier and the connect cannot disagree about what the host is.
    let resolved =
        emuterra_sshconf::resolve(&emuterra_sshconf::IncludeLoader::parse(&config).0, ALIAS);
    assert_eq!(
        resolved.port, port,
        "the connect and the verifier must see one port"
    );

    let first_host_key = ed25519_key();
    let first = raise_and_keep(
        &runtime,
        port,
        ServerOptions {
            host_key: first_host_key.clone(),
            authorized_keys: vec![user_key.public_key().clone()],
            ..Default::default()
        },
    );

    let session = emuterra_core::connect_by_alias(
        ALIAS,
        &config,
        WindowSize::default(),
        Box::new(NoPassword),
        verifier(&resolved, Arc::new(TrustUnknownOnly)),
        None,
        emuterra_core::connect::ConnectOptions::default(),
    )
    .expect("the first connect: a trusted host connects");

    assert!(
        first.attempts() >= 1,
        "the first connect must really authenticate — a session that came up without \
         ever asking proves nothing about the key that came before it ({} attempts)",
        first.attempts()
    );

    let store = KnownHosts::load(std::slice::from_ref(&known_hosts)).expect("the store reads");
    assert!(
        matches!(
            store.lookup(
                "127.0.0.1",
                port,
                &HostKeyEntry::new(first_host_key.public_key().clone())
            ),
            Lookup::Match { .. }
        ),
        "\"Trust and remember\" must have written the key the server showed: {}",
        fs::read_to_string(&known_hosts).expect("the store")
    );

    drop(session);
    drop(first);

    let second_host_key = ed25519_key();
    assert_ne!(
        fingerprint!(first_host_key),
        fingerprint!(second_host_key),
        "the two servers must present different keys, or the test proves nothing"
    );
    let second = raise_and_keep(
        &runtime,
        port,
        ServerOptions {
            host_key: second_host_key.clone(),
            authorized_keys: vec![user_key.public_key().clone()],
            ..Default::default()
        },
    );

    let error = emuterra_core::connect_by_alias(
        ALIAS,
        &config,
        WindowSize::default(),
        Box::new(NoPassword),
        verifier(&resolved, Arc::new(NoDecider)),
        None,
        emuterra_core::connect::ConnectOptions::default(),
    )
    .expect_err("a changed host key must not connect");

    assert_eq!(
        second.attempts(),
        0,
        "the connect must be refused **before authentication** — {} \
         authentication request(s) reached the server",
        second.attempts()
    );

    let ConnectError::HostKey { reason, detail } = &error else {
        panic!("a host-key refusal must be its own error, not a transport string: {error}");
    };
    assert_eq!(
        *reason,
        HostKeyRejection::Changed,
        "only a changed key refuses with this reason"
    );
    let detail = detail
        .as_deref()
        .unwrap_or_else(|| panic!("the refusal must carry its sentence: {error}"));
    assert!(
        detail.contains(&fingerprint!(first_host_key)),
        "the error must carry the **recorded** fingerprint, which is the one a person \
         has to recognise: {detail}"
    );
    assert!(
        detail.contains(&fingerprint!(second_host_key)),
        "and the **offered** one: {detail}"
    );
}
