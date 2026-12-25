//! `OSC 7` — the directory a program says it is in.
//!
//! ## What this file is about
//!
//! A shell sends `OSC 7 ; file://host/path ST` after every prompt, and a
//! terminal that follows it puts the directory on the status bar.
//!
//! The sequence comes from the **remote end**, so the questions here are
//! about the two things that matter for input from another machine:
//!
//! * is the payload **parsed**, and not taken as a string?
//! * is a directory on **another machine** treated as another machine's?
//!
//! ## Why the rules are here and not in the window
//!
//! Because the rules are about the **sequence**, and the sequence is
//! untrusted whatever the window does with it: a path with a control
//! character in it is a path for a terminal, not for a person, and a path of
//! a megabyte is not a directory.

use emuterra_termcore::cwd::{parse_osc7, MAX_CWD_PATH_BYTES};
use emuterra_termcore::{Terminal, TerminalConfig};

/// A terminal of the given size.
fn terminal() -> Terminal {
    Terminal::with_config(20, 2, TerminalConfig::default())
}

/// The `OSC 7` sequence.
fn sequence(payload: &str) -> String {
    format!("\x1b]7;{payload}\x1b\\")
}

/// The working directory the terminal holds.
fn cwd(term: &Terminal) -> Option<(String, String)> {
    term.cwd().map(|c| (c.host.clone(), c.path.clone()))
}

#[test]
fn a_directory_is_parsed_and_kept() {
    let mut term = terminal();
    term.advance(sequence("file://example.com/var/log").as_bytes());
    assert_eq!(
        cwd(&term),
        Some(("example.com".to_string(), "/var/log".to_string()))
    );
}

#[test]
fn a_path_without_a_host_is_a_local_path() {
    let mut term = terminal();
    term.advance(sequence("file:///home/user").as_bytes());
    assert_eq!(cwd(&term), Some((String::new(), "/home/user".to_string())));
}

#[test]
fn the_path_is_percent_decoded() {
    let mut term = terminal();
    term.advance(sequence("file://example.com/var/my%20logs").as_bytes());
    assert_eq!(
        cwd(&term),
        Some(("example.com".to_string(), "/var/my logs".to_string())),
        "the path is decoded, so that a space in a name is a space in a name"
    );
}

#[test]
fn a_control_character_never_reaches_the_path() {
    let mut term = terminal();
    term.advance(sequence("file://example.com/var/log").as_bytes());
    // A control character **inside** the payload. (`ESC` and `BEL` are not
    // used here: they **end** the sequence, so a payload that holds one is
    // two sequences and not a path with a control character in it.)
    //
    // The terminal's own parser drops the control characters of a string — an
    // `OSC` payload is text, and a control character in it is not text — so
    // what reaches the path is the path without it. The rule that a path with
    // a control character in it is **refused** is the second line of defence,
    // and it is proved in the parser's own tests
    // (`emuterra_termcore::cwd`).
    term.advance(sequence("file://example.com/var/\u{1}log").as_bytes());
    let (host, path) = cwd(&term).expect("the path is read");
    assert_eq!(host, "example.com");
    assert!(
        !path.chars().any(char::is_control),
        "no control character reaches the path: {path:?}"
    );
    assert_eq!(path, "/var/log", "and the path is the one that was sent");
}

#[test]
fn a_path_over_the_bound_is_refused() {
    let mut term = terminal();
    let long = "a".repeat(MAX_CWD_PATH_BYTES + 1);
    term.advance(sequence(&format!("file://example.com/{long}")).as_bytes());
    assert_eq!(cwd(&term), None, "the path is not read");
}

#[test]
fn something_that_is_not_a_file_url_is_refused() {
    let mut term = terminal();
    term.advance(sequence("https://example.com/var").as_bytes());
    term.advance(sequence("/var/log").as_bytes());
    assert_eq!(cwd(&term), None);
}

#[test]
fn a_session_with_no_osc_7_has_no_directory() {
    let term = terminal();
    assert_eq!(
        cwd(&term),
        None,
        "and the window falls back to what it showed before"
    );
}

#[test]
fn the_cwd_key_turns_the_tracking_off() {
    let mut term = Terminal::with_config(
        20,
        2,
        TerminalConfig {
            cwd_tracking: false,
            ..TerminalConfig::default()
        },
    );
    term.advance(sequence("file://example.com/var/log").as_bytes());
    assert_eq!(cwd(&term), None, "the sequence is read and ignored");
}

#[test]
fn a_directory_is_local_only_when_it_is_this_session_s_own() {
    let cwd = parse_osc7("file://example.com/var").expect("the path is read");
    assert!(cwd.is_local_to(Some("example.com")));
    assert!(!cwd.is_local_to(Some("other.example")));
    assert!(!cwd.is_local_to(None), "an unknown host is not local");
    let local = parse_osc7("file:///var").expect("the path is read");
    assert!(local.is_local_to(None), "no host at all is local");
}
