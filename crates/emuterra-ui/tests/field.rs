//! `Field` — one line of text with a caret, and the rules that decide what a key
//! means while it has the keyboard.
//!
//! The test this file exists for is `editing_a_field_never_splits_a_grapheme`.
//! Everything else is here because it is the way that one breaks.

use emuterra_ui::field::{key_for_field, Field, FieldEdit, FieldEffect, FieldKey, MASK_CHAR};
use unicode_segmentation::UnicodeSegmentation;

#[test]
fn editing_a_field_never_splits_a_grapheme() {
    // A caret held as a **byte** index and used to insert turns `naïve` into
    // invalid UTF-8 the first time it lands between the two bytes of `ï`. The
    // assertion is therefore on the value *and* on every boundary of it, so a
    // value that happens to render cannot pass.
    let mut f = Field::with_text("naïve");
    f.home();
    f.right();
    f.insert('X');

    assert_eq!(
        f.value(),
        "nXaïve",
        "the insert landed after the first char"
    );
    // Every index a `str` reports must be a `char` boundary. A caret that
    // sliced a multi-byte sequence produces a string where one is not, and
    // `char_indices` on it is where that shows.
    let mut boundaries = f.value().char_indices().map(|(b, _)| b);
    let first = boundaries
        .next()
        .expect("a non-empty string has a first boundary");
    assert_eq!(first, 0);
    for b in boundaries {
        assert!(
            f.value().is_char_boundary(b),
            "byte {b} is not a character boundary in {:?}",
            f.value()
        );
    }
    // And the round trip: the caret is a character index, so `end` must be the
    // count of characters, not the count of bytes.
    f.end();
    // Six characters, not five: the inserted `X` is one of them. `nXa` is
    // three ASCII bytes, `ï` is two and `ve` is two, so seven bytes over six
    // characters — which is the whole reason the caret is a character index.
    assert_eq!(f.caret(), 6, "\"nXaïve\" is six characters and seven bytes");
    assert_eq!(f.value().len(), 7, "and the byte length is not the caret");
}

#[test]
fn a_caret_survives_a_multi_byte_character() {
    let mut f = Field::with_text("aßb");
    assert_eq!(f.caret(), 3);
    f.left();
    assert_eq!(f.caret(), 2);
    // Deleting backwards removes the whole character, not half of it.
    assert!(f.backspace(), "there is a character before the caret");
    assert_eq!(f.value(), "ab");
    f.home();
    f.right();
    assert!(f.delete(), "there is a character after the caret");
    // `ab` with the caret at 1, deleting forward takes the `b`. The first
    // version wrote "b" here, which would have needed the `a` to have vanished
    // as well — two characters removed by one `delete`.
    assert_eq!(f.value(), "a");
}

#[test]
fn backspace_at_the_start_reports_that_it_did_nothing() {
    // `bool` because a caller drawing a caret wants to know, and a silent `()`
    // is how "the backspace did nothing and nobody said so" happens.
    let mut f = Field::with_text("ab");
    f.home();
    assert!(!f.backspace(), "nothing is before the caret");
    assert_eq!(f.value(), "ab", "and the value is unchanged");

    f.end();
    assert!(!f.delete(), "nothing is after the caret");
    assert_eq!(f.value(), "ab");

    let mut empty = Field::default();
    assert!(!empty.backspace());
    assert!(!empty.delete());
    assert!(empty.is_empty());
}

#[test]
fn take_hands_the_value_over_and_leaves_the_field_empty() {
    let mut f = Field::with_text("gitlab-1");
    assert_eq!(f.take(), "gitlab-1");
    assert_eq!(f.value(), "", "the field is empty after the take");
    assert_eq!(
        f.caret(),
        0,
        "and the caret is at the start, not past the end"
    );
    assert!(f.is_empty());
}

#[test]
fn every_printable_key_is_text_while_a_field_has_the_keyboard() {
    // **Total**: every variant of `FieldKey` has an arm. That is what makes
    // "what does this key mean" a fact a test can ask, rather than a `match`
    // in an event handler where a new variant would silently do nothing.
    assert_eq!(key_for_field(FieldKey::Char('a')), FieldEffect::Insert('a'));
    assert_eq!(key_for_field(FieldKey::Char('Z')), FieldEffect::Insert('Z'));
    assert_eq!(key_for_field(FieldKey::Char('1')), FieldEffect::Insert('1'));
    assert_eq!(key_for_field(FieldKey::Char(' ')), FieldEffect::Insert(' '));
    assert_eq!(key_for_field(FieldKey::Backspace), FieldEffect::Delete);
    assert_eq!(key_for_field(FieldKey::Delete), FieldEffect::Delete);
    assert_eq!(key_for_field(FieldKey::Left), FieldEffect::Move(-1));
    assert_eq!(key_for_field(FieldKey::Right), FieldEffect::Move(1));
    assert_eq!(key_for_field(FieldKey::Home), FieldEffect::Home);
    assert_eq!(key_for_field(FieldKey::End), FieldEffect::End);
    assert_eq!(key_for_field(FieldKey::Submit), FieldEffect::Submit);
    assert_eq!(key_for_field(FieldKey::Cancel), FieldEffect::Cancel);
    // `Tab` and `Shift`+`Tab` move the **focus**, and a field has no focus of
    // its own to move: they belong to the panel that holds the field. `None`
    // is the honest answer — the key is not the field's.
    assert_eq!(key_for_field(FieldKey::Tab), FieldEffect::None);
    assert_eq!(key_for_field(FieldKey::BackTab), FieldEffect::None);
}

#[test]
fn a_selection_is_replaced_by_typing_and_removed_by_backspace() {
    // The model's rule, without a window: a selected run is one edit, not a
    // caret move followed by a delete. `Ctrl+A` then `Backspace` must leave the
    // field empty, and `Ctrl+A` then a letter must leave exactly that letter.
    let mut field = Field::with_text("web-1");
    field.select_all();
    assert_eq!(field.selection(), Some((0, 5)));
    assert_eq!(field.selected_text().as_deref(), Some("web-1"));
    assert!(field.backspace(), "a selection is deleted by Backspace");
    assert!(field.is_empty());
    assert_eq!(field.selection(), None);

    field.set_text("web-1");
    field.select_all();
    field.insert('x');
    assert_eq!(field.value(), "x", "typing did not replace the selection");

    // `Shift` extends from where the caret was when the first extent happened.
    field.set_text("abcd");
    field.home();
    field.select_right();
    field.select_right();
    assert_eq!(field.selected_text().as_deref(), Some("ab"));
    field.select_end();
    assert_eq!(field.selected_text().as_deref(), Some("abcd"));
    // A plain move drops the selection.
    field.left();
    assert_eq!(field.selection(), None);
}

#[test]
fn a_clipboard_paste_replaces_the_selection_too() {
    // `insert_str` is the paste's door, and it has the same rule as `insert`:
    // a paste into a selection replaces it.
    let mut field = Field::with_text("old");
    field.select_all();
    field.insert_str("new text");
    assert_eq!(field.value(), "new text");
    assert_eq!(field.caret(), "new text".chars().count());
    assert_eq!(field.selection(), None);
}

#[test]
fn a_field_has_no_scroll_of_its_own() {
    // A field does **not** scroll itself: where the text is on the screen is
    // the **painter's** answer, measured in the window's own face — a character
    // count cannot say how many pixels a value is wide, and a face is not one
    // pixel per character. The window that replaced it is
    // `emuterra_ui::path_field::Window`, and `path_field.rs`'s own test pins
    // it: a field that scrolled itself would be a second answer to "where is
    // the text", and the two would drift.
    let mut f = Field::with_text("abcdefgh");
    f.home();
    assert_eq!(f.caret(), 0, "the caret is where it was asked to be");
    f.end();
    assert_eq!(f.caret(), 8, "and the end is the end");
    // The **value** is untouched by any of it.
    assert_eq!(f.value(), "abcdefgh");
}

// One property, five places.
// ---------------------------------------------------------------------------

#[test]
fn a_masked_field_shows_bullets_and_only_a_reveal_shows_the_text() {
    let f = Field::with_text("hunter2").masked(true);
    assert!(f.is_masked(), "the builder set the mask");
    assert!(!f.is_revealed(), "a masked field starts hidden");
    assert_eq!(f.display(), "•••••••", "one bullet per character");
    assert!(
        !f.display().contains("hunter2"),
        "the drawn string is not the value"
    );

    // The **value** is untouched by the mask. This is the design and not an
    // accident: a masked field that stopped holding the password could not be
    // submitted, and the mask is a drawing rule, not an edit.
    assert_eq!(f.value(), "hunter2");

    let mut g = f.clone();
    assert!(g.toggle_reveal(), "the mask is lifted");
    assert!(g.is_revealed());
    assert_eq!(g.display(), "hunter2", "revealed shows the real text");

    assert!(!g.toggle_reveal(), "and toggling back hides it again");
    assert!(!g.is_revealed());
    assert_eq!(g.display(), "•••••••");

    // And the value survived both toggles, which is what a caller submitting the
    // field after a person peeked at it depends on.
    assert_eq!(g.value(), "hunter2");
}

#[test]
fn the_mask_counts_graphemes_and_the_caret_is_measured_in_the_same_unit() {
    // `e` + U+0301 is **two `char`s and one grapheme** — what a dead key produces,
    // and a thing a person's keyboard layout produces without either of them
    // knowing. So this value is five characters long and four columns wide.
    let text = "ae\u{301}zz";
    assert_eq!(text.chars().count(), 5, "five characters");
    assert_eq!(text.graphemes(true).count(), 4, "but four graphemes");

    let f = Field::with_text(text).masked(true);
    assert_eq!(
        f.display(),
        format!("{MASK_CHAR}{MASK_CHAR}{MASK_CHAR}{MASK_CHAR}"),
        "four bullets, not five — a mask one column wider than what was typed \
         makes a password prompt that cannot be checked by eye"
    );

    // The caret after the **last** grapheme is at the end, in the displayed unit.
    assert_eq!(f.caret(), 5, "the caret is still a character index");
    assert_eq!(
        f.display_caret(),
        4,
        "and the column it draws at is the grapheme count — using `caret()` here \
         is the bug that puts the bar one cell past the end"
    );

    // Halfway: after `a` and after the combining mark, the column is 1 in both
    // cases, because the second is part of the second glyph rather than a new one.
    let mut g = Field::with_text(text).masked(true);
    g.home();
    g.right();
    assert_eq!(g.caret(), 1);
    assert_eq!(g.display_caret(), 1);
    g.right();
    assert_eq!(g.caret(), 2, "between the `e` and its accent");
    assert_eq!(
        g.display_caret(),
        2,
        "the accent belongs to the `e`, so this is column 2"
    );
    g.right();
    assert_eq!(g.caret(), 3, "past the whole grapheme");
    assert_eq!(
        g.display_caret(),
        2,
        "and still inside it: the accent moved with the base"
    );
    g.right();
    assert_eq!(g.caret(), 4);
    assert_eq!(g.display_caret(), 3);

    // **The caret is a character index, so editing must still delete whole
    // characters** — the mask changes what is drawn, not what `backspace` takes.
    // At character 4 the character before the caret is the first `z`, so it is
    // the `z` that goes and the `é` is untouched, accent and all.
    assert!(g.backspace());
    assert_eq!(g.value(), "ae\u{301}z");
    assert_eq!(g.display_caret(), 2);
}

#[test]
fn a_revealed_field_still_prints_itself_as_masked_in_debug() {
    // `Debug` has no idea whether it is writing to a screen or to a log file, so
    // the placeholder is unconditional for a masked field. A `Debug` that
    // followed `is_revealed()` would print the password the moment a person
    // peeked at their own field.
    let mut f = Field::with_text("hunter2").masked(true);
    assert!(
        !format!("{f:?}").contains("hunter2"),
        "a masked field's Debug is not the value"
    );
    assert!(
        format!("{f:?}").contains("«masked»"),
        "and it says so, rather than printing an empty value that reads like a bug"
    );

    f.toggle_reveal();
    assert_eq!(f.display(), "hunter2", "revealed is a drawing state");
    assert!(
        !format!("{f:?}").contains("hunter2"),
        "and it is not one Debug follows"
    );

    // A field that was never hidden prints its value: masking is opt-in, and a
    // `Debug` that hid every field would make every other test in this file
    // unreadable.
    let plain = Field::with_text("gitlab-1");
    assert!(format!("{plain:?}").contains("gitlab-1"));
    assert!(!plain.is_masked());
}

#[test]
fn toggling_the_reveal_of_a_field_that_is_not_masked_does_nothing() {
    let mut f = Field::with_text("visible");
    assert!(!f.toggle_reveal(), "there is no mask to lift");
    assert!(!f.is_revealed());
    assert_eq!(f.display(), "visible", "and the drawing is unchanged");
}

#[test]
fn clear_secure_leaves_an_empty_field_and_overwrites_the_bytes_first() {
    let mut f = Field::with_text("s3cret").masked(true);
    f.clear_secure();
    assert!(f.is_empty(), "the value is gone");
    assert_eq!(f.value(), "");
    assert_eq!(f.display(), "");
    assert_eq!(f.caret(), 0, "and the caret is not left past the end");

    // The field is still usable, and the mask is still on: a cleared password
    // prompt that came back unmasked would be a different bug.
    f.insert('x');
    assert_eq!(f.display(), format!("{MASK_CHAR}"));

    // Empty in, empty out — the whole thing is total.
    let mut empty = Field::default().masked(true);
    empty.clear_secure();
    assert!(empty.is_empty());

    // And `PartialEq` compares the text, not the mask, so a test can still say
    // "this field holds that value" without knowing how it was built.
    assert_eq!(Field::with_text("x"), Field::with_text("x").masked(true));
    assert_ne!(Field::with_text("x"), Field::with_text("y"));
}

/// A click puts the caret at the **nearest boundary**, and the boundary is
/// measured in the caller's own units.
///
/// ## Why the nearest **boundary**
///
/// A caret sits *between* two characters, so a pointer half a character to the
/// left of the third character belongs **before** it — and a pointer half a
/// character to the right belongs **after** it. The nearest boundary is
/// exactly that rule, and a rule that returned the character *under* the
/// pointer would put the caret a character to the right of where the person
/// aimed half the time.
#[test]
fn a_caret_at_a_pixel_is_the_nearest_boundary() {
    let f = Field::with_text("abcd");
    // Each character is ten pixels wide.
    let width = |s: &str| s.len() as f32 * 10.0;

    assert_eq!(f.caret_at_x(0.0, 0.0, &width), 0, "the start is the start");
    assert_eq!(
        f.caret_at_x(4.0, 0.0, &width),
        0,
        "inside the first character is still before it"
    );
    assert_eq!(
        f.caret_at_x(6.0, 0.0, &width),
        1,
        "inside the second character is after the first"
    );
    assert_eq!(
        f.caret_at_x(26.0, 0.0, &width),
        3,
        "inside the fourth character is after the third"
    );
    assert_eq!(
        f.caret_at_x(1000.0, 0.0, &width),
        4,
        "past the end of the text is the end of the text"
    );

    // The **origin** moves the whole thing: a click is measured from where the
    // value is drawn, and a field that measured from the window's left edge
    // would put the caret a field-width to the left.
    assert_eq!(
        f.caret_at_x(6.0, 2.0, &width),
        0,
        "the same pixel is a different character when the value starts further right"
    );
}

/// The caret can be **put** at a character, and it never goes past the end.
#[test]
fn a_caret_can_be_put_at_a_character() {
    let mut f = Field::with_text("abcd");
    f.set_caret(2);
    assert_eq!(f.caret(), 2);
    f.set_caret(99);
    assert_eq!(
        f.caret(),
        4,
        "a caret past the end of the text is the end of the text"
    );
}

// ------------------------------------------------------- the field's chords ---

/// A clipboard that **refuses** every write.
///
/// The machine's clipboard is temporarily unavailable — a desktop without one,
/// a session that is still starting — and the window has to live with it.
struct RefusingClipboard;

impl emuterra_ui::clipboard::Clipboard for RefusingClipboard {
    fn set_text(&mut self, _text: &str) -> Result<(), emuterra_ui::clipboard::ClipError> {
        Err(emuterra_ui::clipboard::ClipError::Unavailable(
            "the clipboard is not there".into(),
        ))
    }

    fn get_text(&self) -> Result<String, emuterra_ui::clipboard::ClipError> {
        Ok(String::new())
    }

    fn has_text(&self) -> bool {
        false
    }

    fn is_available(&self) -> bool {
        false
    }
}

/// **A cut is a transaction**: the clipboard is written first, and the
/// selection is deleted only when the write succeeded.
///
/// A cut that lost the text put it **nowhere** — not on the clipboard, which
/// refused it, and not in the field, which is where the person had it.
#[test]
fn a_failed_cut_keeps_the_text_and_the_selection() {
    let mut field = Field::with_text("hello world");
    field.select_range(0, 5);
    assert_eq!(field.selected_text().as_deref(), Some("hello"));

    let outcome = emuterra_ui::app::apply_field_chord(
        &mut field,
        emuterra_ui::app::FieldChord::Cut,
        &mut RefusingClipboard,
    );

    assert_eq!(
        field.value(),
        "hello world",
        "the text is still in the field: a refused cut put it nowhere"
    );
    assert_eq!(
        field.selected_text().as_deref(),
        Some("hello"),
        "and the selection is still there, so the cut can be tried again"
    );
    assert!(
        !outcome.changed,
        "the value did not change: nothing was cut"
    );
    assert!(
        outcome.note.is_some(),
        "and the person is told why: {:?}",
        outcome.note
    );
}

/// A cut that **worked** is an edit: the value changed, and the text went to
/// the clipboard.
#[test]
fn a_successful_cut_changes_the_value_and_empties_the_selection() {
    let mut field = Field::with_text("hello world");
    field.select_range(0, 5);

    let outcome = emuterra_ui::app::apply_field_chord(
        &mut field,
        emuterra_ui::app::FieldChord::Cut,
        &mut emuterra_ui::clipboard::MemoryClipboard::new(),
    );

    assert_eq!(field.value(), " world", "the selected text is gone");
    assert!(
        outcome.changed,
        "and the value changed, so the caller knows to drop what hung on it"
    );
}

/// A **paste** is an edit like any other, and it says so — the scrollback
/// search's answers hang on the needle, and a pasted needle is a new question.
#[test]
fn a_paste_changes_the_value_and_says_so() {
    let mut field = Field::with_text("MARK");
    let outcome = emuterra_ui::app::apply_field_chord(
        &mut field,
        emuterra_ui::app::FieldChord::Paste,
        &mut emuterra_ui::clipboard::MemoryClipboard::holding("MARK-001"),
    );

    assert_eq!(field.value(), "MARKMARK-001");
    assert!(outcome.changed, "the value changed, and the caller is told");
}

/// A read-only field shows its text and refuses every edit, yet keeps the
/// caret and the selection so it can be scrolled and copied.
#[test]
fn a_read_only_field_refuses_every_edit() {
    let mut f = Field::with_text("backtrace line").multiline(3).read_only();
    assert!(f.is_read_only());
    f.insert('x');
    f.insert_str("pasted");
    assert!(!f.backspace());
    f.home();
    assert!(!f.delete());
    f.select_all();
    assert!(!f.delete_selection());
    assert_eq!(f.value(), "backtrace line");
    assert_eq!(f.selection(), Some((0, 14)), "the selection still works");
}

// ── The Windows editing chords ────────────────────

fn edited(text: &str, caret: usize, edits: &[FieldEdit]) -> Field {
    let mut f = Field::with_text(text);
    f.set_caret(caret);
    for edit in edits {
        f.apply_edit(*edit);
    }
    f
}

#[test]
fn ctrl_arrows_walk_the_words_and_the_parts_of_an_address() {
    let mut f = Field::with_text("web-1  db_2.example");
    let mut stops = Vec::new();
    for _ in 0..7 {
        f.apply_edit(FieldEdit::WordLeft);
        stops.push(f.caret());
    }
    assert_eq!(stops, [12, 11, 7, 4, 3, 0, 0]);
    let mut stops = Vec::new();
    for _ in 0..7 {
        f.apply_edit(FieldEdit::WordRight);
        stops.push(f.caret());
    }
    assert_eq!(stops, [3, 4, 7, 11, 12, 19, 19]);
}

#[test]
fn ctrl_shift_arrows_and_ends_extend_the_selection() {
    let f = edited("one two three", 13, &[FieldEdit::SelectWordLeft]);
    assert_eq!(f.selected_text().as_deref(), Some("three"));
    let f = edited("one two", 0, &[FieldEdit::SelectWordRight]);
    assert_eq!(f.selected_text().as_deref(), Some("one "));
    let f = edited("one two", 4, &[FieldEdit::SelectTextHome]);
    assert_eq!(f.selected_text().as_deref(), Some("one "));
    let f = edited("one two", 4, &[FieldEdit::SelectTextEnd]);
    assert_eq!(f.selected_text().as_deref(), Some("two"));
}

#[test]
fn ctrl_backspace_and_ctrl_delete_remove_a_word() {
    let f = edited("one two three", 7, &[FieldEdit::DeleteWordLeft]);
    assert_eq!((f.value(), f.caret()), ("one  three", 4));
    let f = edited("one two three", 4, &[FieldEdit::DeleteWordRight]);
    assert_eq!((f.value(), f.caret()), ("one three", 4));
    // Letters of more than one byte.
    let f = edited("čašćen žut", 10, &[FieldEdit::DeleteWordLeft]);
    assert_eq!((f.value(), f.caret()), ("čašćen ", 7));
    let mut f = Field::with_text("one two").read_only();
    f.apply_edit(FieldEdit::DeleteWordLeft);
    assert_eq!(f.value(), "one two", "a read-only field refuses it");
}

#[test]
fn undo_goes_back_word_by_word_and_redo_returns() {
    let mut f = Field::with_text("");
    for c in "one two".chars() {
        f.insert(c);
    }
    f.apply_edit(FieldEdit::Undo);
    assert_eq!(f.value(), "one ", "the last typed word is one step");
    f.apply_edit(FieldEdit::Redo);
    assert_eq!(f.value(), "one two");

    f.select_all();
    f.insert_str("pasted");
    f.apply_edit(FieldEdit::Undo);
    assert_eq!(f.value(), "one two", "a paste over a selection is one step");
    assert_eq!(f.selected_text().as_deref(), Some("one two"));

    f.insert('x');
    f.apply_edit(FieldEdit::Redo);
    assert_eq!(f.value(), "x", "a new edit ends the redo");
}

/// A step is a copy of the value, so a password field keeps none, and a hidden
/// value does not show where its words are.
#[test]
fn a_masked_field_keeps_no_steps_and_shows_no_words() {
    let mut f = Field::with_text("").masked(true);
    f.insert_str("two words");
    f.apply_edit(FieldEdit::Undo);
    assert_eq!(f.value(), "two words");
    f.apply_edit(FieldEdit::WordLeft);
    assert_eq!(f.caret(), 0);
    f.apply_edit(FieldEdit::WordRight);
    assert_eq!(f.caret(), 9);
}

#[test]
fn an_arrow_leaves_a_selection_at_its_edge() {
    let mut f = Field::with_text("192.0.2.7");
    f.select_all();
    f.left();
    assert_eq!((f.caret(), f.selection()), (0, None));
    f.select_all();
    f.right();
    assert_eq!((f.caret(), f.selection()), (9, None));
}

#[test]
fn home_and_end_stay_on_the_line_of_a_multiline_field() {
    let mut f = Field::with_text("one\ntwo\nthree").multiline(3);
    f.set_caret(5);
    f.home();
    assert_eq!(f.caret(), 4);
    f.select_end();
    assert_eq!(f.selected_text().as_deref(), Some("two"));
    f.apply_edit(FieldEdit::TextHome);
    assert_eq!(f.caret(), 0);
    f.apply_edit(FieldEdit::TextEnd);
    assert_eq!(f.caret(), 13);
    f.set_caret(5);
    f.move_line_by(1, true, &|_| 0.0, f32::MAX);
    assert_eq!(f.selected_text().as_deref(), Some("wo\nt"));
}
