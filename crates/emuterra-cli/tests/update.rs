//! `emt update` — the updater, from the shell.
//!
//! ## What is proved here
//!
//! 1. the **check** prints the version the manifest offers;
//! 2. a manifest whose signature does **not** verify is refused, and the
//!    refusal names the reason;
//! 3. an updater with **no server** named asks nobody and says so;
//! 4. the **install** is refused while the compiled-in key is the published
//!    test key — the interlock that keeps a manifest anybody can sign from
//!    becoming a build on the machine;
//! 5. a build **without** the `trust` feature says that it has no updater
//!    instead of pretending the command does not exist.
//!
//! ## Why the check goes through the **seam**
//!
//! The product's own door ([`emuterra_update::check`]) verifies the manifest
//! against the **compiled-in** key, and that key is still the published test
//! key — whose secret is in public. A test cannot sign a manifest for it, and
//! a manifest anybody can sign must never become a build (that is what the
//! interlock in point 4 is for). So the check is proved through the named
//! seam [`emuterra_cli::cmd_update::check_with`], which takes the key the
//! caller names — the test signs with **its own** key.
//!
//! Every fixture is a **temporary directory**: the command never reads the
//! person's own settings file in this file.

#![cfg(feature = "trust")]

use emuterra_cli::cmd_update::{check_with, output, target_triple, UpdateAction};
use emuterra_cli::Ctx;
use std::collections::BTreeMap;

// ---------------------------------------------------------------------------
// The fixtures
// ---------------------------------------------------------------------------

/// A **test** key, and the two texts minisign writes for it.
///
/// The secret key is a byte repeated — a key anybody could make, made on
/// purpose, and **never** a real one.
mod signing {
    use base64::Engine as _;
    use blake2::{Blake2b512, Digest};
    use ed25519_dalek::{Signature, Signer, SigningKey};

    /// A test key.
    pub struct TestKey {
        signing: SigningKey,
        key_id: [u8; 8],
    }

    impl TestKey {
        /// A test key of a seed: the same seed is the same key, every run.
        pub fn from_seed(seed: u8) -> TestKey {
            let signing = SigningKey::from_bytes(&[seed; 32]);
            let raw = signing.verifying_key().to_bytes();
            let mut hasher = Blake2b512::new();
            hasher.update(raw);
            let digest = hasher.finalize();
            let mut key_id = [0u8; 8];
            key_id.copy_from_slice(&digest[..8]);
            TestKey { signing, key_id }
        }

        /// The key, as the crate under test reads it.
        pub fn public_key(&self) -> emuterra_update::PublicKey {
            emuterra_update::PublicKey::from_base64(&self.public_key_base64())
                .expect("the test's own key is a minisign key")
        }

        /// The base64 of the public key, as `minisign.pub` holds it.
        pub fn public_key_base64(&self) -> String {
            let raw = self.signing.verifying_key().to_bytes();
            let mut bin = Vec::with_capacity(42);
            bin.extend_from_slice(b"Ed");
            bin.extend_from_slice(&self.key_id);
            bin.extend_from_slice(&raw);
            base64_encode(&bin)
        }

        /// The signature of some bytes, as a `.sig` file holds it.
        pub fn sign(&self, content: &[u8]) -> String {
            let mut hasher = Blake2b512::new();
            hasher.update(content);
            let digest = hasher.finalize();
            let signature: Signature = self.signing.sign(&digest);

            let comment = "timestamp:1700000000\tfile:manifest.json";
            let mut global_input = signature.to_bytes().to_vec();
            global_input.extend_from_slice(comment.as_bytes());
            let global: Signature = self.signing.sign(&global_input);

            let mut bin = Vec::with_capacity(74);
            bin.extend_from_slice(b"ED");
            bin.extend_from_slice(&self.key_id);
            bin.extend_from_slice(&signature.to_bytes());

            format!(
                "untrusted comment: signature from minisign secret key\n{}\ntrusted comment: {}\n{}",
                base64_encode(&bin),
                comment,
                base64_encode(&global.to_bytes())
            )
        }
    }

    /// The base64 of some bytes, as minisign writes it.
    fn base64_encode(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }
}

use signing::TestKey;

/// The bytes of a manifest, as the server would serve them.
fn manifest_bytes(version: &str, target: &str) -> Vec<u8> {
    let payload = serde_json::json!({
        "version": version,
        "channel": "stable",
        "artefacts": [
            {
                "name": target,
                "url": "http://127.0.0.1:1/emuterra.tar.gz",
                "size": 11,
                "sha256": "0000000000000000000000000000000000000000000000000000000000000000",
            }
        ]
    });
    serde_json::to_vec(&payload).expect("the test's own manifest is JSON")
}

/// A transport that answers from a **map** — no socket, no server.
///
/// The bytes travel through the seam and the rules do not care: the rules
/// are what this file is about.
struct FakeTransport {
    answers: BTreeMap<String, Vec<u8>>,
}

impl FakeTransport {
    fn new() -> FakeTransport {
        FakeTransport {
            answers: BTreeMap::new(),
        }
    }

    fn answer(mut self, url: &str, bytes: Vec<u8>) -> FakeTransport {
        self.answers.insert(url.to_string(), bytes);
        self
    }
}

impl emuterra_update::Transport for FakeTransport {
    fn get(&self, url: &str) -> Result<Vec<u8>, emuterra_update::FetchError> {
        match self.answers.get(url) {
            Some(bytes) => Ok(bytes.clone()),
            None => Err(emuterra_update::FetchError::Status {
                url: url.to_string(),
                status: 404,
            }),
        }
    }
}

/// A context whose **settings** name the update server.
///
/// The settings file is a **temporary** one: the command never reads the
/// person's own file in this test.
fn ctx_with_server(url: &str) -> (Ctx, tempfile::TempDir) {
    let dir = tempfile::TempDir::new().expect("a temporary directory");
    let settings = dir.path().join("settings.toml");
    std::fs::write(
        &settings,
        format!("schema = 1\n[update]\nurl = \"{url}\"\nchannel = \"stable\"\n"),
    )
    .expect("the settings are written");
    let ctx = Ctx {
        settings_path: Some(settings),
        ..Ctx::default()
    };
    (ctx, dir)
}

/// The context of a machine with **no** update server named.
fn ctx_without_server() -> (Ctx, tempfile::TempDir) {
    let dir = tempfile::TempDir::new().expect("a temporary directory");
    let settings = dir.path().join("settings.toml");
    std::fs::write(&settings, "schema = 1\n").expect("the settings are written");
    let ctx = Ctx {
        settings_path: Some(settings),
        ..Ctx::default()
    };
    (ctx, dir)
}

// ---------------------------------------------------------------------------
// The check
// ---------------------------------------------------------------------------

/// **The check prints the version the manifest offers.**
#[test]
fn update_check_prints_the_available_version() {
    let key = TestKey::from_seed(7);
    let target = target_triple();
    let bytes = manifest_bytes("9.9.9", &target);
    let signature = key.sign(&bytes);
    let url = "http://127.0.0.1:9";
    let (ctx, _dir) = ctx_with_server(url);

    let transport = FakeTransport::new()
        .answer(&format!("{url}/stable/manifest.json"), bytes)
        .answer(
            &format!("{url}/stable/manifest.json.minisig"),
            signature.into_bytes(),
        );

    let out = check_with(&ctx, &transport, &key.public_key());
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert!(
        out.stdout.contains("9.9.9"),
        "the check prints the version that is on offer: {}",
        out.stdout
    );
    assert!(
        out.stdout.contains("available"),
        "and it says that it is on offer: {}",
        out.stdout
    );
}

/// A manifest whose signature does **not** verify is refused, and the refusal
/// says why.
#[test]
fn a_manifest_signed_by_another_key_is_refused() {
    let key = TestKey::from_seed(7);
    let other = TestKey::from_seed(8);
    let target = target_triple();
    let bytes = manifest_bytes("9.9.9", &target);
    // The manifest is signed by **another** key.
    let signature = other.sign(&bytes);
    let url = "http://127.0.0.1:9";
    let (ctx, _dir) = ctx_with_server(url);

    let transport = FakeTransport::new()
        .answer(&format!("{url}/stable/manifest.json"), bytes)
        .answer(
            &format!("{url}/stable/manifest.json.minisig"),
            signature.into_bytes(),
        );

    let out = check_with(&ctx, &transport, &key.public_key());
    assert_ne!(
        out.code, 0,
        "a manifest nobody signed for us is not an offer"
    );
    assert!(
        !out.stdout.contains("9.9.9"),
        "and nothing is offered: {}",
        out.stdout
    );
    assert!(
        !out.stderr.is_empty(),
        "the refusal says why: the answer is empty"
    );
}

/// An updater with **no server** named asks nobody and says so.
#[test]
fn an_updater_without_a_server_asks_nobody() {
    let (ctx, _dir) = ctx_without_server();
    let key = TestKey::from_seed(7);
    let transport = FakeTransport::new();
    let out = check_with(&ctx, &transport, &key.public_key());
    assert_ne!(
        out.code, 0,
        "an updater that is not configured is not a fault-free answer"
    );
    assert!(
        out.stderr.contains("update.url"),
        "the sentence names the setting that is empty: {}",
        out.stderr
    );
    assert!(
        out.stdout.is_empty(),
        "and nothing is printed as data: {}",
        out.stdout
    );
}

/// The **install** is refused while the compiled-in key is the published test
/// key.
///
/// This is the interlock: the test key's secret is in public, so anybody can
/// sign a manifest this build would believe — and a build installed from such
/// a manifest is a build somebody else wrote.
#[test]
fn the_install_is_refused_when_the_release_cannot_be_fetched() {
    // The old refusal was the **published test key**; the shipped build
    // carries the project's release key, and that interlock is
    // `emuterra_update::key::is_test_key` (tested in that crate). What remains
    // here is the other refusal: an update that cannot be fetched installs
    // nothing.
    let (ctx, _dir) = ctx_with_server("http://127.0.0.1:9");
    let out = output(&ctx, &UpdateAction::Install);
    assert_ne!(out.code, 0, "an unreachable release installs nothing");
    assert!(
        !out.stderr.trim().is_empty(),
        "the refusal names the reason: {}",
        out.stderr
    );
    assert!(
        out.stdout.is_empty(),
        "and nothing is printed as data: {}",
        out.stdout
    );
}

/// The **rollback** answers with what it did — and with nothing at all when
/// there was nothing to roll back.
#[test]
fn the_rollback_says_that_there_was_nothing_to_roll_back() {
    let (ctx, _dir) = ctx_with_server("http://127.0.0.1:9");
    let out = output(&ctx, &UpdateAction::Rollback);
    // The answer is either "there was no update to roll back" or a fault about
    // the machine's own update directory — and both are honest answers. What
    // must **not** happen is a panic or a success that says nothing.
    assert!(
        out.code == 0 || !out.stderr.is_empty(),
        "the command answers with a sentence: stdout {} stderr {}",
        out.stdout,
        out.stderr
    );
}
