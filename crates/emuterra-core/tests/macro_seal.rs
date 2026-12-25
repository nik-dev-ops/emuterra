//! The **sealed startup macro**, as tests.
//!
//! ## What is being claimed
//!
//! 1. `a_sealed_macro_opens_with_the_installation_key` — a macro sealed under
//!    the installation key opens again with that key, and the steps come back
//!    **as they were**.
//! 2. `a_tampered_blob_is_refused` — a blob that was changed by one byte does
//!    not open, and the failure says it does not authenticate.
//! 3. `the_blob_holds_no_step_in_the_clear` — the blob carries **no** step in
//!    the clear: a reader of the bookmark file learns nothing about what the
//!    macro types.
//! 4. `a_duplicated_bookmark_keeps_its_startup_macro` — a copy of a bookmark
//!    is a copy of that host, and the copy keeps the sealed blob.
//! 5. `a_locked_store_skips_the_startup_macro_and_says_why` — a store that
//!    cannot be read means the macro **does not run**, and the reason names
//!    the store.
//!
//! and three more: the key is **created on first
//! use** and **never** by an opening, a blob of another **version** is refused
//! with its number, and two seals of the same macro are **not** the same
//! bytes.

use emuterra_core::macro_seal::{self, SealError};
use emuterra_secrets::{MemoryStore, Secret, SecretError, SecretKey, SecretStore};
use emuterra_session::bookmarks::{Bookmark, BookmarkStore};
use emuterra_session::macros::{Macro, Step};

/// A store that **cannot be read** — the vault is locked.
///
/// The real thing is a `VaultStore` that was never unlocked; the shape of the
/// answer is the same, and the test must not need a real vault.
struct LockedStore;

impl SecretStore for LockedStore {
    fn get(&self, _key: &SecretKey) -> Result<Option<Secret>, SecretError> {
        Err(SecretError::Backend("the vault is locked".to_string()))
    }
    fn set(&self, _key: &SecretKey, _secret: &Secret) -> Result<(), SecretError> {
        Err(SecretError::Backend("the vault is locked".to_string()))
    }
    fn delete(&self, _key: &SecretKey) -> Result<(), SecretError> {
        Err(SecretError::Backend("the vault is locked".to_string()))
    }
    fn list(&self) -> Result<Vec<SecretKey>, SecretError> {
        Err(SecretError::Backend("the vault is locked".to_string()))
    }
    fn service(&self) -> &str {
        ""
    }
    fn display_name(&self) -> &str {
        "the locked vault"
    }
}

/// The macro the tests seal — with a step of every kind that carries text.
fn a_macro() -> Macro {
    Macro::with_steps(
        "deploy",
        vec![
            Step::Keys(b"ls -la\r".to_vec()),
            Step::Sleep(10),
            Step::WaitFor {
                text: "ready".to_string(),
                timeout_ms: Some(500),
            },
            Step::Paused("a password prompt".to_string()),
        ],
    )
}

// ---------------------------------------------------------------------------
// 1. the round trip
// ---------------------------------------------------------------------------

#[test]
fn a_sealed_macro_opens_with_the_installation_key() {
    let store = MemoryStore::new();
    let macro_ = a_macro();
    let blob = macro_seal::seal(&macro_, &store).expect("the macro is sealed");

    let opened = macro_seal::open(&blob, &store).expect("the macro opens");
    assert_eq!(opened.name, "deploy");
    assert_eq!(opened.steps, macro_.steps);
}

// ---------------------------------------------------------------------------
// 2. the tamper
// ---------------------------------------------------------------------------

#[test]
fn a_tampered_blob_is_refused() {
    let store = MemoryStore::new();
    let blob = macro_seal::seal(&a_macro(), &store).expect("the macro is sealed");

    // One character of the base64 is changed, in the **ciphertext** (and not
    // in the padding at the end, which would make the blob unreadable rather
    // than tampered with): one byte of the blob is different and nothing
    // else is.
    let mut bytes = blob.into_bytes();
    let at = 20;
    bytes[at] = if bytes[at] == b'A' { b'B' } else { b'A' };
    let tampered = String::from_utf8(bytes).expect("the blob is text");

    match macro_seal::open(&tampered, &store) {
        Err(SealError::Tampered) => {}
        Err(other) => panic!("the blob was refused for the wrong reason: {other}"),
        Ok(m) => panic!("a tampered blob opened: {m:?}"),
    }
}

#[test]
fn a_blob_of_another_version_is_refused_with_its_number() {
    let store = MemoryStore::new();
    let blob = macro_seal::seal(&a_macro(), &store).expect("the macro is sealed");

    // The version is the **first** byte of the blob, and the blob is base64 —
    // so the version is decoded, changed and encoded again.
    let mut bytes = base64_decode(&blob);
    bytes[0] = 9;
    match macro_seal::open(&base64_encode(&bytes), &store) {
        Err(SealError::NotSealed { reason }) => {
            assert!(
                reason.contains('9'),
                "the reason names the version: {reason}"
            );
        }
        Err(other) => panic!("the blob was refused for the wrong reason: {other}"),
        Ok(m) => panic!("a blob of another version opened: {m:?}"),
    }
}

/// The **standard** base64 of some bytes — the test does not use the crate's
/// own engine, so a change in the engine cannot make the test agree with the
/// code by accident.
fn base64_decode(text: &str) -> Vec<u8> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let mut bits = 0u32;
    let mut count = 0u32;
    for c in text.bytes() {
        if c == b'=' {
            break;
        }
        let value = ALPHABET
            .iter()
            .position(|&a| a == c)
            .unwrap_or_else(|| panic!("the blob holds a character that is not base64: {c}"));
        bits = (bits << 6) | value as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    out
}

/// The **standard** base64 of some bytes.
fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

// ---------------------------------------------------------------------------
// 3. the clear
// ---------------------------------------------------------------------------

#[test]
fn the_blob_holds_no_step_in_the_clear() {
    let store = MemoryStore::new();
    let blob = macro_seal::seal(&a_macro(), &store).expect("the macro is sealed");

    // Neither the **text** of a step nor its **bytes** may be readable in the
    // blob: the blob is base64 of a ciphertext, and the file the bookmark
    // lives in is a file anybody may read.
    assert!(
        !blob.contains("ready"),
        "the blob holds a step's text in the clear: {blob}"
    );
    assert!(
        !blob.contains("ls -la"),
        "the blob holds a step's text in the clear: {blob}"
    );
    assert!(
        !blob.contains("a password prompt"),
        "the blob holds a step's text in the clear: {blob}"
    );
    // The **name** is in the clear as well — it is the blob's own name, and a
    // name is not a secret — but the steps are not.
    assert!(
        !blob.contains("deploy"),
        "the blob holds the macro's name in the clear: {blob}"
    );
}

#[test]
fn two_seals_of_the_same_macro_are_not_the_same_bytes() {
    let store = MemoryStore::new();
    let macro_ = a_macro();
    let first = macro_seal::seal(&macro_, &store).expect("the macro is sealed");
    let second = macro_seal::seal(&macro_, &store).expect("the macro is sealed");
    assert_ne!(first, second, "the nonce was not fresh");
}

// ---------------------------------------------------------------------------
// 4. the key
// ---------------------------------------------------------------------------

#[test]
fn the_key_is_created_on_first_use_and_never_by_an_opening() {
    let store = MemoryStore::new();
    assert!(
        macro_seal::installation_key(&store).is_err(),
        "there is no key before the first seal"
    );

    macro_seal::seal(&a_macro(), &store).expect("the macro is sealed");
    let key = macro_seal::installation_key(&store).expect("the key is there");
    assert_eq!(key.len(), macro_seal::KEY_LEN);

    // A **different** store has no key, and opening must not create one.
    let other = MemoryStore::new();
    let blob = macro_seal::seal(&a_macro(), &store).expect("the macro is sealed");
    assert!(matches!(
        macro_seal::open(&blob, &other),
        Err(SealError::NoKey)
    ));
    assert!(
        macro_seal::installation_key(&other).is_err(),
        "an opening created the key"
    );
}

#[test]
fn a_sealed_macro_does_not_open_on_another_machine() {
    let here = MemoryStore::new();
    let there = MemoryStore::new();
    let blob = macro_seal::seal(&a_macro(), &here).expect("the macro is sealed");

    // The other machine has a key of its own — and the blob does not open
    // with it: the seal is under **this** installation's key.
    macro_seal::seal(&a_macro(), &there).expect("the other machine seals its own");
    assert!(matches!(
        macro_seal::open(&blob, &there),
        Err(SealError::Tampered)
    ));
}

// ---------------------------------------------------------------------------
// 5. the locked store
// ---------------------------------------------------------------------------

#[test]
fn a_locked_store_skips_the_startup_macro_and_says_why() {
    let store = LockedStore;
    match macro_seal::open("anything", &store) {
        Err(SealError::Locked { reason }) => {
            assert!(
                reason.contains("locked"),
                "the reason names the store: {reason}"
            );
        }
        Err(other) => panic!("the store was refused for the wrong reason: {other}"),
        Ok(m) => panic!("a locked store opened a macro: {m:?}"),
    }
    // And sealing cannot write the key either — the reason is the same.
    assert!(matches!(
        macro_seal::seal(&a_macro(), &store),
        Err(SealError::Locked { .. })
    ));
}

// ---------------------------------------------------------------------------
// 6. the bookmark
// ---------------------------------------------------------------------------

#[test]
fn a_duplicated_bookmark_keeps_its_startup_macro() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let store = BookmarkStore::with_settings(
        dir.path().join("bookmarks.toml"),
        dir.path().join("settings.toml"),
    );

    // The bookmark carries a **sealed** macro — and the blob is the sealed
    // one, not the steps.
    let secrets = MemoryStore::new();
    let blob = macro_seal::seal(&a_macro(), &secrets).expect("the macro is sealed");
    store
        .upsert(Bookmark {
            name: "web-1".to_string(),
            hostname: "web-1.example".to_string(),
            port: 22,
            user: "root".to_string(),
            startup_macro: Some(blob.clone()),
            ..Bookmark::default()
        })
        .expect("the bookmark is written");

    let duplicated = store
        .duplicate_bookmark("web-1", "web-1-copy")
        .expect("the bookmark is duplicated");
    let copy = duplicated
        .iter()
        .find(|b| b.name == "web-1-copy")
        .expect("the copy is there");
    assert_eq!(
        copy.startup_macro.as_deref(),
        Some(blob.as_str()),
        "the copy lost its startup macro"
    );
}
