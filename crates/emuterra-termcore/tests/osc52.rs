//! **`OSC 52` in the engine**.
//!
//! ## What is proved here
//!
//! * a program can ask the terminal to change the clipboard, and the request
//!   is **handed over** rather than answered — the answer needs the
//!   clipboard, which the engine does not have;
//! * **the cap is applied to the ENCODED length, before any base64
//!   decoding** — `an_oversize_payload_is_never_decoded` counts the decodes
//!   and sees that the counter did not move;
//! * a payload that is not base64 is handed over **without** data, and the
//!   encoded length is still reported;
//! * a **read** request (`?`) is handed over as a read;
//! * a selection this terminal does not have is **ignored** — the window is
//!   not told about a request that was never going to be answered;
//! * the queue of pending requests is **bounded**, because the requests come
//!   from the remote end;
//! * the schema's `terminal.osc52_max_bytes` default is the engine's
//!   `DEFAULT_MAX_BYTES`.

use emuterra_termcore::osc52::{
    decode_calls, reset_decode_calls, Osc52Request, Osc52Selection, DEFAULT_MAX_BYTES,
    MAX_PENDING_REQUESTS,
};
use emuterra_termcore::{Terminal, TerminalConfig};

/// A terminal with a given cap on the `OSC 52` payload.
fn a_terminal(max_bytes: usize) -> Terminal {
    Terminal::with_config(
        80,
        24,
        TerminalConfig {
            osc52_max_bytes: max_bytes,
            ..TerminalConfig::default()
        },
    )
}

/// The `OSC 52` sequence that writes to the clipboard.
fn write(payload: &str) -> String {
    format!("\x1b]52;c;{payload}\x1b\\")
}

/// The requests a terminal has queued.
fn requests(terminal: &mut Terminal) -> Vec<Osc52Request> {
    terminal.take_osc52_requests()
}

#[test]
fn a_write_is_handed_over_with_its_payload() {
    let mut terminal = a_terminal(DEFAULT_MAX_BYTES);
    terminal.advance(write("aGVsbG8=").as_bytes());
    let queued = requests(&mut terminal);
    assert_eq!(queued.len(), 1, "the request was not handed over");
    assert_eq!(queued[0].selection, Osc52Selection::Clipboard);
    assert_eq!(queued[0].payload_len, 8, "the encoded length is reported");
    assert_eq!(
        queued[0].data.as_deref(),
        Some(&b"hello"[..]),
        "the payload was not decoded"
    );
}

#[test]
fn an_oversize_payload_is_never_decoded() {
    let mut terminal = a_terminal(16);
    let payload = "A".repeat(64);
    reset_decode_calls();
    terminal.advance(write(&payload).as_bytes());
    let queued = requests(&mut terminal);
    assert_eq!(queued.len(), 1, "the refusal was not handed over");
    assert_eq!(
        queued[0].payload_len, 64,
        "the size is reported, so the window can name it"
    );
    assert!(
        queued[0].data.is_none(),
        "the payload over the cap was decoded anyway"
    );
    assert_eq!(
        decode_calls(),
        0,
        "the payload over the cap was decoded before the length was checked"
    );
}

#[test]
fn a_payload_under_the_cap_is_decoded() {
    // The other half of the same claim: the counter is not stuck at zero,
    // so the test above is not passing because nothing is ever decoded.
    let mut terminal = a_terminal(DEFAULT_MAX_BYTES);
    reset_decode_calls();
    terminal.advance(write("aGVsbG8=").as_bytes());
    let queued = requests(&mut terminal);
    assert!(queued[0].data.is_some());
    assert_eq!(decode_calls(), 1, "the payload was not decoded");
}

#[test]
fn a_payload_that_is_not_base64_is_handed_over_without_data() {
    let mut terminal = a_terminal(DEFAULT_MAX_BYTES);
    terminal.advance(write("not base64!!").as_bytes());
    let queued = requests(&mut terminal);
    assert_eq!(queued.len(), 1);
    assert!(
        queued[0].data.is_none(),
        "a payload that is not base64 was decoded"
    );
    assert_eq!(
        queued[0].payload_len, 12,
        "the encoded length is reported even when the payload was refused"
    );
}

#[test]
fn a_read_request_is_handed_over_as_a_read() {
    let mut terminal = a_terminal(DEFAULT_MAX_BYTES);
    terminal.advance(b"\x1b]52;?\x1b\\");
    let queued = requests(&mut terminal);
    assert_eq!(queued.len(), 1, "the read was not handed over");
    assert_eq!(queued[0].selection, Osc52Selection::Read);
    assert!(queued[0].data.is_none(), "a read has no payload");
}

#[test]
fn a_selection_this_terminal_does_not_have_is_ignored() {
    let mut terminal = a_terminal(DEFAULT_MAX_BYTES);
    terminal.advance(b"\x1b]52;q;aGVsbG8=\x1b\\");
    let queued = requests(&mut terminal);
    assert!(
        queued.is_empty(),
        "a request for a selection this terminal does not have was handed over"
    );
}

#[test]
fn the_queue_of_pending_requests_is_bounded() {
    // The requests come from the remote end: a server that sends a million of
    // them must not be able to make the terminal grow without a limit.
    let mut terminal = a_terminal(DEFAULT_MAX_BYTES);
    for _ in 0..(MAX_PENDING_REQUESTS + 10) {
        terminal.advance(write("aGVsbG8=").as_bytes());
    }
    let queued = requests(&mut terminal);
    assert_eq!(
        queued.len(),
        MAX_PENDING_REQUESTS,
        "the queue is not bounded"
    );
}

#[test]
fn the_schema_default_is_the_engines_default() {
    // The number lives in two places — the schema and the engine — and the
    // schema's copy is a written-out copy, which is the thing that rots.
    // This is the check that keeps them the same number.
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| {
            p.join("../emuterra-session/src/defaults")
                .canonicalize()
                .ok()
        });
    let Some(path) = path else {
        eprintln!("skipping: `defaults/` is not here — this is not an Emuterra check-out");
        return;
    };
    let source = read_session_defaults(&path).expect("`defaults/` is readable");
    let needle = "\"terminal.osc52_max_bytes\",";
    let at = source.find(needle).expect("the schema carries the key");
    let rest = source[at + needle.len()..].trim_start();
    let rest = rest.strip_prefix('"').expect("the default is a string");
    let end = rest.find('"').expect("the default ends");
    let schema: usize = rest[..end].parse().expect("the default is a number");
    assert_eq!(
        schema, DEFAULT_MAX_BYTES,
        "the schema and the engine disagree about the cap"
    );
}

/// The session crate's settings table: `defaults/` is split into `mod.rs` and
/// its parts, so the source is every file of that directory, in
/// name order, read as one text.
fn read_session_defaults(dir: &std::path::Path) -> std::io::Result<String> {
    let mut files: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .collect();
    files.sort();
    let mut text = String::new();
    for f in files {
        text.push_str(&std::fs::read_to_string(f)?);
        text.push('\n');
    }
    Ok(text)
}
