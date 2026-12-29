//! This test covers the mechanics; the scheduling is not in this crate and
//! `resize` deliberately does **not** interrupt.

use emuterra_termcore::{CellWidth, Limits, Terminal};

fn t(cols: u16, rows: u16) -> Terminal {
    Terminal::new(cols, rows)
}

/// The logical text of the screen: rows are merged while `wrapped` is the same,
/// so the result is independent of the width.
///
/// Three rules, and all three matter:
///
/// * **trimmed with `trim_end`, not the middle row.** A row that continues ends
///   with spaces that are part of the content (`ab      cd` at width 10 becomes
///   `ab ` + `   ` + `  c` + `d` at width 3). Trimming the spaces off every row
///   would change the number of spaces and the invariant would fail — and it
///   would fail on an implication that was actually correct.
/// * **trimmed over the whole row, not per row.** A row without a continuation
///   is a new row and gets a `\n`.
/// * **trailing empty rows are dropped.** They are not content; counting them
///   would depend on how tall the screen happened to be at the moment.
fn logical_text(term: &Terminal) -> String {
    let mut groups: Vec<String> = Vec::new();
    let mut current = String::new();
    for row in &term.snapshot().lines {
        current.push_str(&row.text());
        if !row.wrapped {
            groups.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        groups.push(current);
    }
    while groups.last().is_some_and(|g| g.trim().is_empty()) {
        groups.pop();
    }
    groups
        .iter()
        .map(|g| g.trim_end())
        .collect::<Vec<_>>()
        .join("\n")
}

fn fill(term: &mut Terminal, text: &str) {
    term.advance(text.as_bytes());
    term.advance(b"\x1b[H");
}

#[test]
fn a_narrow_grid_separates_wrapped_rows_without_losing_text() {
    let mut term = t(4, 4);
    fill(&mut term, "abcdefghij");
    assert_eq!(term.snapshot().lines.len(), 4);
    let s = &term.snapshot().lines;
    assert!(s[0].wrapped, "the first row continues");
    assert!(s[1].wrapped, "the second continues");
    assert!(
        !s[2].wrapped,
        "the last row of the group does **not** have a continuation — otherwise the \
         group would merge with the empty rows below and the reflow would pull them \
         into the content"
    );

    term.resize(5, 4);
    assert_eq!(
        logical_text(&term),
        "abcdefghij",
        "the text survives the introduction of a wrap"
    );
}

#[test]
fn a_wider_grid_merges_wrapped_rows() {
    let mut term = t(4, 4);
    fill(&mut term, "abcdefghij");
    term.resize(10, 4);
    let s = logical_text(&term);
    assert_eq!(s, "abcdefghij", "10 columns fit in one row");
    let empties = term
        .snapshot()
        .lines
        .iter()
        .filter(|l| l.text().trim().is_empty())
        .count();
    assert_eq!(
        empties, 3,
        "the three rows below stay empty and must not vanish"
    );
}

#[test]
fn text_before_the_composed_wrap_does_not_merge_randomly() {
    let mut term = t(8, 4);
    fill(&mut term, "alpha\r\nbeta");
    term.resize(4, 4);
    let s = logical_text(&term);
    assert_eq!(
        s, "alpha\nbeta",
        "a row that does **not** continue (`\\r\\n`) must not merge with the next"
    );
}

/// **A space the program printed at the wrap point survives a resize.**
///
/// The defect this file exists for: `Line::content()` stops at the last cell
/// that carries a character, and a **space** does not look like one — so a row
/// that ends with a space gave the space up, and the re-laid line came out as
/// `abcdefghiX` instead of `abcdefghi X`.
///
/// Two words became one, and nothing said so. The window was resized — which
/// happens every time it opens, because the shell is started at one size and
/// the window is another — and the text a person reads changed underneath it.
///
/// The space is at the **wrap point** because that is where a space lands when
/// a line is exactly as long as the row: the tenth character of
/// `abcdefghi X` is a space, and it is the last cell of the first row.
#[test]
fn a_space_printed_at_the_wrap_point_survives_a_resize() {
    let mut term = t(10, 5);
    fill(&mut term, "abcdefghi X");
    assert_eq!(
        term.row_text(0),
        "abcdefghi ",
        "the space is on the screen before the resize"
    );

    term.resize(20, 5);
    assert_eq!(
        term.row_text(0).trim_end(),
        "abcdefghi X",
        "the space between `i` and `X` is content, not padding: the window was \\
         resized and the text a person reads must not change"
    );
}

/// **The same space survives a narrowing and a widening again.**
///
/// The other direction, because the reflow runs both ways and the two are not
/// the same code: a narrowing re-lays the line at the narrower width, and the
/// widening afterwards takes it back out of the scrollback.
///
/// The text is compared as the **logical** text — the rows joined — because at
/// width 6 the line is spread over three rows and the first of them holds
/// `abcdef`.
#[test]
fn a_space_printed_at_the_wrap_point_survives_a_narrowing_and_a_widening() {
    let mut term = t(10, 5);
    fill(&mut term, "abcdefghi X");
    term.resize(6, 5);
    assert_eq!(
        content(&term),
        "abcdefghi X",
        "the space survived the narrowing"
    );
    term.resize(20, 5);
    assert_eq!(content(&term), "abcdefghi X", "and the widening");
}

/// **A line of many words keeps every space, at every width.**
///
/// The one above is a single space at a single wrap point; this one is the
/// shape the defect had in the world: a log line of ordinary English, written
/// at a width where it **wraps** and the wrap lands on a space — which is where
/// a space lands whenever a line is written a word at a time.
///
/// The width is **27** because that is the width at which the space after
/// `refused,` is the last cell of the first row. The reference is the text
/// **as it was written**, and every width must give the same text back: a
/// space that disappears on the way is a word that runs into the next one.
#[test]
fn a_line_of_words_keeps_every_space_at_every_width() {
    let source = "error: connection refused, retrying in 5 seconds";
    let mut term = t(27, 8);
    fill(&mut term, source);
    assert_eq!(content(&term), source, "the text as it was written");
    for width in [12u16, 18, 27, 31, 40, 55] {
        let mut candidate = t(27, 8);
        fill(&mut candidate, source);
        candidate.resize(width, 8);
        assert_eq!(
            content(&candidate),
            source,
            "width {width} changed the text"
        );
    }
}

#[test]
fn every_width_gives_the_same_logical_text() {
    // Only ASCII and only rows that do **not** continue. Two things would
    // otherwise break the invariant, and both are real, not a test error:
    //
    // * a **tab** expands depending on the width (`ab\tcd` is 8 spaces at width
    //   10 and 1 space at width 3), so the content deliberately depends on the
    //   window width;
    // * a **wide character** that does not fit in the last column moves to the
    //   next row and leaves a space behind it — see the separate test below.
    let source = "ab cd efGH\r\nsecond line here";
    let mut term = t(10, 16);
    fill(&mut term, source);
    let reference = content(&term);

    for width in [3u16, 4, 7, 11, 19, 40] {
        let mut candidate = t(10, 16);
        fill(&mut candidate, source);
        candidate.resize(width, 16);
        assert_eq!(
            content(&candidate),
            reference,
            "width {width} changed the content"
        );
        assert_eq!(
            candidate.snapshot().lines.len(),
            16,
            "the height does not change when the width changes"
        );
    }
    assert_eq!(
        reference, "ab cd efGH\nsecond line here",
        "the reference width of 10 returns the content as it was written"
    );
}

/// The same invariant as `logical_text`, but **without** the `\n` — "no
/// character changed and none disappeared".
/// The new rows that arose from wrapping must not be counted as content.
fn content(term: &Terminal) -> String {
    let mut group = String::new();
    let mut out: Vec<String> = Vec::new();
    for row in &term.snapshot().lines {
        group.push_str(&row.text());
        if !row.wrapped {
            out.push(group.trim_end().to_string());
            group.clear();
        }
    }
    if !group.is_empty() {
        out.push(group.trim_end().to_string());
    }
    while out.last().is_some_and(|g| g.trim().is_empty()) {
        out.pop();
    }
    out.join("\n")
}

/// A wide character is never split: when it does not fit, the whole of it moves
/// to the next row and the column it leaves is not part of the line.
#[test]
fn a_wide_character_that_does_not_fit_moves_to_the_next_row_and_adds_no_space() {
    let mut term = t(6, 6);
    fill(&mut term, "\u{4E2D}\u{6587}x");
    term.resize(3, 6);
    assert_eq!(
        logical_text(&term),
        "\u{4E2D}\u{6587}x",
        "the second character moves to the next row, and the column it left is not text"
    );

    // The invariant the renderer actually checks while drawing: a cell marked as
    // a continuation **must** have a wide cell immediately to its left. Without
    // this, a half glyph is written over a character belonging to the neighbour
    // and shows up in the golden image as a smudge nobody can explain.
    let mut violations: Vec<String> = Vec::new();
    for (r, row) in term.snapshot().lines.iter().enumerate() {
        for (c, cell) in row.cells.iter().enumerate() {
            if cell.width != CellWidth::Continuation {
                continue;
            }
            if c == 0 {
                violations.push(format!(
                    "row {r} column {c}: a continuation with no cell to its left"
                ));
            } else if row.cells[c - 1].width != CellWidth::Wide {
                violations.push(format!(
                    "row {r} column {c}: a continuation after a cell that is not wide"
                ));
            }
        }
    }
    assert!(violations.is_empty(), "{violations:?}");
}

/// A width change on the alternate screen cuts its rows at the new width and
/// never leaves a wide cell without its continuation at the right edge
/// (CODE-B-13).
#[test]
fn a_width_change_on_the_alternate_screen_does_not_leave_a_wide_cell_without_its_continuation() {
    let mut term = t(4, 2);
    term.advance(b"\x1b[?1049hab\xe6\x97\xa5"); // a, b, 日 (wide at cols 2-3)
    let before_scrollback = term.scrollback_len();
    term.resize(3, 2);

    let line = &term.snapshot().lines[0];
    assert!(
        !line
            .cells
            .last()
            .is_some_and(|c| c.width == CellWidth::Wide),
        "the wide glyph at the right edge lost its continuation: {:?}",
        line.cells
    );
    for (col, cell) in line.cells.iter().enumerate() {
        match cell.width {
            CellWidth::Continuation => assert!(
                col > 0 && line.cells[col - 1].width == CellWidth::Wide,
                "continuation at {col} has no wide cell to its left: {:?}",
                line.cells
            ),
            CellWidth::Wide => assert!(
                line.cells
                    .get(col + 1)
                    .is_some_and(|c| c.width == CellWidth::Continuation),
                "wide cell at {col} has no continuation: {:?}",
                line.cells
            ),
            CellWidth::Normal => {}
        }
    }
    assert_eq!(
        term.scrollback_len(),
        before_scrollback,
        "an alternate-screen width change pushed rows into the scrollback"
    );
}

#[test]
fn a_height_change_moves_the_screen_and_scrollback_keeps_what_fell_out() {
    let mut term = t(4, 4);
    term.advance(b"r0\r\nr1\r\nr2\r\nr3");
    term.resize(4, 2);
    assert_eq!(term.snapshot().lines.len(), 2, "two rows on screen");
    assert_eq!(
        term.scrollback_len(),
        2,
        "the two rows are in the scrollback, not erased"
    );
    assert_eq!(term.scrollback_text(), "r0\nr1");

    term.resize(4, 4);
    assert_eq!(term.snapshot().lines.len(), 4);
    assert_eq!(
        term.snapshot().lines[3].text().trim(),
        "",
        "widening the height adds empty rows and does not overwrite the content"
    );
}

#[test]
fn resize_returns_a_report_of_the_work_done() {
    // Without a number, "interrupted after 8 ms" is a sentence with no
    // executable shape.
    let mut term = t(4, 4);
    fill(&mut term, "abcdefghijkl");
    let report = term.resize(11, 4);
    assert_eq!(report.merging_wrap_groups, 1, "one group was merged");
    assert_eq!(report.truncated_lines, 0, "widening cannot truncate");
}

#[test]
fn narrowing_reports_the_rows_that_do_not_fit_on_screen() {
    // A height of 2 matters: 12 cells at width 3 are **four** rows, and there is
    // room on screen for two. `truncated_lines` counts the rows that really
    // went into the scrollback, not the rows that were only shortened at
    // display time — the first number is measurable, the second depends on the
    // window width at the moment of reading.
    let mut term = t(8, 2);
    fill(&mut term, "abcdefghijkl");
    let report = term.resize(3, 2);
    assert_eq!(
        report.truncated_lines, 2,
        "two rows do not fit on a screen of height 2"
    );
    assert_eq!(
        term.scrollback_len(),
        2,
        "they went into the scrollback, they were not erased"
    );

    let back = term.resize(8, 2);
    assert_eq!(
        back.restored_from_scrollback, 2,
        "widening brings them back"
    );
    assert_eq!(
        term.scrollback_len(),
        0,
        "after bringing them back the scrollback is empty"
    );
    assert_eq!(
        content(&term),
        "abcdefghijkl",
        "the content is whole, not shortened"
    );
}

#[test]
fn resize_to_the_same_dimensions_changes_nothing() {
    let mut term = t(5, 3);
    fill(&mut term, "hello world");
    let before = logical_text(&term);
    let report = term.resize(5, 3);
    assert_eq!(
        logical_text(&term),
        before,
        "resize to the same dimensions is a no-op"
    );
    assert_eq!(report.merging_wrap_groups, 0);
    assert_eq!(report.truncated_lines, 0);
}

#[test]
fn the_cursor_stays_in_the_grid_after_resize() {
    let mut term = t(6, 3);
    term.advance(b"\x1b[3;6H");
    term.resize(2, 3);
    let c = term.snapshot().cursor;
    assert!(
        c.col < 2,
        "the cursor stayed at column {} outside the 2-column grid",
        c.col
    );
    assert!(c.row < 3);
}

/// `count` numbered lines, `l00` onwards, with the cursor after the last one.
fn numbered(term: &mut Terminal, count: usize) {
    let text: Vec<String> = (0..count).map(|i| format!("l{i:02}")).collect();
    term.advance(text.join("\r\n").as_bytes());
}

/// The history and the screen together, one line per row, trailing blanks dropped.
fn everything(term: &Terminal) -> String {
    let screen: Vec<String> = (0..term.grid().rows())
        .map(|r| term.row_text(r).trim_end().to_string())
        .collect();
    format!("{}\n{}", term.scrollback_text(), screen.join("\n"))
        .trim()
        .to_string()
}

#[test]
fn shrinking_behind_the_alternate_screen_keeps_the_shells_rows() {
    let mut term = t(20, 20);
    numbered(&mut term, 19);
    let before = everything(&term);

    term.advance(b"\x1b[?1049h");
    term.advance(b"full screen program");
    term.resize(20, 10);
    term.advance(b"\x1b[?1049l");

    assert_eq!(everything(&term), before);
    assert!(
        !term.scrollback_text().contains("full screen"),
        "the alternate screen's rows are never kept"
    );
}

#[test]
fn narrowing_behind_the_alternate_screen_keeps_the_shells_rows() {
    let mut term = t(8, 2);
    term.advance(b"abcdefghijkl");

    term.advance(b"\x1b[?1049h");
    term.resize(3, 2);
    term.advance(b"\x1b[?1049l");

    let kept = everything(&term).replace('\n', "");
    for piece in ["abc", "def", "ghi", "jkl"] {
        assert!(kept.contains(piece), "{piece} is gone: {kept:?}");
    }
}

#[test]
fn the_shells_saved_cursor_follows_its_text_through_a_shrink() {
    let mut term = t(20, 20);
    numbered(&mut term, 19);

    term.advance(b"\x1b[?1049h");
    term.resize(20, 10);
    term.advance(b"\x1b[?1049l");

    let cursor = term.snapshot().cursor;
    assert_eq!(term.row_text(cursor.row).trim_end(), "l18");
    assert_eq!(cursor.col, 3);
}

#[test]
fn the_shells_saved_cursor_follows_its_text_through_a_narrowing() {
    let mut term = t(8, 8);
    term.advance(b"abcdefgh\r\n$ ");

    term.advance(b"\x1b[?1049h");
    term.resize(4, 8);
    term.advance(b"\x1b[?1049l");

    let cursor = term.snapshot().cursor;
    assert_eq!(term.row_text(cursor.row).trim_end(), "$");
    assert_eq!(cursor.col, 2);
}

#[test]
fn a_cursor_saved_by_the_full_screen_program_leaves_the_shells_alone() {
    let mut term = t(20, 6);
    term.advance(b"one\r\ntwo");

    term.advance(b"\x1b[?1049h\x1b[5;9H\x1b7\x1b[H\x1b8\x1b[?1049l");

    let cursor = term.snapshot().cursor;
    assert_eq!((cursor.row, cursor.col), (1, 3));
}

#[test]
fn a_shrink_behind_the_alternate_screen_does_not_move_its_pictures_or_selection() {
    let mut term = t(20, 8);
    numbered(&mut term, 8);
    term.advance(b"\x1b[?1049h");
    let total = term.grid().scrolled_total();
    let epoch = term.grid().reflow_epoch();

    term.resize(20, 4);

    assert_eq!(
        term.grid().scrolled_total(),
        total,
        "pictures are anchored to this count, and no alternate row moved"
    );
    assert_ne!(
        term.grid().reflow_epoch(),
        epoch,
        "the alternate rows have new ids, so a selection over them is dropped"
    );
}

#[test]
fn shrinking_drops_the_blank_rows_below_the_cursor_first() {
    let mut term = t(20, 40);
    term.advance(b"one\r\ntwo\r\n$ ");

    term.resize(20, 20);

    assert_eq!(term.scrollback_len(), 0, "nothing had to leave the screen");
    assert_eq!(term.row_text(2).trim_end(), "$");
    let cursor = term.snapshot().cursor;
    assert_eq!((cursor.row, cursor.col), (2, 2));
}

#[test]
fn the_cursor_moves_up_with_the_rows_that_go_to_the_history() {
    let mut term = t(20, 10);
    numbered(&mut term, 10);
    term.advance(b"\x1b[7;3H");

    term.resize(20, 6);

    assert_eq!(term.scrollback_text(), "l00\nl01\nl02\nl03");
    let cursor = term.snapshot().cursor;
    assert_eq!(term.row_text(cursor.row).trim_end(), "l06");
    assert_eq!(cursor.col, 2);
}

#[test]
fn text_below_the_cursor_is_kept_when_the_screen_shrinks() {
    let mut term = t(20, 10);
    term.advance(b"l00\r\nl01\r\nl02\r\nl03\r\nl04\r\nl05\x1b[1;1H\x1b[B\x1b[B\x1b[B");

    term.resize(20, 4);

    assert_eq!(everything(&term), "l00\nl01\nl02\nl03\nl04\nl05");
    assert_eq!(term.scrollback_text(), "l00\nl01");
    let cursor = term.snapshot().cursor;
    assert_eq!(term.row_text(cursor.row).trim_end(), "l03");
}

#[test]
fn a_coloured_blank_row_is_not_dropped_as_empty() {
    let mut term = t(10, 6);
    term.advance(b"a\x1b[6;1H\x1b[44m\x1b[K\x1b[0m\x1b[2;1H");

    term.resize(10, 5);

    assert_eq!(term.scrollback_text(), "a", "the bar at the bottom stays");
}

#[test]
fn the_saved_cursor_moves_up_with_its_text() {
    let mut term = t(20, 10);
    numbered(&mut term, 10);
    term.advance(b"\x1b[8;2H\x1b7\x1b[10;1H");

    term.resize(20, 6);
    term.advance(b"\x1b8");

    let cursor = term.snapshot().cursor;
    assert_eq!(term.row_text(cursor.row).trim_end(), "l07");
}

/// Every logical line of the history and the screen: rows are joined while they
/// say they continue, trailing blanks and trailing empty lines dropped.
fn logical_lines(term: &Terminal) -> Vec<String> {
    let grid = term.grid();
    let total = grid.scrollback_len() + usize::from(grid.rows());
    let mut lines = Vec::new();
    let mut current = String::new();
    for index in 0..total {
        let row = grid.line(grid.line_id_of(index)).expect("a row in range");
        for cell in row.cells() {
            if !cell.is_continuation() {
                current.push(cell.ch());
            }
        }
        if !row.is_wrapped() {
            lines.push(std::mem::take(&mut current).trim_end().to_string());
        }
    }
    lines.push(current.trim_end().to_string());
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

/// The text of the cursor's logical line up to the cursor, and how many logical
/// lines precede it.
fn up_to_the_cursor(term: &Terminal) -> (usize, String) {
    let grid = term.grid();
    let cursor = grid.cursor();
    let at = grid.scrollback_len() + usize::from(cursor.row);
    let stop = usize::from(cursor.col) + usize::from(grid.pending_wrap());
    let (mut number, mut text) = (0, String::new());
    for index in 0..=at {
        let row = grid.line(grid.line_id_of(index)).expect("a row in range");
        let limit = if index == at { stop } else { usize::MAX };
        for cell in row.cells().iter().take(limit) {
            if !cell.is_continuation() {
                text.push(cell.ch());
            }
        }
        if index < at && !row.is_wrapped() {
            number += 1;
            text.clear();
        }
    }
    (number, text.trim_end().to_string())
}

#[test]
fn narrowing_keeps_the_newest_text_on_screen_and_the_history_in_order() {
    let mut term = t(8, 3);
    term.advance(b"oldold11\r\nnewnew22\r\n$ ");

    term.resize(4, 3);

    assert_eq!(term.scrollback_text(), "oldo\nld11");
    assert_eq!(logical_lines(&term), ["oldold11", "newnew22", "$"]);
    let cursor = term.grid().cursor();
    assert_eq!((cursor.row, cursor.col), (2, 2));
}

#[test]
fn a_pending_wrap_follows_its_character() {
    let mut term = t(4, 3);
    term.advance(b"abcd");

    term.resize(8, 3);
    assert_eq!(up_to_the_cursor(&term), (0, "abcd".to_string()));
    assert_eq!(term.grid().cursor().col, 4);

    term.resize(2, 3);
    assert_eq!(up_to_the_cursor(&term), (0, "abcd".to_string()));
    assert!(term.grid().pending_wrap());
}

#[test]
fn widening_never_pushes_the_newest_rows_out() {
    let mut term = t(8, 3);
    term.advance(b"aaaaaaaabbbbbbbb\r\ncccc\r\n$ ");
    let before = logical_lines(&term);

    term.resize(4, 3);
    term.resize(16, 3);

    assert_eq!(logical_lines(&term), before);
    assert_eq!(term.row_text(2).trim_end(), "$");
}

#[test]
fn a_wide_character_moved_to_the_next_row_adds_no_space() {
    let mut term = t(8, 4);
    term.advance("abc\u{65e5}\u{672c}".as_bytes());
    let before = logical_lines(&term);

    for width in [4, 6, 5, 8] {
        term.resize(width, 4);
        assert_eq!(logical_lines(&term), before, "width {width}");
    }
}

#[test]
fn a_cleared_screen_is_not_joined_to_the_history_by_a_resize() {
    let mut term = t(4, 2);
    term.advance(b"abcdefghij\x1b[2J\x1b[Hnew");

    term.resize(20, 2);

    assert!(
        logical_lines(&term).iter().any(|l| l == "new"),
        "{:?}",
        logical_lines(&term)
    );
}

#[test]
fn pictures_are_dropped_when_their_rows_move_and_kept_when_they_do_not() {
    let mut term = t(8, 4);
    term.advance(b"one\r\ntwo");
    let epoch = term.grid().image_epoch();
    term.resize(12, 4);
    assert_eq!(term.grid().image_epoch(), epoch, "no row moved");

    term.advance(b"\r\nabcdefghijkl\r\nx");
    term.resize(4, 4);
    assert_ne!(term.grid().image_epoch(), epoch);
}

/// Random text and random resizes lose nothing, reorder nothing and keep the
/// cursor on its character, whatever the history is stored as.
#[test]
fn any_sequence_of_resizes_keeps_the_text_and_the_cursor() {
    for seed in [
        1u64, 2, 3, 5, 8, 13, 21, 34, 55, 89, 144, 233, 377, 610, 987, 1597,
    ] {
        let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut next = move |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let limits = Limits {
            scrollback: 0,
            scrollback_hot_lines: 1 + next(6) as usize,
            scrollback_block_lines: 1 + next(5) as usize,
            ..Limits::default()
        };
        let mut term = Terminal::with_limits(2 + next(20) as u16, 1 + next(8) as u16, limits);
        for _ in 0..next(12) {
            for _ in 0..next(50) {
                let c = match next(12) {
                    0 => ' ',
                    1 => '\u{65e5}',
                    n => char::from(b'a' + n as u8),
                };
                term.advance(c.to_string().as_bytes());
            }
            term.advance(b"\r\n");
        }
        term.advance(b"user$ ");
        let text = logical_lines(&term);
        let cursor = up_to_the_cursor(&term);

        for step in 0..30 {
            let full_screen = next(4) == 0;
            if full_screen {
                term.advance(b"\x1b[?1049h");
            }
            for _ in 0..1 + next(3) {
                term.resize(2 + next(29) as u16, 1 + next(12) as u16);
                if next(3) == 0 {
                    let width = term.grid().cols();
                    term.grid_mut().relay_scrollback(width, 0);
                }
                if next(3) == 0 {
                    let width = term.grid().cols();
                    term.grid_mut().relay_scrollback(width, 1000);
                }
            }
            if full_screen {
                term.advance(b"\x1b[?1049l");
            }
            let width = term.grid().cols();
            term.grid_mut().relay_scrollback(width, 1000);
            assert_eq!(logical_lines(&term), text, "seed {seed} step {step}");
            assert_eq!(up_to_the_cursor(&term), cursor, "seed {seed} step {step}");
        }
    }
}

#[test]
fn a_saved_cursor_can_be_restored_more_than_once() {
    for (save, restore) in [("\x1b7", "\x1b8"), ("\x1b[s", "\x1b[u")] {
        let mut term = t(20, 6);
        term.advance(format!("\x1b[3;5H{save}\x1b[H{restore}\x1b[H{restore}").as_bytes());
        let cursor = term.grid().cursor();
        assert_eq!((cursor.row, cursor.col), (2, 4), "{save:?}");
    }
}

#[test]
fn restoring_without_a_save_goes_home_with_default_attributes() {
    for restore in ["\x1b8", "\x1b[u"] {
        let mut term = t(20, 6);
        term.advance(format!("\x1b[3;5H\x1b[31;1m{restore}x").as_bytes());
        assert_eq!(term.row_text(0).trim_end(), "x", "{restore:?}");
        let plain = t(20, 6).grid().style();
        assert_eq!(term.grid().style(), plain);
    }
}

#[test]
fn leaving_an_alternate_screen_that_was_never_entered_leaves_the_cursor() {
    let mut term = t(20, 6);
    term.advance(b"\x1b[3;5H\x1b[?1049l");
    let cursor = term.grid().cursor();
    assert_eq!((cursor.row, cursor.col), (2, 4));
}

#[test]
fn re_laying_history_that_was_already_read_loses_no_row() {
    let limits = Limits {
        scrollback: 0,
        scrollback_hot_lines: 1,
        scrollback_block_lines: 4,
        ..Limits::default()
    };
    let mut term = Terminal::with_limits(12, 2, limits);
    for i in 0..12 {
        term.advance(format!("line-{i:02}-abcd\r\n").as_bytes());
    }
    let before = logical_lines(&term);

    term.resize(5, 2);
    assert_eq!(logical_lines(&term), before, "read before the re-lay");
    term.grid_mut().relay_scrollback(5, 1000);

    assert_eq!(logical_lines(&term), before);
}

/// A 20x4 screen of three lines and a prompt, on a host that repaints.
fn on_a_repainting_host() -> Terminal {
    let mut term = t(20, 4);
    term.grid_mut().set_host_repaints(true);
    term.advance(b"one-0123456789\r\ntwo-0123456789\r\nthree-012345678\r\n$ ");
    term
}

/// What the console sends after a resize: home, the rows it holds, the rest
/// erased, the cursor.
fn repaint(term: &mut Terminal, rows: &[&str], cursor: (u16, u16)) {
    let mut bytes = String::from("\x1b[?25l\x1b[H");
    for row in 0..usize::from(term.grid().rows()) {
        if row > 0 {
            bytes.push_str("\r\n");
        }
        let text = rows.get(row).copied().unwrap_or("");
        bytes.push_str(text);
        // A full row is not followed by an erase, which would take its last
        // character.
        if text.len() < usize::from(term.grid().cols()) {
            bytes.push_str("\x1b[K");
        }
    }
    bytes.push_str(&format!("\x1b[{};{}H\x1b[?25h", cursor.0 + 1, cursor.1 + 1));
    term.advance(bytes.as_bytes());
}

#[test]
fn a_repaint_after_widening_overwrites_no_history() {
    let mut term = on_a_repainting_host();
    let before = logical_lines(&term);

    term.resize(10, 4);
    // At ten columns the console holds the last four rows.
    repaint(&mut term, &["6789", "three-0123", "45678", "$ "], (3, 2));
    assert_eq!(logical_lines(&term), before, "narrowed");

    term.resize(20, 4);
    repaint(&mut term, &["6789", "three-012345678", "$ "], (2, 2));
    assert_eq!(logical_lines(&term), before, "widened");
}

#[test]
fn a_repainting_host_gets_no_row_back_from_the_history() {
    let mut term = on_a_repainting_host();
    term.resize(10, 4);
    let history = term.scrollback_text();

    let report = term.resize(40, 12);

    assert_eq!(report.restored_from_scrollback, 0);
    assert_eq!(term.scrollback_text(), history);
    let screen: Vec<String> = (0..3)
        .map(|r| term.row_text(r).trim_end().to_string())
        .collect();
    assert_eq!(screen, ["6789", "three-012345678", "$"]);
    let cursor = term.grid().cursor();
    assert_eq!((cursor.row, cursor.col), (2, 2));
}

/// The console re-lays the shell's screen once, when the full-screen program
/// ends, from the size it had when the program started.
#[test]
fn a_repainting_host_re_lays_the_shells_screen_once_after_the_full_screen() {
    let mut term = on_a_repainting_host();
    term.advance(b"\x1b[?1049h");
    term.resize(12, 4);
    term.resize(9, 4);

    term.advance(b"\x1b[?1049l");

    // From twenty columns to nine directly: each line takes two rows, and the
    // last four rows of the seven stay.
    let screen: Vec<String> = (0..4)
        .map(|r| term.row_text(r).trim_end().to_string())
        .collect();
    assert_eq!(screen, ["56789", "three-012", "345678", "$"]);
    let cursor = term.grid().cursor();
    assert_eq!((cursor.row, cursor.col), (3, 2));
}
