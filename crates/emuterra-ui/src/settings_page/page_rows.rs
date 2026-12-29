use super::*;

/// Where the keyboard is inside the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageFocus {
    /// The **category tabs** have it: `Left`/`Right` move between them,
    /// `Enter` opens the selected one.
    ///
    /// The tabs are **not** one of the page's `Tab` stops:
    /// they are moved with `Left`/`Right`, the way a tab strip works, and the
    /// mouse reaches them.
    Categories,
    /// A **row** has it: `Up`/`Down` move between the rows of the page.
    ///
    /// The row is [`SettingsPage::selected_row`]'s — the **one** way to be on a
    /// row — and it is one stop of the `Tab` order per row, in the
    /// order the page draws them.
    Rows,
    /// The **search field** has the caret: every printable key is text.
    ///
    /// It is the **first** stop of the `Tab` order, so `Tab` here moves on to the
    /// first row's control rather than leaving the page.
    Search,
    /// One of the foot's **three buttons** has it: `Enter` (or `Space`) presses it
    /// and `Tab` moves on.
    ///
    /// The button is the payload and not an index beside it, so "which button is
    /// focused" and "what does `Enter` press" cannot be two answers. It follows
    /// the whole of the page's stop list — the search, every row, then OK ·
    /// Cancel · Apply.
    Buttons(PageButton),
}

/// One stop of the page's `Tab` order.
///
/// The order is a **list of stops**: the search field, each row's control in the
/// page's row order, then the foot's three buttons — and the last wraps to the
/// first, the panel's own rule ([`crate::modal::Modal::cycle_focus`]). The
/// **categories** are deliberately not in it: `Left`/`Right` move them, the way
/// a tab strip works.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageStop {
    /// The search field.
    Search,
    /// A row's control, by its place in the order the page draws its rows.
    Row(usize),
    /// One of the foot's buttons.
    Button(PageButton),
}

impl PageStop {
    /// The focus this stop is.
    pub(super) fn focus(self) -> PageFocus {
        match self {
            PageStop::Search => PageFocus::Search,
            PageStop::Row(_) => PageFocus::Rows,
            PageStop::Button(button) => PageFocus::Buttons(button),
        }
    }
}

/// Which way the property page **turns** when the keyboard asks for a row to be
/// shown.
///
/// The turn follows the focus: a focus that moved **down** the rows turns the page
/// down and leaves the row at the page's **top**, a focus that moved **up** turns
/// the page up and leaves the row at the page's **foot**. A jump — a search hit, a
/// click — turns the page **down**, which is the page's own convention for a jump
/// ([`SettingsPage::select_row`] puts the row at the top).
///
/// ## Why the turn is a page and not a row
///
/// A page that turned by **one row** would leave the focused row standing in the
/// same place on the page: the row below it came up to take its place, so the
/// ring — which is drawn around the row — would not move at all. Three `Tab`
/// presses in a row would leave the ring in one spot, and a ring that stands
/// still says nothing about where the keyboard is. Turning the page puts the
/// focused row at the **leading edge** of the new page, so the ring moves with
/// every step, in both directions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageTurn {
    /// Down: the row becomes the page's **first** row.
    Down,
    /// Up: the row becomes the page's **last** row.
    Up,
}

/// The shortcut capture armed on a row's open field — the settings-input
/// plan's **T6**.
///
/// The **row** it belongs to and the **machine**: the key is the schema key of
/// the binding whose field is listening, and the machine is the shared
/// `emuterra_session::keybinds::Capture` — armed by the click that opened
/// [`RowEdit`], owning every press until it completes, is cancelled, or dies
/// with the edit. The page holds it and the window drives it; the plate shows
/// [`RowCapture::pending_step`] and the status strip carries the same sentence
/// the Keybindings panel shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowCapture {
    /// The schema key of the binding being recorded.
    pub key: &'static str,
    /// The shared machine, armed with `keyboard.chord_timeout_ms`.
    pub machine: emuterra_session::keybinds::Capture,
}

impl RowCapture {
    /// The pending first step, spelled **with its modifiers** — what the
    /// field's plate shows while the chord waits for its second. `None`
    /// while armed with nothing pressed, and after the capture completes.
    pub fn pending_step(&self) -> Option<String> {
        self.machine.pending_step().map(|step| step.name())
    }
}

/// The row whose field is being typed into, and the text typed so far.
///
/// The **key** is the row's identity, exactly as it is everywhere else in this
/// module: an index would name another row after a category change, and the edit
/// would commit to a setting the person never opened.
///
/// ## Why the text is a [`Field`] and not a `String`
///
/// Because the product already has **one** answer to *one line of text, with a
/// caret, that a person types into*: [`crate::field::Field`], which the modal's
/// input row, the quick-connect row and the SFTP path use. A `String` beside a
/// field would be two answers to "what is being typed", so the page asks the
/// field for every edit — `insert`, `backspace`, `delete`, `left`, `right`,
/// `home`, `end` — and walks no text of its own. The selection the field opens
/// with is what makes the first key replace the value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowEdit {
    /// The schema key of the row being edited.
    pub key: &'static str,
    /// The field holding the text — what `Enter` will hand
    /// [`SettingsPage::edit_row`], and where the caret the painter draws lives.
    pub field: Field,
    /// The value the row held **on disk** when the edit opened.
    ///
    /// Kept beside the field because [`SettingsPage::edit_row`] needs it to decide
    /// whether the text is a change, and the page holds no copy of the file: the
    /// value the person started from is a fact of the moment the field took the
    /// caret, and re-reading the file at `Enter` would answer with a value somebody
    /// else may have written in between.
    pub current: String,
    /// The text the field opened with when that is not the row's value (the
    /// drawn colour of a colour nobody changed): left alone, it writes nothing.
    pub shown: Option<String>,
}

/// The row whose colour **sheet** is open.
///
/// The sheet is **page state** beside [`SettingsPage::edit`] and
/// [`SettingsPage::capture`], not window state and not a `Modal`: it opens from
/// a row, writes the page's **draft** through [`SettingsPage::edit_row`],
/// and it dies on the page's doors — Cancel, leaving the page, a popup opening,
/// save. Its value is a colour, not a question, so it adds no `ModalPurpose`.
///
/// ## What it holds
///
/// * [`RowColour::hsv`] is the sheet's colour — **arbitrary RGB**,
///   with hue around the band, saturation and value in the square, the maths the session crate's;
/// * [`RowColour::hex`] is the field beside them — the typed route stays, and
///   it is optional: OK commits what the field reads, and an unreadable field
///   **shows invalid and is not committed**;
/// * [`RowColour::restore`] is the draft the row showed when the sheet opened —
///   *Cancel* writes nothing and puts it back, which is also what makes a
///   *Reset* press (an immediate draft write) undoable inside the sheet;
/// * [`RowColour::current`] is the value on disk, because [`SettingsPage::edit_row`]
///   asks for it and the page holds no copy of the file (the reason `RowEdit`
///   carries its own).
#[derive(Debug, Clone, PartialEq)]
pub struct RowColour {
    /// The schema key of the colour being picked.
    pub key: &'static str,
    /// The value the row held **on disk** when the sheet opened.
    pub current: String,
    /// The value the row **showed** when the sheet opened — pending or disk;
    /// Cancel restores it and a sheet that never wrote leaves it equal to nothing.
    pub restore: String,
    /// The sheet's colour: `[hue 0..360, saturation 0..=1, value 0..=1]`,
    /// sRGB convention (the session crate's [`emuterra_session::colour::rgb_to_hsv`]).
    pub hsv: [f32; 3],
    /// The hex field — the vocabulary's [`Field`], the one text type of this window.
    pub hex: Field,
    /// Whether the field's text is unreadable **now** — shown under the field
    /// and never committed.
    pub invalid: bool,
    /// Whether the sheet has **already written** the row's draft. *Reset* is an
    /// immediate draft write (that is what makes it the one control for
    /// "inherit"), and this is the flag that lets a sheet closed without *OK*
    /// take it back.
    pub wrote: bool,
    /// Where the keyboard is inside the sheet.
    pub focus: ColourFocus,
}

impl RowColour {
    /// Opens the sheet for `key`. `start_hex` is the colour the window **draws**
    /// now — never the file's string — spelled into the field in the picker's
    /// form: lowercase `#rrggbb`.
    pub fn open(key: &'static str, current: &str, restore: &str, start_hex: &str) -> Self {
        let mut sheet = Self {
            key,
            current: current.to_string(),
            restore: restore.to_string(),
            hsv: [0.0, 0.0, 0.0],
            hex: Field::with_text(""),
            invalid: false,
            wrote: false,
            focus: ColourFocus::Hue,
        };
        sheet.set_start(start_hex);
        sheet
    }

    /// Points the sheet at `hex`: the field, the band and the square all move
    /// to that colour. A value the parser cannot read leaves the sheet where it
    /// was — the start spelling is the effective colour's and always reads.
    pub fn set_start(&mut self, hex: &str) {
        if let Some(bytes) = hex_to_bytes(hex) {
            self.hsv = emuterra_session::colour::rgb_to_hsv(bytes);
        }
        self.hex = Field::with_text(&self.spelled_hex());
        self.invalid = false;
    }

    /// The square's colour as the sheet writes it: lowercase `#rrggbb`.
    pub fn spelled_hex(&self) -> String {
        let [r, g, b] = emuterra_session::colour::hsv_to_rgb(self.hsv);
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    /// The hue band's press or drag: `fraction` 0.0..=1.0 across the circle.
    pub fn set_hue_at(&mut self, fraction: f32) {
        self.hsv[0] = fraction.clamp(0.0, 1.0) * 360.0;
        self.sync_from_square();
    }

    /// The square's press or drag: `x` is saturation (left to right), `y` is
    /// value (**top = 1.0**, bottom = 0.0) — the square is drawn light at the
    /// top, the way every colour grid a person has learned reads.
    pub fn set_square_at(&mut self, x: f32, y: f32) {
        self.hsv[1] = x.clamp(0.0, 1.0);
        self.hsv[2] = (1.0 - y).clamp(0.0, 1.0);
        self.sync_from_square();
    }

    /// The square's **keyboard**: arrows nudge saturation and value in steps —
    /// the 2-D target is drivable without a pointer.
    pub fn nudge_square(&mut self, d_sat: f32, d_val: f32) {
        self.hsv[1] = (self.hsv[1] + d_sat).clamp(0.0, 1.0);
        self.hsv[2] = (self.hsv[2] + d_val).clamp(0.0, 1.0);
        self.sync_from_square();
    }

    /// The hue band's **keyboard**: `delta` in degrees, wrapping the circle.
    pub fn nudge_hue(&mut self, delta: f32) {
        self.hsv[0] = ((self.hsv[0] + delta) % 360.0 + 360.0) % 360.0;
        self.sync_from_square();
    }

    /// A gesture moved the square: the hex field says the same colour (the picker writes lowercase `#rrggbb`, and it is what the person sees).
    pub(super) fn sync_from_square(&mut self) {
        let text = self.spelled_hex();
        self.hex = Field::with_text(&text);
        self.invalid = false;
    }

    /// Text the person typed into the field: it **stays typed**, the square
    /// follows while it reads, and an unreadable value is flagged — never
    /// silently replaced.
    pub fn set_typed_hex(&mut self) {
        let text = self.hex.value();
        self.invalid = !emuterra_session::colour::is_colour(text);
        if let Some(bytes) = hex_to_bytes(text) {
            self.hsv = emuterra_session::colour::rgb_to_hsv(bytes);
        }
    }

    /// The value **OK** writes: the field's text, normalized — lowercase, a
    /// three-digit hex doubled to six, the empty string kept as the inherit
    /// spelling (the grammar accepts all three, ).`None` is
    /// "unreadable": the sheet stays open and says so (AC-5's sibling).
    pub fn commit_value(&self) -> Option<String> {
        let text = self.hex.value().trim();
        if text.is_empty() {
            return Some(String::new());
        }
        let bytes = hex_to_bytes(text)?;
        let [r, g, b] = bytes;
        Some(format!("#{r:02x}{g:02x}{b:02x}"))
    }

    /// **Reset** points the sheet at the schema's own default — the one control
    /// for "inherit": a chrome role's default is the hex the theme overrides, a
    /// palette key's default is the empty string, and the colour drawn by
    /// either is the colour the sheet keeps showing until the person moves it
    /// (AC-3: Reset on an inherited key changes nothing **drawn**, and it never
    /// writes the drawn colour as an override).
    pub fn reset_value(&self) -> String {
        spec_for(self.key)
            .map(|spec| spec.default.to_string())
            .unwrap_or_default()
    }

    /// Applying a Reset's written value to the sheet: the field spells what was
    /// written (a role key's default hex, a palette key's empty inherit) and
    /// the square holds the colour the window now draws — the **effective**
    /// one, asked of the caller who owns the chrome (the app re-opens through
    /// [`RowColour::set_start`]).
    pub fn after_reset(&mut self, written: &str, effective: &str) {
        self.hex = Field::with_text(written);
        self.invalid = false;
        // The caller wrote the draft with it — *Cancel* owes the row its value
        // back.
        self.wrote = true;
        if let Some(bytes) = hex_to_bytes(effective) {
            self.hsv = emuterra_session::colour::rgb_to_hsv(bytes);
        }
    }
}

/// The sRGB bytes of a hex the session parser can read.
pub(super) fn hex_to_bytes(hex: &str) -> Option<[u8; 3]> {
    let rgba = emuterra_session::colour::hex_to_rgba(hex)?;
    Some([
        emuterra_session::colour::linear_to_srgb(rgba[0]),
        emuterra_session::colour::linear_to_srgb(rgba[1]),
        emuterra_session::colour::linear_to_srgb(rgba[2]),
    ])
}

/// Where the keyboard is **inside** the colour sheet — one stop per control,
/// walked by `Tab` in reading order and wrapped at both ends, the rule the
/// panel's `Modal::cycle_focus` and the page's own `Tab` order keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColourFocus {
    /// The hue band.
    Hue,
    /// The saturation/value square.
    Square,
    /// The hex field — the field owns every printable key while it has the caret.
    Hex,
    /// One of the foot's three buttons.
    Foot(ColourFoot),
}

/// The colour sheet's foot — **OK · Cancel · Reset**.
///
/// A value and not an index, the reason [`PageButton`] is one. *OK* is the
/// sheet's primary action and the one default button `Enter` presses; *Cancel*
/// is always there; *Reset* is inherit, labelled with what it writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColourFoot {
    /// **Cancel**: nothing written, the prior draft restored.
    Cancel,
    /// **Reset**: write the schema default — the inherit.
    Reset,
    /// **OK**: write the picked colour through `edit_row`.
    Ok,
}

/// Every foot button of the sheet, left to right — the order drawn and hit.
pub const COLOUR_FOOT: [ColourFoot; 3] = [ColourFoot::Ok, ColourFoot::Reset, ColourFoot::Cancel];

impl ColourFoot {
    /// The button's **role** — the sheet's primary action is *OK*.
    pub fn role(self) -> crate::modal::ButtonRole {
        use crate::modal::ButtonRole;
        match self {
            ColourFoot::Ok => ButtonRole::Primary,
            ColourFoot::Cancel | ColourFoot::Reset => ButtonRole::Secondary,
        }
    }

    /// The foot button to the **right** of this one, wrapping at the end — the
    /// `Right` arrow's move inside the foot.
    pub fn next(self) -> ColourFoot {
        let at = COLOUR_FOOT
            .iter()
            .position(|button| *button == self)
            .unwrap_or(0);
        COLOUR_FOOT[(at + 1) % COLOUR_FOOT.len()]
    }

    /// The foot button to the **left** of this one, wrapping at the start.
    pub fn previous(self) -> ColourFoot {
        let at = COLOUR_FOOT
            .iter()
            .position(|button| *button == self)
            .unwrap_or(0);
        COLOUR_FOOT[(at + COLOUR_FOOT.len() - 1) % COLOUR_FOOT.len()]
    }

    /// The button's **name** for a driving script: `cancel` · `reset` · `ok`.
    pub fn name(self) -> &'static str {
        match self {
            ColourFoot::Cancel => "cancel",
            ColourFoot::Reset => "reset",
            ColourFoot::Ok => "ok",
        }
    }

    /// The button's label. *Cancel* and *OK* are the window's common button
    /// words — the same two rows [`PageButton::label`] reads, because a second
    /// wording of one word is a second answer; *Reset* is the **inherit
    /// sentence**: it names what it writes for the key it sits under.
    pub fn label(self, key: &str) -> String {
        match self {
            ColourFoot::Cancel => tr!("button-cancel"),
            ColourFoot::Ok => tr!("button-ok"),
            ColourFoot::Reset => colour_inherit_label(key),
        }
    }
}

/// The sheet's Tab order, walked by [`ColourFocus`]: band, square, field, then
/// the three foot buttons, wrapping at both ends.
pub(super) const COLOUR_STOPS: [ColourFocus; 6] = [
    ColourFocus::Hue,
    ColourFocus::Square,
    ColourFocus::Hex,
    ColourFocus::Foot(ColourFoot::Ok),
    ColourFocus::Foot(ColourFoot::Cancel),
    ColourFocus::Foot(ColourFoot::Reset),
];

impl ColourFocus {
    /// The next stop (`Tab`), wrapped.
    pub fn next(self) -> ColourFocus {
        let at = COLOUR_STOPS
            .iter()
            .position(|stop| *stop == self)
            .unwrap_or(0);
        COLOUR_STOPS[(at + 1) % COLOUR_STOPS.len()]
    }

    /// The previous stop (`Shift+Tab`), wrapped.
    pub fn previous(self) -> ColourFocus {
        let at = COLOUR_STOPS
            .iter()
            .position(|stop| *stop == self)
            .unwrap_or(0);
        COLOUR_STOPS[(at + COLOUR_STOPS.len() - 1) % COLOUR_STOPS.len()]
    }
}

/// The title the search's jump and the a11y tree read for a sheet — one
/// sentence, one place.
pub fn colour_status_sentence(key: &str) -> String {
    tr!(
        "colour-picker.opened",
        "label" => &crate::setting_labels::label_for(key)
    )
}

/// What a key press means to the **page**.
///
/// ## Why this is a table and not a match inside the event handler
///
/// Because the window's rule — *a letter still reaches the shell* — is a claim
/// about **which keys the page does not take**, and a rule that is written inside
/// a handler is a rule no test can ask about without a window. The answer has
/// three states and the third one is the whole point:
///
/// - [`PageKey::Pass`] — not the page's: the key goes on to the window's own
///   bindings and to the shell behind the page, exactly as the session tree's keys
///   do;
/// - [`PageKey::Take`] — the page takes it and has nothing further to do (a field
///   owns every key while it has the caret, and `Tab` in a search field is not a
///   byte for the shell);
/// - the rest name what the page does with it.
///
/// **No modified key is ever the page's**: `Ctrl+Tab` leaves the page, `Ctrl+Q`
/// closes the window and `Alt+letter` opens a menu, and a page that took them
/// would be a keyboard trap with a friendlier face.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageKey {
    /// Not the page's: the key goes on to the window and the shell.
    Pass,
    /// The page takes the key and does nothing more with it.
    Take,
    /// `Left` — the previous category, or the caret left in a field.
    Left,
    /// `Right` — the next category, or the caret right in a field.
    Right,
    /// `Up`.
    Up,
    /// `Down`.
    Down,
    /// `Enter` — open the focused control, or commit the field being edited.
    Activate,
    /// A printable character.
    Text(char),
    /// `Backspace` — the character before the caret in the field being edited.
    Backspace,
    /// `Delete` — the character after the caret in the field being edited.
    Delete,
    /// `Home` — the caret to the start of the field being edited.
    Home,
    /// `End` — the caret to the end of the field being edited.
    End,
    /// `Tab` — the next stop of the page's order.
    Next,
    /// `Shift+Tab` (`BackTab`) — the previous stop of the page's order.
    Previous,
    /// `Escape` — leave the field being edited, close the search, or give the
    /// page's keyboard back to the terminal.
    Leave,
}

/// What `key` means to the page, given where its keyboard is and whether a row's
/// field is being typed into.
///
/// The one function the app asks, so four claims — a
/// letter reaches the shell, the focused control takes its keys, `Left`/`Right`
/// move in the page, and the page is left with `Ctrl+Tab` — are one rule with tests
/// on it rather than four branches of an event handler.
pub fn page_key(focus: PageFocus, editing: bool, key: &emuterra_termcore::Key) -> PageKey {
    use emuterra_termcore::KeyCode;
    // The window's own chords are never the page's, in any state: a modified key is
    // a binding's (`Ctrl+Tab`, `Ctrl+Q`, `Ctrl+Shift+F`) or the program's
    // (`Ctrl+C`), and the page has no chord of its own to take it with.
    if key.ctrl || key.alt {
        return PageKey::Pass;
    }
    let text = match key.code {
        KeyCode::Char(c) => Some(c),
        _ => None,
    };
    if editing {
        return match key.code {
            KeyCode::Escape => PageKey::Leave,
            KeyCode::Enter => PageKey::Activate,
            KeyCode::Backspace => PageKey::Backspace,
            // While the edit is open, the caret's keys are the
            // field's — `Left`/`Right` and `Home`/`End` move it, `Delete` removes
            // the character after it — and **none of them reaches the shell**.
            KeyCode::Delete => PageKey::Delete,
            KeyCode::Left => PageKey::Left,
            KeyCode::Right => PageKey::Right,
            KeyCode::Home => PageKey::Home,
            KeyCode::End => PageKey::End,
            _ => match text {
                Some(c) => PageKey::Text(c),
                // A field owns every key: `Tab`, the function keys and the rest are
                // the field's silence, not the shell's bytes.
                None => PageKey::Take,
            },
        };
    }
    match focus {
        // A field owns **every** key while it has the caret.
        //
        // `Tab` is the **page's** here: the search field is
        // the **first** stop of the page's order, so `Tab` moves on to the first
        // row's control instead of being swallowed. `Up`/`Down` move the **hit
        // list's** selection and the caret's keys are the
        // field's.
        PageFocus::Search => match key.code {
            KeyCode::Escape => PageKey::Leave,
            KeyCode::Enter => PageKey::Activate,
            KeyCode::Backspace => PageKey::Backspace,
            KeyCode::Delete => PageKey::Delete,
            KeyCode::Left => PageKey::Left,
            KeyCode::Right => PageKey::Right,
            KeyCode::Home => PageKey::Home,
            KeyCode::End => PageKey::End,
            KeyCode::Up => PageKey::Up,
            KeyCode::Down => PageKey::Down,
            KeyCode::Tab => PageKey::Next,
            KeyCode::BackTab => PageKey::Previous,
            _ => match text {
                Some(c) => PageKey::Text(c),
                None => PageKey::Take,
            },
        },
        PageFocus::Categories => match key.code {
            KeyCode::Left => PageKey::Left,
            KeyCode::Right => PageKey::Right,
            // Down and Enter step into the category's rows — the page's own order,
            // tabs then list, which is the mockup's reading order.
            KeyCode::Down | KeyCode::Enter => PageKey::Activate,
            // `Tab` is the page's even from the tabs: the
            // categories are not a stop, so it enters the order at its first stop
            // and `Shift+Tab` at its last. A page that let `Tab` through here would
            // be the keyboard trap the panel this page replaces never was.
            KeyCode::Tab => PageKey::Next,
            KeyCode::BackTab => PageKey::Previous,
            KeyCode::Escape => PageKey::Leave,
            _ => PageKey::Pass,
        },
        PageFocus::Rows => match key.code {
            KeyCode::Up => PageKey::Up,
            KeyCode::Down => PageKey::Down,
            KeyCode::Enter => PageKey::Activate,
            // Space is the checkbox's and the combo's key, which is what every
            // property sheet has always used; on a field row it opens the edit too.
            KeyCode::Char(' ') => PageKey::Activate,
            KeyCode::Tab => PageKey::Next,
            KeyCode::BackTab => PageKey::Previous,
            KeyCode::Escape => PageKey::Leave,
            // **`Left`/`Right` are not the rows'**: the page's
            // keys on a selected row are `Up`, `Down`, `Enter`, `Space` and `Esc`,
            // and the arrows are the **shell's** — `readline`'s word movement and
            // every full-screen program's own. They reach it exactly as a printable
            // key does with a row selected. (While a **field's edit** is open they
            // are the caret's — the branch above.) Everything else reaches the
            // shell: the page is **not** a trap, and a person reading the list can
            // still type a command.
            _ => PageKey::Pass,
        },
        // A foot button has the keyboard: `Enter`/`Space` presses it, `Tab` walks on,
        // `Esc` goes back to the tabs — and every other key is the shell's, so a
        // person who landed on OK with `Tab` can still type a command.
        PageFocus::Buttons(_) => match key.code {
            KeyCode::Enter | KeyCode::Char(' ') => PageKey::Activate,
            KeyCode::Tab => PageKey::Next,
            KeyCode::BackTab => PageKey::Previous,
            KeyCode::Escape => PageKey::Leave,
            _ => PageKey::Pass,
        },
    }
}

/// One row of the property page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageRow {
    /// The schema key — the row's identity and the writer's address.
    pub key: &'static str,
    /// The label the person reads; the schema key in brackets when the
    /// technical names are shown.
    pub label: String,
    /// The schema's own description, under the label.
    pub doc: Option<&'static str>,
    /// The schema's default, as the schema writes it — what Reset restores and
    /// what the row compares the current value with.
    pub default: String,
    /// The value on disk (the current value), in the spelling the schema writes
    /// that kind with.
    pub current: String,
    /// The value the person typed, when it differs from `current`.
    pub pending: Option<String>,
    /// The widget the row is drawn with, decided once from the schema's `Kind`
    /// and its `allowed`.
    ///
    /// The field's **width** is not here: that is [`crate::control_width`]'s
    /// answer for the row's key (`control_width::kind_for_key`), and "how wide is
    /// this field" is a different question from "what is drawn" — a bool has no
    /// field plate at all.
    pub widget: PageWidget,
    /// The choices of a combo — the schema's own `allowed`, or a bool's two
    /// values. `None` is a typed field.
    pub choices: Option<Vec<&'static str>>,
    /// What the row says about the last write: clamped, refused, or nothing.
    pub message: Option<RowMessage>,
    /// The words a font select shows for its value (`Default (…)`, or
    /// `<name> (not installed)`), set by [`SettingsPage::rows`]; `None` for
    /// every other widget.
    pub shown: Option<String>,
}

impl PageRow {
    /// What the control **draws**: the value, or a font select's words for it.
    pub fn shown_value(&self) -> String {
        if self.widget == PageWidget::FontSelect {
            return self
                .shown
                .clone()
                .unwrap_or_else(|| font_value_label(self.key, self.value(), None));
        }
        if self.widget == PageWidget::Combo {
            return crate::setting_labels::value_label(self.key, self.value());
        }
        self.value().to_string()
    }

    /// The value the row **shows and would write**: the pending value when the
    /// page holds one, the value on disk otherwise.
    ///
    /// One answer, because the painter's field, the checkbox's tick and the
    /// Reset's rule all ask it, and three `pending.clone().unwrap_or(current)`
    /// expressions are three places that can forget the pending value.
    pub fn value(&self) -> &str {
        self.pending.as_deref().unwrap_or(&self.current)
    }

    /// Whether the row differs from the schema's default — the **one** rule the
    /// per-row Reset is drawn from.
    pub fn is_modified(&self) -> bool {
        self.value() != self.default
    }

    /// The row's `Default: …` line, as the page prints it — the **catalogue's**
    /// line, not a format of a literal prefix.
    ///
    /// [`shown_default`] is the schema's own naming of a default (the two font
    /// keys are the bundled faces, not the empty string); the words around it
    /// are `settings-page.default-label`'s, and the layout measures this line
    /// while the painter draws it, so both ask this one function and both see
    /// the same language.
    pub fn default_line(&self) -> String {
        emuterra_session::tr!(
            "settings-page.default-label",
            "default" => &shown_default(self.key, &self.default)
        )
    }
}

/// The widget a row is **drawn** with.
///
/// ## Why the shape is a field of its own, and the width is not on the row
///
/// "How wide is this field" and "what is drawn here" are two questions, and
/// [`crate::control_width::ControlKind`] answers only the first
/// (`Number`/`Text`/`Path`). A bool is drawn with no field plate at all and an
/// enum is a combo, so a painter that asked the width kind — or that asked
/// whether `choices == ["true", "false"]` — would be answering "what is drawn"
/// from a second place, and the two answers could disagree. The shape is decided
/// **once**, here, from the schema's [`Kind`] and its `allowed`; the layout asks
/// [`crate::control_width::kind_for_key`] for the width, which is that module's
/// own home.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageWidget {
    /// A [`Kind::Bool`] — the window's checkbox, with no field plate.
    CheckBox,
    /// A [`Kind::Str`] with an `allowed` list — the window's `Select` over
    /// [`PageRow::choices`].
    Combo,
    /// A font-family key: a select over the **installed** families, which are
    /// read lazily (see [`crate::fonts::LazyFamilies`]) and opened as a popup
    /// list ([`SelectPopup`]).
    FontSelect,
    /// Everything else is typed into a field, **including a [`Kind::StrList`]**:
    /// the schema has no list editor, and the row says what it is rather than
    /// promise a widget that cannot be drawn.
    Field,
}

/// The list settings whose entries are long and many: the page edits them in a
/// **multi-line** field, one entry per line.
const LIST_EDITOR_KEYS: [&str; 5] = [
    "ai.mcp.rules.deny",
    "ai.mcp.rules.destructive",
    "ai.mcp.rules.safe",
    "ai.mcp.host_permission",
    "ai.mcp.grants",
];

/// The fewest and the most lines the list editor shows at once; a longer list
/// scrolls with the caret.
pub const LIST_EDITOR_MIN_ROWS: usize = 4;
/// See [`LIST_EDITOR_MIN_ROWS`].
pub const LIST_EDITOR_MAX_ROWS: usize = 8;

/// `Some(minimum rows)` when `key` is edited as one entry per line.
pub fn list_editor_rows(key: &str) -> Option<usize> {
    LIST_EDITOR_KEYS
        .contains(&key)
        .then_some(LIST_EDITOR_MIN_ROWS)
}

/// The lines of the list editor of `row` (value shown or pending): the entries
/// and one free line to type the next one in, kept between the two bounds.
pub fn list_editor_height(row: &PageRow) -> Option<usize> {
    let min = list_editor_rows(row.key)?;
    let entries = row.value().lines().count() + 1;
    Some(entries.clamp(min, LIST_EDITOR_MAX_ROWS))
}

/// The two keys drawn as font selects.
pub fn is_font_key(key: &str) -> bool {
    matches!(key, "terminal.font_family" | "ui.font_family")
}

/// One option of a select: the value it writes and the words it shows.
///
/// The **one** option type of every select in the window: the font select and
/// the schema's own `allowed` lists are the same kind of thing, and the
/// dropdown that shows them is one list.
pub type SelectOption = crate::chrome::DropdownOption;

/// The words a font select shows for `value`: the bundled face for the empty
/// value, `<name> (not installed)` for a family the machine does not have (only
/// once the list is known), the name otherwise.
pub fn font_value_label(
    key: &str,
    value: &str,
    families: Option<&crate::fonts::FontFamilies>,
) -> String {
    if value.is_empty() {
        let face = shown_default(key, "");
        return tr!("settings-page.font-default", "face" => &face);
    }
    match families {
        Some(list) if !list.for_key(key).iter().any(|name| name == value) => {
            tr!("settings-page.font-not-installed", "name" => value)
        }
        _ => value.to_string(),
    }
}

/// The options of the font select for `key`: *Default*, then the installed
/// families (the terminal's are monospace only), sorted and de-duplicated. A
/// `current` value the machine does not have stays in the list, labelled
/// `(not installed)`, right after *Default* — never silently replaced.
pub fn font_options(
    key: &str,
    current: &str,
    families: Option<&crate::fonts::FontFamilies>,
) -> Vec<SelectOption> {
    let mut options = vec![SelectOption::new(
        String::new(),
        font_value_label(key, "", families),
    )];
    let installed = families.map(|list| list.for_key(key)).unwrap_or(&[]);
    if !current.is_empty() && !installed.iter().any(|name| name == current) {
        options.push(SelectOption::new(
            current.to_string(),
            font_value_label(key, current, families),
        ));
    }
    options.extend(
        installed
            .iter()
            .map(|name| SelectOption::new(name.clone(), name.clone())),
    );
    options
}

/// The options of **any** select row: the schema's own `allowed` list for a
/// combo, the installed families for a font select.
///
/// ## Why one function
///
/// Because a select is **one** control in this window: the list it opens is
/// the same list, drawn by the same painter and answered by the same keys. A
/// row that asked for its options in its own way would be a second answer to
/// "what does this select offer".
pub fn select_options(
    row: &PageRow,
    families: Option<&crate::fonts::FontFamilies>,
) -> Vec<SelectOption> {
    match row.widget {
        PageWidget::FontSelect => font_options(row.key, row.value(), families),
        PageWidget::Combo => {
            let mut options: Vec<SelectOption> = row
                .choices
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .map(|choice| {
                    SelectOption::new(
                        (*choice).to_string(),
                        crate::setting_labels::value_label(row.key, choice),
                    )
                })
                .collect();
            // The row's **own** value stays in the list, even when the schema
            // does not name it: a value the file holds and the list does not
            // offer is a value the list cannot show, and a first click on the
            // list would drop it. An unknown value keeps its setting until
            // the person picks another one.
            let current = row.value();
            if !current.is_empty() && !options.iter().any(|option| option.value == current) {
                options.insert(
                    0,
                    SelectOption::new(
                        current.to_string(),
                        crate::setting_labels::value_label(row.key, current),
                    ),
                );
            }
            options
        }
        // A checkbox and a field have no list: they are not selects.
        _ => Vec::new(),
    }
}

/// The open select: which row, and the list it opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectPopup {
    /// The schema key of the row that opened it.
    pub key: &'static str,
    /// The list's own state — the highlighted option, the first one shown and
    /// the one under the pointer.
    pub list: crate::chrome::Dropdown,
}

/// How many options a select list shows at most before it scrolls.
pub const POPUP_MAX_ROWS: usize = crate::chrome::DROPDOWN_MAX_ROWS;

/// The **narrowest** the Settings page's side menu may be, in pixels.
///
/// The menu is **not** a third of the page: it is **180 pixels** at its
/// narrowest, and the widest entry fits whole.
pub const SIDE_MENU_MIN_W: f32 = crate::design::fixed::SETTINGS_SIDE_MENU_MIN_W;

/// The **widest** the Settings page's side menu may be, in pixels.
///
/// Above this the **entries** ellipsize — and only above it: a menu wider than
/// this takes the room the **controls** need away from them for no gain.
pub const SIDE_MENU_MAX_W: f32 = crate::design::fixed::SETTINGS_SIDE_MENU_MAX_W;

/// Below this **page width** the side menu collapses to **icons only**.
///
/// At 800 px the named menu took close to half the page and squeezed the
/// controls until their help wrapped to three lines. Under this width the
/// menu keeps each section's **icon** — the name is the tooltip's and the
/// heading's — and the controls keep the room the menu gave back. A wider
/// page keeps the named menu: the room is there to spend.
pub const SIDE_MENU_ICON_BELOW_W: f32 = crate::design::fixed::SETTINGS_SIDE_MENU_ICON_BELOW_W;

/// The **narrowest** the Settings page's **content** may be, in pixels.
///
/// The content is the page's **controls and their help lines** — the rows a
/// person reads and changes. The side menu takes what is left over this: a
/// menu that squeezed the settings out of the page would trade one cut for
/// another.
pub const SETTINGS_CONTENT_MIN_W: f32 = crate::design::fixed::SETTINGS_CONTENT_MIN_W;

/// The **chip** of a colour row, in pixels.
///
/// **Twenty pixels** square: the chip is a **sample** of the colour and not a
/// part of the field, and a chip as tall as the field's own padding reads as
/// a colour washed over the row.
pub const SETTINGS_SWATCH_SIZE: f32 = crate::design::fixed::SETTINGS_SWATCH_SIZE;

/// The **air** between the colour's chip and its field, in pixels.
///
/// **Eight pixels**: a chip glued to the field reads as part of it, and the
/// chip is the field's **sample** and not its decoration.
pub const SETTINGS_SWATCH_GAP: f32 = crate::design::fixed::SETTINGS_SWATCH_GAP;

/// The **air** under the section title, in pixels.
///
/// The content's **viewport** starts **eight pixels** below the title: the
/// rows scroll under the title, and a row that touched it read as part of it.
pub const SETTINGS_HEADING_AIR: f32 = crate::design::fixed::SETTINGS_HEADING_AIR;

/// The **air** between a row and the next one, in pixels.
///
/// The rows are a list and are packed like one: the window's other lists show
/// many rows at once, and so does this page.
pub const SETTINGS_ROW_AIR: f32 = crate::design::fixed::SETTINGS_ROW_AIR;
/// The air under a row whose help is open, before the next row.
pub const SETTINGS_HELP_AIR: f32 = crate::design::fixed::SETTINGS_HELP_AIR;

/// The open list's bands.
///
/// **The window's own dropdown layout** ([`crate::chrome::DropdownLayout`]): the
/// page's select opens the same list every other select in the window opens,
/// so the list's geometry is one function and not two that could disagree.
pub type PagePopupLayout = crate::chrome::DropdownLayout;

/// The **colour sheet**'s bands, measured by [`page_layout`] once and read by the
/// painter, the hit map and the press — the `HitMap`'s own reason, one page popup
/// further along: a sheet drawn at one place and clicked at another is a click that
/// opens nothing.
///
/// The vertical order is the design's: title, one muted description line, the hue
/// **band** (the whole circle across it), the saturation/value **square**, the hex
/// field with its help line under it, and the foot — OK · Cancel · Reset,
/// right-aligned, OK first and primary. The square is measured down to whatever the
/// band holds, so at the design's floor window (1169 × 635) the whole sheet stands
/// inside the page and nothing scrolls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageColourLayout {
    /// The sheet's plate.
    pub panel: Band,
    /// The title line — *goal + subject* .
    pub title: Band,
    /// The one muted description line.
    pub description: Band,
    /// The hue band: horizontal, hue 0 at the left, wrapping back at the right.
    pub hue: Band,
    /// The saturation/value square: saturation left→right, value top→bottom.
    pub square: Band,
    /// The hex field's well and text.
    pub hex: widgets::Field,
    /// The help line under the field — the invalid-value sentence, drawn only
    /// while the field is unreadable.
    pub help: Band,
    /// The foot's three buttons in [`COLOUR_FOOT`] order; a slot is `None` only
    /// when the sheet is too narrow for that button — the page foot's rule.
    pub foot: [Option<Band>; COLOUR_FOOT.len()],
}

impl PageColourLayout {
    /// Whether the point is inside the sheet's plate — the one question the
    /// pointer asks before it spends a click anywhere else (the open select's
    /// `contains`, the same modal-for-the-pointer rule).
    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.panel.contains((x, y))
    }
}

/// One group box of the property page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageGroup {
    /// The box's **id** — the curated table's own name for the box (`text`,
    /// `rendering`, …).
    ///
    /// It is the box's identity and not its legend: the legend is the
    /// catalogue's word and differs between the two languages, while the id
    /// is the same everywhere. The layout asks "is this the *Terminal* page's
    /// *Text* box?" and it asks it with the id — a question the legend cannot
    /// answer in two languages without a second table.
    pub id: String,
    /// The box's legend — the **display** word from the catalogue, for the
    /// curated box that holds every key in the box.
    pub legend: String,
    /// The box's rows, in the schema's order.
    pub rows: Vec<PageRow>,
}

/// What a row says about the last write.
///
/// The model carries the verdict; it does not reach one. [`emuterra_session::check_value`]
/// is the **one** judgement of a value, so the row's answer and the writer's
/// answer cannot disagree. [`RowMessage::text`] is where the answer becomes the
/// row's words: the clamp's sentence is the catalogue's, and the refusal's is
/// the CLI's own, not re-worded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowMessage {
    /// The schema clamped the value to a bound; the row shows `used` and names
    /// the number the person asked for.
    Clamped { asked: String, used: String },
    /// The schema refused the value; `reason` is the CLI's own sentence.
    Refused { reason: String },
}

impl RowMessage {
    /// What the row prints under the control, in the person's language.
    ///
    /// ## The clamp's sentence is the catalogue's, and names the end
    ///
    /// `96.0 is the maximum` / `4.0 is the minimum`: the value the
    /// row now holds and which bound it hit — in the **schema's** spelling of it. Which end is the **schema's** answer —
    /// the clamp puts the value on the bound it broke, so the bound `used` equals
    /// is the end — and [`clamped_to_maximum`] reads it from the schema rather
    /// than comparing the two numbers here.
    ///
    /// ## The refusal's sentence is the CLI's, taken whole
    ///
    /// The reason is [`emuterra_session::ConfigError`]'s `Display`, carried from
    /// the verdict and printed as it is. The catalogue holds no
    /// second wording of it: a second wording of one fact is a second answer to
    /// one question, and the row would then say something the shell does not.
    pub fn text(&self, key: &str) -> String {
        match self {
            Self::Clamped { used, .. } => {
                let used = used.as_str();
                if clamped_to_maximum(key, used) {
                    emuterra_session::tr!("settings-page.clamped-max", "used" => used)
                } else {
                    emuterra_session::tr!("settings-page.clamped-min", "used" => used)
                }
            }
            Self::Refused { reason } => reason.clone(),
        }
    }
}

impl RowMessage {
    /// What the page **draws** under the row.
    ///
    /// The same as [`Self::text`], except a refused **number**: the CLI's sentence
    /// (`must be float, got big`) does not say what the field takes, so the row
    /// says the allowed range — `A number, 4 to 96`. [`Self::text`] stays
    /// the CLI's own sentence, because the CLI and the page must not word one fact
    /// two ways in the data; the *drawing* is the page's.
    pub fn shown(&self, key: &str) -> String {
        // Only the **type** refusal (`must be float, got big`) is replaced: it names no
        // value the field takes. Every other refusal keeps the CLI's own sentence, whole.
        if let Self::Refused { reason } = self {
            if reason.contains("` must be ") && reason.contains(", got ") {
                if let Some(range) = number_range_sentence(key) {
                    return range;
                }
            }
        }
        self.text(key)
    }
}

/// The sentence that names what a numeric key takes, or `None` for any other kind.
pub(super) fn number_range_sentence(key: &str) -> Option<String> {
    let spec = spec_for(key)?;
    if !matches!(spec.kind, Kind::Int | Kind::Float) {
        return None;
    }
    let num = |v: f64| format!("{v}");
    Some(match (spec.min, spec.max) {
        (Some(min), Some(max)) => emuterra_session::tr!(
            "settings-page.number-range",
            "min" => &num(min),
            "max" => &num(max)
        ),
        (Some(min), None) => {
            emuterra_session::tr!("settings-page.number-min", "min" => &num(min))
        }
        (None, Some(max)) => {
            emuterra_session::tr!("settings-page.number-max", "max" => &num(max))
        }
        (None, None) => emuterra_session::tr!("settings-page.number-any"),
    })
}

/// Whether `used` is the schema's **maximum** for `key` — the end the clamp hit.
///
/// The schema's own bounds answer it, and not a comparison invented here: the
/// clamp puts the value on the bound it broke (`clamp_int`/`clamp_float` in the
/// session crate), so the bound `used` equals **is** the end. A value that equals
/// no maximum cannot be a clamped maximum — a range with no upper bound has only
/// one end — so the minimum's sentence is then the honest one.
pub(super) fn clamped_to_maximum(key: &str, used: &str) -> bool {
    let (Ok(used), Some(spec)) = (used.parse::<f64>(), spec_for(key)) else {
        return false;
    };
    spec.max.is_some_and(|max| max == used)
}
