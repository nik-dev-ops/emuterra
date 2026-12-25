//! ## What this file proves
//!
//! 1. A copy that is **under** the limit is the same text as a copy with no
//!    limit at all — the bound changes nothing about the words.
//! 2. The walk **stops** when the size passes the limit, and it says **how
//!    many rows it read**: a bound that cannot be counted is a claim.
//! 3. The **HTML** is bounded by the same limit in **its own bytes** — the
//!    HTML is up to 60× the text.
//! 4. A selection that is **not valid** for the grid has **no** text, and it
//!    does not answer with other text.

use emuterra_termcore::html::selection_html_bounded;
use emuterra_termcore::palette::Palette;
use emuterra_termcore::selection::{Point, Selection, SelectionMode};
use emuterra_termcore::Terminal;

/// A terminal with `rows` lines of `text`, and the selection of all of them.
fn a_terminal_with(rows: usize, text: &str) -> (Terminal, Selection) {
    let mut term = Terminal::with_scrollback(200, 10, 80);
    for i in 0..rows {
        term.advance(format!("{text}-{i:04}\r\n").as_bytes());
    }
    let grid = term.grid();
    let first = grid.line_id_of(0);
    let last = grid.line_id_of(grid.scrollback_len() + grid.rows() as usize - 1);
    let selection = Selection::of(
        grid,
        Point::new(first, 0),
        Point::new(last, 5),
        SelectionMode::Stream,
    );
    (term, selection)
}

/// A copy that is **under** the limit is the same text as a copy with no
/// limit — the bound bounds the **work**, and nothing else.
#[test]
fn a_text_under_the_limit_is_the_same_text() {
    let (term, selection) = a_terminal_with(20, "row");
    let grid = term.grid();

    let bounded = selection.text_bounded(grid, 10_000);
    let whole = selection.text(grid);

    assert!(bounded.valid, "the selection is not valid for its own grid");
    assert!(!bounded.over_limit, "the text is under the limit");
    assert_eq!(
        bounded.text, whole,
        "the bounded walk and the whole walk disagree"
    );
    assert_eq!(bounded.bytes, whole.len(), "the bytes are the text's bytes");
    let rows = (selection.head.line.0 - selection.anchor.line.0 + 1) as usize;
    assert_eq!(
        bounded.rows_read, rows,
        "the walk did not read every row of the selection"
    );
}

/// The walk **stops** as soon as the size passes the limit, and it says how
/// many rows it read.
#[test]
fn the_walk_stops_when_the_size_passes_the_limit() {
    let (term, selection) = a_terminal_with(500, "row");
    let grid = term.grid();

    let bounded = selection.text_bounded(grid, 16);

    assert!(bounded.over_limit, "the limit was not passed");
    assert!(
        bounded.rows_read <= 8,
        "the walk read {} rows: the bound is on the work",
        bounded.rows_read
    );
    assert!(
        bounded.bytes > 16,
        "the text that was read is under the limit: {}",
        bounded.bytes
    );
}

/// The **HTML** is bounded by the **same** limit, in **its own bytes**.
///
/// The HTML of a row is longer than the row: every run of cells carries a
/// style, and the style is written out.
#[test]
fn the_html_is_bounded_by_the_same_limit() {
    let (term, selection) = a_terminal_with(500, "row");
    let grid = term.grid();
    let palette = Palette::default();

    let bounded = selection_html_bounded(grid, &selection, &palette, 64);

    assert!(bounded.over_limit, "the limit was not passed by the HTML");
    assert!(
        bounded.rows_read <= 8,
        "the walk read {} rows: the bound is on the work",
        bounded.rows_read
    );
    assert!(
        bounded.bytes > 64,
        "the HTML that was read is under the limit: {}",
        bounded.bytes
    );
}

/// A selection that is **not valid** for the grid has **no** text.
#[test]
fn an_invalid_selection_has_no_text() {
    let (term, selection) = a_terminal_with(4, "row");
    let stale = Selection::new(
        selection.anchor,
        selection.head,
        selection.mode,
        term.grid().reflow_epoch().wrapping_add(1),
    );

    let bounded = stale.text_bounded(term.grid(), 0);

    assert!(!bounded.valid, "a stale selection was valid");
    assert!(bounded.text.is_empty(), "a stale selection had text");
    assert_eq!(bounded.bytes, 0, "a stale selection had bytes");
    assert_eq!(bounded.rows_read, 0, "a stale selection read rows");
}
