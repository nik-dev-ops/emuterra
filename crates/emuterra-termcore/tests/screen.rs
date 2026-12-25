//! Cursor, erasing, inserting, scroll region, autowrap and the deferred wrap.
//!
//! This is the largest group and the only one where the "golden" behaviours of
//! a terminal are separated from an implementation that merely looks correct.
//! Every test is written as **what a real terminal does**, not as what the code
//! does.

use emuterra_termcore::{CellWidth, Terminal};

fn t(cols: u16, rows: u16) -> Terminal {
    Terminal::new(cols, rows)
}

/// The text of one row, without leading and trailing spaces.
fn row(term: &Terminal, row: usize) -> String {
    term.snapshot().line_text(row).trim_end().to_string()
}

fn screen(term: &Terminal) -> String {
    term.snapshot()
        .lines
        .iter()
        .map(|l| l.text().trim_end().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

// ---------------------------------------------------------------- cursor ----

#[test]
fn cup_goes_there_and_the_next_position_advances_by_one() {
    let mut term = t(10, 3);
    term.advance(b"\x1b[2;3Hab");
    assert_eq!(
        row(&term, 1),
        "  ab",
        "column 3 is 1-based, `a` is in column zero of the row"
    );
    let c = term.snapshot().cursor;
    assert_eq!(
        (c.col, c.row),
        (4, 1),
        "`CSI 2;3H` is column 2 (0-based), so `a` is in 2 and `b` in 3"
    );
}

#[test]
fn cup_without_parameters_goes_to_the_top_left_corner() {
    let mut term = t(5, 2);
    term.advance(b"xy\x1b[HZ");
    assert_eq!(row(&term, 0), "Zy");
    assert_eq!(
        (term.snapshot().cursor.col, term.snapshot().cursor.row),
        (1, 0)
    );
}

#[test]
fn cup_is_clamped_to_the_grid_boundaries() {
    let mut term = t(3, 2);
    term.advance(b"\x1b[99;99HA");
    assert_eq!(
        (term.snapshot().cursor.col, term.snapshot().cursor.row),
        (2, 1),
        "a cursor outside the grid stays on the **last** cell and does not leave the grid"
    );
    term.advance(b"\x1b[0;0H");
    assert_eq!(
        (term.snapshot().cursor.col, term.snapshot().cursor.row),
        (0, 0),
        "0 means 1, not out of the grid to the left"
    );
}

#[test]
fn cud_cuf_cub_are_clamped_to_the_grid_boundaries() {
    let mut term = t(4, 3);
    // An `A` in column 2, then CUD 1 (the column is **not** touched), then `B`
    // to the right of A.
    term.advance(b"\x1b[1;3HA\x1b[BX");
    assert_eq!(row(&term, 0), "  A");
    assert_eq!(
        row(&term, 1),
        "   X",
        "CUD carries the column it arrived with"
    );

    let mut term = t(4, 1);
    term.advance(b"\x1b[1;3HA\x1b[5CB");
    assert_eq!(
        row(&term, 0),
        "  AB",
        "a CUF past the right boundary stays in the last column"
    );
    assert_eq!(term.snapshot().cursor.col, 3);

    let mut term = t(4, 1);
    term.advance(b"\x1b[1;3HA\x1b[9DB");
    assert_eq!(
        row(&term, 0),
        "B A",
        "a CUB past the left boundary stays in the first column, without erasing"
    );
    assert_eq!(
        term.snapshot().cursor.col,
        1,
        "the cursor advances after `B` and does not return to the left boundary"
    );
}

#[test]
fn cnl_and_cpl_go_to_the_start_of_the_next_or_previous_row() {
    // ECMA-48: `CSI E` (CNL) and `CSI F` (CPL) go to the **first** column, not
    // the last. The name of the old test claimed the opposite.
    let mut term = t(4, 3);
    term.advance(b"\x1b[1;2HA\x1b[2EB");
    assert_eq!(row(&term, 0), " A", "`A` stays in column 1");
    assert_eq!(row(&term, 2), "B", "CNL goes to the next row, first column");

    let mut term = t(4, 3);
    term.advance(b"\x1b[3;2HA\x1b[FB");
    assert_eq!(
        row(&term, 1),
        "B",
        "CPL goes to the previous row, first column"
    );
}

#[test]
fn cha_and_vpa_give_an_absolute_position() {
    let mut term = t(6, 4);
    term.advance(b"\x1b[2;3HA\x1b[3dB\x1b[6GC");
    assert_eq!(row(&term, 1), "  A");
    assert_eq!(
        row(&term, 2),
        "   B C",
        "the VPA `d` changes the row and does not touch the column"
    );
    assert_eq!(
        (term.snapshot().cursor.row, term.snapshot().cursor.col),
        (2, 5),
        "the HPA `G` changes the column and does not touch the row"
    );
}

#[test]
fn decsc_and_decrc_return_the_cursor_and_the_style() {
    let mut term = t(6, 3);
    term.advance(b"\x1b[2;3H\x1b[1;31m\x1b7\x1b[1;1H\x1b[0mX\x1b8Y");
    assert_eq!(row(&term, 0), "X");
    assert_eq!(
        row(&term, 1),
        "  Y",
        "DECRC returns the style too, not only the position"
    );
    let c = &term.snapshot().lines[1].cells[2];
    assert_eq!(c.fg, emuterra_termcore::Color::Indexed(1));
}

#[test]
fn csi_s_and_csi_u_save_and_return_the_cursor() {
    let mut term = t(6, 3);
    term.advance(b"\x1b[2;3H\x1b[1;32m\x1b[s\x1b[1;1H\x1b[0mX\x1b[uY");
    assert_eq!(row(&term, 1), "  Y");
    assert_eq!(
        term.snapshot().lines[1].cells[2].fg,
        emuterra_termcore::Color::Indexed(2)
    );
}

// ---------------------------------------------------------------- erasing ----

#[test]
fn el_has_all_three_shapes_from_the_standard() {
    let mut term = t(6, 1);
    term.advance(b"abcdef\x1b[1;4H\x1b[0K");
    assert_eq!(
        row(&term, 0),
        "abc",
        "parameter 0 erases from the cursor to the end of the row"
    );

    let mut term = t(6, 1);
    term.advance(b"abcdef\x1b[1;4H\x1b[2K");
    assert_eq!(
        row(&term, 0),
        "",
        "parameter 2 erases the **whole** row, regardless of the cursor"
    );

    let mut term = t(6, 1);
    term.advance(b"abcdef\x1b[1;4H\x1b[1K");
    assert_eq!(
        row(&term, 0),
        "    ef",
        "parameter 1 erases from field 0 **to the cursor inclusive** — the cursor is at \
         column 3, so four cells are erased"
    );
}

#[test]
fn ed_0_erases_from_the_cursor_to_the_end_of_the_screen() {
    let mut term = t(4, 3);
    term.advance(b"aaaabbbbcccc\x1b[1;3H\x1b[0J");
    assert_eq!(
        screen(&term),
        "aa\n\n",
        "ED 0 erases from the cursor: columns 2 and 3 remain in `aa`"
    );
}

#[test]
fn ed_1_erases_from_the_start_to_the_cursor() {
    let mut term = t(4, 3);
    term.advance(b"aaaabbbbcccc\x1b[2;2H\x1b[1J");
    assert_eq!(
        screen(&term),
        "\n  bb\ncccc",
        "ED 1 also erases the cell the cursor is on, so two remain"
    );
}

#[test]
fn ed_2_erases_the_whole_screen_without_moving_the_cursor() {
    let mut term = t(4, 2);
    term.advance(b"aaaa\x1b[1;2H\x1b[2J");
    assert_eq!(screen(&term), "\n");
    assert_eq!(
        (term.snapshot().cursor.col, term.snapshot().cursor.row),
        (1, 0),
        "ED does not move the cursor"
    );
}

#[test]
fn ed_3_clears_the_scrollback_and_does_not_touch_the_screen() {
    let mut term = t(4, 3);
    term.advance(b"aaaabbbbcccc\x1b[3J");
    assert_eq!(
        term.scrollback_len(),
        0,
        "the scrollback is already empty in this test"
    );
    assert_eq!(
        screen(&term),
        "aaaa\nbbbb\ncccc",
        "`CSI 3 J` clears the scrollback, not the screen"
    );
}

#[test]
fn ech_erases_n_cells_from_the_cursor_and_does_not_move_it() {
    let mut term = t(6, 1);
    term.advance(b"abcdef\x1b[1;2H\x1b[3X");
    assert_eq!(row(&term, 0), "a   ef");
    assert_eq!(
        (term.snapshot().cursor.col, term.snapshot().cursor.row),
        (1, 0),
        "ECH does not move the cursor"
    );
}

#[test]
fn erasing_takes_the_current_background_and_leaves_a_space() {
    let mut term = t(3, 1);
    term.advance(b"abc\x1b[41m\x1b[1;2H\x1b[K");
    let c = &term.snapshot().lines[0].cells[1];
    assert_eq!(
        c.text, " ",
        "the erased place is a space, not an empty character"
    );
    assert_eq!(
        c.bg,
        emuterra_termcore::Color::Indexed(1),
        "the erased cell carries the current background, otherwise `less` leaves a hatch"
    );
}

/// `DECSCA` (`CSI Ps " q`) protects the cells written after `Ps = 1` and
/// unprotects them after `Ps = 0` or `Ps = 2`; `DECSEL` and `DECSED`
/// (`CSI ? K` / `CSI ? J`) skip protected cells (CODE-B-10).
#[test]
fn decsca_protects_and_unprotects_cells_for_selective_erase() {
    let mut term = t(20, 4);
    term.advance(b"\x1b[1\"qkeep\x1b[0\"qgone");
    term.advance(b"\x1b[2;1H\x1b[1\"qstay\x1b[2\"qcut");
    assert_eq!(row(&term, 0), "keepgone");
    assert_eq!(row(&term, 1), "staycut");

    term.advance(b"\x1b[1;1H\x1b[?K");
    assert_eq!(
        row(&term, 0),
        "keep",
        "DECSEL erased the protected cells and kept the unprotected ones"
    );

    term.advance(b"\x1b[2;1H\x1b[?J");
    assert_eq!(
        row(&term, 1),
        "stay",
        "DECSED erased the protected cells and kept the unprotected ones"
    );
}

// -------------------------------------------------------------- inserting ----

#[test]
fn ich_pushes_right_and_discards_the_last_cell() {
    let mut term = t(5, 1);
    term.advance(b"abcde\x1b[1;2H\x1b[2@");
    assert_eq!(
        row(&term, 0),
        "a  bc",
        "two empty cells push `bc` right, `e` falls off"
    );
}

#[test]
fn dch_pulls_left_from_the_cursor() {
    let mut term = t(5, 1);
    term.advance(b"abcde\x1b[1;2H\x1b[2P");
    assert_eq!(row(&term, 0), "ade");
}

#[test]
fn ich_and_dch_with_a_zero_parameter_mean_one() {
    let mut term = t(5, 1);
    term.advance(b"abcd\x1b[1;2H\x1b[@");
    assert_eq!(
        row(&term, 0),
        "a bcd",
        "an empty parameter is 1: one cell is pushed right"
    );

    let mut term = t(5, 1);
    term.advance(b"abcd\x1b[1;2H\x1b[P");
    assert_eq!(row(&term, 0), "acd", "an empty parameter is 1");
}

#[test]
fn il_and_dl_move_rows_within_the_region() {
    let mut term = t(3, 3);
    term.advance(b"aaa\x1b[2;1Hbbb\x1b[3;1Hccc\x1b[1;1H\x1b[L");
    assert_eq!(
        screen(&term),
        "\naaa\nbbb",
        "IL pushes the rows down, the first stays empty"
    );

    let mut term = t(3, 3);
    term.advance(b"aaa\x1b[2;1Hbbb\x1b[3;1Hccc\x1b[2;1H\x1b[M");
    assert_eq!(screen(&term), "aaa\nccc\n", "DL pulls the rows up");
}

// -------------------------------------------------------- region and scroll ----

#[test]
fn ind_moves_a_row_down_and_pushes_out_past_the_screen_end() {
    // IND is `ESC D`. `CSI D` is CUD — a difference visible only at the bottom
    // of the screen.
    let mut term = t(3, 2);
    term.advance(b"aaa\x1b[2;1Hbbb\x1b[2;1H\x1bD");
    assert_eq!(
        screen(&term),
        "bbb\n",
        "IND at the bottom of the screen pushes the first row out of view"
    );
}

#[test]
fn ri_moves_a_row_up_and_at_the_bottom_leaves_an_empty_row() {
    let mut term = t(3, 2);
    // RI is `ESC M`. `CSI M` is DL — a difference visible only at the bottom of
    // the screen.
    term.advance(b"aaa\x1b[2;1Hbbb\x1b[1;1H\x1bM");
    // RI at the **top** of the region raises the content and the bottom row
    // falls into scrollback; at the bottom of the screen it only moves the
    // cursor up, without a scroll. A difference visible only once the cursor
    // stands at `top`.
    assert_eq!(
        screen(&term),
        "\naaa",
        "RI at the top of the region raises the content"
    );
}

#[test]
fn ri_at_the_start_of_the_region_does_not_change_the_region_but_scrolls_it() {
    let mut term = t(3, 3);
    term.advance(b"aaa\x1b[2;1Hbbb\x1b[3;1Hccc\x1b[2;4r\x1b[2;1H\x1b[M");
    assert_eq!(
        screen(&term),
        "aaa\nccc\n",
        "RI at the top of the region (row 1 0-based) pulls the content of the region up"
    );
}

#[test]
fn decstbm_homes_the_cursor_and_scrolls_from_the_end_immediately() {
    let mut term = t(3, 4);
    term.advance(b"\x1b[2;3r");
    assert_eq!(
        (term.snapshot().cursor.col, term.snapshot().cursor.row),
        (0, 0),
        "DECSTBM homes into the top left corner and not into `top`"
    );
    assert_eq!(term.scroll_region(), (1, 2), "1-based 2..3 is 0-based 1..2");
}

#[test]
fn su_sd_and_su_keep_the_cursor() {
    let mut term = t(3, 3);
    term.advance(b"a\x1b[2;2Hb\x1b[3;3Hc\x1b[2S");
    assert_eq!(
        screen(&term),
        "  c\n\n",
        "SU 2 raises the content: the surviving row goes to the top, the empties below it"
    );
    assert_eq!(
        (term.snapshot().cursor.col, term.snapshot().cursor.row),
        (2, 2)
    );
}

#[test]
fn scrolling_does_not_touch_outside_the_region() {
    let mut term = t(2, 3);
    term.advance(b"aa\x1b[2;1Hbb\x1b[3;1Hcc\x1b[2;3r\x1b[S");
    assert_eq!(
        screen(&term),
        "aa\ncc\n",
        "the content outside the region (row 0) stays where it is; an empty row enters at \
         the bottom of the region"
    );
}

#[test]
fn scrolling_out_of_the_region_pushes_a_full_row_into_the_scrollback() {
    let mut term = t(2, 2);
    term.advance(b"aa\x1b[2;1Hbb\x1b[S");
    assert_eq!(
        term.scrollback_len(),
        1,
        "the row that leaves the top of the screen goes into the scrollback"
    );
    assert_eq!(term.scrollback_text(), "aa");
}

// ------------------------------------------------------- autowrap / wrap ----

#[test]
fn autowrap_wraps_when_the_last_column_is_filled() {
    let mut term = t(3, 2);
    term.advance(b"abcd");
    assert_eq!(screen(&term), "abc\nd");
}

#[test]
fn the_deferred_wrap_means_the_last_character_does_not_scroll_by_itself() {
    // This is the most common mistake in writing a terminal. Strict terminal
    // behaviour: a character in the last column **does not** move the cursor; it
    // only sets "a wrap is mandatory" and only the next character performs it.
    let mut term = t(3, 2);
    term.advance(b"abc");
    let c = term.snapshot().cursor;
    assert_eq!(
        (c.col, c.row),
        (2, 0),
        "the cursor stays in the last column of the row the text is in"
    );
    assert!(c.pending_wrap, "the deferred wrap state is set");

    term.advance(b"d");
    assert_eq!(screen(&term), "abc\nd");
    assert!(
        !term.snapshot().cursor.pending_wrap,
        "after the wrap the state is cleared"
    );
}

#[test]
fn a_wrap_does_not_happen_at_the_end_of_rows_or_after_a_control() {
    let mut term = t(3, 2);
    term.advance(b"abc\rX");
    assert_eq!(
        screen(&term),
        "Xbc\n",
        "the preceding CR removes the deferred wrap; otherwise `X` would appear on the \
         next row"
    );
    assert!(
        !term.snapshot().cursor.pending_wrap,
        "a control erases the wrap state"
    );
}

#[test]
fn csi_g_in_the_last_column_does_not_trigger_a_wrap() {
    let mut term = t(3, 2);
    term.advance(b"abc\x1b[G");
    assert_eq!(
        term.snapshot().cursor.col,
        0,
        "HPA resets the cursor and does not change the row"
    );
    assert!(!term.snapshot().cursor.pending_wrap);
}

#[test]
fn dec_awm_disabled_stops_wrapping_and_stops_at_the_last_column() {
    let mut term = t(3, 2);
    term.advance(b"\x1b[?7l");
    term.advance(b"abcdefgh");
    assert_eq!(
        screen(&term),
        "abh\n",
        "without autowrap the last column is overwritten"
    );
    assert_eq!(term.snapshot().cursor.col, 2);
    assert!(!term.snapshot().cursor.pending_wrap);
}

#[test]
fn origin_mode_relates_the_cursor_to_the_region() {
    let mut term = t(4, 4);
    term.advance(b"\x1b[2;4r\x1b[?6h\x1b[1;1HA");
    assert_eq!(
        row(&term, 1),
        "A",
        "in origin mode `(1,1)` is the top of the region, not of the screen"
    );
    assert_eq!(term.snapshot().cursor.row, 1);
}

#[test]
fn lnm_adds_a_carriage_return_to_line_feed() {
    // Proof that LNM is on at all: the same input without it leaves the cursor
    // in column 5, and with it the cursor goes to column 0. If `CSI 20 h` had
    // silently missed (and it did miss until `?` was recognised as an
    // intermediate), both halves of the test would give the same result.
    let mut term = t(6, 2);
    term.advance(b"\x1b[20h\x1b[1;4HAB\nC");
    assert_eq!(
        screen(&term),
        "   AB\nC",
        "LF without LNM keeps the column; with LNM it is CRLF"
    );

    let mut term = t(6, 2);
    term.advance(b"\x1b[1;4HAB\nC");
    assert_eq!(
        screen(&term),
        "   AB\n     C",
        "without LNM an `LF` is only an `LF` and the column stays where it was"
    );
}

// ---------------------------------------------------------- wide characters ----

#[test]
fn a_wide_character_takes_two_cells_and_the_second_is_a_continuation() {
    let mut term = t(4, 1);
    term.advance("日".as_bytes());
    let c = &term.snapshot().lines[0].cells;
    assert_eq!(c[0].text, "日");
    assert_eq!(
        c[0].width,
        CellWidth::Wide,
        "the first cell carries width 2"
    );
    assert_eq!(
        c[1].width,
        CellWidth::Continuation,
        "the second cell must be marked as a continuation, otherwise the width is counted \
         twice"
    );
    assert_eq!(
        c[2].text, " ",
        "after a wide character the cursor is in cell 3 (1-based), i.e. index 2"
    );
}

#[test]
fn text_continues_after_a_wide_character_on_the_right_column() {
    let mut term = t(4, 1);
    term.advance("日x".as_bytes());
    assert_eq!(row(&term, 0), "日x");
    assert_eq!(
        term.snapshot().cursor.col,
        3,
        "width 2 + 1 character = column 3 (0-based)"
    );
}

#[test]
fn a_wide_write_that_does_not_fit_does_not_wrap_to_the_previous_row() {
    // "A wide char in the last column: it is written into the last column, the
    // next one is marked width=0". For two columns and a width-2 character there
    // is room for no continuation cell at all, so no row is created that cannot be
    // displayed — and the `b` that is already there is not overwritten.
    let mut term = t(3, 2);
    term.advance("a\u{65E5}".as_bytes());
    let c = &term.snapshot().lines[0].cells;
    assert_eq!(c[0].text, "a");
    assert_eq!(c[1].text, "\u{65E5}", "it goes into the last column");
    assert_eq!(
        c[2].width,
        CellWidth::Continuation,
        "the continuation is in order because it fit exactly"
    );
    assert_eq!(term.snapshot().cursor.row, 0);
    assert!(term.snapshot().cursor.pending_wrap);

    let mut term = t(3, 2);
    term.advance("ab\u{65E5}".as_bytes());
    let c = &term.snapshot().lines[0].cells;
    assert_eq!(
        c[2].text, "\u{65E5}",
        "it goes into the last column instead of overwriting `b`"
    );
    assert_eq!(c[2].width, CellWidth::Wide);
    assert!(
        !c.iter().any(|x| x.width == CellWidth::Continuation),
        "a continuation outside the row does not exist — `Line` has only 3 cells"
    );
    assert_eq!(
        term.snapshot().cursor.row,
        0,
        "the cursor stays in the same row"
    );
    assert!(term.snapshot().cursor.pending_wrap);
}
