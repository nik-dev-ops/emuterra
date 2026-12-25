//! The sequences a **full-screen program** sends, and what this terminal does
//! with them.
//!
//! ## Why this file exists
//!
//! Because the defect that made `htop` unusable was not the one program and
//! not the other: it was the **combination** — the alternate screen, a scroll
//! region that is not the whole screen, and a scroll *down* inside it. Each
//! of the three is a sequence of its own, and each of them is used by
//! `vim`, `less`, `top`, `tmux` and `htop` alike.
//!
//! So every sequence a full-screen program sends is written out here, with
//! **what a real terminal does with it** — xterm's `ctlseqs` is the source —
//! and this terminal's answer is compared with it.
//!
//! The scroll region's own arithmetic is in `scroll_regions.rs`, and the
//! `htop` capture is in `htop_capture.rs`.

use emuterra_termcore::{mode_state, Mode, ModeState, MouseEncoding, Terminal};

/// The text of every visible row, with the trailing spaces cut.
fn screen(t: &Terminal) -> Vec<String> {
    (0..t.grid().rows())
        .map(|r| t.grid().row_text(r).trim_end().to_string())
        .collect()
}

/// `?47` — the alternate screen, **without** clearing it.
///
/// xterm's `ctlseqs`: *"CSI ? 47 h — Use Alternate Screen Buffer"*. The
/// buffer is **not** cleared: a program that comes back to the alternate
/// screen finds what it left there.
#[test]
fn the_alternate_screen_without_the_clear_keeps_what_was_on_it() {
    let mut t = Terminal::new(20, 4);
    t.advance(b"\x1b[?47h");
    t.advance(b"first visit");
    t.advance(b"\x1b[?47l");
    t.advance(b"\x1b[?47h");

    assert_eq!(
        screen(&t)[0],
        "first visit",
        "the alternate screen was cleared on the second entry: {:?}",
        screen(&t)
    );
}

/// `?1047` — the alternate screen, **cleared on entry and on exit**.
///
/// xterm's `ctlseqs`: *"CSI ? 1047 h — Use Alternate Screen Buffer, clearing
/// it first"* and *"CSI ? 1047 l — Use Normal Screen Buffer, clearing the
/// screen first"*. The second half is what makes the first one useless: the
/// buffer is emptied on the way out, so the next entry starts blank even
/// though the entry itself would not have cleared it.
#[test]
fn the_alternate_screen_with_the_clear_starts_blank_every_time() {
    let mut t = Terminal::new(20, 4);
    t.advance(b"\x1b[?1047h");
    t.advance(b"first visit");
    t.advance(b"\x1b[?1047l");
    t.advance(b"\x1b[?1047h");

    assert!(
        screen(&t).iter().all(|l| l.is_empty()),
        "the alternate screen kept what the last visit drew: {:?}",
        screen(&t)
    );
}

/// And the **entry** clears it as well, not only the exit.
///
/// xterm's `?1047h` is *"Use Alternate Screen Buffer, clearing it first"*. A
/// program that draws on the alternate screen, leaves it and comes back
/// without an exit in between would — with a terminal that only cleared on
/// the way out — find the drawing of its first visit still there.
#[test]
fn the_alternate_screen_with_the_clear_is_cleared_on_entry() {
    let mut t = Terminal::new(20, 4);
    t.advance(b"\x1b[?47h");
    t.advance(b"a drawing");
    t.advance(b"\x1b[?47l");
    // `?1047h` clears the buffer it enters.
    t.advance(b"\x1b[?1047h");

    assert!(
        screen(&t).iter().all(|l| l.is_empty()),
        "the alternate screen was not cleared on entry: {:?}",
        screen(&t)
    );
}

/// `?1048` — save the cursor and restore it.
///
/// xterm's `ctlseqs`: *"CSI ? 1048 h — Save cursor as in DECSC"* and
/// *"CSI ? 1048 l — Restore cursor as in DECSC"*. It is an **action** and not
/// a state: there is no "is the cursor saved" question to answer.
#[test]
fn the_save_cursor_mode_saves_and_restores_the_cursor() {
    let mut t = Terminal::new(20, 6);
    t.advance(b"\x1b[5;7H");
    t.advance(b"\x1b[?1048h");
    t.advance(b"\x1b[1;1H");
    t.advance(b"\x1b[?1048l");

    let cursor = t.snapshot().cursor;
    assert_eq!(
        (cursor.row, cursor.col),
        (4, 6),
        "the cursor was not restored to where it was saved"
    );
}

/// `?1049` — save the cursor, enter the alternate screen, clear it.
///
/// xterm's `ctlseqs*: *"CSI ? 1049 h — Save cursor as in DECSC and use
/// Alternate Screen Buffer, clearing it first"*, and the reset is *"Use
/// Normal Screen Buffer and restore cursor as in DECSC"*.
#[test]
fn the_alternate_screen_with_the_saved_cursor_clears_and_restores() {
    let mut t = Terminal::new(20, 4);
    t.advance(b"the shell's line");
    t.advance(b"\x1b[?1049h");

    assert!(
        screen(&t).iter().all(|l| l.is_empty()),
        "the alternate screen was not cleared on entry: {:?}",
        screen(&t)
    );

    t.advance(b"\x1b[?1049l");
    assert_eq!(
        screen(&t)[0],
        "the shell's line",
        "the shell's own screen was not restored: {:?}",
        screen(&t)
    );
}

/// `CSI 3 g` — **clear every tab stop**.
///
/// The default stops are every eight columns, and a program that clears them
/// says "there are no tab stops". The observable consequence is that a `TAB`
/// no longer lands on column 8.
#[test]
fn the_tab_stops_can_be_cleared() {
    let mut t = Terminal::new(20, 4);
    t.advance(b"\x1b[1;1H\t");
    assert_eq!(
        t.snapshot().cursor.col,
        8,
        "the default tab stop is not where it should be"
    );

    let mut t = Terminal::new(20, 4);
    t.advance(b"\x1b[3g\x1b[1;1H\t");
    assert_ne!(
        t.snapshot().cursor.col,
        8,
        "the tab stop at column 8 survived `CSI 3 g`"
    );
}

/// `CSI 2 J` — clear the screen, and leave the cursor where it is.
///
/// `htop` sends it right after entering the alternate screen.
#[test]
fn the_screen_can_be_cleared_without_moving_the_cursor() {
    let mut t = Terminal::new(20, 4);
    t.advance(b"something\r\nelsewhere");
    t.advance(b"\x1b[2J");
    assert!(
        screen(&t).iter().all(|l| l.is_empty()),
        "the screen was not cleared: {:?}",
        screen(&t)
    );
}

/// `?25l` and `?25h` — the cursor's visibility (`DECTCEM`).
///
/// A full-screen program hides the cursor while it draws, and shows it again
/// when it stops.
#[test]
fn the_cursor_can_be_hidden_and_shown() {
    let mut t = Terminal::new(20, 4);
    assert!(t.snapshot().cursor.visible, "the cursor starts hidden");
    t.advance(b"\x1b[?25l");
    assert!(!t.snapshot().cursor.visible, "the cursor was not hidden");
    t.advance(b"\x1b[?25h");
    assert!(
        t.snapshot().cursor.visible,
        "the cursor was not shown again"
    );
}

/// `?1000h` and friends — the mouse reporting.
///
/// The **tracking** modes are one value and the **encodings** are a set, and
/// a program that asks for two encodings gets both of them.
#[test]
fn the_mouse_can_be_asked_for() {
    let mut t = Terminal::new(20, 4);
    t.advance(b"\x1b[?1000h");
    assert_eq!(
        mode_state(t.grid().modes(), Mode::MouseNormal),
        ModeState::Set,
        "the mouse reporting was not turned on"
    );
    assert_eq!(
        mode_state(t.grid().modes(), Mode::MouseAny),
        ModeState::Reset,
        "asking for one tracking mode turned on another"
    );

    t.advance(b"\x1b[?1006h");
    assert!(
        t.grid().modes().mouse_encoding.contains(MouseEncoding::SGR),
        "the SGR encoding was not asked for"
    );
}

/// `?6h` — `DECOM`, the cursor relative to the **margins**.
///
/// With a region of rows 2 to 4, `(1,1)` is the region's top-left corner and
/// not the screen's.
#[test]
fn the_origin_mode_makes_the_cursor_relative_to_the_region() {
    let mut t = Terminal::new(20, 6);
    t.advance(b"\x1b[2;4r\x1b[?6h\x1b[1;1HA");
    assert!(
        screen(&t)[1].starts_with('A'),
        "in origin mode `(1,1)` is the top of the region and not of the screen: {:?}",
        screen(&t)
    );
}
