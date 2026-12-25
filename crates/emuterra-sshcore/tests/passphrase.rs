//! The design's passphrase, against a **real** key and a real connection.
//!
//! The key is **generated in the test** — an ed25519 key, encrypted with the
//! marker as its passphrase — so no key from anybody's machine is ever in this
//! repository, and the fixture cannot rot.
//!
//! The claims this file makes:
//!
//! * an encrypted key opens after the **right** passphrase;
//! * a **wrong** one keeps the question coming with the attempts left, and
//!   ends with a **named** error — and the old sentence is **gone**, because a
//!   program that says "this is not implemented" is a program that tells the
//!   truth about a feature it has;
//! * the passphrase is in **no** log, `Debug` or error text.

use crate::support;

use std::num::NonZeroU8;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emuterra_sshcore::{
    connect, AcceptAnyHostKey, AuthMethodKind, AuthMethodUsed, ConnectConfig, ConnectLimits,
    ConnectRequest, PassphraseRequest, PassphraseResponse, PassphraseSource, SshError,
};

/// The passphrase of the encrypted key — the marker is checked so that it does
/// not leak into the log.
const SECRET: &str = "MARKER-SECRET-123";

/// The passphrase that is **wrong**.
const WRONG: &str = "not-the-passphrase";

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

/// The seam that answers with a passphrase and records what it was asked.
struct ScriptedPassphrase {
    /// The answers, in order. The last one is repeated when the list runs
    /// out.
    answers: Vec<String>,
    /// What it was asked: the path, the fingerprint and the attempts left.
    asked: Arc<Mutex<Vec<Asked>>>,
}

/// One question, as the seam saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Asked {
    path: String,
    fingerprint: String,
    attempts_left: u8,
}

impl ScriptedPassphrase {
    fn new(answers: Vec<&str>) -> Self {
        Self {
            answers: answers.into_iter().map(str::to_string).collect(),
            asked: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn asked(&self) -> Arc<Mutex<Vec<Asked>>> {
        Arc::clone(&self.asked)
    }
}

impl PassphraseSource for ScriptedPassphrase {
    fn request(
        &mut self,
        request: PassphraseRequest<'_>,
    ) -> emuterra_sshcore::BoxFuture<'_, PassphraseResponse> {
        self.asked
            .lock()
            .expect("the lock of the asked")
            .push(Asked {
                path: request.path.to_string(),
                fingerprint: request.fingerprint.to_string(),
                attempts_left: request.attempts_left,
            });
        let index = self.asked.lock().expect("the lock of the asked").len() - 1;
        let answer = self
            .answers
            .get(index)
            .cloned()
            .unwrap_or_else(|| self.answers.last().cloned().unwrap_or_default());
        Box::pin(async move { PassphraseResponse::Provided(emuterra_sshcore::Secret::new(answer)) })
    }
}

/// A temporary directory that goes away with the test.
struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "emuterra-passphrase-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&path).expect("the directory of the test");
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An **encrypted** ed25519 key on disk, and the server that accepts it.
///
/// The key is made by the crate's own generator, so the file is in OpenSSH's
/// format and the passphrase is the one the generator was given.
async fn encrypted_key_and_server(tag: &str) -> (TempDir, PathBuf, support::TestServerHandle) {
    let temp = TempDir::new(tag);
    let generated = emuterra_sshcore::keygen::generate(
        &temp.0,
        "id_ed25519",
        emuterra_sshcore::keygen::KeyType::Ed25519,
        Some(SECRET),
    )
    .expect("the encrypted key is generated");
    let server = support::start(support::ServerOptions {
        authorized_keys: vec![generated.public_key.clone()],
        ..Default::default()
    })
    .await;
    (temp, generated.private_path, server)
}

/// The plan: one key file, no password, three attempts.
fn auth_input(identity_files: &[PathBuf]) -> emuterra_sshcore::AuthPlanInput<'_> {
    emuterra_sshcore::AuthPlanInput {
        preferred: vec![AuthMethodKind::PublicKey],
        publickey_allowed: true,
        identity_files,
        identities_only: true,
        agent_available: false,
        max_attempts: NonZeroU8::new(3).expect("not zero"),
        password_prompts: NonZeroU8::new(3).expect("not zero"),
        default_identity_files: &[],
    }
}

#[tokio::test]
async fn an_encrypted_key_opens_after_the_right_passphrase() {
    let (_temp, path, server) = encrypted_key_and_server("right").await;

    let passphrases = ScriptedPassphrase::new(vec![SECRET]);
    let asked = passphrases.asked();
    let connection = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(std::slice::from_ref(&path)),
        passwords: &mut emuterra_sshcore::NoPassword,
        kbdint: None,
        passphrases: Some(Box::new(passphrases)),
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the connection with an encrypted key");

    assert_eq!(
        connection.info().auth_method,
        AuthMethodUsed::PublicKeyFile(path.clone())
    );
    let asked = asked.lock().expect("the lock of the asked");
    assert_eq!(asked.len(), 1, "the passphrase is asked once");
    assert!(
        asked[0].fingerprint.starts_with("SHA256:"),
        "the question must name the key by its fingerprint: {:?}",
        asked[0]
    );
    assert!(
        asked[0].path.ends_with("id_ed25519"),
        "the question must name the file: {:?}",
        asked[0]
    );
}

#[tokio::test]
async fn a_wrong_passphrase_keeps_the_question_coming_and_ends_with_a_named_error() {
    let (_temp, path, server) = encrypted_key_and_server("wrong").await;

    let passphrases = ScriptedPassphrase::new(vec![WRONG]);
    let asked = passphrases.asked();
    let error = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(std::slice::from_ref(&path)),
        passwords: &mut emuterra_sshcore::NoPassword,
        kbdint: None,
        passphrases: Some(Box::new(passphrases)),
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect_err("a wrong passphrase must not open the key");

    // The error **names itself**: it is a passphrase that was refused, and not
    // "the key could not be read".
    assert!(
        matches!(error, SshError::Passphrase { .. }),
        "an unknown fault: {error}"
    );
    let text = error.to_string();
    assert!(
        text.contains("Passphrase"),
        "the message must say what happened: {text}"
    );
    assert!(
        !text.contains(SECRET) && !text.contains(WRONG),
        "the message must not carry the passphrase: {text}"
    );

    // The **attempts**: the bound is `NumberOfPasswordPrompts` (three here),
    // and every question says how many are left.
    let asked = asked.lock().expect("the lock of the asked");
    assert_eq!(
        asked.len(),
        3,
        "the passphrase is asked as often as the config allows"
    );
    assert_eq!(asked[0].attempts_left, 3);
    assert_eq!(asked[1].attempts_left, 2);
    assert_eq!(asked[2].attempts_left, 1);
}

#[tokio::test]
async fn the_old_sentence_about_a_missing_feature_is_gone() {
    let (_temp, path, server) = encrypted_key_and_server("sentence").await;

    let passphrases = ScriptedPassphrase::new(vec![WRONG]);
    let error = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(std::slice::from_ref(&path)),
        passwords: &mut emuterra_sshcore::NoPassword,
        kbdint: None,
        passphrases: Some(Box::new(passphrases)),
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect_err("a wrong passphrase must not open the key");

    let text = error.to_string();
    assert!(
        !text.contains("passphrase support lands"),
        "the sentence that said the feature was not built is still there: {text}"
    );
}

#[tokio::test]
async fn without_a_passphrase_source_an_encrypted_key_is_refused_by_name() {
    let (_temp, path, server) = encrypted_key_and_server("none").await;

    let error = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(std::slice::from_ref(&path)),
        passwords: &mut emuterra_sshcore::NoPassword,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect_err("an encrypted key cannot be opened without a passphrase");

    assert!(
        matches!(error, SshError::Passphrase { .. }),
        "an unknown fault: {error}"
    );
    assert!(
        error.to_string().contains("nobody was asked"),
        "the message must say that there was nobody to ask: {error}"
    );
}

#[tokio::test]
async fn the_passphrase_is_in_no_log_and_no_debug() {
    // The **response** is the one thing that carries the value, and its own
    // `Debug` must not print it — a derived one would put it into a test
    // failure or a `tracing` record.
    let response = PassphraseResponse::Provided(emuterra_sshcore::Secret::new(SECRET));
    let text = format!("{response:?}");
    assert!(
        !text.contains(SECRET),
        "the passphrase went through Debug: {text}"
    );
    assert!(text.contains("«redacted»"), "{text}");

    // And the **question** carries the key's fingerprint, which is not a
    // secret: it is the store's key, and a person has to see it.
    let request = PassphraseRequest {
        path: "/home/user/.ssh/id_ed25519",
        fingerprint: "SHA256:abc",
        attempts_left: 2,
    };
    let text = format!("{request:?}");
    assert!(text.contains("SHA256:abc"), "{text}");
}
