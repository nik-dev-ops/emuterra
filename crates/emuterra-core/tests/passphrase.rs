//! The design's passphrase **store**: keyed by the key's fingerprint, and not by its path.
//!
//! The claims:
//!
//! * a key that is **moved** finds its passphrase (`a_moved_key_still_finds_its_passphrase`)
//!   — the store is keyed by the fingerprint, and the fingerprint does not
//!   change when the file moves;
//! * a key that is **rotated** (a new key at the same path) does **not** find
//!   the old passphrase — the path is the same and the key is not, and a
//!   passphrase stored under the path would be offered for a key it does not
//!   open;
//! * the passphrase is written down **after** the key was opened, and never
//!   before;
//! * the passphrase is in no log, no `Debug` and no error.

use std::sync::{Arc, Mutex};

use emuterra_core::passphrase::{
    store_key, KeyringPassphraseSource, PassphraseAnswer, PassphraseAsker, PassphraseQuestion,
};
use emuterra_core::password::PasswordPolicy;
use emuterra_secrets::{MemoryStore, Secret, SecretStore};
use emuterra_sshcore::{PassphraseRequest, PassphraseResponse, PassphraseSource};

/// The passphrase — the marker is checked so that it does not leak.
const SECRET: &str = "MARKER-SECRET-123";

/// The fingerprint of the key the passphrase belongs to.
const FINGERPRINT: &str = "SHA256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// The asker that answers with a fixed passphrase and records the questions.
struct ScriptedAsker {
    answer: String,
    questions: Arc<Mutex<Vec<PassphraseQuestion>>>,
}

impl ScriptedAsker {
    fn new(answer: &str) -> Self {
        Self {
            answer: answer.to_string(),
            questions: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn questions(&self) -> Arc<Mutex<Vec<PassphraseQuestion>>> {
        Arc::clone(&self.questions)
    }
}

impl PassphraseAsker for ScriptedAsker {
    fn ask(&self, question: &PassphraseQuestion) -> PassphraseAnswer {
        self.questions
            .lock()
            .expect("the lock of the questions")
            .push(question.clone());
        PassphraseAnswer::Given {
            passphrase: Secret::new(self.answer.clone()),
            remember: true,
        }
    }
}

/// The request the engine would make about a key at `path`.
fn request<'a>(path: &'a str, fingerprint: &'a str) -> PassphraseRequest<'a> {
    PassphraseRequest {
        path,
        fingerprint,
        attempts_left: 3,
    }
}

/// The source over a memory store, and the store itself.
fn source(store: &Arc<MemoryStore>, asker: &Arc<ScriptedAsker>) -> KeyringPassphraseSource {
    KeyringPassphraseSource::new(
        Arc::clone(store) as Arc<dyn SecretStore>,
        PasswordPolicy::Always,
        Arc::clone(asker) as Arc<dyn PassphraseAsker>,
    )
}

#[test]
fn the_store_key_is_the_fingerprint() {
    let key = store_key(FINGERPRINT);
    assert_eq!(key.user, format!("v1/passphrase:{FINGERPRINT}"));
}

#[tokio::test]
async fn a_moved_key_still_finds_its_passphrase() {
    let store = Arc::new(MemoryStore::new());
    let asker = Arc::new(ScriptedAsker::new(SECRET));

    // The key is at its **first** path: the passphrase is asked for and
    // remembered.
    {
        let mut source = source(&store, &asker);
        let response = source
            .request(request("/home/user/.ssh/id_ed25519", FINGERPRINT))
            .await;
        assert!(matches!(response, PassphraseResponse::Provided(_)));
        // The key was **opened**: only now may the passphrase be written down.
        source.accepted(FINGERPRINT);
    }

    // The same key, **moved**: the same fingerprint, another path.
    let asker2 = Arc::new(ScriptedAsker::new("a different passphrase"));
    let mut source = source(&store, &asker2);
    let response = source
        .request(request("/home/user/.ssh/keys/new", FINGERPRINT))
        .await;
    match response {
        PassphraseResponse::Provided(secret) => {
            assert_eq!(
                secret.expose(),
                SECRET,
                "the stored passphrase was not used for the moved key"
            );
        }
        PassphraseResponse::Cancelled => panic!("the store did not answer"),
    }
    assert!(
        asker2
            .questions()
            .lock()
            .expect("the lock of the questions")
            .is_empty(),
        "the person must not be asked for a passphrase the store holds"
    );
}

#[tokio::test]
async fn a_rotated_key_at_the_same_path_does_not_reuse_the_old_passphrase() {
    let store = Arc::new(MemoryStore::new());
    let asker = Arc::new(ScriptedAsker::new(SECRET));
    {
        let mut source = source(&store, &asker);
        source
            .request(request("/home/user/.ssh/id_ed25519", FINGERPRINT))
            .await;
        source.accepted(FINGERPRINT);
    }

    // The **same path**, a **different key**: another fingerprint.
    let other = "SHA256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let asker2 = Arc::new(ScriptedAsker::new("the new passphrase"));
    let mut source = source(&store, &asker2);
    let response = source
        .request(request("/home/user/.ssh/id_ed25519", other))
        .await;
    match response {
        PassphraseResponse::Provided(secret) => {
            assert_eq!(
                secret.expose(),
                "the new passphrase",
                "the old passphrase was offered for a key it does not open"
            );
        }
        PassphraseResponse::Cancelled => panic!("the store did not answer"),
    }
    assert_eq!(
        asker2
            .questions()
            .lock()
            .expect("the lock of the questions")
            .len(),
        1,
        "the person must be asked for the new key"
    );
}

#[tokio::test]
async fn a_passphrase_is_not_written_down_before_the_key_was_opened() {
    let store = Arc::new(MemoryStore::new());
    let asker = Arc::new(ScriptedAsker::new(SECRET));
    {
        let mut source = source(&store, &asker);
        source.request(request("/k", FINGERPRINT)).await;
        // **No** `accepted` — the key was not opened.
    }
    assert!(
        store.list().expect("the list of the store").is_empty(),
        "a passphrase that was never used must not be in the store"
    );
}

#[tokio::test]
async fn the_policy_never_offers_to_remember() {
    let store = Arc::new(MemoryStore::new());
    let asker = Arc::new(ScriptedAsker::new(SECRET));
    let mut source = KeyringPassphraseSource::new(
        Arc::clone(&store) as Arc<dyn SecretStore>,
        PasswordPolicy::Never,
        Arc::clone(&asker) as Arc<dyn PassphraseAsker>,
    );
    source.request(request("/k", FINGERPRINT)).await;
    source.accepted(FINGERPRINT);
    assert!(
        store.list().expect("the list of the store").is_empty(),
        "the policy `never` must not write anything down"
    );
}

#[test]
fn the_passphrase_is_in_no_debug_and_no_error() {
    let answer = PassphraseAnswer::Given {
        passphrase: Secret::new(SECRET),
        remember: true,
    };
    let text = format!("{answer:?}");
    assert!(!text.contains(SECRET), "{text}");
    assert!(text.contains("«redacted»"), "{text}");

    // The **question** carries the fingerprint, which is not a secret: it is
    // the store's key, and a person has to see it.
    let question = PassphraseQuestion {
        path: "/home/user/.ssh/id_ed25519".to_string(),
        fingerprint: FINGERPRINT.to_string(),
        attempts_left: 2,
        remember_offered: true,
        remember_default: true,
        stored_where: "the test store".to_string(),
        last_error: None,
    };
    let text = format!("{question:?}");
    assert!(text.contains(FINGERPRINT), "{text}");
}
