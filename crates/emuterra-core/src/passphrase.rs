//! The design's passphrase flow: the store is asked **first**, the person is
//! asked only on a miss, and what is remembered is a decision of the
//! **policy**.
//!
//! ## Why the passphrase is keyed by the **fingerprint**
//!
//! The store key is `v1/passphrase:{fingerprint}` and **not**
//! `v1/passphrase:{path}`, and the reason is the difference between two
//! facts:
//!
//! * a key that is **moved** (`mv id_ed25519 id_ed25519.bak`) is the **same
//!   key** — and a passphrase stored under the path would be lost by the move,
//!   so the person would be asked again for a key they have already answered
//!   for;
//! * a key that is **rotated** (a new key written over the old path) is a
//!   **different key** — and a passphrase stored under the path would be
//!   offered for a key it does not open, which is a wrong passphrase asked
//!   for and refused.
//!
//! The fingerprint is the one fact that is the same in the first case and
//! different in the second, so it is the one the store is keyed by.
//!
//! ## The passphrase is stored **after** the key was opened
//!
//! A passphrase that was refused is not remembered: the store would then hold
//! a wrong passphrase under the fingerprint of a key it does not open, and the
//! next attempt would use it and fail. So the source keeps the answer until
//! the engine says the key was **opened** ([`PassphraseSource::accepted`]).
//!
//! ## The person is asked on the **terminal** in the CLI
//!
//! The CLI's reader is `crate::store::read_a_secret` — the same reader the
//! password and the vault's master password use — so a passphrase is refused
//! in the same three places a password is.

use std::sync::{Arc, Mutex, MutexGuard};

use emuterra_secrets::{Secret, SecretKey, SecretStore};
use emuterra_sshcore::{BoxFuture, PassphraseRequest, PassphraseResponse, PassphraseSource};

use crate::password::PasswordPolicy;

/// The key a passphrase is stored under: `v1/passphrase:{fingerprint}`.
///
/// The prefix is the store's own versioning (`v1/`) and the rest is the
/// fingerprint of the **key**, not of the file it is in.
///
/// ## Why the **same** service as the passwords
///
/// A second service would need a second store (and a second unlock of the
/// vault) for the sake of a namespace that the key's own prefix already
/// provides: a passphrase's key starts with `v1/passphrase:` and a password's
/// with `v1/user@host:port`, and the two can never be confused.
pub fn store_key(fingerprint: &str) -> SecretKey {
    SecretKey {
        service: emuterra_secrets::SERVICE_SSH.to_string(),
        user: format!("v1/passphrase:{fingerprint}"),
    }
}

/// The question the person is asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassphraseQuestion {
    /// The key file, as the person should see it.
    pub path: String,
    /// The key's `SHA256:` fingerprint — the store's key.
    pub fingerprint: String,
    /// How many attempts are left.
    pub attempts_left: u8,
    /// Whether "remember the passphrase" may be offered at all.
    pub remember_offered: bool,
    /// Whether it starts **on**.
    pub remember_default: bool,
    /// Where the passphrase would be stored — the store's own name, never a
    /// path to a secret.
    pub stored_where: String,
    /// Why the previous attempt failed, when there was one.
    pub last_error: Option<String>,
}

/// The answer to a [`PassphraseQuestion`].
#[derive(Clone, PartialEq, Eq)]
pub enum PassphraseAnswer {
    /// The person typed a passphrase, and said whether it should be remembered.
    Given { passphrase: Secret, remember: bool },
    /// Nobody answered.
    Cancelled,
}

/// `Debug` is written by hand and prints `«redacted»` for the passphrase.
///
/// A derived one would print it into a test failure, a `tracing` record or a
/// panic message — the same reason `PasswordAnswer` writes its own.
impl std::fmt::Debug for PassphraseAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PassphraseAnswer::Given { remember, .. } => f
                .debug_struct("Given")
                .field("passphrase", &"«redacted»")
                .field("remember", remember)
                .finish(),
            PassphraseAnswer::Cancelled => f.write_str("Cancelled"),
        }
    }
}

/// Who is asked for a passphrase, and how the answer comes back.
///
/// A plain `&self` method returning a plain answer, for the same reason
/// [`crate::password::PasswordAsker`] is one: the question is asked **from the
/// connect thread**, and the answer has to arrive before the key can be
/// opened.
pub trait PassphraseAsker: Send + Sync {
    fn ask(&self, question: &PassphraseQuestion) -> PassphraseAnswer;
}

/// The answer that is waiting to be written down.
#[derive(Debug)]
struct PendingSave {
    key: SecretKey,
    secret: Secret,
    remember: bool,
}

/// The passphrase source: the design's flow, over a [`SecretStore`].
///
/// ## The store is asked **first**
///
/// A key that has been opened once is opened again without a question.
pub struct KeyringPassphraseSource {
    store: Arc<dyn SecretStore>,
    policy: PasswordPolicy,
    asker: Arc<dyn PassphraseAsker>,
    /// The answer that is waiting to be written down, and the fingerprint it
    /// belongs to.
    pending: Mutex<Option<PendingSave>>,
    /// Whether this connect has already provided a passphrase. A **second**
    /// request means the first one was refused.
    provided: bool,
    /// The secret the returned future borrows.
    ///
    /// It cannot live in the future: the response carries a `Secret` that is
    /// **owned**, but the source keeps it anyway so that the value is dropped
    /// with the source and not with the future.
    held: Option<Secret>,
}

impl std::fmt::Debug for KeyringPassphraseSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyringPassphraseSource")
            .field("policy", &self.policy)
            .field("provided", &self.provided)
            .finish()
    }
}

impl KeyringPassphraseSource {
    /// Builds the source.
    pub fn new(
        store: Arc<dyn SecretStore>,
        policy: PasswordPolicy,
        asker: Arc<dyn PassphraseAsker>,
    ) -> Self {
        Self {
            store,
            policy,
            asker,
            pending: Mutex::new(None),
            provided: false,
            held: None,
        }
    }

    /// The policy in force.
    pub fn policy(&self) -> PasswordPolicy {
        self.policy
    }

    /// The design's decision for one request.
    fn decide(&mut self, request: &PassphraseRequest<'_>) -> Option<Secret> {
        let key = store_key(request.fingerprint);
        if self.provided {
            // The previous passphrase was **refused**. The store keeps its
            // value — a passphrase is refused because it was typed wrong, not
            // because the stored one is wrong — and the question says so.
            self.provided = true;
            return self.ask(&key, request, Some(WRONG_PASSPHRASE));
        }
        self.provided = true;

        if self.policy != PasswordPolicy::Never {
            match self.store.get(&key) {
                Ok(Some(secret)) => return Some(secret),
                Ok(None) => {}
                Err(source) => {
                    // A store that cannot be read is not a reason to refuse the
                    // connect: the person can still type the passphrase. The key
                    // goes into the log, never the value.
                    tracing::warn!(
                        fingerprint = %request.fingerprint,
                        error = %source,
                        "the passphrase store could not be read"
                    );
                }
            }
        }
        self.ask(&key, request, None)
    }

    /// Asks the person, and keeps the answer until the key was opened.
    fn ask(
        &mut self,
        key: &SecretKey,
        request: &PassphraseRequest<'_>,
        last_error: Option<&str>,
    ) -> Option<Secret> {
        let question = PassphraseQuestion {
            path: request.path.to_string(),
            fingerprint: request.fingerprint.to_string(),
            attempts_left: request.attempts_left,
            remember_offered: self.policy.offers_remember(),
            remember_default: self.policy.remembers_by_default(),
            stored_where: self.store.display_name().to_string(),
            last_error: last_error.map(str::to_string),
        };
        match self.asker.ask(&question) {
            PassphraseAnswer::Given {
                passphrase,
                remember,
            } => {
                *self.lock() = Some(PendingSave {
                    key: key.clone(),
                    secret: passphrase.clone(),
                    remember,
                });
                Some(passphrase)
            }
            PassphraseAnswer::Cancelled => None,
        }
    }

    /// The lock, whatever a panicking holder left in it.
    fn lock(&self) -> MutexGuard<'_, Option<PendingSave>> {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl PassphraseSource for KeyringPassphraseSource {
    /// Asks for the passphrase, and answers with it — or with a refusal.
    fn request(&mut self, request: PassphraseRequest<'_>) -> BoxFuture<'_, PassphraseResponse> {
        let answer = self.decide(&request);
        match answer {
            Some(secret) => {
                // The value stays in the source while the future exists, and it
                // is dropped with the source — a passphrase that lives in a
                // `String` cannot be un-seen, and the program does not keep one
                // any longer than it has to.
                self.held = Some(secret);
                let held = self
                    .held
                    .as_ref()
                    .expect("the secret was just put into the source");
                // The two `Secret` types are **two crates'** types: the store's
                // (`emuterra-secrets`) and the seam's (`emuterra-sshcore`, which
                // must not depend on the store). The value crosses here and
                // nowhere else.
                Box::pin(async move {
                    PassphraseResponse::Provided(emuterra_sshcore::Secret::new(held.expose()))
                })
            }
            None => Box::pin(async { PassphraseResponse::Cancelled }),
        }
    }

    /// The key was **opened**: the passphrase was right, and it may be written
    /// down.
    ///
    /// The rule is the whole point of this method: a passphrase is stored
    /// **after** it worked, and never before — a store that holds a wrong
    /// passphrase under a key's fingerprint would refuse the right one next
    /// time.
    fn accepted(&mut self, fingerprint: &str) {
        let pending = self.lock().take();
        let Some(pending) = pending else {
            return;
        };
        if pending.key.user != store_key(fingerprint).user {
            // The answer was for another key: it is not written down.
            return;
        }
        if !pending.remember || self.policy == PasswordPolicy::Never {
            return;
        }
        if let Err(source) = self.store.set(&pending.key, &pending.secret) {
            // **The key, never the value.**
            tracing::warn!(
                fingerprint = %fingerprint,
                error = %source,
                "the passphrase was not stored"
            );
        }
    }
}

/// The design: the message of a refused passphrase.
///
/// The same words as the password's — the person typed something that did not
/// open the key — and the same reason: the panel says **why** it is asking
/// again.
const WRONG_PASSPHRASE: &str = "wrong passphrase";

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "MARKER-SECRET-123";

    #[test]
    fn the_answer_never_prints_the_passphrase() {
        let answer = PassphraseAnswer::Given {
            passphrase: Secret::new(SECRET),
            remember: true,
        };
        let text = format!("{answer:?}");
        assert!(!text.contains(SECRET), "{text}");
        assert!(text.contains("«redacted»"), "{text}");
    }

    #[test]
    fn the_store_key_is_the_fingerprint_and_not_the_path() {
        let key = store_key("SHA256:abc");
        assert_eq!(key.user, "v1/passphrase:SHA256:abc");
        assert_eq!(key.service, emuterra_secrets::SERVICE_SSH);
    }
}
