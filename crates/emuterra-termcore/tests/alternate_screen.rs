//! The **alternate screen**, tested directly rather than only through fixtures.
//!
//! ## Why this file exists, given there are golden fixtures
//!
//! Because the golden fixtures **cannot see it**, and that was measured rather than
//! assumed. Two mutations of `Grid::set_alt_screen` were run against
//! `tests/golden_vt.rs`:
//!
//! ```text
//! entering the alternate screen does not clear it   ->  6 passed, 0 failed
//! the alternate screen never enters or leaves        ->  6 passed, 0 failed
//! the bottom row overwrites instead of scrolling     ->  3 fixture(s) differ
//! ```
//!
//! `vim`, `htop`, `tmux` and `less` all send `ESC[2J` immediately after
//! `ESC[?1049h`, so whatever the primary buffer held is discarded anyway and both
//! buffers end up identical. A golden file is a record of what a program drew; these
//! are the parts of the screen a program does not draw.
//!
//! So the property is tested where it lives — on the grid, with sequences written by
//! hand — and the gap is recorded here rather than papered over by keeping fixtures
//! that look like they cover it.

use emuterra_termcore::{Color, Snapshot, Terminal};

/// The text of every visible row, joined.
fn screen(t: &Terminal) -> Vec<String> {
    Snapshot::of(t.grid())
        .lines
        .iter()
        .map(|l| l.text().trim_end().to_string())
        .collect()
}

#[test]
fn entering_the_alternate_screen_hides_the_primary() {
    let mut t = Terminal::new(20, 4);
    t.advance(b"primary text\r\nsecond line");
    assert!(
        screen(&t)[0].starts_with("primary text"),
        "the setup is wrong: {:?}",
        screen(&t)
    );

    t.advance(b"\x1b[?1049h");
    assert!(
        screen(&t).iter().all(|l| l.is_empty()),
        "the alternate screen starts with the primary still showing: {:?}",
        screen(&t)
    );
}

#[test]
fn the_alternate_screen_does_not_ask_the_scrollback_to_grow() {
    // Already asserted by `scrollback.rs`, and repeated here because it is the same
    // property as "it is a different buffer": a program that draws on the alternate
    // screen and exits must not push its output into the user's history, or a full
    // screen program's last frame is what `PageUp` finds.
    let mut t = Terminal::new(20, 4);
    let before = t.grid().scrollback_len();
    t.advance(b"\x1b[?1049h");
    for i in 0..20 {
        t.advance(format!("line {i}\r\n").as_bytes());
    }
    t.advance(b"\x1b[?1049l");
    assert_eq!(
        t.grid().scrollback_len(),
        before,
        "the alternate screen's lines went into the scrollback"
    );
}

#[test]
fn leaving_the_alternate_screen_restores_what_was_there() {
    let mut t = Terminal::new(20, 4);
    t.advance(b"keep me\r\nand me");
    let primary = screen(&t);

    // `ESC[H` first: the cursor is wherever the **primary** left it — row 1, after
    // two lines of primary text — and an earlier version of this test wrote
    // "alternate" there and then asserted `screen(&t)[0] == "alternate"`, which failed
    // with an empty string. The behaviour was right and the expectation was wrong; a
    // test that does not control where it writes is also a test about the cursor.
    t.advance(b"\x1b[H");
    t.advance(b"\x1b[?1049h");
    t.advance(b"alternate\r\nother stuff");
    assert_eq!(
        screen(&t)[0],
        "alternate",
        "the alternate screen shows its own text"
    );

    t.advance(b"\x1b[?1049l");
    assert_eq!(
        screen(&t),
        primary,
        "leaving the alternate screen did not put the primary back"
    );
}

/// The **second** entry is blank, and this is the only way the clear-on-enter is
/// visible at all.
///
/// ## Why this test had to be added
///
/// A mutation of `set_alt_screen` — "do not blank `alt` when entering" — was run
/// against this file and **passed all seven tests**. The reason is that `alt` is
/// created blank in `Grid::new`, so on the *first* entry there is nothing to clear and
/// the mutation is invisible.
///
/// The difference only shows on the **second** visit, and it is a real one: a program
/// that enters, draws, leaves and re-enters — `less` paging out and back in, `tmux`
/// resizing — would find the previous visit's text still on screen.
#[test]
fn a_second_visit_to_the_alternate_screen_starts_blank() {
    let mut t = Terminal::new(20, 4);
    t.advance(b"\x1b[?1049h\x1b[Hfirst visit\r\nsecond row");
    t.advance(b"\x1b[?1049l");
    assert_eq!(
        screen(&t)[0],
        "",
        "the setup is wrong: leaving did not clear the visible screen"
    );

    t.advance(b"\x1b[?1049h");
    assert!(
        screen(&t).iter().all(|l| l.is_empty()),
        "the second visit still shows the first: {:?}. `ESC[?1049h` must blank the \
         alternate screen on **every** entry, not only the first — a program that \
         leaves and comes back finds its own last frame otherwise.",
        screen(&t)
    );

    t.advance(b"\x1b[?1049l");
    t.advance(b"\x1b[?1049h");
    assert!(
        screen(&t).iter().all(|l| l.is_empty()),
        "the third visit still shows the second: {:?}",
        screen(&t)
    );
}

#[test]
fn the_cursor_comes_back_too() {
    // The primary screen's cursor is where the shell left it, not where the
    // full-screen program left it. A terminal that restores the text and not the
    // cursor puts the shell's next prompt in the wrong place.
    let mut t = Terminal::new(20, 4);
    t.advance(b"abc");
    let primary_cursor = {
        let s = Snapshot::of(t.grid());
        (s.cursor.col, s.cursor.row, s.cursor.visible)
    };

    t.advance(b"\x1b[?1049h\r\n\r\n\r\nX");
    assert_ne!(
        (
            Snapshot::of(t.grid()).cursor.col,
            Snapshot::of(t.grid()).cursor.row
        ),
        (primary_cursor.0, primary_cursor.1),
        "the setup is wrong: the cursor did not move"
    );

    t.advance(b"\x1b[?1049l");
    let after = Snapshot::of(t.grid());
    assert_eq!(
        (after.cursor.col, after.cursor.row, after.cursor.visible),
        primary_cursor,
        "the cursor was left where the full-screen program put it"
    );
}

#[test]
fn a_second_enter_is_not_a_second_reset() {
    // `ESC[?1049h` twice in a row is what a program does when it redraws. The second
    // one must be a no-op, or the screen is cleared in the middle of a frame.
    let mut t = Terminal::new(20, 4);
    t.advance(b"\x1b[?1049hfirst");
    t.advance(b"\x1b[?1049h");
    assert_eq!(
        screen(&t)[0],
        "first",
        "a repeated ESC[?1049h wiped the screen: {:?}",
        screen(&t)
    );
}

#[test]
fn the_scroll_region_is_reset_on_both_edges() {
    // A program that sets a scroll region (`less` does) and then exits must not leave
    // the user's shell scrolling inside that region: every later line would scroll
    // the wrong part of the screen.
    let mut t = Terminal::new(20, 6);
    t.advance(b"\x1b[2;4r\x1b[?1049h");
    t.advance(b"\x1b[?1049l");
    t.advance(b"1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7\r\n8");
    let s = screen(&t);
    assert_eq!(
        s,
        vec!["3", "4", "5", "6", "7", "8"],
        "the region was not reset: with it still 2..4, rows 1..3 would have scrolled \
         and row 0 would still hold \"1\". Got {s:?}"
    );
}

#[test]
fn colours_do_not_leak_across_the_edge() {
    // The **pen** is one of the pieces of state a full-screen program changes, and
    // restoring the cells without restoring the pen means the shell's next prompt is
    // drawn in whatever colour the program last set.
    //
    // Two separate things are checked, because they are two separate pieces of state:
    // the cells of the primary screen, and the pen that writes over them afterwards.
    let mut t = Terminal::new(20, 4);
    t.advance(b"primary");
    let primary_cells: Vec<(String, Color)> = Snapshot::of(t.grid())
        .lines
        .iter()
        .flat_map(|l| l.cells.iter().map(|c| (c.text.clone(), c.fg)))
        .collect();

    t.advance(b"\x1b[?1049h\x1b[38;5;196mred");
    t.advance(b"\x1b[?1049l");

    assert_eq!(
        screen(&t)[0],
        "primary",
        "the primary screen is not back after leaving the alternate"
    );
    let after: Vec<(String, Color)> = Snapshot::of(t.grid())
        .lines
        .iter()
        .flat_map(|l| l.cells.iter().map(|c| (c.text.clone(), c.fg)))
        .collect();
    assert_eq!(
        after, primary_cells,
        "the primary's cells came back with different colours"
    );

    // And the pen: what the shell writes next must not inherit the program's colour.
    t.advance(b"!");
    let snap = Snapshot::of(t.grid());
    let cell = snap.lines[0]
        .cells
        .iter()
        .find(|c| c.text == "!")
        .expect("the character was written");
    assert_eq!(
        cell.fg,
        Color::Default,
        "the pen still held the alternate screen's colour: the shell's next \
         character would be drawn in the program's last colour"
    );
}
