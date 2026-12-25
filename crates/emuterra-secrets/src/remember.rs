//! The **remembered master password** of the vault.
//!
//! ## What it is
//!
//! An opt-in copy of the master password, **sealed by the platform**, so a
//! vault on a trusted computer opens without the question. The copy is bound
//! to the vault's own random salt ([`crate::Vault::id_of`]): a master change
//! writes a vault with a new salt, so the old copy stops opening by itself, and
//! a sidecar beside another vault never opens at all.
//!
//! * **Windows** — DPAPI in the current user's scope
//!   ([`emuterra_fsutil::win_dpapi`]); the sealed blob is in the sidecar.
//! * **Linux** — the Secret Service through the `keyring` stack; the sidecar
//!   holds no secret and only marks that the keyring holds one. Without a
//!   keyring that answers, the option is not offered ([`availability`]).
//!
//! ## The sidecar
//!
//! `vault.dat` → `vault.remember`: `VREM`, a format byte, a kind byte, and the
//! sealed payload. Written owner-only and atomically by `emuterra-fsutil`.
//!
//! ## What a failure does
//!
//! It removes the **sidecar only** (never the vault) and says why, in one of the
//! two sentences below, so the master-password panel can lead with it.

use crate::keychain::Keychain;
use crate::secret::{Secret, SecretKey};
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(not(windows))]
use std::sync::OnceLock;
use zeroize::Zeroizing;

/// The service the Linux keyring entry lives under.
pub const SERVICE_REMEMBER: &str = "emuterra.vault-remember";

/// The panel's first line when the remembered copy could not be opened on this
/// computer. The UI maps it to its catalogue row.
pub const REMEMBERED_REFUSED: &str =
    "the remembered master password could not be opened on this computer (another user or \
     machine saved it, or the file was changed), so it was forgotten";

/// The panel's first line when the remembered copy no longer opens the vault.
pub const REMEMBERED_WRONG: &str =
    "the remembered master password no longer opens this vault (the master password was \
     changed), so it was forgotten";

const MAGIC: &[u8; 4] = b"VREM";
const FORMAT: u8 = 1;
/// The payload is a DPAPI blob.
pub const KIND_DPAPI: u8 = 1;
/// The payload is empty; the keyring holds the value.
pub const KIND_KEYRING: u8 = 2;
const ENTROPY_DOMAIN: &[u8] = b"vault-remember/v1\0";

/// The sidecar beside a vault: `vault.dat` → `vault.remember`.
pub fn sidecar_path(vault: &Path) -> PathBuf {
    vault.with_extension("remember")
}

/// Whether a remembered master password is on disk for this vault.
pub fn is_remembered(vault: &Path) -> bool {
    sidecar_path(vault).is_file()
}

/// The bytes a seal is bound to: a domain and the vault's salt.
pub fn entropy(vault_id: &[u8; 16]) -> Vec<u8> {
    let mut out = ENTROPY_DOMAIN.to_vec();
    out.extend_from_slice(vault_id);
    out
}

/// How a platform seals the master password.
pub trait Sealer: Send + Sync {
    /// The sidecar's kind byte for this sealer.
    fn kind(&self) -> u8;
    /// Seals `master`, bound to `entropy`; the result is the sidecar's payload.
    fn seal(&self, vault: &Path, entropy: &[u8], master: &[u8]) -> Result<Vec<u8>, String>;
    /// Opens a payload [`Sealer::seal`] made. Any mismatch is an error.
    fn unseal(
        &self,
        vault: &Path,
        entropy: &[u8],
        payload: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, String>;
    /// Removes what the sealer keeps outside the sidecar (the keyring entry).
    fn erase(&self, vault: &Path) {
        let _ = vault;
    }
}

/// DPAPI, current user (Windows).
#[cfg(windows)]
#[derive(Debug, Default, Clone, Copy)]
pub struct DpapiSealer;

#[cfg(windows)]
impl Sealer for DpapiSealer {
    fn kind(&self) -> u8 {
        KIND_DPAPI
    }

    fn seal(&self, _vault: &Path, entropy: &[u8], master: &[u8]) -> Result<Vec<u8>, String> {
        emuterra_fsutil::win_dpapi::protect(master, entropy).map_err(|e| e.to_string())
    }

    fn unseal(
        &self,
        _vault: &Path,
        entropy: &[u8],
        payload: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, String> {
        emuterra_fsutil::win_dpapi::unprotect(payload, entropy)
            .map(Zeroizing::new)
            .map_err(|e| e.to_string())
    }
}

/// A keychain (the Secret Service on Linux) holds the value; the sidecar only
/// marks it. Generic so the logic is tested with an in-memory keychain.
pub struct KeyringSealer<K: Keychain> {
    keychain: K,
}

impl<K: Keychain> KeyringSealer<K> {
    /// A sealer over `keychain`.
    pub fn new(keychain: K) -> Self {
        Self { keychain }
    }

    fn key(vault: &Path) -> SecretKey {
        SecretKey {
            service: SERVICE_REMEMBER.to_string(),
            user: vault.display().to_string(),
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl<K: Keychain> Sealer for KeyringSealer<K> {
    fn kind(&self) -> u8 {
        KIND_KEYRING
    }

    fn seal(&self, vault: &Path, entropy: &[u8], master: &[u8]) -> Result<Vec<u8>, String> {
        let master = std::str::from_utf8(master).map_err(|_| "not UTF-8".to_string())?;
        let value = Secret::new(format!("{}\n{master}", hex(entropy)));
        self.keychain
            .write(&Self::key(vault), &value)
            .map_err(|e| e.to_string())?;
        Ok(Vec::new())
    }

    fn unseal(
        &self,
        vault: &Path,
        entropy: &[u8],
        _payload: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, String> {
        let stored = self
            .keychain
            .read(&Self::key(vault))
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "the keyring holds no remembered master password".to_string())?;
        let (bound, master) = stored
            .expose()
            .split_once('\n')
            .ok_or_else(|| "the keyring entry is malformed".to_string())?;
        if bound != hex(entropy) {
            return Err("the keyring entry belongs to another vault".into());
        }
        Ok(Zeroizing::new(master.as_bytes().to_vec()))
    }

    fn erase(&self, vault: &Path) {
        let _ = self.keychain.remove(&Self::key(vault));
    }
}

/// Whether this computer can remember the master password, and why not.
///
/// Windows always can (DPAPI). Elsewhere the OS keyring has to answer its
/// probe; the answer is cached for the process, because the panel asks it
/// while it is drawn.
pub fn availability() -> Result<(), String> {
    #[cfg(windows)]
    {
        Ok(())
    }
    #[cfg(not(windows))]
    {
        static PROBE: OnceLock<Result<(), String>> = OnceLock::new();
        PROBE.get_or_init(crate::backend::probe_keyring).clone()
    }
}

/// The platform's sealer, or why there is none.
pub fn platform_sealer() -> Result<Arc<dyn Sealer>, String> {
    availability()?;
    #[cfg(windows)]
    {
        Ok(Arc::new(DpapiSealer))
    }
    #[cfg(not(windows))]
    {
        Ok(Arc::new(KeyringSealer::new(
            crate::keychain::OSKeychain::new(),
        )))
    }
}

/// Seals `master` for `vault` and writes the sidecar.
///
/// The caller has checked that `master` opens the vault: this function does not
/// run the KDF a second time.
pub fn seal(vault: &Path, master: &Secret, sealer: &dyn Sealer) -> Result<(), String> {
    let id = crate::Vault::id_of(vault).map_err(|e| e.to_string())?;
    let payload = sealer.seal(vault, &entropy(&id), master.expose().as_bytes())?;
    let mut bytes = MAGIC.to_vec();
    bytes.push(FORMAT);
    bytes.push(sealer.kind());
    bytes.extend_from_slice(&payload);
    emuterra_fsutil::write_atomic_detailed(&sidecar_path(vault), &bytes).map_err(|e| e.to_string())
}

/// What [`recall`] found.
pub enum Recall {
    /// No sidecar: nothing is remembered.
    Absent,
    /// The remembered master password. It has not been tried on the vault yet.
    Master(Secret),
    /// A sidecar that could not be opened; it has been removed. The reason is
    /// [`REMEMBERED_REFUSED`].
    Stale(&'static str),
}

impl std::fmt::Debug for Recall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Recall::Absent => f.write_str("Absent"),
            Recall::Master(_) => f.write_str("Master(«redacted»)"),
            Recall::Stale(r) => f.debug_tuple("Stale").field(r).finish(),
        }
    }
}

/// Opens the remembered master password of `vault`, if there is one.
///
/// Any failure removes the sidecar (and the keyring entry) and answers
/// [`Recall::Stale`]; the vault itself is never touched.
pub fn recall(vault: &Path, sealer: &dyn Sealer) -> Recall {
    let path = sidecar_path(vault);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Recall::Absent,
        Err(_) => return stale(vault, sealer),
    };
    if bytes.len() < 6 || &bytes[..4] != MAGIC || bytes[4] != FORMAT || bytes[5] != sealer.kind() {
        return stale(vault, sealer);
    }
    let Ok(id) = crate::Vault::id_of(vault) else {
        return stale(vault, sealer);
    };
    match sealer.unseal(vault, &entropy(&id), &bytes[6..]) {
        Ok(plain) => match std::str::from_utf8(&plain) {
            Ok(text) if !text.is_empty() => Recall::Master(Secret::new(text)),
            _ => stale(vault, sealer),
        },
        Err(_) => stale(vault, sealer),
    }
}

fn stale(vault: &Path, sealer: &dyn Sealer) -> Recall {
    let _ = forget(vault, Some(sealer));
    Recall::Stale(REMEMBERED_REFUSED)
}

/// Forgets the remembered master password: removes the sidecar and what the
/// sealer keeps elsewhere. `Ok(true)` when a sidecar was there.
pub fn forget(vault: &Path, sealer: Option<&dyn Sealer>) -> Result<bool, String> {
    if let Some(sealer) = sealer {
        sealer.erase(vault);
    }
    match std::fs::remove_file(sidecar_path(vault)) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!(
            "cannot remove {}: {e}",
            sidecar_path(vault).display()
        )),
    }
}
