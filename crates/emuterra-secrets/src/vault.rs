use crate::secret::{Secret, SecretKey};
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use zeroize::Zeroize;

/// The file format, version 3:
///
/// ```text
/// magic   4 B  "VALT"
/// ver     1 B  = 3
/// kdf     1 B  = 1 (argon2id)
/// m_cost  u32 LE, t_cost u32 LE, p_cost u32 LE  <- the parameters are READ FROM THE FILE
/// salt   16 B
/// nonce  24 B (XChaCha20-Poly1305)  <- FRESH at every `save()`
/// body_len u32 LE  <- the length of the encrypted manifest in bytes
/// body   body_len B  <- the encrypted manifest, SIGNED as a whole
/// blocks the rest of the file: the encrypted content of each entry, in manifest order
/// ```
///
/// **Why two levels of signing and not one.** In version 2 the whole body (the list of
/// identifiers and all the encrypted contents) sat under a single AEAD tag. From then on,
/// any change to any byte of the file brings down the only check that exists, so
/// `Unauthenticated` appears — and that error cannot tell a wrong master password from a
/// changed file, so it cannot even name the damaged entry. In the plan this was written
/// as "per-entry authentication", and the code did not do it.
///
/// That is why v3 is split into two parts with **different trust boundaries**:
///
/// - the **manifest** (the number of entries, the identifiers, the nonces, the
///   block lengths) sits under one tag. Deleting or reordering an entry has to
///   change the manifest, and a change to an unverifiable manifest cannot pass
///   the tag — so an attacker cannot silently drop a single entry.
/// - **each content block** carries its own tag, whose AAD binds the entry's
///   identity (`service`, `user`) and the revision nonce. So one damaged block
///   falls as a `CorruptEntry` that names **that** entry while the others stay
///   readable, and a block swapped with a foreign one does not pass — see
///   `swapping_an_entry_between_two_services_is_detected`.
///
/// The identifiers (`service`, `user`) are **neither on disk nor in the header** —
/// they are in the encrypted manifest and in the AAD of each block, and the AAD
/// is never written anywhere, neither to disk nor into the header. The claim
/// that they are "not even in the AAD as plaintext" was **false**: `entry_aad`
/// puts them into the AAD in plaintext, and that is precisely the reason why
/// swapping two blocks falls; the proof is the output `entry_aad(&n, …)` on the
/// pair `("ab", "c")` against `("a", "bc")` in
/// `lengths_before_the_names_make_the_aad_unambiguous`. For a reader of the
/// format the correct form of the claim is this: **the identifier is in the tag,
/// not in the header**.
///
/// The KDF parameters are read from the file, not from the configuration —
/// otherwise a settings change in `settings.toml` would lock the user's vault
/// out for good.
const MAGIC: &[u8; 4] = b"VALT";
/// The version of the format of the **body** of the file, not of Emuterra.
///
/// It was raised to 2 by adopting the `v1/` prefix in the identifier, and to 3 by
/// adopting the separation of the manifest from the content blocks (described
/// above).
///
/// Every format change **must** raise this number, because the worst outcome
/// of not doing so is silent: a file that would open **without an error**, while
/// `get()` would return `None` for every entry or someone else's password. That
/// is why this build refuses a v2 file at the version boundary, before anybody
/// tries to interpret its body — the proof is
/// `a_v2_file_is_refused_loudly_and_not_as_a_wrong_password`.
///
/// There is no migration `2 → 3`, and none `1 → 2` either: before 1.0 no
/// `vault.dat` can exist on disk (`emuterra` has no route to the vault yet —
/// `Vault` is exported but nobody opens it). When M1 opens the route, the
/// decision "skip or migrate" is taken on a real file, not on an invented one.
const VERSION: u8 = 3;
const KDF_ARGON2ID: u8 = 1;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const KEY_LEN: usize = 32;

/// Where each field begins. The positions are **computed** from the field widths,
/// so the claim "the field is where it says" does not depend on whether somebody
/// changed a number by hand in the middle of an expression. The only test needed
/// here is `the_header_layout_is_as_in_the_documentation`, which compares them
/// with the record from the plan.
const OFF_MAGIC: usize = 0;
const OFF_VER: usize = OFF_MAGIC + MAGIC.len();
const OFF_KDF: usize = OFF_VER + 1;
const OFF_M_COST: usize = OFF_KDF + 1;
const OFF_T_COST: usize = OFF_M_COST + 4;
const OFF_P_COST: usize = OFF_T_COST + 4;
const OFF_SALT: usize = OFF_P_COST + 4;
const OFF_NONCE: usize = OFF_SALT + SALT_LEN;
const OFF_BODY_LEN: usize = OFF_NONCE + NONCE_LEN;
const HEADER_LEN: usize = OFF_BODY_LEN + 4;

/// The AAD domain for the manifest. It separates the tags of different purposes
/// in the same file: the same key and the same nonce under two domains give two
/// incomparable tags, so the manifest cannot be passed off as a content block.
const AAD_MANIFEST: &[u8] = b"vault/v3/manifest";
/// The AAD domain for a content block — see `entry_aad`.
const AAD_ENTRY: &[u8] = b"vault/v3/entry";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultError {
    /// The file did **not authenticate** under the given master password.
    ///
    /// One error for two situations that **cannot be separated**: a wrong master
    /// password and a file changed after it was written. Every integrity check
    /// here is computed with a keyed secret, so when it does not pass the
    /// algorithm does not know whether the key or the message is wrong — the
    /// same as it cannot tell a person who mistyped a password from a person
    /// who guessed right.
    ///
    /// The variant used to be called `WrongMaster` and claimed that the "vault
    /// is intact". That is a claim this level cannot make: proving the file is
    /// intact would need a check that would also pass when the file was changed,
    /// and such a check does not exist — the only one that exists is the one that
    /// just failed. The message therefore does **not claim** that the file is
    /// intact and says what the user should do.
    ///
    /// The boundary: a change to a **content block** does not come here but as
    /// a `CorruptEntry` that names the entry — per-entry authentication exists
    /// precisely so that this ambiguous error becomes rarer.
    Unauthenticated,
    /// The file was written in a format this build does not read. The message
    /// says both versions and what the user should do; it **does not** claim the
    /// file is intact, because that is not known at this level — the check stops
    /// at the header.
    WrongVersion {
        found: u8,
    },
    /// There is **no file** at the path. Separate from `NoMasterGiven` because
    /// those are two different situations with a different procedure: here there
    /// is nothing to unlock (the user needs to create a vault or point at
    /// another one), while there the file exists and only the master password has
    /// to be entered. Crammed into one error, the message for this case claims
    /// that the vault exists — and it does not.
    NotFound {
        path: PathBuf,
    },
    /// A vault **already exists** at the path, and the caller asked to create a
    /// new one.
    ///
    /// `create()` is a low level: it only makes an empty `Vault` in memory, and
    /// the deletion of an existing file would only happen at the first `save()`.
    /// That is why it is refused **here**, where the consequence is still an
    /// empty image, and not on disk. The message names the path and says what to
    /// do — open the existing vault, or move it aside; never "overwrite", because
    /// there is no backup copy (`Unauthenticated`).
    AlreadyExists {
        path: PathBuf,
    },
    /// The file on disk is a **different revision** from the one this handle
    /// holds in memory.
    ///
    /// `vault.dat` is a shared file for two processes (GUI + CLI), so two handles
    /// can load the same image and both overwrite it with their own. The atomic
    /// write gives integrity of the file, but not **serialisation**: the second
    /// writer would silently delete the first's record, without an error and
    /// without a trace. That is why the write is refused and the message says to
    /// open the vault again.
    Changed {
        path: PathBuf,
    },
    /// The file is **structurally impossible**: the header says one length and the
    /// file has another, or the record in it cannot be read. It is not the same
    /// as `Unauthenticated`: here it is known *what* does not match, without an
    /// assumption about what is wrong.
    Corrupt(String),
    /// **One** entry from the file cannot be read. Separate from `Corrupt`, which
    /// means the problem is in the whole file or in the derived key and not in a
    /// single record: `Corrupt` says "this vault cannot be opened, no entry is
    /// readable", while this one says "it opened and the entry list was proven
    /// under this key; that one record is not".
    ///
    /// What holds that boundary is the **manifest's tag**: until it is verified,
    /// `open()` returns `Unauthenticated`, so this error is not reached at all.
    /// That is why `Display` does not claim the other entries are readable —
    /// checking that means decrypting every block individually, and that is
    /// exactly what is **not** done. The proof that the claim is not
    /// unexecutable: `the_message_about_an_unreadable_entry_does_not_claim_the_others_work`,
    /// in which both blocks are damaged, so the old message in the other error
    /// would have claimed that the unreadable one is readable.
    ///
    /// It carries `service` and `user` so that the caller knows **which**
    /// password has to be entered again. That is the identifier
    /// (`v1/root@10.0.0.1:22`), not the value — the `SecretKey` is already shown
    /// in `emt secret list`. The proof that the value cannot appear in this
    /// error is the test
    /// `the_error_about_a_damaged_entry_does_not_repeat_the_secret_value` in
    /// `vault.rs`, and for both formats (`Display` and `Debug`) through
    /// `tracing` — `the_entry_error_goes_to_the_log_without_the_secret_value`
    /// in `tests/no_leak.rs`.
    ///
    /// `reason` is a short **machine** label (for `Debug`, for the log, for a test), not a
    /// user message: the text to the user is written by `Display`, which holds both what
    /// happened and what to do.
    CorruptEntry {
        service: String,
        user: String,
        reason: String,
    },
    Io(String),
    /// The file exists and no master password was given. It is not the same as
    /// "there is no vault": here `open()` knows there is something to unlock and
    /// the message says so.
    NoMasterGiven,
}

impl fmt::Display for VaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unauthenticated => write!(
                f,
                "vault file did not authenticate under this master password — either the \
                 password is wrong or the file was changed after it was written, and a \
                 keyed tag cannot tell the two apart, so this message does not claim the \
                 file is intact: check the password first; if it is right, then no entry \
                 in this file can be read — not one of them on its own either — and \
                 Emuterra keeps no backup copy of it, so the way forward is to enter the \
                 passwords again into a new vault at this path"
            ),
            Self::WrongVersion { found } => write!(
                f,
                "vault file is in format v{found}, this build reads v{VERSION} — it was \
                 written by another Emuterra build, and this build stops at the header \
                 instead of guessing what the rest of the file is: open it with the build \
                 that wrote it, or move it aside and create a new vault at this path"
            ),
            Self::NotFound { path } => write!(
                f,
                "no vault at {} — there is nothing to unlock: create a vault at this path, \
                 or open one that already exists",
                path.display()
            ),
            Self::AlreadyExists { path } => write!(
                f,
                "a vault already exists at {} — creating another one here and saving it \
                 would replace it with an empty vault, and this program keeps no backup \
                 copy: open the vault at this path instead, or move it aside under \
                 another name first",
                path.display()
            ),
            Self::Changed { path } => write!(
                f,
                "the vault file at {} was changed by another Emuterra process after this \
                 one opened it — this handle holds the previous revision, so writing from \
                 here would drop whatever that process saved, and that write is refused: \
                 reopen the vault at this path and make the change again",
                path.display()
            ),
            Self::Corrupt(m) => write!(
                f,
                "vault file is damaged: {m} — no entry in it can be read under this master \
                 password, and this build cannot tell which bytes are the vault's, so \
                 there is nothing to repair in place: move it aside under another name \
                 (it may still mean something to whoever copied it) and create a new \
                 vault at this path"
            ),
            Self::CorruptEntry {
                service,
                user,
                reason,
            } => write!(
                f,
                "entry `{user}` of service `{service}` cannot be read: {reason} — the vault \
                 file opened and its entry list authenticated under this master password, \
                 so the failure is in this entry's own encrypted block and not in the list \
                 of entries; nothing is claimed here about the other entries, because this \
                 build cannot check them without decrypting each one: to repair this \
                 entry, enter this host's password again and save it (`set` replaces the \
                 damaged entry, `save` rewrites the file); to get rid of it instead, \
                 delete the entry and save"
            ),
            Self::Io(m) => write!(f, "vault I/O error: {m}"),
            Self::NoMasterGiven => write!(
                f,
                "vault exists but no master password was given — unlock it first"
            ),
        }
    }
}

impl std::error::Error for VaultError {}

/// An encrypted file with passwords.
///
/// Each entry carries its own nonce **and its own tag**, bound to its own
/// identifier (`entry_aad`), so one damaged entry falls separately
/// (`CorruptEntry`) while the others stay readable. The content in memory is
/// **encrypted**: plaintext exists only while `get()` or `save()` are working on
/// it.
pub struct Vault {
    path: PathBuf,
    /// The key is derived ONCE (argon2id 64 MiB takes ~100 ms) and kept until the
    /// end of the session; every `get`/`set` uses it without another KDF. It is
    /// wiped in `Drop`.
    key: SecretKey32,
    params: KdfParams,
    salt: [u8; SALT_LEN],
    /// The nonce of the last successful write: a **copy of what the header wrote
    /// to disk**, never the input for the next write — `save()` draws a new one
    /// every time.
    ///
    /// It is read in two places and both have a proof: `save()` decrypts the
    /// existing blocks under the AAD bound to **this** nonce (they were encrypted
    /// with exactly it), and `the_header_and_the_structure_carry_the_same_nonce_per_write`
    /// holds the side structures and the headers on disk together. Without the
    /// field `from_bytes` would read the nonce from the header into a local
    /// variable and `create()` would not even make one — that is a stricter
    /// version of the same claim, so removing it is legitimate, just not urgent.
    nonce: [u8; NONCE_LEN],
    /// The length of the encrypted manifest of the last successful revision (`0`
    /// while there is no file). It is part of the header, so the struct has to
    /// carry it for `the_revision_check_on_disk` to compare the header of the
    /// revision it holds — and not only the nonce.
    body_len: u32,
    entries: BTreeMap<(String, String), Entry>,
    /// The wait and take-over policy for the lock over the vault file — the same
    /// as for the key index file
    /// (`crate::keyring_store::DEFAULT_LOCK_OPTIONS`).
    ///
    /// A field and not only a constant, because `general.lock_wait_ms` and
    /// `general.lock_stale_ms` from `settings.toml` are passed by the caller
    /// through `with_lock_options`; `FileLock` reads them **before** acquiring,
    /// so the caller has to know them before the first write, not after it.
    lock: emuterra_fsutil::LockOptions,
    key_refused: bool,
}

/// A secret derived from the master password. It does not implement
/// `Debug`/`Serialize` — a key-derivation report must not see a single byte.
struct SecretKey32(Vec<u8>);

impl fmt::Debug for SecretKey32 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("«derived-key»")
    }
}

impl Drop for SecretKey32 {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.0.zeroize();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KdfParams {
    m_cost: u32,
    t_cost: u32,
    p_cost: u32,
}

#[derive(Debug, Clone, Copy)]
struct KdfParamsRaw {
    m_cost: u32,
    t_cost: u32,
    p_cost: u32,
}

impl From<KdfParamsRaw> for KdfParams {
    fn from(r: KdfParamsRaw) -> Self {
        Self {
            m_cost: r.m_cost,
            t_cost: r.t_cost,
            p_cost: r.p_cost,
        }
    }
}

#[derive(Clone)]
struct Entry {
    nonce: [u8; NONCE_LEN],
    ct: Vec<u8>,
}

/// `Vault` holds the master password in memory, so `Debug` shows only the number
/// of entries — never the key, the salt or the master.
impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Vault")
            .field("path", &self.path)
            .field("entries", &self.entries.len())
            .finish()
    }
}

/// The default KDF parameters.
///
/// A key in the schema would be a promise the file does not keep, so there is
/// none — and a comment that named one would be a setting the program does not
/// have.
pub const DEFAULT_M_COST: u32 = 65_536; // 64 MiB
pub const DEFAULT_T_COST: u32 = 3;
pub const DEFAULT_P_COST: u32 = 1;

impl Vault {
    /// A new, empty vault at `path`.
    ///
    /// **It refuses an existing path** (`AlreadyExists`). That is not pedantry:
    /// `create()` only makes an empty `Vault` in memory, so deleting someone
    /// else's file would not even be noticeable — it would happen silently at
    /// the first `save()`, after which an empty vault would be left at the path
    /// (`open()` = `Ok(0)`), without an error and without a backup copy
    /// (`vault.dat` never rotates). The proof is
    /// `create_over_an_existing_path_refused_the_vault`; the other half of the
    /// consequence — that a write over a state which cannot be read writes
    /// nothing to disk — is held by `a_failed_save_does_not_mask_the_damage` and
    /// `an_undecryptable_input_aborts_the_write_by_name`.
    pub fn create(path: PathBuf, master: &str) -> Result<Self, VaultError> {
        let params = KdfParams {
            m_cost: DEFAULT_M_COST,
            t_cost: DEFAULT_T_COST,
            p_cost: DEFAULT_P_COST,
        };
        Self::create_with_params(path, master, params)
    }

    /// [`Vault::create`] for a new file that keeps the key-derivation cost of
    /// `template` (used by `rekey`, so a vault made with custom parameters keeps
    /// them). The salt is still new.
    pub(crate) fn create_like(
        path: PathBuf,
        master: &str,
        template: &Vault,
    ) -> Result<Self, VaultError> {
        Self::create_with_params(path, master, template.params)
    }

    fn create_with_params(
        path: PathBuf,
        master: &str,
        params: KdfParams,
    ) -> Result<Self, VaultError> {
        if master.is_empty() {
            return Err(VaultError::Io("master password is empty".into()));
        }
        if exists(&path)? {
            return Err(VaultError::AlreadyExists { path });
        }
        let salt = random_array::<SALT_LEN>()?;
        Ok(Self {
            path,
            key: SecretKey32(derive_key(master, &salt, params).map_err(VaultError::Io)?),
            params,
            salt,
            nonce: random_array::<NONCE_LEN>()?,
            body_len: 0,
            entries: BTreeMap::new(),
            lock: crate::keyring_store::DEFAULT_LOCK_OPTIONS,
            key_refused: false,
        })
    }

    /// A vault with an **explicitly stated** lock policy — the numbers from
    /// `settings.toml`.
    ///
    /// It exists for the same reason as `KeyringStore::with_lock_options`: this
    /// crate does not read the schema (`emuterra-session` is forbidden to it as a
    /// dependency), so a user who configured the lock wait has to get **their**
    /// value. A caller with `Settings` calls this **before** the first write.
    pub fn with_lock_options(mut self, opts: emuterra_fsutil::LockOptions) -> Self {
        self.lock = opts;
        self
    }

    /// The policy this handle takes over the vault file with.
    pub fn lock_options(&self) -> emuterra_fsutil::LockOptions {
        self.lock
    }

    /// Opens an existing vault. `master = None` on an existing file is an error —
    /// it would silently mean "open without a key", which would give meaningless
    /// empty secrets instead of a message.
    ///
    /// ## Why two situations are separated (and not one error)
    ///
    /// `open` distinguishes **two** situations, and that is a decision, not an
    /// accident:
    ///
    /// 1. the file **does not exist** → `NotFound`. There is nothing to unlock;
    ///    the user needs "create a vault or point at another one", not "enter the
    ///    master password".
    /// 2. the file **exists** and no master was given → `NoMasterGiven`. There is
    ///    something to unlock and here M1 asks for the password.
    ///
    /// Both used to return `NoMasterGiven`, so the message "vault exists but no
    /// master password was given" claimed something untrue for a file that does
    /// not exist — and the user would type a password for a vault that does not
    /// exist. `Path::exists` is therefore **not used**: it reports an inability
    /// to read the metadata as `false`, so "I cannot find out" would arrive as
    /// "there is no vault" — a third message for the same fault. That is why
    /// `fs::metadata` is asked, which distinguishes three states.
    pub fn open(path: &Path, master: Option<&str>) -> Result<Self, VaultError> {
        let Some(master) = master else {
            return Err(if exists(path)? {
                VaultError::NoMasterGiven
            } else {
                VaultError::NotFound {
                    path: path.to_path_buf(),
                }
            });
        };
        // `read` is here the only touch of the file, so "there is no file" is
        // also read out of its error — without `exists()` before the check there
        // is no window in which the file could disappear between two calls
        // (TOCTOU).
        let bytes = fs::read(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => VaultError::NotFound {
                path: path.to_path_buf(),
            },
            _ => VaultError::Io(format!("cannot read vault {}: {e}", path.display())),
        })?;
        Self::from_bytes(path.to_path_buf(), &bytes, |salt, params| {
            derive_key(master, salt, params).map_err(VaultError::Io)
        })
    }

    /// The vault's **identity** without its master password: the 16-byte random
    /// salt in its header.
    ///
    /// The salt is drawn when the vault is created and again on every master
    /// change (`rekey` writes a new vault with a new salt), and `save` keeps it.
    /// So it names "this vault under this master password", which is what the
    /// remembered master password is bound to (`crate::remember`). It is not a
    /// secret: it sits in the clear in the header.
    pub fn id_of(path: &Path) -> Result<[u8; SALT_LEN], VaultError> {
        let bytes = fs::read(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => VaultError::NotFound {
                path: path.to_path_buf(),
            },
            _ => VaultError::Io(format!("cannot read vault {}: {e}", path.display())),
        })?;
        if bytes.len() < HEADER_LEN || &bytes[OFF_MAGIC..OFF_VER] != MAGIC {
            return Err(VaultError::Corrupt("bad magic in header".into()));
        }
        if bytes[OFF_VER] != VERSION {
            return Err(VaultError::WrongVersion {
                found: bytes[OFF_VER],
            });
        }
        let mut salt = [0u8; SALT_LEN];
        salt.copy_from_slice(&bytes[OFF_SALT..OFF_SALT + SALT_LEN]);
        Ok(salt)
    }

    fn from_bytes(
        path: PathBuf,
        bytes: &[u8],
        key_of: impl FnOnce(&[u8; SALT_LEN], KdfParams) -> Result<Vec<u8>, VaultError>,
    ) -> Result<Self, VaultError> {
        if bytes.len() < HEADER_LEN {
            return Err(VaultError::Corrupt(
                "file is shorter than the header".into(),
            ));
        }
        if &bytes[OFF_MAGIC..OFF_VER] != MAGIC {
            return Err(VaultError::Corrupt("bad magic in header".into()));
        }
        if bytes[OFF_VER] != VERSION {
            // This is NOT `Corrupt`, and it is not `Unauthenticated`: the check is
            // stopped at the header, before the key derivation and before reading
            // the body — otherwise an old file would fall as a wrong password
            // (which it is exactly not), or it would be silently read as an empty
            // one, so `get()` would return `None` for every entry.
            return Err(VaultError::WrongVersion {
                found: bytes[OFF_VER],
            });
        }
        if bytes[OFF_KDF] != KDF_ARGON2ID {
            return Err(VaultError::Corrupt(format!(
                "unknown KDF id {}",
                bytes[OFF_KDF]
            )));
        }
        // `try_into` is always four bytes under these layouts (`OFF_T_COST` is
        // defined as `OFF_M_COST + 4`), so `expect` is a message and not a guard:
        // a change to the field width would change the layout too, and the test
        // `the_header_layout_is_as_in_the_documentation` would report it.
        let raw = KdfParamsRaw {
            m_cost: u32::from_le_bytes(
                bytes[OFF_M_COST..OFF_T_COST]
                    .try_into()
                    .expect("the `m_cost` field is defined as 4 B"),
            ),
            t_cost: u32::from_le_bytes(
                bytes[OFF_T_COST..OFF_P_COST]
                    .try_into()
                    .expect("the `t_cost` field is defined as 4 B"),
            ),
            p_cost: u32::from_le_bytes(
                bytes[OFF_P_COST..OFF_SALT]
                    .try_into()
                    .expect("the `p_cost` field is defined as 4 B"),
            ),
        };
        let mut salt = [0u8; SALT_LEN];
        salt.copy_from_slice(&bytes[OFF_SALT..OFF_NONCE]);
        let mut nonce = [0u8; NONCE_LEN];
        nonce.copy_from_slice(&bytes[OFF_NONCE..OFF_BODY_LEN]);
        let body_len = u32::from_le_bytes(
            bytes[OFF_BODY_LEN..HEADER_LEN]
                .try_into()
                .expect("the `body_len` field is defined as 4 B"),
        ) as usize;

        // The header says how long the manifest is, and the file can be shorter.
        // This is a **structural** mismatch and not a secrecy check: the byte
        // count is visible without the key, so such a mismatch cannot be hidden
        // by a wrong password either.
        let body_end = HEADER_LEN
            .checked_add(body_len)
            .filter(|end| *end <= bytes.len())
            .ok_or_else(|| {
                VaultError::Corrupt(format!(
                    "header says the manifest is {body_len} bytes, the file has {}",
                    bytes.len().saturating_sub(HEADER_LEN)
                ))
            })?;

        let params = KdfParams::from(raw);
        // The KDF parameters are a **header field**, so part of the file's
        // structure. Impossible (`m_cost = 0`) means the file is damaged; an `Io`
        // message ("vault I/O error") would send the user to check the disk, the
        // umask and the antivirus, and no I/O has happened at all. The proof:
        // `impossible_kdf_parameters_are_a_damaged_file_and_not_an_io_error`.
        valid_kdf_params(params).map_err(|e| {
            VaultError::Corrupt(format!(
                "the KDF parameters in the header cannot be used ({e})"
            ))
        })?;
        let key = key_of(&salt, params)?;
        let cipher = cipher_from(&key)
            .ok_or_else(|| VaultError::Corrupt("derived key is too short".into()))?;
        let manifest = cipher
            .decrypt(
                (&nonce).into(),
                Payload {
                    msg: &bytes[HEADER_LEN..body_end],
                    aad: &manifest_aad(&nonce),
                },
            )
            .map_err(|_| VaultError::Unauthenticated)?;
        let records = decode_manifest(&manifest)?;

        // The content blocks lie in order, the way the manifest lists them. The
        // boundary that falls here carries the **entry name** whose block does
        // not fit, because after an unverifiable byte count no later block starts
        // where this one stopped — so this error cannot be localised further.
        let mut p = body_end;
        let mut entries = BTreeMap::new();
        for z in &records {
            let end = p
                .checked_add(z.payload_len as usize)
                .filter(|end| *end <= bytes.len())
                .ok_or_else(|| VaultError::CorruptEntry {
                    service: z.service.clone(),
                    user: z.user.clone(),
                    reason: "the file ends inside its encrypted bytes (the manifest says it \
                             should be longer), so no later entry can be located either"
                        .into(),
                })?;
            entries.insert(
                (z.service.clone(), z.user.clone()),
                Entry {
                    nonce: z.nonce,
                    ct: bytes[p..end].to_vec(),
                },
            );
            p = end;
        }
        if p != bytes.len() {
            return Err(VaultError::Corrupt(format!(
                "{} bytes after the last entry — the manifest does not describe this file",
                bytes.len() - p
            )));
        }

        Ok(Self {
            path,
            key: SecretKey32(key),
            params,
            salt,
            nonce,
            body_len: body_len as u32,
            entries,
            lock: crate::keyring_store::DEFAULT_LOCK_OPTIONS,
            key_refused: false,
        })
    }

    /// Three outcomes, not two: `Ok(Some(_))` (saved and readable), `Ok(None)`
    /// (the key is not in the file) and `Err(CorruptEntry)` (the key **is** in the
    /// file, and the secret under it cannot be read).
    ///
    /// Why the third: `.ok()?` merged the previous two states into one answer, so
    /// the caller got "no saved password" also for an entry that is in the file
    /// and is not readable. For the user that means writing a new one in place of
    /// a password that exists and cannot be obtained — and the old entry
    /// overwritten in that process disappears without a trace. That is a silent
    /// substitution of an error, not a simplification.
    ///
    /// Reachability: in the v3 format every content block carries its own tag
    /// with the AAD bound to the entry identity, so `CorruptEntry` is
    /// **reachable from a changed file** — one damaged block does not touch the
    /// others. The proofs:
    /// `one_damaged_entry_gives_an_error_and_the_others_stay_readable` (a
    /// damaged byte on disk), `swapping_blocks_in_the_file_does_not_return_a_foreign_password`
    /// (a foreign block under our identifier),
    /// `truncating_an_entry_block_is_detected_by_the_entry_name` (the file is
    /// shorter than the manifest says) and
    /// `the_error_about_an_entry_from_a_file_does_not_repeat_the_secret_value`.
    ///
    /// It is reachable in the other direction too — through the in-memory state.
    /// Such a state `save()` **no longer** carries over to disk: a write that
    /// cannot read its own block is refused, so `get()` is still the same
    /// (`a_failed_save_does_not_mask_the_damage` — bytes that AEAD no longer
    /// accepts must not silently end up in a file written as if everything were
    /// fine).
    ///
    /// `set` + `save` are the cure the message proposes: `set` rewrites **only**
    /// the damaged entry (the others stay as they are) and `save` rewrites the
    /// file under fresh nonces. There is no repair that would bring back the
    /// bytes AEAD no longer accepts — which is why the message says the password
    /// has to be entered again and not "repair the file".
    pub fn get(&self, key: &SecretKey) -> Result<Option<Secret>, VaultError> {
        let Some(e) = self.entries.get(&(key.service.clone(), key.user.clone())) else {
            return Ok(None);
        };
        // The key is always `KEY_LEN` bytes (`derive_key` fills
        // `vec![0; KEY_LEN]`), so this is unreachable. It is reported as
        // `Corrupt` — a problem with the **key**, not the entry — the same as in
        // `set`/`save`; one error must not have two shapes.
        let cipher = cipher_from(&self.key.0)
            .ok_or_else(|| VaultError::Corrupt("derived key is too short".into()))?;
        let aad = entry_aad(&self.nonce, &key.service, &key.user);
        let plain = cipher
            .decrypt(
                (&e.nonce).into(),
                Payload {
                    msg: e.ct.as_slice(),
                    aad: &aad,
                },
            )
            .map_err(|_| VaultError::CorruptEntry {
                service: key.service.clone(),
                user: key.user.clone(),
                reason: "its encrypted bytes do not authenticate under this entry's identity \
                         (the entry was altered, or this block was written for another entry)"
                    .into(),
            })?;
        // `String::from_utf8` on failure does **not** drop the buffer but takes it
        // over (`FromUtf8Error`), so we return it here and zeroize it. With
        // `map_err` the buffer would stay in the `Err` struct until it is dropped,
        // and the `Debug` of that struct does not print it.
        match String::from_utf8(plain) {
            Ok(s) => Ok(Some(Secret::new(s))),
            Err(e) => {
                let mut bytes = e.into_bytes();
                bytes.zeroize();
                Err(VaultError::CorruptEntry {
                    service: key.service.clone(),
                    user: key.user.clone(),
                    // Not `Unauthenticated`: the master password has just been
                    // used to decode this. Blaming it here would be false.
                    reason: "the decrypted bytes are not valid UTF-8, so the entry does not \
                             hold a password this build can store"
                        .into(),
                })
            }
        }
    }

    pub fn set(&mut self, key: &SecretKey, secret: &Secret) -> Result<(), VaultError> {
        let cipher = cipher_from(&self.key.0)
            .ok_or_else(|| VaultError::Corrupt("derived key is too short".into()))?;
        // The nonce of an entry is fresh per write of **that entry**, not per
        // write of the file — the proof is
        // `every_save_gives_fresh_nonces_to_the_individual_entries_too`. The AAD
        // carries the nonce of **this present revision of the file**
        // (`self.nonce`), because the block is under it and was encrypted with
        // it; `save()` rewrites all blocks under a new one, so there is no
        // mismatch.
        let nonce = random_array::<NONCE_LEN>()?;
        let aad = entry_aad(&self.nonce, &key.service, &key.user);
        let ct = cipher
            .encrypt(
                (&nonce).into(),
                Payload {
                    msg: secret.expose().as_bytes(),
                    aad: &aad,
                },
            )
            .map_err(|e| VaultError::Io(e.to_string()))?;
        self.entries
            .insert((key.service.clone(), key.user.clone()), Entry { nonce, ct });
        Ok(())
    }

    pub fn delete(&mut self, key: &SecretKey) -> Result<(), VaultError> {
        self.entries
            .remove(&(key.service.clone(), key.user.clone()));
        Ok(())
    }

    pub fn keys(&self) -> Vec<SecretKey> {
        self.entries
            .iter()
            .map(|((s, u), _)| SecretKey {
                service: s.clone(),
                user: u.clone(),
            })
            .collect()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the file still is the revision this handle holds, judged by its
    /// header alone. A file that is not there has nothing newer to offer.
    pub(crate) fn is_current(&self) -> Result<bool, VaultError> {
        use std::io::Read as _;
        let cannot_read = |e: std::io::Error| {
            VaultError::Io(format!("cannot read vault {}: {e}", self.path.display()))
        };
        let file = match fs::File::open(&self.path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(true),
            Err(e) => return Err(cannot_read(e)),
        };
        let mut header = Vec::with_capacity(HEADER_LEN);
        file.take(HEADER_LEN as u64)
            .read_to_end(&mut header)
            .map_err(cannot_read)?;
        Ok(header == self.header(&self.nonce, self.body_len))
    }

    /// Reads the revision on disk with the key already held.
    ///
    /// [`VaultError::Unauthenticated`] when that key no longer opens the file.
    pub(crate) fn reload(&mut self) -> Result<(), VaultError> {
        let bytes = fs::read(&self.path).map_err(|e| {
            VaultError::Io(format!("cannot read vault {}: {e}", self.path.display()))
        })?;
        let fresh = Self::from_bytes(self.path.clone(), &bytes, |salt, params| {
            if *salt == self.salt && params == self.params {
                Ok(self.key.0.clone())
            } else {
                Err(VaultError::Unauthenticated)
            }
        });
        self.key_refused = matches!(fresh, Err(VaultError::Unauthenticated));
        let mut fresh = fresh?;
        fresh.lock = self.lock;
        *self = fresh;
        Ok(())
    }

    /// Whether the last [`Vault::reload`] found that the held key no longer
    /// opens the file.
    pub(crate) fn key_refused(&self) -> bool {
        self.key_refused
    }

    /// Applies `change` and saves it. A revision another writer saved in the
    /// meantime is read first and the change goes on top of it, once. When the
    /// save fails, the change is taken back.
    pub(crate) fn commit(
        &mut self,
        change: impl Fn(&mut Vault) -> Result<(), VaultError>,
    ) -> Result<(), VaultError> {
        let apply = |vault: &mut Vault| {
            let before = vault.entries.clone();
            let saved = change(vault).and_then(|()| vault.save());
            if saved.is_err() {
                vault.entries = before;
            }
            saved
        };
        match apply(self) {
            Err(VaultError::Changed { .. }) => {
                self.reload()?;
                apply(self)
            }
            other => other,
        }
    }

    /// An atomic write: a temporary file in the same directory → `fsync` →
    /// `rename`. An interruption at any moment leaves the **old** file
    /// untouched.
    ///
    /// The publication mechanism is `emuterra_fsutil::write_atomic`, the same as
    /// for `settings.toml` and `bookmarks.toml`: a temporary file with the PID in
    /// its name (`vault.dat.4242.tmp`) that arises with `0600` in the `open`
    /// itself, then `fsync`, then `rename`, with the temporary file deleted on
    /// failure.
    ///
    /// It takes `&mut self` because at the end it rewrites the map of entries
    /// and the nonce of the structure, but that happens **after**
    /// `write_atomic_detailed` — the write is transactional. The earlier order
    /// (the blocks re-encrypted under a new nonce first, `self.nonce` updated
    /// only at the very end) meant that a **failed write** (`ENOSPC`, `EACCES`,
    /// antivirus on Windows) left the memory in a state that does not match the
    /// disk: `get()` computed the AAD under the wrong nonce for every entry and
    /// fell as `CorruptEntry` for healthy passwords, and the next `save()` — the
    /// cure the message proposed — skipped those blocks and wrote a file in which
    /// **not one** secret could be read any more, reporting success. The proof of
    /// the whole chain:
    /// `a_failed_write_leaves_the_entries_readable_and_the_writer_does_not_return_an_empty_file`.
    ///
    /// `vault.dat` is a shared file for the GUI and the CLI, so the write is a
    /// read-modify-write over the whole content — the same as the key index
    /// (`keyring_store::locked_index_edit`), and with the same consequence
    /// without a lock: two writers load the same image and both overwrite it with
    /// their own, so the second write silently disappears. That is why an
    /// exclusive lock is held here over the **whole** reading and writing, not
    /// only around the `rename`, and under the lock the check that the file on
    /// disk is still the revision this handle holds happens **before** the write.
    /// An atomic write does not give serialisation: it guarantees that the file
    /// on disk at every moment is a whole finding of some revision, not that the
    /// last writer sees the last revision. The proofs:
    /// `a_second_handle_does_not_overwrite_a_foreign_write_even_silently` (two
    /// handles, not a claim about threads) and
    /// `consecutive_writes_of_the_same_vault_do_not_fail_one_after_another`.
    ///
    /// Why the nonce is not permanent at all (C1): `salt` is in the header, so
    /// the key stays the same until the next write. Two writes of different
    /// content under the same key and the same nonce repeat the keystream, which
    /// for XChaCha20-Poly1305 means an attacker gets from two records the XOR of
    /// their plaintexts (the list of entry identifiers and the difference of two
    /// revisions) and the Poly1305 one-time key, which makes a forgery possible.
    /// That is why `salt` is not touched — changing it would require a master
    /// password the user does not know.
    pub fn save(&mut self) -> Result<(), VaultError> {
        let cipher = cipher_from(&self.key.0)
            .ok_or_else(|| VaultError::Corrupt("derived key is too short".into()))?;
        // The directory is created **before** the helper, not in it:
        // `write_atomic` creates a file, not a directory, and
        // `~/.config/emuterra` does not exist yet on a fresh installation. The
        // permission, the PID in the name and the deletion of the temporary file
        // on failure are inside the helper.
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                VaultError::Io(format!(
                    "cannot create vault directory {}: {e}",
                    parent.display()
                ))
            })?;
        }
        // The lock around the **whole** reading and writing, the same as
        // `locked_index_edit` in `keyring_store.rs`: under the lock without
        // reading, a foreign image gets written; reading without the lock reads
        // an image the other one will overwrite. The error of taking the lock
        // carries the **target** file (`FsError::lock_held` is composed exactly
        // that way), so the user sees which file was taken and not the name of a
        // marker they did not know existed. `with_home` gives the home directory
        // to `FsError`, so the path in the message is written by the `~` rule
        // (`display_path` in `fsutil`) — without it the same fault here would
        // have a full path and `emuterra-session` `~/…`.
        let _lock = emuterra_fsutil::FileLock::acquire_with(&self.path, self.lock)
            .map_err(|e| VaultError::Io(e.with_home(dirs::home_dir().as_deref()).to_string()))?;
        self.check_revision_on_disk()?;
        // The nonce of the body is drawn **every time**. It is not the "file
        // nonce" but the nonce of this write: `salt` is in the header, so the
        // key stays the same until the next `save()`, and two writes under the
        // same nonce are a reuse of the keystream — it leaks `P1 XOR P2` of two
        // lists of identifiers and the Poly1305 one-time key, which makes a
        // forgery possible.
        let body_nonce = random_array::<NONCE_LEN>()?;
        // All the encryption is done in a **local** structure: while the file is
        // not written, `self.entries` and `self.nonce` stay what matches the
        // disk.
        let new_entries = self.rewrite_nonces_and_individual_entries(&cipher, body_nonce)?;

        let manifest = encode_manifest(&new_entries);
        let manifest_ct = cipher
            .encrypt(
                (&body_nonce).into(),
                Payload {
                    msg: manifest.as_slice(),
                    aad: &manifest_aad(&body_nonce),
                },
            )
            .map_err(|e| VaultError::Io(e.to_string()))?;

        let mut out =
            Vec::with_capacity(HEADER_LEN + manifest_ct.len() + blocks_bytes(&new_entries));
        // The length of the manifest is in the header because the content blocks
        // are located **after** it, and their lengths are inside it: without this
        // field the boundary between the manifest and the first block would be
        // impossible until the first decryption, and the decryption needs exactly
        // that boundary. The field is written through `header(.., len)` so that
        // the write, the read and the revision check do not have three places
        // that can diverge.
        out.extend_from_slice(&self.header(&body_nonce, manifest_ct.len() as u32));
        out.extend_from_slice(&manifest_ct);
        for e in new_entries.values() {
            out.extend_from_slice(&e.ct);
        }

        // `write_atomic_detailed`, not `write_atomic` (M16): `FsError` in
        // `Display` carries "what was being done + path + what the system
        // answered", so the type here is enough — the message is not rewritten
        // into its own wording.
        emuterra_fsutil::write_atomic_detailed(&self.path, &out)
            .map_err(|e| VaultError::Io(e.to_string()))?;

        // Only now does the memory catch up with the disk: the field is the
        // nonce of **what was really written** and the map is the blocks that
        // that file contains. Outside this point `self` and the file cannot be
        // in disagreement, so `get()` always reads exactly what is on disk and
        // the next `save()` starts from a valid revision.
        self.entries = new_entries;
        self.nonce = body_nonce;
        self.body_len = manifest_ct.len() as u32;
        Ok(())
    }

    /// The header that `save()` writes for the revision `body_nonce`.
    ///
    /// One source for three things: the write in `save()`, the read in
    /// `from_bytes` and the comparison in `check_revision_on_disk`. If those had
    /// been three places, the third would have been forgotten — and it is exactly
    /// the one that decides whether a second writer deletes the first one's
    /// record.
    fn header(&self, body_nonce: &[u8; NONCE_LEN], body_len: u32) -> [u8; HEADER_LEN] {
        let mut h = [0u8; HEADER_LEN];
        h[OFF_MAGIC..OFF_VER].copy_from_slice(MAGIC);
        h[OFF_VER] = VERSION;
        h[OFF_KDF] = KDF_ARGON2ID;
        h[OFF_M_COST..OFF_T_COST].copy_from_slice(&self.params.m_cost.to_le_bytes());
        h[OFF_T_COST..OFF_P_COST].copy_from_slice(&self.params.t_cost.to_le_bytes());
        h[OFF_P_COST..OFF_SALT].copy_from_slice(&self.params.p_cost.to_le_bytes());
        h[OFF_SALT..OFF_NONCE].copy_from_slice(&self.salt);
        h[OFF_NONCE..OFF_BODY_LEN].copy_from_slice(body_nonce);
        h[OFF_BODY_LEN..HEADER_LEN].copy_from_slice(&body_len.to_le_bytes());
        h
    }

    /// Whether the file on disk is **still** the revision this handle holds. It
    /// is called under the lock, before the write.
    ///
    /// Three states, three answers:
    ///
    /// * there is no file → there is nothing to break (`create` is just making
    ///   the first write on an empty path);
    /// * the path is **not a regular file** (a directory, a device) → there is
    ///   nothing to compare and `rename` will fail anyway; the write is left to
    ///   itself, so that the user gets an error out of the real action and not
    ///   out of a check that was deliberately skipped;
    /// * the file is there but cannot be read → `Io` with the name of the
    ///   operation. Here it does not say "check this and that": the revision
    ///   check exists to prevent overwriting a foreign write, and blindly
    ///   overwriting is exactly what it has to prevent.
    ///
    /// The comparison is byte by byte of the **header**, and not only the nonce.
    /// The nonce of the revision is the only part of the header that changes per
    /// write, so it is also the natural identity of a revision; `salt` and the
    /// KDF parameters have to be the same for `self.key` to correspond to the
    /// file at all.
    fn check_revision_on_disk(&self) -> Result<(), VaultError> {
        let meta = match fs::metadata(&self.path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => {
                return Err(VaultError::Io(format!(
                    "cannot inspect vault {} before writing it: {e}",
                    self.path.display()
                )))
            }
        };
        if !meta.is_file() {
            return Ok(());
        }
        let bytes = fs::read(&self.path).map_err(|e| {
            VaultError::Io(format!(
                "cannot read vault {} before writing it: {e}",
                self.path.display()
            ))
        })?;
        if bytes.len() < HEADER_LEN {
            return Err(VaultError::Corrupt(
                "file is shorter than the header".into(),
            ));
        }
        if bytes[..HEADER_LEN] != self.header(&self.nonce, self.body_len) {
            return Err(VaultError::Changed {
                path: self.path.clone(),
            });
        }
        Ok(())
    }

    /// Rewrites each block under a **fresh** nonce and returns a **new** map.
    ///
    /// Why it returns and does not mutate in place: `save()` has to be
    /// transactional, so while the file is not written `self.entries` has to stay
    /// exactly what is on the disk. By mutating the map in place, a failed write
    /// would leave the memory in a state that exists neither on the disk nor in
    /// the user's head.
    ///
    /// Why `save()` is the only boundary on which the nonce changes: the key is
    /// the same in every revision of the file (`master` and `salt` live in the
    /// file), so the same nonce of an entry across two writes means the same
    /// keystream for two plaintexts.
    ///
    /// **An entry that does not decrypt aborts the write and is named**
    /// (`CorruptEntry`). That is not pedantry but the point where a mismatch
    /// once turned into irreversible harm: the old `Err(_) => continue` skipped
    /// the plaintext and returned success, so the mismatch ended up on the disk
    /// without a single error. Writing over a state that cannot be read would be
    /// safe only as long as some invariant holds — and the invariant that was
    /// already half-filled in is exactly what caused that harm. The proofs:
    /// `an_undecryptable_input_aborts_the_write_by_name` (the write is refused,
    /// the file is byte-identical, the damage is still reported) and
    /// `the_cure_from_the_message_set_and_save_really_puts_the_vault_in_order`
    /// (the cure from the message — enter it again and save — puts the vault
    /// back in order).
    fn rewrite_nonces_and_individual_entries(
        &self,
        cipher: &XChaCha20Poly1305,
        body_nonce: [u8; NONCE_LEN],
    ) -> Result<BTreeMap<(String, String), Entry>, VaultError> {
        let mut new = BTreeMap::new();
        for ((service, user), e) in self.entries.iter() {
            let old_aad = entry_aad(&self.nonce, service, user);
            let mut plain = cipher
                .decrypt(
                    (&e.nonce).into(),
                    Payload {
                        msg: e.ct.as_slice(),
                        aad: &old_aad,
                    },
                )
                .map_err(|_| VaultError::CorruptEntry {
                    service: service.clone(),
                    user: user.clone(),
                    reason: "its encrypted bytes do not authenticate under this entry's \
                             identity (the entry was altered, or this block was written \
                             for another entry)"
                        .into(),
                })?;
            // The plaintext exists only here, between the decryption and the
            // re-encryption. `result` is computed **before** the `zeroize`, so
            // every exit out of this block zeroizes the buffer; with a `?` inside
            // the loop two exits (`random_array`, `encrypt`) would leave the
            // buffer untouched, and that is exactly the order in which "zeroize"
            // would be a claim and not a practice.
            let result = (|| {
                let new_nonce = random_array::<NONCE_LEN>()?;
                let new_aad = entry_aad(&body_nonce, service, user);
                cipher
                    .encrypt(
                        (&new_nonce).into(),
                        Payload {
                            msg: plain.as_slice(),
                            aad: &new_aad,
                        },
                    )
                    .map(|ct| Entry {
                        nonce: new_nonce,
                        ct,
                    })
                    .map_err(|err| VaultError::Io(err.to_string()))
            })();
            plain.zeroize();
            new.insert((service.clone(), user.clone()), result?);
        }
        Ok(new)
    }
}

/// The total length of the content blocks — only for reserving capacity on write;
/// the real account of the file is given by `from_bytes`, where the lengths are
/// read from the manifest and not from this number. It stands **outside** the
/// `impl` because in `save()` it is computed over a map that is not yet in
/// `self`.
fn blocks_bytes(entries: &BTreeMap<(String, String), Entry>) -> usize {
    entries.values().map(|e| e.ct.len()).sum()
}

/// The existence of a file with a distinction between three states: it exists, it
/// does not exist, and it cannot be found out. The last is an I/O fault and is
/// reported as `Io`, not as a missing vault — `Path::exists` would silently turn
/// it into "there is no file", and a message claiming there is no file does the
/// user no good who only has a bad directory.
fn exists(path: &Path) -> Result<bool, VaultError> {
    match fs::metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(VaultError::Io(format!(
            "cannot inspect vault {}: {e}",
            path.display()
        ))),
    }
}

fn cipher_from(key: &[u8]) -> Option<XChaCha20Poly1305> {
    let bytes: [u8; KEY_LEN] = key.get(..KEY_LEN)?.try_into().ok()?;
    Some(XChaCha20Poly1305::new((&bytes).into()))
}

fn derive_key(master: &str, salt: &[u8], p: KdfParams) -> Result<Vec<u8>, String> {
    let params = valid_kdf_params(p)?;
    let a = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut key = vec![0u8; KEY_LEN];
    a.hash_password_into(master.as_bytes(), salt, &mut key)
        .map_err(|e| e.to_string())?;
    Ok(key)
}

/// Whether the KDF parameters are **usable** — separate from deriving the key.
///
/// Why separate: `Params::new` fails when `m_cost` is too small or `p_cost` is
/// larger than the number of threads, and that is **the content of a field in
/// the file header**. A caller that reads those numbers from the file
/// (`from_bytes`) has to report that as `Corrupt` — a damaged file — while the
/// key derivation (`hash_password_into`) fails when the machine needs a resource,
/// and that is `Io`. One branch, two categories of fault; crammed into `Io`, the
/// user would read "vault I/O error" for a file that could never even have been
/// opened. The proof:
/// `impossible_kdf_parameters_are_a_damaged_file_and_not_an_io_error`.
/// Upper bounds for the KDF costs read from a header: 4 GiB (in KiB), 16 passes,
/// 16 lanes. Far above the defaults (64 MiB / 3 / 1), so existing vaults load.
pub const MAX_M_COST: u32 = 4 * 1024 * 1024;
/// See [`MAX_M_COST`].
pub const MAX_T_COST: u32 = 16;
/// See [`MAX_M_COST`].
pub const MAX_P_COST: u32 = 16;

/// The one cap every reader of untrusted Argon2 costs applies (the vault header
/// and the `.emuterra` export header share it), **before** any allocation.
pub fn check_kdf_cost_caps(m_cost: u32, t_cost: u32, p_cost: u32) -> Result<(), String> {
    if m_cost > MAX_M_COST || t_cost > MAX_T_COST || p_cost > MAX_P_COST {
        return Err(format!(
            "m_cost {m_cost} / t_cost {t_cost} / p_cost {p_cost} exceed the maximum {MAX_M_COST} / {MAX_T_COST} / {MAX_P_COST}"
        ));
    }
    Ok(())
}

fn valid_kdf_params(p: KdfParams) -> Result<argon2::Params, String> {
    // The header is read before it is authenticated, so a damaged or tampered
    // file must not be able to make `open` allocate terabytes: cap every cost.
    check_kdf_cost_caps(p.m_cost, p.t_cost, p.p_cost)?;
    argon2::Params::new(p.m_cost, p.t_cost, p.p_cost, Some(KEY_LEN)).map_err(|e| e.to_string())
}

fn random_array<const N: usize>() -> Result<[u8; N], VaultError> {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).map_err(|e| VaultError::Io(format!("no randomness source: {e}")))?;
    Ok(buf)
}

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::XChaCha20Poly1305;

/// The AAD of the manifest: the domain + the nonce of this revision of the file.
///
/// Why also the nonce: the manifest is the only tag that covers the **list** of
/// entries, so the connection with the revision in which that list is valid must
/// not depend on a convention. Concretely — the header's nonce is also the AEAD
/// nonce under which the manifest is encrypted, so a change of the header falls
/// **even without** the nonce in the AAD; the claim that "without that connection
/// the same manifest could be implanted under a foreign header" is false in that
/// form (mutation M4 in `REV-2` survived all the tests of that time). What the
/// nonce in the AAD **adds** is that the connection is explicit in the tag
/// itself, so a future change that stopped it from being the AEAD nonce of the
/// manifest would not silently remove the connection. The executable claim is
/// that the AAD carries the nonce of the revision, and it is held by
/// `the_manifest_aad_carries_the_nonce_of_this_revision`.
fn manifest_aad(body_nonce: &[u8; NONCE_LEN]) -> Vec<u8> {
    let mut aad = Vec::with_capacity(AAD_MANIFEST.len() + NONCE_LEN);
    aad.extend_from_slice(AAD_MANIFEST);
    aad.extend_from_slice(body_nonce);
    aad
}

/// The AAD of a content block: the domain + the nonce of the revision + the
/// **identity of the entry** (`service`, `user`), with the lengths before each
/// name.
///
/// ## Why the identity goes into the AAD, and why a wrong AAD has to fall
///
/// XChaCha20-Poly1305 computes the Poly1305 tag over `AAD || ciphertext`, and the
/// AAD is not read from the plaintext at verification time but from the **tag**:
/// a change of any AAD byte gives a different tag, so `decrypt` returns an error.
/// So a block encrypted for `service = A, user = U` does not pass the check when
/// it is read under `service = B` — even if the other three bytes of the
/// identifier are the same and even if it is exactly the same key and nonce.
/// Without this, swapping two blocks would be accepted silently, because
/// "everything inside the block is consistent"; with the AAD the identity is
/// carried in the tag itself, so the swap falls as a fault and not as a success.
///
/// The lengths before the names (`u32 LE`) are there so that the AAD is
/// **unambiguous**: without them the pair (`ab`, `c`) and the pair (`a`, `bc`)
/// would give the same AAD bytes, and two different passwords would be reported
/// as the same. The claim was only in a comment, so it got its own test —
/// `lengths_before_the_names_make_the_aad_unambiguous` (mutation M6 in `REV-2`
/// survived all the tests of that time precisely because that test did not
/// exist).
///
/// The proof that the identity in the AAD is not decoration:
/// `swapping_an_entry_between_two_services_is_detected`.
/// `swapping_blocks_in_the_file_does_not_return_a_foreign_password` does
/// **not** prove the identity binding: that test changes only the bytes of the
/// block, and every block carries its own nonce, so the decryption falls on the
/// nonce and not on the AAD (mutation M2b in `REV-2`).
fn entry_aad(body_nonce: &[u8; NONCE_LEN], service: &str, user: &str) -> Vec<u8> {
    let mut aad = Vec::with_capacity(AAD_ENTRY.len() + NONCE_LEN + 16);
    aad.extend_from_slice(AAD_ENTRY);
    aad.extend_from_slice(body_nonce);
    for s in [service.as_bytes(), user.as_bytes()] {
        aad.extend_from_slice(&(s.len() as u32).to_le_bytes());
        aad.extend_from_slice(s);
    }
    aad
}

/// One record of the manifest: the identity, the nonce and the length of the
/// content block.
struct ManifestEntry {
    service: String,
    user: String,
    nonce: [u8; NONCE_LEN],
    payload_len: u32,
}

/// The manifest is encrypted as a whole (`manifest_aad`), so the number of entries
/// and the order of the records are covered by the same tag: an attacker cannot
/// insert, drop or reorder a record and still have the manifest verifiable.
fn encode_manifest(entries: &BTreeMap<(String, String), Entry>) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for ((service, user), e) in entries {
        for s in [service.as_bytes(), user.as_bytes()] {
            out.extend_from_slice(&(s.len() as u32).to_le_bytes());
            out.extend_from_slice(s);
        }
        out.extend_from_slice(&e.nonce);
        out.extend_from_slice(&(e.ct.len() as u32).to_le_bytes());
    }
    out
}

fn decode_manifest(bytes: &[u8]) -> Result<Vec<ManifestEntry>, VaultError> {
    let mut p = 0usize;
    let take = |p: &mut usize, n: usize| -> Result<&[u8], VaultError> {
        let end = p
            .checked_add(n)
            .ok_or_else(|| VaultError::Corrupt("length overflows the buffer".into()))?;
        let s = bytes
            .get(*p..end)
            .ok_or_else(|| VaultError::Corrupt("truncated".into()))?;
        *p = end;
        Ok(s)
    };
    let count = u32::from_le_bytes(
        take(&mut p, 4)?
            .try_into()
            .map_err(|_| VaultError::Corrupt("bad length field".into()))?,
    ) as usize;
    let mut out = Vec::with_capacity(count);
    // The keys are copies of the identifier: the record holds a `String`, so
    // borrowing with a lifetime tied to `out` would not survive a `push` into it.
    let mut seen: BTreeMap<(String, String), ()> = BTreeMap::new();
    for _ in 0..count {
        let read_str = |p: &mut usize| -> Result<String, VaultError> {
            let len = u32::from_le_bytes(
                take(p, 4)?
                    .try_into()
                    .map_err(|_| VaultError::Corrupt("bad length field".into()))?,
            ) as usize;
            let raw = take(p, len)?;
            String::from_utf8(raw.to_vec())
                .map_err(|_| VaultError::Corrupt("entry text is not UTF-8".into()))
        };
        let service = read_str(&mut p)?;
        let user = read_str(&mut p)?;
        if seen.insert((service.clone(), user.clone()), ()).is_some() {
            // Without this check a second record would silently pass over the
            // first in the `BTreeMap`, so the manifest would say "2 entries" while
            // the map has 1 — that is the shape of silent loss which requirement 3
            // refuses. The proof:
            // `a_duplicate_identifier_in_the_manifest_is_an_error_and_not_a_silent_drop`.
            return Err(VaultError::Corrupt(format!(
                "two manifest entries claim the same identity `{user}` of service `{service}`"
            )));
        }
        let mut nonce = [0u8; NONCE_LEN];
        nonce.copy_from_slice(take(&mut p, NONCE_LEN)?);
        let payload_len = u32::from_le_bytes(
            take(&mut p, 4)?
                .try_into()
                .map_err(|_| VaultError::Corrupt("bad length field".into()))?,
        );
        out.push(ManifestEntry {
            service,
            user,
            nonce,
            payload_len,
        });
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;

    const MASTER: &str = "master-password-for-test";

    fn seed(dir: &tempfile::TempDir) -> Vault {
        let mut v = Vault::create(dir.path().join("vault.dat"), MASTER).unwrap();
        v.set(&SecretKey::ssh("h", 22, "root"), &Secret::new("password-1"))
            .unwrap();
        v.set(
            &SecretKey::ssh("h2", 22, "root"),
            &Secret::new("password-2"),
        )
        .unwrap();
        v
    }

    #[test]
    fn roundtrip_persists_across_reopen() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        {
            let mut v = Vault::create(path.clone(), MASTER).unwrap();
            v.set(&SecretKey::ssh("h", 22, "root"), &Secret::new("password-1"))
                .unwrap();
            v.save().unwrap();
        }
        let v = Vault::open(&path, Some(MASTER)).unwrap();
        assert_eq!(
            v.get(&SecretKey::ssh("h", 22, "root"))
                .unwrap()
                .map(|s| s.expose().to_string()),
            Some("password-1".into())
        );
    }

    #[test]
    fn a_wrong_master_password_is_not_the_same_as_a_damaged_file() {
        let d = tempfile::tempdir().unwrap();
        seed(&d).save().unwrap();
        // The name of the test carries the content of the claim and not the old
        // name of the variant: `WrongMaster` no longer exists because the claim
        // "wrong password" was part of a false assumption that this is known.
        assert_eq!(
            Vault::open(&d.path().join("vault.dat"), Some("wrong")).unwrap_err(),
            VaultError::Unauthenticated
        );
    }

    #[test]
    fn corrupt_file_reports_corrupt_not_panic() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        std::fs::write(&path, b"LOGl\x01text-instead-of-a-binary-body").unwrap();
        assert!(matches!(
            Vault::open(&path, Some(MASTER)),
            Err(VaultError::Corrupt(_))
        ));
    }

    #[test]
    fn missing_master_is_its_own_error() {
        let d = tempfile::tempdir().unwrap();
        seed(&d).save().unwrap();
        assert_eq!(
            Vault::open(&d.path().join("vault.dat"), None).unwrap_err(),
            VaultError::NoMasterGiven
        );
    }

    // --- two situations, two messages (M8/M9) --------------------------------
    //
    // "The vault is there and you did not give the master password" and "there is
    // no vault here" are two **different** situations with a different procedure:
    // the first is unlocked by entering the master password (M1), the second has
    // nothing to unlock — the user needs to create a vault or point at another
    // one. While both are reported as the same error, the user on an empty path
    // gets a message claiming the file exists, and it does not.

    #[test]
    fn a_missing_vault_without_a_master_password_does_not_claim_the_vault_exists() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        assert!(
            !path.exists(),
            "the cause of the problem: the file must not exist"
        );

        let e = Vault::open(&path, None).unwrap_err();
        let msg = e.to_string();
        assert!(
            !msg.to_lowercase().contains("vault exists"),
            "the message claims the vault exists and it does not: {msg}"
        );
    }

    #[test]
    fn a_missing_vault_with_a_master_password_is_not_found_and_not_an_io_error() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        assert!(
            !path.exists(),
            "the cause of the problem: the file must not exist"
        );

        let e = Vault::open(&path, Some(MASTER)).unwrap_err();
        assert!(
            !matches!(e, VaultError::Io(_)),
            "a missing file is not an I/O fault but a missing vault, yet it arrives as \
             `Io`: {e:?} — the message [vault I/O error: … No such file or directory] does \
             not tell the user that there is no vault, but that something broke"
        );
    }

    #[test]
    fn a_missing_vault_gives_not_found_in_both_directions() {
        // Both directions call `open` on the same missing path and have to reach
        // the same error: without a master password **and** with one. The first
        // is the way M1 asks for a password (and it does not even need to ask,
        // because there is nothing to unlock), the second is the way after
        // choosing or creating the path.
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");

        let without = Vault::open(&path, None).unwrap_err();
        assert!(
            matches!(&without, VaultError::NotFound { path: p } if p == &path),
            "a missing vault without a master password: {without:?}"
        );
        let with = Vault::open(&path, Some(MASTER)).unwrap_err();
        assert_eq!(
            with, without,
            "the master password does not change the answer for a missing file — there \
             is nothing to open"
        );
    }

    #[test]
    fn a_missing_vault_and_a_vault_without_a_master_password_are_not_the_same_error() {
        // This is the claim that the dead check in `open()` was cancelling: two
        // situations, one message. The difference is not pedantry —
        // `NoMasterGiven` claims the file exists, which is false for a missing
        // file, and M1 decides from that message whether to ask for a password.
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");

        let without_file = Vault::open(&path, None).unwrap_err();
        seed(&d).save().unwrap();
        let with_file = Vault::open(&path, None).unwrap_err();

        assert_eq!(with_file, VaultError::NoMasterGiven);
        assert_ne!(
            with_file, without_file,
            "two situations, one error: the message cannot claim at the same time that \
             the file exists and that it does not"
        );
    }

    #[test]
    fn the_message_for_a_missing_vault_says_what_to_do() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        let msg = Vault::open(&path, Some(MASTER)).unwrap_err().to_string();

        assert!(
            msg.contains(&path.display().to_string()),
            "the message must name the path in question, otherwise a user with several \
             profiles does not know which one is meant: {msg}"
        );
        let lower = msg.to_lowercase();
        assert!(
            lower.contains("create"),
            "the message must say what the user should do and not only what happened: {msg}"
        );
        assert!(
            !lower.contains("master"),
            "for a missing vault there is nothing to unlock, so talking about the master \
             password sends the user to an entry that will unlock nothing: {msg}"
        );
    }

    #[test]
    fn an_io_error_names_the_operation_and_not_only_the_cause() {
        // M16: while `write_atomic` and `fs::read` returned a bare `io::Error`,
        // the message was "<path>: Is a directory (os error 21)" — the name of the
        // file, but nothing about **what the program was doing**.
        //
        // The discriminator is the operation, not the path: the old message
        // already had the path, so the claim "the message contains `vault.dat`"
        // would have been meaningless as proof that the message changed.
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        std::fs::create_dir(&path).unwrap();

        let msg = Vault::open(&path, Some(MASTER)).unwrap_err().to_string();

        assert!(
            msg.contains("cannot read"),
            "the message must name what was being done: {msg}"
        );
        assert!(
            msg.contains(&path.display().to_string()),
            "the message must name the path in question: {msg}"
        );
    }

    #[test]
    fn not_found_is_not_a_box_for_every_error() {
        // `NotFound` has to mean **only** "there is no file". A path that is a
        // directory is a different situation and stays `Io` — otherwise the
        // message "there is no vault, create one" would hide the real problem
        // (a mistaken path, a wrong type) behind advice that does not help.
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        std::fs::create_dir(&path).unwrap();

        let e = Vault::open(&path, Some(MASTER)).unwrap_err();
        assert!(
            matches!(e, VaultError::Io(_)),
            "a directory on the way to the vault is an I/O blockage and not a missing \
             vault: {e:?}"
        );
    }

    #[test]
    fn secrets_are_not_recoverable_from_ciphertext() {
        let d = tempfile::tempdir().unwrap();
        let mut v = seed(&d);
        v.save().unwrap();
        let bytes = std::fs::read(d.path().join("vault.dat")).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(
            !text.contains("password-1"),
            "the secret is visible on disk"
        );
        assert!(
            !text.contains(MASTER),
            "the master password is visible on disk"
        );
    }

    // The filter is on `.tmp` in order to catch both shapes of the name (the old
    // `vault.dat.tmp` and the new `vault.dat.<pid>.tmp`) — a filter on the exact
    // name would prove nothing, because it would not know which name was really
    // used.
    fn tmp_leftovers(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect()
    }

    #[test]
    fn save_is_atomic_and_leaves_no_temp_files() {
        let d = tempfile::tempdir().unwrap();
        seed(&d).save().unwrap();
        let leftovers = tmp_leftovers(d.path());
        assert!(
            leftovers.is_empty(),
            "temporary files are left over: {leftovers:?}"
        );
        assert!(d.path().join("vault.dat").exists());
    }

    #[test]
    fn save_uses_a_temporary_file_with_the_pid_in_its_name() {
        // The proof is **from the behaviour of `save()`**, not from a call to
        // `temp_path`: a directory on the path `vault.dat.<pid>.tmp` makes the
        // write impossible (a directory cannot be opened for writing), so
        // `save()` fails. If `save()` used a different name (`vault.dat.tmp`, the
        // old one), the write would pass and this test would fail. The name that
        // stands on that path is in `temp_path`, and that it carries the PID is
        // claimed by `keyring_index::temp_file_name_carries_the_pid`; those two
        // tests together close the chain "`save()` → `temp_path` → PID".
        //
        // Second: `save(&self)` holds no lock, so two threads of the same process
        // get the same PID and therefore the same temporary file. That is a
        // **boundary that remains** (the same as for the index) and it is claimed
        // here **by compilation**, not by a comment.
        fn assert_sync<T: Sync>() {}
        assert_sync::<Vault>();

        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        let tmp = emuterra_fsutil::temp_path(&path);
        std::fs::create_dir(&tmp).unwrap();

        assert!(
            Vault::create(path.clone(), MASTER).unwrap().save().is_err(),
            "`save()` must write through `vault.dat.<pid>.tmp` — a directory on that path \
             is not bypassed"
        );
        assert!(
            tmp.is_dir(),
            "the cause of the problem: a directory on the path of the temporary file"
        );
        assert!(
            !path.exists(),
            "another name for the temporary file must not be used"
        );
    }

    #[test]
    fn a_failed_write_leaves_no_temporary_file() {
        // A directory on the path of the final file: the temporary file is written
        // successfully (with `0600`, at creation), and the `rename` fails — that
        // is the only point at which `save()` leaves after creating the temporary
        // file. A leftover `vault.dat.<pid>.tmp` would be a place the next write
        // takes as its "old" content, and without the `remove_file` branch every
        // failed write would pile up one such file in the config directory.
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        // The order matters: the `Vault` is created **before** the directory. A
        // directory on the path of the final file is already "something that
        // exists at that path", and `create` refuses an existing path
        // (`create_over_an_existing_path_refused_the_vault`) — so the reversed
        // order would be measuring that decision and not the `rename`.
        let mut v = Vault::create(path.clone(), MASTER).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(
            v.save().is_err(),
            "the cause of the problem: the rename over a directory fails"
        );

        let leftovers = tmp_leftovers(d.path());
        assert!(
            leftovers.is_empty(),
            "a failed write must not leave a temporary file: {leftovers:?}"
        );
    }

    #[test]
    fn delete_removes_only_that_key() {
        let d = tempfile::tempdir().unwrap();
        let mut v = seed(&d);
        v.delete(&SecretKey::ssh("h", 22, "root")).unwrap();
        assert!(v.get(&SecretKey::ssh("h", 22, "root")).unwrap().is_none());
        assert!(v.get(&SecretKey::ssh("h2", 22, "root")).unwrap().is_some());
    }

    #[test]
    fn entries_survive_a_second_save() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        let mut v = seed(&d);
        v.save().unwrap();
        v.set(&SecretKey::ssh("h3", 22, "root"), &Secret::new("third"))
            .unwrap();
        v.save().unwrap();

        let v = Vault::open(&path, Some(MASTER)).unwrap();
        assert_eq!(v.len(), 3);
    }

    // --- the nonce of the body: the boundary is `save()`, not `set()` ----------
    //
    // The whole `body` (the list of identifiers + the encrypted entries) sits
    // under **one** nonce, so the boundary of the reuse is precisely `save()`,
    // and not each entry individually (`set()` already draws a new nonce for its
    // own `Entry`). The key is fixed by the pair `(master, salt)`, and both live
    // in the file — so the nonce of the body must not survive between two writes.

    /// The nonce from the **header written to disk**, not from the value in
    /// memory.
    ///
    /// The difference carries weight: a claim that looks only at `self.nonce`
    /// would pass even if `save()` changed the struct field but wrote the old one
    /// into the header — that is, exactly when the file on disk would be
    /// unreadable.
    fn nonce_from_header(path: &Path) -> [u8; NONCE_LEN] {
        let bytes = std::fs::read(path).unwrap();
        let mut n = [0u8; NONCE_LEN];
        // The offset is **not** derived from `HEADER_LEN`: in v3 there is still a
        // `body_len` after the nonce, so `HEADER_LEN - NONCE_LEN..HEADER_LEN`
        // would read the first four bytes of that length as if they were the
        // nonce. The sources of truth are the `OFF_*` constants — the same ones
        // `save()` uses.
        n.copy_from_slice(&bytes[OFF_NONCE..OFF_NONCE + NONCE_LEN]);
        n
    }

    fn salt_from_header(path: &Path) -> Vec<u8> {
        let bytes = std::fs::read(path).unwrap();
        bytes[OFF_SALT..OFF_SALT + SALT_LEN].to_vec()
    }

    /// The nonce that `Vault` holds in memory — the struct field, not the header
    /// on disk.
    ///
    /// A separate accessor so that the claim "the structure and the file carry
    /// the same nonce" has **two sides**: the first claim looks only at the bytes
    /// on disk, this one only at the field. The half-fix is precisely the case in
    /// which they diverge — the field gets a new nonce, the file the old one, and
    /// the user loses every password with a message that blames the master
    /// password.
    fn nonce_in_struct(v: &Vault) -> [u8; NONCE_LEN] {
        v.nonce
    }

    #[test]
    fn every_save_gives_new_bytes_to_the_body_nonce() {
        // The minimum for "save a password, then save one more" is two `save()`s
        // with different content. The same key + the same nonce + two plaintexts
        // is a keystream reuse in an AEAD: it leaks `P1 XOR P2` (two revisions of
        // the list of identifiers, that is all `service`/`user` pairs) and the
        // Poly1305 one-time key, which makes a forgery possible.
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        let mut v = Vault::create(path.clone(), MASTER).unwrap();
        v.set(&SecretKey::ssh("h", 22, "root"), &Secret::new("password-1"))
            .unwrap();
        v.save().unwrap();
        let first = nonce_from_header(&path);
        let first_salt = salt_from_header(&path);

        v.set(
            &SecretKey::ssh("h2", 22, "root"),
            &Secret::new("password-2"),
        )
        .unwrap();
        v.save().unwrap();
        let second = nonce_from_header(&path);

        assert_ne!(
            first, second,
            "the key is the same — `master` and `salt` live in the file — so the same body \
             nonce means the same keystream for two different plaintexts. That reveals the \
             XOR of two records and the Poly1305 one-time key, and an attack on any password \
             in the file becomes possible"
        );

        // The salt is **not** changed: the key is derived from `(master, salt)`, so
        // a new salt on an existing file would require a master password the user
        // does not know — the vault would be unreadable and `WrongMaster` would not
        // say why. This is also the claim that already written vaults stay
        // readable after a fix.
        assert_eq!(
            salt_from_header(&path),
            first_salt,
            "the salt must stay the same across writes — the key is derived from it, so a \
             change would lock a vault written before it (and the message would blame the \
             master password)"
        );
    }

    #[test]
    fn the_header_and_the_structure_carry_the_same_nonce_per_write() {
        // The other side of the same half-fix: `save()` changes only the field and
        // writes the old one into the header (or the other way round). One of
        // these two tests — the one that looks only at the bytes on disk or the
        // one that looks only at the struct — would then stand green on a broken
        // leg, while the file on disk would be unreadable.
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        let mut v = Vault::create(path.clone(), MASTER).unwrap();
        v.set(&SecretKey::ssh("h", 22, "root"), &Secret::new("password-1"))
            .unwrap();
        v.save().unwrap();
        assert_eq!(
            nonce_in_struct(&v),
            nonce_from_header(&path),
            "after the first write the field and the header carry the same nonce"
        );

        v.save().unwrap();
        assert_eq!(
            nonce_in_struct(&v),
            nonce_from_header(&path),
            "after the second write the field and the header carry the same nonce — \
             otherwise `open()` fails with `WrongMaster` and blames a correct master \
             password"
        );
    }

    #[test]
    fn the_body_nonce_changes_even_when_the_content_is_the_same() {
        // "Nothing changed, so the write did nothing" — an excuse for leaving out
        // the new nonce. If the nonce were derived from the content (a hash), two
        // writes of the same state would be the same keystream, and a write
        // without a change is exactly that state. The same master password, the
        // same `salt`, the same `body` — and it still has to get 24 fresh bytes.
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        let mut v = seed(&d);
        v.save().unwrap();
        let first = nonce_from_header(&path);
        v.save().unwrap();
        let second = nonce_from_header(&path);
        assert_ne!(
            first, second,
            "the nonce of the body has to be fresh **per write**, not derived from the \
             content — two writes of the same state under the same key repeat the keystream"
        );
    }

    #[test]
    fn the_vault_opens_after_a_second_write_with_a_changed_nonce() {
        // A half-fix — a changed field in memory with the old nonce written into
        // the header — would pass the first test and **take away every password
        // from the user**: the `body` on disk is encrypted under the previous one
        // and the header claims another, so `open()` fails with `WrongMaster` and
        // the message blames a correct master password. This is the claim that
        // catches that half.
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        let mut v = seed(&d);
        v.save().unwrap();
        v.set(&SecretKey::ssh("h3", 22, "root"), &Secret::new("third"))
            .unwrap();
        v.save().unwrap();

        let w = Vault::open(&path, Some(MASTER)).unwrap();
        assert_eq!(w.len(), 3, "every entry survived both writes");
        for (host, secret) in [("h", "password-1"), ("h2", "password-2"), ("h3", "third")] {
            assert_eq!(
                w.get(&SecretKey::ssh(host, 22, "root"))
                    .unwrap()
                    .map(|s| s.expose().to_string()),
                Some(secret.into()),
                "after the second write the entry `{host}` has to open — the header must \
                 carry the same nonce the `body` was encrypted under, and not only a \
                 changed field in memory"
            );
        }
    }
    #[test]
    fn kdf_parameters_are_read_from_the_file_not_from_config() {
        // a change of the parameters in `settings.toml` must not lock the user's
        // vault out
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        seed(&d).save().unwrap();

        let mut bytes = std::fs::read(&path).unwrap();
        bytes[6..10].copy_from_slice(&1_024u32.to_le_bytes()); // m_cost
        std::fs::write(&path, bytes).unwrap();

        // the file still opens (the parameters come from the file), with another
        // master password → `Unauthenticated` (the derived key differs, so the tag
        // does not pass)
        assert_eq!(
            Vault::open(&path, Some("x")).unwrap_err(),
            VaultError::Unauthenticated
        );
    }

    /// `rekey` keeps the old vault's custom KDF parameters.
    #[test]
    fn rekey_carries_the_custom_kdf_parameters_to_the_new_file() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        let mut v = Vault::create(path.clone(), MASTER).unwrap();
        let custom = KdfParams {
            m_cost: 1_024,
            t_cost: 2,
            p_cost: 1,
        };
        v.params = custom;
        v.key = SecretKey32(derive_key(MASTER, &v.salt, custom).unwrap());
        v.set(&SecretKey::ssh("h", 22, "root"), &Secret::new("password-1"))
            .unwrap();
        v.set(
            &SecretKey::ssh("h2", 22, "root"),
            &Secret::new("password-2"),
        )
        .unwrap();
        v.save().unwrap();

        crate::backend::rekey(&path, MASTER, "another-master-password").unwrap();

        let bytes = std::fs::read(&path).unwrap();
        let word = |off: usize| u32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());
        assert_eq!(word(OFF_M_COST), 1_024, "m_cost");
        assert_eq!(word(OFF_T_COST), 2, "t_cost");
        assert_eq!(word(OFF_P_COST), 1, "p_cost");
        let reopened = Vault::open(&path, Some("another-master-password")).unwrap();
        assert_eq!(reopened.len(), 2);
    }

    #[test]
    fn empty_master_is_rejected_at_create() {
        let d = tempfile::tempdir().unwrap();
        assert!(Vault::create(d.path().join("v.dat"), "").is_err());
    }

    #[test]
    fn an_old_vault_is_refused_loudly_and_not_read_as_empty() {
        // `ver = 1` is a vault written before the `v1/` prefix in the identifier.
        // The file is completely valid and the same master password opens it — so
        // the trap is precisely that it opens without an error. `open` has to fall
        // at the version boundary, and the message has to carry both versions and
        // the cure; a message saying "damaged" here would be untrue (the check
        // stopped at the header, the body was not even looked at) and would not
        // say what the user should do.
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        seed(&d).save().unwrap();

        let mut bytes = std::fs::read(&path).unwrap();
        bytes[OFF_VER] = 1; // ver = 1: a file from before the identifier format change
        std::fs::write(&path, &bytes).unwrap();

        let e = Vault::open(&path, Some(MASTER)).unwrap_err();
        assert_eq!(
            e,
            VaultError::WrongVersion { found: 1 },
            "a wrong file version is a separate error, not `Corrupt`: {e:?}"
        );
        let msg = e.to_string();
        assert!(
            msg.contains("v1") && msg.contains(&format!("v{VERSION}")),
            "the message must carry both versions so that the user knows what is on disk: {msg}"
        );
        assert!(
            msg.contains("Emuterra"),
            "the message must say which program it is about: {msg}"
        );
        assert!(
            !msg.to_lowercase().contains("damaged"),
            "the file is NOT damaged — a false message sends the user to `fsck`: {msg}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_vault_is_written_with_0600_and_not_with_the_permission_from_the_umask() {
        // The file is encrypted, but under `umask 0022` it would come out `0644` —
        // readable by every user on the same machine. The permission has to hold
        // **before** the `rename`: `rename` does not change permissions, it turns
        // the temporary inode into the final file, so the file never existed with
        // `0600` if a `chmod` added it only after the rename.
        use std::os::unix::fs::PermissionsExt as _;
        let d = tempfile::tempdir().unwrap();
        seed(&d).save().unwrap();
        let mode = std::fs::metadata(d.path().join("vault.dat"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(
            mode, 0o600,
            "the vault must arise with 0600 and not with the permission the umask \
             determines: {mode:o}"
        );
    }

    /// Read-back on Windows: the vault file carries the explicit
    /// owner-only DACL — **whatever the directory grants**. A `Get-Acl` check showed a AppData additionally grants a
    /// sandbox group read, and the inherited ACL reached `vault.dat`; the
    /// **protected** descriptor is what the read-back here demands, through
    /// the one door every product writer is checked against
    /// (`crates/emuterra-fsutil/src/win_dacl.rs` proves the mechanism).
    #[cfg(windows)]
    #[test]
    fn on_windows_the_vault_file_carries_the_owner_only_dacl() {
        let d = tempfile::tempdir().unwrap();
        seed(&d).save().unwrap();
        emuterra_fsutil::check_owner_only(&d.path().join("vault.dat"))
            .expect("the vault file is owner-only whatever the directory grants");
    }

    #[cfg(unix)]
    #[test]
    fn a_reused_temporary_file_does_not_pass_its_permission_to_the_final_one() {
        // `OpenOptionsExt::mode` holds only when `open` **creates** the file. If
        // the temporary file already existed — left over from an interrupted write,
        // or created by a build before this fix — `open` would keep its permission
        // and the `rename` would hand that permission to the final file. That is
        // why `create_owner_only` narrows the permission **exactly in that case**
        // (`create_new(true)` fails with `AlreadyExists`) and in no other. The
        // path is the same as with a real write: `vault.dat.<pid>.tmp`.
        use std::os::unix::fs::PermissionsExt as _;
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        let tmp = emuterra_fsutil::temp_path(&path);
        std::fs::write(&tmp, b"left over after an interruption").unwrap();
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            std::fs::metadata(&tmp).unwrap().permissions().mode() & 0o777,
            0o644,
            "the cause of the problem: a temporary file with the permission the umask \
             determines"
        );

        seed(&d).save().unwrap();

        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            mode, 0o600,
            "the final file must not inherit the permission of the leftover temporary \
             one: {mode:o}"
        );
    }

    #[test]
    fn an_old_identifier_in_the_vault_gives_not_found_for_the_new_key() {
        // Why `VERSION` exists at all: the loss at the **entry** level is silent. A
        // vault with old identifiers opens without an error and with a correct
        // master password, so `get()` returns `None` for the new key — the user
        // would see "there is no password" instead of "this is an old vault". The
        // file version boundary is the only thing that turns that silence into a
        // message.
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        let mut v = Vault::create(path.clone(), MASTER).unwrap();
        let old = SecretKey {
            service: crate::SERVICE_SSH.to_string(),
            user: "root@10.0.0.1:22".to_string(),
        };
        v.set(&old, &Secret::new("password-1")).unwrap();
        v.save().unwrap();

        let v = Vault::open(&path, Some(MASTER)).unwrap();
        assert_eq!(
            v.len(),
            1,
            "the entry is there — only under the old identifier"
        );
        assert_eq!(
            v.get(&old).unwrap().map(|s| s.expose().to_string()),
            Some("password-1".into()),
            "the old entry still exists, only the new key does not find it"
        );
        assert!(
            v.get(&SecretKey::ssh("10.0.0.1", 22, "root"))
                .unwrap()
                .is_none(),
            "this is a **silent** dependency on the shape of the key: vault v1 + new key = \
             an empty result with no error at all, so `VERSION` has to grow with the key \
             format"
        );
    }

    // --- `get()` tells "no entry" from "the entry is damaged" (S2-1) ----------
    //
    // `get()` was silently substituting two **different** situations with one:
    // `.ok()?` fell both on a decryption failure and on a UTF-8 conversion failure,
    // and both came out as `None` — exactly as if the key were not in the file. A
    // caller cannot tell "the user never saved a password" from "the file holds an
    // encrypted entry that can no longer be read".
    //
    // **The reachability of these branches is measured in two ways.** From a
    // **changed file** — every content block has its own tag (`entry_aad`), so a
    // damaged byte falls as `CorruptEntry` and the others stay readable; that is
    // shown by
    // `one_damaged_entry_gives_an_error_and_the_others_stay_readable`,
    // `swapping_blocks_in_the_file_does_not_return_a_foreign_password` and
    // `truncating_an_entry_block_is_detected_by_the_entry_name`. And from the
    // **in-memory state**: `set` cannot write bytes that are not UTF-8, and such
    // an entry exists only if somebody writes it bypassing `set` — so the test
    // builds them directly in memory (`write_raw_bytes`), in a state that `set`
    // cannot describe.

    /// Changes the encrypted content of an entry by **one bit**, without changing
    /// any other field: from the outside the entry looks exactly like a valid one.
    fn damage_entry(v: &mut Vault, k: &SecretKey) {
        let e = v
            .entries
            .get_mut(&(k.service.clone(), k.user.clone()))
            .expect("the cause of the problem: the entry must exist before it is damaged");
        assert!(
            !e.ct.is_empty(),
            "the cause of the problem: empty encrypted content"
        );
        e.ct[0] ^= 0x01;
    }

    /// Writes an entry whose plaintext is **an uninitialised byte array** — the
    /// thing `set` cannot write (`expose()` is `&str`), so this state cannot be
    /// reached through any valid API call.
    fn write_raw_bytes(v: &mut Vault, k: &SecretKey, bytes: &[u8]) {
        let cipher = cipher_from(&v.key.0).expect("the derived key is 32 bytes");
        let nonce = random_array::<NONCE_LEN>().expect("random bytes");
        // The AAD is the same one `set()` puts in: without it `get()` would fall on
        // the tag check and not on UTF-8 — and the test would be measuring the wrong
        // boundary.
        let aad = entry_aad(&v.nonce, &k.service, &k.user);
        let ct = cipher
            .encrypt(
                (&nonce).into(),
                Payload {
                    msg: bytes,
                    aad: &aad,
                },
            )
            .expect("encrypting the bytes");
        v.entries
            .insert((k.service.clone(), k.user.clone()), Entry { nonce, ct });
    }

    #[test]
    fn a_damaged_entry_gives_an_error_and_not_an_empty() {
        let d = tempfile::tempdir().unwrap();
        let mut v = seed(&d);
        let k = SecretKey::ssh("h", 22, "root");
        damage_entry(&mut v, &k);

        let e = v.get(&k).unwrap_err();
        assert!(
            matches!(e, VaultError::CorruptEntry { .. }),
            "a damaged entry must come as a separate error and not as [there is no \
             password]: {e:?}"
        );
    }

    #[test]
    fn a_missing_entry_gives_an_empty_and_not_an_error() {
        let d = tempfile::tempdir().unwrap();
        let v = seed(&d);

        assert_eq!(
            v.get(&SecretKey::ssh("missing-host", 2222, "root"))
                .unwrap(),
            None,
            "a missing key is **not** a fault: the user got here after choosing a host \
             that is not in the vault"
        );
    }

    #[test]
    fn a_damaged_and_a_missing_entry_are_not_the_same_answer() {
        // This is the claim that `.ok()?` was cancelling, and the only proof
        // against a future return to `Option`: two situations, two answers.
        // Without the `assert_ne!` the tests "damaged → error" and "missing →
        // empty" would pass separately even after a refactor that crammed them
        // into one outcome — and that is exactly the fault being fixed here.
        let d = tempfile::tempdir().unwrap();
        let mut v = seed(&d);
        let damaged = SecretKey::ssh("h", 22, "root");
        damage_entry(&mut v, &damaged);

        let missing = v.get(&SecretKey::ssh("missing-host", 2222, "root"));
        let damaged_result = v.get(&damaged);

        assert_ne!(
            damaged_result, missing,
            "two situations, one answer — the user cannot tell 'you have no saved \
             password' from 'the password is there but can no longer be read'"
        );
    }

    #[test]
    fn a_plaintext_that_is_not_utf8_is_an_entry_error_and_not_an_empty() {
        let d = tempfile::tempdir().unwrap();
        let mut v = seed(&d);
        let k = SecretKey::ssh("h2", 22, "root");
        write_raw_bytes(&mut v, &k, &[0xff, 0xfe, 0xfd]);

        let e = v.get(&k).unwrap_err();
        assert!(
            matches!(&e, VaultError::CorruptEntry { reason, .. } if reason.contains("UTF-8")),
            "an uninitialised plaintext must have its own reason and not `WrongMaster` \
             (which blames a correct master password) and not an empty: {e:?}"
        );
    }

    #[test]
    fn the_error_about_a_damaged_entry_says_what_happened_and_what_to_do() {
        let d = tempfile::tempdir().unwrap();
        let mut v = seed(&d);
        let k = SecretKey::ssh("h", 22, "root");
        damage_entry(&mut v, &k);

        let msg = v.get(&k).unwrap_err().to_string();

        // What happened: the named entry and what is wrong with it.
        assert!(
            msg.contains("v1/root@h:22") && msg.contains(crate::SERVICE_SSH),
            "the message must name **which** entry is damaged — a vault with several \
             hosts gives one message for all of them, so the user does not know what to \
             check: {msg}"
        );
        // Why: the encrypted content does not authenticate.
        assert!(
            msg.to_lowercase().contains("authenticate") || msg.contains("decrypt"),
            "the message must say why it cannot be read: {msg}"
        );
        // What to do: the message must not stop at "damaged".
        assert!(
            msg.to_lowercase().contains("again"),
            "the message must say what the user can do and not only what happened: {msg}"
        );
        // And the boundary towards the other error: the master password is **not**
        // to blame. A message that blames it sends the user to change it — and with
        // that they lose access to every other readable password in the same file.
        assert_ne!(
            msg,
            VaultError::Unauthenticated.to_string(),
            "a damaged entry must not come as [wrong master password]: {msg}"
        );
    }

    /// The value of the secret that the test writes under the damaged entry. The
    /// marker is the same as in `tests/no_leak.rs`: its appearance in any output
    /// means a leak.
    const SECRET: &str = "MARKER-SECRET-123";

    #[test]
    fn the_error_about_a_damaged_entry_does_not_repeat_the_secret_value() {
        // `CorruptEntry` deliberately carries `service` and `user` — the caller
        // must know **which** password to enter again, and the `SecretKey` is data
        // (the same that `emt secret list` already shows), not a secret. This
        // is the proof that that boundary holds: the error arises from a **real**
        // damage of the entry, so both outputs (`Display` for the user, `Debug` for
        // the log) pass through the real fields of a real error, and not through a
        // hand-assembled example — outside this module a damaged entry cannot be
        // reached (`entries` is private).
        let d = tempfile::tempdir().unwrap();
        let mut v = Vault::create(d.path().join("vault.dat"), MASTER).unwrap();
        let healthy = SecretKey::ssh("h2", 22, "root");
        let damaged = SecretKey::ssh("h", 22, "root");
        v.set(&damaged, &Secret::new(SECRET)).unwrap();
        v.set(&healthy, &Secret::new(SECRET)).unwrap();
        damage_entry(&mut v, &damaged);

        let e = v.get(&damaged).unwrap_err();

        // A positive control before the claim: the same value **is** in the vault,
        // so "the marker is not in the message" does not hold on an empty case.
        assert_eq!(
            v.get(&healthy).unwrap().map(|s| s.expose().to_string()),
            Some(SECRET.into()),
            "the cause of the problem: the value must exist in the vault for the claim to \
             make sense"
        );
        // The other side of the same control: the message **is** written from the
        // real fields.
        assert!(
            e.to_string().contains("v1/root@h:22"),
            "the cause of the problem: the message does not contain the entry identifier, \
             so the claim [no secret in the message] says nothing about its fields"
        );

        for (how, output) in [("Display", e.to_string()), ("Debug", format!("{e:?}"))] {
            assert!(
                !output.contains(SECRET),
                "the value of the secret leaked through {how} `CorruptEntry`:\n{output}"
            );
        }
    }

    #[test]
    fn a_failed_save_does_not_mask_the_damage() {
        // This is the worst shape of harm that `Corrupt` as opposed to
        // `CorruptEntry` separates: `save()` rewrites **all** entries under a new
        // nonce, so the damaged byte would silently go into a new file and nobody
        // would know afterwards that anything had been there. Writing over a
        // damaged state must therefore preserve the damage — and `get()` must keep
        // reporting it, and not as an empty.
        //
        // The expectation is **stronger** than it was before the change: once
        // `save()` passed and carried the damaged block along (`continue`) — so an
        // unreadable revision ended up on disk reported as success. Today the write
        // is refused, the file is byte-identical, and the damage stays **where it
        // is**: in the handle that sees it. What disappeared silently into an
        // overwritten file is no longer a possible outcome.
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        let mut v = seed(&d);
        v.save().unwrap();
        let before = std::fs::read(&path).unwrap();

        let mut v = Vault::open(&path, Some(MASTER)).unwrap();
        let damaged = SecretKey::ssh("h", 22, "root");
        let healthy = SecretKey::ssh("h2", 22, "root");
        damage_entry(&mut v, &damaged);
        assert!(
            v.save().is_err(),
            "a write of a state that cannot be read must fail and not silently overwrite \
             the file"
        );
        assert_eq!(
            std::fs::read(&path).unwrap(),
            before,
            "a refused write must not change anything on disk"
        );

        let w = Vault::open(&path, Some(MASTER))
            .expect("the cause of the problem: the file does not open");
        assert_eq!(
            w.get(&healthy).unwrap().map(|s| s.expose().to_string()),
            Some("password-2".into()),
            "the cause of the problem: a healthy entry survives the write, so the claim \
             about the damaged one does not hold on an empty vault"
        );
        assert!(
            matches!(v.get(&damaged), Err(VaultError::CorruptEntry { .. })),
            "the damage must stay reported even after the refused write — not erased by a \
             silent overwrite of the whole body: {:?}",
            v.get(&damaged).map(|s| s.is_some())
        );
        assert_eq!(
            w.get(&damaged).unwrap().map(|s| s.expose().to_string()),
            Some("password-1".into()),
            "the damage from memory must not reach the disk: the revision that stayed there \
             is the one the user saved, so the next opening is readable"
        );
    }

    #[test]
    fn the_cure_from_the_message_set_and_save_really_puts_the_vault_in_order() {
        // The `CorruptEntry` message offers a procedure ("enter this password again
        // and save it"). A check instead of a claim: a claim that cannot be
        // executed is worse than a message with no procedure — the same as
        // `clear_poison` in `keychain.rs`. So here **literally what the message
        // says** is executed, over the file on disk, and it is checked that after
        // that the vault works.
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        let mut v = seed(&d);
        v.save().unwrap();

        let mut v = Vault::open(&path, Some(MASTER)).unwrap();
        let damaged = SecretKey::ssh("h", 22, "root");
        let healthy = SecretKey::ssh("h2", 22, "root");
        damage_entry(&mut v, &damaged);
        // The cure from the message has its own condition: `set` has to replace the
        // damaged entry, because `save()` refuses a state it cannot read. That half
        // of the claim is executed here too — a message that offers a procedure
        // which does not work is worse than a message with no procedure.
        let e = v.save().unwrap_err();
        assert!(
            matches!(&e, VaultError::CorruptEntry { user, .. } if user == &damaged.user),
            "the refused write names THAT entry, otherwise the user does not know which \
             password to enter again: {e:?}"
        );
        assert!(
            v.get(&damaged).is_err(),
            "the cause of the problem: the entry is not damaged, so the repair proves nothing"
        );

        // Step 1 and 2 from the message: enter the same password again, then save.
        v.set(&damaged, &Secret::new("password-1")).unwrap();
        v.save().unwrap();

        // The expectation: the file on disk is readable, the repaired entry works,
        // and the **other** entry is untouched — that is the promise of "only this
        // one" from the message.
        let w = Vault::open(&path, Some(MASTER)).expect("after the repair the file must open");
        assert_eq!(
            w.get(&damaged).unwrap().map(|s| s.expose().to_string()),
            Some("password-1".into()),
            "the repaired entry must be readable after reopening"
        );
        assert_eq!(
            w.get(&healthy).unwrap().map(|s| s.expose().to_string()),
            Some("password-2".into()),
            "repairing one entry must not change another"
        );
        assert_eq!(
            w.len(),
            2,
            "no duplicates: `set` replaces the entry and does not add a new one"
        );
    }

    // ==== v3: every entry authenticates itself, for its own identifier ========
    //
    // This group of tests is the **RED phase** for the format change from v2 to
    // v3. In the v2 format the whole body sits under one AEAD tag, so:
    //
    // - swapping two entries falls into no branch that knows whose password it is,
    //   and is silently accepted instead (the first test);
    // - one damaged byte brings down the tag of the body, so `open()` falls and
    //   **cannot** name the damaged entry (the third test);
    // - `ver = 2` is a file this build opens without an error (the fifth test).
    //
    // The claims about the field layout in the v3 header (the `V3_*` constants
    // below) are deliberately an **independent copy** of the layout from the
    // documentation at the top of the file, and not the `OFF_*` constants of the
    // source: a test that read the same constants as the implementation could not
    // see that a field had moved — the test would show green even for a file that
    // is impossible to read.

    /// The v3 header format in bytes: `magic|ver|kdf|m_cost|t_cost|p_cost|
    /// salt(16)|nonce(24)|body_len(4)`.
    const V3_HEADER: usize = 62;
    /// The position of the `body_len` field in the v3 header — right after the body
    /// nonce.
    const V3_OFF_BODY_LEN: usize = 58;
    /// The Poly1305 tag that `Aead` adds to every encrypted block.
    const TAG_LEN: usize = 16;

    /// Writes the file in the **old v2 format** by hand, without `save()`: a
    /// 58-byte header with `ver = 2` and one AEAD block over the whole body
    /// (`count`, then for each entry the identifiers, the nonce and the encrypted
    /// secret).
    ///
    /// Why by hand and not "take a file from some build": v2 is the same shape
    /// that `save()` writes, so it can neither be told apart nor extracted — and
    /// the claim "this build refuses v2 before anyone tries to interpret it" has
    /// to be executed over a file that is a **completely valid** v2 file, with the
    /// **correct** master password.
    fn write_v2_file(path: &Path, master: &str, entries: &[(&str, &str, &str)]) {
        let salt = random_array::<SALT_LEN>().unwrap();
        let params = KdfParams {
            m_cost: DEFAULT_M_COST,
            t_cost: DEFAULT_T_COST,
            p_cost: DEFAULT_P_COST,
        };
        let key = derive_key(master, &salt, params).unwrap();
        let cipher = cipher_from(&key).unwrap();
        let nonce = random_array::<NONCE_LEN>().unwrap();

        let mut body = Vec::new();
        body.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        for (service, user, secret) in entries {
            for s in [service.as_bytes(), user.as_bytes()] {
                body.extend_from_slice(&(s.len() as u32).to_le_bytes());
                body.extend_from_slice(s);
            }
            let ct = cipher.encrypt((&nonce).into(), secret.as_bytes()).unwrap();
            body.extend_from_slice(&nonce);
            body.extend_from_slice(&(ct.len() as u32).to_le_bytes());
            body.extend_from_slice(&ct);
        }

        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.push(2); // ver = 2 — a format this build does NOT read
        out.push(KDF_ARGON2ID);
        out.extend_from_slice(&params.m_cost.to_le_bytes());
        out.extend_from_slice(&params.t_cost.to_le_bytes());
        out.extend_from_slice(&params.p_cost.to_le_bytes());
        out.extend_from_slice(&salt);
        out.extend_from_slice(&nonce);
        assert_eq!(
            out.len(),
            58,
            "the cause of the problem: the v2 header is 58 B"
        );
        out.extend_from_slice(&cipher.encrypt((&nonce).into(), body.as_slice()).unwrap());
        std::fs::write(path, &out).unwrap();
    }

    /// The start and the length of the range of encrypted entries (the area after
    /// the encrypted manifest). `None` if the file is not in the v3 shape — then
    /// the claim about the layout below the test is wrong and that has to show up
    /// as a message, not as a failure.
    fn v3_blocks(bytes: &[u8]) -> Option<(usize, usize)> {
        let body_len = u32::from_le_bytes(
            bytes
                .get(V3_OFF_BODY_LEN..V3_OFF_BODY_LEN + 4)?
                .try_into()
                .ok()?,
        ) as usize;
        let start = V3_HEADER.checked_add(body_len)?;
        if start > bytes.len() {
            return None;
        }
        Some((start, bytes.len() - start))
    }

    /// Three entries with different secrets; the third (`h3`) exists so that the
    /// deletion test has something to delete from the **end** of the block range.
    fn seed3(dir: &tempfile::TempDir) -> Vault {
        let mut v = seed(dir);
        v.set(
            &SecretKey::ssh("h3", 22, "root"),
            &Secret::new("password-3"),
        )
        .unwrap();
        v
    }

    /// Swaps the encrypted contents of two entries in memory, together with the
    /// nonce.
    ///
    /// This is **what an attacker does to the file**, mirrored onto the in-memory
    /// state: two valid blocks with valid tags, put in each other's places.
    /// Nobody touches the key there, adds or changes a single byte — which is why
    /// in the v2 format the swap is accepted completely silently.
    fn swap_encrypted_entries(v: &mut Vault, a: &SecretKey, b: &SecretKey) {
        let ida = (a.service.clone(), a.user.clone());
        let idb = (b.service.clone(), b.user.clone());
        let (na, nb) = (v.entries[&ida].nonce, v.entries[&idb].nonce);
        let (ca, cb) = (v.entries[&ida].ct.clone(), v.entries[&idb].ct.clone());
        v.entries.get_mut(&ida).unwrap().nonce = nb;
        v.entries.get_mut(&ida).unwrap().ct = cb;
        v.entries.get_mut(&idb).unwrap().nonce = na;
        v.entries.get_mut(&idb).unwrap().ct = ca;
    }

    /// The primary proof that the per-entry authentication is real and not
    /// decoration.
    #[test]
    fn swapping_an_entry_between_two_services_is_detected() {
        let d = tempfile::tempdir().unwrap();
        let mut v = seed(&d);
        let a = SecretKey::ssh("h", 22, "root");
        let b = SecretKey::ssh("h2", 22, "root");

        // A positive control before the claim: before the swap every entry gives its
        // OWN secret, so the claim "there is no foreign secret" does not hold on an
        // empty or coincidental case.
        assert_eq!(
            v.get(&a).unwrap().map(|s| s.expose().to_string()),
            Some("password-1".into())
        );
        assert_eq!(
            v.get(&b).unwrap().map(|s| s.expose().to_string()),
            Some("password-2".into())
        );

        swap_encrypted_entries(&mut v, &a, &b);

        for (k, foreign) in [(&a, "password-2"), (&b, "password-1")] {
            let r = v.get(k);
            assert!(
                !matches!(r, Ok(Some(ref s)) if s.expose() == foreign),
                "the entry `{}` got a FOREIGN secret `{foreign}` — the encrypted blocks are \
                 read under the identifier they were not encrypted under: {r:?}",
                k.user
            );
        }
        // Not "there is no password" (a silent empty), but a named entry that cannot
        // be read: the user has to know **which** password to enter again.
        let e = v.get(&a).unwrap_err();
        assert!(
            matches!(&e, VaultError::CorruptEntry { user, .. } if user == &a.user),
            "the error must name the entry under which the block is read and not merely say \
             that it does not work: {e:?}"
        );
    }

    /// The same swap, but **on the file**: two blocks of the same length (the
    /// secrets "password-1" and "password-2" are 9 bytes each, so the blocks are
    /// of equal length) are swapped in bytes, without the key and without any
    /// other byte.
    #[test]
    fn swapping_blocks_in_the_file_does_not_return_a_foreign_password() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        seed(&d).save().unwrap();

        let mut bytes = std::fs::read(&path).unwrap();
        let (start, len) = v3_blocks(&bytes)
            .expect("the cause of the problem: the file must be in the v3 shape for the blocks to have a position");
        let block = len / 2;
        assert_eq!(
            len,
            2 * block,
            "the cause of the problem: these two blocks must be of equal length to be swapped \
             in place"
        );
        for i in 0..block {
            bytes.swap(start + i, start + block + i);
        }
        std::fs::write(&path, &bytes).unwrap();

        let w = Vault::open(&path, Some(MASTER)).expect(
            "a swap of blocks must not bring down the whole vault: the manifest is untouched",
        );
        let a = SecretKey::ssh("h", 22, "root");
        let b = SecretKey::ssh("h2", 22, "root");
        for (k, foreign) in [(&a, "password-2"), (&b, "password-1")] {
            let r = w.get(k);
            assert!(
                !matches!(r, Ok(Some(ref s)) if s.expose() == foreign),
                "the file with swapped blocks returned a FOREIGN secret `{foreign}` for `{}`: {r:?}",
                k.user
            );
        }
    }

    /// One damaged byte in one block must not bring down the whole vault, and the
    /// error must name **that** entry.
    #[test]
    fn one_damaged_entry_gives_an_error_and_the_others_stay_readable() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        seed(&d).save().unwrap();

        let mut bytes = std::fs::read(&path).unwrap();
        let (start, len) = v3_blocks(&bytes)
            .expect("the cause of the problem: the file must be in the v3 shape for the blocks to have a position");
        let block = len / 2;
        assert_eq!(
            len,
            2 * block,
            "the cause of the problem: these two blocks must be of equal length"
        );
        // The order in the file is the order of the `BTreeMap`, and
        // `v1/root@h2:22` sorts **before** `v1/root@h:22` (`'2' < ':'`). So the second
        // block is the damaged one — and that is claimed here in written text, not
        // by an assumption: `get(&damaged)` has to fall and `get(&healthy)` has to
        // read.
        let damaged = SecretKey::ssh("h", 22, "root");
        let healthy = SecretKey::ssh("h2", 22, "root");
        assert_eq!(
            healthy.user, "v1/root@h2:22",
            "the cause of the problem: the identifier changes"
        );
        assert!(
            damaged.user > healthy.user,
            "the cause of the problem: the order in the file is the BTreeMap"
        );
        bytes[start + block + 1] ^= 0x01;
        std::fs::write(&path, &bytes).unwrap();

        let w = Vault::open(&path, Some(MASTER))
            .expect("one damaged block must not bring down the whole vault — the others are read");

        let e = w.get(&damaged).unwrap_err();
        assert!(
            matches!(&e, VaultError::CorruptEntry { service, user, .. }
                if service == &damaged.service && user == &damaged.user),
            "the error must name THAT entry (service and user) and not some other one: {e:?}"
        );
        assert_eq!(
            w.get(&healthy).unwrap().map(|s| s.expose().to_string()),
            Some("password-2".into()),
            "the other entry must stay readable — that is exactly what the `CorruptEntry` \
             message promises"
        );
    }
    /// Deleting or reordering an entry has to fall. An attacker cannot change the
    /// manifest (it is encrypted and tagged), so the only thing they can do to
    /// "drop" an entry is to truncate its block — and then the lengths from the
    /// manifest do not match the file.
    #[test]
    fn truncating_an_entry_block_is_detected_by_the_entry_name() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        seed3(&d).save().unwrap();

        let bytes = std::fs::read(&path).unwrap();
        let (start, len) = v3_blocks(&bytes)
            .expect("the cause of the problem: the file must be in the v3 shape for the blocks to have a position");
        // The order in the file is the order of the `BTreeMap` over the pair
        // `(service, user)`, and `':'` (0x3A) sorts **after** `'2'` and `'3'` — so
        // the last block is the one for `v1/root@h:22`, not for `h3`. The claim is
        // not left to memory: the last key is computed from the same array that
        // `save()` walks.
        let mut keys = [
            SecretKey::ssh("h", 22, "root"),
            SecretKey::ssh("h2", 22, "root"),
            SecretKey::ssh("h3", 22, "root"),
        ];
        keys.sort_by(|a, b| (&a.service, &a.user).cmp(&(&b.service, &b.user)));
        let last = keys[2].user.clone();
        // All three secrets are 9 bytes each, so the blocks are of equal length.
        let block = len / 3;
        assert_eq!(
            3 * block,
            len,
            "the cause of the problem: all three blocks must be of equal length"
        );

        // `body_len` in the header stays the same: the attacker must not change the
        // manifest and cannot repeat it under a foreign tag either — so the
        // truncation is detected.
        let shortened = bytes[..start + 2 * block].to_vec();
        std::fs::write(&path, &shortened).unwrap();

        let e = Vault::open(&path, Some(MASTER)).unwrap_err();
        assert!(
            matches!(&e, VaultError::CorruptEntry { user, .. } if user == &last),
            "a file without the block of the last entry has to fall while naming THAT \
             entry: {e:?}"
        );
    }

    /// A change to the manifest — a deletion or a reordering of records — does not
    /// pass.
    #[test]
    fn a_change_to_the_manifest_is_detected() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        seed3(&d).save().unwrap();

        let mut bytes = std::fs::read(&path).unwrap();
        let (start, _) = v3_blocks(&bytes)
            .expect("the cause of the problem: the file must be in the v3 shape for the blocks to have a position");
        assert!(
            start > V3_HEADER,
            "the cause of the problem: the manifest must have content"
        );
        bytes[V3_HEADER] ^= 0x01;
        std::fs::write(&path, &bytes).unwrap();

        let e = Vault::open(&path, Some(MASTER)).unwrap_err();
        assert!(
            !matches!(e, VaultError::Corrupt(_)),
            "a changed manifest must not fall as `Corrupt` (an unreadable record): it is \
             readable, it simply did not prove itself under this key: {e:?}"
        );
        let msg = e.to_string();
        // The message must name **both** possible causes. The old message claimed
        // that the vault is intact — a claim this level cannot make, because the
        // only check that exists is the one that just failed.
        let lower = msg.to_lowercase();
        assert!(
            lower.contains("password is wrong") && lower.contains("file was changed"),
            "a changed file must not be declared intact nor blamed on the password alone — \
             the message must name both causes, which cannot be told apart: {msg}"
        );
    }

    /// A file in the v2 format — completely valid, with the correct master
    /// password — has to fall at the version boundary, loudly, and not as a
    /// "wrong password".
    #[test]
    fn a_v2_file_is_refused_loudly_and_not_as_a_wrong_password() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        write_v2_file(
            &path,
            MASTER,
            &[
                (crate::SERVICE_SSH, "v1/root@h:22", "password-1"),
                (crate::SERVICE_SSH, "v1/root@h2:22", "password-2"),
            ],
        );

        let e = Vault::open(&path, Some(MASTER)).unwrap_err();
        assert_eq!(
            e,
            VaultError::WrongVersion { found: 2 },
            "a v2 file with the correct master password has to fall as a wrong version: {e:?}"
        );
        assert_ne!(
            e,
            VaultError::Unauthenticated,
            "a v2 file must not come as a wrong master password: the user would change a \
             password that is correct and lose the passwords"
        );
        let msg = e.to_string();
        assert!(
            msg.contains("v2") && msg.contains("v3"),
            "the message must carry both versions: {msg}"
        );
        assert!(
            msg.contains("Emuterra"),
            "the message must say which program it is about: {msg}"
        );
    }

    /// Writing must not repeat the nonce of an entry: the key is the same (`master`
    /// and `salt` live in the file), so the same nonce with a different plaintext
    /// repeats the keystream.
    #[test]
    fn every_save_gives_fresh_nonces_to_the_individual_entries_too() {
        let d = tempfile::tempdir().unwrap();
        let mut v = seed(&d);
        v.save().unwrap();
        let before: Vec<[u8; NONCE_LEN]> = v.entries.values().map(|e| e.nonce).collect();
        v.save().unwrap();
        let after: Vec<[u8; NONCE_LEN]> = v.entries.values().map(|e| e.nonce).collect();

        assert_ne!(
            before, after,
            "a write has to give a fresh nonce to EVERY entry and not only to the body of the \
             file — the key is the same, so the same nonce of an entry means the same \
             keystream"
        );
        assert_eq!(
            v.get(&SecretKey::ssh("h", 22, "root"))
                .unwrap()
                .map(|s| s.expose().to_string()),
            Some("password-1".into()),
            "the cause of the problem: after fresh nonces the secret must stay the same"
        );
    }

    /// A round-trip survives everything, including identifiers that are not ASCII.
    #[test]
    fn a_round_trip_also_preserves_non_ascii_identifiers() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        let keys = [
            SecretKey {
                service: "サービス".to_string(),
                user: "v1/user@ホスト.example:22".to_string(),
            },
            SecretKey {
                service: crate::SERVICE_KEY_PASSPHRASE.to_string(),
                user: "v1/root@localhost:22".to_string(),
            },
        ];
        let mut v = Vault::create(path.clone(), MASTER).unwrap();
        for (i, k) in keys.iter().enumerate() {
            v.set(k, &Secret::new(format!("secret-{i}-🔐"))).unwrap();
        }
        v.save().unwrap();
        drop(v);

        let w = Vault::open(&path, Some(MASTER)).unwrap();
        assert_eq!(w.len(), 2);
        for (i, k) in keys.iter().enumerate() {
            assert_eq!(
                w.get(k).unwrap().map(|s| s.expose().to_string()),
                Some(format!("secret-{i}-🔐")),
                "an identifier that is not ASCII has to pass through the manifest and the \
                 AAD unchanged: {k:?}"
            );
        }
    }

    /// The header that `save()` writes and the header that `from_bytes` reads have
    /// to be the same layout. One is written row by row with `push` calls, the
    /// other is read with the `OFF_*` constants — two independent points of the same
    /// record.
    #[test]
    fn the_header_save_writes_is_the_one_the_source_reads() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        let mut v = seed(&d);
        v.save().unwrap();
        let b = std::fs::read(&path).unwrap();

        assert_eq!(&b[OFF_MAGIC..OFF_VER], MAGIC, "`magic`");
        assert_eq!(b[OFF_VER], VERSION, "`ver`");
        assert_eq!(b[OFF_KDF], KDF_ARGON2ID, "`kdf`");
        assert_eq!(
            u32::from_le_bytes(b[OFF_M_COST..OFF_T_COST].try_into().unwrap()),
            DEFAULT_M_COST,
            "`m_cost`"
        );
        assert_eq!(
            u32::from_le_bytes(b[OFF_T_COST..OFF_P_COST].try_into().unwrap()),
            DEFAULT_T_COST,
            "`t_cost`"
        );
        assert_eq!(
            u32::from_le_bytes(b[OFF_P_COST..OFF_SALT].try_into().unwrap()),
            DEFAULT_P_COST,
            "`p_cost`"
        );
        assert_eq!(&b[OFF_SALT..OFF_NONCE], &v.salt[..], "`salt`");
        assert_eq!(&b[OFF_NONCE..OFF_BODY_LEN], &v.nonce[..], "`nonce`");
        // `body_len` has to cover **exactly** the encrypted manifest, otherwise the
        // first content block starts at the wrong place.
        let body_len = u32::from_le_bytes(b[OFF_BODY_LEN..HEADER_LEN].try_into().unwrap()) as usize;
        let (start, _) =
            v3_blocks(&b).expect("the cause of the problem: the file must be in the v3 shape");
        assert_eq!(
            body_len + HEADER_LEN,
            start,
            "`body_len` has to point exactly at the end of the encrypted manifest — otherwise \
             the first content block starts at the wrong place"
        );
    }

    /// The header says a `body_len` larger than the file has → `Corrupt`, **before**
    /// the key derivation. The claim from the `from_bytes` comment is that that
    /// number is visible without the key, so a mismatch cannot hide behind a wrong
    /// password: the proof is the same file read with a **wrong** master password.
    #[test]
    fn a_structural_mismatch_is_visible_even_with_a_wrong_password() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        seed(&d).save().unwrap();

        let mut bytes = std::fs::read(&path).unwrap();
        let saved = bytes[OFF_BODY_LEN..HEADER_LEN].to_vec();
        bytes[OFF_BODY_LEN..HEADER_LEN].copy_from_slice(&100_000u32.to_le_bytes());
        std::fs::write(&path, &bytes).unwrap();

        // The same mismatch, two passwords: the same error. If one of them had been
        // `Unauthenticated`, the claim "the structure is visible before the key" would
        // have failed.
        let e = Vault::open(&path, Some("wrong")).unwrap_err();
        assert!(
            matches!(&e, VaultError::Corrupt(m) if m.contains("manifest")),
            "the header mismatch has to fall as `Corrupt` even with a wrong password: {e:?}"
        );
        bytes[OFF_BODY_LEN..HEADER_LEN].copy_from_slice(&saved);
        std::fs::write(&path, &bytes).unwrap();
        assert!(
            Vault::open(&path, Some(MASTER)).is_ok(),
            "the cause of the problem: the restored header has to pass the structure check"
        );
    }

    /// The nonce of a write is part of the AAD of the manifest, so it cannot be
    /// changed in the header while the manifest stays verifiable. The claim from
    /// the `manifest_aad` comment.
    #[test]
    fn changing_the_aad_nonce_in_the_header_does_not_verify_the_manifest() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        seed(&d).save().unwrap();

        let mut bytes = std::fs::read(&path).unwrap();
        bytes[OFF_NONCE] ^= 0x01;
        std::fs::write(&path, &bytes).unwrap();

        assert!(
            matches!(
                Vault::open(&path, Some(MASTER)).unwrap_err(),
                VaultError::Unauthenticated
            ),
            "the nonce of a write must be bound to the manifest — without that connection the \
             same manifest would pass under a foreign header"
        );
    }

    /// Damage **from the file** does not survive `save()` — the write is refused,
    /// the file stays byte-identical, and `get()` still reports the damaged entry.
    /// The claim is on a real file, not only on the in-memory state.
    #[test]
    fn a_damaged_entry_from_the_file_survives_the_write() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        seed(&d).save().unwrap();

        let mut bytes = std::fs::read(&path).unwrap();
        let (start, len) = v3_blocks(&bytes).expect("the file must be in the v3 shape");
        let block = len / 2;
        assert_eq!(
            len,
            2 * block,
            "the cause of the problem: the blocks must be of equal length"
        );
        // The second block in `BTreeMap` order belongs to `v1/root@h:22` (see
        // `one_damaged_entry_gives_an_error_and_the_others_stay_readable`).
        bytes[start + block] ^= 0x01;
        std::fs::write(&path, &bytes).unwrap();

        let mut v = Vault::open(&path, Some(MASTER)).expect("opening with a damaged block");
        let damaged = SecretKey::ssh("h", 22, "root");
        assert!(
            v.get(&damaged).is_err(),
            "the cause of the problem: the entry is not damaged"
        );
        let before = std::fs::read(&path).unwrap();
        assert!(
            v.save().is_err(),
            "`save()` must not rewrite the bytes that AEAD no longer accepts as if they were \
             readable"
        );
        assert_eq!(
            std::fs::read(&path).unwrap(),
            before,
            "a refused write must not change anything on disk"
        );

        let w = Vault::open(&path, Some(MASTER)).expect("after the write the file must open");
        assert!(
            matches!(w.get(&damaged), Err(VaultError::CorruptEntry { .. })),
            "the damage from the file has to stay visible — the bytes AEAD no longer accepts \
             can neither be obtained nor moved into a new file"
        );
        assert_eq!(
            w.get(&SecretKey::ssh("h2", 22, "root"))
                .unwrap()
                .map(|s| s.expose().to_string()),
            Some("password-2".into()),
            "the cause of the problem: a healthy entry must survive the write"
        );
    }

    /// The content in memory is encrypted. The claim from the doc comment of the
    /// `Vault` structure — without a test it would be a comment.
    #[test]
    fn the_content_of_the_vault_in_memory_is_encrypted() {
        let d = tempfile::tempdir().unwrap();
        let v = seed(&d);
        let raw: Vec<u8> = v
            .entries
            .values()
            .flat_map(|e| e.ct.iter().copied())
            .collect();
        let text = String::from_utf8_lossy(&raw);
        for secret in ["password-1", "password-2"] {
            assert!(
                !text.contains(secret),
                "the plaintext secret `{secret}` is in the memory of `Vault`"
            );
        }
    }

    /// Two manifest records under the same identifier have to be an error and not a
    /// silent drop of the second: the `BTreeMap` would overwrite it, so the record
    /// count in the manifest would say 2 while the map has 1 — that is exactly "an
    /// attacker silently dropped an entry" from requirement 3, only without an
    /// attacker.
    #[test]
    fn a_duplicate_identifier_in_the_manifest_is_an_error_and_not_a_silent_drop() {
        let mut manifest = Vec::new();
        manifest.extend_from_slice(&2u32.to_le_bytes());
        for _ in 0..2 {
            for s in [crate::SERVICE_SSH.as_bytes(), b"v1/root@h:22".as_slice()] {
                manifest.extend_from_slice(&(s.len() as u32).to_le_bytes());
                manifest.extend_from_slice(s);
            }
            manifest.extend_from_slice(&[7u8; NONCE_LEN]);
            manifest.extend_from_slice(&4u32.to_le_bytes());
        }

        // `unwrap_err` needs `Debug` on the `Ok` side, and `ManifestEntry` does not
        // have it — and does not need it: not one of its bytes is a secret. The
        // failure message is therefore written from the `Result` and not from the
        // type that is not displayed.
        let e = match decode_manifest(&manifest) {
            Err(e) => e,
            Ok(z) => panic!(
                "a duplicate identifier was accepted silently: {} records",
                z.len()
            ),
        };
        assert!(
            matches!(&e, VaultError::Corrupt(m) if m.contains("same identity")),
            "two records under the same identifier have to fall as `Corrupt`: {e:?}"
        );
    }

    /// The header layout is a claim that `from_bytes`, `save()` and the tests copy —
    /// so one test has to hold it, not a comment.
    #[test]
    fn the_header_layout_is_as_in_the_documentation() {
        // The positions are **computed** from the field widths in the source; here it
        // is demanded that that computation gives exactly the layout written in the
        // header of the documentation. The last field is `body_len`, which v2 did not
        // have.
        assert_eq!(OFF_VER, 4, "`ver` is the fifth byte");
        assert_eq!(OFF_KDF, 5, "`kdf` is the sixth byte");
        assert_eq!(OFF_M_COST, 6, "`m_cost` is the seventh byte");
        assert_eq!(OFF_SALT, 18, "`salt` starts after three u32");
        assert_eq!(OFF_NONCE, 34, "`salt` is 16 B, so `nonce` starts at 34");
        assert_eq!(
            OFF_BODY_LEN, 58,
            "`nonce` is 24 B, so `body_len` starts at 58"
        );
        assert_eq!(HEADER_LEN, 62, "the header is 62 B");
    }

    /// The error about a damaged entry that arises **from the file** carries no
    /// value of the secret in any output. It has the entry identifier (data, the
    /// same that `emt secret list` shows) — not the value.
    #[test]
    fn the_error_about_an_entry_from_a_file_does_not_repeat_the_secret_value() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        let mut v = Vault::create(path.clone(), MASTER).unwrap();
        let damaged = SecretKey::ssh("h", 22, "root");
        let healthy = SecretKey::ssh("h2", 22, "root");
        v.set(&damaged, &Secret::new(SECRET)).unwrap();
        v.set(&healthy, &Secret::new(SECRET)).unwrap();
        v.save().unwrap();

        let mut bytes = std::fs::read(&path).unwrap();
        let (start, len) = v3_blocks(&bytes).expect("the file must be in the v3 shape");
        let block = len / 2;
        assert_eq!(
            len,
            2 * block,
            "the cause of the problem: these two blocks must be of equal length"
        );
        // The block is exactly the plaintext plus the tag — no hidden fields in the
        // file.
        assert_eq!(
            block,
            SECRET.len() + TAG_LEN,
            "the cause of the problem: the block contains only the encrypted secret and the \
             tag"
        );
        // The **second** block is damaged: `v1/root@h2:22` sorts before
        // `v1/root@h:22`, so the first block in the file is the healthy one and the
        // damaged one is the second.
        assert!(
            damaged.user > healthy.user,
            "the cause of the problem: the order in the file is the BTreeMap"
        );
        bytes[start + block] ^= 0x01;
        std::fs::write(&path, &bytes).unwrap();

        let w = Vault::open(&path, Some(MASTER)).expect("opening with a damaged block");
        let e = w.get(&damaged).unwrap_err();

        // A positive control: the value IS in the file, so the claim "there is no
        // marker in the error" does not hold on an empty case.
        assert_eq!(
            w.get(&healthy).unwrap().map(|s| s.expose().to_string()),
            Some(SECRET.into()),
            "the cause of the problem: the same value must stand in the healthy entry"
        );
        for (how, output) in [("Display", e.to_string()), ("Debug", format!("{e:?}"))] {
            assert!(
                !output.contains(SECRET),
                "the value of the secret leaked through {how} the error about an entry from \
                 the file:\n{output}"
            );
        }
    }

    // =====================================================================
    // A failed write must not leave the vault without a single readable secret
    // =====================================================================
    //
    // `save()` used to change `self.entries` **before** the write
    // (`rewrite_nonces_and_individual_entries`) and set `self.nonce` only **after**
    // it. A failed write (`ENOSPC`, `EACCES`, antivirus on Windows) therefore left
    // the memory in a state that does not match the disk: the blocks were encrypted
    // under the new body nonce, and the struct field named the old one. `get()`
    // then computed the AAD under the wrong nonce for **every** entry and fell as
    // `CorruptEntry` — for healthy passwords.
    //
    // The comparison is in the direction in which the harm lay: the old
    // `Err(_) => continue` skipped the second entry, `save()` wrote the file and
    // returned `Ok(())`, and the file on disk no longer had a single readable
    // secret — reported as success.

    /// Blocks `write_atomic` **physically**, without root and without a special
    /// file system: a directory on the path of the temporary file cannot be opened
    /// for writing, so the write falls on the disk and the final file stays
    /// untouched.
    ///
    /// It is not a trick: the same mechanism
    /// `save_uses_a_temporary_file_with_the_pid_in_its_name` already proves that the
    /// name of the temporary file is exactly that one, and by exactly that order —
    /// the obstacle is created first, then `save()` is called.
    fn block_the_write(path: &Path) -> PathBuf {
        let tmp = emuterra_fsutil::temp_path(path);
        std::fs::create_dir(&tmp)
            .expect("the cause of the problem: a directory on the path of the temporary file blocks the write");
        tmp
    }

    fn unblock_the_write(tmp: &Path) {
        std::fs::remove_dir(tmp)
            .expect("the cause of the problem: removing the obstacle for the write");
    }

    #[test]
    fn a_failed_write_leaves_the_entries_readable_and_the_writer_does_not_return_an_empty_file() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        seed(&d).save().unwrap();
        let on_disk = std::fs::read(&path).unwrap();

        let mut v = Vault::open(&path, Some(MASTER)).unwrap();
        let h = SecretKey::ssh("h", 22, "root");
        let h2 = SecretKey::ssh("h2", 22, "root");
        let obstacle = block_the_write(&path);

        assert!(
            v.save().is_err(),
            "the cause of the problem: the write must fail, the directory is on the path of \
             the temporary file"
        );
        assert_eq!(
            std::fs::read(&path).unwrap(),
            on_disk,
            "the cause of the problem: the atomic write has to leave the previous file \
             untouched, otherwise the claim about the memory says nothing"
        );

        // **The claim:** a failed write must not change the state in
        // memory: after it `get()` has to read both passwords, as if `save()` had
        // never been called.
        for (k, secret) in [(&h, "password-1"), (&h2, "password-2")] {
            assert_eq!(
                v.get(k).unwrap().map(|s| s.expose().to_string()),
                Some(secret.into()),
                "a failed write must not leave `{}` unreadable — `save()` had already \
                 reshaped `self.entries` under the new nonce before the write, while \
                 `self.nonce` stayed the old one",
                k.user
            );
        }

        // The cure the message proposes ("repeat the write") has to give a
        // **readable** file. Before the fix this step was precisely where the
        // irreversible loss happened: the second `save()` skipped both secrets that
        // cannot be decrypted under the wrong AAD, wrote the file and returned
        // `Ok(())`.
        unblock_the_write(&obstacle);
        v.save()
            .expect("the repeated write after removing the obstacle");

        let w = Vault::open(&path, Some(MASTER))
            .expect("the cause of the problem: the file after the write must open");
        for (k, secret) in [(&h, "password-1"), (&h2, "password-2")] {
            assert_eq!(
                w.get(k).unwrap().map(|s| s.expose().to_string()),
                Some(secret.into()),
                "the repeated write must not return `Ok(())` with a file from which nothing \
                 can be read — that was the second step of the loss: a skipped entry is \
                 written without an error"
            );
        }
    }

    /// An entry that cannot be decrypted **aborts** the write and is named.
    ///
    /// The old `continue` carried the damaged block along and returned success —
    /// and that same `continue` was also the point at which the mismatch turned
    /// into a file without a single error. Writing over a damaged state is
    /// therefore no longer "good enough": a write that cannot replace the key of a
    /// block it cannot read has to say so, before the file becomes meaningless.
    #[test]
    fn an_undecryptable_input_aborts_the_write_by_name() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        seed(&d).save().unwrap();
        let before = std::fs::read(&path).unwrap();

        let mut v = Vault::open(&path, Some(MASTER)).unwrap();
        let damaged = SecretKey::ssh("h", 22, "root");
        let healthy = SecretKey::ssh("h2", 22, "root");
        damage_entry(&mut v, &damaged);

        let e = v.save().unwrap_err();
        assert!(
            matches!(&e, VaultError::CorruptEntry { user, .. } if user == &damaged.user),
            "a write that cannot read its own block has to name THAT entry and not return \
             success: {e:?}"
        );
        assert_eq!(
            std::fs::read(&path).unwrap(),
            before,
            "a refused write must not touch the file: a failure before the write is the only \
             way for the damage to stay as it is"
        );
        assert!(
            matches!(v.get(&damaged), Err(VaultError::CorruptEntry { .. })),
            "the cause of the problem: the damage must stay reported even after the refused \
             write"
        );
        assert_eq!(
            v.get(&healthy).unwrap().map(|s| s.expose().to_string()),
            Some("password-2".into()),
            "the cause of the problem: a healthy entry has to stay readable, so the claim \
             about the damaged one does not hold on an empty vault"
        );
    }

    // =====================================================================
    // The vault is a shared file for two processes (GUI + CLI)
    // =====================================================================
    //
    // Two handles = two processes: the same file, the same atomic semantics.
    // Without an exclusive lock both read the same initial image and both overwrite
    // it with their own, so the second write silently disappears — without an
    // error, without a warning, without a trace.

    #[test]
    fn a_second_handle_does_not_overwrite_a_foreign_write_even_silently() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        let mut first = Vault::create(path.clone(), MASTER).unwrap();
        first
            .set(&SecretKey::ssh("h", 22, "root"), &Secret::new("password-1"))
            .unwrap();
        first.save().unwrap();

        // Two handles opened at the same moment: both hold the **same** image of the
        // disk.
        let mut a = Vault::open(&path, Some(MASTER)).unwrap();
        let mut b = Vault::open(&path, Some(MASTER)).unwrap();
        let h2 = SecretKey::ssh("h2", 22, "root");
        let h3 = SecretKey::ssh("h3", 22, "root");
        a.set(&h2, &Secret::new("password-2")).unwrap();
        b.set(&h3, &Secret::new("password-3")).unwrap();

        a.save()
            .expect("the cause of the problem: the first writer has to pass");

        let second = b.save();
        assert!(
            second.is_err(),
            "the second writer holds an **older** image of the disk (opened before the first \
             write) and overwriting would silently erase `{}`: `save()` has to notice that \
             and refuse the write, and not return `Ok(())` with a file in which that entry \
             no longer exists",
            h2.user
        );
        let msg = second.unwrap_err().to_string();
        assert!(
            msg.contains(&path.display().to_string()),
            "the message must name the path in question: {msg}"
        );

        let w = Vault::open(&path, Some(MASTER))
            .expect("the cause of the problem: the file must stay readable");
        assert_eq!(
            w.get(&h2).unwrap().map(|s| s.expose().to_string()),
            Some("password-2".into()),
            "the write of the first writer must stay on disk — it is not to blame for anything"
        );
        assert!(
            w.get(&h3).unwrap().is_none(),
            "the refused write must not leave half a change on disk"
        );
    }

    /// Two writes of the same `Vault` go **one after another**, not at the same
    /// time, and the second must not collide with the first: it is the same
    /// discipline as in the previous test, only without a second process (e.g. `set`
    /// twice in one call).
    #[test]
    fn consecutive_writes_of_the_same_vault_do_not_fail_one_after_another() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        let mut v = seed(&d);
        v.save().unwrap();
        v.set(
            &SecretKey::ssh("h3", 22, "root"),
            &Secret::new("password-3"),
        )
        .unwrap();
        v.save()
            .expect("the cause of the problem: the second write of the same object has to pass");

        let w = Vault::open(&path, Some(MASTER)).unwrap();
        assert_eq!(w.len(), 3);
    }

    // =====================================================================
    // `create()` must not step over an existing vault
    // =====================================================================

    #[test]
    fn create_over_an_existing_path_refused_the_vault() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        seed(&d).save().unwrap();

        let e = Vault::create(path.clone(), MASTER).unwrap_err();
        let msg = e.to_string();
        assert!(
            msg.contains(&path.display().to_string()),
            "the message must name the path in question: {msg}"
        );
        assert!(
            msg.to_lowercase().contains("already"),
            "the message must say that the vault is already there, otherwise the user does \
             not know what they found: {msg}"
        );

        let w = Vault::open(&path, Some(MASTER))
            .expect("the cause of the problem: the file must stay readable");
        assert_eq!(
            w.len(),
            2,
            "`create()` must not destroy an existing vault — the next `save()` from that handle \
             would overwrite it with an empty one, and that without a single error"
        );
        assert_eq!(
            w.get(&SecretKey::ssh("h", 22, "root"))
                .unwrap()
                .map(|s| s.expose().to_string()),
            Some("password-1".into())
        );
    }

    // =====================================================================
    // Messages
    // =====================================================================

    /// `Unauthenticated` **must not** offer a backup copy: this crate never makes
    /// a `vault.dat.N`, so that is a cure which does not exist — and it appears
    /// exactly where the price is highest, after an unexpected loss of passwords.
    #[test]
    fn the_message_about_a_failed_authentication_does_not_offer_a_backup_that_does_not_exist() {
        let d = tempfile::tempdir().unwrap();
        seed(&d).save().unwrap();

        // A positive control before the claim: there is **no** other copy of this file
        // in the directory, so "do not offer a backup" has a basis and is not mere
        // strictness.
        let backups: Vec<String> = std::fs::read_dir(d.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n != "vault.dat" && !n.ends_with(".lock"))
            .collect();
        assert!(
            backups.is_empty(),
            "the cause of the problem: the claim that there is no backup holds only while the \
             directory holds just `vault.dat`; found: {backups:?}"
        );

        let msg = Vault::open(&d.path().join("vault.dat"), Some("wrong"))
            .unwrap_err()
            .to_string();
        assert!(
            !msg.to_lowercase().contains("from a backup"),
            "the message offers a cure which does not exist — this crate makes no backup copy \
             of `vault.dat`, so telling the user to restore the file from a backup sends them \
             hunting for a file that is not there: {msg}"
        );
        assert!(
            msg.to_lowercase().contains("no backup copy"),
            "the message must say WHY there is nothing to restore — without that sentence the \
             claim that the error is fixable sounds as if there were another copy somewhere: \
             {msg}"
        );
        // But it has to say what is actually true: not one entry can be read.
        assert!(
            msg.to_lowercase().contains("no entry"),
            "the message must say that **not one** entry can be read, because that state is \
             different from `CorruptEntry` (one entry) — without it the user looks for a \
             repair of a single password that is not the problem: {msg}"
        );
    }

    /// `CorruptEntry` describes **one** entry. The claim "every other entry is
    /// still readable" does not hold in the executed state: two damaged blocks give
    /// two such errors, so the second is false exactly when the message is read.
    #[test]
    fn the_message_about_an_unreadable_entry_does_not_claim_the_others_work() {
        let d = tempfile::tempdir().unwrap();
        let mut v = seed(&d);
        // Two damaged blocks: the second error is the one in which the claim "the
        // others are readable" falls.
        damage_entry(&mut v, &SecretKey::ssh("h", 22, "root"));
        damage_entry(&mut v, &SecretKey::ssh("h2", 22, "root"));

        let e = v.get(&SecretKey::ssh("h2", 22, "root")).unwrap_err();
        let msg = e.to_string();

        assert!(
            !msg.contains("every other entry"),
            "the message claims the other entries are readable — in this state they are not, \
             so the claim sends the user to check one password instead of knowing that there \
             are more: {msg}"
        );
        assert!(
            msg.contains("entry list") || msg.contains("list of entries"),
            "the message must say what **was** verified — the list of entries — instead of \
             what was not: {msg}"
        );
        assert_ne!(
            msg,
            VaultError::Unauthenticated.to_string(),
            "the error of one entry and the error of the whole file are two different messages: \
             {msg}"
        );
        assert!(
            msg.to_lowercase().contains("again"),
            "the message must say what the user can do as well: {msg}"
        );
    }

    /// `Corrupt` had no procedure until now: "the file is damaged" without a single
    /// action. The cure has to exist in this code — `create()` refuses an existing
    /// path, so "move the file aside and create a new one" is doable.
    #[test]
    fn the_message_about_a_damaged_file_says_what_to_do() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        seed(&d).save().unwrap();

        let mut bytes = std::fs::read(&path).unwrap();
        bytes.extend_from_slice(&[0u8; 5]);
        std::fs::write(&path, &bytes).unwrap();

        let msg = Vault::open(&path, Some(MASTER)).unwrap_err().to_string();
        assert!(
            msg.contains("5 bytes after the last entry"),
            "the cause of the problem: the message has to keep **what** was found and not only \
             the cure: {msg}"
        );
        assert!(
            msg.contains("move it aside"),
            "the message must say what the user can do, and this file cannot be repaired in \
             place: {msg}"
        );
    }

    /// `m_cost = 0` in the header is a **damaged file** and not an I/O fault: no I/O
    /// has happened, the header merely claims that the KDF is impossible. The `Io`
    /// message ("vault I/O error") sends the user to check the disk, the umask and
    /// the antivirus.
    #[test]
    fn impossible_kdf_parameters_are_a_damaged_file_and_not_an_io_error() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("vault.dat");
        seed(&d).save().unwrap();

        let mut bytes = std::fs::read(&path).unwrap();
        bytes[OFF_M_COST..OFF_T_COST].copy_from_slice(&0u32.to_le_bytes());
        std::fs::write(&path, &bytes).unwrap();

        let e = Vault::open(&path, Some(MASTER)).unwrap_err();
        assert!(
            matches!(e, VaultError::Corrupt(_)),
            "the KDF parameters in the header are part of the file's structure: impossible \
             parameters mean the file is damaged and not that something broke while writing: \
             {e:?}"
        );
    }

    /// Absurd KDF parameters in the (unauthenticated) header are a damaged
    /// file, reported before any key derivation is attempted.
    #[test]
    fn absurd_kdf_parameters_are_corrupt_before_deriving() {
        for (m, t, p) in [
            (u32::MAX, 3, 1),
            (65_536, u32::MAX, 1),
            (65_536, 3, 1_000_000_u32),
        ] {
            let d = tempfile::tempdir().unwrap();
            let path = d.path().join("vault.dat");
            seed(&d).save().unwrap();
            let mut bytes = std::fs::read(&path).unwrap();
            bytes[OFF_M_COST..OFF_T_COST].copy_from_slice(&m.to_le_bytes());
            bytes[OFF_T_COST..OFF_P_COST].copy_from_slice(&t.to_le_bytes());
            bytes[OFF_P_COST..OFF_SALT].copy_from_slice(&p.to_le_bytes());
            std::fs::write(&path, &bytes).unwrap();
            let e = Vault::open(&path, Some(MASTER)).unwrap_err();
            assert!(matches!(e, VaultError::Corrupt(_)), "{m}/{t}/{p}: {e:?}");
        }
    }

    // =====================================================================
    // Two claims from a comment that were decorative (mutations M4 and M6)
    // =====================================================================

    /// The lengths before the names in the AAD of a block: without them the pair
    /// (`ab`, `c`) and the pair (`a`, `bc`) give the **same** bytes, so two
    /// different passwords would be reported as the same. The claim was only in a
    /// comment (`entry_aad`).
    #[test]
    fn lengths_before_the_names_make_the_aad_unambiguous() {
        let n = [7u8; NONCE_LEN];
        assert_ne!(
            entry_aad(&n, "ab", "c"),
            entry_aad(&n, "a", "bc"),
            "the AAD of a block has to tell these two pairs apart, otherwise the same bytes \
             describe two different passwords"
        );
    }

    /// The AAD of the manifest carries the nonce of the revision. The claim from
    /// the comment ("without that connection the same manifest would pass under a
    /// foreign header") is in that form **false** — the header's nonce is the AEAD
    /// nonce of the manifest, so a change of the header falls even without it in
    /// the AAD. What the claim *can* say is that the AAD carries the nonce, and a
    /// test now holds that.
    #[test]
    fn the_manifest_aad_carries_the_nonce_of_this_revision() {
        let a = [1u8; NONCE_LEN];
        let b = [2u8; NONCE_LEN];
        assert!(
            manifest_aad(&a).ends_with(&a),
            "the AAD of the manifest has to carry the nonce of the revision it belongs to"
        );
        assert_ne!(
            manifest_aad(&a),
            manifest_aad(&b),
            "two revisions give two different AADs"
        );
    }
}
