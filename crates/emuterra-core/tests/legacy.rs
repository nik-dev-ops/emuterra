//! The design's decision about the **legacy (weak) algorithms**, as tests.
//!
//! ## What is being decided
//!
//! Whether a connect may offer SHA-1, `3des-cbc` and the `ssh-rsa` host key —
//! the algorithms a server from 2004 needs and a server from yesterday does
//! not.
//!
//! ## The three inputs, and why the rule is here
//!
//! * `ssh.legacy_algorithms` — `auto`, `off` or `always`. The **product's**
//!   switch.
//! * `ssh.allow_legacy_algorithms_per_host` — whether a host may ask on its
//!   own.
//!
//! The **rule** is in `emuterra-core` and not in the window, because the
//! window and the CLI must answer it the same way and because this crate must
//! not depend on the schema — so the schema's *words* are read by the caller
//! and the *rule* is here.

use emuterra_core::connect::{legacy_allowed, legacy_profile, LegacySetting};
use emuterra_sshcore::AlgorithmProfile;

/// `off` is `off`, whatever the host says.
#[test]
fn off_is_off_whatever_the_host_says() {
    for flag in [false, true] {
        assert!(
            !legacy_allowed(LegacySetting::Off, true, flag),
            "the product's `off` is the product's: the host flag {flag} changes nothing"
        );
        assert_eq!(
            legacy_profile(LegacySetting::Off, true, flag),
            AlgorithmProfile::Modern
        );
    }
}

/// `always` is `always`, whatever the host says.
#[test]
fn always_is_always_whatever_the_host_says() {
    for flag in [false, true] {
        assert!(
            legacy_allowed(LegacySetting::Always, false, flag),
            "the product's `always` is the product's: the host flag {flag} changes nothing"
        );
        assert_eq!(
            legacy_profile(LegacySetting::Always, false, flag),
            AlgorithmProfile::Legacy
        );
    }
}

/// `auto` is the **host's** answer — and only if the product lets a host ask.
#[test]
fn auto_is_the_host_s_own_answer() {
    assert!(
        legacy_allowed(LegacySetting::Auto, true, true),
        "the host asked, and the product lets it ask"
    );
    assert!(
        !legacy_allowed(LegacySetting::Auto, true, false),
        "the host did not ask"
    );
    assert!(
        !legacy_allowed(LegacySetting::Auto, false, true),
        "the host asked, and the product does not let it ask"
    );
}

/// The setting's **word** is the schema's, and an unknown word is the default.
///
/// The schema drops an invalid enum value with a warning and the program
/// carries on with the default, and this is where that default is applied.
#[test]
fn the_setting_s_word_is_read_and_an_unknown_word_is_the_default() {
    assert_eq!(LegacySetting::parse("off"), LegacySetting::Off);
    assert_eq!(LegacySetting::parse("always"), LegacySetting::Always);
    assert_eq!(LegacySetting::parse("auto"), LegacySetting::Auto);
    assert_eq!(
        LegacySetting::parse("sometimes"),
        LegacySetting::Auto,
        "a word this build does not have is the default, and not a refusal"
    );
    assert_eq!(LegacySetting::default(), LegacySetting::Auto);
}

// ── against a server that offers only the legacy algorithms ────────────────

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use emuterra_core::chain::Hop;
use emuterra_core::connect::LegacyRule;
use emuterra_core::known_hosts::KnownHosts;
use emuterra_core::target::{ConfigTargetResolver, ConnectTarget, TargetProvider};
use emuterra_session::bookmarks::{Bookmark, BookmarkStore};
use emuterra_sshconf::ResolvedHost;
use emuterra_sshcore::test_support::{
    legacy_preferred, rsa_host_key, start, ServerOptions, TestServerHandle,
};
use emuterra_sshcore::{
    AcceptAnyHostKey, AddKeysPolicy, BoxFuture, HostKeyEntry, Password, PasswordRequest,
    PasswordResponse, PasswordSource,
};

const PASSWORD: &str = "fixture-secret";

struct Fixed;

impl PasswordSource for Fixed {
    fn request(&mut self, _request: PasswordRequest<'_>) -> BoxFuture<'_, PasswordResponse<'_>> {
        Box::pin(async { PasswordResponse::Provided(Password::new(PASSWORD)) })
    }
}

/// The product's rule behind a provider that trusts every key.
struct RuleProvider(LegacyRule);

impl TargetProvider for RuleProvider {
    fn hop(&self, _target: &ConnectTarget, _resolved: &ResolvedHost) -> Hop {
        Hop {
            host_key: Arc::new(AcceptAnyHostKey),
            passwords: Box::new(Fixed),
            kbdint: None,
            passphrases: None,
            agent_forward: None,
            agent_add: None,
            add_keys: AddKeysPolicy::No,
            outcome: None,
        }
    }

    fn legacy_algorithms(&self, target: &ConnectTarget, _resolved: &ResolvedHost) -> bool {
        self.0.allows(&target.name)
    }
}

async fn legacy_server() -> TestServerHandle {
    start(ServerOptions {
        preferred: legacy_preferred(),
        host_key: rsa_host_key(),
        password: Some(PASSWORD.to_string()),
        ..Default::default()
    })
    .await
}

/// A rule whose saved hosts `names` ask for the legacy algorithms.
fn rule_for(directory: &Path, names: &[&str]) -> LegacyRule {
    let bookmarks = directory.join("bookmarks.toml");
    let store = BookmarkStore::with_settings(bookmarks.clone(), directory.join("settings.toml"));
    for name in names {
        store
            .upsert(Bookmark {
                name: name.to_string(),
                alias: Some(name.to_string()),
                legacy_algorithms: true,
                ..Default::default()
            })
            .expect("the bookmark");
    }
    LegacyRule::from_settings(&emuterra_session::Settings::default(), Some(bookmarks))
}

fn block(name: &str, address: SocketAddr, more: &str) -> String {
    format!(
        "Host {name}\n    HostName 127.0.0.1\n    Port {}\n    User tester\n{more}",
        address.port()
    )
}

/// Through a jump host the target gets the legacy algorithms its own saved host
/// asks for, and the jump host gets the ones **its** name asks for.
#[test]
fn a_chain_applies_the_rule_to_the_target_and_to_each_hop_by_name() {
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let (jump, target) = runtime.block_on(async { (legacy_server().await, legacy_server().await) });
    let directory = tempfile::tempdir().expect("a directory");
    let config = directory.path().join("config");
    std::fs::write(
        &config,
        block("old-jump", jump.addr, "")
            + &block("old-box", target.addr, "    ProxyJump old-jump\n"),
    )
    .expect("the config");

    let opened = emuterra_core::open_target(
        &ConnectTarget::named("old-box"),
        &ConfigTargetResolver::new(&config),
        Arc::new(RuleProvider(rule_for(
            directory.path(),
            &["old-jump", "old-box"],
        ))),
        emuterra_core::WindowSize::default(),
        8,
    );
    opened.unwrap_or_else(|error| panic!("the chain connects: {error}"));
}

/// Server keys reach a saved host that asks for the legacy algorithms.
#[test]
fn server_keys_connect_to_a_host_that_asks_for_the_legacy_algorithms() {
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let server = runtime.block_on(legacy_server());
    let directory = tempfile::tempdir().expect("a directory");
    let config = directory.path().join("config");
    std::fs::write(&config, block("old-box", server.addr, "")).expect("the config");
    let rule = rule_for(directory.path(), &["old-box"]);

    let opened = emuterra_core::remote_keys::host::Connection::open(
        emuterra_core::remote_keys::host::ConnectInput {
            resolved: emuterra_core::resolve_alias("old-box", &config),
            passwords: Box::new(Fixed),
            passphrases: None,
            verifier: Arc::new(|_| Arc::new(AcceptAnyHostKey)),
            key_dir: directory.path().to_path_buf(),
            legacy_algorithms: rule.allows("old-box"),
        },
    );
    if let Err(error) = opened {
        panic!("connected: {error:?}");
    }
}

/// A rotation reaches such a host too: whatever it stops at, it is not the
/// connect.
#[test]
fn a_rotation_connects_to_a_host_that_asks_for_the_legacy_algorithms() {
    use emuterra_core::rotate::{
        rotate, KeyTarget, KeyType, RotationContext, RotationErrorKind, RotationPlan,
    };

    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let directory = tempfile::tempdir().expect("a directory");
    let old = directory.path().join("work_key");
    let key = emuterra_sshcore::test_support::ed25519_key();
    emuterra_sshcore::test_support::write_private_key(&old, &key).expect("the key");
    let server = runtime.block_on(start(ServerOptions {
        preferred: legacy_preferred(),
        host_key: rsa_host_key(),
        authorized_keys: vec![key.public_key().clone()],
        exec_reply: Some(String::new()),
        ..Default::default()
    }));
    let config = directory.path().join("config");
    std::fs::write(&config, block("old-box", server.addr, "")).expect("the config");
    let resolved = emuterra_core::resolve_alias("old-box", &config);
    let rule = rule_for(directory.path(), &["old-box"]);
    let verifier = |_: &ResolvedHost| -> Arc<dyn emuterra_core::rotate::HostKeyVerifier> {
        Arc::new(AcceptAnyHostKey)
    };

    let result = rotate(
        "old-box",
        &RotationPlan {
            key_type: KeyType::Ed25519,
            passphrase: None,
            remove_old: false,
            key: KeyTarget::Own,
        },
        RotationContext {
            resolved: &resolved,
            passwords: Box::new(emuterra_sshcore::NoPassword),
            passphrases: None,
            verifier: &verifier,
            key_dir: directory.path().to_path_buf(),
            old_identity: Some(old),
            legacy_algorithms: rule.allows("old-box"),
            target: None,
        },
        &|_, _| {},
    );
    if let Err(error) = result {
        assert_ne!(error.kind, RotationErrorKind::Connect, "{error}");
    }
}

/// A parallel run asks each host's saved flag.
#[test]
fn a_run_offers_a_saved_host_the_legacy_algorithms_it_asks_for() {
    use emuterra_parallel::{CancelSignal, HostFacts, OutputSink, Target, TaskRequest};

    struct Quiet;
    impl OutputSink for Quiet {
        fn stdout(&mut self, _bytes: &[u8]) {}
        fn stderr(&mut self, _bytes: &[u8]) {}
    }
    impl CancelSignal for Quiet {
        fn is_cancelled(&self) -> bool {
            false
        }
    }

    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let host_key = rsa_host_key();
    let public = host_key.public_key().clone();
    let server = runtime.block_on(start(ServerOptions {
        preferred: legacy_preferred(),
        host_key,
        password: Some(PASSWORD.to_string()),
        exec_reply: Some("done".to_string()),
        ..Default::default()
    }));
    let directory = tempfile::tempdir().expect("a directory");
    let config = directory.path().join("config");
    let known_hosts = directory.path().join("known_hosts");
    std::fs::write(
        &config,
        block(
            "old-box",
            server.addr,
            &format!(
                "    UserKnownHostsFile {}\n    StrictHostKeyChecking no\n",
                known_hosts.to_string_lossy().replace('\\', "/")
            ),
        ),
    )
    .expect("the config");
    std::fs::write(&known_hosts, "").expect("an empty store");
    KnownHosts::load(std::slice::from_ref(&known_hosts))
        .expect("the store")
        .append(
            &known_hosts,
            "127.0.0.1",
            server.addr.port(),
            &HostKeyEntry::new(public),
            false,
        )
        .expect("the host key");
    let store = Arc::new(emuterra_secrets::MemoryStore::new());
    emuterra_secrets::SecretStore::set(
        store.as_ref(),
        &emuterra_secrets::SecretKey::ssh("127.0.0.1", server.addr.port(), "tester"),
        &emuterra_secrets::Secret::new(PASSWORD),
    )
    .expect("stored");
    let provider = Arc::new(emuterra_core::parallel::NonInteractiveProvider::new(
        store,
        Arc::new(emuterra_core::password::SessionCache::new(
            std::time::Duration::from_secs(60),
        )),
        true,
    ));
    let runner = emuterra_core::parallel::SshRunner::over_config(&config, provider)
        .expect("the runner")
        .with_legacy_rule(rule_for(directory.path(), &["old-box"]));

    let request = TaskRequest {
        target: Target {
            facts: HostFacts {
                alias: "old-box".to_string(),
                user: "tester".to_string(),
                group: String::new(),
                port: String::new(),
                hostname: "127.0.0.1".to_string(),
                tags: Vec::new(),
            },
        },
        command: "true".to_string(),
        missing_tokens: Vec::new(),
    };
    let result = runner.run_blocking(request, &mut Quiet, &Quiet);
    if let Err(error) = result {
        panic!("the host runs: {error}");
    }
}
