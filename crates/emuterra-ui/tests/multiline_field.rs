//! A multi-line field — Enter is a newline, Ctrl+Enter submits, the caret moves
//! by line, the text wraps by word at the value column and scrolls inside its rows,
//! and a paste with CRLF is stored with LF.

use emuterra_ui::field::{Field, FieldKey};
use emuterra_ui::modal::{Modal, ModalOutcome, ModalRow};

fn width_of(s: &str) -> f32 {
    s.chars().count() as f32 * 8.0
}

fn modal_with(field: Field) -> Modal {
    let mut m = Modal::new(
        "Note",
        vec![ModalRow::Input {
            key: "note".into(),
            label: "Note".into(),
            field,
        }],
    );
    m.focus = 0;
    m
}

#[test]
fn enter_is_a_newline_and_ctrl_enter_submits() {
    let mut m = modal_with(Field::with_text("one").multiline(4));
    assert_eq!(m.key(FieldKey::Submit), ModalOutcome::Keep);
    m.key(FieldKey::Char('x'));
    let ModalRow::Input { field, .. } = &m.rows[0] else {
        unreachable!()
    };
    assert_eq!(
        field.value(),
        "one\nx",
        "the stored value has a real newline"
    );
    assert_eq!(m.key(FieldKey::SubmitForm), ModalOutcome::Submit);
    // a single-line field is unchanged: Enter submits
    let mut single = modal_with(Field::with_text("one"));
    assert_eq!(single.key(FieldKey::Submit), ModalOutcome::Submit);
}

#[test]
fn a_paste_with_crlf_is_stored_with_lf() {
    let mut f = Field::default().multiline(3);
    f.insert_str("a\r\nb\rc");
    assert_eq!(f.value(), "a\nb\nc");
}

#[test]
fn text_wraps_by_word_at_the_column_width() {
    let f = Field::with_text("alpha beta gamma\ndelta").multiline(4);
    // 10 characters wide: "alpha beta" / "gamma" / "delta"
    let lines = f.wrapped_lines(&width_of, 80.0);
    let text: Vec<String> = lines
        .iter()
        .map(|&(a, b)| f.value().chars().skip(a).take(b - a).collect::<String>())
        .collect();
    assert_eq!(text, vec!["alpha beta", "gamma", "delta"]);
}

#[test]
fn the_caret_moves_by_line_and_keeps_its_column() {
    let mut f = Field::with_text("abcdef\nxy\nghijkl").multiline(4);
    f.set_caret(4); // line 0, column 4
    f.move_line(1, &width_of, 400.0);
    assert_eq!(f.caret(), 6 + 1 + 2, "the short line ends at its end");
    f.move_line(1, &width_of, 400.0);
    assert_eq!(
        f.caret(),
        6 + 1 + 2 + 1 + 2,
        "the third line, column clamped from 2"
    );
    f.move_line(-1, &width_of, 400.0);
    f.move_line(-1, &width_of, 400.0);
    f.move_line(-1, &width_of, 400.0);
    assert_eq!(f.caret(), 2, "the first line cannot go higher");
}

#[test]
fn the_view_scrolls_to_keep_the_caret_in_its_rows() {
    let mut f = Field::with_text("1\n2\n3\n4\n5\n6").multiline(3);
    f.set_caret(0);
    assert_eq!(f.first_visible_line(&width_of, 400.0), 0);
    f.set_caret(f.value().chars().count());
    assert_eq!(
        f.first_visible_line(&width_of, 400.0),
        3,
        "the last three lines show"
    );
}

#[test]
fn up_and_down_keys_work_in_a_multiline_row_only() {
    let mut m = modal_with(Field::with_text("ab\ncd").multiline(3));
    // the model's own key moves by logical line
    m.key(FieldKey::Up);
    let ModalRow::Input { field, .. } = &m.rows[0] else {
        unreachable!()
    };
    assert_eq!(
        field.caret(),
        2,
        "the caret went from line 1 column 2 to line 0 column 2"
    );
    // the window, which can measure, moves by wrapped line
    let mut w = modal_with(Field::with_text("aaaa bbbb").multiline(3));
    assert!(
        w.multiline_move(-1, &width_of, 40.0),
        "a multiline row answers"
    );
    let ModalRow::Input { field, .. } = &w.rows[0] else {
        unreachable!()
    };
    assert_eq!(
        field.caret(),
        4,
        "wrapped at 5 columns: the caret rose to the first visual line"
    );
    let mut single = modal_with(Field::with_text("aaaa bbbb"));
    assert!(
        !single.multiline_move(-1, &width_of, 40.0),
        "a single-line row does not"
    );
    assert!(!single.focused_is_multiline());
    assert!(w.focused_is_multiline());
}
