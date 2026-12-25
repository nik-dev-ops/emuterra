//! The **scroll region** and the two scrolls that work inside it.
//!
//! ## Why this file exists
//!
//! Because `Grid::scroll_down` (`CSI n T`, `SD`) used to **panic**.
//!
//! ```text
//! thread 'main' panicked at crates/emuterra-termcore/src/grid.rs:2118:19:
//! removal index (is 39) should be < len (is 39)
//! ```
//!
//! The one-line reproduction is `ESC[?1049h` (the alternate screen) followed
//! by `ESC[4T` (`SD`, scroll the region down by four) on a 120×40 grid: the
//! alternate screen holds exactly 40 rows, and the old code removed at the
//! region's last row **once per row to scroll**, so the second removal asked
//! for an index the vector no longer had.
//!
//! `htop` sends exactly that (`ESC[23;39r` and then `ESC[4T`), so the defect
//! killed the session on a real full-screen program — and the panic is in the
//! grid, so everything the program had drawn was lost with it.
//!
//! ## The rule, in one place
//!
//! `SD` moves the region's content **down**: the region's last `n` rows go
//! and `n` blank rows arrive at the region's **top**. `SU` (`CSI n S`) is the
//! mirror: the region's **first** `n` rows go and the blanks arrive at the
//! region's **bottom**. The rows **below** the region do not move in either
//! case — the region is not the whole screen most of the time (`htop` sets
//! `ESC[29;39r` and then scrolls inside it).

use emuterra_termcore::Terminal;

/// The text of every visible row, with the trailing spaces cut.
fn screen(t: &Terminal) -> Vec<String> {
    (0..t.grid().rows())
        .map(|r| t.grid().row_text(r).trim_end().to_string())
        .collect()
}

/// Writes one label per row, so that every row can be told apart.
///
/// The labels are written **after** the alternate screen was entered, because
/// entering it clears it.
fn label_every_row(t: &mut Terminal) {
    for r in 1..=t.grid().rows() {
        t.advance(format!("\x1b[{r};1Hrow{r}").as_bytes());
    }
}

/// The one-line reproduction: the alternate screen and `ESC[4T`.
///
/// The expectation is written out by hand: the region's **last** four rows go
/// and four blank rows arrive at the region's **top**, so row 1 to row 4 are
/// blank and row 5 holds what row 1 held.
#[test]
fn a_scroll_down_in_the_alternate_screen_does_not_panic() {
    let mut t = Terminal::new(120, 40);
    t.advance(b"\x1b[?1049h");
    label_every_row(&mut t);

    // This is the line that panicked.
    t.advance(b"\x1b[4T");

    let rows = screen(&t);
    assert_eq!(
        rows[0..4],
        ["", "", "", ""],
        "the four blank rows did not arrive at the top of the region: {:?}",
        &rows[0..6]
    );
    assert_eq!(
        rows[4],
        "row1",
        "the region's content did not move down by four: {:?}",
        &rows[4..7]
    );
    assert_eq!(
        rows[39], "row36",
        "the region's last four rows did not go: the bottom row is {:?}",
        rows[39]
    );
}

/// The **same** operation, in a region that is not the whole screen.
///
/// `ESC[5;10r` is the region of rows 5 to 10 (1-based, inclusive). Scrolling
/// it down by two must move the content of those six rows down by two, leave
/// rows 1 to 4 and rows 11 to 40 exactly where they were, and put the blanks
/// at the region's top.
#[test]
fn a_region_scrolls_inside_itself_and_leaves_the_rest_alone() {
    let mut t = Terminal::new(40, 20);
    label_every_row(&mut t);
    let before = screen(&t);

    t.advance(b"\x1b[5;10r"); // rows 5..10
    t.advance(b"\x1b[2T"); // SD 2

    let rows = screen(&t);
    assert_eq!(
        &rows[0..4],
        &before[0..4],
        "the rows above the region moved: {:?}",
        &rows[0..4]
    );
    assert_eq!(
        &rows[4..6],
        ["", ""],
        "the blank rows did not arrive at the top of the region: {:?}",
        &rows[4..8]
    );
    assert_eq!(
        &rows[6..10],
        &before[4..8],
        "the region's content did not move down by two: {:?}",
        &rows[6..10]
    );
    assert_eq!(
        &rows[10..],
        &before[10..],
        "the rows below the region moved: {:?}",
        &rows[10..]
    );
}

/// `SU` is the mirror of `SD`, and the mirror is a **different** operation.
///
/// The region's **first** `n` rows go and the blanks arrive at the region's
/// **bottom**. Getting this wrong is what a scroll in the wrong direction
/// looks like, and an earlier version of `scroll_up` had it wrong (the
/// comment in `grid.rs` says so).
#[test]
fn a_scroll_up_moves_the_content_up_inside_the_region() {
    let mut t = Terminal::new(40, 20);
    label_every_row(&mut t);
    let before = screen(&t);

    t.advance(b"\x1b[5;10r"); // rows 5..10
    t.advance(b"\x1b[2S"); // SU 2

    let rows = screen(&t);
    assert_eq!(
        &rows[0..4],
        &before[0..4],
        "the rows above the region moved: {:?}",
        &rows[0..4]
    );
    assert_eq!(
        &rows[4..8],
        &before[6..10],
        "the region's content did not move up by two: {:?}",
        &rows[4..8]
    );
    assert_eq!(
        &rows[8..10],
        ["", ""],
        "the blank rows did not arrive at the bottom of the region: {:?}",
        &rows[4..10]
    );
    assert_eq!(
        &rows[10..],
        &before[10..],
        "the rows below the region moved: {:?}",
        &rows[10..]
    );
}

/// `IND` (`ESC D`) and `RI` (`ESC M`) scroll **inside** the region.
///
/// They are the two that a program uses to move the cursor without asking for
/// a scroll, and they inherit the region's bounds: at the region's bottom
/// `IND` scrolls the region up, at the region's top `RI` scrolls it down.
#[test]
fn the_index_and_the_reverse_index_scroll_inside_the_region() {
    let mut t = Terminal::new(40, 20);
    label_every_row(&mut t);
    let before = screen(&t);

    // `IND` at the region's **bottom** scrolls the region up.
    t.advance(b"\x1b[5;10r\x1b[10;1H\x1bD");
    let rows = screen(&t);
    assert_eq!(
        &rows[4..9],
        &before[5..10],
        "IND at the bottom of the region did not scroll it up: {:?}",
        &rows[4..10]
    );
    assert_eq!(
        rows[9], "",
        "IND did not leave a blank row at the bottom of the region: {:?}",
        rows[9]
    );
    assert_eq!(
        &rows[10..],
        &before[10..],
        "IND moved the rows below the region: {:?}",
        &rows[10..]
    );

    // `RI` at the region's **top** scrolls the region down.
    let mut t = Terminal::new(40, 20);
    label_every_row(&mut t);
    let before = screen(&t);
    t.advance(b"\x1b[5;10r\x1b[5;1H\x1bM");
    let rows = screen(&t);
    assert_eq!(
        rows[4],
        "",
        "RI at the top of the region did not scroll it down: {:?}",
        &rows[4..8]
    );
    assert_eq!(
        &rows[5..10],
        &before[4..9],
        "RI did not move the region's content down: {:?}",
        &rows[5..10]
    );
    assert_eq!(
        &rows[10..],
        &before[10..],
        "RI moved the rows below the region: {:?}",
        &rows[10..]
    );
}

/// A scroll of **more** rows than the region holds is clamped to the region.
///
/// The alternative is the panic this file is about: a program that asks for
/// more rows than there are must get the whole region emptied, and not an
/// index out of bounds.
#[test]
fn a_scroll_larger_than_the_region_empties_the_region_and_nothing_else() {
    let mut t = Terminal::new(40, 20);
    label_every_row(&mut t);
    let before = screen(&t);

    t.advance(b"\x1b[5;10r");
    t.advance(b"\x1b[99T");

    let rows = screen(&t);
    assert_eq!(
        &rows[4..10],
        ["", "", "", "", "", ""],
        "the region was not emptied: {:?}",
        &rows[4..10]
    );
    assert_eq!(
        &rows[0..4],
        &before[0..4],
        "the rows above the region moved: {:?}",
        &rows[0..4]
    );
    assert_eq!(
        &rows[10..],
        &before[10..],
        "the rows below the region moved: {:?}",
        &rows[10..]
    );
}

/// `DECSTBM` is **1-based** and inclusive, and `ESC[1;40r` on a 40-row grid is
/// the whole screen.
///
/// The two are the facts `htop` relies on: it sets `ESC[1;40r` first (the
/// whole screen) and then `ESC[23;39r` (a part of it).
#[test]
fn the_scroll_region_is_one_based_and_inclusive() {
    let mut t = Terminal::new(40, 20);
    label_every_row(&mut t);
    let before = screen(&t);

    // `ESC[1;20r` on a 20-row grid: the whole screen.
    t.advance(b"\x1b[1;20r");
    t.advance(b"\x1b[2T");
    let rows = screen(&t);
    assert_eq!(
        &rows[0..2],
        ["", ""],
        "the whole screen was not the region: {:?}",
        &rows[0..4]
    );
    assert_eq!(
        &rows[2..],
        &before[0..18],
        "the whole screen did not scroll down by two: {:?}",
        &rows[2..6]
    );
}

/// The region's bounds are **not** the screen's, and a scroll that reaches the
/// region's edge must not touch the rows below it.
///
/// This is the case `htop` runs into: it sets `ESC[29;39r` on a 40-row
/// screen and scrolls inside it, and the screen's last row is the footer
/// (`F1Help … F10Quit`), which has to stay where it is.
#[test]
fn a_region_that_stops_above_the_bottom_row_leaves_the_footer_alone() {
    let mut t = Terminal::new(40, 20);
    label_every_row(&mut t);
    t.advance(b"\x1b[20;1Hfooter");
    let before = screen(&t);

    t.advance(b"\x1b[15;18r"); // rows 15..18
    t.advance(b"\x1b[2T");

    let rows = screen(&t);
    assert_eq!(
        rows[19], "footer",
        "the row below the region was scrolled: {:?}",
        rows[19]
    );
    assert_eq!(
        &rows[0..14],
        &before[0..14],
        "the rows above the region moved: {:?}",
        &rows[0..14]
    );
}

/// `CSI 1 ; 0 r` asks for the **default** bottom margin, not row zero.
///
/// `DECSTBM` treats a zero parameter as the default, the same way the
/// private branch does through `param_or`. Subtracting one from a raw `0`
/// underflowed a `usize` and panicked in a debug build; a program can send
/// this in four bytes (CODE-B-8).
#[test]
fn a_zero_bottom_scroll_region_is_not_a_panic() {
    let mut t = Terminal::new(20, 5);
    t.advance(b"\x1b[1;0r");
    assert_eq!(
        t.scroll_region(),
        (0, 4),
        "a zero bottom is the default: the whole screen"
    );
}

/// Origin mode adds the scroll region's top to the requested row. A huge row
/// must saturate and clamp inside the region instead of overflowing `u16`
/// (CODE-B-8).
#[test]
fn a_large_cursor_row_in_origin_mode_is_clamped_not_a_panic() {
    let mut t = Terminal::new(20, 5);
    t.advance(b"\x1b[3;5r\x1b[?6h\x1b[65535;1H");
    let cursor = t.snapshot().cursor;
    assert_eq!(
        (cursor.row, cursor.col),
        (4, 0),
        "the cursor is clamped to the bottom of the origin-mode region"
    );
}
