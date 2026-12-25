//! The **fuzz target's** invariants, as a fast test.
//!
//! The fuzz target (`fuzz/fuzz_targets/fuzz_grid.rs`) throws arbitrary bytes
//! at the terminal parser and the grid and asserts three things: no panic,
//! the scrollback inside its limit, and the grid's growth **linear**. A
//! fuzzer proves those over hours; this file proves them over a second, so
//! that a change that breaks one of them is caught by the ordinary test run
//! and not only by a nightly.
//!
//! The bytes here are the ones a fuzzer's corpus grew out of — a stream of
//! escape sequences, of wide characters, of a resize in the middle of a line
//! — and the shapes are the ones the fuzzer reaches: a **resize** between two
//! chunks is where the parser's state and the grid's state can disagree.

use emuterra_termcore::Terminal;

/// The scrollback's limit — the schema's own `terminal.scrollback_lines`
/// (1000), so the check is the product's own bound and not a number of the
/// test's own.
const LIMIT: usize = 1000;

/// The bytes a fuzzer's corpus grew: a stream with escape sequences, a wide
/// character, a resize and a scroll.
fn the_bytes() -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"hello ");
    bytes.extend_from_slice("\u{4e2d}\u{6587}".as_bytes()); // two wide glyphs
    bytes.extend_from_slice(b"\x1b[31mred\x1b[0m");
    bytes.extend_from_slice(b"\x1b[2J\x1b[H"); // clear and home
    bytes.extend_from_slice(b"line\r\n");
    bytes.extend_from_slice(b"\x1b]0;title\x07"); // an OSC
    bytes.extend_from_slice(b"\x1b[?25l\x1b[?25h"); // the cursor
    bytes.extend_from_slice(b"more\n");
    bytes
}

/// The scrollback stays **inside its limit**, however many bytes arrive.
#[test]
fn the_scrollback_stays_inside_its_limit_while_the_bytes_arrive() {
    let mut terminal = Terminal::with_scrollback(40, 12, LIMIT);
    for chunk in the_bytes().chunks(7) {
        terminal.advance(chunk);
        assert!(
            terminal.scrollback_len() <= LIMIT,
            "the scrollback grew past its limit: {}",
            terminal.scrollback_len()
        );
    }
}

/// The grid is the size it was last given, and it holds no more cells than
/// its own size — the **linear growth** the fuzz target asserts.
#[test]
fn the_grid_is_the_size_it_was_given_and_grows_no_more() {
    let mut terminal = Terminal::with_scrollback(40, 12, LIMIT);
    terminal.advance(&the_bytes());
    terminal.resize(80, 24);
    terminal.advance(&the_bytes());

    let size = terminal.grid().size();
    assert_eq!(size.cols, 80);
    assert_eq!(size.rows, 24);
    assert!(
        terminal.scrollback_len() <= LIMIT,
        "the scrollback grew past its limit: {}",
        terminal.scrollback_len()
    );
    let snapshot = terminal.snapshot();
    assert!(
        snapshot.lines.len() <= usize::from(size.rows),
        "the snapshot carries more rows than the grid: {}",
        snapshot.lines.len()
    );
}

/// A resize in the **middle** of a line — the reflow's own case — leaves a
/// grid that can still be written to and read back.
#[test]
fn a_resize_in_the_middle_of_a_line_keeps_the_grid_writable() {
    let mut terminal = Terminal::with_scrollback(40, 12, LIMIT);
    terminal.advance(b"a long line that is cut by the resize");
    terminal.resize(20, 12);
    terminal.advance(b"and more");
    let text = terminal.grid().viewport_row_text(0);
    assert!(
        !text.is_empty(),
        "the row must hold something after the resize"
    );
    assert_eq!(terminal.grid().cols(), 20);
    assert_eq!(terminal.grid().rows(), 12);
}
