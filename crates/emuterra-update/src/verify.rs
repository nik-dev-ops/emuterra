//! The **verification** — the manifest's signature and the artefact's bytes.
//!
//! Two refusals and one decision, and the refusals are **named** because a
//! front end cannot tell two of them apart by reading English:
//!
//! - a manifest whose signature does not verify against the compiled-in key
//!   is **not** a manifest (the bytes could be anybody's);
//! - an artefact whose size or hash differs from what the manifest says is
//!   **not** the artefact (the download is damaged or is somebody else's).
//!
//! The crate is **sans-IO** by rule: it opens no socket, starts no thread and
//! reads no clock. The HTTP fetch is separate (`src/fetch.rs`), and every rule here is a test that needs no network to run.
//!
//! ## The hash is compared in **constant time**
//!
//! The two digests are compared as **bytes**, and the comparison walks every
//! one of them: a comparison that returns at the first differing byte tells
//! an attacker how much of a digest it has guessed. The reason is written
//! out beside the function — it is hygiene rather than a hole, because the
//! expected hash is public data and the actual one is computed from the
//! download's own bytes.

use crate::manifest::{Artefact, Manifest, ManifestError};
use minisign_verify::Signature;
use sha2::{Digest, Sha256};
use std::fmt;

/// The public key a manifest is verified against.
///
/// It is **minisign's** type and not one of this crate's: the crate does not
/// wrap a signature format, it uses one. The key the product is verified
/// against is the **compiled-in** constant in [`crate::key`].
pub use minisign_verify::PublicKey;

/// Everything the updater can refuse, named.
///
/// A front end shows these to a person and a script branches on them, so the
/// **kind** of the refusal is the contract and not the sentence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateError {
    /// The public key is not a minisign public key.
    KeyInvalid {
        /// What the key's own parser said.
        message: String,
    },
    /// The signature is not a minisign signature at all — truncated, or not
    /// base64, or missing its trusted comment.
    SignatureMalformed {
        /// What the signature's own parser said.
        message: String,
    },
    /// The signature is well formed and does **not** verify: it was made by
    /// another key, or over other bytes.
    ///
    /// A truncated signature is *malformed* and a well formed signature over
    /// other bytes is *invalid*, and the two are different facts.
    SignatureInvalid,
    /// The bytes carry a valid signature but are not a manifest.
    ManifestMalformed {
        /// What the manifest's own parser said.
        message: String,
    },
    /// The artefact has a different number of bytes than the manifest says.
    SizeMismatch {
        /// The size the manifest says.
        expected: u64,
        /// The size the download has.
        actual: u64,
    },
    /// The artefact has the right number of bytes and a different hash.
    HashMismatch {
        /// The SHA-256 the manifest says, in hex.
        expected: String,
        /// The SHA-256 of the download, in hex.
        actual: String,
    },
    /// A field of the manifest carries a value this build does not
    /// understand — a `sha256` that is not a hash, for instance.
    FieldInvalid {
        /// The name of the field.
        field: String,
        /// The value it carried.
        value: String,
    },
    /// The manifest is signed and well formed but **not fresh**: it expired,
    /// it is dated in the future, or it is older than one already seen.
    Stale {
        /// Why.
        reason: String,
    },
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UpdateError::KeyInvalid { message } => {
                write!(f, "the update key is not a minisign key: {message}")
            }
            UpdateError::SignatureMalformed { message } => {
                write!(f, "the update signature cannot be read: {message}")
            }
            UpdateError::SignatureInvalid => {
                write!(f, "the update signature was not made by the update key")
            }
            UpdateError::ManifestMalformed { message } => {
                write!(f, "the update manifest cannot be read: {message}")
            }
            UpdateError::SizeMismatch { expected, actual } => write!(
                f,
                "the update artefact has {actual} bytes and the manifest says {expected}"
            ),
            UpdateError::HashMismatch { expected, actual } => write!(
                f,
                "the update artefact hashes to {actual} and the manifest says {expected}"
            ),
            UpdateError::FieldInvalid { field, value } => write!(
                f,
                "the update manifest's `{field}` is not a value: `{value}`"
            ),
            UpdateError::Stale { reason } => write!(f, "the update manifest is stale: {reason}"),
        }
    }
}

impl std::error::Error for UpdateError {}

/// The manifest of `bytes`, when the signature over them verifies.
///
/// **This is the product's door, and it verifies against the
/// [compiled-in key](crate::key).** A caller cannot hand this function a
/// key: the argument that made the hole — a key a caller chose, which may
/// be a file, a setting or a string a person typed — is not there to be
/// given.
///
/// The order of the three steps is the rule:
///
/// 1. the **signature** is read and verified against the key — a manifest
///    whose signature does not verify is not read at all, because its bytes
///    are not to be believed;
/// 2. the **bytes** are parsed as a manifest;
/// 3. the manifest is returned.
///
/// The signature is accepted in **both** of minisign's modes: the pre-hashed
/// one (`ED`, what minisign produces today) and the legacy one (`Ed`, what
/// an old minisign produced). Refusing the legacy mode would refuse a
/// manifest signed by a tool that is still in the wild, and the mode is
/// cryptographically the same signature over the same bytes.
pub fn verify_manifest(bytes: &[u8], signature: &[u8]) -> Result<Manifest, UpdateError> {
    let key = crate::key::public_key()?;
    verify_manifest_with(bytes, signature, &key)
}

/// The manifest of `bytes`, when the signature over them verifies against
/// **the key the caller names**.
///
/// **This is the seam, and it is named as one.** It exists for the tests —
/// which sign their own manifests and cannot sign with the compiled-in
/// key — and for nothing else: a product that reaches around
/// [`verify_manifest`] to pick its own key has undone the one property the
/// compiled-in key is there for.
pub fn verify_manifest_with(
    bytes: &[u8],
    signature: &[u8],
    key: &PublicKey,
) -> Result<Manifest, UpdateError> {
    let text = std::str::from_utf8(signature).map_err(|e| UpdateError::SignatureMalformed {
        message: e.to_string(),
    })?;
    let signature = Signature::decode(text).map_err(|e| UpdateError::SignatureMalformed {
        message: e.to_string(),
    })?;
    key.verify(bytes, &signature, true).map_err(|e| match e {
        minisign_verify::Error::InvalidSignature
        | minisign_verify::Error::UnexpectedKeyId
        | minisign_verify::Error::UnexpectedAlgorithm => UpdateError::SignatureInvalid,
        other => UpdateError::SignatureMalformed {
            message: other.to_string(),
        },
    })?;
    Manifest::from_json(bytes).map_err(|e| UpdateError::ManifestMalformed {
        message: e.to_string(),
    })
}

/// The artefact of `bytes`, when it is the one the manifest names.
///
/// The **size** is checked before the bytes are hashed, and the check is
/// visible: [`verify_artefact_with`] takes the hasher as an argument, so a
/// test can count the hashes and see that a download of the wrong size is
/// refused without one.
pub fn verify_artefact(bytes: &[u8], entry: &Artefact) -> Result<(), UpdateError> {
    verify_artefact_with(bytes, entry, &mut |data| {
        let mut hasher = Sha256::new();
        hasher.update(data);
        let digest = hasher.finalize();
        let mut out = [0u8; 32];
        out.copy_from_slice(&digest);
        out
    })
}

/// The artefact of `bytes`, with the hasher the caller names.
///
/// The hasher is an argument because "the size is checked **before** the bytes
/// are hashed" is a claim about the order of two steps, and a claim about an
/// order needs an instrument to be checked with.
pub fn verify_artefact_with(
    bytes: &[u8],
    entry: &Artefact,
    hasher: &mut dyn FnMut(&[u8]) -> [u8; 32],
) -> Result<(), UpdateError> {
    let actual_size = bytes.len() as u64;
    if actual_size != entry.size {
        return Err(UpdateError::SizeMismatch {
            expected: entry.size,
            actual: actual_size,
        });
    }
    // The manifest's hash is read as the **bytes** it stands for, and the two
    // digests are compared as bytes — not as two strings.
    let expected = entry.sha256_bytes().map_err(|error| match error {
        ManifestError::Field { field, value } => UpdateError::FieldInvalid { field, value },
        other => UpdateError::FieldInvalid {
            field: "sha256".to_string(),
            value: other.to_string(),
        },
    })?;
    let digest = hasher(bytes);
    if !constant_time_eq(&digest, &expected) {
        return Err(UpdateError::HashMismatch {
            expected: entry.sha256.clone(),
            actual: hex(&digest),
        });
    }
    Ok(())
}

/// Whether two digests are the same digest — **without** leaking where they
/// differ.
///
/// The comparison walks **every** byte and accumulates the differences, so
/// the time it takes does not depend on the position of the first difference:
/// a comparison that returns at the first differing byte tells an attacker
/// how much of a digest it has guessed.
///
/// **Why it is written here and not taken from a package.** The tree already
/// carries `constant_time_eq` (through `ssh-key`), so a dependency would
/// cost no new package — but it would add a **direct** dependency to a crate
/// that has three, and the comparison is thirty lines. The digests are
/// 32 bytes on both sides by construction (the manifest's hash is checked
/// before it is compared), so the lengths are equal and only the **bytes**
/// are compared.
///
/// **This is hygiene, not a hole.** The *expected* hash is public data — it
/// is inside the signed manifest — and the *actual* digest is computed from
/// the download's own bytes, so a timing leak would tell an attacker nothing
/// they do not already have. The comparison is constant-time because it is
/// the habit that keeps a hash comparison from becoming a habit that is
/// wrong somewhere else.
fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        difference |= a ^ b;
    }
    difference == 0
}

/// The SHA-256 of some bytes, in lower-case hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    hex(&out)
}

/// The hex of some bytes, in lower case.
fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from_digit((byte >> 4) as u32, 16).unwrap_or('0'));
        out.push(char::from_digit((byte & 0x0f) as u32, 16).unwrap_or('0'));
    }
    out
}

/// The manifest's own error, as the updater's error.
impl From<ManifestError> for UpdateError {
    fn from(error: ManifestError) -> UpdateError {
        UpdateError::ManifestMalformed {
            message: error.to_string(),
        }
    }
}
