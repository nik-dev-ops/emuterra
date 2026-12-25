//! The AI's **own** place in the credential store.
//!
//! The key of an AI profile is a secret like any other: it lives in the OS
//! keyring, or in the encrypted vault file where the machine has no keyring,
//! and it is **never** in `ai.toml`. The file holds a **reference** to it —
//! [`crate::keyref`] — and this module is the other half: the store's access
//! for the AI's namespace.
//!
//! ## Why the AI has a service of its own
//!
//! The store's keys are `(service, user)` pairs, and the services are
//! namespaces: the SSH passwords live under `emuterra.ssh`, the passphrases
//! of the private keys under `emuterra.keypassphrase`. The API keys live
//! under `emuterra.ai`, so a key of one kind can never be listed as a key of
//! another kind — `emt secret ls` shows the passwords and the
//! passphrases, and `emt ai key ls` shows the AI's own keys and
//! nothing else.
//!
//! ## Why the **selection** is an argument
//!
//! The backend — the OS keyring or the vault file — is chosen **once**, by
//! the product, out of `secrets.backend` and the portable rule. The AI's
//! store is opened over **that** selection, so a machine with no keyring
//! keeps the AI's key in the same vault as the passwords, and a portable copy
//! keeps it in the vault too. A store built in a second place is two stores.

use std::path::Path;
use std::sync::Arc;

use emuterra_secrets::backend::Selection;
use emuterra_secrets::{Secret, SecretError, SecretKey, SecretStore, VaultUnlocker};

/// The service the AI's keys live under.
pub const SERVICE_AI: &str = "emuterra.ai";

/// The AI's access to the credential store.
pub struct AiStore {
    store: Arc<dyn SecretStore>,
}

impl AiStore {
    /// Opens the store over the **chosen** backend, for the AI's service.
    ///
    /// The selection is the product's own — the same `secrets.backend` choice
    /// and the same portable rule — so the AI's key lands in the same kind of
    /// store as the passwords do.
    pub fn open(
        selection: &Selection,
        vault_path: &Path,
        unlocker: Arc<dyn VaultUnlocker>,
    ) -> Self {
        Self {
            store: emuterra_secrets::backend::open_store(
                selection, SERVICE_AI, vault_path, unlocker,
            ),
        }
    }

    /// A store the caller chose — the seam the tests use.
    ///
    /// The real store is a side effect on the person's machine, and a test
    /// that wrote a key into it would be a test that changes the world.
    pub fn from_store(store: Arc<dyn SecretStore>) -> Self {
        Self { store }
    }

    /// The store itself.
    pub fn store(&self) -> &Arc<dyn SecretStore> {
        &self.store
    }

    /// The key of one field of one profile.
    ///
    /// The **user** is `{profile}.{field}` — so the profile `default` and the
    /// field `anthropic` are the user `default.anthropic`, and the reference
    /// is `emuterra.ai.default.anthropic`.
    pub fn key(profile: &str, field: &str) -> SecretKey {
        SecretKey {
            service: SERVICE_AI.to_string(),
            user: user_of(profile, field),
        }
    }

    /// The reference a profile names: `emuterra.ai.<profile>.<field>`.
    pub fn reference(profile: &str, field: &str) -> String {
        format!("{SERVICE_AI}.{}", user_of(profile, field))
    }

    /// The **references** of the stored keys — never a value.
    pub fn list(&self) -> Result<Vec<String>, SecretError> {
        let mut references: Vec<String> = self
            .store
            .list()?
            .into_iter()
            .filter(|key| key.service == SERVICE_AI)
            .map(|key| format!("{}.{}", key.service, key.user))
            .collect();
        references.sort();
        Ok(references)
    }

    /// The key of one field — `None` when it is not there.
    pub fn get(&self, profile: &str, field: &str) -> Result<Option<Secret>, SecretError> {
        self.store.get(&Self::key(profile, field))
    }

    /// Writes one key.
    pub fn set(&self, profile: &str, field: &str, secret: &Secret) -> Result<(), SecretError> {
        self.store.set(&Self::key(profile, field), secret)
    }

    /// Removes one key.
    pub fn delete(&self, profile: &str, field: &str) -> Result<(), SecretError> {
        self.store.delete(&Self::key(profile, field))
    }

    /// Prepares the store for use — and **asks the person** if that is what it
    /// takes.
    ///
    /// The store never asks by itself; the caller decides where to ask from.
    pub fn prepare(&self) -> Result<(), SecretError> {
        self.store.prepare()
    }

    /// Prepares the store for a **reading** command — and does not create a
    /// vault that is not there.
    ///
    /// A listing must not leave a file on the person's machine as a side
    /// effect of being run.
    pub fn prepare_existing(&self) -> Result<(), SecretError> {
        self.store.prepare_existing()
    }
}

/// The **user** of one field of one profile — `{profile}.{field}`.
///
/// The pair is the user and not the profile alone, because one profile may
/// hold more than one key (the provider's key and the MCP server's token),
/// and the two must not be one another's.
fn user_of(profile: &str, field: &str) -> String {
    format!("{profile}.{field}")
}
