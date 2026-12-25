//! ## What is being claimed
//!
//! 1. A selection is **two places and a mode**, and the places name their
//!    lines by the **stable id** — so a selection stays on its text while
//!    output streams and the history is trimmed, and is **dropped** (never
//!    moved onto other text) when its text is gone.
//! 3. A **word** is a run of word characters and of the characters the
//!    person configured as joining — so a path, a host name and `user@host`
//!    are one click.
//! 4. A **triple click** names the whole logical line, across the rows a
//!    wrapped line takes.
//!
//! The tests are written against the **product's** grid (the same
//! [`emuterra_termcore::Terminal`] the window drives), because every claim
//! here is about text a person reads.

use emuterra_termcore::selection::{line_at, word_at, Point, Selection, SelectionMode};
use emuterra_termcore::{Grid, Limits, LineId, Terminal};

/// The text of the line with that id, without its trailing blanks.
fn text_of(grid: &Grid, id: LineId) -> String {
    grid.line(id)
        .map(|l| l.text(l.visible(grid.cols())).trim_end().to_string())
        .unwrap_or_default()
}

/// Every line the terminal holds, oldest first.
fn all_ids(grid: &Grid) -> Vec<LineId> {
    let count = grid.scrollback_len() + grid.rows() as usize;
    (0..count).map(|i| grid.line_id_of(i)).collect()
}

/// The id of the line whose text is `text`, or `None` when there is none.
fn id_of(grid: &Grid, text: &str) -> Option<LineId> {
    all_ids(grid)
        .into_iter()
        .find(|id| text_of(grid, *id) == text)
}

/// The index of a line in the **history**, counted from the oldest.
fn history_index_of(grid: &Grid, id: LineId) -> Option<usize> {
    (0..grid.scrollback_len()).find(|i| grid.line_id_of(*i) == id)
}

/// The selection of a whole line, in the stream mode.
fn select_line(grid: &Grid, id: LineId) -> Selection {
    let len = grid
        .line(id)
        .map(|l| l.cells().len() as u16)
        .unwrap_or(grid.cols());
    Selection::of(
        grid,
        Point::new(id, 0),
        Point::new(id, len.saturating_sub(1)),
        SelectionMode::Stream,
    )
}

#[test]
fn a_wrapped_line_copies_as_one_line() {
    // Ten columns: "abcdefghij" fills the first row and the wrap puts "klm"
    // on the next one. The two rows are **one logical line**, and the copy
    // is one line of text — the wrap is not a line break.
    let mut term = Terminal::with_scrollback(10, 4, 100);
    term.advance(b"abcdefghijklm");
    let grid = term.grid();

    let first = id_of(grid, "abcdefghij").expect("the first row");
    let second = id_of(grid, "klm").expect("the second row");
    let selection = Selection::of(
        grid,
        Point::new(first, 0),
        Point::new(second, 2),
        SelectionMode::Stream,
    );

    assert_eq!(
        selection.text(grid),
        "abcdefghijklm",
        "a wrapped line is copied as the one line it is"
    );
}

#[test]
fn a_block_selection_does_not_join_wrapped_rows() {
    let mut term = Terminal::with_scrollback(10, 4, 100);
    term.advance(b"abcdefghijklm");
    let grid = term.grid();

    let first = id_of(grid, "abcdefghij").expect("the first row");
    let second = id_of(grid, "klm").expect("the second row");
    let selection = Selection::of(
        grid,
        Point::new(first, 0),
        Point::new(second, 2),
        SelectionMode::Block,
    );

    assert_eq!(
        selection.text(grid),
        "abc\nklm",
        "a rectangle is rows: the same column range of every row, and the wrap \
         does not join them"
    );
}

#[test]
fn trailing_blanks_are_dropped_and_a_wide_character_is_copied_once() {
    // "ab" + a wide character (two cells) + "cd" + four blanks, in a row of
    // twenty columns.
    let mut term = Terminal::with_scrollback(20, 3, 100);
    term.advance("ab日cd    ".as_bytes());
    let grid = term.grid();

    let id = id_of(grid, "ab日cd").expect("the row");
    let selection = select_line(grid, id);

    assert_eq!(
        selection.text(grid),
        "ab日cd",
        "the trailing blanks of the row are the row's padding and not text"
    );
    assert_eq!(
        selection.text(grid).matches('日').count(),
        1,
        "the wide character is one character in two cells, and it is copied once"
    );
}

#[test]
fn a_selection_survives_streaming_output_and_trimming() {
    // The limit is ten lines and fifty lines are pushed, so the history is
    // trimmed over and over while the output streams. The **index** of a line
    // slides — every line after it moves one place nearer the front — and the
    // selection must still name the same text.
    let mut term = Terminal::with_scrollback(20, 3, 10);
    for i in 0..50 {
        term.advance(format!("line-{i:02}\r\n").as_bytes());
    }
    let grid = term.grid();

    // A line in the history, five lines from its front.
    let watched = grid.line_id_of(5);
    let text = text_of(grid, watched);
    assert!(
        !text.is_empty(),
        "the fixture pushed fifty lines, so the history holds some"
    );
    let index_before = history_index_of(grid, watched).expect("it is in the history");
    let selection = select_line(grid, watched);

    // Three more lines: they push three more into the history and trim the
    // three oldest, so every surviving line moves three places nearer the
    // front.
    for i in 50..53 {
        term.advance(format!("line-{i:02}\r\n").as_bytes());
    }
    let grid = term.grid();

    assert!(
        selection.is_valid_for(grid),
        "the selected line is still there, so the selection is still valid"
    );
    assert_eq!(
        selection.text(grid),
        text,
        "the selection still names the text it was made on"
    );
    let index_after = history_index_of(grid, watched).expect("it is still in the history");
    assert_ne!(
        index_after, index_before,
        "the index of the line moved — which is the whole reason the selection \
         holds an id and not an index"
    );
}

#[test]
fn a_selection_on_the_screen_survives_the_text_scrolling_into_the_history() {
    // The selected text is on the screen, and the output scrolls it into the
    // history. The **row** it was on is a different row now, and the index it
    // would have had is a different index — the id is what keeps naming it.
    let mut term = Terminal::with_scrollback(20, 3, 10);
    term.advance(b"keep-me\r\n");
    let grid = term.grid();

    let watched = grid.line_id_of(0);
    assert_eq!(
        text_of(grid, watched),
        "keep-me",
        "the fixture put the text on the screen"
    );
    let selection = select_line(grid, watched);

    for i in 0..5 {
        term.advance(format!("later-{i}\r\n").as_bytes());
    }
    let grid = term.grid();

    assert!(
        selection.is_valid_for(grid),
        "the line is in the history now, and it is still there"
    );
    assert_eq!(
        selection.text(grid),
        "keep-me",
        "the selection still names the text it was made on, although the row \
         it was on is a row of the history now"
    );
}

#[test]
fn a_selection_whose_lines_were_trimmed_is_not_valid() {
    let mut term = Terminal::with_scrollback(20, 3, 10);
    for i in 0..50 {
        term.advance(format!("line-{i:02}\r\n").as_bytes());
    }
    let grid = term.grid();

    // The oldest line the history still holds.
    let watched = grid.first_line_id();
    let selection = select_line(grid, watched);
    assert!(
        selection.is_valid_for(grid),
        "the line is still there to begin with"
    );

    // Enough output to trim it away.
    for i in 50..60 {
        term.advance(format!("line-{i:02}\r\n").as_bytes());
    }
    let grid = term.grid();

    assert!(
        !selection.is_valid_for(grid),
        "the line was trimmed away, so the selection is dropped and not moved"
    );
    assert_eq!(
        selection.text(grid),
        "",
        "a selection whose text is gone copies nothing — it must not answer \
         with the text of some other line"
    );
}

#[test]
fn a_backwards_drag_is_the_same_selection() {
    let mut term = Terminal::with_scrollback(20, 4, 100);
    term.advance(b"first\r\nsecond\r\n");
    let grid = term.grid();

    let first = id_of(grid, "first").expect("the first line");
    let second = id_of(grid, "second").expect("the second line");

    let forwards = Selection::of(
        grid,
        Point::new(first, 0),
        Point::new(second, 5),
        SelectionMode::Stream,
    );
    let backwards = Selection::of(
        grid,
        Point::new(second, 5),
        Point::new(first, 0),
        SelectionMode::Stream,
    );

    assert_eq!(
        forwards.text(grid),
        "first\nsecond",
        "the two ends in the reading order"
    );
    assert_eq!(
        backwards.text(grid),
        forwards.text(grid),
        "a drag backwards selects the same text as a drag forwards"
    );
}

#[test]
fn a_word_joins_the_configured_characters() {
    // The schema's `terminal.double_click_word_chars` is "/.-_:=@": the
    // characters that are **part of** a word. A path, a host name and
    // `user@host` are one click each.
    let mut term = Terminal::with_scrollback(60, 4, 100);
    term.advance(b"/usr/local/bin web-1.example.com root@192.0.2.10\r\n");
    let grid = term.grid();

    let id = id_of(grid, "/usr/local/bin web-1.example.com root@192.0.2.10").expect("the line");
    let joining = "/.-_:=@";

    let line = text_of(grid, id);
    for (col, expected) in [
        (1usize, "/usr/local/bin"),
        (16, "web-1.example.com"),
        (33, "root@192.0.2.10"),
    ] {
        let (start, end) = word_at(grid, Point::new(id, col as u16), joining);
        assert_eq!(start.line, id, "the word is on the line that was clicked");
        assert_eq!(
            &line[start.col as usize..=end.col as usize],
            expected,
            "the word around column {col} is {expected:?}"
        );
    }

    // With no joining characters at all, "web" is a word of its own.
    let (start, end) = word_at(grid, Point::new(id, 16), "");
    assert_eq!(
        &line[start.col as usize..=end.col as usize],
        "web",
        "without the joining characters the word is the letters alone"
    );
}

#[test]
fn a_triple_click_line_spans_its_wrapped_rows() {
    let mut term = Terminal::with_scrollback(10, 4, 100);
    term.advance(b"abcdefghijklm");
    let grid = term.grid();

    let first = id_of(grid, "abcdefghij").expect("the first row");
    let second = id_of(grid, "klm").expect("the second row");

    // The click is on the second row of the wrapped line.
    let (start, end) = line_at(grid, Point::new(second, 1));
    assert_eq!(
        start.line, first,
        "the logical line starts at the first row of the wrapped pair"
    );
    assert_eq!(start.col, 0, "and at its first cell");
    assert_eq!(
        end.line, second,
        "and it ends at the last row of the wrapped pair"
    );
    assert_eq!(end.col, 2, "and at the last cell that carries something");

    // A triple click is a selection of whole rows.
    let selection = Selection::of(grid, start, end, SelectionMode::Line);
    assert_eq!(
        selection.text(grid),
        "abcdefghijklm",
        "the whole logical line is one line of text"
    );
}

#[test]
fn a_word_that_wraps_is_one_word() {
    // Ten columns, so "abcdefghijklmnopqrst" is two rows of one logical line.
    // The word is looked for in the whole logical line, so it is one word and
    // not one word per row.
    let mut term = Terminal::with_scrollback(10, 4, 100);
    term.advance(b"abcdefghijklmnopqrst");
    let grid = term.grid();

    let first = id_of(grid, "abcdefghij").expect("the first row");
    let second = id_of(grid, "klmnopqrst").expect("the second row");
    assert_ne!(first, second, "the text is on two rows");

    let (start, end) = word_at(grid, Point::new(second, 2), "");
    assert_eq!(start.line, first, "the word starts on the first row");
    assert_eq!(start.col, 0);
    assert_eq!(end.line, second, "and ends on the second row");
    assert_eq!(end.col, 9, "at the last character of the word");
}

#[test]
fn a_double_click_takes_a_whole_grapheme_cluster() {
    // A grapheme cluster is one thing to a person who points at it, and a
    // double click takes the whole of it — never a part of it.
    let mut term = Terminal::with_scrollback(60, 4, 100);
    term.advance(
        "a\u{1F1FA}\u{1F1F8}b x\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}y\r\n".as_bytes(),
    );
    let grid = term.grid();

    let id = id_of(
        grid,
        "a\u{1F1FA}\u{1F1F8}b x\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}y",
    )
    .expect("the line with the flag and the family");
    let line = grid.line(id).expect("the line");

    // The cells of the two clusters: the flag is two cells and the family is
    // one, and the click has to find them.
    let flag = (0..line.cells().len())
        .find(|col| line.cells()[*col].ch() == '\u{1F1FA}')
        .expect("the flag has a cell of its own");
    let family = (0..line.cells().len())
        .find(|col| {
            line.cluster(*col as u16)
                .is_some_and(|cluster| cluster.starts_with('\u{1F468}'))
        })
        .expect("the family has a cell of its own");

    // The flag: the whole flag, both of its cells.
    let (start, end) = word_at(grid, Point::new(id, flag as u16), "");
    assert_eq!(
        start.col, flag as u16,
        "the flag is selected from its first cell"
    );
    assert!(
        end.col > start.col,
        "the flag is two cells and the selection takes both of them"
    );
    let selection = Selection::of(grid, start, end, SelectionMode::Stream);
    assert_eq!(
        selection.text(grid),
        "\u{1F1FA}\u{1F1F8}",
        "the whole flag is copied, and not one of its halves"
    );

    // The zwj sequence: the whole sequence, in its one cell.
    let (start, end) = word_at(grid, Point::new(id, family as u16), "");
    assert_eq!(start.col, family as u16);
    assert_eq!(end.col, family as u16, "the family is one cell");
    let selection = Selection::of(grid, start, end, SelectionMode::Stream);
    assert_eq!(
        selection.text(grid),
        "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}",
        "the whole zwj sequence is copied, and not one of its people"
    );

    // The letters around the clusters are still words of their own: the flag
    // and the family are not letters, and they do not join a word.
    let (start, end) = word_at(grid, Point::new(id, 0), "");
    assert_eq!(start.col, 0);
    assert_eq!(
        end.col, 0,
        "the letter before the flag is a word of its own"
    );
    let (start, end) = word_at(grid, Point::new(id, (family + 2) as u16), "");
    assert_eq!(start.col, family as u16 + 2, "the letter after the family");
    assert_eq!(end.col, family as u16 + 2);
}

#[test]
fn a_combining_mark_is_part_of_its_word() {
    // The letter and its combining mark are one grapheme cluster, and the
    // word that holds them is not broken between them: the accent is part of
    // the word and it is copied with it.
    let mut term = Terminal::with_scrollback(60, 4, 100);
    term.advance("cafe\u{301} noir\r\n".as_bytes());
    let grid = term.grid();

    let id = id_of(grid, "cafe\u{301} noir").expect("the line with the accented letter");
    let line = grid.line(id).expect("the line");
    let accented = (0..line.cells().len())
        .find(|col| {
            line.cluster(*col as u16)
                .is_some_and(|cluster| cluster.starts_with('e'))
        })
        .expect("the accented letter has a cell of its own");

    let (start, end) = word_at(grid, Point::new(id, accented as u16), "");
    assert_eq!(start.col, 0, "the word starts at the first letter");
    assert_eq!(end.col, accented as u16, "and ends at the accented letter");
    let selection = Selection::of(grid, start, end, SelectionMode::Stream);
    assert_eq!(
        selection.text(grid),
        "cafe\u{301}",
        "the word is copied with its combining mark"
    );
}

#[test]
fn a_reflow_drops_the_selection_instead_of_moving_it() {
    // A width change re-lays the rows, so the ids name other text. The epoch
    // is what says so, and the selection is dropped rather than applied to
    // the text that took its place.
    let mut term = Terminal::with_scrollback(10, 4, 100);
    term.advance(b"abcdefghij");
    let grid = term.grid();

    let id = id_of(grid, "abcdefghij").expect("the row");
    let selection = select_line(grid, id);
    assert!(selection.is_valid_for(grid), "it is valid to begin with");

    // A width change: the row is re-laid and the ids move.
    term.grid_mut().resize(20, 4);
    let grid = term.grid();

    assert!(
        !selection.is_valid_for(grid),
        "the epoch moved, so the selection is dropped"
    );
    assert_eq!(
        selection.text(grid),
        "",
        "a dropped selection copies nothing — it must not answer with the text \
         that took the selected row's place"
    );
}

/// A terminal with an **unbounded** scrollback of a million lines.
///
/// The shape is the schema's own: 20 000 hot lines, blocks of 256, and
/// nothing spilled to disk (the claim is about the work, not about the file).
fn a_million_lines() -> Terminal {
    let mut term = Terminal::with_limits(
        40,
        24,
        Limits {
            scrollback: 0,
            scrollback_hot_lines: 20_000,
            scrollback_block_lines: 256,
            scrollback_memory_lines: 0,
            ..Limits::default()
        },
    );
    let packet: Vec<u8> = (0..1_000_000)
        .flat_map(|i| format!("row-{i:07}\r\n").into_bytes())
        .collect();
    term.advance(&packet);
    term
}

/// A copy of a million lines is **linear** in the rows.
///
/// ## What was wrong
///
/// `Selection::text` asked for one row at a time, and each row was a lookup
/// that **walked the block list from the front** — so a copy of a million
/// lines was quadratic: it **measured** **3.57 s** for the
/// text of a million lines. *Select All* and *Copy* is two keystrokes, and
/// the window froze for three and a half seconds.
///
/// ## The claim
///
/// The rows are read through **one walk** and the blocks are found through
/// their **offsets**, so the copy costs what the rows cost and not what the
/// rows cost multiplied by the number of blocks.
///
/// Two numbers are asked for, and the second one is the one that matters:
///
/// * The **bound**: the whole copy of a million rows takes at most **one
///   second**.
/// * the **ratio**: a million rows cost at most **twenty times** a hundred
///   thousand rows. A copy that was quadratic again would cost a hundred
///   times — and the ratio does not care how fast the machine is.
///
/// The bound is asserted in a **release** build only: the workspace's own
/// crates are built at `opt-level = 0` for the tests, and a bound taken
/// against a debug build is a bound against nothing.
#[test]
fn a_copy_of_a_million_lines_is_linear_in_the_rows() {
    if cfg!(debug_assertions) {
        eprintln!(
            "skipped: the timing bound is asserted in a release build only \
             (the same rule as tests/syntax.rs)"
        );
        return;
    }
    let term = a_million_lines();
    let grid = term.grid();
    let total = grid.scrollback_len();
    assert!(
        total > 990_000,
        "the fixture pushed a million lines and the history holds {total}"
    );

    let first = grid.line_id_of(0);
    let last = grid.line_id_of(total - 1);
    let selection = Selection::of(
        grid,
        Point::new(first, 0),
        Point::new(last, 39),
        SelectionMode::Stream,
    );
    // The **same** history, a tenth of it: the ratio is the claim.
    let tenth = grid.line_id_of(total / 10);
    let small = Selection::of(
        grid,
        Point::new(first, 0),
        Point::new(tenth, 39),
        SelectionMode::Stream,
    );

    // The rows are handed over **by reference**: the copy does not copy a
    // million rows out of the blocks they are in. The scrollback's own
    // counter is the instrument.
    let clones_before = grid.scrollback().cloned_rows();
    let mut slowest = std::time::Duration::ZERO;
    let mut text = String::new();
    for _ in 0..5 {
        let started = std::time::Instant::now();
        text = selection.text(grid);
        let elapsed = started.elapsed();
        slowest = slowest.max(elapsed);
    }
    let cloned = grid.scrollback().cloned_rows() - clones_before;

    assert!(
        text.starts_with("row-0000000\n"),
        "the copy is the text of the selection, oldest first"
    );
    let last_row = grid
        .line(last)
        .map(|l| l.text(40).trim_end().to_string())
        .unwrap_or_default();
    assert!(
        text.ends_with(&last_row),
        "and it ends with the newest row of the history ({last_row:?}): {:?}",
        &text[text.len().saturating_sub(40)..]
    );
    assert_eq!(
        text.lines().count(),
        total,
        "every row of the history is in the copy"
    );

    // The tenth of the history, measured the same way.
    let mut slowest_tenth = std::time::Duration::ZERO;
    for _ in 0..5 {
        let started = std::time::Instant::now();
        let _ = small.text(grid);
        let elapsed = started.elapsed();
        slowest_tenth = slowest_tenth.max(elapsed);
    }

    let bound = std::time::Duration::from_secs(1);
    assert!(
        slowest <= bound,
        "the copy of a million lines took {slowest:?} and the bound is {bound:?}"
    );
    assert!(
        cloned <= 10,
        "the copy copied {cloned} rows out of their blocks; the walk hands the \
         rows over by reference, and only the two ends of the selection are \
         read to check that it is still valid"
    );
    let ratio = slowest.as_secs_f64() / slowest_tenth.as_secs_f64().max(1e-9);
    assert!(
        ratio <= 20.0,
        "a million rows cost {ratio:.1} times a hundred thousand rows ({slowest:?} \
         against {slowest_tenth:?}); a copy that was quadratic again would cost a \
         hundred times"
    );
    eprintln!(
        "the copy of {total} rows took {slowest:?} and a tenth of it {slowest_tenth:?} \
         (a ratio of {ratio:.1})"
    );
}

#[test]
fn a_part_of_a_path_copies_only_the_part_and_a_link_target_is_never_copied() {
    // A path inside a line, and the same path as an OSC 8 hyperlink whose
    // target is **longer** than its text: the copy is the highlighted cells.
    let mut term = Terminal::with_scrollback(60, 4, 100);
    term.advance(b"cd /usr/local/bin\r\n\x1b]8;;file:///usr/local/share/doc\x1b\\/usr/local/bin\x1b]8;;\x1b\\");
    let grid = term.grid();
    let plain = id_of(grid, "cd /usr/local/bin").expect("the path row");
    let part = Selection::of(
        grid,
        Point::new(plain, 8),
        Point::new(plain, 12),
        SelectionMode::Stream,
    );
    assert_eq!(part.text(grid), "local");
    let link = id_of(grid, "/usr/local/bin").expect("the link row");
    let part = Selection::of(
        grid,
        Point::new(link, 1),
        Point::new(link, 3),
        SelectionMode::Stream,
    );
    assert_eq!(part.text(grid), "usr");
}

/// Output that scrolls into the history of a terminal that was **never
/// resized** does not move the epoch.
///
/// The window calls `relay_scrollback` on every frame. The history's read
/// width started at `0`, so every line pushed into it reset the "laid at"
/// cache and the next frame re-laid the **whole** history at the width it
/// was already at — moving the epoch once per logical line. A selection made
/// before that frame was then invalid, and the copy as the drag ended copied
/// nothing, leaving the old text on the clipboard.
#[test]
fn output_into_the_history_at_the_same_width_keeps_a_selection_valid() {
    let mut term = Terminal::new(40, 5);
    for i in 0..30 {
        term.advance(format!("line {i:02}\r\n").as_bytes());
    }
    // The frames before the selection: whatever settling there is happens now.
    term.relay_scrollback();
    term.relay_scrollback();
    let grid = term.grid();
    let first = grid.line_id_of(grid.scrollback_len());
    let selection = Selection::of(
        grid,
        Point::new(first, 0),
        Point::new(first, 6),
        SelectionMode::Stream,
    );
    let want = selection.text(grid);
    assert!(want.starts_with("line "), "{want:?}");
    for round in 0..3 {
        // More output scrolls a line into the history, and a frame runs.
        term.advance(format!("more {round}\r\n").as_bytes());
        term.relay_scrollback();
        assert!(
            selection.is_valid_for(term.grid()),
            "round {round}: a frame after output at the same width invalidated the selection"
        );
        assert_eq!(selection.text(term.grid()), want, "round {round}");
    }
}
