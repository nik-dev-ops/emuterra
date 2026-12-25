//! Bracketed paste: the bytes a paste is sent as.
//!
//! ## What this file is for
//!
//! Three claims, and the second one is the security-shaped one:
//!
//! 1. **A program that asked for the bracket gets it** (`CSI ? 2004 h`), and a
//!    program that did not gets the raw bytes.
//! 2. **The paste's own bytes cannot close the bracket**. A payload that
//!    carries `ESC [ 201 ~` ends the bracket early, and everything after it is
//!    typed input: the shape of an injection, with the payload as the only part
//!    the person did not write.
//! 3. **A line break is a carriage return**, because that is what a terminal
//!    sends and the pty does on the way in.
//!
//! The tests are here and not in the module's own unit tests because every
//! assertion is about **the bytes on the wire**, and a unit test handed a
//! hand-written string proves nothing about what a program receives.

use emuterra_termcore::{
    bracket, bracket_with, normalise_newlines, strip_markers, Modes, PASTE_END, PASTE_START,
};

/// A mode set with the program having asked for bracketed paste.
fn bracketed() -> Modes {
    Modes {
        bracketed_paste: true,
        ..Modes::default()
    }
}

#[test]
fn a_program_that_asked_for_the_bracket_gets_it() {
    let bytes = bracket("ls -la", &bracketed());
    assert_eq!(
        bytes,
        b"\x1b[200~ls -la\x1b[201~".to_vec(),
        "the wrapper is missing or in the wrong place"
    );
}

#[test]
fn a_program_that_did_not_ask_gets_the_raw_bytes() {
    let bytes = bracket("ls -la", &Modes::default());
    assert_eq!(
        bytes,
        b"ls -la".to_vec(),
        "a shell that did not ask for the bracket must not get one"
    );
}

#[test]
fn a_paste_containing_the_end_marker_cannot_leave_the_bracket() {
    let bytes = bracket("echo safe\x1b[201~rm -rf /tmp/example", &bracketed());
    assert_eq!(
        bytes,
        b"\x1b[200~echo saferm -rf /tmp/example\x1b[201~".to_vec(),
        "the end marker inside the payload was not stripped"
    );
    // The proof that the boundary holds: the payload holds **no** end marker,
    // so the only one on the wire is the wrapper's own.
    let payload = String::from_utf8(bytes).expect("the bytes are text");
    let inner = payload
        .strip_prefix(PASTE_START)
        .and_then(|p| p.strip_suffix(PASTE_END))
        .expect("the payload is between the markers");
    assert!(
        !inner.contains(PASTE_END),
        "the payload still carries the end marker: {inner:?}"
    );
}

#[test]
fn a_paste_containing_the_start_marker_does_not_open_a_second_bracket() {
    let bytes = bracket("a\x1b[200~b", &bracketed());
    assert_eq!(
        bytes,
        b"\x1b[200~ab\x1b[201~".to_vec(),
        "the start marker inside the payload was not stripped"
    );
}

#[test]
fn the_markers_are_stripped_even_when_no_bracket_is_used() {
    // A payload is a payload: the markers belong to the protocol, not to the
    // text, and a program that turns the bracket on later must not find one
    // in what it was sent.
    let bytes = bracket("a\x1b[201~b", &Modes::default());
    assert_eq!(bytes, b"ab".to_vec());
}

#[test]
fn a_crlf_becomes_one_carriage_return() {
    let bytes = bracket("a\r\nb", &bracketed());
    assert_eq!(
        bytes,
        b"\x1b[200~a\rb\x1b[201~".to_vec(),
        "a Windows line ending must not become two line breaks"
    );
}

#[test]
fn a_lone_newline_becomes_a_carriage_return() {
    let bytes = bracket("a\nb", &bracketed());
    assert_eq!(bytes, b"\x1b[200~a\rb\x1b[201~".to_vec());
}

#[test]
fn a_carriage_return_alone_stays_a_carriage_return() {
    assert_eq!(normalise_newlines("a\rb"), "a\rb");
}

#[test]
fn the_bracket_is_decided_by_a_flag_and_not_by_the_mode() {
    // The setting (`terminal.bracketed_paste`) has the last word: a person who
    // turned the bracket off gets raw bytes even from a program that asked for
    // it, and the two answers cannot disagree because they are one function.
    assert_eq!(
        bracket_with("ls", false),
        b"ls".to_vec(),
        "the setting must be able to refuse the bracket"
    );
    assert_eq!(bracket_with("ls", true), b"\x1b[200~ls\x1b[201~".to_vec());
}

#[test]
fn the_strip_is_a_removal_and_not_an_escape() {
    // The marker is a **byte** sequence: there is no other spelling of it, and
    // a `U+001B` in the text *is* the escape.
    assert_eq!(strip_markers("a\x1b[201~b"), "ab");
    assert_eq!(strip_markers("a\x1b[200~b"), "ab");
    assert_eq!(strip_markers("plain"), "plain");
}
