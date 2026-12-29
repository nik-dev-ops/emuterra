//! ## What is being claimed
//!
//! A position in the history is an **index from the oldest line**, and the
//! index of a line **slides**: the limit trims the oldest line as output
//! arrives, and every line after it moves one place nearer the front. A
//! selection or a search match stored as an index therefore slides under
//! streaming output and ends up pointing at **other text** — the worst kind
//! of bug, because it looks right until the moment it is copied.
//!
//! The id is `dropped + the line's index from the oldest line`, where
//! `dropped` is the number of lines that have **ever** left the front of the
//! history. It never goes back, so:
//!
//! * a line that is still there keeps its id while other lines come and go;
//! * a line that was **trimmed** has an id below the first id, and the grid
//!   answers `None` for it;
//! * the **screen's** rows continue the history's numbering, so a row that
//!   scrolls off the screen into the history keeps the id it had on it.
//!
//! ## What an id does **not** survive
//!
//! A **width change** re-lays the rows: a logical line printed on three rows
//! is printed on five at a narrower width, so the ids of the rows after it
//! move. The grid therefore carries an **epoch** that is bumped by every
//! re-lay, and a selection or a set of matches taken under another epoch is
//! **dropped** rather than applied to text that has moved. The tests below
//! measure that too — the epoch is the part that says "this id is not
//! to be used any more".

use emuterra_termcore::{Grid, Limits, LineId, Terminal};

/// The text of the line with that id, without its trailing blanks.
fn text_of(grid: &Grid, id: LineId) -> Option<String> {
    grid.line(id)
        .map(|line| line.text(line.visible(grid.cols())).trim_end().to_string())
}

#[test]
fn the_screen_rows_continue_the_history_numbering() {
    let mut term = Terminal::with_scrollback(10, 2, 100);
    term.advance(b"a\r\nb\r\n");

    let grid = term.grid();
    assert_eq!(
        grid.scrollback_len(),
        1,
        "one line went into the history; the other is on the screen"
    );
    assert_eq!(
        grid.first_line_id(),
        LineId(0),
        "the first line the terminal has is numbered from zero"
    );
    assert_eq!(
        text_of(grid, grid.line_id_of(0)).as_deref(),
        Some("a"),
        "the history's oldest line"
    );
    assert_eq!(
        text_of(grid, grid.line_id_of(1)).as_deref(),
        Some("b"),
        "the screen's first row continues the history's numbering — it is the \
         next number, not a number of its own"
    );
}

#[test]
fn a_line_keeps_its_id_when_it_scrolls_off_the_screen_into_the_history() {
    let mut term = Terminal::with_scrollback(10, 2, 100);
    term.advance(b"aaa\r\n");
    let id = term.grid().line_id_of(0);
    assert_eq!(
        text_of(term.grid(), id).as_deref(),
        Some("aaa"),
        "the row on the screen"
    );

    // One more line: the first row scrolls off the top and into the history.
    term.advance(b"bbb\r\n");
    assert_eq!(
        term.grid().scrollback_len(),
        1,
        "the row that scrolled off is in the history now"
    );
    assert_eq!(
        text_of(term.grid(), id).as_deref(),
        Some("aaa"),
        "the line kept its id when it went into the history: an id is a \
         property of the line, not of the place the line happens to be"
    );
}

#[test]
fn an_id_names_the_same_text_after_more_output() {
    let mut term = Terminal::with_scrollback(10, 2, 3);
    term.advance(b"aaa\r\nbbb\r\nccc\r\n");
    let id = term.grid().line_id_of(1);
    assert_eq!(
        text_of(term.grid(), id).as_deref(),
        Some("bbb"),
        "the second line of the history"
    );

    // More output: the limit trims the oldest line, and every line after it
    // moves one place nearer the front. An **index** slides here; an id
    // does not.
    term.advance(b"ddd\r\neee\r\n");
    let grid = term.grid();
    assert_eq!(
        text_of(grid, id).as_deref(),
        Some("bbb"),
        "the id still names the same text after more output"
    );
    assert_eq!(
        text_of(grid, grid.line_id_of(1)).as_deref(),
        Some("ccc"),
        "the index did slide — this is what the id is for"
    );
}

#[test]
fn a_trimmed_line_answers_none() {
    let mut term = Terminal::with_scrollback(10, 2, 3);
    term.advance(b"aaa\r\nbbb\r\nccc\r\n");
    let id = term.grid().line_id_of(0);
    assert_eq!(
        text_of(term.grid(), id).as_deref(),
        Some("aaa"),
        "the line is there to begin with"
    );

    term.advance(b"ddd\r\neee\r\n");
    let grid = term.grid();
    assert!(
        grid.line(id).is_none(),
        "the line was trimmed: the grid says so instead of answering with \
         another line's text"
    );
    assert_eq!(
        grid.first_line_id(),
        LineId(1),
        "the first id moved past the line that went"
    );
    assert!(
        id < grid.first_line_id(),
        "the id of a trimmed line is below the first id there is"
    );
}

#[test]
fn clear_scrollback_moves_the_first_id_past_every_old_line() {
    let mut term = Terminal::with_scrollback(10, 2, 100);
    term.advance(b"a\r\nb\r\nc\r\n");
    let first = term.grid().first_line_id();
    let history_len = term.grid().scrollback_len();
    let screen_id = term.grid().line_id_of(history_len);
    assert!(history_len > 0, "there is a history to clear");

    let gone = term.grid_mut().clear_scrollback();
    let grid = term.grid();
    assert_eq!(gone, history_len, "the clear reports how many lines went");
    assert_eq!(
        grid.first_line_id(),
        LineId(gone as u64),
        "the first id moved past every old line"
    );
    assert!(
        grid.first_line_id() > first,
        "the first id only ever moves forward"
    );
    assert_eq!(
        grid.line_id_of(grid.scrollback_len()),
        screen_id,
        "the screen's rows keep their ids across a clear: the lines that went \
         were older than they are"
    );
}

#[test]
fn a_line_pulled_back_by_a_narrowing_resize_keeps_its_id() {
    // A line that is 50 columns wide on a 40-column screen is two rows; on a
    // 20-column screen it is three, and the third goes into the history.
    // Widening brings it back.
    //
    // (The **narrowing** is what pushes the row into the history and the
    // **widening** is what pulls it back; the two steps below say which is
    // which.)
    let mut term = Terminal::new(40, 2);
    let long = "A".repeat(50);
    term.advance(long.as_bytes());
    assert_eq!(
        term.grid().scrollback_len(),
        0,
        "nothing has gone into the history yet"
    );
    let epoch_before = term.grid().reflow_epoch();

    // Narrow: the line becomes three rows and one of them overflows into
    // the history.
    term.grid_mut().resize(20, 2);
    assert_eq!(
        term.grid().scrollback_len(),
        1,
        "the narrowing pushed a row into the history"
    );
    let ids_after_the_narrowing = (0..2)
        .map(|row| term.grid().line_id_of(term.grid().scrollback_len() + row))
        .collect::<Vec<_>>();
    assert!(
        term.grid().reflow_epoch() != epoch_before,
        "a width change moves the epoch: the rows are not the rows they were"
    );

    // Widen back: the row is pulled out of the history and the line is whole
    // again.
    term.grid_mut().resize(40, 2);
    let grid = term.grid();
    assert_eq!(grid.scrollback_len(), 0, "the row came back to the screen");
    let ids_after_the_widening = (0..2)
        .map(|row| grid.line_id_of(grid.scrollback_len() + row))
        .collect::<Vec<_>>();
    assert_ne!(ids_after_the_widening, ids_after_the_narrowing);
    assert_eq!(
        ids_after_the_widening,
        [LineId(0), LineId(1)],
        "the history is empty again and nothing was trimmed, so the screen's \
         rows are numbered from the oldest line, as before the narrowing"
    );
    assert_eq!(
        grid.row_text(0).trim_end(),
        "A".repeat(40),
        "the text is whole again — the first row of the logical line"
    );
    assert_eq!(
        grid.row_text(1).trim_end(),
        "A".repeat(10),
        "and the rest of it"
    );
    assert!(
        grid.reflow_epoch() != epoch_before,
        "the epoch moved twice, so an id taken before the resize must not be \
         used: the rows were re-laid"
    );
}

#[test]
fn a_trimmed_line_out_of_a_block_answers_none() {
    // The history's oldest lines live in **compressed blocks** once there are
    // more of them than the hot area holds, and the limit cuts into a block
    // before it cuts into the plain rows. The counter has to move on that
    // path too, or the ids of the lines after the block slide.
    let limits = Limits {
        scrollback: 4,
        scrollback_hot_lines: 2,
        scrollback_block_lines: 2,
        scrollback_memory_lines: 100,
        ..Limits::default()
    };
    let mut term = Terminal::with_limits(10, 2, limits);
    term.advance(b"aaa\r\nbbb\r\nccc\r\nddd\r\neee\r\nfff\r\n");
    let first = term.grid().first_line_id();
    assert!(
        term.grid().scrollback_len() > 2,
        "the history holds more than the hot area, so there is a block"
    );

    term.advance(b"ggg\r\nhhh\r\n");
    let grid = term.grid();
    assert!(
        grid.first_line_id() > first,
        "the limit cut the oldest lines, and the first id moved past them"
    );
    assert!(
        grid.line(first).is_none(),
        "the line that was trimmed out of the block answers nothing"
    );
}

#[test]
fn a_width_change_bumps_the_epoch() {
    let mut term = Terminal::new(10, 3);
    let before = term.grid().reflow_epoch();
    term.grid_mut().resize(20, 3);
    assert_ne!(
        term.grid().reflow_epoch(),
        before,
        "a width change re-lays the rows, so the epoch moves"
    );
}

#[test]
fn a_height_only_resize_keeps_the_epoch() {
    let mut term = Terminal::new(10, 3);
    let before = term.grid().reflow_epoch();
    term.grid_mut().resize(10, 5);
    assert_eq!(
        term.grid().reflow_epoch(),
        before,
        "a height change moves no row: the rows are still the rows they were"
    );
}
