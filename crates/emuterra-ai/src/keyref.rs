//! The **reference** to a key in the credential store — `<service>.<user>`.
//!
//! The store's own shape is `SecretKey { service, user }`, so a reference in
//! a file is the two of them joined by a dot. The **service** is the
//! namespace and the **user** is what is inside it, and the split is made at
//! the **longest service this program knows**:
//!
//! - `emuterra.ssh` — the SSH passwords;
//! - `emuterra.keypassphrase` — the passphrases of the private keys;
//! - `emuterra.ai` — the API keys of the AI.
//!
//! So `emuterra.ai.default.anthropic` is the service `emuterra.ai` and the
//! user `default.anthropic`, and `emuterra.ai.mcp.token` is the service
//! `emuterra.ai` and the user `mcp.token`.
//!
//! ## Why the split is a **refusal** and not a guess
//!
//! A reference that names a service this program does not know is **not**
//! split at some other dot: a key in an unknown namespace is a key nobody
//! can find, and a program that guessed would store it where a person would
//! never look for it. So [`KeyRef::parse`] answers `None`, and the caller
//! says so in a sentence.

use crate::secret::SERVICE_AI;

/// The service the SSH passwords live under.
const SERVICE_SSH: &str = emuterra_secrets::SERVICE_SSH;

/// The service the passphrases of the private keys live under.
const SERVICE_KEY_PASSPHRASE: &str = emuterra_secrets::SERVICE_KEY_PASSPHRASE;

/// The services this program knows — the namespaces of the store.
///
/// The table is **one list**, so a service cannot be added to the store's
/// vocabulary and missed here: a reference to a service that is not in this
/// list is refused, and the list is the vocabulary.
pub const KNOWN_SERVICES: &[&str] = &[SERVICE_SSH, SERVICE_KEY_PASSPHRASE, SERVICE_AI];

/// A reference to a key: the **service** and the **user** inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyRef {
    /// The namespace — `emuterra.ai` for the AI's own keys.
    pub service: String,
    /// What is inside the namespace.
    pub user: String,
}

impl KeyRef {
    /// Splits a reference at the **longest known service**.
    ///
    /// The answer is `None` when the reference names a service this program
    /// does not know, or when it names no user at all. Both are refusals: a
    /// reference that cannot be split is a reference nobody can find.
    ///
    /// The **longest** service is the rule and not the first one: a service
    /// that is a prefix of another service would be split at the wrong dot,
    /// and the two answers would be two different keys.
    pub fn parse(reference: &str) -> Option<(String, String)> {
        let mut found: Option<(&str, &str)> = None;
        for service in KNOWN_SERVICES {
            // The service has to be followed by a dot: `emuterra.aix` is not
            // the service `emuterra.ai` with the user `x`.
            let Some(rest) = reference.strip_prefix(service) else {
                continue;
            };
            let Some(user) = rest.strip_prefix('.') else {
                continue;
            };
            if user.is_empty() {
                continue;
            }
            let better = match found {
                None => true,
                Some((known, _)) => service.len() > known.len(),
            };
            if better {
                found = Some((service, user));
            }
        }
        found.map(|(service, user)| (service.to_string(), user.to_string()))
    }

    /// A reference of its own — the two halves joined by a dot.
    pub fn reference(service: &str, user: &str) -> String {
        format!("{service}.{user}")
    }
}
