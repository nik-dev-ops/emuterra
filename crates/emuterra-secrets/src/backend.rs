//! Which store the passwords go into, and the **vault** as that store.
//!
//! ## The decision this module carries
//!
//! | Platform | Primary | Backup |
//! |---|---|---|
//! | Windows 10+ | Windows Credential Manager | an encrypted vault file |
//! | Linux (desktop) | Secret Service | an encrypted vault file |
//! | Linux (headless, ssh has no DBus) | **a vault file** | — |
//!
//! A headless Linux (a server, a container, a WSL session without a Secret Service) has no
//! keyring at all, and without this module such a machine **cannot remember a password**.
//!
//! ## Why the choice is a **setting** and not a constant
//!
//! Because the person decides: a machine with a keyring that the keyring of
//! cannot serve (a locked keyring, a D-Bus that is not up) is a machine where
//! the vault is the answer, and a person who wants the vault on a desktop with
//! a keyring has to be able to say so. `secrets.backend` is that switch
//! (`auto` · `keyring` · `vault`), and its default is `auto`:
//!
//! * `auto` — the keyring if it **answers a probe**, the vault otherwise. The
//!   probe is what makes the difference between "there is no keyring" and "the
//!   keyring is there and empty", and it is a *separate* question from "is
//!   there a password for this host".
//! * `keyring` — the keyring, whatever the probe says. The store reports its
//!   own faults; a person who asked for it gets it.
//! * `vault` — the vault, without asking.
//!
//! ## Why the answer carries a **sentence** and not only a backend
//!
//! Because "the program silently stopped using the system keychain" is a fact the person has to
//! hear: the password panel says where a password would go, and that sentence has to be true.
//! The note is *"the OS keyring is not available (<reason>): using the vault at <path>"*, and
//! it is shown **once** — on the window's status strip, and on the CLI's standard error.
//!
//! ## Why a **portable copy** never reaches the keyring
//!
//! A `portable.flag` beside the executable makes the program a copy that lives
//! on a stick, and such a copy **must not** write into the machine it happens
//! to be running on. The operating system's credential store is exactly that —
//! on Windows it is the credential manager, and a secret written there belongs
//! to the host machine and not to the copy. So the copy uses the **vault
//! file**, which lives beside it, and the **probe never runs**: the probe is
//! the only door to the credential store, and a copy that must not write there
//! has no reason to knock.
//!
//! ## Why the vault asks for its master password **lazily**
//!
//! The window asks for it through the **prompt bridge**, and the bridge is answered by the
//! **event loop** — so the question has to be asked from a worker, and the answer has to arrive
//! before the store is used. The store therefore **never asks by itself**:
//! [`SecretStore::prepare`] is the one call that unlocks, and it is made where asking is safe
//! (a worker). A store that is not prepared says so ("the vault is locked") instead of blocking
//! a thread that cannot answer — a window's own thread would wait for a panel that only the
//! event loop can draw.

use crate::keychain::{Keychain, OSKeychain};
use crate::keyring_store::{KeyringStore, SecretStore};
use crate::secret::{Secret, SecretError, SecretKey};
use crate::vault::{Vault, VaultError};

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Which store the product uses — the value of `secrets.backend`.
///
/// ## Why the list is written **here** and in the schema
///
/// The schema (`emuterra-session`) cannot depend on this crate (it would pull
/// the crypto into every consumer of the settings), so the three names are
/// written twice — and **checked**: `crates/emuterra-secrets/tests/backend.rs`
/// reads `defaults.rs` as text and asserts that the list here and the list in
/// the schema are the same. A name that is added to one and missed in the other
/// fails a test instead of being a name the settings accept and nothing
/// implements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackendChoice {
    /// The keyring if it answers a probe, the vault otherwise.
    Auto,
    /// The keyring, whatever the probe says.
    Keyring,
    /// The vault, without asking.
    Vault,
}

impl BackendChoice {
    /// The three names, in the order the schema lists them.
    pub const ALL: [&'static str; 3] = ["auto", "keyring", "vault"];

    /// The name of this choice, as the setting spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Keyring => "keyring",
            Self::Vault => "vault",
        }
    }

    /// The choice a name stands for.
    ///
    /// `None` for a name this build does not know — the schema refuses such a
    /// value, so a caller that reads the setting through `Settings` never sees
    /// one, and a caller that reads the raw file does and has to decide.
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim() {
            "auto" => Some(Self::Auto),
            "keyring" => Some(Self::Keyring),
            "vault" => Some(Self::Vault),
            _ => None,
        }
    }

    /// The choice a name stands for, with the **default** for a name this build
    /// does not know.
    ///
    /// The default is `auto` because it is the schema's default: a name the
    /// schema does not accept is normalised to the default when the settings are
    /// loaded, and this function does the same for a caller that reads the raw
    /// value. Two places that answer "what does an unknown name mean" must
    /// answer the same thing.
    pub fn parse_or_default(name: &str) -> Self {
        Self::parse(name).unwrap_or(Self::Auto)
    }
}

/// The store that was chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// The operating system's own credential store.
    Keyring,
    /// The encrypted vault file.
    Vault,
}

/// What the selection decided, and **why**.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    /// The store that will be used.
    pub backend: Backend,
    /// The sentence the person has to hear — `None` when nothing surprising
    /// happened.
    pub note: Option<String>,
}

/// The note the selection carries when the keyring was not available.
///
/// The wording is fixed, because it is **quoted** in the tests and in the
/// documentation: *"the OS keyring is not available (`reason`): using the vault
/// at `path`"*.
pub fn vault_note(reason: &str, vault_path: &Path) -> String {
    format!(
        "the OS keyring is not available ({reason}): using the vault at {}",
        vault_path.display()
    )
}

/// The note the selection carries in **portable mode**.
///
/// A different sentence from [`vault_note`], because the two say different
/// things: `vault_note` says the keyring **could not** be used, and portable
/// mode says it **must not** be used — the copy on the stick is not allowed to
/// write into the machine it happens to be running on.
pub fn portable_note(vault_path: &Path) -> String {
    format!(
        "portable mode: the OS credential store is not used, the vault at {} is",
        vault_path.display()
    )
}

/// Whether the program runs as a **portable copy**.
///
/// A portable copy keeps every file beside its own executable and **must not**
/// write into the machine it is running on, so the operating system's
/// credential store is not an option for it — on Windows that store *is* the
/// credential manager, and writing there would put a secret of the copy into
/// the host machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Portable {
    /// An ordinary installation — the backend is the setting's choice.
    No,
    /// A portable copy — the vault, whatever the setting says.
    Yes,
}

/// Chooses the store.
///
/// `probe` answers one question: **can the OS keyring be used at all?** It is a
/// parameter and not a call to the keyring inside, because that is the only way
/// a test can say "the keyring is not available here" — and because the
/// decision has to be provable without a machine that has no keyring.
///
/// * `auto` — the probe decides.
/// * `keyring` — the keyring, without a probe: the person asked for it, and the
///   store reports its own faults.
/// * `vault` — the vault, without a probe.
///
/// A **portable copy** is the vault in every case, and the probe **never**
/// runs: the probe is the only door to the operating system's credential
/// store, and a copy on a stick must not open that door even to find out
/// whether it is locked. The setting does not override this either — a person
/// who put `secrets.backend = "keyring"` in the settings of a portable copy
/// asked for a keyring that the copy is not allowed to write to.
pub fn select(
    choice: BackendChoice,
    vault_path: &Path,
    probe: &dyn Fn() -> Result<(), String>,
    portable: Portable,
) -> Selection {
    if portable == Portable::Yes {
        return Selection {
            backend: Backend::Vault,
            note: Some(portable_note(vault_path)),
        };
    }
    match choice {
        BackendChoice::Auto => match probe() {
            Ok(()) => Selection {
                backend: Backend::Keyring,
                note: None,
            },
            Err(reason) => Selection {
                backend: Backend::Vault,
                note: Some(vault_note(&reason, vault_path)),
            },
        },
        BackendChoice::Keyring => Selection {
            backend: Backend::Keyring,
            note: None,
        },
        BackendChoice::Vault => Selection {
            backend: Backend::Vault,
            note: None,
        },
    }
}

/// Whether the **real** OS keyring can be used on this machine.
///
/// The reason is the **inner** message of an unavailable store ("no dbus",
/// "the service is not running"), not the wrapper's — the note already says
/// "the OS keyring is not available", and repeating it would read like a
/// stutter.
pub fn probe_keyring() -> Result<(), String> {
    match OSKeychain::new().probe() {
        Ok(()) => Ok(()),
        Err(SecretError::Unavailable(m)) => Err(m),
        Err(e) => Err(e.to_string()),
    }
}

/// What the unlocker is being asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The master password of a vault that **exists**.
    Unlock,
    /// The master password of a vault that does **not** exist yet — asked
    /// together with its repetition, because a password that is typed once is a
    /// password that can be typed wrong.
    Create,
}

/// The answer to an [`Ask`].
///
/// `repeat` is `Some` for [`Ask::Create`] and `None` for [`Ask::Unlock`]. The
/// store compares the two — the **panel** cannot, because the panel does not
/// know what the store is going to do with them.
#[derive(Clone)]
pub struct UnlockAnswer {
    /// The master password.
    pub master: Secret,
    /// The same password, typed again — only for [`Ask::Create`].
    pub repeat: Option<Secret>,
}

impl std::fmt::Debug for UnlockAnswer {
    /// Written by hand: a derived one would print the master password into a
    /// test failure or a `tracing` record.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UnlockAnswer")
            .field("master", &"«redacted»")
            .field("repeat", &self.repeat.as_ref().map(|_| "«redacted»"))
            .finish()
    }
}

/// Who is asked for the master password of the vault.
///
/// The same shape as `emuterra_core::password::PasswordAsker` and for the same
/// reason: the question is asked **from a worker** (the store is used from the
/// connect thread), and the answer has to arrive before the store can be used.
pub trait VaultUnlocker: Send + Sync {
    /// Asks for the master password.
    ///
    /// `last_error` is `None` for the first question and afterwards the reason
    /// the last answer was refused ("wrong master password", "the two master
    /// passwords do not match"). A panel that shows it lets the person see
    /// **why** they are being asked a second time.
    fn ask(&self, path: &Path, what: Ask, last_error: Option<&str>)
        -> Result<UnlockAnswer, String>;

    /// [`VaultUnlocker::ask`] with the **reason** the vault is needed now ("to
    /// save the password for root@host, ..."), so a panel can say why it is
    /// there. The default drops the reason: a terminal unlocker has nothing to
    /// add to its prompt.
    fn ask_for(
        &self,
        path: &Path,
        what: Ask,
        last_error: Option<&str>,
        reason: Option<&str>,
    ) -> Result<UnlockAnswer, String> {
        let _ = reason;
        self.ask(path, what, last_error)
    }

    /// Whether the person asked, in the **last** answer, for the master
    /// password to be remembered on this computer (the panel's *Remember on
    /// this computer* box). The store reads it after that answer opened the
    /// vault. The default is `false`: a terminal has no such box.
    fn remember_requested(&self) -> bool {
        false
    }
}

/// The message of a master password that was refused.
pub const WRONG_MASTER: &str = "wrong master password";

/// The message of two master passwords that are not the same.
pub const MASTER_MISMATCH: &str = "the two master passwords do not match";

/// How many times the master password may be refused before the store gives up.
const MAX_ATTEMPTS: usize = 5;

/// The vault file as a [`SecretStore`].
///
/// ## Why it never asks by itself
///
/// The master password is asked **through the bridge**, and the bridge is
/// answered by the window's event loop. A store that asked from the thread that
/// draws the panels would wait for an answer that only that thread can produce
/// — a deadlock. So the store asks only in [`SecretStore::prepare`], and every
/// other operation on a store that was not prepared says **"the vault is
/// locked"** instead of blocking.
pub struct VaultStore {
    path: PathBuf,
    service: String,
    /// The opened vault — `None` until [`SecretStore::prepare`] has run.
    inner: Arc<Mutex<Option<Vault>>>,
    /// The idle auto-lock state.
    idle: Arc<Idle>,
    /// Serialises [`VaultStore::open`] so two callers never both prompt/create.
    opening: Mutex<()>,
    unlocker: Arc<dyn VaultUnlocker>,
    /// How the master password is remembered on this computer — `None` when
    /// it cannot be (no sealer) or the store was built without it.
    sealer: Option<Arc<dyn crate::remember::Sealer>>,
    /// `secrets.vault.remember`: seal after every prompted unlock.
    remember_on: AtomicBool,
    /// A lock **on request** ([`VaultStore::lock`]) blocks the remembered
    /// master password until a person has answered the panel. An idle lock
    /// does not block it.
    recall_blocked: AtomicBool,
}

impl std::fmt::Debug for VaultStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VaultStore")
            .field("path", &self.path)
            .field("open", &self.is_open())
            .finish()
    }
}

impl VaultStore {
    /// A store over the vault file at `path`, for one service.
    pub fn new(
        path: PathBuf,
        service: impl Into<String>,
        unlocker: Arc<dyn VaultUnlocker>,
    ) -> Self {
        Self {
            path,
            service: service.into(),
            inner: Arc::new(Mutex::new(None)),
            idle: Arc::new(Idle::default()),
            opening: Mutex::new(()),
            unlocker,
            sealer: None,
            remember_on: AtomicBool::new(false),
            recall_blocked: AtomicBool::new(false),
        }
    }

    /// The store with the remembered master password: `sealer` is the
    /// platform's way to seal it, `on` is `secrets.vault.remember`. With `on`
    /// false a sidecar that is still there is forgotten now (R6), so the
    /// setting and the disk say the same thing.
    pub fn with_remember(
        mut self,
        sealer: Option<Arc<dyn crate::remember::Sealer>>,
        on: bool,
    ) -> Self {
        if !on && crate::remember::is_remembered(&self.path) {
            let _ = crate::remember::forget(&self.path, sealer.as_deref());
        }
        self.sealer = sealer;
        self.remember_on = AtomicBool::new(on);
        self
    }

    /// Tries the remembered master password, unless the vault was locked on
    /// request. A stale copy is forgotten, so it is never tried twice. `Ok(true)` when
    /// it opened the vault; `Ok(false)` with `reason` set when it was stale.
    fn try_recall(&self, reason: &mut Option<String>) -> Result<bool, SecretError> {
        if self.recall_blocked.load(Ordering::Acquire) {
            return Ok(false);
        }
        let Some(sealer) = self.sealer.as_deref() else {
            return Ok(false);
        };
        match crate::remember::recall(&self.path, sealer) {
            crate::remember::Recall::Absent => Ok(false),
            crate::remember::Recall::Stale(why) => {
                *reason = Some(why.to_string());
                Ok(false)
            }
            crate::remember::Recall::Master(master) => {
                match Vault::open(&self.path, Some(master.expose())) {
                    Ok(vault) => {
                        *self.slot() = Some(vault);
                        self.arm_idle_lock();
                        Ok(true)
                    }
                    Err(VaultError::Unauthenticated) => {
                        let _ = crate::remember::forget(&self.path, Some(sealer));
                        *reason = Some(crate::remember::REMEMBERED_WRONG.to_string());
                        Ok(false)
                    }
                    Err(e) => Err(vault_error(e)),
                }
            }
        }
    }

    /// Seals `master` after a prompted unlock when the setting is on or the
    /// panel's box was ticked. A failure to seal leaves the vault open and
    /// the setting as it was: the next start asks again.
    fn remember_after_prompt(&self, master: &str) {
        let Some(sealer) = self.sealer.as_deref() else {
            return;
        };
        let wanted = self.remember_on.load(Ordering::Acquire) || self.unlocker.remember_requested();
        if wanted && crate::remember::seal(&self.path, &Secret::new(master), sealer).is_ok() {
            self.remember_on.store(true, Ordering::Release);
        }
    }

    /// The file this store is over.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the vault is open (and therefore usable without asking anybody).
    pub fn is_open(&self) -> bool {
        self.slot().is_some()
    }

    /// Locks on **request**: discards the decrypted vault from memory, and the
    /// next unlock asks a person even when the master password is remembered.
    pub fn lock(&self) {
        self.recall_blocked.store(true, Ordering::Release);
        *self.inner.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }

    /// Overrides the idle auto-lock of **this** store: `Some(0)` never locks,
    /// `None` follows the process default ([`set_default_idle_lock_seconds`]).
    pub fn set_idle_lock_seconds(&self, seconds: Option<u64>) {
        self.idle
            .override_s
            .store(seconds.unwrap_or(u64::MAX), Ordering::Relaxed);
    }

    /// Starts the watcher thread that locks an unused vault (once per store).
    /// It holds only a weak reference, so it ends with the store.
    fn arm_idle_lock(&self) {
        self.idle.touch();
        if self.idle.watching.swap(true, Ordering::AcqRel) {
            return;
        }
        let slot = Arc::downgrade(&self.inner);
        let idle = Arc::clone(&self.idle);
        let _ = std::thread::Builder::new()
            .name("emuterra-vault-idle".to_string())
            .spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let Some(slot) = slot.upgrade() else { return };
                idle.expire(&slot);
            });
    }

    /// Re-encrypts the vault and reloads it under the new master password.
    pub fn change_master_password(&self, old: &str, new: &str) -> Result<(), SecretError> {
        if new.is_empty() {
            return Err(SecretError::Backend("the master password is empty".into()));
        }
        let mut current = self.slot();
        let options = current.as_ref().map(Vault::lock_options);
        let lock = options.unwrap_or(crate::keyring_store::DEFAULT_LOCK_OPTIONS);
        crate::backend::rekey_with(&self.path, old, new, lock).map_err(vault_error)?;
        let vault = match Vault::open(&self.path, Some(new)) {
            Ok(vault) => vault,
            Err(error) => {
                *current = None;
                return Err(vault_error(error));
            }
        };
        let vault = match options {
            Some(options) => vault.with_lock_options(options),
            None => vault,
        };
        *current = Some(vault);
        drop(current);
        // The new vault has a new salt, so a remembered copy is stale: re-seal
        // it under the new master password.
        if let Some(sealer) = self.sealer.as_deref() {
            if crate::remember::is_remembered(&self.path) {
                let sealed = crate::remember::seal(&self.path, &Secret::new(new), sealer);
                if sealed.is_err() {
                    let _ = crate::remember::forget(&self.path, Some(sealer));
                }
            }
        }
        Ok(())
    }

    /// How many entries the vault holds — **keys only**, never a value.
    ///
    /// `None` when the vault is not open: the number cannot be read out of a
    /// file that is still encrypted.
    pub fn entries(&self) -> Option<usize> {
        self.slot().as_ref().map(|v| v.len())
    }

    /// Opens the vault: asks for the master password, and creates the file when
    /// it is not there.
    ///
    /// The loop is bounded ([`MAX_ATTEMPTS`]) and every refusal is **named**:
    /// a wrong master password is "wrong master password" and not "no password
    /// stored" — the two send a person to completely different places.
    fn open(&self, create: bool, reason: Option<&str>) -> Result<(), SecretError> {
        // One opener at a time; a caller that waited finds the vault open.
        let _opening = self
            .opening
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if self.is_open() {
            return Ok(());
        }
        let mut last_error: Option<String> = None;
        if self.path.exists() && self.try_recall(&mut last_error)? {
            return Ok(());
        }
        for _ in 0..MAX_ATTEMPTS {
            let what = if self.path.exists() {
                Ask::Unlock
            } else {
                Ask::Create
            };
            if what == Ask::Create && !create {
                return Err(SecretError::Backend(format!(
                    "there is no vault at {} — create one with `emt vault init`",
                    self.path.display()
                )));
            }
            let answer =
                match self
                    .unlocker
                    .ask_for(&self.path, what, last_error.as_deref(), reason)
                {
                    Ok(answer) => answer,
                    Err(e) => {
                        // The reason of the **last** refusal is carried into this
                        // one: a person who was asked again because the master
                        // password was wrong and then dismissed the panel has to
                        // hear that the password was the problem — not that the
                        // question was not answered.
                        return Err(SecretError::Backend(match &last_error {
                            Some(reason) => {
                                format!("{e} — the last refusal was: {reason}")
                            }
                            None => e,
                        }));
                    }
                };
            if what == Ask::Create {
                let repeat = answer.repeat.as_ref().ok_or_else(|| {
                    SecretError::Backend(
                        "the vault is being created and no repeated master password was given \
                         — the two have to be the same, because a password that is typed once \
                         is a password that can be typed wrong"
                            .into(),
                    )
                })?;
                if answer.master.expose() != repeat.expose() {
                    last_error = Some(MASTER_MISMATCH.to_string());
                    continue;
                }
            }
            let master = answer.master.expose().to_string();
            if what == Ask::Create {
                let mut vault = Vault::create(self.path.clone(), &master).map_err(vault_error)?;
                vault.save().map_err(vault_error)?;
                *self.slot() = Some(vault);
                self.arm_idle_lock();
                self.remember_after_prompt(&master);
                return Ok(());
            }
            match Vault::open(&self.path, Some(&master)) {
                Ok(vault) => {
                    *self.slot() = Some(vault);
                    self.arm_idle_lock();
                    self.recall_blocked.store(false, Ordering::Release);
                    self.remember_after_prompt(&master);
                    return Ok(());
                }
                Err(VaultError::Unauthenticated) => {
                    last_error = Some(WRONG_MASTER.to_string());
                }
                Err(e) => return Err(vault_error(e)),
            }
        }
        Err(SecretError::Backend(format!(
            "the vault at {} was not unlocked after {MAX_ATTEMPTS} attempts: {}",
            self.path.display(),
            last_error.unwrap_or_else(|| "the master password was refused".into())
        )))
    }

    /// The opened vault, and the operation to run on it.
    ///
    /// The guard is held **across** the operation, because two operations on
    /// the same file would otherwise interleave: one reads the file while the
    /// other is writing it.
    fn with_vault<T>(
        &self,
        operation: impl FnOnce(&mut Vault) -> Result<T, SecretError>,
    ) -> Result<T, SecretError> {
        let mut guard = self.slot();
        let vault = guard.as_mut().ok_or_else(|| locked(&self.path))?;
        // A real use of the vault restarts the idle clock.
        self.idle.touch();
        // Another process may have written the file since it was read.
        let result = match vault.is_current() {
            Ok(true) => operation(vault),
            Ok(false) => vault
                .reload()
                .map_err(vault_error)
                .and_then(|()| operation(vault)),
            Err(e) => Err(vault_error(e)),
        };
        // A key that no longer opens the file is of no further use: lock, so
        // the next use asks for the master password.
        if vault.key_refused() {
            *guard = None;
        }
        result
    }

    /// The slot, as a guard.
    fn slot(&self) -> MutexGuard<'_, Option<Vault>> {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // A lazy check on every access as well as the watcher thread.
        self.idle.expire_guard(&mut guard);
        guard
    }
}

static DEFAULT_IDLE_LOCK_S: AtomicU64 = AtomicU64::new(900);

/// Sets the process-wide idle auto-lock of the vault in seconds
/// (`secrets.vault.idle_lock_seconds`; `0` = never). Front ends call it when
/// they read their settings; it takes effect on stores that follow the default.
pub fn set_default_idle_lock_seconds(seconds: u64) {
    DEFAULT_IDLE_LOCK_S.store(seconds, Ordering::Relaxed);
}

/// The idle state of one store.
struct Idle {
    last_use: Mutex<Instant>,
    /// `u64::MAX` = follow the default.
    override_s: AtomicU64,
    watching: AtomicBool,
}

impl Default for Idle {
    fn default() -> Self {
        Self {
            last_use: Mutex::new(Instant::now()),
            override_s: AtomicU64::new(u64::MAX),
            watching: AtomicBool::new(false),
        }
    }
}

impl Idle {
    fn limit(&self) -> Option<Duration> {
        let own = self.override_s.load(Ordering::Relaxed);
        let seconds = if own == u64::MAX {
            DEFAULT_IDLE_LOCK_S.load(Ordering::Relaxed)
        } else {
            own
        };
        (seconds > 0).then(|| Duration::from_secs(seconds))
    }

    fn touch(&self) {
        *self.last_use.lock().unwrap_or_else(|p| p.into_inner()) = Instant::now();
    }

    fn expired(&self) -> bool {
        let last = *self.last_use.lock().unwrap_or_else(|p| p.into_inner());
        self.limit().is_some_and(|limit| last.elapsed() >= limit)
    }

    fn expire_guard(&self, guard: &mut Option<Vault>) {
        if guard.is_some() && self.expired() {
            *guard = None;
        }
    }

    fn expire(&self, slot: &Mutex<Option<Vault>>) {
        if self.expired() {
            let mut guard = slot.lock().unwrap_or_else(|p| p.into_inner());
            self.expire_guard(&mut guard);
        }
    }
}

/// The fault of a vault, as a store fault.
fn vault_error(e: VaultError) -> SecretError {
    SecretError::Backend(e.to_string())
}

impl SecretStore for VaultStore {
    fn get(&self, key: &SecretKey) -> Result<Option<Secret>, SecretError> {
        self.with_vault(|vault| vault.get(key).map_err(vault_error))
    }

    fn set(&self, key: &SecretKey, secret: &Secret) -> Result<(), SecretError> {
        self.with_vault(|vault| {
            vault
                .commit(|vault| vault.set(key, secret))
                .map_err(vault_error)
        })
    }

    fn delete(&self, key: &SecretKey) -> Result<(), SecretError> {
        self.with_vault(|vault| vault.commit(|vault| vault.delete(key)).map_err(vault_error))
    }

    fn lock(&self) -> Result<(), SecretError> {
        VaultStore::lock(self);
        Ok(())
    }

    fn vault_status(&self) -> Option<(bool, bool)> {
        Some((self.path.exists(), self.is_open()))
    }

    fn change_master_password(&self, old: &str, new: &str) -> Result<(), SecretError> {
        VaultStore::change_master_password(self, old, new)
    }

    fn set_remember(&self, on: bool) {
        self.remember_on.store(on, Ordering::Release);
        if !on {
            let _ = crate::remember::forget(&self.path, self.sealer.as_deref());
        }
    }

    fn remembered(&self) -> Option<bool> {
        Some(crate::remember::is_remembered(&self.path))
    }

    /// The keys of **this** service, sorted — never a value.
    ///
    /// The vault holds every service in one file (the identifiers are the pairs
    /// `(service, user)`), so the narrowing happens here, in one place, the way
    /// it does in `KeyringStore::service_filter`.
    fn list(&self) -> Result<Vec<SecretKey>, SecretError> {
        self.with_vault(|vault| {
            let mut keys: Vec<SecretKey> = vault
                .keys()
                .into_iter()
                .filter(|k| k.service == self.service)
                .collect();
            keys.sort();
            Ok(keys)
        })
    }

    fn service(&self) -> &str {
        &self.service
    }

    /// The vault, by the name a person knows it under.
    ///
    /// **A name and not a path**: the same rule the keyring store follows — a
    /// dialog that names a file is a dialog that has promised something about a
    /// place a secret could be. The **path** is in the selection's note, which
    /// is a message about the *machine*, not about where a password goes.
    fn display_name(&self) -> &str {
        "the encrypted vault file"
    }

    /// Opens the vault, asking for the master password if that is what it takes.
    ///
    /// The default is `Ok(())`: a store that needs no preparation (the keyring)
    /// must not have to know about this method at all.
    fn prepare(&self) -> Result<(), SecretError> {
        if self.is_open() {
            return Ok(());
        }
        self.open(true, None)
    }

    fn prepare_for(&self, reason: &str) -> Result<(), SecretError> {
        if self.is_open() {
            return Ok(());
        }
        self.open(true, Some(reason))
    }

    /// Opens the vault **if it is there**, and says so if it is not.
    ///
    /// A reading command must not create a file on the person's machine as a
    /// side effect of a listing.
    fn prepare_existing(&self) -> Result<(), SecretError> {
        if self.is_open() {
            return Ok(());
        }
        self.open(false, None)
    }

    fn prepare_existing_for(&self, reason: &str) -> Result<(), SecretError> {
        if self.is_open() {
            return Ok(());
        }
        self.open(false, Some(reason))
    }
}

/// The message of a store that was not prepared.
///
/// It is [`SecretError::Locked`] and not a plain backend error: "the vault is
/// locked" and "the backend broke" send a person to different places, and the
/// first one has a way out — the master password.
fn locked(path: &Path) -> SecretError {
    SecretError::Locked(format!(
        "the vault at {} is locked — it has to be unlocked before it can be used",
        path.display()
    ))
}

/// The store the product uses, for the chosen backend.
pub fn open_store(
    selection: &Selection,
    service: &str,
    vault_path: &Path,
    unlocker: Arc<dyn VaultUnlocker>,
) -> Arc<dyn SecretStore> {
    match selection.backend {
        Backend::Keyring => Arc::new(KeyringStore::new(service)),
        Backend::Vault => Arc::new(VaultStore::new(vault_path.to_path_buf(), service, unlocker)),
    }
}

/// [`open_store`] with the remembered master password: `remember` is
/// `secrets.vault.remember`, and the platform's sealer is used when this
/// computer has one ([`crate::remember::availability`]).
pub fn open_store_remembering(
    selection: &Selection,
    service: &str,
    vault_path: &Path,
    unlocker: Arc<dyn VaultUnlocker>,
    remember: bool,
) -> Arc<dyn SecretStore> {
    match selection.backend {
        Backend::Keyring => Arc::new(KeyringStore::new(service)),
        Backend::Vault => Arc::new(
            VaultStore::new(vault_path.to_path_buf(), service, unlocker)
                .with_remember(crate::remember::platform_sealer().ok(), remember),
        ),
    }
}

/// Changes the master password of a vault at `path`.
///
/// ## How it does it, and why the format is not touched
///
/// The vault's **format** is not changed by this: the new file is written by
/// the very same [`Vault::save`], with the same header, the same KDF and the
/// same two levels of signing. What happens is:
///
/// 1. the vault is **opened** with the old master password — so a wrong old
///    password is refused *before* anything is written;
/// 2. every entry is read out (the values, in memory only);
/// 3. a **new** vault is created at a temporary path in the same directory with
///    the new master password and the old vault's KDF parameters — a **new
///    salt**, so the new key is not the old key;
/// 4. the entries are written into it and it is saved;
/// 5. the temporary file is **renamed** over the old one.
///
/// The rename is the publication: the old file is replaced in one step, and the
/// new file has the `0600` permission because `write_atomic` creates it that
/// way (`emuterra-fsutil`). The old file is **not** kept as a backup.
pub fn rekey(path: &Path, old_master: &str, new_master: &str) -> Result<(), VaultError> {
    rekey_with(
        path,
        old_master,
        new_master,
        crate::keyring_store::DEFAULT_LOCK_OPTIONS,
    )
}

/// [`rekey`] with an explicit lock policy. The file lock over the vault is held
/// across the read and the rename, so a save by another process cannot be lost.
pub fn rekey_with(
    path: &Path,
    old_master: &str,
    new_master: &str,
    lock: emuterra_fsutil::LockOptions,
) -> Result<(), VaultError> {
    let _lock = emuterra_fsutil::FileLock::acquire_with(path, lock)
        .map_err(|e| VaultError::Io(e.with_home(dirs::home_dir().as_deref()).to_string()))?;
    let vault = Vault::open(path, Some(old_master))?;
    let mut entries = Vec::new();
    for key in vault.keys() {
        let secret = vault.get(&key)?;
        entries.push((key, secret));
    }

    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "vault.dat".to_string());
    let temporary = parent.join(format!(".{name}.rekey-{}", std::process::id()));
    // The temporary file must not exist: `Vault::create` refuses an existing
    // path (so that it cannot replace somebody else's vault), and a leftover
    // from an interrupted run would be refused for that reason.
    if temporary.exists() {
        std::fs::remove_file(&temporary)
            .map_err(|e| VaultError::Io(format!("cannot remove {}: {e}", temporary.display())))?;
    }

    let mut fresh = Vault::create_like(temporary.clone(), new_master, &vault)?;
    for (key, secret) in entries {
        if let Some(secret) = secret {
            fresh.set(&key, &secret)?;
        }
    }
    fresh.save()?;
    std::fs::rename(&temporary, path).map_err(|e| {
        let _ = std::fs::remove_file(&temporary);
        VaultError::Io(format!(
            "cannot replace {} with the re-encrypted vault: {e}",
            path.display()
        ))
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_names_are_the_three_the_schema_knows() {
        assert_eq!(BackendChoice::ALL, ["auto", "keyring", "vault"]);
        for name in BackendChoice::ALL {
            assert!(BackendChoice::parse(name).is_some(), "{name}");
        }
        assert_eq!(
            BackendChoice::parse_or_default("nonsense"),
            BackendChoice::Auto
        );
    }

    #[test]
    fn auto_uses_the_keyring_when_the_probe_answers() {
        let selection = select(
            BackendChoice::Auto,
            Path::new("/tmp/vault.dat"),
            &|| Ok(()),
            Portable::No,
        );
        assert_eq!(selection.backend, Backend::Keyring);
        assert_eq!(selection.note, None);
    }

    #[test]
    fn auto_uses_the_vault_when_the_probe_fails_and_says_why() {
        let selection = select(
            BackendChoice::Auto,
            Path::new("/tmp/vault.dat"),
            &|| Err("no dbus".to_string()),
            Portable::No,
        );
        assert_eq!(selection.backend, Backend::Vault);
        let note = selection.note.expect("the reason has to be there");
        assert!(
            note.contains("the OS keyring is not available (no dbus)"),
            "{note}"
        );
        assert!(note.contains("using the vault at /tmp/vault.dat"), "{note}");
    }

    #[test]
    fn a_portable_copy_never_probes_the_keyring() {
        let selection = select(
            BackendChoice::Auto,
            Path::new("/tmp/vault.dat"),
            &|| panic!("a portable copy must not touch the OS credential store"),
            Portable::Yes,
        );
        assert_eq!(selection.backend, Backend::Vault);
        let note = selection.note.expect("the reason has to be there");
        assert!(note.contains("portable mode"), "{note}");
    }
}
