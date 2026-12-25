//! The **sealed startup macro**.
//!
//! ## What is sealed
//!
//! A **macro** — the steps of a recording (`emuterra_session::macros::Macro`)
//! — sealed under the **installation key**, so that a bookmark may carry it
//! and the file the bookmark lives in may be read, copied and synced without
//! the macro being readable in it.
//!
//! ## The scheme
//!
//! **XChaCha20-Poly1305** with a **random 24-byte nonce** and the
//! installation key, and the blob is
//! `base64(version ‖ nonce ‖ ciphertext ‖ tag)`.
//!
//! * **No KDF.** The key is **not** a passphrase: it is 32 random bytes made
//!   once and kept in the credential store. There is nothing to stretch, and a
//!   stretch would only make the window's start-up slower.
//! * **The tag is checked.** A blob that was changed by one byte does not
//!   open, and the failure says so — a sealed macro that opened with a
//!   tampered body would type the wrong thing into a shell.
//! * **The version is in the clear** and is **authenticated** as the AEAD's
//!   additional data, so a blob of another version is refused with its
//!   number rather than guessed at.
//!
//! ## The key
//!
//! 32 random bytes in the **credential store**, under the service
//! `emuterra.macro-seal` and the user `v1/macro-seal`. The key is **created on
//! first use** — that is, when a macro is first sealed — and it is **read**
//! (and never created) when a blob is opened: a program that opened a blob
//! would create the key it needs to open it, and a seal that could be opened
//! on a machine that never sealed anything would be no seal at all.
//!
//! ## The limits
//!
//! * **A sealed macro does not travel.** The key belongs to the installation,
//!   so a blob copied to another machine cannot be opened there. The native
//!   export is the way to move a session's material.
//! * **A store that cannot be read means the macro does not run.** A locked
//!   vault is not a fault to work around: the caller is told the reason and
//!   the startup macro is skipped ([`SealError::Locked`]).
//!
//! ## Why this lives in `emuterra-core`
//!
//! Because the AEAD is **already** in this crate's closure (`chacha20poly1305`
//! is here for the native export's envelope) and because the window and the
//! command line must not be able to disagree about what a sealed blob is.

use std::fmt;

use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use emuterra_secrets::{Secret, SecretKey, SecretStore};
use emuterra_session::macros::{macro_text, parse_macro, Macro, MacroError};

/// The version of the **seal's own format**.
///
/// A protocol constant of the blob and not a setting: the blob is written by
/// one build and read by another, so the number of its shape is part of the
/// shape. A blob of another number is **refused with its number** — the same
/// rule `layout.toml` and the macro file follow.
pub const SEAL_VERSION: u8 = 1;

/// The **namespace** of the installation key in the credential store.
///
/// Its own namespace and not `emuterra.ssh`: the key is **not** a password of
/// any host, and a reader that looked for it under the SSH namespace would
/// offer it to a server.
pub const SEAL_SERVICE: &str = "emuterra.macro-seal";

/// The **name** of the installation key inside the namespace.
///
/// The `v1/` prefix is a **format boundary**, the same one the SSH password's
/// key carries: a reader knows which format it reads before it reaches into
/// the store.
pub const SEAL_KEY_USER: &str = "v1/macro-seal";

/// The length of the installation key — 32 bytes, and not a number to be
/// chosen at run time.
pub const KEY_LEN: usize = 32;

/// The length of the nonce — 24 bytes, XChaCha20's own.
///
/// A **constant of the cipher**, not a setting: the nonce's length is what
/// makes the scheme XChaCha20 rather than ChaCha20, and a shorter nonce
/// would be a different scheme with the same name.
const NONCE_LEN: usize = 24;

/// The additional data the tag is computed over.
///
/// The **version** of the seal is part of it, so a blob whose version byte
/// was changed does not authenticate even if the rest of it is untouched.
const AAD: &[u8] = b"emuterra/macro-seal/v1";

/// The bytes of the **base64** the blob is written in.
///
/// The **standard** alphabet with the standard padding: the blob travels
/// through a TOML file, and a URL-safe alphabet would only be a second thing
/// to know about.
fn b64() -> base64::engine::general_purpose::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

// ---------------------------------------------------------------------------
// The errors
// ---------------------------------------------------------------------------

/// What went wrong with a sealed macro.
#[derive(Debug)]
pub enum SealError {
    /// The **credential store could not be read** — the vault is locked, or
    /// the OS store is not there.
    ///
    /// The startup macro **does not run**, and the caller says why: a macro
    /// that ran with a key it could not read would be a macro that ran with
    /// no key at all.
    Locked {
        /// What the store said.
        reason: String,
    },
    /// The store holds **no installation key** yet.
    ///
    /// The key is created when a macro is **sealed**, so this is what a
    /// program that opens a blob it never sealed sees — a blob from another
    /// installation, or a store that was emptied.
    NoKey,
    /// The store could not be **written** — the key could not be created.
    CannotWrite {
        /// What the store said.
        reason: String,
    },
    /// The blob is **not a sealed macro** — it is not base64, it is too
    /// short, or it carries a version this build does not know.
    NotSealed {
        /// Why the blob was refused.
        reason: String,
    },
    /// The blob **does not authenticate** — it was changed, or the key is not
    /// the one it was sealed with.
    Tampered,
    /// The macro **inside** the blob does not parse.
    ///
    /// The blob authenticated and the macro in it does not parse: the seal
    /// worked and the content is not a macro this build knows.
    Macro(MacroError),
}

impl fmt::Display for SealError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SealError::Locked { reason } => {
                write!(f, "the credential store could not be read: {reason}")
            }
            SealError::NoKey => write!(
                f,
                "this installation has no macro seal key yet, so the macro cannot be opened"
            ),
            SealError::CannotWrite { reason } => {
                write!(f, "the macro seal key could not be stored: {reason}")
            }
            SealError::NotSealed { reason } => {
                write!(f, "this is not a sealed macro: {reason}")
            }
            SealError::Tampered => write!(
                f,
                "the sealed macro does not authenticate: it was changed, or it was sealed with another key"
            ),
            SealError::Macro(e) => write!(f, "the sealed macro does not parse: {e}"),
        }
    }
}

impl std::error::Error for SealError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SealError::Macro(e) => Some(e),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// The key
// ---------------------------------------------------------------------------

/// The key of the installation key in the store.
fn key_of() -> SecretKey {
    SecretKey {
        service: SEAL_SERVICE.to_string(),
        user: SEAL_KEY_USER.to_string(),
    }
}

/// The installation key, **read** from the store.
///
/// The key is **never created here**: a program that opened a blob would
/// otherwise make the key it needs, and a seal that any machine could open
/// would be no seal at all.
pub fn installation_key(store: &dyn SecretStore) -> Result<[u8; KEY_LEN], SealError> {
    let secret = match store.get(&key_of()) {
        Ok(Some(secret)) => secret,
        Ok(None) => return Err(SealError::NoKey),
        Err(e) => {
            return Err(SealError::Locked {
                reason: e.to_string(),
            })
        }
    };
    let text = secret.expose();
    let bytes = b64()
        .decode(text.as_bytes())
        .map_err(|_| SealError::NotSealed {
            reason: "the stored seal key is not base64".to_string(),
        })?;
    if bytes.len() != KEY_LEN {
        return Err(SealError::NotSealed {
            reason: format!(
                "the stored seal key is {} bytes, not {KEY_LEN}",
                bytes.len()
            ),
        });
    }
    let mut key = [0u8; KEY_LEN];
    key.copy_from_slice(&bytes);
    Ok(key)
}

/// The installation key, **created if it is not there**.
///
/// This is what sealing calls: the first macro that is sealed creates the
/// key, and every later one uses it.
pub fn ensure_installation_key(store: &dyn SecretStore) -> Result<[u8; KEY_LEN], SealError> {
    match installation_key(store) {
        Ok(key) => return Ok(key),
        Err(SealError::NoKey) => {}
        Err(other) => return Err(other),
    }
    let mut bytes = [0u8; KEY_LEN];
    getrandom::fill(&mut bytes).map_err(|e| SealError::CannotWrite {
        reason: format!("there is no randomness source: {e}"),
    })?;
    let text = b64().encode(bytes);
    store
        .set(&key_of(), &Secret::new(text))
        .map_err(|e| SealError::CannotWrite {
            reason: e.to_string(),
        })?;
    Ok(bytes)
}

// ---------------------------------------------------------------------------
// The payload
// ---------------------------------------------------------------------------

/// The macro as the **bytes** that are sealed.
///
/// The **name** comes first and then the macro's own text — the same text the
/// macro file holds (`emuterra_session::macros::macro_text`), so a sealed
/// macro and a macro file are the same steps in two shapes, and the reader of
/// a blob is the reader of a file.
fn payload(m: &Macro) -> Vec<u8> {
    let name = m.name.as_bytes();
    let text = macro_text(m);
    let mut out = Vec::with_capacity(4 + name.len() + text.len());
    out.extend_from_slice(&(name.len() as u32).to_le_bytes());
    out.extend_from_slice(name);
    out.extend_from_slice(text.as_bytes());
    out
}

/// The macro in the **bytes** that were sealed.
fn unpayload(bytes: &[u8]) -> Result<Macro, SealError> {
    if bytes.len() < 4 {
        return Err(SealError::NotSealed {
            reason: "the sealed macro is too short".to_string(),
        });
    }
    let len = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
    if bytes.len() < 4 + len {
        return Err(SealError::NotSealed {
            reason: "the sealed macro is cut short".to_string(),
        });
    }
    let name = String::from_utf8(bytes[4..4 + len].to_vec()).map_err(|_| SealError::NotSealed {
        reason: "the name of the sealed macro is not text".to_string(),
    })?;
    let text = std::str::from_utf8(&bytes[4 + len..]).map_err(|_| SealError::NotSealed {
        reason: "the sealed macro is not text".to_string(),
    })?;
    parse_macro(text, &name).map_err(SealError::Macro)
}

// ---------------------------------------------------------------------------
// The seal
// ---------------------------------------------------------------------------

/// Seals a macro under the **installation key** — and creates the key if it
/// is not there yet.
///
/// The blob is `base64(version ‖ nonce ‖ ciphertext ‖ tag)`. Two seals of
/// the same macro are **not** the same bytes: the nonce is fresh every time,
/// and a blob that could be compared byte for byte would be a blob whose
/// contents could be guessed from it.
pub fn seal(m: &Macro, store: &dyn SecretStore) -> Result<String, SealError> {
    let key = ensure_installation_key(store)?;
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce).map_err(|e| SealError::CannotWrite {
        reason: format!("there is no randomness source: {e}"),
    })?;
    let cipher = XChaCha20Poly1305::new(&key.into());
    let body = cipher
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: &payload(m),
                aad: AAD,
            },
        )
        .map_err(|_| SealError::NotSealed {
            reason: "the macro could not be sealed".to_string(),
        })?;
    let mut out = Vec::with_capacity(1 + NONCE_LEN + body.len());
    out.push(SEAL_VERSION);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&body);
    Ok(b64().encode(out))
}

/// Opens a sealed macro with the **installation key**.
///
/// * a blob that is **not base64**, is **too short**, or carries a **version
///   this build does not know** is [`SealError::NotSealed`] — with the
///   version's number when there is one;
/// * a blob that does not **authenticate** is [`SealError::Tampered`];
/// * a store that cannot be read is [`SealError::Locked`], and a store with
///   no key is [`SealError::NoKey`].
pub fn open(blob: &str, store: &dyn SecretStore) -> Result<Macro, SealError> {
    let key = installation_key(store)?;
    let bytes = b64()
        .decode(blob.as_bytes())
        .map_err(|_| SealError::NotSealed {
            reason: "the blob is not base64".to_string(),
        })?;
    if bytes.len() < 1 + NONCE_LEN {
        return Err(SealError::NotSealed {
            reason: "the blob is too short".to_string(),
        });
    }
    let version = bytes[0];
    if version != SEAL_VERSION {
        return Err(SealError::NotSealed {
            reason: format!("the blob has version {version}, and this build reads {SEAL_VERSION}"),
        });
    }
    let mut nonce_bytes = [0u8; NONCE_LEN];
    nonce_bytes.copy_from_slice(&bytes[1..1 + NONCE_LEN]);
    let nonce = XNonce::from(nonce_bytes);
    let body = &bytes[1 + NONCE_LEN..];
    let cipher = XChaCha20Poly1305::new(&key.into());
    // **The tag is checked here.** The AEAD refuses a body that was changed,
    // and the refusal is the whole point of the seal: a macro that opened
    // with a tampered body would type the wrong thing into a shell.
    let plain = cipher
        .decrypt(
            &nonce,
            Payload {
                msg: body,
                aad: AAD,
            },
        )
        .map_err(|_| SealError::Tampered)?;
    unpayload(&plain)
}
