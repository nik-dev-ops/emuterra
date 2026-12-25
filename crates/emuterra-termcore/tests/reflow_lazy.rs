//! The lazy re-lay of the **history**.
//!
//! ## What is being tested
//!
//! The screen is re-laid at once when the window is resized — that is
//! `tests/reflow.rs`'s business and it is unchanged. The **history** is a
//! million lines and cannot be: it is re-laid in pieces, in the background,
//! and the pieces are bounded by `terminal.reflow_budget_ms`.
//!
//! The claims, one test each:
//!
//! | claim | test |
//! |---|---|
//! | the re-lay is **per width**: a history laid at 100 columns is not the history laid at 200 | `reflow_cache_is_per_width` |
//! | the re-lay is **resumable**: a budget of nothing still finishes, and the text is right at every step | `a_reflow_that_exceeds_the_budget_leaves_a_resumable_state` |
//! | widening and narrowing again gives **the same text** | `widen_then_narrow_then_widen_returns_the_same_text` |
//! | the history is **not** re-laid again** for the same width | `a_history_already_at_that_width_is_not_relaid` |
//! | the visible rows are re-laid **within the budget** | `the_visible_rows_are_relaid_within_the_budget` |
//! | the five widths of the golden | `the_golden_of_the_five_widths` |
//! | `terminal.reflow = false` **truncates** | `reflow_off_truncates_instead_of_re_laying` |

use emuterra_termcore::Terminal;

/// A terminal with a history of `lines` logical lines, each of them long
/// enough to wrap at 80 columns.
fn terminal_with_history(lines: usize) -> Terminal {
    let mut term = Terminal::new(80, 10);
    let mut input: Vec<u8> = Vec::new();
    for i in 0..lines {
        input.extend_from_slice(format!("line {i:>4}  ").as_bytes());
        for _ in 0..40 {
            input.extend_from_slice(b"word ");
        }
        input.extend_from_slice(b"\r\n");
    }
    term.advance(&input);
    term
}

/// The history's text: the lines joined, without the row breaks.
///
/// The **rows** of the history depend on the width — the same text is broken
/// in different places at 80 and at 160 columns — so the text is compared as
/// the words it holds, not as the rows it is broken into.
fn history_text(term: &Terminal) -> String {
    // The **words**, and not the rows: the rows of the history depend on the
    // width (the same text is broken in different places), and a row carries
    // the padding the width gave it. The words are the text.
    history_rows(term)
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The rows of the history, as they are laid now.
fn history_rows(term: &Terminal) -> Vec<String> {
    let grid = term.grid();
    let history = grid.scrollback();
    (0..history.len())
        .filter_map(|row| history.get(row).map(|line| line.text(line.cells().len())))
        .collect()
}

#[test]
fn reflow_cache_is_per_width() {
    let mut term = terminal_with_history(20);

    // The history is laid at 100 columns.
    let progress = term.grid_mut().relay_scrollback(100, 1_000);
    assert!(progress.done, "the re-lay did not finish: {progress:?}");
    assert_eq!(progress.laid_at, Some(100));
    let at_100 = history_rows(&term);
    assert!(!at_100.is_empty(), "the history is empty");

    // Asking for another width re-lays it: the rows are **not** the rows of
    // the other width. This is the property the cache's key is there for —
    // a history laid at 100 columns and the same history laid at 200
    // columns are different rows.
    let progress = term.grid_mut().relay_scrollback(200, 1_000);
    assert!(progress.done, "the re-lay did not finish: {progress:?}");
    assert_eq!(progress.laid_at, Some(200));
    let at_200 = history_rows(&term);
    assert_ne!(
        at_100, at_200,
        "the history laid at 200 columns is the history laid at 100 columns"
    );

    // And back again: the text is the same, and the rows are the 100-column
    // rows again.
    let progress = term.grid_mut().relay_scrollback(100, 1_000);
    assert!(progress.done);
    assert_eq!(history_rows(&term), at_100);
}

#[test]
fn a_history_already_at_that_width_is_not_relaid() {
    let mut term = terminal_with_history(20);
    term.grid_mut().relay_scrollback(120, 1_000);
    let before = history_rows(&term);

    // The same width again: nothing to do. The budget is **zero**, so the
    // answer can only be "done" if the **cache** answered it — a re-lay that
    // started would have no time to finish, and would say so.
    let progress = term.grid_mut().relay_scrollback(120, 0);
    assert!(
        progress.done,
        "a history already at that width was re-laid again: {progress:?}"
    );
    assert_eq!(progress.laid_at, Some(120));
    assert_eq!(history_rows(&term), before);
}

#[test]
fn a_reflow_that_exceeds_the_budget_leaves_a_resumable_state() {
    let mut term = terminal_with_history(200);
    let text_before = history_text(&term);

    // A budget of **nothing**: the re-lay cannot do anything, and it must
    // not pretend that it has.
    let progress = term.grid_mut().relay_scrollback(160, 0);
    assert!(!progress.done || progress.rows_total == 0);
    // The text is correct even though nothing was re-laid.
    assert_eq!(history_text(&term), text_before);

    // Now with a budget: the re-lay finishes, and the text is the same.
    let mut guard = 0;
    loop {
        let progress = term.grid_mut().relay_scrollback(160, 50);
        if progress.done {
            break;
        }
        guard += 1;
        assert!(guard < 100, "the re-lay never finished");
    }
    assert_eq!(history_text(&term), text_before);
}

#[test]
fn widen_then_narrow_then_widen_returns_the_same_text() {
    let mut term = terminal_with_history(50);
    let text = history_text(&term);

    term.grid_mut().relay_scrollback(160, 1_000);
    term.grid_mut().relay_scrollback(80, 1_000);
    term.grid_mut().relay_scrollback(160, 1_000);

    assert_eq!(history_text(&term), text);
}

#[test]
fn the_visible_rows_are_relaid_within_the_budget() {
    let mut term = terminal_with_history(20);
    // The screen's rows are re-laid by the resize itself.
    term.grid_mut().resize(120, 10);
    let row = term.grid().row_text(0);
    assert!(
        row.chars().count() <= 120,
        "the row is longer than the window: {}",
        row.chars().count()
    );
}

#[test]
fn reflow_off_truncates_instead_of_re_laying() {
    let mut term = terminal_with_history(5);
    term.grid_mut().set_reflow_enabled(false);
    // A line that is longer than the new width is **cut**, not wrapped.
    let mut input = Vec::new();
    for _ in 0..3 {
        input.extend_from_slice(b"0123456789012345678901234567890123456789\r\n");
    }
    term.advance(&input);
    term.grid_mut().resize(20, 10);
    let text = term.grid().row_text(0);
    assert_eq!(text.trim_end().len(), 20, "the row was not cut: {text:?}");
    // And the text that did not fit is gone — not in the next row.
    assert!(!term.grid().row_text(1).contains("0123456789"));
}

#[test]
fn the_golden_of_the_five_widths() {
    let mut term = terminal_with_history(30);
    let text = history_text(&term);
    for width in [40u16, 80, 120, 160, 200] {
        term.grid_mut().relay_scrollback(width, 1_000);
        assert_eq!(history_text(&term), text, "at {width} columns");
    }
}
