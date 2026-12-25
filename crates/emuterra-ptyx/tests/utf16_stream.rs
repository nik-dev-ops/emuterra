//! UTF-16 → UTF-8 conversion that holds on to a high surrogate across the
//! `read()` boundary.
//!
//! This is the only part of the Windows path that is pure computation with no
//! Win32 calls, so it can — and must — run on Linux. A Windows ConPTY test cannot
//! run here; this test covers the defect that would otherwise go unnoticed until
//! a real Windows machine.

use emuterra_ptyx::Utf16Decoder;

fn u(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

#[test]
fn ascii_passes_through_unchanged() {
    let mut d = Utf16Decoder::new();
    assert_eq!(d.decode(&u("hello")).unwrap(), "hello");
}

/// The characters are CJK on purpose. What this proves is that a **multi-byte**
/// character survives when it arrives in one chunk, and every multi-byte
/// character proves it equally — so the choice is free. They are kept in the
/// Basic Multilingual Plane (U+65E5, U+672C, U+8A9E) because that is what makes
/// each of them a **single** UTF-16 code unit: the same shape as before, and the
/// same path through the decoder. A character outside the BMP would be a
/// surrogate pair and would prove something else.
///
/// They are not Serbian because the project has one language, and a test payload
/// is still text in the tree. Swap them for any other BMP multi-byte characters;
/// do not go outside the BMP.
#[test]
fn a_multibyte_character_survives_when_it_arrives_in_one_chunk() {
    let mut d = Utf16Decoder::new();
    assert_eq!(d.decode(&u("日本語")).unwrap(), "日本語");
}

/// The core of the problem: the emoji "🦀" is one UTF-16 pair, two `u16`. If
/// `read()` returns only the first, the conversion has to keep it, not drop it
/// and not write `U+FFFD`.
#[test]
fn a_high_surrogate_at_the_end_of_chunk_a_is_kept_for_the_next_call() {
    let mut d = Utf16Decoder::new();
    let all = u("a🦀b");

    // First chunk: "a" + high surrogate, without the low one.
    let first = d.decode(&all[..2]).unwrap();
    assert_eq!(
        first, "a",
        "an incomplete pair must disappear, not become U+FFFD"
    );

    // Second chunk: low surrogate + "b".
    let second = d.decode(&all[2..]).unwrap();
    assert_eq!(
        second, "🦀b",
        "the pair did not come together across the chunk boundary"
    );
}

/// A double digit outside the BMP is a pair of high values; the same mechanism as
/// for emoji, but a different pair. The character is built with `char::from_u32`
/// instead of being written as a literal: a literal outside the BMP in the source
/// is unreadable and easily mistaken for a different code by one — which is what
/// happened in an earlier version of this test.
#[test]
fn a_pair_outside_the_bmp_across_the_boundary() {
    const CODE_POINT: u32 = 0x1_3080;
    let ch = char::from_u32(CODE_POINT).expect("0x13080 is a valid scalar");
    let mut all: Vec<u16> = "x".encode_utf16().collect();
    // `char::encode_utf16` does not return an iterator, it fills a given array —
    // the signature differs from `str::encode_utf16`, so `.collect()` cannot be
    // used here.
    let mut pair = [0u16; 2];
    all.extend_from_slice(ch.encode_utf16(&mut pair));
    assert_eq!(
        pair.len(),
        2,
        "a pair outside the BMP is always two UTF-16 units"
    );
    all.extend("y".encode_utf16());

    let mut d = Utf16Decoder::new();
    assert_eq!(d.decode(&all[..2]).unwrap(), "x");
    assert_eq!(d.decode(&all[2..]).unwrap(), format!("{ch}y"));
}

#[test]
fn an_empty_chunk_does_not_change_the_state() {
    let mut d = Utf16Decoder::new();
    let all = u("x🦀y");
    assert_eq!(d.decode(&all[..2]).unwrap(), "x");
    // An empty chunk between the two halves of the pair: `pending` has to survive
    // it too.
    assert_eq!(d.decode(&[]).unwrap(), "");
    assert!(d.has_pending());
    assert_eq!(d.decode(&all[2..]).unwrap(), "🦀y");
    assert!(!d.has_pending());
}

/// `has_pending` must be true exactly while an unsafe pair is waiting for a
/// continuation.
///
/// Without this the caller cannot decide whether to send "no more data" or
/// whether it is only waiting for the next `read()` — and that is the boundary
/// at which a character gets replaced by `U+FFFD`.
#[test]
fn the_state_is_cleared_only_when_the_pair_arrives() {
    let mut d = Utf16Decoder::new();
    let all = u("a🦀");
    assert!(!d.has_pending());
    d.decode(&all[..1]).unwrap();
    assert!(!d.has_pending(), "ASCII leaves no pair behind");
    d.decode(&all[1..2]).unwrap();
    assert!(d.has_pending(), "an unpaired high surrogate must stay");
    d.decode(&all[2..]).unwrap();
    assert!(
        !d.has_pending(),
        "the pair is complete, the state is cleared"
    );
}
