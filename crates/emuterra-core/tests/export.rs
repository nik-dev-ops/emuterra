//! The export's **cryptography**.
//!
//! Two things are proved here, and both are about **bytes**:
//!
//! * the **native** envelope — a payload sealed with an export passphrase
//!   opens again with it, does not open with another one, and does not open
//!   after a byte of the file was changed;
//! * **mRemoteNG's** field cipher — a field encrypted with the documented
//!   scheme (PBKDF2-HMAC-SHA1, AES-256-GCM, a 16-byte salt, a 16-byte nonce,
//!   a 16-byte tag, the salt as the associated data) decrypts again, and the
//!   **layout** of the field is the one mRemoteNG writes:
//!   `base64(salt ‖ nonce ‖ ciphertext ‖ tag)`.

use emuterra_core::export::{seal, MremotengCipher, MRNG_DEFAULT_MASTER};

/// The password every test uses.
const MARKER: &str = "MARKER-SECRET-123";

#[test]
fn a_sealed_payload_opens_with_its_passphrase() {
    let sealed = seal(b"the sessions", "correct horse").expect("sealed");
    assert!(!sealed.windows(MARKER.len()).any(|w| w == MARKER.as_bytes()));
    assert_eq!(
        open(&sealed, "correct horse"),
        Some(b"the sessions".to_vec())
    );
}

#[test]
fn a_wrong_passphrase_does_not_open_the_file() {
    let sealed = seal(b"the sessions", "correct horse").expect("sealed");
    assert!(open(&sealed, "wrong horse").is_none());
}

#[test]
fn a_changed_byte_does_not_open_the_file() {
    let mut sealed = seal(b"the sessions", "correct horse").expect("sealed");
    let last = sealed.len() - 1;
    sealed[last] ^= 0x01;
    assert!(open(&sealed, "correct horse").is_none());
}

#[test]
fn the_sealed_file_does_not_hold_the_payload_in_clear() {
    let sealed = seal(MARKER.as_bytes(), "correct horse").expect("sealed");
    let text = String::from_utf8_lossy(&sealed);
    assert!(
        !text.contains(MARKER),
        "the payload is not in the file in clear"
    );
}

/// The payload, opened — the error is a `None` because a test does not care
/// **which** of the three refusals it was.
fn open(bytes: &[u8], passphrase: &str) -> Option<Vec<u8>> {
    emuterra_core::export::open(bytes, passphrase).ok()
}

#[test]
fn the_mremoteng_field_round_trips() {
    let cipher = MremotengCipher::new(MRNG_DEFAULT_MASTER, 1000);
    let sealed = cipher.encrypt(MARKER).expect("encrypted");
    assert!(!sealed.contains(MARKER), "the field is not in clear");
    assert_eq!(cipher.decrypt(&sealed).expect("decrypted"), MARKER);
}

#[test]
fn the_mremoteng_field_has_the_layout_mremoteng_writes() {
    let cipher = MremotengCipher::new(MRNG_DEFAULT_MASTER, 1000);
    let sealed = cipher.encrypt("x").expect("encrypted");
    let raw = decode_base64(&sealed);
    // salt (16) ‖ nonce (16) ‖ ciphertext (1) ‖ tag (16)
    assert_eq!(
        raw.len(),
        16 + 16 + 1 + 16,
        "the layout is the documented one"
    );
    // The salt is the **associated data**, so a changed salt does not decrypt.
    let mut broken = raw.clone();
    broken[0] ^= 0xff;
    assert!(cipher.decrypt(&encode_base64(&broken)).is_err());
}

#[test]
fn the_mremoteng_field_of_another_password_does_not_open() {
    let a = MremotengCipher::new("mR3m", 1000);
    let b = MremotengCipher::new("something else", 1000);
    let sealed = a.encrypt(MARKER).expect("encrypted");
    assert!(b.decrypt(&sealed).is_err());
}

/// The base64 of the standard alphabet, with padding.
fn decode_base64(text: &str) -> Vec<u8> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for c in text.bytes() {
        if c == b'=' {
            break;
        }
        let Some(value) = ALPHABET.iter().position(|a| *a == c) else {
            continue;
        };
        buffer = (buffer << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    out
}

/// The base64 of the standard alphabet, with padding.
fn encode_base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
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
