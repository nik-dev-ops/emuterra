//! The **fixture** the chain's tests share.
//!
//! It is a module and not a second copy in every test file: a copy of a
//! fixture is a second implementation of it, and the two would drift.
//!
//! Every address is the loopback and every host name is an example. The two
//! key types are `russh`'s and are **not** named here — `emuterra-core` must
//! not depend on `russh` — so the servers are raised through a macro whose
//! arguments are expressions.

#![allow(
    dead_code,
    reason = "each test binary compiles this module separately and uses a different subset of it"
)]

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_core::chain::{Hop, HopProvider};
use emuterra_core::host_key::{
    ChangedDecision, ChangedRequest, HostKeyDecider, KnownHostsVerifier, UnknownDecision,
    UnknownRequest,
};
use emuterra_sshconf::chain::{validate_chain, ChainError, ConfigResolver};
use emuterra_sshconf::{resolve_with, IncludeLoader, ParsedConfig, ResolveOpts, ResolvedHost};
use emuterra_sshcore::test_support::{
    ed25519_key, public_key_line, spawn, write_private_key, ServerOptions, TestServerHandle,
};
use emuterra_sshcore::{
    BoxFuture, NoPassword, PassphraseRequest, PassphraseResponse, PassphraseSource,
};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

#[path = "certificates.rs"]
pub mod certificates;
#[path = "scp_fixture.rs"]
pub mod scp_fixture;

/// The greeting the target's server sends when the shell is requested.
pub const GREETING: &str = "hello-from-the-target";

/// A directory the test may write in, removed when it goes out of scope.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-chain-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("the directory of the test");
        Self(dir)
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// `/` instead of `\`, so the paths written into `ssh/config` are the ones
/// Windows accepts too — this test runs on both.
pub fn config_value(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Raises a fixture server on an ephemeral port of the loopback.
///
/// A **macro** and not a function: the two key arguments are `russh`'s types,
/// and a function would have to name them — which would put `russh` into
/// `emuterra-core`'s dependencies. The macro's arguments are expressions, so
/// the types are inferred and never written down.
#[macro_export]
macro_rules! raise {
    ($runtime:expr, $host_key:expr, $client_key:expr) => {{
        let listener = $runtime.block_on(async {
            TcpListener::bind(("127.0.0.1", 0))
                .await
                .expect("a listener on the loopback")
        });
        $runtime.block_on(spawn(
            ServerOptions {
                host_key: $host_key,
                authorized_keys: vec![$client_key],
                greeting: Some(GREETING.to_string()),
                ..Default::default()
            },
            listener,
        ))
    }};
}

/// A decider that trusts a host it has never seen and **refuses** a changed
/// one.
///
/// The refusal is the point of the second test: a decider that would replace
/// the key must not even be reached.
pub struct Decider;

impl HostKeyDecider for Decider {
    fn unknown(&self, _request: &UnknownRequest) -> UnknownDecision {
        UnknownDecision::TrustAndSave
    }

    fn changed(&self, _request: &ChangedRequest) -> ChangedDecision {
        ChangedDecision::Cancel
    }
}

/// The provider: **each hop gets its own** verifier and its own password
/// source.
///
/// The verifier is built from the hop's own resolution, so the trust decision
/// of the hop is about the hop.
pub struct Provider {
    pub decider: Arc<dyn HostKeyDecider>,
    /// The design: the passphrase every hop is asked for.
    ///
    /// `None` means nobody is asked: a hop whose key is encrypted then fails
    /// with a **named** error.
    ///
    /// Every hop gets its **own** source — a hop is a different machine with
    /// a different key, and the answer for one of them is not the answer for
    /// the other.
    pub passphrase: Option<String>,
}

/// The passphrase source of the fixture: it answers with one passphrase.
pub struct ScriptedPassphrase {
    answer: String,
}

impl ScriptedPassphrase {
    pub fn new(answer: &str) -> Self {
        Self {
            answer: answer.to_string(),
        }
    }
}

impl PassphraseSource for ScriptedPassphrase {
    fn request(&mut self, _request: PassphraseRequest<'_>) -> BoxFuture<'_, PassphraseResponse> {
        let answer = self.answer.clone();
        Box::pin(async move { PassphraseResponse::Provided(emuterra_sshcore::Secret::new(answer)) })
    }
}

impl HopProvider for Provider {
    fn hop(&self, hop: &ResolvedHost) -> Hop {
        Hop {
            kbdint: None,
            host_key: Arc::new(KnownHostsVerifier::new(
                hop,
                true,
                Arc::clone(&self.decider),
            )),
            passwords: Box::new(NoPassword),
            passphrases: self.passphrase.clone().map(|answer| {
                Box::new(ScriptedPassphrase::new(&answer)) as Box<dyn PassphraseSource>
            }),
            agent_forward: None,
            agent_add: None,
            add_keys: emuterra_sshcore::AddKeysPolicy::No,
            outcome: None,
        }
    }
}

/// The two servers and the files they need.
pub struct Fixture {
    pub _dir: TempDir,
    pub parsed: ParsedConfig,
    pub opts: ResolveOpts,
    pub known_hosts: PathBuf,
    pub hop: TestServerHandle,
    pub target: TestServerHandle,
}

impl Fixture {
    /// The files, the config and the two servers.
    ///
    /// `known_hosts` holds the **right** keys of both servers; the changed-key
    /// test writes a wrong one over the hop's line.
    pub fn new(tag: &str, runtime: &Runtime) -> Self {
        let dir = TempDir::new(tag);
        let user_key = ed25519_key();
        let identity = dir.path("id_ed25519");
        write_private_key(&identity, &user_key).expect("the identity file is written");

        let hop_key = ed25519_key();
        let target_key = ed25519_key();
        let hop = raise!(runtime, hop_key.clone(), user_key.public_key().clone());
        let target = raise!(runtime, target_key.clone(), user_key.public_key().clone());
        let hop_port = hop.addr.port();
        let target_port = target.addr.port();

        let known_hosts = dir.path("known_hosts");
        fs::write(
            &known_hosts,
            format!(
                "[127.0.0.1]:{hop_port} {}\n[127.0.0.1]:{target_port} {}\n",
                public_key_line(&hop_key).expect("the hop key is written"),
                public_key_line(&target_key).expect("the target key is written"),
            ),
        )
        .expect("the store is written");

        let config = dir.path("config");
        fs::write(
            &config,
            format!(
                "Host hop\n    HostName 127.0.0.1\n    Port {hop_port}\n    User tester\n    \
                 IdentityFile {identity}\n    UserKnownHostsFile {known_hosts}\n    \
                 IdentitiesOnly yes\n    StrictHostKeyChecking ask\n    \
                 PreferredAuthentications publickey\n\
                 Host target\n    HostName 127.0.0.1\n    Port {target_port}\n    User tester\n    \
                 ProxyJump hop\n    IdentityFile {identity}\n    \
                 UserKnownHostsFile {known_hosts}\n    IdentitiesOnly yes\n    \
                 StrictHostKeyChecking ask\n    PreferredAuthentications publickey\n",
                identity = config_value(&identity),
                known_hosts = config_value(&known_hosts),
            ),
        )
        .expect("the config is written");

        let (parsed, opts) = load(&config);
        Self {
            _dir: dir,
            parsed,
            opts,
            known_hosts,
            hop,
            target,
        }
    }

    /// The fixture whose **target** uses an **encrypted** key.
    ///
    /// The hop keeps the plain key and the target gets an encrypted one, so
    /// the chain has to ask for a passphrase on its **second** hop — and a
    /// passphrase asked for on one hop is not the answer for the other.
    pub fn with_encrypted_target(tag: &str, runtime: &Runtime, passphrase: &str) -> Self {
        let dir = TempDir::new(tag);
        let user_key = ed25519_key();
        let identity = dir.path("id_ed25519");
        write_private_key(&identity, &user_key).expect("the identity file is written");

        // The **target's** key: encrypted, and generated here so that no key
        // from anybody's machine is ever in this repository.
        let encrypted = emuterra_sshcore::keygen::generate(
            &dir.0,
            "id_ed25519_target",
            emuterra_sshcore::keygen::KeyType::Ed25519,
            Some(passphrase),
        )
        .expect("the encrypted key is generated");

        let hop_key = ed25519_key();
        let target_key = ed25519_key();
        let hop = raise!(runtime, hop_key.clone(), user_key.public_key().clone());
        let target = raise!(runtime, target_key.clone(), encrypted.public_key.clone());
        let hop_port = hop.addr.port();
        let target_port = target.addr.port();

        let known_hosts = dir.path("known_hosts");
        fs::write(
            &known_hosts,
            format!(
                "[127.0.0.1]:{hop_port} {}\n[127.0.0.1]:{target_port} {}\n",
                public_key_line(&hop_key).expect("the hop key is written"),
                public_key_line(&target_key).expect("the target key is written"),
            ),
        )
        .expect("the store is written");

        let config = dir.path("config");
        fs::write(
            &config,
            format!(
                "Host hop\n    HostName 127.0.0.1\n    Port {hop_port}\n    User tester\n    \
                 IdentityFile {identity}\n    UserKnownHostsFile {known_hosts}\n    \
                 IdentitiesOnly yes\n    StrictHostKeyChecking ask\n    \
                 PreferredAuthentications publickey\n\
                 Host target\n    HostName 127.0.0.1\n    Port {target_port}\n    User tester\n    \
                 ProxyJump hop\n    IdentityFile {encrypted_identity}\n    \
                 UserKnownHostsFile {known_hosts}\n    IdentitiesOnly yes\n    \
                 StrictHostKeyChecking ask\n    PreferredAuthentications publickey\n",
                identity = config_value(&identity),
                encrypted_identity = config_value(&encrypted.private_path),
                known_hosts = config_value(&known_hosts),
            ),
        )
        .expect("the config is written");

        let (parsed, opts) = load(&config);
        Self {
            _dir: dir,
            parsed,
            opts,
            known_hosts,
            hop,
            target,
        }
    }

    /// The chain of the target, validated.
    pub fn chain(&self, max_depth: usize) -> Result<Vec<ResolvedHost>, ChainError> {
        let resolver = ConfigResolver::new(self.parsed.clone(), self.opts.clone());
        let target = resolve_with(&self.parsed, "target", &self.opts);
        validate_chain(&target, &resolver, max_depth)
    }

    /// The store with a **wrong** key for the hop.
    pub fn break_the_hop_key(&self) {
        let wrong = ed25519_key();
        let wrong_line = public_key_line(&wrong).expect("the wrong key is written");
        let mut text = fs::read_to_string(&self.known_hosts).expect("the store reads");
        // Only the hop's line is replaced: the target's line stays right, so
        // the test proves that the **hop** is what stopped the chain.
        let mut out = String::new();
        for line in text.lines() {
            if line.contains(&format!("]:{}", self.hop.addr.port())) {
                out.push_str(&format!(
                    "[127.0.0.1]:{} {}\n",
                    self.hop.addr.port(),
                    wrong_line
                ));
            } else {
                out.push_str(line);
                out.push('\n');
            }
        }
        text.clear();
        fs::write(&self.known_hosts, out).expect("the store is written");
    }
}

/// The parsed config and the resolve options of a config file.
pub fn load(path: &Path) -> (ParsedConfig, ResolveOpts) {
    let parsed = IncludeLoader::parse(path).0;
    let opts = ResolveOpts::new(path.parent().unwrap_or(path));
    (parsed, opts)
}

/// Reads the greeting, with a **named** bound.
///
/// Every wait in a test is bounded: a test that waits for ever is a test that
/// hangs the suite instead of failing.
pub fn read_greeting(session: &mut emuterra_sshcore::sync_session::SyncSession) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut text = String::new();
    let mut buf = [0u8; 256];
    while Instant::now() < deadline {
        match session.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                text.push_str(&String::from_utf8_lossy(&buf[..n]));
                if text.contains(GREETING) {
                    return text;
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => panic!("the read failed: {e}"),
        }
    }
    text
}

/// The lock around the **process-wide** connect tuning, and the schema's own
/// defaults it puts back.
///
/// ## Why a test needs it at all
///
/// `ssh.channel_window_size` and `ssh.connection_attempts` are handed over
/// once: `set_connect_tuning_from_settings` writes one global value, and every
/// connect after that reads it — that is the product's rule, and the fact the
/// `ssh_settings` tests are written to prove. A test that writes the global
/// and then asks the connect what it carries is therefore measuring **shared**
/// state, and `cargo test` gives it company: one binary, a thread per core,
/// and the tests that hand values over start at the same instant.
///
/// That is why
/// `ssh_settings::the_channel_window_the_settings_name_is_the_window_the_connect_carries`
/// fails under load, and often when the two tests that write the
/// global are left alone together: the other test's `set` lands between this
/// test's `set` and its read, and the answer is that test's number — the
/// schema's own 2 MiB against the 65 536 that had just been written. Nothing
/// about the product moved; two owners of one process value read it at once.
///
/// The guard is the honest instrument: it owns the process for the length of
/// the hand-over **and** the read that proves it, and puts the schema's own
/// defaults back on the way out, so no test leaves the connects that follow
/// reading a number of its own. Restoring the defaults is not a nicety: the
/// tuning is the window every other test in this binary transfers through.
pub struct ConnectTuning(std::sync::MutexGuard<'static, ()>);

/// Takes the process's connect tuning for the duration of one measurement.
///
/// A poisoned lock is taken anyway: the lock guards a test fixture's view of
/// a global, and a test that panicked holding it has left nothing a later one
/// cannot read correctly.
pub fn connect_tuning_lock() -> ConnectTuning {
    /// One lock for the whole binary: the tests that hand the settings over
    /// are the only ones that write the global, and they are in one file.
    static TUNING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ConnectTuning(
        TUNING
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    )
}

impl Drop for ConnectTuning {
    fn drop(&mut self) {
        // The lock is still held here: the field drops after this body runs,
        // so the defaults go back before another test can write over them.
        emuterra_core::connect::set_connect_tuning_from_settings(
            &emuterra_session::Settings::default(),
        );
    }
}
