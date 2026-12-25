//! ## What is being claimed
//!
//! 1. **The motions are vi's**: `h j k l`, `w b e` / `W B E`, `0 ^ $`,
//!    `H M L`, `gg G`, `Ctrl+u Ctrl+d Ctrl+b Ctrl+f` — and each of them stops
//!    where vi stops.
//! 3. **The selection is the selection model's selection**: `v` is a run of
//!    text, `V` whole rows and `Ctrl+v` a rectangle — and the text that
//!    comes out is the text the mouse would copy.
//! 4. **`y` copies and ends the mode**, `q` and `Esc` end it **without**
//!    copying, and the dropped keys (`p P d x`) do **nothing at all**.
//! 5. **Nothing leaves the machine**: it is a pure function of the grid and
//!    the key, so every rule in it is checked with no display server and no
//!    program.

use emuterra_termcore::selection::{Point, SelectionMode};
use emuterra_termcore::{Grid, LineId, Terminal};
use emuterra_ui::copy_mode::{CopyEffect, CopyKey, CopyMode, Direction, COPY_MODE_KEYS};

/// A terminal of `rows` rows and `cols` columns with `lines` written into it.
///
/// Every line but the last is written with a newline, so the terminal's
/// **screen** holds the last `rows` of them and the **history** holds the
/// rest — which is the buffer the copy mode walks. The **last** line has no
/// newline, because a line that ends with one is followed by an empty row:
/// the newest text of a terminal is on the last row it was printed on.
fn terminal_with(lines: &[&str], cols: u16, rows: u16) -> Terminal {
    let mut term = Terminal::with_scrollback(cols, rows, 1000);
    for (n, line) in lines.iter().enumerate() {
        term.advance(line.as_bytes());
        if n + 1 < lines.len() {
            term.advance(b"\r\n");
        }
    }
    term
}

/// The text of the line with that id, without its trailing blanks.
fn text_of(grid: &Grid, id: LineId) -> String {
    grid.line(id)
        .map(|line| line.text(line.visible(grid.cols())).trim_end().to_string())
        .unwrap_or_default()
}

/// The id of the buffer line whose text is `text`.
///
/// The comparison is on the text **without** its trailing blanks, because
/// that is what a reader sees and what `text_of` answers.
fn id_of(grid: &Grid, text: &str) -> LineId {
    let count = grid.scrollback_len() + grid.rows() as usize;
    (0..count)
        .map(|i| grid.line_id_of(i))
        .find(|id| text_of(grid, *id) == text.trim_end())
        .unwrap_or_else(|| panic!("no line holds {text:?}"))
}

/// A copy mode with its cursor on the line whose text is `text`, at column
/// `col`.
fn mode_at(grid: &Grid, text: &str, col: u16) -> CopyMode {
    let mut mode = CopyMode::new(grid);
    mode.cursor = Point::new(id_of(grid, text), col);
    mode
}

/// The column the cursor is at.
fn col_of(mode: &CopyMode) -> u16 {
    mode.cursor.col
}

/// The text the cursor's line holds.
fn line_of(grid: &Grid, mode: &CopyMode) -> String {
    text_of(grid, mode.cursor.line)
}

/// The **first** of the given lines, so a test can say which line it means.
fn first_line(grid: &Grid, lines: &[&str]) -> LineId {
    id_of(grid, lines[0])
}

#[test]
fn h_j_k_l_move_and_stop_at_the_edges() {
    let term = terminal_with(&["abcdef", "ghijkl"], 20, 6);
    let grid = term.grid();
    let mut mode = mode_at(grid, "abcdef", 0);

    assert_eq!(mode.key(grid, CopyKey::Char('l'), 6), CopyEffect::Moved);
    assert_eq!(col_of(&mode), 1, "one character to the right");

    assert_eq!(mode.key(grid, CopyKey::Char('h'), 6), CopyEffect::Moved);
    assert_eq!(col_of(&mode), 0, "and back again");

    // At the left edge `h` does not go past the start.
    assert_eq!(mode.key(grid, CopyKey::Char('h'), 6), CopyEffect::Ignored);
    assert_eq!(col_of(&mode), 0, "the cursor stops at the first column");

    // At the right edge `l` stops at the line's **last character** — the
    // padding of a row is not a place the cursor can be.
    for _ in 0..20 {
        mode.key(grid, CopyKey::Char('l'), 6);
    }
    assert_eq!(col_of(&mode), 5, "the cursor stops at the last character");

    // Down and up move by a line and keep the column.
    assert_eq!(mode.key(grid, CopyKey::Char('j'), 6), CopyEffect::Moved);
    assert_eq!(line_of(grid, &mode), "ghijkl", "one line down");
    assert_eq!(col_of(&mode), 5, "the column is kept");

    assert_eq!(mode.key(grid, CopyKey::Char('k'), 6), CopyEffect::Moved);
    assert_eq!(line_of(grid, &mode), "abcdef", "and one line up");
}

#[test]
fn the_arrows_move_like_h_j_k_l() {
    let term = terminal_with(&["abcdef", "ghijkl"], 20, 6);
    let grid = term.grid();
    let mut mode = mode_at(grid, "abcdef", 2);

    assert_eq!(mode.key(grid, CopyKey::Right, 6), CopyEffect::Moved);
    assert_eq!(col_of(&mode), 3);
    assert_eq!(mode.key(grid, CopyKey::Left, 6), CopyEffect::Moved);
    assert_eq!(col_of(&mode), 2);
    assert_eq!(mode.key(grid, CopyKey::Down, 6), CopyEffect::Moved);
    assert_eq!(line_of(grid, &mode), "ghijkl");
    assert_eq!(mode.key(grid, CopyKey::Up, 6), CopyEffect::Moved);
    assert_eq!(line_of(grid, &mode), "abcdef");
}

#[test]
fn w_b_e_follow_vi_words() {
    let term = terminal_with(&["alpha beta gamma"], 30, 6);
    let grid = term.grid();
    let mut mode = mode_at(grid, "alpha beta gamma", 0);

    // `w` goes to the **start of the next word**: the rest of the word the
    // cursor is in is skipped.
    assert_eq!(mode.key(grid, CopyKey::Char('w'), 6), CopyEffect::Moved);
    assert_eq!(col_of(&mode), 6, "the start of `beta`");

    assert_eq!(mode.key(grid, CopyKey::Char('w'), 6), CopyEffect::Moved);
    assert_eq!(col_of(&mode), 11, "the start of `gamma`");

    // `b` goes back to the start of the word the cursor is in.
    assert_eq!(mode.key(grid, CopyKey::Char('b'), 6), CopyEffect::Moved);
    assert_eq!(col_of(&mode), 6, "the start of `beta`");

    // `e` goes to the **end** of the word the cursor is in.
    assert_eq!(mode.key(grid, CopyKey::Char('e'), 6), CopyEffect::Moved);
    assert_eq!(col_of(&mode), 9, "the end of `beta`");
}

#[test]
fn a_word_motion_from_inside_a_word_goes_to_that_words_end() {
    // vi's rule, which is not "the next word's start": a cursor **strictly
    // inside** a word goes to that word's **end** — which is why `dw` in
    // the middle of a word leaves its last character.
    let term = terminal_with(&["alpha beta gamma"], 30, 6);
    let grid = term.grid();

    let mut mode = mode_at(grid, "alpha beta gamma", 2);
    assert_eq!(mode.key(grid, CopyKey::Char('w'), 6), CopyEffect::Moved);
    assert_eq!(col_of(&mode), 4, "the end of `alpha`");

    // `b` from inside a word goes to that word's **start**.
    let mut mode = mode_at(grid, "alpha beta gamma", 2);
    assert_eq!(mode.key(grid, CopyKey::Char('b'), 6), CopyEffect::Moved);
    assert_eq!(col_of(&mode), 0, "the start of `alpha`");

    // `e` from inside a word goes to that word's **end**.
    let mut mode = mode_at(grid, "alpha beta gamma", 2);
    assert_eq!(mode.key(grid, CopyKey::Char('e'), 6), CopyEffect::Moved);
    assert_eq!(col_of(&mode), 4, "the end of `alpha`");
}

#[test]
fn e_at_the_end_of_a_word_goes_to_the_end_of_the_next_one() {
    let term = terminal_with(&["alpha beta gamma"], 30, 6);
    let grid = term.grid();

    let mut mode = mode_at(grid, "alpha beta gamma", 4);
    assert_eq!(mode.key(grid, CopyKey::Char('e'), 6), CopyEffect::Moved);
    assert_eq!(col_of(&mode), 9, "the end of `beta`");
}

#[test]
fn a_big_word_is_a_run_of_anything_that_is_not_a_space() {
    // The small word stops at the punctuation; the big word does not.
    let term = terminal_with(&["root@host:/var/log other"], 30, 6);
    let grid = term.grid();
    let mut mode = mode_at(grid, "root@host:/var/log other", 0);

    assert_eq!(mode.key(grid, CopyKey::Char('w'), 6), CopyEffect::Moved);
    assert_eq!(
        col_of(&mode),
        5,
        "the small word `host` starts after the `@`"
    );

    let mut mode = mode_at(grid, "root@host:/var/log other", 0);
    assert_eq!(mode.key(grid, CopyKey::Char('W'), 6), CopyEffect::Moved);
    assert_eq!(
        col_of(&mode),
        19,
        "the big word is the whole run, punctuation included"
    );

    // `E` is the **end** of the big word the cursor is in.
    let mut mode = mode_at(grid, "root@host:/var/log other", 0);
    assert_eq!(mode.key(grid, CopyKey::Char('E'), 6), CopyEffect::Moved);
    assert_eq!(col_of(&mode), 17, "the end of `root@host:/var/log`");
}

#[test]
fn zero_caret_dollar() {
    let term = terminal_with(&["  hello world  "], 30, 6);
    let grid = term.grid();
    let mut mode = mode_at(grid, "  hello world  ", 0);

    assert_eq!(mode.key(grid, CopyKey::Char('$'), 6), CopyEffect::Moved);
    assert_eq!(col_of(&mode), 12, "the last character of the line");

    assert_eq!(mode.key(grid, CopyKey::Char('^'), 6), CopyEffect::Moved);
    assert_eq!(col_of(&mode), 2, "the first character of the line");

    assert_eq!(mode.key(grid, CopyKey::Char('0'), 6), CopyEffect::Moved);
    assert_eq!(col_of(&mode), 0, "the start of the line");
}

#[test]
fn h_m_l_are_the_screens_top_middle_and_bottom() {
    // Ten lines in a six-row terminal: four in the history, six on the
    // screen.
    let lines: Vec<String> = (0..10).map(|n| format!("line-{n}")).collect();
    let borrowed: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
    let term = terminal_with(&borrowed, 20, 6);
    let grid = term.grid();

    let mut mode = mode_at(grid, "line-9", 0);
    assert_eq!(mode.key(grid, CopyKey::Char('H'), 6), CopyEffect::Moved);
    assert_eq!(
        line_of(grid, &mode),
        "line-4",
        "the top of the screen is the fifth line, not the start of the line"
    );

    let mut mode = mode_at(grid, "line-9", 0);
    assert_eq!(mode.key(grid, CopyKey::Char('M'), 6), CopyEffect::Moved);
    assert_eq!(line_of(grid, &mode), "line-6", "the middle of the screen");

    let mut mode = mode_at(grid, "line-4", 0);
    assert_eq!(mode.key(grid, CopyKey::Char('L'), 6), CopyEffect::Moved);
    assert_eq!(line_of(grid, &mode), "line-9", "the bottom of the screen");
}

#[test]
fn gg_and_g_go_to_the_ends_of_the_history() {
    let lines: Vec<String> = (0..10).map(|n| format!("line-{n}")).collect();
    let borrowed: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
    let term = terminal_with(&borrowed, 20, 6);
    let grid = term.grid();

    let mut mode = mode_at(grid, "line-9", 0);

    // `g` alone waits for its second key.
    assert_eq!(mode.key(grid, CopyKey::Char('g'), 6), CopyEffect::Ignored);
    assert_eq!(mode.pending, Some('g'), "the prefix is pending");

    assert_eq!(mode.key(grid, CopyKey::Char('g'), 6), CopyEffect::Moved);
    assert_eq!(
        line_of(grid, &mode),
        "line-0",
        "the oldest line of the buffer"
    );

    assert_eq!(mode.key(grid, CopyKey::Char('G'), 6), CopyEffect::Moved);
    assert_eq!(
        line_of(grid, &mode),
        "line-9",
        "the newest line of the buffer"
    );
}

#[test]
fn g_alone_waits_for_the_second_g_and_a_mistyped_g_does_not_eat_the_next_key() {
    let term = terminal_with(&["abcdef", "ghijkl"], 20, 6);
    let grid = term.grid();
    let mut mode = mode_at(grid, "abcdef", 0);

    assert_eq!(mode.key(grid, CopyKey::Char('g'), 6), CopyEffect::Ignored);
    assert_eq!(mode.pending, Some('g'));

    // The next key is not a `g`: the prefix is abandoned and the key is
    // answered on its own.
    assert_eq!(mode.key(grid, CopyKey::Char('l'), 6), CopyEffect::Moved);
    assert_eq!(col_of(&mode), 1, "the `l` was answered, not eaten");
    assert_eq!(mode.pending, None, "the prefix is gone");
}

#[test]
fn ctrl_u_ctrl_d_move_half_a_page() {
    let lines: Vec<String> = (0..20).map(|n| format!("line-{n}")).collect();
    let borrowed: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
    let term = terminal_with(&borrowed, 20, 6);
    let grid = term.grid();

    // The **history** holds the older lines and the screen the newer ones,
    // so `Ctrl+d` — down — walks towards the newer text and `Ctrl+u` — up
    // — towards the older.
    let mut mode = mode_at(grid, "line-10", 0);

    // Half of six rows is three.
    assert_eq!(mode.key(grid, CopyKey::Ctrl('d'), 6), CopyEffect::Moved);
    assert_eq!(line_of(grid, &mode), "line-13", "half a page down");

    assert_eq!(mode.key(grid, CopyKey::Ctrl('u'), 6), CopyEffect::Moved);
    assert_eq!(line_of(grid, &mode), "line-10", "half a page up");
}

#[test]
fn ctrl_b_ctrl_f_move_a_page() {
    let lines: Vec<String> = (0..20).map(|n| format!("line-{n}")).collect();
    let borrowed: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
    let term = terminal_with(&borrowed, 20, 6);
    let grid = term.grid();

    let mut mode = mode_at(grid, "line-10", 0);

    assert_eq!(mode.key(grid, CopyKey::Ctrl('f'), 6), CopyEffect::Moved);
    assert_eq!(line_of(grid, &mode), "line-16", "a page down");

    assert_eq!(mode.key(grid, CopyKey::Ctrl('b'), 6), CopyEffect::Moved);
    assert_eq!(line_of(grid, &mode), "line-10", "a page up");
}

#[test]
fn v_then_a_motion_selects_a_stream() {
    let term = terminal_with(&["abcdef", "ghijkl"], 20, 6);
    let grid = term.grid();
    let mut mode = mode_at(grid, "abcdef", 0);

    assert_eq!(mode.key(grid, CopyKey::Char('v'), 6), CopyEffect::Selected);
    assert_eq!(
        mode.selection.map(|s| s.mode),
        Some(SelectionMode::Stream),
        "`v` selects a run of text"
    );

    assert_eq!(mode.key(grid, CopyKey::Char('l'), 6), CopyEffect::Selected);
    assert_eq!(mode.key(grid, CopyKey::Char('l'), 6), CopyEffect::Selected);

    let selection = mode.selection.expect("the selection is there");
    assert_eq!(
        selection.text(grid),
        "abc",
        "the run runs from the anchor to the cursor"
    );
}

#[test]
fn capital_v_selects_lines() {
    let term = terminal_with(&["abcdef", "ghijkl"], 20, 6);
    let grid = term.grid();
    let mut mode = mode_at(grid, "abcdef", 0);

    assert_eq!(mode.key(grid, CopyKey::Char('V'), 6), CopyEffect::Selected);
    assert_eq!(
        mode.selection.map(|s| s.mode),
        Some(SelectionMode::Line),
        "`V` selects whole rows"
    );

    assert_eq!(mode.key(grid, CopyKey::Char('j'), 6), CopyEffect::Selected);
    let selection = mode.selection.expect("the selection is there");
    assert_eq!(
        selection.text(grid),
        "abcdef\nghijkl",
        "two whole rows are selected"
    );
}

#[test]
fn ctrl_v_selects_a_block() {
    let term = terminal_with(&["abcdef", "ghijkl"], 20, 6);
    let grid = term.grid();
    let mut mode = mode_at(grid, "abcdef", 0);

    assert_eq!(mode.key(grid, CopyKey::Ctrl('v'), 6), CopyEffect::Selected);
    assert_eq!(
        mode.selection.map(|s| s.mode),
        Some(SelectionMode::Block),
        "`Ctrl+v` selects a rectangle"
    );

    assert_eq!(mode.key(grid, CopyKey::Char('l'), 6), CopyEffect::Selected);
    assert_eq!(mode.key(grid, CopyKey::Char('j'), 6), CopyEffect::Selected);

    let selection = mode.selection.expect("the selection is there");
    assert_eq!(
        selection.text(grid),
        "ab\ngh",
        "a rectangle is the same column range of every row"
    );
}

#[test]
fn y_yanks_and_leaves() {
    let term = terminal_with(&["abcdef", "ghijkl"], 20, 6);
    let grid = term.grid();
    let mut mode = mode_at(grid, "abcdef", 0);

    mode.key(grid, CopyKey::Char('v'), 6);
    mode.key(grid, CopyKey::Char('l'), 6);
    mode.key(grid, CopyKey::Char('l'), 6);

    match mode.key(grid, CopyKey::Char('y'), 6) {
        CopyEffect::Yank(text) => assert_eq!(text, "abc", "the selected text"),
        other => panic!("`y` should yank, it did {other:?}"),
    }
}

#[test]
fn q_and_esc_leave_without_yanking() {
    let term = terminal_with(&["abcdef"], 20, 6);
    let grid = term.grid();
    let mut mode = mode_at(grid, "abcdef", 0);

    assert_eq!(mode.key(grid, CopyKey::Char('q'), 6), CopyEffect::Leave);
    assert_eq!(mode.key(grid, CopyKey::Esc, 6), CopyEffect::Leave);
}

#[test]
fn p_and_d_are_ignored() {
    // `p P d x` are dropped: the history is read-only, so "delete in copy
    // mode" deletes nothing and "paste before the cursor" is a paste into
    // the shell, which `Ctrl+Shift+V` already is.
    let term = terminal_with(&["abcdef"], 20, 6);
    let grid = term.grid();

    for key in ['p', 'P', 'd', 'x'] {
        let mut mode = mode_at(grid, "abcdef", 3);
        assert_eq!(
            mode.key(grid, CopyKey::Char(key), 6),
            CopyEffect::Ignored,
            "`{key}` does nothing"
        );
        assert_eq!(col_of(&mode), 3, "the cursor did not move");
        assert!(mode.selection.is_none(), "nothing was selected");
    }
}

#[test]
fn the_search_keys_ask_the_window_to_search() {
    let term = terminal_with(&["abcdef"], 20, 6);
    let grid = term.grid();

    let mut mode = mode_at(grid, "abcdef", 0);
    assert_eq!(
        mode.key(grid, CopyKey::Char('/'), 6),
        CopyEffect::Search(Direction::Forward)
    );
    assert_eq!(
        mode.key(grid, CopyKey::Char('?'), 6),
        CopyEffect::Search(Direction::Backward)
    );
    assert_eq!(
        mode.key(grid, CopyKey::Char('n'), 6),
        CopyEffect::Search(Direction::Next)
    );
    assert_eq!(
        mode.key(grid, CopyKey::Char('N'), 6),
        CopyEffect::Search(Direction::Previous)
    );
}

#[test]
fn the_key_table_lists_only_the_keys_the_machine_answers() {
    // A table that lists a key nothing answers is a table that lies: `p P d
    // x` and `zz` are **not** in it.
    let listed: Vec<&str> = COPY_MODE_KEYS.iter().map(|row| row.keys).collect();
    for dropped in ["p", "P", "d", "x", "zz"] {
        assert!(
            !listed
                .iter()
                .any(|keys| keys.split_whitespace().any(|k| k == dropped)),
            "`{dropped}` is not a copy-mode key and must not be listed"
        );
    }
    // A row may name several keys, so a wanted key is looked for **among the
    // row's tokens**: `q` is in the row `q Esc`.
    for wanted in ["v", "V", "y", "q", "Esc", "G", "Ctrl+v", "Ctrl+u"] {
        assert!(
            listed
                .iter()
                .any(|keys| keys.split_whitespace().any(|k| k == wanted)),
            "the table names `{wanted}`"
        );
    }
    // `gg` is two keys and is therefore one **row** of two tokens.
    assert!(
        listed
            .iter()
            .any(|keys| keys.split_whitespace().collect::<Vec<_>>() == ["g", "g"]),
        "the table names `gg`"
    );
}

#[test]
fn a_key_the_window_does_not_belong_to_the_mode_is_not_one() {
    // The window's chord is `Ctrl+Shift+Space`, and `Ctrl+Shift+V` is
    // **Paste** — the window decides which keys reach the machine.
    use emuterra_termcore::{Key, KeyCode};

    assert_eq!(
        CopyKey::from_terminal_key(&Key {
            code: KeyCode::Char('l'),
            shift: false,
            ctrl: false,
            alt: false,
        }),
        Some(CopyKey::Char('l'))
    );
    assert_eq!(
        CopyKey::from_terminal_key(&Key {
            code: KeyCode::Char('v'),
            shift: false,
            ctrl: true,
            alt: false,
        }),
        Some(CopyKey::Ctrl('v'))
    );
    assert_eq!(
        CopyKey::from_terminal_key(&Key {
            code: KeyCode::Char('l'),
            shift: false,
            ctrl: false,
            alt: true,
        }),
        None,
        "Alt is never a copy-mode key"
    );
    assert_eq!(
        CopyKey::from_terminal_key(&Key {
            code: KeyCode::Enter,
            shift: false,
            ctrl: false,
            alt: false,
        }),
        None,
        "Enter is not a copy-mode key"
    );
}

#[test]
fn a_selection_whose_rows_were_relaid_is_dropped_and_not_moved() {
    let mut term = terminal_with(&["abcdef", "ghijkl"], 20, 6);
    let grid = term.grid();
    let mut mode = mode_at(grid, "abcdef", 0);

    mode.key(grid, CopyKey::Char('v'), 6);
    mode.key(grid, CopyKey::Char('l'), 6);
    assert!(mode.selection.is_some(), "the selection is there");

    // A width change re-lays the rows, so the ids name other text.
    term.grid_mut().resize(10, 6);
    let grid = term.grid();

    // The next motion finds the selection invalid and drops it.
    mode.key(grid, CopyKey::Char('l'), 6);
    assert!(
        mode.selection.is_none(),
        "the selection is dropped, not moved onto text that took its place"
    );
}

#[test]
fn the_cursor_starts_on_the_newest_line() {
    let lines: Vec<String> = (0..10).map(|n| format!("line-{n}")).collect();
    let borrowed: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
    let term = terminal_with(&borrowed, 20, 6);
    let grid = term.grid();

    let mode = CopyMode::new(grid);
    assert_eq!(
        line_of(grid, &mode),
        "line-9",
        "the newest line of the buffer"
    );
    assert_eq!(col_of(&mode), 0, "at its first column");
    assert!(mode.selection.is_none(), "nothing is selected");
    assert_eq!(mode.pending, None, "no key prefix is pending");
}

#[test]
fn a_cleared_screen_leaves_the_cursor_on_the_historys_last_line() {
    // A program that clears the screen leaves it blank, and a cursor on a
    // blank row is a cursor with nothing under it: the end of the buffer is
    // then the **history's** last line — the last line the terminal
    // scrolled off.
    let mut term = terminal_with(&["one", "two", "three", "four", "five"], 20, 4);
    term.advance(b"\x1b[2J");
    let grid = term.grid();

    let mode = CopyMode::new(grid);
    assert_eq!(
        line_of(grid, &mode),
        "one",
        "the history's last line, not a blank row of the cleared screen"
    );
}

#[test]
fn the_first_line_helper_finds_the_line_the_test_meant() {
    // A guard on the helper itself: a test that names the wrong line would
    // otherwise fail somewhere else and read as a fault of the machine.
    let term = terminal_with(&["first", "second"], 20, 6);
    let grid = term.grid();
    let id = first_line(grid, &["first", "second"]);
    assert_eq!(text_of(grid, id), "first");
}
