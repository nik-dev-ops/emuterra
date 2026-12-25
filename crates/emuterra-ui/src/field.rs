//! One line of text, with a caret, that a person types into.
//!
//! ## Why the caret is a **character** index
//!
//! `String` is UTF-8, so a byte index into it can fall inside a multi-byte
//! sequence. Using one to insert produces a `String` that is not valid text at
//! all, and the failure is not a panic — it is a character that renders as a
//! replacement box, in a filter box, in a field a person is typing a host name
//! into. Every edit therefore goes through [`byte_of`], which is the only place
//! that turns a character index into a byte offset.
//!
//! ## Why it is a separate type and not three `String`s
//!
//! The sidebar filter, the scrollback search and the Settings page all need
//! exactly this: a value, a caret, and a horizontal scroll. Written three times it
//! would be three chances to get the byte/character rule wrong, and this project
//! has already paid that price once — `git` silently stripped the CR out of two
//! golden VT fixtures because the bytes on disk and the bytes in the index
//! disagreed, and the test passed on the tree that had been damaged.
//!
//! ## The **mask** is the fourth thing a field carries, and it is a field
//!
//! A password is text, and everything above is about text. `masked` therefore
//! changes **nothing about editing** — the caret is still a character index and
//! every edit is still byte-safe — it changes only [`Field::display`], the string
//! the painter draws. That is the whole design: one value, one caret, two
//! projections, and the one a person reads is [`Field::display`].
//!
//! ## Why `Debug` is written by hand
//!
//! `#[derive(Debug)]` prints the value, and a value in a masked field **is** a
//! secret. A `Debug` in a test failure, a `tracing` record or a panic message is
//! a copy of the password that nobody chose to make, so `Field`'s `Debug` prints
//! `«masked»` for a masked field and the real thing only when the field is not
//! masked.

use unicode_segmentation::UnicodeSegmentation;

/// The character drawn for each grapheme of a hidden value.
///
/// **U+2022 BULLET**, the same mark `readline` and every password prompt uses.
/// A constant and not a setting: it is not a distance or a colour a person
/// chooses, it is the character a mask is made of, and a window that let it be
/// configured would let a person configure a prompt that shows nothing.
pub const MASK_CHAR: char = '•';

/// What [`Field`]'s `Debug` prints in place of a masked value.
///
/// Spelled the same way as `Secret`'s `«redacted»` in `emuterra-secrets`, so the
/// two crates mark a withheld value the same way in a log a reader is scanning.
const MASKED_PLACEHOLDER: &str = "«masked»";

/// What an **edit** to a field did.
///
/// Two answers, and the second one is the reason this type exists:
///
/// * `note` — the sentence the window's status strip shows, when there is one.
///   The field itself says nothing: it is pure, and a string a person reads
///   belongs to the window.
/// * `changed` — whether the field's **value** changed.
///
/// The **value** is what query-dependent state hangs on: the scrollback
/// search's matches are the answers to *one* question, and an edit of the
/// needle — typed, deleted, pasted or cut — is a **new** question. A caller
/// that has to drop those answers has to know that the value changed, and it
/// has to know it for **every** route that can change it. A paste is an edit
/// like any other, and a cut that failed is not an edit at all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditOutcome {
    /// The sentence the status strip shows, when there is one.
    pub note: Option<String>,
    /// Whether the field's **value** changed.
    pub changed: bool,
}

/// One line of text with a caret.
///
/// `PartialEq` is **hand-written** so that it compares the text, the caret, the
/// selection and the reveal — what a frame shows — and **not** the mask. Two fields holding the same text are the
/// same field for every purpose the window has, and a derived `PartialEq` that
/// also compared `masked` would make `assert_eq!(field, Field::with_text("x"))`
/// fail for a reason that has nothing to do with either.
#[derive(Clone, Default)]
pub struct Field {
    value: String,
    /// **Characters**, not bytes. See the module comment.
    caret: usize,
    /// Where the selection started, in **characters**.
    ///
    /// `None` means nothing is selected. The selection is the run between this
    /// anchor and [`Field::caret`] — the two can be in either order, because a
    /// person may extend a selection leftwards — and it is normalized by
    /// [`Field::selection`].
    ///
    /// `PartialEq` compares the **selection** and not the raw anchor: the dialog
    /// window gets a new snapshot only when the panel differs from the last one,
    /// and a `Ctrl+A` with the caret already at the end changes nothing else.
    anchor: Option<usize>,
    /// Whether [`Field::display`] hides the value. See the module comment.
    masked: bool,
    /// Whether the mask is temporarily lifted. **Meaningless when `masked` is
    /// false**, and `is_revealed()` says so rather than reporting `true` for a
    /// field that was never hidden.
    revealed: bool,
    /// The rows of a multi-line field; `0` is the ordinary one-line field.
    rows: usize,
    /// The **hint** an empty field shows instead of a value — the default a
    /// field would take (`22` for a port), drawn in the muted colour and
    /// **never submitted**: [`Field::value`] and [`Field::display`] stay empty
    /// until the person types.
    placeholder: Option<String>,
    /// A **read-only** field shows its text, takes the caret and the selection
    /// (so it scrolls and can be copied) and refuses every edit: a long report
    /// or a command to be confirmed.
    read_only: bool,
    /// What `Ctrl+Z` and `Ctrl+Y` go through. Not part of equality.
    history: History,
}

/// One state of a field that an undo or a redo brings back.
#[derive(Clone)]
struct Snapshot {
    value: String,
    caret: usize,
    anchor: Option<usize>,
}

/// The undo and redo steps of a field. A **masked** field keeps none: a step is
/// a copy of the value, and a password is not copied into a list.
#[derive(Clone, Default)]
struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// Where the caret stood after the last typed character: the next one typed
    /// there belongs to the same step.
    typing_at: Option<usize>,
}

/// How many undo steps a field keeps.
const UNDO_STEPS: usize = 100;

/// The editing chords a field answers beside the clipboard's: the words, the two
/// ends of the text, and the undo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldEdit {
    /// `Ctrl`+`Left`.
    WordLeft,
    /// `Ctrl`+`Right`.
    WordRight,
    /// `Ctrl`+`Shift`+`Left`.
    SelectWordLeft,
    /// `Ctrl`+`Shift`+`Right`.
    SelectWordRight,
    /// `Ctrl`+`Backspace`.
    DeleteWordLeft,
    /// `Ctrl`+`Delete`.
    DeleteWordRight,
    /// `Ctrl`+`Home`.
    TextHome,
    /// `Ctrl`+`End`.
    TextEnd,
    /// `Ctrl`+`Shift`+`Home`.
    SelectTextHome,
    /// `Ctrl`+`Shift`+`End`.
    SelectTextEnd,
    /// `Ctrl`+`Z`.
    Undo,
    /// `Ctrl`+`Y` or `Ctrl`+`Shift`+`Z`.
    Redo,
}

/// `Field`'s own `Debug`, written because the derived one would print a password.
///
/// The masked branch is the whole reason this impl exists, and it is
/// **unconditional**: a masked field prints `«masked»` whether or not it is
/// currently revealed, because `Debug` has no way to be sure the destination is
/// a screen rather than a log file.
impl std::fmt::Debug for Field {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let value = if self.masked {
            MASKED_PLACEHOLDER
        } else {
            self.value.as_str()
        };
        f.debug_struct("Field")
            .field("value", &value)
            .field("caret", &self.caret)
            .field("masked", &self.masked)
            .field("revealed", &self.revealed)
            .finish()
    }
}

/// Compares **what a frame shows** — the text, the caret, the selection and
/// whether a masked value is revealed — and never the mask itself.
///
/// Written out because the derived one would answer "are these equal" for a
/// difference in a flag no caller in the window can act on, and a test comparing
/// two fields would then be asserting that a builder had been called.
impl PartialEq for Field {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
            && self.caret == other.caret
            && self.selection() == other.selection()
            && self.is_revealed() == other.is_revealed()
    }
}

impl Eq for Field {}

impl Field {
    /// A field holding `text`, with the caret at its end.
    pub fn with_text(text: &str) -> Self {
        Field {
            caret: text.chars().count(),
            value: text.to_string(),
            anchor: None,
            masked: false,
            revealed: false,
            rows: 0,
            placeholder: None,
            read_only: false,
            history: History::default(),
        }
    }

    /// The same field, **read-only**: typed characters, a paste, a delete and a
    /// backspace change nothing.
    pub fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }

    /// Whether the field refuses edits.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// The same field with a **placeholder**: the hint an empty field shows
    /// (the default it would take), which is not a value and is never
    /// submitted.
    pub fn with_placeholder(mut self, text: &str) -> Self {
        self.placeholder = Some(text.to_string());
        self
    }

    /// The placeholder, when the field has one.
    pub fn placeholder(&self) -> Option<&str> {
        self.placeholder.as_deref()
    }

    /// Make this a **multi-line** field of `rows` visible rows: `Enter` inserts
    /// a newline, the text wraps by word and scrolls inside its rows.
    pub fn multiline(mut self, rows: usize) -> Self {
        self.rows = rows.max(1);
        self
    }

    /// Whether this is a multi-line field.
    pub fn is_multiline(&self) -> bool {
        self.rows > 0
    }

    /// The visible rows of a multi-line field (`1` for a one-line field).
    pub fn rows(&self) -> usize {
        self.rows.max(1)
    }

    /// The value's lines after **word wrap** at `width`, as `(start, end)` character
    /// ranges (the newline itself is in no range). A word longer than a line is cut
    /// at the line's end. An empty value is one empty line.
    pub fn wrapped_lines(&self, width_of: &dyn Fn(&str) -> f32, width: f32) -> Vec<(usize, usize)> {
        let chars: Vec<char> = self.value.chars().collect();
        let mut out = Vec::new();
        let mut line_start = 0;
        loop {
            let line_end = chars[line_start..]
                .iter()
                .position(|&c| c == '\n')
                .map_or(chars.len(), |p| line_start + p);
            let mut start = line_start;
            loop {
                let mut end = start;
                let mut last_break = None;
                while end < line_end {
                    // A space at the line's end hangs: it never forces a wrap by itself.
                    if chars[end] == ' ' {
                        last_break = Some(end);
                        end += 1;
                        continue;
                    }
                    let candidate: String = chars[start..=end].iter().collect();
                    if width_of(&candidate) > width && end > start {
                        break;
                    }
                    end += 1;
                }
                if end < line_end {
                    // Wrapped: break after the last space when there is one.
                    if let Some(space) = last_break.filter(|&s| s > start) {
                        out.push((start, space));
                        start = space + 1;
                        continue;
                    }
                    out.push((start, end));
                    start = end;
                    continue;
                }
                out.push((start, line_end));
                break;
            }
            if line_end >= chars.len() {
                break;
            }
            line_start = line_end + 1;
        }
        out
    }

    /// Move the caret `delta` wrapped lines, keeping its column (clamped to the
    /// target line's length). The selection is dropped.
    pub fn move_line(&mut self, delta: isize, width_of: &dyn Fn(&str) -> f32, width: f32) {
        self.move_line_by(delta, false, width_of, width);
    }

    /// [`Field::move_line`], and with `extend` (`Shift`+`Up`/`Down`) the selection
    /// runs to the new caret.
    pub fn move_line_by(
        &mut self,
        delta: isize,
        extend: bool,
        width_of: &dyn Fn(&str) -> f32,
        width: f32,
    ) {
        if extend {
            self.anchor.get_or_insert(self.caret);
        } else {
            self.anchor = None;
        }
        let lines = self.wrapped_lines(width_of, width);
        let at = self.caret_line_in(&lines);
        let column = self.caret - lines[at].0;
        let target = (at as isize + delta).clamp(0, lines.len() as isize - 1) as usize;
        if target == at {
            return;
        }
        let (a, b) = lines[target];
        self.caret = a + column.min(b - a);
    }

    fn caret_line_in(&self, lines: &[(usize, usize)]) -> usize {
        // The last line that starts at or before the caret; a caret at a wrap point
        // belongs to the line it ends.
        lines
            .iter()
            .rposition(|&(a, b)| a <= self.caret && self.caret <= b)
            .unwrap_or(0)
    }

    /// The first wrapped line that is on screen: the view scrolls just far enough to
    /// keep the caret's line inside the field's rows.
    pub fn first_visible_line(&self, width_of: &dyn Fn(&str) -> f32, width: f32) -> usize {
        let lines = self.wrapped_lines(width_of, width);
        let at = self.caret_line_in(&lines);
        let rows = self.rows();
        let max_first = lines.len().saturating_sub(rows);
        (at + 1).saturating_sub(rows).min(max_first)
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    /// The string to **draw**: the value, or one [`MASK_CHAR`] per grapheme.
    ///
    /// ## The one function every projection of a field goes through
    ///
    /// The painter draws this, [`crate::modal::ModalRow::text`] is built from it and
    /// the caret is placed in the same unit it is measured in
    /// ([`Field::display_caret`]). A second projection that skipped it would be the
    /// place a password reappears, which is why there is one and it is the shortest
    /// function in the file.
    ///
    /// ## Bullets per **grapheme**, and not per `char`
    ///
    /// A password typed with a dead key is one character and two `char`s — `e` and a
    /// combining acute — and a mask that drew two bullets for it would be a prompt
    /// that is one character longer than what was typed. Worse, the mask's length
    /// would not match the caret's column ([`Field::display_caret`]), and the bar
    /// would sit in the middle of a bullet. `unicode-segmentation` is already in the
    /// tree through `emuterra-termcore`, so this adds no package.
    ///
    /// `revealed` lifts the mask **for the drawing only**: [`Field::value`] is
    /// unchanged, so a caller that wants the real text still has to say so.
    pub fn display(&self) -> String {
        if !self.masked || self.revealed {
            return self.value.clone();
        }
        MASK_CHAR.to_string().repeat(grapheme_count(&self.value))
    }

    /// Where the caret sits in [`Field::display`], in **displayed** graphemes.
    ///
    /// ## Why this is not [`Field::caret`]
    ///
    /// Because they are different units, and mixing them puts the bar in the middle
    /// of a bullet. `caret` counts **characters**, because that is what an edit
    /// moves; the screen counts **graphemes**, because that is what a column is. The
    /// two differ the moment the value holds a combining character — `é` typed as two
    /// `char`s is caret 2 and column 1 — so a painter that used `caret()` directly
    /// would be right for ASCII (every character is one grapheme) and wrong for
    /// everything a person with a keyboard layout that has dead keys types.
    pub fn display_caret(&self) -> usize {
        let at = byte_of(&self.value, self.caret);
        grapheme_count(&self.value[..at])
    }

    /// Hide the value in [`Field::display`]. A **builder**, so it reads as part of
    /// the field's construction rather than as a mutation nobody notices.
    ///
    /// `masked(true)` is not `masked(false)`: a field that was never hidden stays
    /// revealed either way, and there is nothing to undo.
    pub fn masked(mut self, yes: bool) -> Self {
        self.masked = yes;
        self.history = History::default();
        if !yes {
            self.revealed = false;
        }
        self
    }

    pub fn is_masked(&self) -> bool {
        self.masked
    }

    /// Lift or drop the mask, and say which state it is in now.
    ///
    /// On a field that is not masked this does nothing and answers `false`, because
    /// "revealed" is a claim about a mask and a field with no mask has made no claim.
    /// [`Field::is_revealed`] and [`Field::toggle_reveal`] must not be able to
    /// disagree, and making the toggle the only writer is what guarantees it.
    pub fn toggle_reveal(&mut self) -> bool {
        if !self.masked {
            return false;
        }
        self.revealed = !self.revealed;
        self.revealed
    }

    pub fn is_revealed(&self) -> bool {
        self.masked && self.revealed
    }

    /// Empty the field, having first written over the bytes it held.
    ///
    /// ## **Best effort, and it says so**
    ///
    /// The overwrite is `replace_range(.., "\0" * len)` and then `clear()`, because
    /// the alternative — `String::as_mut_vec`, which is the only way to be sure —
    /// is `unsafe`, and this crate's rule is that `unsafe` needs a `SAFETY` comment
    /// proving something that is not provable here: the compiler may have copied the
    /// bytes somewhere else already, and the allocator may hand this memory to a
    /// later string un-erased. So this is **hygiene, not a guarantee**, and a
    /// password that has been in a `String` at all cannot be un-seen afterwards.
    /// What it does buy is that the old bytes are not sitting in a freed
    /// allocation of this field waiting for something to read them.
    ///
    /// The caret and the scroll go with the value, for the reason [`Field::take`]
    /// gives: a caret left pointing into a string that no longer has that many
    /// characters is a caret in the wrong place for the next one.
    pub fn clear_secure(&mut self) {
        let len = self.value.len();
        self.value.replace_range(.., &"\0".repeat(len));
        self.value.clear();
        self.caret = 0;
        self.anchor = None;
        self.history = History::default();
    }

    /// Where the caret sits, **in characters**.
    pub fn caret(&self) -> usize {
        self.caret
    }

    /// Put the caret at character `chars`, counting from the start.
    ///
    /// **Saturating**, for the reason every other move is: a caret past the end
    /// of the text is a caret that inserts nowhere, and a caller that
    /// computed an index from a click has no way to know the text changed
    /// under it.
    ///
    /// The unit is **characters** and not graphemes, because that is the unit
    /// [`Field::caret`] is in and the unit every edit moves by.
    pub fn set_caret(&mut self, chars: usize) {
        self.caret = chars.min(self.value.chars().count());
        self.anchor = None;
    }

    /// The character index of the **grapheme nearest** `x` pixels from `origin`.
    ///
    /// ## Why the caller measures and this does not
    ///
    /// Because the width of a character is the **window's** business — the face
    /// and the size — and this type knows neither. So the caller passes a
    /// `width_of` and this function asks it once per grapheme, accumulating the
    /// widths into the boundaries between them.
    ///
    /// ## The boundaries, and not the glyphs
    ///
    /// A caret sits **between** two characters, so the answer is the boundary
    /// nearest the pointer and not the character under it: a pointer half a
    /// character to the left of the third character belongs **before** it, and
    /// one half a character to the right belongs **after** it. The nearest
    /// boundary is exactly that rule.
    ///
    /// ## Graphemes and not characters
    ///
    /// For the reason [`Field::display`] gives: a dead key is one character a
    /// person sees and two `char`s, and a caret that landed between them would
    /// be inside a glyph nobody can see.
    pub fn caret_at_x(&self, x: f32, origin: f32, width_of: &dyn Fn(&str) -> f32) -> usize {
        boundary_at_x(&self.value, x, origin, width_of)
    }

    /// Where the caret goes when the person **clicks** at `x` in this field.
    ///
    /// ## The rule
    ///
    /// * a click **on the text** puts the caret where it was clicked;
    /// * a click **left of the text** — the field's **label**, the padding beside
    ///   it, the gap between them — puts the caret at the **end** of the value.
    ///
    /// The second half is the rule a **browser** follows when the label of an
    /// `<input>` is clicked: the field takes the keyboard and the value is ready
    /// to be continued. It is also what a person who clicked a field expects —
    /// the next character belongs at the end of what is already there.
    ///
    /// ## Why it is one function
    ///
    /// Because the window asks *"where does the caret go when the person
    /// clicks"* in several places — the modal's fields, the session sheet's, the
    /// settings page's rows, the quick-connect row, the tree filter, the
    /// scrollback needle and the two path fields — and each of them answered it
    /// for itself. The defect this fixes was one of those answers: the modal's
    /// fields kept the **old** caret when the click landed on the label, so the
    /// caret did not move at all, and the person saw a focused field whose caret
    /// was somewhere else.
    ///
    /// ## The other half of the rule, kept where it belongs
    ///
    /// A field whose text starts at its **left edge** (the path field's window,
    /// the scrollback needle, the tree filter) has no label in the way, and a
    /// click in its left margin is a click in the field: the **first** boundary
    /// is the right answer there, and [`Field::caret_at_x`] already says so.
    /// This function is for the fields that have a label beside them.
    pub fn caret_after_click(&self, x: f32, origin: f32, width_of: &dyn Fn(&str) -> f32) -> usize {
        if x < origin {
            return self.value.chars().count();
        }
        self.caret_at_x(x, origin, width_of)
    }

    pub fn is_empty(&self) -> bool {
        self.value.is_empty()
    }

    pub fn clear(&mut self) {
        self.value.clear();
        self.caret = 0;
        self.anchor = None;
        self.history = History::default();
    }

    /// The value, and then an **empty** field — including the caret, which would
    /// otherwise be left pointing past the end of a string that no longer has
    /// that many characters.
    pub fn take(&mut self) -> String {
        let out = std::mem::take(&mut self.value);
        // The caret **and** the scroll go back to zero. `mem::take` empties the
        // value and leaves both pointing into it, so the next character typed
        // into the reused field would be inserted at byte 12 of an empty string
        // — `byte_of` would clamp to the end, so it would look like it worked
        // here, and would not on a field whose next value is longer.
        self.caret = 0;
        self.anchor = None;
        self.history = History::default();
        out
    }

    /// Replace the whole value, with the caret at its end.
    ///
    /// This is what a **paste** into a field is: the value arrives whole rather
    /// than one character at a time, so the caret has to be moved rather than
    /// left where it was — a field pasted into with the caret at 0 would put
    /// the next typed character in front of the paste.
    pub fn set_text(&mut self, text: &str) {
        self.value = text.to_string();
        self.caret = text.chars().count();
        self.anchor = None;
        self.history = History::default();
    }

    /// The selection as `(start, end)` **character** indices, in order, or
    /// `None` when nothing is selected.
    ///
    /// A selection of zero characters is not a selection: a person who pressed
    /// `Shift+Left` at the start of the text has selected nothing, and a
    /// selection that drew an empty highlight would be a control whose effect
    /// cannot be seen.
    pub fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        if anchor == self.caret {
            return None;
        }
        Some(if anchor < self.caret {
            (anchor, self.caret)
        } else {
            (self.caret, anchor)
        })
    }

    /// The selected text, or `None` when nothing is selected.
    pub fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selection()?;
        let from = byte_of(&self.value, start);
        let to = byte_of(&self.value, end);
        Some(self.value[from..to].to_string())
    }

    /// The selection in displayed grapheme columns, matching `display()` and
    /// `display_caret()` for painters.
    pub fn display_selection(&self) -> Option<(usize, usize)> {
        let (start, end) = self.selection()?;
        if self.masked && !self.revealed {
            let before = self.value[..byte_of(&self.value, start)]
                .graphemes(true)
                .count();
            let selected = self.value[byte_of(&self.value, start)..byte_of(&self.value, end)]
                .graphemes(true)
                .count();
            Some((before, before + selected))
        } else {
            let before = self.value[..byte_of(&self.value, start)]
                .graphemes(true)
                .count();
            let end = self.value[..byte_of(&self.value, end)]
                .graphemes(true)
                .count();
            Some((before, end))
        }
    }

    /// Select everything. The anchor is the start and the caret the end, so a
    /// following `Backspace` deletes the whole value and typing replaces it.
    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.caret = self.value.chars().count();
    }

    /// Select the characters between `anchor` and `caret`, clamped to the value.
    /// Mouse drags use this so pointer and keyboard selection share one field state.
    pub fn select_range(&mut self, anchor: usize, caret: usize) {
        let len = self.value.chars().count();
        self.anchor = Some(anchor.min(len));
        self.caret = caret.min(len);
    }

    /// Select the word at a caret position. Punctuation is selected as one
    /// grapheme, while letters, numbers, marks and underscores form words.
    pub fn select_word_at(&mut self, caret: usize) {
        let graphemes: Vec<_> = self.value.grapheme_indices(true).collect();
        if graphemes.is_empty() {
            self.select_all();
            return;
        }
        let chars = self.value.chars().count();
        let pos = caret.min(chars);
        let byte = byte_of(
            &self.value,
            if pos == chars {
                pos.saturating_sub(1)
            } else {
                pos
            },
        );
        let Some(mut index) = graphemes
            .iter()
            .position(|(start, text)| byte < *start + text.len())
        else {
            self.set_caret(pos);
            return;
        };
        let wordish = |text: &str| text.chars().any(|c| c.is_alphanumeric() || c == '_');
        if wordish(graphemes[index].1) {
            let mut first = index;
            let mut last = index + 1;
            while first > 0 && wordish(graphemes[first - 1].1) {
                first -= 1;
            }
            while last < graphemes.len() && wordish(graphemes[last].1) {
                last += 1;
            }
            let start = self.value[..graphemes[first].0].chars().count();
            let end_byte = graphemes
                .get(last)
                .map(|(start, _)| *start)
                .unwrap_or(self.value.len());
            let end = self.value[..end_byte].chars().count();
            self.select_range(start, end);
        } else {
            index += 1;
            let start = self.value[..graphemes[index - 1].0].chars().count();
            let end_byte = graphemes
                .get(index)
                .map(|(start, _)| *start)
                .unwrap_or(self.value.len());
            self.select_range(start, self.value[..end_byte].chars().count());
        }
    }

    /// Drop the selection and leave the caret where it is.
    pub fn clear_selection(&mut self) {
        self.anchor = None;
    }

    /// Delete the selection, and report whether there was one.
    pub fn delete_selection(&mut self) -> bool {
        if self.read_only || self.selection().is_none() {
            return false;
        }
        self.record();
        self.remove_selection()
    }

    /// The removal itself, inside an edit that has already recorded its step.
    fn remove_selection(&mut self) -> bool {
        let Some((start, end)) = self.selection() else {
            return false;
        };
        let from = byte_of(&self.value, start);
        let to = byte_of(&self.value, end);
        self.value.replace_range(from..to, "");
        self.caret = start;
        self.anchor = None;
        true
    }

    /// Insert `text` at the caret, replacing a selection when there is one.
    ///
    /// The **one** insert every door uses — a character from the keyboard and a
    /// string from the clipboard are the same edit, and two paths would differ
    /// exactly in whether they replaced the selection.
    pub fn insert_str(&mut self, text: &str) {
        if text.is_empty() || self.read_only {
            return;
        }
        // Characters typed one after another are one undo step, up to the next word.
        let mut chars = text.chars();
        let typed = match (chars.next(), chars.next()) {
            (Some(ch), None) => Some(ch),
            _ => None,
        };
        let after_space = self.value[..byte_of(&self.value, self.caret)]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace);
        let same_step = self.history.typing_at == Some(self.caret)
            && self.selection().is_none()
            && typed.is_some_and(|ch| ch.is_whitespace() || !after_space);
        if !same_step {
            self.record();
        }
        self.remove_selection();
        self.anchor = None;
        let at = byte_of(&self.value, self.caret);
        // A multi-line value keeps real `\n` and never `\r`: a paste from a Windows
        // clipboard arrives as CRLF.
        let text = if self.rows > 0 && text.contains('\r') {
            std::borrow::Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
        } else {
            std::borrow::Cow::Borrowed(text)
        };
        self.value.insert_str(at, &text);
        self.caret += text.chars().count();
        self.history.typing_at = typed.map(|_| self.caret);
    }

    /// Insert `ch` at the caret, replacing a selection when there is one.
    pub fn insert(&mut self, ch: char) {
        self.insert_str(&ch.to_string());
    }

    /// Remove the character **before** the caret, or the selection.
    /// `false` when there is neither.
    pub fn backspace(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        if self.delete_selection() {
            return true;
        }
        if self.caret == 0 {
            return false;
        }
        self.record();
        self.anchor = None;
        let at = byte_of(&self.value, self.caret - 1);
        let end = byte_of(&self.value, self.caret);
        self.value.replace_range(at..end, "");
        self.caret -= 1;
        true
    }

    /// Remove the character **at** the caret, or the selection.
    /// `false` when there is neither.
    pub fn delete(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        if self.delete_selection() {
            return true;
        }
        let len = self.value.chars().count();
        if self.caret >= len {
            return false;
        }
        self.record();
        self.anchor = None;
        let at = byte_of(&self.value, self.caret);
        let end = byte_of(&self.value, self.caret + 1);
        self.value.replace_range(at..end, "");
        true
    }

    /// Saturating: `left` at the start does nothing. With a selection the caret
    /// goes to the selection's **start**, as in every Windows text box.
    pub fn left(&mut self) {
        self.caret = match self.selection() {
            Some((start, _)) => start,
            None => self.caret.saturating_sub(1),
        };
        self.anchor = None;
    }

    /// With a selection the caret goes to the selection's **end**.
    pub fn right(&mut self) {
        self.caret = match self.selection() {
            Some((_, end)) => end,
            None => (self.caret + 1).min(self.value.chars().count()),
        };
        self.anchor = None;
    }

    /// To the start of the text; in a multi-line field, of the caret's line.
    pub fn home(&mut self) {
        self.anchor = None;
        self.caret = self.line_ends().0;
    }

    /// To the end of the text; in a multi-line field, of the caret's line.
    pub fn end(&mut self) {
        self.anchor = None;
        self.caret = self.line_ends().1;
    }

    /// The two ends `Home` and `End` go to, in characters.
    fn line_ends(&self) -> (usize, usize) {
        let len = self.value.chars().count();
        if self.rows == 0 {
            return (0, len);
        }
        let at = byte_of(&self.value, self.caret);
        let (before, after) = self.value.split_at(at);
        let back = before.chars().rev().take_while(|&c| c != '\n').count();
        let ahead = after.chars().take_while(|&c| c != '\n').count();
        (self.caret - back, self.caret + ahead)
    }

    /// Keeps the state before an edit, for `Ctrl+Z`.
    fn record(&mut self) {
        self.history.typing_at = None;
        if self.masked {
            return;
        }
        self.history.redo.clear();
        if self.history.undo.len() == UNDO_STEPS {
            self.history.undo.remove(0);
        }
        let now = self.snapshot();
        self.history.undo.push(now);
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            value: self.value.clone(),
            caret: self.caret,
            anchor: self.anchor,
        }
    }

    fn restore(&mut self, to: Snapshot) {
        self.value = to.value;
        self.caret = to.caret;
        self.anchor = to.anchor;
        self.history.typing_at = None;
    }

    /// The start of the word before the caret, in characters.
    ///
    /// A word is a run of letters, digits and `_`, and a run of punctuation is a
    /// word of its own, so an address is walked part by part. A hidden value has
    /// no words: a stop inside it would tell where the password has a space.
    fn word_left(&self) -> usize {
        if self.masked && !self.revealed {
            return 0;
        }
        let before = &self.value[..byte_of(&self.value, self.caret)];
        let mut pieces = before.graphemes(true).rev().peekable();
        let mut at = self.caret;
        while let Some(space) = pieces.next_if(|g| word_class(g) == WordClass::Space) {
            at -= space.chars().count();
        }
        if let Some(class) = pieces.peek().map(|g| word_class(g)) {
            while let Some(piece) = pieces.next_if(|g| word_class(g) == class) {
                at -= piece.chars().count();
            }
        }
        at
    }

    /// The start of the word after the caret's, in characters.
    fn word_right(&self) -> usize {
        if self.masked && !self.revealed {
            return self.value.chars().count();
        }
        let after = &self.value[byte_of(&self.value, self.caret)..];
        let mut pieces = after.graphemes(true).peekable();
        let mut at = self.caret;
        if let Some(class) = pieces.peek().map(|g| word_class(g)) {
            while let Some(piece) = pieces.next_if(|g| word_class(g) == class) {
                at += piece.chars().count();
            }
        }
        while let Some(space) = pieces.next_if(|g| word_class(g) == WordClass::Space) {
            at += space.chars().count();
        }
        at
    }

    /// Moves the caret to `to`, extending the selection or dropping it.
    fn move_to(&mut self, to: usize, extend: bool) {
        if extend {
            self.anchor.get_or_insert(self.caret);
        } else {
            self.anchor = None;
        }
        self.caret = to;
    }

    /// Applies one of the editing chords.
    pub fn apply_edit(&mut self, edit: FieldEdit) {
        match edit {
            FieldEdit::WordLeft => self.move_to(self.word_left(), false),
            FieldEdit::WordRight => self.move_to(self.word_right(), false),
            FieldEdit::SelectWordLeft => self.move_to(self.word_left(), true),
            FieldEdit::SelectWordRight => self.move_to(self.word_right(), true),
            FieldEdit::TextHome => self.move_to(0, false),
            FieldEdit::TextEnd => self.move_to(self.value.chars().count(), false),
            FieldEdit::SelectTextHome => self.move_to(0, true),
            FieldEdit::SelectTextEnd => self.move_to(self.value.chars().count(), true),
            FieldEdit::DeleteWordLeft | FieldEdit::DeleteWordRight => {
                if self.read_only || self.delete_selection() {
                    return;
                }
                let to = if edit == FieldEdit::DeleteWordLeft {
                    self.word_left()
                } else {
                    self.word_right()
                };
                if to != self.caret {
                    self.record();
                    self.anchor = Some(to);
                    self.remove_selection();
                }
            }
            FieldEdit::Undo => {
                if let Some(step) = self.history.undo.pop() {
                    let now = self.snapshot();
                    self.history.redo.push(now);
                    self.restore(step);
                }
            }
            FieldEdit::Redo => {
                if let Some(step) = self.history.redo.pop() {
                    let now = self.snapshot();
                    self.history.undo.push(now);
                    self.restore(step);
                }
            }
        }
    }

    /// Extend the selection one character to the left.
    ///
    /// The first extension **anchors** the selection where the caret already
    /// is, which is the rule every editor has: `Shift+Left` twice selects two
    /// characters, not one.
    pub fn select_left(&mut self) {
        self.anchor.get_or_insert(self.caret);
        self.caret = self.caret.saturating_sub(1);
    }

    /// Extend the selection one character to the right.
    pub fn select_right(&mut self) {
        self.anchor.get_or_insert(self.caret);
        self.caret = (self.caret + 1).min(self.value.chars().count());
    }

    /// Extend the selection to where [`Field::home`] goes.
    pub fn select_home(&mut self) {
        self.anchor.get_or_insert(self.caret);
        self.caret = self.line_ends().0;
    }

    /// Extend the selection to where [`Field::end`] goes.
    pub fn select_end(&mut self) {
        self.anchor.get_or_insert(self.caret);
        self.caret = self.line_ends().1;
    }
}

/// What a grapheme is to `Ctrl`+`Left` and `Ctrl`+`Right`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WordClass {
    Space,
    Word,
    Punctuation,
}

fn word_class(grapheme: &str) -> WordClass {
    if grapheme.chars().all(char::is_whitespace) {
        WordClass::Space
    } else if grapheme.chars().any(|c| c.is_alphanumeric() || c == '_') {
        WordClass::Word
    } else {
        WordClass::Punctuation
    }
}

/// The **character** index of the boundary in `text` nearest `x` pixels from
/// `origin`.
///
/// ## The one place a pointer becomes a caret
///
/// Every field in the window answers "where does this click put the caret"
/// with this function, so a field in a panel and a field in a page cannot put
/// the caret in two places. The **nearest boundary** is the rule: a caret sits
/// *between* two characters, so a pointer half a character to the left of the
/// third character belongs **before** it, and one half a character to the
/// right belongs **after** it.
///
/// ## Graphemes and not characters
///
/// For the reason [`Field::display`] gives: a dead key is one character a
/// person sees and two `char`s, and a caret that landed between them would be
/// inside a glyph nobody can see. The **count** is in `char`s, because that is
/// the unit [`Field::caret`] is in and the unit every edit moves by.
///
/// A pointer **left** of the text is the text's **first** boundary, and one
/// **right** of it is the text's **last**: a click in a field's margin is a
/// click in the field, and it must not land the caret in the middle of the
/// value by accident.
pub fn boundary_at_x(text: &str, x: f32, origin: f32, width_of: &dyn Fn(&str) -> f32) -> usize {
    let offset = (x - origin).max(0.0);
    let mut best = 0usize;
    let mut best_d = f32::MAX;
    let mut chars = 0usize;
    let mut at = 0.0f32;
    for g in text.graphemes(true) {
        let before = (at - offset).abs();
        if before < best_d {
            best_d = before;
            best = chars;
        }
        at += width_of(g);
        chars += g.chars().count();
        let after = (at - offset).abs();
        if after < best_d {
            best_d = after;
            best = chars;
        }
    }
    best
}

/// The byte offset of character `caret_chars`, or the end of the string.
///
/// `char_indices().nth(n)` is the one conversion that is right for every `n`: it
/// walks whole characters, so it cannot land inside one, and it yields the end
/// offset when `n` is past the last character — which is what makes `right` at
/// the end and an edit past the last character both total instead of panicking.
fn byte_of(value: &str, caret_chars: usize) -> usize {
    value
        .char_indices()
        .nth(caret_chars)
        .map_or(value.len(), |(b, _)| b)
}

/// How far apart two clicks may be, in **pixels**, and still be one gesture.
///
/// Five pixels is about the distance between two presses of the same finger on
/// one spot, and it is the rule the Settings page's fields and the quick-connect
/// row already keep.
pub const CLICK_SLOP_PX: f32 = 5.0;

/// The **click streak** on a text field.
///
/// The pointer's last press on a field, and how many clicks in a row it was.
///
/// ## Why it is **one** type for the whole window
///
/// A field's **double click** (the word under the pointer) and **triple click**
/// (the whole value) are the same gesture in a panel, on the Settings page, in
/// the quick-connect row and in the Files page's path bars. Written four times
/// they would be four rules that drift, and the first one to drift would be a
/// field where a double click selects a word and the next one where it selects
/// a letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClickStreak<T = ()> {
    /// The target the streak belongs to — a row, a field — so that a click on
    /// another one starts a new streak.
    target: Option<T>,
    /// When the last press was.
    at: Option<std::time::Instant>,
    /// How many clicks in a row it was.
    count: u32,
    /// Where the last press was, in whole pixels.
    x: i32,
}

impl<T> Default for ClickStreak<T> {
    fn default() -> Self {
        ClickStreak {
            target: None,
            at: None,
            count: 0,
            x: 0,
        }
    }
}

impl<T: Copy + PartialEq> ClickStreak<T> {
    /// Counts the press at `x` on `target` and says how many clicks in a row
    /// it is: **1**, **2** or **3**.
    ///
    /// Two presses are one gesture when they are on the **same target**, inside
    /// `window` of each other in time, and within [`CLICK_SLOP_PX`] of each
    /// other in space. The count stops at three: a fourth click is a third
    /// click again, and a field with a fourth gesture would have a rule nobody
    /// could remember.
    pub fn count(
        &mut self,
        target: T,
        x: f32,
        now: std::time::Instant,
        window: std::time::Duration,
    ) -> u32 {
        let at_x = x.round() as i32;
        let same = self.target == Some(target)
            && self
                .at
                .is_some_and(|at| now.saturating_duration_since(at) <= window)
            && (self.x - at_x).abs() <= CLICK_SLOP_PX as i32;
        let count = if same { self.count + 1 } else { 1 };
        self.target = Some(target);
        self.at = Some(now);
        self.count = count;
        self.x = at_x;
        count.min(3)
    }

    /// Forgets the streak: the gesture is over.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// What a press on a text field did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// The caret moved to this character; a drag extends the selection from
    /// here.
    Caret(usize),
    /// The word under the pointer is selected.
    Word,
    /// The whole value is selected.
    All,
}

/// The pointer's press on a text field: the caret, a word, or everything.
///
/// The **one** implementation of the three gestures. A click puts the caret, a
/// double click selects the word under it and a triple click selects the whole
/// value — and every field in the window answers with this, so a field in a
/// panel and a field in the Files page cannot drift apart.
pub fn press(field: &mut Field, caret: usize, count: u32) -> Press {
    match count {
        2 => {
            field.select_word_at(caret);
            Press::Word
        }
        3 => {
            field.select_all();
            Press::All
        }
        _ => {
            field.set_caret(caret);
            Press::Caret(caret)
        }
    }
}

/// How many columns `s` occupies on screen.
///
/// **Graphemes and not `char`s**, for the reason [`Field::display`] gives: one
/// character a person sees is not always one character in the string. It is the
/// same function the mask's length and [`Field::display_caret`] are measured in,
/// so the bullet count, the drawn width and the caret's column cannot be three
/// different numbers.
fn grapheme_count(s: &str) -> usize {
    s.graphemes(true).count()
}

/// A key, reduced to what a field cares about.
///
/// The window turns a winit key into one of these **before** anything looks at
/// it, so the rule "what does this key mean while a field has the keyboard" is
/// one function with a test on it rather than a `match` in an event handler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKey {
    Char(char),
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
    /// `Shift`+`Left`: the caret moves left and the selection follows it.
    SelectLeft,
    /// `Shift`+`Right`: the caret moves right and the selection follows it.
    SelectRight,
    /// `Shift`+`Home`: the selection runs to the start of the text.
    SelectHome,
    /// `Shift`+`End`: the selection runs to the end of the text.
    SelectEnd,
    /// `Ctrl`+`A`: the whole value is selected.
    SelectAll,
    /// `Ctrl`+`C`: the selection goes to the clipboard.
    Copy,
    /// `Ctrl`+`V`: the clipboard is inserted at the caret.
    Paste,
    /// `Ctrl`+`X`: the selection goes to the clipboard and is removed.
    Cut,
    /// A word, text-end or undo chord.
    Edit(FieldEdit),
    Submit,
    /// `Ctrl`+`Enter`: submit the form even from a multi-line field, where plain
    /// `Enter` is a newline.
    SubmitForm,
    /// `Up` inside a multi-line field: the caret moves one line up.
    Up,
    /// `Down` inside a multi-line field: the caret moves one line down.
    Down,
    Cancel,
    /// The **focus** moves to the next focusable row.
    ///
    /// ## Why it is a field key at all
    ///
    /// Because the panel's keys are **one table**: the window turns a winit
    /// key into one of these before anything looks at it, and `Tab` is a key
    /// the **panel** owns — the focus trap is the panel's rule and not the
    /// window's. A `Tab` that the window handled would be a second answer to
    /// "what does `Tab` mean while a panel is open".
    Tab,
    /// `Shift`+`Tab`: the focus moves the other way.
    BackTab,
}

/// What that key does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldEffect {
    /// Insert this character at the caret.
    Insert(char),
    /// Remove a character. Which one is the caller's: `Delete` removes **at** the
    /// caret and `Backspace` **before** it, and collapsing the two here would
    /// make one of them unreachable.
    Delete,
    /// Move the caret by this many characters.
    Move(i8),
    /// Move the caret by this many characters, **extending the selection**.
    MoveSelect(i8),
    Home,
    End,
    /// Extend the selection to the start of the text.
    SelectHome,
    /// Extend the selection to the end of the text.
    SelectEnd,
    /// Select the whole value.
    SelectAll,
    /// Put the selection on the clipboard (the window's).
    Copy,
    /// Insert the clipboard (the window's).
    Paste,
    /// Copy and remove the selection (the window's).
    Cut,
    /// Apply a word, text-end or undo chord ([`Field::apply_edit`]).
    Edit(FieldEdit),
    /// The value is finished. A field must never swallow this.
    Submit,
    /// Abandon the value and give the keyboard back.
    Cancel,
    None,
}

/// What a key means while a field has the keyboard.
///
/// **Total over [`FieldKey`]**: every variant has an arm, and the test asserts
/// one effect per variant. A new variant that was not added here would fail that
/// test rather than quietly do nothing.
pub fn key_for_field(key: FieldKey) -> FieldEffect {
    match key {
        FieldKey::Char(ch) => FieldEffect::Insert(ch),
        // Both remove a character. Which side of the caret is decided by the
        // caller, which knows which key was pressed; this function only says
        // that a character goes.
        FieldKey::Backspace | FieldKey::Delete => FieldEffect::Delete,
        FieldKey::Left => FieldEffect::Move(-1),
        FieldKey::Right => FieldEffect::Move(1),
        FieldKey::SelectLeft => FieldEffect::MoveSelect(-1),
        FieldKey::SelectRight => FieldEffect::MoveSelect(1),
        FieldKey::Home => FieldEffect::Home,
        FieldKey::End => FieldEffect::End,
        FieldKey::SelectHome => FieldEffect::SelectHome,
        FieldKey::SelectEnd => FieldEffect::SelectEnd,
        FieldKey::SelectAll => FieldEffect::SelectAll,
        FieldKey::Copy => FieldEffect::Copy,
        FieldKey::Paste => FieldEffect::Paste,
        FieldKey::Cut => FieldEffect::Cut,
        FieldKey::Edit(edit) => FieldEffect::Edit(edit),
        FieldKey::Submit | FieldKey::SubmitForm => FieldEffect::Submit,
        FieldKey::Cancel => FieldEffect::Cancel,
        // `Tab` and `Shift`+`Tab` move the **focus**, and a field has no
        // focus of its own to move — they belong to the panel that holds the
        // field, and the panel asks for them before the row is reached.
        // `None` is the honest answer here: the key is not the field's.
        FieldKey::Tab | FieldKey::BackTab | FieldKey::Up | FieldKey::Down => FieldEffect::None,
    }
}
