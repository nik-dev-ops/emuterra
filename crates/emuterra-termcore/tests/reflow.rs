//! This test covers the mechanics; the scheduling is not in this crate and
//! `resize` deliberately does **not** interrupt.

use emuterra_termcore::{CellWidth, Terminal};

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

/// A wide character that does not fit in the last column **moves to the next row
/// and leaves a space behind it** — that is what every real terminal does, and it
/// is the only way to avoid a half glyph. The space is part of the screen image,
/// not a mistake: that is exactly why the content cannot be compared byte by
/// byte across widths when a row contains CJK, and why
/// `every_width_gives_the_same_logical_text` therefore uses only ASCII.
#[test]
fn a_wide_character_that_does_not_fit_moves_to_the_next_row_and_leaves_a_space() {
    let mut term = t(6, 6);
    fill(&mut term, "\u{4E2D}\u{6587}x");
    term.resize(3, 6);
    assert_eq!(
        logical_text(&term),
        "\u{4E2D} \u{6587}x",
        "the first character stays, the second moves to the next row, the space is \
         expected"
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
