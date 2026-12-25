//! The secret store for Emuterra: the OS keyring, the vault and the `Secret`
//! type that cannot be printed.

pub mod backend;
pub mod keychain;
pub mod keyring_index;
pub mod keyring_store;
pub mod remember;
pub mod secret;
pub mod vault;

pub use backend::{
    open_store, portable_note, probe_keyring, rekey, rekey_with, select,
    set_default_idle_lock_seconds, Ask, Backend, BackendChoice, Portable, Selection, UnlockAnswer,
    VaultStore, VaultUnlocker,
};
pub use keychain::{Keychain, MemoryKeychain, OSKeychain};
pub use keyring_index::default_index_path;
pub use keyring_store::{KeyringStore, MemoryStore, SecretStore, DEFAULT_LOCK_OPTIONS};
pub use secret::{Secret, SecretBuffer, SecretError, SecretKey};
pub use vault::{check_kdf_cost_caps, Vault, VaultError, MAX_M_COST, MAX_P_COST, MAX_T_COST};

/// The service name in the OS store for SSH passwords.
pub const SERVICE_SSH: &str = "emuterra.ssh";
/// A separate namespace for the passphrases of private keys.
pub const SERVICE_KEY_PASSPHRASE: &str = "emuterra.keypassphrase";
/// A separate namespace for the passwords of the SOCKS5 proxies.
///
/// The proxy's password is a **secret of its own**, and it is not an SSH
/// password: it is not keyed by a host, a port and a user, but by the
/// **tunnel** that owns the proxy. So it has its own namespace — a password
/// that were stored under `emuterra.ssh` would be found by the SSH reader
/// and offered to a server.
pub const SERVICE_SOCKS: &str = "emuterra.socks";
