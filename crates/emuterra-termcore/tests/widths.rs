//! Combining characters, ZWJ emoji, CJK and the anti-DoS limit.

use emuterra_termcore::{CellWidth, Terminal};

fn t(cols: u16, rows: u16) -> Terminal {
    Terminal::new(cols, rows)
}

fn text(term: &Terminal, row: usize, col: usize) -> String {
    term.snapshot().lines[row].cells[col].text.clone()
}

#[test]
fn a_combining_character_is_added_to_the_previous_cell_and_does_not_move_the_cursor() {
    let mut term = t(4, 1);
    term.advance("e\u{0301}".as_bytes());
    assert_eq!(
        text(&term, 0, 0),
        "e\u{0301}",
        "the cell holds the whole grapheme cluster and not a precomposed `é`"
    );
    assert_eq!(
        term.snapshot().cursor.col,
        1,
        "a combining character takes no column"
    );
    assert_eq!(text(&term, 0, 1), " ");
}

#[test]
fn a_combining_character_at_the_start_of_a_row_is_written_separately() {
    // "If there is no previous one → it is written on its own". Otherwise the
    // first character of a row would silently destroy the content of the
    // previous line.
    let mut term = t(4, 1);
    term.advance("\u{0301}".as_bytes());
    assert_eq!(text(&term, 0, 0), "\u{0301}");
    assert_eq!(
        term.snapshot().cursor.col,
        1,
        "a standalone character takes one column"
    );
}

#[test]
fn a_combining_character_after_a_wide_character_goes_onto_the_wide_character() {
    let mut term = t(4, 1);
    term.advance("\u{65E5}\u{0301}".as_bytes());
    assert_eq!(
        text(&term, 0, 0),
        "\u{65E5}\u{0301}",
        "the mark goes onto the base character"
    );
    assert_eq!(
        term.snapshot().lines[0].cells[1].width,
        CellWidth::Continuation,
        "the width stays 2: a mark does not change the width"
    );
    assert_eq!(term.snapshot().cursor.col, 2);
}

#[test]
fn zalgo_is_allowed_up_to_the_limit_of_15_marks() {
    // "At most 15 marks per cell (anti-DoS)".
    let mut term = t(2, 1);
    let mut s = String::from("a");
    for _ in 0..15 {
        s.push('\u{0300}');
    }
    term.advance(s.as_bytes());
    let obtained = text(&term, 0, 0);
    assert_eq!(
        obtained.chars().count(),
        16,
        "base character + 15 marks; refusing before the 15th mark ignores the plan"
    );
    assert_eq!(term.snapshot().cursor.col, 1);
}

#[test]
fn more_than_15_marks_is_refused_and_does_not_grow() {
    let mut term = t(2, 1);
    let mut s = String::from("a");
    for _ in 0..500 {
        s.push('\u{0300}');
    }
    term.advance(s.as_bytes());
    let obtained = text(&term, 0, 0);
    assert_eq!(
        obtained.chars().count(),
        16,
        "a malicious server can send endless marks; the cell grows only up to the limit"
    );
    assert_eq!(
        term.snapshot().cursor.col,
        1,
        "refused marks do not move the cursor"
    );
}

#[test]
fn a_zwj_emoji_is_one_wide_cell() {
    // 👨‍👩‍👦 is three wide characters joined by ZWJs; a real terminal displays one
    // grapheme of width 2. A character-by-character width computation gives 6
    // and breaks every row after it.
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F466}";
    let mut term = t(6, 1);
    term.advance(family.as_bytes());
    let c = &term.snapshot().lines[0].cells;
    assert_eq!(c[0].width, CellWidth::Wide, "the cluster is one wide cell");
    assert_eq!(c[1].width, CellWidth::Continuation);
    assert_eq!(c[2].text, " ", "the cluster takes exactly two cells");
    assert_eq!(
        term.snapshot().cursor.col,
        2,
        "the cursor is after the cluster, not after six cells"
    );
}

#[test]
fn text_after_a_zwj_emoji_continues_immediately_after_it() {
    let mut term = t(6, 1);
    term.advance("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F466}x".as_bytes());
    assert_eq!(
        term.snapshot().line_text(0).trim_end(),
        "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F466}x",
        "an ordinary letter after the emoji arrives in column 2, not column 6"
    );
}

#[test]
fn a_variation_selector_does_not_change_the_width() {
    let mut term = t(4, 1);
    term.advance("\u{2764}\u{FE0F}".as_bytes());
    let c = &term.snapshot().lines[0].cells;
    assert_eq!(c[0].width, CellWidth::Normal, "the base U+2764 is width 1");
    assert_eq!(term.snapshot().cursor.col, 1);
}

#[test]
fn overwriting_the_first_half_of_a_wide_character_erases_the_continuation_too() {
    let mut term = t(4, 1);
    term.advance("日".as_bytes());
    term.advance(b"\x1b[1;1HX");
    let c = &term.snapshot().lines[0].cells;
    assert_eq!(c[0].text, "X");
    assert_eq!(
        c[1].width,
        CellWidth::Normal,
        "writing over the first half of a wide character must turn the continuation \
         into an ordinary cell, otherwise a half glyph remains that the renderer \
         does not know how to repair"
    );
    assert_eq!(term.snapshot().line_text(0).trim_end(), "X");
}

#[test]
fn the_content_of_a_cell_with_different_styles_stays_in_one_cluster() {
    // The SGR changes between the base character and the mark: the cluster must
    // stay in one cell, and the base character carries the style in which it was
    // printed.
    let mut term = t(4, 1);
    term.advance("\x1b[1;31mA\x1b[0m\u{0301}".as_bytes());
    let c = &term.snapshot().lines[0].cells[0];
    assert_eq!(
        c.text, "A\u{0301}",
        "the cluster stays whole even though the mark came under a different SGR"
    );
    assert_eq!(
        c.fg,
        emuterra_termcore::Color::Indexed(1),
        "the style of the base character remains"
    );
}

#[test]
fn erasing_a_cell_erases_the_cluster_with_it() {
    let mut term = t(4, 1);
    term.advance("e\u{0301}".as_bytes());
    term.advance(b"\x1b[1;1H\x1b[K");
    assert_eq!(
        term.snapshot().lines[0].cells[0].text,
        " ",
        "after EL the first cell is empty; a combining character must not survive the \
         erase"
    );
}
