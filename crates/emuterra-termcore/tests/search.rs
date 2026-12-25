//! The search engine and its rules.
//!
//! Every test here is a **rule**, written as what a person searching a
//! terminal expects — not as what the code does:
//!
//! * three occurrences in one row are **three** matches (the row-level search
//!   the window had before found one);
//! * a match that straddles a wrap is **one** match;
//! * the **newest** match comes first;
//! * one step reads **at most** the rows it was given, and the search stops at
//!   its cap;
//! * a literal is a literal, a bad pattern is the crate's own message, and the
//!   alternate screen is searched **alone**.

use emuterra_termcore::{
    search::{JOIN_BYTES_PER_STEP, MATCHES_PER_STEP, SCAN_BYTES_PER_STEP_MAX},
    Limits, Line, Scrollback, ScrollbackConfig, SearchQuery, Searcher, Terminal, TerminalConfig,
};

/// A terminal of the given size.
fn terminal(cols: u16, rows: u16) -> Terminal {
    Terminal::new(cols, rows)
}

/// A query for a literal, case-insensitive.
fn literal(pattern: &str) -> SearchQuery {
    SearchQuery {
        pattern: pattern.to_string(),
        ..SearchQuery::default()
    }
}

/// Searches everything the terminal holds and returns the matches.
fn search(term: &Terminal, pattern: &str) -> Vec<emuterra_termcore::Match> {
    let compiled = literal(pattern).compile().expect("the pattern compiles");
    let mut searcher = Searcher::new(term.grid(), compiled, 100_000);
    searcher.step(term.grid(), 100_000);
    searcher.matches().to_vec()
}

// ------------------------------------------------------------- the rules ----

#[test]
fn three_matches_in_one_row_are_three_matches() {
    let mut term = terminal(40, 3);
    term.advance(b"error error error\r\n");

    let matches = search(&term, "error");

    assert_eq!(
        matches.len(),
        3,
        "a row that holds the needle three times holds three matches — the \
         old row-level search found one"
    );
    // The three are at columns 0, 6 and 12.
    let columns: Vec<u16> = matches.iter().map(|m| m.start.col).collect();
    assert_eq!(columns, vec![0, 6, 12]);
}

#[test]
fn a_match_across_a_wrap_is_found() {
    let mut term = terminal(10, 3);
    // Eleven characters at a width of ten: the row fills up and the text
    // continues in the next one.
    term.advance(b"abcdefghijkl");

    let matches = search(&term, "ijkl");

    assert_eq!(matches.len(), 1, "the match is one, not two");
    let m = matches[0];
    assert_eq!(m.start.col, 8, "it begins in the first row");
    assert_eq!(m.end.col, 2, "and ends in the second one, after `kl`");
    assert_eq!(
        m.start.line.0 + 1,
        m.end.line.0,
        "the two ends are in two different rows — the row it wraps across"
    );
}

// --------------------------------------- the columns of a match ----

/// **A match inside a continuation row is at the columns it really has.**
///
/// A logical line that is longer than the width is **joined** before the
/// pattern is applied, and the bytes of the joined text are the bytes of the
/// **rows** — so the place of a byte in a continuation row is found by taking
/// the row's own offset off the byte. A match whose columns were taken from
/// the joined text without the offset was found at the **end** of the row: the
/// needle was in the row and the highlight was not on it.
#[test]
fn a_match_inside_a_continuation_row_is_at_its_own_columns() {
    let mut term = terminal(10, 3);
    // Sixteen characters at a width of ten: the first row holds ten of them
    // and the second one holds the six that continue it.
    term.advance(b"abcdefghijklmnop");

    let matches = search(&term, "lm");

    assert_eq!(matches.len(), 1, "the needle is in the continuation row");
    let m = matches[0];
    assert_eq!(m.start.col, 1, "the needle begins at the second column");
    assert_eq!(m.end.col, 3, "and it ends after the third one");
    assert_eq!(
        m.start.line, m.end.line,
        "both ends of the match are in the same row"
    );
    let line = term.grid().line(m.start.line).expect("the line is there");
    assert_eq!(
        line.text(line.visible(term.grid().cols())).trim_end(),
        "klmnop",
        "the match is on the continuation row — the row the line continues in"
    );
}

/// **A match that ends before the last cell of its row ends where it should.**
///
/// The end of a match is the place **after** its last character, and that
/// place is a column of the row the match is in — not the end of the row.
#[test]
fn a_match_that_ends_before_the_last_cell_of_its_row_ends_there() {
    let mut term = terminal(10, 3);
    term.advance(b"abcdefghijklmnop");

    let matches = search(&term, "kl");

    assert_eq!(matches.len(), 1, "the needle is in the continuation row");
    let m = matches[0];
    assert_eq!(m.start.col, 0, "the needle begins at the first column");
    assert_eq!(
        m.end.col, 2,
        "and it ends after the second one — the row is longer than the match"
    );
}

/// **A match after a wide character is at its own columns.**
///
/// A wide character takes **two columns** and more than one byte, so the
/// bytes of a row and the columns of a row are not the same numbers — and
/// the place of a byte is still the column the character is drawn in.
#[test]
fn a_match_after_a_wide_character_is_at_its_own_columns() {
    let mut term = terminal(10, 3);
    // The first row fills the width; the second one begins with a wide
    // character, which takes two columns and three bytes.
    term.advance(b"0123456789\xe5\xad\x97abcdefg");

    let matches = search(&term, "cd");

    assert_eq!(matches.len(), 1, "the needle is in the continuation row");
    let m = matches[0];
    assert_eq!(
        m.start.col, 4,
        "the wide character took two columns, so the needle begins at the fourth"
    );
    assert_eq!(m.end.col, 6, "and it ends after the sixth one");
}

// ------------------------------------- a very long logical line ----

/// A terminal with **one** very long logical line: `rows` rows of `width`
/// columns, with a needle in the middle of every row and nowhere else.
fn one_long_line(width: u16, rows: usize) -> Terminal {
    let half = (width as usize - 1) / 2;
    let mut row = "x".repeat(half);
    row.push('|');
    row.push_str(&"x".repeat(width as usize - 1 - half));
    long_line_of(width, rows, &row)
}

/// A terminal with **one** very long logical line of `rows` rows, every row
/// the same text.
fn long_line_of(width: u16, rows: usize, row: &str) -> Terminal {
    let mut term = Terminal::new(width, 24);
    let mut text = String::new();
    for _ in 0..rows {
        text.push_str(row);
    }
    term.advance(text.as_bytes());
    term
}

/// **The work of one step is bounded, whatever the length of the line.**
///
/// A logical line is joined before the pattern is applied, and a join of a
/// hundred thousand bytes is a step of a hundred thousand bytes: the window
/// reads one block of rows per frame, and a frame that costs a hundred
/// thousand bytes is a frame the window does not come back from. The same
/// holds for the **matches**: a line with a needle in every few bytes has
/// thousands of them, and each is a place that has to be found.
///
/// The engine's bounds are the two constants: the bytes one step joins and the
/// matches one step turns into places. The results are **exact** — every
/// needle is found, at its own column.
#[test]
fn the_work_of_one_step_is_bounded_on_a_very_long_logical_line() {
    let term = one_long_line(80, 2_000);
    let compiled = literal("|").compile().expect("the pattern compiles");
    let mut searcher = Searcher::new(term.grid(), compiled, 100_000);

    let mut steps = 0usize;
    while !searcher.done() {
        let before = searcher.matches().len();
        let progress = searcher.step(term.grid(), 1_000);
        let added = searcher.matches().len() - before;
        assert!(
            added <= MATCHES_PER_STEP,
            "one step turns at most {MATCHES_PER_STEP} matches into places — it \
             turned {added}"
        );
        assert!(
            progress.bytes_joined <= JOIN_BYTES_PER_STEP,
            "one step joins at most {JOIN_BYTES_PER_STEP} bytes of a logical \
             line — it joined {}",
            progress.bytes_joined
        );
        steps += 1;
        assert!(steps < 10_000, "the search must end");
    }

    assert_eq!(
        searcher.matches().len(),
        2_000,
        "every row's needle is found — the bound is on the work, not on the \
         results"
    );
    for m in searcher.matches() {
        assert_eq!(
            m.start.col, 39,
            "the needle is in the middle of its row, and the match is on it"
        );
        assert_eq!(m.end.col, 40);
    }
}

/// **A match that straddles the wrap is still found in a long line.**
///
/// The line is joined in pieces and the matches are found a few at a time, and
/// a match that crosses the **boundary between two rows** is still **one**
/// match: it begins in the row the line came from and ends in the next one.
#[test]
fn a_match_across_a_wrap_in_a_long_line_is_found() {
    let term = long_line_of(10, 500, "abcdefghij");
    let compiled = literal("ja").compile().expect("the pattern compiles");
    let mut searcher = Searcher::new(term.grid(), compiled, 100_000);

    let mut steps = 0usize;
    while !searcher.done() {
        searcher.step(term.grid(), 100);
        steps += 1;
        assert!(steps < 10_000, "the search must end");
    }

    assert_eq!(
        searcher.matches().len(),
        499,
        "every row boundary of the line is a match"
    );
    for m in searcher.matches() {
        assert_eq!(m.start.col, 9, "the needle begins at the last column");
        assert_eq!(m.end.col, 1, "and ends in the next row");
        assert_eq!(
            m.start.line.0 + 1,
            m.end.line.0,
            "the two ends are in two rows — the wrap the match crosses"
        );
    }
}

/// **A search that reads the history to its last line ends.**
///
/// The history's ids are counted down as the rows are read, and the walk can
/// end **exactly** at the oldest line: the id below it is not a line, and the
/// search must end there instead of counting under it.
#[test]
fn a_search_that_reads_the_history_to_its_last_line_ends() {
    let mut term = terminal(20, 3);
    let mut text = String::new();
    for i in 0..50 {
        text.push_str(&format!("line {i}\r\n"));
    }
    term.advance(text.as_bytes());

    let history = term.grid().scrollback_len();
    let compiled = literal("line").compile().expect("the pattern compiles");
    let mut searcher = Searcher::new(term.grid(), compiled, 100_000);
    // The step reads the screen and then the whole history — and the walk
    // ends exactly at the oldest line.
    let progress = searcher.step(term.grid(), term.grid().rows() as usize + history);

    assert!(progress.done, "the search ends at the oldest line");
    assert_eq!(
        searcher.matches().len(),
        50,
        "every line of the history is searched"
    );
}

#[test]
fn the_newest_match_comes_first() {
    let mut term = terminal(20, 2);
    // Two lines: the first one scrolls into the history, the second one stays
    // on the screen.
    term.advance(b"hit one\r\nhit two\r\n");

    let matches = search(&term, "hit");

    assert_eq!(matches.len(), 2, "both lines hold the needle");
    assert!(
        matches[0].start.line > matches[1].start.line,
        "the newer line comes first: {:?} then {:?}",
        matches[0],
        matches[1]
    );
}

#[test]
fn one_step_reads_no_more_than_the_block() {
    let mut term = terminal(20, 3);
    let mut text = String::new();
    for i in 0..200 {
        text.push_str(&format!("line {i}\r\n"));
    }
    term.advance(text.as_bytes());

    let compiled = literal("line").compile().expect("the pattern compiles");
    let mut searcher = Searcher::new(term.grid(), compiled, 100_000);

    let progress = searcher.step(term.grid(), 10);

    assert_eq!(
        progress.rows_read, 10,
        "one step reads the rows it was given and no more"
    );
    assert!(
        !progress.done,
        "and the search is not over — there is more text to read"
    );
}

#[test]
fn the_search_stops_at_the_cap() {
    let mut term = terminal(20, 3);
    let mut text = String::new();
    for i in 0..200 {
        text.push_str(&format!("line {i}\r\n"));
    }
    term.advance(text.as_bytes());

    let compiled = literal("line").compile().expect("the pattern compiles");
    let mut searcher = Searcher::new(term.grid(), compiled, 5);

    let progress = searcher.step(term.grid(), 1000);

    assert_eq!(progress.rows_read, 5, "the cap is the number of rows read");
    assert!(progress.done, "and the search is over");
    let again = searcher.step(term.grid(), 1000);
    assert_eq!(again.rows_read, 5, "a second step reads nothing more");
    assert_eq!(again.matches_so_far, progress.matches_so_far);
}

#[test]
fn a_literal_dot_is_a_dot() {
    let mut term = terminal(20, 2);
    term.advance(b"1x2\r\n");

    assert_eq!(
        search(&term, "1.2").len(),
        0,
        "a literal dot is a dot: `1.2` does not match `1x2`"
    );

    let compiled = SearchQuery {
        pattern: "1.2".to_string(),
        regex: true,
        ..SearchQuery::default()
    }
    .compile()
    .expect("the pattern compiles");
    let mut searcher = Searcher::new(term.grid(), compiled, 100);
    searcher.step(term.grid(), 100);
    assert_eq!(
        searcher.matches().len(),
        1,
        "and the same pattern, asked to be a regular expression, does"
    );
}

#[test]
fn case_insensitive_is_the_default() {
    assert!(
        !SearchQuery::default().case_sensitive,
        "the default query is case-insensitive"
    );

    let mut term = terminal(20, 2);
    term.advance(b"ERROR\r\n");

    assert_eq!(
        search(&term, "error").len(),
        1,
        "a shell prints `ERROR` and a person searches for `error`"
    );
}

#[test]
fn a_bad_regex_is_an_error_with_the_crates_message() {
    let error = SearchQuery {
        pattern: "[".to_string(),
        regex: true,
        ..SearchQuery::default()
    }
    .compile()
    .expect_err("an unclosed class does not compile")
    .to_string();

    assert!(
        error.contains("regex parse error"),
        "the crate's own message, not ours: {error}"
    );
}

#[test]
fn the_alternate_screen_is_searched_alone() {
    let mut term = terminal(20, 3);
    term.advance(b"history line\r\n");
    term.advance(b"\x1b[?1049h");
    term.advance(b"alt line\r\n");

    assert_eq!(
        search(&term, "history").len(),
        0,
        "the history belongs to the shell behind the alternate screen"
    );
    assert_eq!(
        search(&term, "alt").len(),
        1,
        "and the alternate screen itself is searched"
    );
}

#[test]
fn an_empty_pattern_matches_nothing() {
    let mut term = terminal(20, 2);
    term.advance(b"anything\r\n");

    assert_eq!(
        search(&term, "").len(),
        0,
        "a search for nothing is not a request to be handed the whole history"
    );
}

#[test]
fn the_history_is_searched() {
    let mut term = terminal(20, 2);
    let mut text = String::new();
    for i in 0..50 {
        text.push_str(&format!("line {i}\r\n"));
    }
    term.advance(text.as_bytes());

    let matches = search(&term, "line 49");

    assert_eq!(matches.len(), 1, "the newest line of the history");
    let line = term
        .grid()
        .line(matches[0].start.line)
        .expect("the match names a line the terminal still has");
    assert_eq!(
        line.text(line.visible(term.grid().cols())).trim_end(),
        "line 49",
        "and it is the newest line of the history"
    );
}

// ------------------------------------------------- the stable identity ----

/// **A match names its line by the stable id, and stays on its text.**
///
/// The id does not slide, and the grid answers `None` for a line that was
/// trimmed away, so a match whose text is gone is **dropped** rather than
/// moved.
#[test]
fn a_match_stays_on_its_text_when_the_history_is_trimmed() {
    // One row of screen, so every line pushed goes into the history.
    let mut term = Terminal::with_scrollback(20, 1, 3);
    term.advance(b"aaa\r\nneedle\r\nccc\r\n");

    let matches = search(&term, "needle");
    assert_eq!(matches.len(), 1, "the line is in the history");
    let id = matches[0].start.line;

    // One more line: the limit trims the oldest one, and every line after it
    // moves one place nearer the front. The needle's line is now the **first**
    // line of the history — an index would name `ccc` from now on.
    term.advance(b"ddd\r\n");

    let grid = term.grid();
    assert_eq!(
        grid.first_line_id().0,
        1,
        "the oldest line really was trimmed: the history slid"
    );
    let line = grid
        .line(id)
        .expect("the needle's line is still there — it was not the one trimmed");
    assert_eq!(
        line.text(line.visible(grid.cols())).trim_end(),
        "needle",
        "the id still names the same text after the history was trimmed"
    );
}

/// **A match whose line is gone is dropped, and it does not move.**
///
/// The grid answers `None` for a line that was trimmed, and that is the whole
/// answer: a match that cannot be found any more is **not** put on another
/// line's text.
#[test]
fn a_match_whose_line_is_gone_is_not_moved_onto_other_text() {
    let mut term = Terminal::with_scrollback(20, 1, 3);
    term.advance(b"aaa\r\nneedle\r\nccc\r\n");

    let matches = search(&term, "needle");
    let id = matches[0].start.line;

    // Two more lines: the needle's line is trimmed away.
    term.advance(b"ddd\r\neee\r\n");

    let grid = term.grid();
    assert!(
        grid.line(id).is_none(),
        "the line is gone: the grid says so instead of answering with another \
         line's text"
    );
}

// ------------------------------------------------- the reverse iterator ----

/// The text of a line, without its trailing spaces.
fn text_of(line: &Line) -> String {
    line.text(line.visible(80)).trim_end().to_string()
}

/// A line that says `text`.
fn line_with(text: &str) -> Line {
    let mut line = Line::blank(80);
    for (col, ch) in text.chars().enumerate() {
        line.set_char(col as u16, ch);
    }
    line
}

#[test]
fn the_reverse_iterator_returns_what_get_returns() {
    // A scrollback with a small hot area, so the lines are really **blocks**
    // and not the plain lines the newest ones are held in.
    let mut scrollback = Scrollback::new(ScrollbackConfig {
        hot_lines: 100,
        block_lines: 64,
        ..ScrollbackConfig::default()
    });
    for i in 0..10_000 {
        scrollback.push(line_with(&format!("line {i}")));
    }

    // Every index: the iterator starts at the line `get` would hand back.
    for index in (0..10_000).rev() {
        let first = scrollback
            .iter_rev_from(index)
            .next()
            .map(|l| text_of(&l))
            .expect("there is a line there");
        assert_eq!(
            first,
            format!("line {index}"),
            "iter_rev_from({index}) starts at get({index})"
        );
    }

    // And the whole walk: the newest line first, down to the oldest.
    let got: Vec<String> = scrollback
        .iter_rev_from(9_999)
        .map(|l| text_of(&l))
        .collect();
    let expected: Vec<String> = (0..10_000).rev().map(|i| format!("line {i}")).collect();
    assert_eq!(got, expected, "the whole history, newest first");
}

#[test]
fn the_reverse_iterator_of_an_empty_scrollback_yields_nothing() {
    let scrollback = Scrollback::new(ScrollbackConfig::default());
    assert_eq!(scrollback.iter_rev_from(0).count(), 0);
}

// ------------------------------------------------------- the spill file ----

#[test]
fn a_match_in_the_spill_file_is_found() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    // A small memory area, so the older lines are written to the file.
    let limits = Limits {
        scrollback: 0,
        scrollback_memory_lines: 200,
        scrollback_hot_lines: 50,
        scrollback_block_lines: 25,
        ..Limits::default()
    };
    let config = TerminalConfig {
        limits,
        scrollback_spill_dir: Some(dir.path().to_path_buf()),
        ..TerminalConfig::default()
    };

    let mut term = Terminal::with_config(20, 3, config);
    let mut text = String::new();
    for i in 0..500 {
        text.push_str(&format!("needle-{i:04} line {i}\r\n"));
    }
    term.advance(text.as_bytes());

    let matches = search(&term, "needle-0003");

    assert_eq!(
        matches.len(),
        1,
        "the oldest lines live in the spill file, and the search reads them"
    );
}

// -------------------------------------------- a big history ----

/// A terminal with `lines` numbered lines printed into it, at the defaults
/// (2 000 hot lines, 256-line blocks).
fn numbered(lines: usize) -> Terminal {
    let mut term = Terminal::new(80, 24);
    let mut text = String::new();
    for i in 1..=lines {
        text.push_str(&format!("{i}\r\n"));
    }
    term.advance(text.as_bytes());
    term
}

/// Steps a search in frame-sized blocks until it is over, and returns the
/// number of steps. A search that does not end inside `max_steps` fails.
fn run_to_end(term: &Terminal, pattern: &str, cap: usize, block: usize) -> (Searcher, usize) {
    let compiled = literal(pattern).compile().expect("the pattern compiles");
    let mut searcher = Searcher::new(term.grid(), compiled, cap);
    let mut steps = 0;
    while !searcher.done() {
        let before = searcher.rows_read();
        let progress = searcher.step(term.grid(), block);
        steps += 1;
        assert!(
            progress.done || progress.rows_read > before,
            "a step that reads nothing and is not done is a search that never ends \
             (step {steps}, {} rows read)",
            progress.rows_read
        );
        assert!(steps < 10_000, "the search must end");
    }
    (searcher, steps)
}

#[test]
fn a_hundred_thousand_lines_are_searched_to_the_cap_and_the_search_ends() {
    let term = numbered(100_000);
    // The cap is the default (5 000 rows) and the block the default (1 000).
    let (searcher, _) = run_to_end(&term, "99990", 5_000, 1_000);
    assert!(!searcher.matches().is_empty(), "a recent line is found");
    let (searcher, _) = run_to_end(&term, "95000", 5_000, 1_000);
    assert!(
        searcher.done(),
        "the search over the compressed blocks ends"
    );
}

#[test]
fn a_line_in_the_compressed_blocks_is_found_inside_the_cap() {
    let term = numbered(100_000);
    // 90 000 is 10 000 rows from the newest: it needs a cap of 12 000.
    let (searcher, _) = run_to_end(&term, "90000", 12_000, 1_000);
    assert_eq!(searcher.matches().len(), 1, "the line in a block is found");
    assert!(searcher.rows_read() <= 12_000);
}

#[test]
fn a_block_step_in_the_compressed_history_is_fast() {
    let term = numbered(100_000);
    let compiled = literal("90000").compile().unwrap();
    let mut searcher = Searcher::new(term.grid(), compiled, 20_000);
    let started = std::time::Instant::now();
    while !searcher.done() {
        searcher.step(term.grid(), 1_000);
    }
    assert!(
        started.elapsed() < std::time::Duration::from_secs(10),
        "20 000 rows took {:?}",
        started.elapsed()
    );
}

// ------------------------------------- the whole scrollback ----

/// The GUI's own limits: 50 000 lines of scrollback.
fn numbered_limited(lines: usize, scrollback: usize) -> Terminal {
    let dir = tempfile::tempdir().expect("a temporary directory").keep();
    let config = TerminalConfig {
        limits: Limits {
            scrollback,
            scrollback_memory_lines: 200_000,
            ..Limits::default()
        },
        scrollback_spill_dir: Some(dir),
        ..TerminalConfig::default()
    };
    let mut term = Terminal::with_config(80, 24, config);
    let mut text = String::new();
    for i in 1..=lines {
        text.push_str(&format!("{i}\r\n"));
    }
    term.advance(text.as_bytes());
    term
}

#[test]
fn every_line_the_history_holds_is_found_with_an_unlimited_cap() {
    let term = numbered_limited(100_000, 50_000);
    assert_eq!(term.grid().scrollback_len(), 50_000);
    for needle in [99_500, 99_100, 99_000, 98_500, 95_000, 90_000, 60_000] {
        let (searcher, _) = run_to_end(&term, &format!("{needle}"), 0usize.wrapping_sub(1), 1_000);
        assert!(
            !searcher.matches().is_empty(),
            "line {needle} is in the history and the search must find it"
        );
    }
}

// ------------------------------------ the bytes a step examines (F6) ----

/// **A step examines a bounded number of bytes, whatever the length of the line.**
///
/// The count of matches is not the work of a search: one `find_at` over a logical
/// line of four hundred thousand bytes examines **all** of it, whether it finds a
/// match or not — so the step that did it was as long as the line, and a line that
/// is a hundred times longer is a step a hundred times longer. The bytes are
/// budgeted as well, and the budget is what this test measures.
#[test]
fn the_bytes_one_step_examines_are_bounded_on_a_long_line_without_a_match() {
    // One logical line of five thousand rows of eighty columns: four hundred
    // thousand bytes, and **no** needle anywhere in it.
    let term = long_line_of(80, 5_000, &"x".repeat(80));
    let compiled = literal("needle").compile().expect("the pattern compiles");
    let mut searcher = Searcher::new(term.grid(), compiled, 100_000);

    let mut steps = 0usize;
    while !searcher.done() {
        let progress = searcher.step(term.grid(), 1_000);
        assert!(
            progress.bytes_scanned <= SCAN_BYTES_PER_STEP_MAX,
            "one step examines at most {SCAN_BYTES_PER_STEP_MAX} bytes of a \
             logical line — it examined {}",
            progress.bytes_scanned
        );
        steps += 1;
        assert!(steps < 10_000, "the search must end");
    }

    assert!(
        searcher.matches().is_empty(),
        "there is no needle in the line, and the search found none"
    );
}

/// **A match that lies across the edge of the scan window is still found.**
///
/// The scan looks at the joined text a window at a time, and a match that
/// lies across the edge of a window may have been **cut** — its length would
/// then be the length of the window and not its own. The window grows and the
/// match is looked for again, so the needle is found **once** and with its
/// own length.
#[test]
fn a_match_across_the_edge_of_the_scan_window_is_found_once() {
    // The window is 64 KiB: the needle is placed so that it lies **across**
    // the 65 536th byte of the joined text.
    let width = 80usize;
    let row = 819usize;
    let column = 10usize;
    let mut text = String::new();
    for index in 0..2_000 {
        if index == row {
            text.push_str(&"x".repeat(column));
            text.push_str("NEEDLE1234");
            text.push_str(&"x".repeat(width - column - 10));
        } else {
            text.push_str(&"x".repeat(width));
        }
    }
    let mut term = Terminal::new(width as u16, 24);
    term.advance(text.as_bytes());

    let compiled = literal("NEEDLE1234")
        .compile()
        .expect("the pattern compiles");
    let mut searcher = Searcher::new(term.grid(), compiled, 100_000);
    let mut steps = 0usize;
    while !searcher.done() {
        searcher.step(term.grid(), 1_000);
        steps += 1;
        assert!(steps < 10_000, "the search must end");
    }

    assert_eq!(
        searcher.matches().len(),
        1,
        "the needle across the window's edge is found — once"
    );
    let m = searcher.matches()[0];
    assert_eq!(m.start.col as usize, column, "it begins at its own column");
    assert_eq!(
        m.end.col as usize,
        column + 10,
        "and it ends after its own last character — the match was not cut"
    );
}

/// **A needle at the very end of a long line is found.**
///
/// The end of the text is the one place where a window ends and there is no
/// more text to grow it with: the match there is found in full.
#[test]
fn a_needle_at_the_end_of_a_long_line_is_found() {
    let width = 80usize;
    let rows = 2_000usize;
    let mut text = String::new();
    for index in 0..rows {
        if index == rows - 1 {
            text.push_str(&"x".repeat(width - 5));
            text.push_str("TAIL");
        } else {
            text.push_str(&"x".repeat(width));
        }
    }
    let mut term = Terminal::new(width as u16, 24);
    term.advance(text.as_bytes());

    let compiled = literal("TAIL").compile().expect("the pattern compiles");
    let mut searcher = Searcher::new(term.grid(), compiled, 100_000);
    let mut steps = 0usize;
    while !searcher.done() {
        searcher.step(term.grid(), 1_000);
        steps += 1;
        assert!(steps < 10_000, "the search must end");
    }

    assert_eq!(
        searcher.matches().len(),
        1,
        "the needle at the end of the line is found"
    );
    assert_eq!(
        searcher.matches()[0].end.col as usize,
        width - 1,
        "the match ends after its own last character"
    );
}
