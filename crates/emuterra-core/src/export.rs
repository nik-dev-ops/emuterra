//! The export's **cryptography**.
//!
//! Two ciphers live here, and they are here because of **where** they are
//! needed:
//!
//! * the **native** format's envelope — the `.emtexport` file — is sealed with
//!   an **export passphrase** using the **vault's own scheme** (argon2id +
//!   XChaCha20-Poly1305). No new cryptography is introduced: the scheme is
//!   the one `emuterra-secrets`' vault already uses, with its own parameters
//!   written into the file so that a future change of the defaults cannot
//!   lock a file out;
//! * **mRemoteNG's** field cipher — AES-256-GCM with a key from
//!   PBKDF2-HMAC-SHA1 — because mRemoteNG reads a file it wrote itself, and
//!   a file it cannot read is not an export.
//!
//! ## Why the cryptography is not in `emuterra-session`
//!
//! Because `emuterra-session` is the crate the **fast CLI** reads its settings
//! with, and an AEAD and a KDF there would put `aes-gcm`, `pbkdf2`, `argon2`
//! and `chacha20poly1305` into every consumer's closure
//! (`crates/emuterra-cli/tests/budget.rs`). The **model** — the bookmarks, the
//! folder tree, the seven formats' data — lives in `emuterra-session`
//! (`emuterra_session::exporters`), and only the **sealing** is here.
//!
//! ## No new package enters `Cargo.lock`
//!
//! `argon2`, `chacha20poly1305`, `aes-gcm`, `pbkdf2` and `sha1` are **all
//! already in the lock** — through `emuterra-secrets` (the first two) and
//! through `russh`/`ssh-key` (the rest). These lines are **names on existing
//! dependencies**, not new ones: `grep -c '^name = "aes-gcm"$' Cargo.lock` must
//! stay `1`.
//!
//! ## The native envelope
//!
//! ```text
//! magic   4 B  "SEXP"
//! ver     1 B  = 1
//! kdf     1 B  = 1 (argon2id)
//! m_cost u32 LE, t_cost u32 LE, p_cost u32 LE  <- READ FROM THE FILE
//! salt   16 B
//! nonce  24 B  (XChaCha20-Poly1305)
//! ct_len u32 LE
//! body   ct_len B  <- the encrypted payload, signed as a whole
//! ```
//!
//! The **KDF parameters are in the file** and not read from the settings: a
//! change of a default must not make an exported file unreadable. The AAD is a
//! fixed domain string, so the same key and the same nonce under two domains
//! give two incomparable tags.

use std::fmt;

use aes_gcm::aead::Aead;
use aes_gcm::aes::cipher::consts::U16;
use aes_gcm::aes::Aes256;
use aes_gcm::{AesGcm, KeyInit, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::XChaCha20Poly1305;

/// The file's magic.
pub const MAGIC: &[u8; 4] = b"SEXP";
/// The version of the envelope.
pub const VERSION: u8 = 1;
/// The KDF identifier: argon2id.
pub const KDF_ARGON2ID: u8 = 1;

const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const KEY_LEN: usize = 32;

/// The argon2id memory cost, in kibibytes — the vault's own default
/// (`emuterra_secrets::vault::DEFAULT_M_COST`).
pub const DEFAULT_M_COST: u32 = 65_536;
/// The argon2id time cost — the vault's own default.
pub const DEFAULT_T_COST: u32 = 3;
/// The argon2id parallelism — the vault's own default.
pub const DEFAULT_P_COST: u32 = 1;

/// The AAD domain of the sealed body.
const AAD: &[u8] = b"export/v1";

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

/// Why an export could not be sealed or opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportCryptoError {
    /// The file is shorter than the header.
    TooShort,
    /// The file does not start with the magic.
    NotAnExport,
    /// The file's version is not this build's.
    UnsupportedVersion(u8),
    /// The KDF in the file is not one this build knows.
    UnsupportedKdf(u8),
    /// The file did **not** authenticate: a wrong passphrase, or a file that
    /// was changed after it was written.
    ///
    /// One error for the two, because the algorithm cannot tell them apart:
    /// every check here is a keyed secret.
    BadPassphrase,
    /// The passphrase is empty.
    EmptyPassphrase,
    /// The cipher itself refused.
    Crypto(String),
}

impl fmt::Display for ExportCryptoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExportCryptoError::TooShort => f.write_str("the file is shorter than an export header"),
            ExportCryptoError::NotAnExport => f.write_str("the file is not an Emuterra export"),
            ExportCryptoError::UnsupportedVersion(v) => write!(
                f,
                "the file is version {v}, and this build reads version {VERSION}"
            ),
            ExportCryptoError::UnsupportedKdf(k) => {
                write!(
                    f,
                    "the file's key derivation ({k}) is not one this build knows"
                )
            }
            ExportCryptoError::BadPassphrase => {
                f.write_str("the passphrase is wrong, or the file was changed after it was written")
            }
            ExportCryptoError::EmptyPassphrase => {
                f.write_str("the export passphrase may not be empty")
            }
            ExportCryptoError::Crypto(m) => write!(f, "the cipher refused: {m}"),
        }
    }
}

impl std::error::Error for ExportCryptoError {}

/// Seals a payload with an export passphrase.
///
/// The file is the envelope described in this module's header. The same
/// payload under the same passphrase gives **different** bytes every time —
/// the salt and the nonce are fresh — which is the point: a file that can be
/// compared byte for byte is a file whose contents can be guessed from it.
pub fn seal(payload: &[u8], passphrase: &str) -> Result<Vec<u8>, ExportCryptoError> {
    if passphrase.is_empty() {
        return Err(ExportCryptoError::EmptyPassphrase);
    }
    let mut salt = [0u8; SALT_LEN];
    let mut nonce = [0u8; NONCE_LEN];
    fill_random(&mut salt)?;
    fill_random(&mut nonce)?;

    let key = derive(
        passphrase,
        &salt,
        DEFAULT_M_COST,
        DEFAULT_T_COST,
        DEFAULT_P_COST,
    )?;
    let cipher = XChaCha20Poly1305::new(&key.into());
    let body = cipher
        .encrypt(
            (&nonce).into(),
            aes_gcm::aead::Payload {
                msg: payload,
                aad: AAD,
            },
        )
        .map_err(|e| ExportCryptoError::Crypto(e.to_string()))?;

    let mut out = Vec::with_capacity(HEADER_LEN + body.len());
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.push(KDF_ARGON2ID);
    out.extend_from_slice(&DEFAULT_M_COST.to_le_bytes());
    out.extend_from_slice(&DEFAULT_T_COST.to_le_bytes());
    out.extend_from_slice(&DEFAULT_P_COST.to_le_bytes());
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

/// Opens a sealed payload.
///
/// The passphrase is checked by the tag, not by a comparison of keys: a file
/// that was changed by one byte does not open, and a wrong passphrase does not
/// open.
pub fn open(bytes: &[u8], passphrase: &str) -> Result<Vec<u8>, ExportCryptoError> {
    if bytes.len() < HEADER_LEN {
        return Err(ExportCryptoError::TooShort);
    }
    if &bytes[OFF_MAGIC..OFF_VER] != MAGIC {
        return Err(ExportCryptoError::NotAnExport);
    }
    let version = bytes[OFF_VER];
    if version != VERSION {
        return Err(ExportCryptoError::UnsupportedVersion(version));
    }
    let kdf = bytes[OFF_KDF];
    if kdf != KDF_ARGON2ID {
        return Err(ExportCryptoError::UnsupportedKdf(kdf));
    }
    let m_cost = u32::from_le_bytes(bytes[OFF_M_COST..OFF_T_COST].try_into().unwrap());
    let t_cost = u32::from_le_bytes(bytes[OFF_T_COST..OFF_P_COST].try_into().unwrap());
    let p_cost = u32::from_le_bytes(bytes[OFF_P_COST..OFF_SALT].try_into().unwrap());
    let salt = &bytes[OFF_SALT..OFF_NONCE];
    let nonce = &bytes[OFF_NONCE..OFF_BODY_LEN];
    let mut nonce_bytes = [0u8; NONCE_LEN];
    nonce_bytes.copy_from_slice(nonce);
    let body_len = u32::from_le_bytes(bytes[OFF_BODY_LEN..HEADER_LEN].try_into().unwrap()) as usize;
    if bytes.len() < HEADER_LEN + body_len {
        return Err(ExportCryptoError::TooShort);
    }
    let body = &bytes[HEADER_LEN..HEADER_LEN + body_len];

    // The header is read before anything is authenticated: cap the costs first.
    emuterra_secrets::check_kdf_cost_caps(m_cost, t_cost, p_cost)
        .map_err(ExportCryptoError::Crypto)?;
    let key = derive(passphrase, salt, m_cost, t_cost, p_cost)?;
    let cipher = XChaCha20Poly1305::new(&key.into());
    cipher
        .decrypt(
            (&nonce_bytes).into(),
            aes_gcm::aead::Payload {
                msg: body,
                aad: AAD,
            },
        )
        .map_err(|_| ExportCryptoError::BadPassphrase)
}

/// The argon2id key of a passphrase.
fn derive(
    passphrase: &str,
    salt: &[u8],
    m_cost: u32,
    t_cost: u32,
    p_cost: u32,
) -> Result<[u8; KEY_LEN], ExportCryptoError> {
    let params = Params::new(m_cost, t_cost, p_cost, Some(KEY_LEN))
        .map_err(|e| ExportCryptoError::Crypto(e.to_string()))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = [0u8; KEY_LEN];
    argon
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|e| ExportCryptoError::Crypto(e.to_string()))?;
    Ok(key)
}

/// Fills a buffer with random bytes.
fn fill_random(buf: &mut [u8]) -> Result<(), ExportCryptoError> {
    getrandom::fill(buf).map_err(|e| ExportCryptoError::Crypto(e.to_string()))
}

// ---------------------------------------------------------------------------
// mRemoteNG's cipher
// ---------------------------------------------------------------------------

/// mRemoteNG's default master password.
///
/// It is **not** a secret and it is **not** protection: it is in
/// mRemoteNG's source, so a file encrypted with it is obfuscated, not
/// protected. The export says so in its summary.
pub const MRNG_DEFAULT_MASTER: &str = "mR3m";

/// The salt's length.
pub const MRNG_SALT_LEN: usize = 16;
/// The nonce's length — **16** bytes, which is mRemoteNG's own choice and not
/// AES-GCM's usual 12 (the `aes-gcm` crate is told about it explicitly).
pub const MRNG_NONCE_LEN: usize = 16;
/// The tag's length.
pub const MRNG_TAG_LEN: usize = 16;

/// The cipher mRemoteNG encrypts a field with.
///
/// ## The parameters, and where they come from
///
/// mRemoteNG 1.75 and newer:
///
/// * the key is **PBKDF2-HMAC-SHA1** over the file's password, with the
///   iteration count the file itself declares (`KdfIterations="1000"` by
///   default) and a 32-byte key;
/// * the cipher is **AES-256-GCM** with a **16-byte** salt, a **16-byte**
///   nonce and a **16-byte** tag;
/// * the **salt is the associated data** — mRemoteNG's own decryptor does
///   `cipher.update(salt)` before it decrypts;
/// * the field is `base64(salt ‖ nonce ‖ ciphertext ‖ tag)`.
///
/// The layout is the one mRemoteNG's `AeadCryptographyProvider` writes, and it
/// is reproduced here so that a file this program writes is a file mRemoteNG
/// can read. **Unverified against the program itself**: the file has not been
/// opened in mRemoteNG, and the parameters above are taken from its published
/// description of the format (see `docs/guide/exporting-sessions.md`).
pub struct MremotengCipher {
    password: String,
    iterations: u32,
}

impl fmt::Debug for MremotengCipher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MremotengCipher")
            .field("password", &"«redacted»")
            .field("iterations", &self.iterations)
            .finish()
    }
}

impl MremotengCipher {
    /// A cipher over a password, with the iteration count the file declares.
    pub fn new(password: impl Into<String>, iterations: u32) -> Self {
        Self {
            password: password.into(),
            iterations: iterations.max(1),
        }
    }

    /// A cipher over mRemoteNG's **default** master password.
    ///
    /// This is **obfuscation**: the password is in mRemoteNG's source.
    pub fn with_default_master(iterations: u32) -> Self {
        Self::new(MRNG_DEFAULT_MASTER, iterations)
    }

    /// The iteration count.
    pub fn iterations(&self) -> u32 {
        self.iterations
    }

    /// Encrypts one field.
    pub fn encrypt(&self, plaintext: &str) -> Result<String, MremotengError> {
        let mut salt = [0u8; MRNG_SALT_LEN];
        let mut nonce = [0u8; MRNG_NONCE_LEN];
        fill_random(&mut salt).map_err(|e| MremotengError::Other(e.to_string()))?;
        fill_random(&mut nonce).map_err(|e| MremotengError::Other(e.to_string()))?;
        let key = self.derive_key(&salt);
        let cipher = AesGcm::<Aes256, U16>::new(&key.into());
        let nonce = Nonce::<U16>::try_from(&nonce[..]).map_err(|_| MremotengError::BadNonce)?;
        let sealed = cipher
            .encrypt(
                &nonce,
                aes_gcm::aead::Payload {
                    msg: plaintext.as_bytes(),
                    aad: &salt,
                },
            )
            .map_err(|e| MremotengError::Other(e.to_string()))?;
        let mut out = Vec::with_capacity(salt.len() + nonce.len() + sealed.len());
        out.extend_from_slice(&salt);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&sealed);
        Ok(base64_encode(&out))
    }

    /// Decrypts one field — the inverse of [`MremotengCipher::encrypt`].
    pub fn decrypt(&self, encoded: &str) -> Result<String, MremotengError> {
        let raw = base64_decode(encoded).map_err(MremotengError::NotBase64)?;
        if raw.len() < MRNG_SALT_LEN + MRNG_NONCE_LEN + MRNG_TAG_LEN {
            return Err(MremotengError::TooShort);
        }
        let (salt, rest) = raw.split_at(MRNG_SALT_LEN);
        let (nonce, sealed) = rest.split_at(MRNG_NONCE_LEN);
        let key = self.derive_key(salt);
        let cipher = AesGcm::<Aes256, U16>::new(&key.into());
        let nonce = Nonce::<U16>::try_from(nonce).map_err(|_| MremotengError::BadNonce)?;
        let plain = cipher
            .decrypt(
                &nonce,
                aes_gcm::aead::Payload {
                    msg: sealed,
                    aad: salt,
                },
            )
            .map_err(|_| MremotengError::Rejected)?;
        String::from_utf8(plain).map_err(|_| MremotengError::NotText)
    }

    /// The PBKDF2 key of the password over the salt.
    fn derive_key(&self, salt: &[u8]) -> [u8; KEY_LEN] {
        let mut key = [0u8; KEY_LEN];
        pbkdf2::pbkdf2_hmac::<sha1::Sha1>(
            self.password.as_bytes(),
            salt,
            self.iterations,
            &mut key,
        );
        key
    }
}

/// Why an mRemoteNG field could not be encrypted or decrypted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MremotengError {
    /// The field is not base64; holds the full sentence.
    NotBase64(String),
    /// The field is shorter than salt, nonce and tag.
    TooShort,
    /// The nonce is not 16 bytes long.
    BadNonce,
    /// The password is wrong, or the field was changed.
    Rejected,
    /// The decrypted field is not UTF-8 text.
    NotText,
    /// The random source or the cipher refused; holds its message.
    Other(String),
}

impl fmt::Display for MremotengError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotBase64(m) | Self::Other(m) => f.write_str(m),
            Self::TooShort => f.write_str("the encrypted field is too short"),
            Self::BadNonce => f.write_str("the nonce is not 16 bytes long"),
            Self::Rejected => f.write_str("the password is wrong, or the field was changed"),
            Self::NotText => f.write_str("the field is not text"),
        }
    }
}

impl std::error::Error for MremotengError {}

impl From<MremotengError> for String {
    fn from(error: MremotengError) -> Self {
        error.to_string()
    }
}

/// base64, standard alphabet, with padding.
fn base64_encode(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// base64, standard alphabet; the whitespace mRemoteNG's own files may carry
/// is ignored.
fn base64_decode(text: &str) -> Result<Vec<u8>, String> {
    use base64::Engine;
    let cleaned: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD
        .decode(cleaned)
        .map_err(|e| format!("the field is not base64: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sealed_payload_opens_with_its_passphrase() {
        let sealed = seal(b"the sessions", "correct horse").unwrap();
        assert_eq!(open(&sealed, "correct horse").unwrap(), b"the sessions");
    }

    #[test]
    fn a_wrong_passphrase_does_not_open_the_file() {
        let sealed = seal(b"the sessions", "correct horse").unwrap();
        assert_eq!(
            open(&sealed, "wrong horse"),
            Err(ExportCryptoError::BadPassphrase)
        );
    }

    #[test]
    fn a_changed_byte_does_not_open_the_file() {
        let mut sealed = seal(b"the sessions", "correct horse").unwrap();
        let last = sealed.len() - 1;
        sealed[last] ^= 0x01;
        assert_eq!(
            open(&sealed, "correct horse"),
            Err(ExportCryptoError::BadPassphrase)
        );
    }

    #[test]
    fn two_seals_of_the_same_payload_are_not_the_same_bytes() {
        let a = seal(b"the sessions", "correct horse").unwrap();
        let b = seal(b"the sessions", "correct horse").unwrap();
        assert_ne!(a, b, "the salt and the nonce have to be fresh every time");
    }

    #[test]
    fn a_file_that_is_not_an_export_is_refused_by_name() {
        assert_eq!(
            open(b"not an export at all, really not", "correct horse"),
            Err(ExportCryptoError::TooShort)
        );
        let mut sealed = seal(b"x", "p").unwrap();
        sealed[0] = b'X';
        assert_eq!(open(&sealed, "p"), Err(ExportCryptoError::NotAnExport));
    }

    #[test]
    fn an_absurd_kdf_cost_in_the_header_is_refused_before_the_derivation() {
        let mut sealed = seal(b"x", "p").unwrap();
        sealed[OFF_M_COST..OFF_T_COST].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            open(&sealed, "p"),
            Err(ExportCryptoError::Crypto(m)) if m.contains("exceed")
        ));
        let mut sealed = seal(b"x", "p").unwrap();
        sealed[OFF_T_COST..OFF_P_COST].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(open(&sealed, "p").is_err());
    }

    #[test]
    fn an_empty_passphrase_is_refused() {
        assert_eq!(seal(b"x", ""), Err(ExportCryptoError::EmptyPassphrase));
    }

    #[test]
    fn the_mremoteng_field_round_trips() {
        let cipher = MremotengCipher::new("mR3m", 1000);
        let sealed = cipher.encrypt("MARKER-SECRET-123").unwrap();
        assert!(!sealed.contains("MARKER-SECRET-123"));
        assert_eq!(cipher.decrypt(&sealed).unwrap(), "MARKER-SECRET-123");
    }

    #[test]
    fn the_mremoteng_layout_is_salt_nonce_ciphertext_tag() {
        let cipher = MremotengCipher::with_default_master(1000);
        let sealed = cipher.encrypt("x").unwrap();
        let raw = base64_decode(&sealed).unwrap();
        assert!(raw.len() > MRNG_SALT_LEN + MRNG_NONCE_LEN + MRNG_TAG_LEN);
        // The salt is the associated data, so a changed salt does not decrypt.
        let mut broken = raw.clone();
        broken[0] ^= 0xff;
        assert!(cipher.decrypt(&base64_encode(&broken)).is_err());
    }
}
