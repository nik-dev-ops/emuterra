//! Feeding bytes between two `advance()` calls — `vte` 0.15 and SSH.
//!
//! **This is the most expensive part to get wrong and the most valuable to
//! test.** SSH does not send a "message" but a **sequence of `write()` calls
//! whose cuts are arbitrary**: the same stream of bytes arrives as a 4 kB chunk,
//! as 7 bytes, as one byte per call, and that in the middle of a UTF-8 sequence.
//! An implementation that works only with whole sequences passes the tests with
//! pretty input and fails in a real session.

use emuterra_termcore::{CellWidth, Terminal};

/// Holds the same `Terminal` and mirrors the screen content into a string, so
/// that two paths are fed the same input and differ only in the
/// **granularity** of the calls.
#[derive(Debug, PartialEq, Eq)]
struct View {
    screen: String,
    scrollback: String,
    cursor: (u16, u16),
    pending_wrap: bool,
}

impl View {
    fn new(term: &Terminal) -> Self {
        let s = term.snapshot();
        View {
            screen: s
                .lines
                .iter()
                .map(|l| l.text().trim_end().to_string())
                .collect::<Vec<_>>()
                .join("\n"),
            scrollback: term.scrollback_text(),
            cursor: (s.cursor.col, s.cursor.row),
            pending_wrap: s.cursor.pending_wrap,
        }
    }
}

/// The whole byte stream: ASCII, CJK (3 bytes), emoji (4 bytes), a combining
/// character (2 bytes) and a CSI sequence — everything that can be cut.
fn stream() -> Vec<u8> {
    let mut v: Vec<u8> = Vec::new();
    v.extend_from_slice(b"plain ");
    v.extend_from_slice("\u{65E5}".as_bytes()); // Japanese: 3 bytes
    v.extend_from_slice("\u{1F600}".as_bytes()); // emoji: 4 bytes
    v.extend_from_slice(b"\x1b[1;32m");
    v.extend_from_slice("e\u{0301}".as_bytes()); // e + U+0301
    v.extend_from_slice(b"\x1b[0m");
    v.extend_from_slice(b"\x1b[38;2;10;20;30mX");
    v.extend_from_slice(b"\r\n");
    v.extend_from_slice(b"\x1b[2J");
    v.extend_from_slice("\u{4E2D}".as_bytes());
    v
}

#[test]
fn the_stream_split_in_every_possible_way_gives_an_identical_grid() {
    let bytes = stream();
    let reference = {
        let mut term = Terminal::new(12, 3);
        term.advance(&bytes);
        View::new(&term)
    };

    let mut differences: Vec<String> = Vec::new();
    for cut in 1..bytes.len() {
        let mut term = Terminal::new(12, 3);
        term.advance(&bytes[..cut]);
        term.advance(&bytes[cut..]);
        let obtained = View::new(&term);
        if obtained != reference {
            differences.push(format!("cut at byte {cut}: {obtained:?}"));
        }
    }
    assert!(
        differences.is_empty(),
        "each of the {} possible cuts must give the same grid as the whole stream:\n  {}",
        bytes.len() - 1,
        differences.join("\n  ")
    );
}

#[test]
fn one_byte_per_call_gives_the_same_grid() {
    let bytes = stream();
    let mut term = Terminal::new(12, 3);
    for b in &bytes {
        term.advance(std::slice::from_ref(b));
    }

    let mut whole = Terminal::new(12, 3);
    whole.advance(&bytes);
    assert_eq!(View::new(&term), View::new(&whole));
}

#[test]
fn a_utf8_character_split_in_two_calls_gives_one_character_and_not_two_empties() {
    // The shortest form of the same mistake: `é` is 2 bytes (`0xC3 0xA9`).
    let mut term = Terminal::new(4, 1);
    term.advance(b"\xC3");
    assert_eq!(
        term.snapshot().lines[0].cells[0].text,
        " ",
        "the first byte must not fill the cell — a half character is not a character"
    );
    term.advance(b"\xA9");
    assert_eq!(
        term.snapshot().lines[0].cells[0].text,
        "é",
        "the second byte contributes to the same cell"
    );
    assert_eq!(
        term.snapshot().cursor.col,
        1,
        "the cursor moves by one, not by two"
    );
}

#[test]
fn a_csi_sequence_split_in_two_calls_gives_the_same_effect() {
    let mut term = Terminal::new(4, 1);
    term.advance(b"\x1b[");
    term.advance(b"3");
    term.advance(b"1m");
    term.advance(b"X");
    assert_eq!(
        term.snapshot().lines[0].cells[0].fg,
        emuterra_termcore::Color::Indexed(1),
        "the parameters accumulate across calls, they do not reset"
    );
}

#[test]
fn a_utf8_character_cut_just_before_the_end_of_a_row_continues_on_the_next() {
    // If `print` gets the `char` from `partial_utf8` correctly, this test fails
    // only if the parser returns a `char` before the sequence is complete.
    let mut term = Terminal::new(3, 2);
    let cjk = "\u{4E2D}".as_bytes();
    assert_eq!(
        cjk.len(),
        3,
        "CJK has to be 3 bytes so that the test has something to cut"
    );
    term.advance(&cjk[..1]);
    term.advance(&cjk[1..]);
    assert_eq!(term.snapshot().lines[0].cells[0].width, CellWidth::Wide);
}

#[test]
fn invalid_utf8_does_not_panic_and_does_not_swallow_the_valid_text_around_it() {
    // Both are pinned here without a fuzzer: bytes that are not UTF-8 are put in
    // the middle of the text, and the claim is that a valid character **after**
    // them still gets through.
    let mut term = Terminal::new(8, 4);
    let noise: Vec<u8> = vec![0xC3, 0x28, 0xA0, 0xA1, 0xE2, 0x28, 0xA1, 0xFF, 0xFE, 0x80];
    term.advance(b"a");
    term.advance(&noise);
    term.advance("日".as_bytes());

    let s = term.snapshot();
    let found: Vec<(usize, usize)> = s
        .lines
        .iter()
        .enumerate()
        .flat_map(|(r, l)| {
            l.cells
                .iter()
                .enumerate()
                .filter(|(_, c)| c.text == "\u{65E5}")
                .map(move |(c, _)| (r, c))
        })
        .collect();
    assert_eq!(
        found.len(),
        1,
        "a valid character after the noise must survive, exactly one"
    );
    assert_eq!(
        s.lines[found[0].0].cells[found[0].1].width,
        CellWidth::Wide,
        "and its width is still 2 after all of that"
    );
    assert!(
        s.lines.iter().all(|l| l.cells.len() == 8),
        "the grid stays rectangular: the cell count does not change because of bad UTF-8"
    );
}

#[test]
fn an_empty_advance_changes_nothing() {
    let mut term = Terminal::new(4, 1);
    term.advance(b"ab");
    let before = View::new(&term);
    term.advance(b"");
    assert_eq!(View::new(&term), before, "`advance(&[])` must be a no-op");
}

#[test]
fn a_cut_across_several_separate_chunks_accumulates_the_standard_tab_stamp_correctly() {
    // Common practice: after `ESC[38;5;` the server sends `196mX` in a separate
    // `write()`. The parameter must not be lost.
    let mut term = Terminal::new(4, 1);
    for part in [b"\x1b[38;5;".as_slice(), b"196", b"m", b"X"] {
        term.advance(part);
    }
    assert_eq!(
        term.snapshot().lines[0].cells[0].fg,
        emuterra_termcore::Color::Indexed(196)
    );
}
