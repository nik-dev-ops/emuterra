use super::*;

/// What a key means while the **search field** has the keyboard.
///
/// A free function over [`crate::field`]'s own table, so "what does this key do in the
/// field" is one row of one table rather than a `match` in an event handler — and so
/// the field's rules (`Backspace` before the caret, `Delete` at it) are the ones the
/// window applies.
///
/// `FieldEffect::None` is the answer for a key the field's **edit** table does not
/// name (arrow variants, `Tab`, a bare modifier). It is not a licence to pass the key
/// on: a focused field **swallows** every key it does not use, so `Ctrl+C` in the
/// search is the field's **copy** (through `field_chord`) and `Ctrl+B` goes nowhere at
/// all.
pub fn search_key(k: Key) -> crate::field::FieldEffect {
    match field_key(k) {
        Some(key) => crate::field::key_for_field(key),
        None => crate::field::FieldEffect::None,
    }
}

/// The same key as [`crate::field::FieldKey`], or `None` when no field owns it.
pub fn field_key(k: Key) -> Option<crate::field::FieldKey> {
    use crate::field::FieldKey;
    // The **chords of a field** come first: `Ctrl+A`, `Ctrl+C`, `Ctrl+V` and
    // `Ctrl+X` are the field's own, and a field that let them through typed a
    // `^A` into the shell behind it.
    //
    // They are named here and not in `field.rs` because a `Key` is the
    // window's type and `Field` is pure; the table that says what a key means
    // stays in one file, which is this one.
    //
    // The older clipboard chords mean the same three things.
    if !k.alt && k.ctrl != k.shift {
        match k.code {
            KeyCode::Insert if k.ctrl => return Some(FieldKey::Copy),
            KeyCode::Insert => return Some(FieldKey::Paste),
            KeyCode::Delete if k.shift => return Some(FieldKey::Cut),
            _ => {}
        }
    }
    if k.ctrl && !k.alt {
        use crate::field::FieldEdit;
        let edit = |plain, shifted| Some(FieldKey::Edit(if k.shift { shifted } else { plain }));
        return match k.code {
            KeyCode::Left => edit(FieldEdit::WordLeft, FieldEdit::SelectWordLeft),
            KeyCode::Right => edit(FieldEdit::WordRight, FieldEdit::SelectWordRight),
            KeyCode::Home => edit(FieldEdit::TextHome, FieldEdit::SelectTextHome),
            KeyCode::End => edit(FieldEdit::TextEnd, FieldEdit::SelectTextEnd),
            KeyCode::Backspace => Some(FieldKey::Edit(FieldEdit::DeleteWordLeft)),
            KeyCode::Delete => Some(FieldKey::Edit(FieldEdit::DeleteWordRight)),
            KeyCode::Char('z') | KeyCode::Char('Z') => edit(FieldEdit::Undo, FieldEdit::Redo),
            KeyCode::Char('y') | KeyCode::Char('Y') => Some(FieldKey::Edit(FieldEdit::Redo)),
            KeyCode::Char('a') | KeyCode::Char('A') => Some(FieldKey::SelectAll),
            KeyCode::Char('c') | KeyCode::Char('C') => Some(FieldKey::Copy),
            KeyCode::Char('v') | KeyCode::Char('V') => Some(FieldKey::Paste),
            KeyCode::Char('x') | KeyCode::Char('X') => Some(FieldKey::Cut),
            KeyCode::Enter => Some(FieldKey::SubmitForm),
            _ => None,
        };
    }
    Some(match k {
        Key {
            code: KeyCode::Enter,
            ctrl: false,
            alt: false,
            ..
        } => FieldKey::Submit,
        Key {
            code: KeyCode::Escape,
            ctrl: false,
            alt: false,
            ..
        } => FieldKey::Cancel,
        // `shift` is not a reason to refuse: `A`, `@` and every other shifted character
        // are text, for the reason `quick_key`'s own comment gives.
        Key {
            code: KeyCode::Char(c),
            ctrl: false,
            alt: false,
            ..
        } if !c.is_control() => FieldKey::Char(c),
        Key {
            code: KeyCode::Backspace,
            ctrl: false,
            alt: false,
            ..
        } => FieldKey::Backspace,
        Key {
            code: KeyCode::Delete,
            ctrl: false,
            alt: false,
            ..
        } => FieldKey::Delete,
        // `Shift` is the selection's modifier and nothing else: the same four
        // keys move the caret and extend the selection, and the anchor is the
        // field's, not the window's.
        Key {
            code: KeyCode::Left,
            ctrl: false,
            alt: false,
            shift: true,
        } => FieldKey::SelectLeft,
        Key {
            code: KeyCode::Right,
            ctrl: false,
            alt: false,
            shift: true,
        } => FieldKey::SelectRight,
        Key {
            code: KeyCode::Home,
            ctrl: false,
            alt: false,
            shift: true,
        } => FieldKey::SelectHome,
        Key {
            code: KeyCode::End,
            ctrl: false,
            alt: false,
            shift: true,
        } => FieldKey::SelectEnd,
        Key {
            code: KeyCode::Left,
            ctrl: false,
            alt: false,
            ..
        } => FieldKey::Left,
        Key {
            code: KeyCode::Right,
            ctrl: false,
            alt: false,
            ..
        } => FieldKey::Right,
        Key {
            code: KeyCode::Home,
            ctrl: false,
            alt: false,
            ..
        } => FieldKey::Home,
        Key {
            code: KeyCode::End,
            ctrl: false,
            alt: false,
            ..
        } => FieldKey::End,
        // `Tab` and `Shift`+`Tab` move the **focus** between the rows of a
        // panel, and the panel owns that rule — so the key is named here, in
        // the one table that says what a key means.
        //
        // The two are **different keys** and not one key with a flag:
        // `Shift`+`Tab` arrives as its own code (`key_from` writes
        // `KeyCode::BackTab`, the code the terminal encoder sends `CSI Z` for),
        // and a panel that had to ask which of the two it was would have two
        // answers to one question.
        Key {
            code: KeyCode::Tab,
            ctrl: false,
            alt: false,
            ..
        } => FieldKey::Tab,
        Key {
            code: KeyCode::BackTab,
            ctrl: false,
            alt: false,
            ..
        } => FieldKey::BackTab,
        _ => return None,
    })
}

/// The chords a field owns itself: the selection, the clipboard, the words and
/// the undo.
///
/// A `Field` is pure and has no clipboard, so these arrive as their own
/// command rather than as an edit: the window is the one that can read and
/// write the system clipboard, and a field that did it would be a second
/// clipboard owner in a program that has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldChord {
    /// `Ctrl`+`A`.
    SelectAll,
    /// `Ctrl`+`C`.
    Copy,
    /// `Ctrl`+`V`.
    Paste,
    /// `Ctrl`+`X`.
    Cut,
    /// A word, text-end or undo chord.
    Edit(crate::field::FieldEdit),
}

/// The chord a key is, when it is one of the field's own.
///
/// Through [`field_key`] and not a second `match` on `KeyCode`: one table says
/// what a key means while a field has the keyboard, and a second one is how
/// `Ctrl+A` becomes copy in one place and select-all in another.
pub fn field_chord(k: Key) -> Option<FieldChord> {
    Some(match field_key(k)? {
        crate::field::FieldKey::SelectAll => FieldChord::SelectAll,
        crate::field::FieldKey::Copy => FieldChord::Copy,
        crate::field::FieldKey::Paste => FieldChord::Paste,
        crate::field::FieldKey::Cut => FieldChord::Cut,
        crate::field::FieldKey::Edit(edit) => FieldChord::Edit(edit),
        _ => return None,
    })
}

/// Applies one of the chords to `field`, and answers the sentence the
/// status strip shows when there is one.
///
/// ## A masked field copies **nothing**
///
/// `Ctrl+C` in a password field must not put the password on the system
/// clipboard: the clipboards of most desktops are readable by every window of
/// the session and are kept after the program ends. The refusal says so, which
/// is the project's rule for a control whose effect cannot be seen.
///
/// ## A cut is a **transaction**
///
/// The clipboard is written **first**, and the selection is deleted **only**
/// when the write succeeded. A clipboard that is temporarily unavailable — a
/// desktop without one, a session that is still starting — must not cost the
/// person the text they selected: the failure is reported, the text and the
/// selection stay, and the cut can be tried again.
///
/// ## The answer says whether the **value** changed
///
/// The value is what query-dependent state hangs on (the scrollback search's
/// matches are the answers to one question), and an edit that came from the
/// clipboard is an edit like any other: the caller is told, and every route
/// that changes the value says so.
pub fn apply_field_chord(
    field: &mut crate::field::Field,
    chord: FieldChord,
    clipboard: &mut dyn crate::clipboard::Clipboard,
) -> crate::field::EditOutcome {
    let before = field.value().to_string();
    let note = match chord {
        FieldChord::Edit(edit) => {
            field.apply_edit(edit);
            None
        }
        FieldChord::SelectAll => {
            field.select_all();
            let count = field.value().chars().count();
            Some(tr!("status.field-selected", "count" => &count.to_string()))
        }
        FieldChord::Copy | FieldChord::Cut => {
            if field.is_masked() && !field.is_revealed() {
                Some(tr!("status.field-hidden").to_string())
            } else {
                match field.selected_text() {
                    None => Some(tr!("status.field-nothing-selected").to_string()),
                    Some(text) => match clipboard.set_text(&text) {
                        Ok(()) => {
                            // The clipboard **has** the text: now the selection may go.
                            if chord == FieldChord::Cut {
                                field.delete_selection();
                            }
                            Some(tr!(
                                "status.field-copied",
                                "count" => &text.chars().count().to_string()
                            ))
                        }
                        Err(error) => {
                            // The clipboard refused it. The text stays where it is —
                            // a cut that lost the text put it nowhere.
                            if chord == FieldChord::Cut {
                                Some(tr!(
                                    "status.field-cut-failed",
                                    "e" => &error.to_string()
                                ))
                            } else {
                                Some(tr!("status.field-copy-failed", "e" => &error.to_string()))
                            }
                        }
                    },
                }
            }
        }
        FieldChord::Paste => match clipboard.get_text() {
            Ok(text) => {
                field.insert_str(&text);
                None
            }
            Err(error) => Some(tr!("status.field-read-failed", "e" => &error.to_string())),
        },
    };
    crate::field::EditOutcome {
        note,
        changed: field.value() != before,
    }
}

/// The keys a **page's search field** has beside its plain ones: the chords, and
/// the caret keys with `Shift`. `None` when `key` is neither, so the page's own
/// table answers it.
pub(crate) fn apply_page_field_key(
    field: &mut crate::field::Field,
    key: Key,
    clipboard: &mut dyn crate::clipboard::Clipboard,
) -> Option<crate::field::EditOutcome> {
    use crate::field::FieldKey;
    if let Some(chord) = field_chord(key) {
        return Some(apply_field_chord(field, chord, clipboard));
    }
    let extend = field_key(key).filter(|key| {
        matches!(
            key,
            FieldKey::SelectLeft
                | FieldKey::SelectRight
                | FieldKey::SelectHome
                | FieldKey::SelectEnd
        )
    })?;
    crate::modal::apply_to_field(field, extend);
    Some(crate::field::EditOutcome::default())
}

/// The value of one field of a form, by its key.
///
/// The two typed passwords of the host panel travel as `String`s — they were
/// typed into two fields — and this is where they are picked out of the
/// values. The `String` becomes a `Secret` inside the panel, and the `Secret`
/// is what the store gets.
pub(super) fn value_of<'a>(values: &'a [(String, String)], key: &str) -> &'a str {
    values
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .unwrap_or("")
}

/// What a **key** did to a sheet's row — the key's own table, read once.
///
/// A character, a `Backspace`, a `Delete`, a paste and a cut change a **text**
/// field; a space turns a **checkbox**; the arrows and the space step a
/// **select**. A key that changes none of them changes no row's value, and a
/// sheet that copied a value on every key would drop a pending value the
/// panel has not seen.
pub(super) fn sheet_change(key: crate::field::FieldKey) -> SheetChange {
    use crate::field::FieldKey;
    match key {
        FieldKey::Char(' ') => SheetChange::Toggle,
        FieldKey::Left | FieldKey::Right => SheetChange::Step,
        _ => SheetChange::Text,
    }
}

/// What a door did to a **sheet's row**.
///
/// The sheet's value is copied into the model when the person **changed** it,
/// and this is the vocabulary of "changed": the three kinds of row hold three
/// kinds of value, and a door that changed one of them changed nothing of the
/// others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetChange {
    /// The row's **text** changed — a character, a `Backspace`, a `Delete`, a
    /// paste or a cut in a text field.
    Text,
    /// The row's **checkbox** was turned — a space, or a click on the row.
    Toggle,
    /// The row's **choice** was stepped — the arrows, or a space.
    Step,
}
