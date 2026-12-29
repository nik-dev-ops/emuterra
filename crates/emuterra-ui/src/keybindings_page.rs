//! The **Keybindings page** — the table of rebindable actions, as a page in
//! the tab strip.
//!
//! ## What the page is
//!
//! The keybindings **panel** was a modal sheet. The **page** is a tab in the
//! strip: it is drawn in the band over the terminal, the terminal behind it
//! keeps running, and the keys the page does not want go on to the shell —
//! the same rule the other pages keep.
//!
//! ## What it shows
//!
//! * the page's **title** at the top-left;
//! * a **search field** — the field component with a search icon — over the
//!   actions;
//! * the **whole table** of actions, drawn in the page's height and scrolled
//!   when it does not fit — the panel showed **eight** of them in a window
//!   with a scrollbar, and a list a person has to scroll to read is a list
//!   that reads as shorter than it is;
//! * the **foot**: *Record* as the **primary** and *Reset* as the **danger**
//!   secondary.
//!
//! ## The table is **one** table
//!
//! The rows are [`emuterra_session::keybinds::KEYBINDINGS`] — **one** table,
//! in the crate that owns the settings — so the page and
//! `emt keybinds list` cannot disagree about what is rebindable.
//!
//! ## What it does
//!
//! * **Record** captures the **next press** — or the next **two**, for a
//!   chord — and writes it through `Settings::update`, the same locked,
//!   atomic write `emt config set` makes. The file the page writes is
//!   **byte for byte** the file the shell writes.
//! * **Reset** asks first (the destructive confirm) and then writes the
//!   schema's **default** back, through the same write.
//! * A sequence another action already holds **in an overlapping context** is
//!   **refused**, and the refusal **names the owner**. The rule is
//!   [`emuterra_session::keybinds::Context::overlaps`] — one function,
//!   already in `keybinds.rs`.
//!
//! ## The recording never reaches the shell
//!
//! The window routes the key to this page **before** `action_for` and before
//! the pane, so a press that is being recorded is not a press that quits the
//! window or reaches the shell behind it. `Esc` **cancels** the recording
//! and is never recorded, and so are the keys the page itself owns (`Enter`,
//! `Tab`) — a binding that ate `Esc` would leave a person with no way out
//! of the page they are editing.

use std::path::Path;
use std::time::{Duration, Instant};

use emuterra_session::keybinds::{
    conflicting_chord_prefix, conflicting_owner, format_sequence, Binding, Capture, Captured,
};
use emuterra_session::tr;
use emuterra_session::tr_counted;

use crate::field::Field;

/// The **counted** rows of the panel's summary — *one*, *few* and *many*.
///
/// The count is counted the **catalogue's** way (`plural.rule`), so one
/// action is "1 action" and not "1 actions".
pub const SUMMARY_KEYS: [&str; 3] = [
    "keybindings-dialog.summary-one",
    "keybindings-dialog.summary-few",
    "keybindings-dialog.summary-many",
];

/// The key of the *Record* button.
pub const RECORD_KEY: &str = "record";

/// The key of the *Reset* button.
pub const RESET_KEY: &str = "reset";

/// The key of the *Close* button.
pub const CLOSE_KEY: &str = "close";

/// What a press during a recording did.
///
/// The **pure** half of the recording: it says what the press meant and does
/// nothing. The window writes the sequence the panel produced.
///
/// The rules themselves — the timeout, the repeat, `Esc` — belong to the
/// shared `emuterra_session::keybinds::Capture`: the panel is one door onto
/// it and the Settings page is the other, so the two doors cannot disagree.
/// This enum is the panel's view of the machine's answer, with the **action**
/// the row names attached — the machine itself knows nothing about rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recorded {
    /// The key is the **panel's own** (`Enter`, `Tab`) or the window could
    /// name no step for it (a pure modifier's press — the `F(0)` sentinel),
    /// and is never recorded.
    Ignored,
    /// `Esc` — the recording is **cancelled** and nothing is written.
    Cancelled,
    /// The first step is in; a second press **within the timeout** makes a
    /// chord of the two. A **repeat** of the step in hand is dropped and
    /// reads as `Pending` again (F2: auto-repeat is not the chord's second
    /// step).
    Pending,
    /// The sequence is **complete** and is the value to write — for the action
    /// it names.
    Sequence {
        /// The action the sequence is for.
        action: &'static str,
        /// The sequence, the way the grammar writes it.
        sequence: String,
    },
}

/// The human name of an action, from the catalogue (`keybind-label-<id>`).
///
/// The id (`close_tab`) is what `keybinds.toml` uses and stays out of the
/// window. An id with no row in the catalogue shows as itself.
pub fn action_label(action: &str) -> String {
    let key = format!("keybind-label-{}", action.replace('_', "-"));
    let text = emuterra_session::i18n::translate(&key);
    if text == key {
        action.to_string()
    } else {
        text
    }
}

/// The detail of a row: the sequence, the context and where it came from.
///
/// The three facts a person needs to tell one row from another, in the order
/// the plan writes them.
pub fn detail(binding: &Binding) -> String {
    tr!(
        "keybindings-dialog.detail",
        "sequence" => &binding.sequence,
        "context" => binding.context.as_str(),
        "source" => binding.source.as_str()
    )
}

/// The shortcut the way the keyboard is labelled (`Ctrl+Shift+W`), with the
/// marker that says the person changed it from the default. A chord
/// of several steps keeps its steps, each spelled the same way.
pub fn shortcut_text(binding: &Binding) -> String {
    let shown = binding
        .sequence
        .split_whitespace()
        .map(crate::help::display_sequence)
        .collect::<Vec<_>>()
        .join(" ");
    if binding.sequence == binding.default {
        shown
    } else {
        tr!("keybindings-page.shortcut-changed", "shortcut" => &shown)
    }
}

/// The scope of an action in the words a person reads ("Terminal", not `pane`).
pub fn scope_label(context: emuterra_session::keybinds::Context) -> String {
    use emuterra_session::keybinds::Context;
    match context {
        Context::Global => tr!("keybindings-page.scope-global"),
        Context::Window => tr!("keybindings-page.scope-window"),
        Context::Pane => tr!("keybindings-page.scope-pane"),
        Context::Dialog => tr!("keybindings-page.scope-dialog"),
        Context::Files => tr!("keybindings-page.scope-files"),
    }
}

/// The column headers of the table: Action, Shortcut, Scope.
pub fn header() -> Vec<String> {
    vec![
        tr!("keybindings-page.col-action"),
        tr!("keybindings-page.col-shortcut"),
        tr!("keybindings-page.col-scope"),
    ]
}

/// The refusal a conflict is, in a sentence a person can read.
///
/// The **owner's** name is in it: a refusal that does not say who holds the
/// key is a refusal a person cannot act on.
pub fn conflict_sentence(sequence: &str, owner: &str) -> String {
    tr!(
        "keybindings-dialog.conflict",
        "sequence" => sequence,
        "owner" => owner
    )
}

/// The sentence the status strip carries after a write.
pub fn recorded_sentence(action: &str, sequence: &str) -> String {
    tr!(
        "keybindings-dialog.recorded",
        "action" => &action_label(action),
        "sequence" => sequence
    )
}

/// The sentence the status strip carries after a reset.
pub fn reset_sentence(action: &str, sequence: &str) -> String {
    tr!(
        "keybindings-dialog.reset-done",
        "action" => &action_label(action),
        "sequence" => sequence
    )
}

/// The sentence the status strip carries while a recording waits.
pub fn recording_sentence(action: &str) -> String {
    tr!("keybindings-dialog.recording", "action" => &action_label(action))
}

/// The sentence the status strip carries while a chord waits for its second
/// step.
pub fn pending_sentence(step: &str) -> String {
    tr!("keybindings-dialog.pending", "step" => step)
}

/// Writes `sequence` for `action` — or says why it was refused.
///
/// ## The order: the conflict first, the write second
///
/// A conflict is a question about **this person's** bindings, and it is
/// answered before anything is written: a refused recording writes
/// **nothing**.
///
/// ## The write is the session crate's, and there is no second one
///
/// [`Settings::update`] is the locked, atomic write `emt config set`
/// makes: the file the panel writes is byte for byte the file the shell
/// writes. The image is moved **after** the file, and only on success, so a
/// refused write cannot leave the panel showing a sequence the file does not
/// hold.
pub fn write(
    settings: &mut emuterra_session::Settings,
    path: Option<&Path>,
    bindings: &[Binding],
    action: &str,
    sequence: &str,
) -> Result<(), KeybindingsError> {
    if let Some(owner) = conflicting_owner(bindings, action, sequence)
        .or_else(|| conflicting_chord_prefix(bindings, action, sequence))
    {
        return Err(KeybindingsError::Conflict {
            sequence: sequence.to_string(),
            owner: owner.to_string(),
        });
    }
    let Some(row) = bindings.iter().find(|b| b.action == action) else {
        return Err(KeybindingsError::NoSuchAction {
            action: action.to_string(),
        });
    };
    let Some(path) = path else {
        return Err(KeybindingsError::NoSettingsFile);
    };
    emuterra_session::Settings::update(path, row.key, sequence).map_err(|e| {
        KeybindingsError::NotSaved {
            key: row.key.to_string(),
            why: e.to_string(),
        }
    })?;
    // Only reached when the file has the value. `set` cannot fail here — `update`
    // just ran the same validation against the same key and the same string — so a
    // failure is a defect rather than a refusal, and the honest response is to say
    // so rather than to `unwrap` it into a panic in a panel.
    settings
        .set(row.key, sequence)
        .map_err(|e| KeybindingsError::SavedNotShown {
            key: row.key.to_string(),
            why: e.to_string(),
        })
}

/// Writes the **schema's default** back for `action` — or says why it was
/// refused.
///
/// The same write as every other one: the default is a value like any other,
/// and a default written by a different road would be a different file.
pub fn reset(
    settings: &mut emuterra_session::Settings,
    path: Option<&Path>,
    bindings: &[Binding],
    action: &str,
) -> Result<String, KeybindingsError> {
    let Some(row) = bindings.iter().find(|b| b.action == action) else {
        return Err(KeybindingsError::NoSuchAction {
            action: action.to_string(),
        });
    };
    let sequence = row.default.to_string();
    write(settings, path, bindings, action, &sequence)?;
    Ok(sequence)
}

/// Why a keybinding was not written.
///
/// Each variant is **one** refusal of the page, and `Display` prints the page's
/// own sentence, from the same i18n key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeybindingsError {
    /// The sequence is already bound to another action.
    Conflict {
        /// The sequence that was refused.
        sequence: String,
        /// The action that holds it.
        owner: String,
    },
    /// There is no action with that name.
    NoSuchAction {
        /// The action that was asked for.
        action: String,
    },
    /// There is no settings file to write to.
    NoSettingsFile,
    /// The settings file was not written.
    NotSaved {
        /// The key that was written.
        key: String,
        /// The reason the writer gave.
        why: String,
    },
    /// The settings file has the value, but the panel does not show it.
    SavedNotShown {
        /// The key that was written.
        key: String,
        /// The reason the panel gave.
        why: String,
    },
}

impl std::fmt::Display for KeybindingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Conflict { sequence, owner } => f.write_str(&tr!(
                "keybindings-dialog.conflict",
                "sequence" => sequence.as_str(),
                "owner" => owner.as_str(),
            )),
            Self::NoSuchAction { action } => f.write_str(&tr!(
                "keybindings-dialog.no-such-action",
                "action" => action.as_str(),
            )),
            Self::NoSettingsFile => f.write_str(&tr!("keybindings-dialog.no-settings-file")),
            Self::NotSaved { key, why } => f.write_str(&tr!(
                "keybindings-dialog.not-saved",
                "key" => key.as_str(),
                "why" => why.as_str(),
            )),
            Self::SavedNotShown { key, why } => f.write_str(&tr!(
                "keybindings-dialog.saved-not-shown",
                "key" => key.as_str(),
                "why" => why.as_str(),
            )),
        }
    }
}

impl std::error::Error for KeybindingsError {}

impl From<KeybindingsError> for String {
    fn from(error: KeybindingsError) -> String {
        error.to_string()
    }
}

/// The key of the page's **list**.
///
/// The list's own key, and the answer a list activation carries: a page with
/// two lists says which one was activated.
pub const LIST_KEY: &str = "keybindings";

/// The title of the page.
pub const TITLE: &str = "keybindings-page.title";

/// The **timeout** of a chord's second step — the schema's own
/// `keyboard.chord_timeout_ms`, read by the window and handed over.
///
/// The page does not read the settings itself, and the timeout is a
/// **setting** — so the caller reads it and hands it over, the way every
/// other setting reaches the window.
pub const DEFAULT_TIMEOUT_MS: u64 = 1000;

/// Which part of the page the **keyboard** is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeybindingsRegion {
    /// The **search field** — the page's answer to "which action?".
    #[default]
    Search,
    /// The **list** — the actions themselves.
    Rows,
}

impl KeybindingsRegion {
    /// The regions in the page's **reading order**, and the one after `self`.
    pub fn next(self) -> KeybindingsRegion {
        match self {
            KeybindingsRegion::Search => KeybindingsRegion::Rows,
            KeybindingsRegion::Rows => KeybindingsRegion::Search,
        }
    }

    /// The region before `self` — the other way round the same order.
    pub fn previous(self) -> KeybindingsRegion {
        self.next()
    }
}

/// What a key did to the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeybindingsKey {
    /// The key is **not** the page's: it goes on to the shell behind it.
    Pass,
    /// The key was **taken** by the page and did nothing else.
    Take,
    /// A character for the **search field**.
    Text(char),
    /// The character **before** the caret goes.
    Backspace,
    /// The character **at** the caret goes.
    Delete,
    /// The caret moves one to the left.
    MoveLeft,
    /// The caret moves one to the right.
    MoveRight,
    /// The caret goes to the **start** of the value.
    Home,
    /// The caret goes to the **end** of the value.
    End,
    /// The selection moves **up**.
    Up,
    /// The selection moves **down**.
    Down,
    /// The page scrolls **up**.
    PageUp,
    /// The page scrolls **down**.
    PageDown,
    /// The focused thing is **activated** — `Enter`.
    Activate,
    /// The page gives the keyboard **back**.
    Leave,
    /// The keyboard moves to the **next** region.
    Next,
    /// The keyboard moves to the **previous** region.
    Previous,
}

/// What a key means to the page, given the region the keyboard is in.
///
/// The **focused region** takes the keys it needs, and **every other key
/// reaches the terminal behind it**: a page is not a keyboard trap, and the
/// terminal behind a page is still running, so a person reading the
/// bindings can type a command.
pub fn page_key(region: KeybindingsRegion, key: &emuterra_termcore::Key) -> KeybindingsKey {
    use emuterra_termcore::KeyCode;
    if key.ctrl || key.alt {
        return KeybindingsKey::Pass;
    }
    match region {
        KeybindingsRegion::Search => match key.code {
            KeyCode::Up => KeybindingsKey::Up,
            KeyCode::Down => KeybindingsKey::Down,
            KeyCode::PageUp => KeybindingsKey::PageUp,
            KeyCode::PageDown => KeybindingsKey::PageDown,
            KeyCode::Enter => KeybindingsKey::Activate,
            KeyCode::Escape => KeybindingsKey::Leave,
            KeyCode::Backspace => KeybindingsKey::Backspace,
            KeyCode::Delete => KeybindingsKey::Delete,
            KeyCode::Left => KeybindingsKey::MoveLeft,
            KeyCode::Right => KeybindingsKey::MoveRight,
            KeyCode::Home => KeybindingsKey::Home,
            KeyCode::End => KeybindingsKey::End,
            KeyCode::Tab => KeybindingsKey::Next,
            KeyCode::BackTab => KeybindingsKey::Previous,
            KeyCode::Char(c) => KeybindingsKey::Text(c),
            _ => KeybindingsKey::Take,
        },
        KeybindingsRegion::Rows => match key.code {
            KeyCode::Up => KeybindingsKey::Up,
            KeyCode::Down => KeybindingsKey::Down,
            KeyCode::PageUp => KeybindingsKey::PageUp,
            KeyCode::PageDown => KeybindingsKey::PageDown,
            KeyCode::Enter => KeybindingsKey::Activate,
            KeyCode::Escape => KeybindingsKey::Leave,
            KeyCode::Tab => KeybindingsKey::Next,
            KeyCode::BackTab => KeybindingsKey::Previous,
            _ => KeybindingsKey::Pass,
        },
    }
}

/// The **Keybindings page**'s own state: the table, the search, the
/// selection, the scroll and the recording.
///
/// The table is held **here** and not in a panel's rows: the rows a panel
/// drew were a **second** copy of the table, and a copy drifts.
#[derive(Debug, Clone)]
pub struct KeybindingsPage {
    /// The table, with **this person's** sequences in it.
    bindings: Vec<Binding>,
    /// The **search field** — a field with a caret, like every other field
    /// in the window.
    search: Field,
    /// The rows that pass the search, as indices into `bindings`.
    visible: Vec<usize>,
    /// The **chosen** row — an index into `visible`.
    selected: Option<usize>,
    /// The first visible row.
    scroll: usize,
    /// The region the keyboard is in.
    region: KeybindingsRegion,
    /// The recording in progress: the row of the table, and the **shared**
    /// machine (the page's own `Recorder` was replaced by it in the
    /// settings-input plan's **T3**, so the page and the Settings page answer
    /// a press with the same rules).
    capture: Option<(usize, Capture)>,
    /// How long the first step of a chord waits for the second.
    timeout: Duration,
}

impl KeybindingsPage {
    /// The page for these bindings.
    pub fn new(bindings: Vec<Binding>, timeout: Duration) -> Self {
        let mut page = Self {
            bindings,
            search: Field::default(),
            visible: Vec::new(),
            selected: None,
            scroll: 0,
            region: KeybindingsRegion::Search,
            capture: None,
            timeout,
        };
        page.refilter();
        // The **first** row is chosen, the way the panel's list chose its
        // first item: the choice is **one row**, and a list that names no row
        // has no row to name.
        page.selected = Some(0);
        page
    }

    /// The page for the settings in hand.
    ///
    /// The bindings come from the **shared** table
    /// ([`emuterra_session::keybinds::bindings`]), so the page and
    /// `emt keybinds list` cannot disagree about what is rebindable.
    pub fn from_settings(
        settings: &emuterra_session::Settings,
        path: Option<&Path>,
        timeout: Duration,
    ) -> Self {
        Self::new(
            emuterra_session::keybinds::bindings(settings, path),
            timeout,
        )
    }

    /// The rows the page lists — every action of the table, in the table's
    /// order.
    pub fn rows(&self) -> &[Binding] {
        self.bindings()
    }

    /// The table the page lists.
    pub fn bindings(&self) -> &[Binding] {
        &self.bindings
    }

    /// The **search field** — for the window's own key handling and for a
    /// test that has to aim a click at a character.
    pub fn search_field(&self) -> &Field {
        &self.search
    }

    /// The mutable half of [`Self::search_field`].
    pub fn search_field_mut(&mut self) -> &mut Field {
        &mut self.search
    }

    /// What the person has typed into the search.
    pub fn search(&self) -> &str {
        self.search.value()
    }

    /// Sets the search and re-computes what is visible.
    pub fn set_search(&mut self, search: &str) {
        if search == self.search.value() {
            return;
        }
        self.search.set_text(search);
        self.refilter();
    }

    /// Re-computes the visible rows from the **search field's** value.
    ///
    /// The keyboard edits the field (so the caret moves with it) and then
    /// asks for this: the table follows the field, and the field is the one
    /// the caret is in.
    pub fn refilter_now(&mut self) {
        self.refilter();
    }

    /// Re-computes the visible rows.
    fn refilter(&mut self) {
        let needle = self.search.value().trim().to_lowercase();
        self.visible = self
            .bindings
            .iter()
            .enumerate()
            .filter(|(_, b)| {
                needle.is_empty()
                    || action_label(b.action).to_lowercase().contains(&needle)
                    || b.sequence.to_lowercase().contains(&needle)
            })
            .map(|(i, _)| i)
            .collect();
        if let Some(selected) = self.selected {
            if selected >= self.visible.len() {
                self.selected = None;
            }
        }
    }

    /// The rows that pass the search.
    pub fn visible(&self) -> Vec<&Binding> {
        self.visible
            .iter()
            .filter_map(|i| self.bindings.get(*i))
            .collect()
    }

    /// The visible rows' numbers — the places the table draws them in.
    pub fn visible_indices(&self) -> Vec<usize> {
        self.visible.clone()
    }

    /// The binding at `visible` — the **visible** row's number.
    ///
    /// The number is the **visible** one and not the binding's own: the table
    /// draws the visible rows in their order, and the number that reaches the
    /// painter is the place in that list.
    pub fn binding_at(&self, visible: usize) -> Option<&Binding> {
        let index = *self.visible.get(visible)?;
        self.bindings.get(index)
    }

    /// The index of the **chosen** row, among the visible rows.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// The **chosen** binding.
    pub fn selected_binding(&self) -> Option<&Binding> {
        let visible = self.selected?;
        let index = *self.visible.get(visible)?;
        self.bindings.get(index)
    }

    /// Chooses the row at `index`, and says whether the choice moved.
    pub fn select(&mut self, index: usize) -> bool {
        if self.selected == Some(index) {
            return false;
        }
        self.selected = Some(index);
        true
    }

    /// Moves the choice by `step` rows, and says whether it moved.
    pub fn move_selection(&mut self, step: isize) -> bool {
        if self.visible.is_empty() {
            return false;
        }
        let last = self.visible.len() - 1;
        let next = match self.selected {
            None => 0,
            Some(current) if step < 0 => current.saturating_sub(step.unsigned_abs()),
            Some(current) => (current + step as usize).min(last),
        };
        let changed = self.selected != Some(next);
        self.selected = Some(next);
        changed
    }

    /// The first visible row — the page's scroll.
    pub fn scroll(&self) -> usize {
        self.scroll
    }

    /// Moves the page's **scroll** by `delta` rows, and says whether it
    /// moved.
    pub fn scroll_by(&mut self, delta: isize) -> bool {
        let last = self.visible.len().saturating_sub(1);
        let next = if delta >= 0 {
            self.scroll.saturating_add(delta as usize).min(last)
        } else {
            self.scroll.saturating_sub(delta.unsigned_abs()).min(last)
        };
        if next == self.scroll {
            return false;
        }
        self.scroll = next;
        true
    }

    /// Brings the **chosen** row on screen, and says whether the scroll
    /// moved.
    pub fn reveal(&mut self, visible: usize) -> bool {
        if visible == 0 {
            return false;
        }
        let Some(index) = self.selected else {
            return false;
        };
        let last = self.visible.len().saturating_sub(visible);
        let next = if index < self.scroll {
            index
        } else if index >= self.scroll + visible {
            index + 1 - visible
        } else {
            self.scroll
        };
        let next = next.min(last);
        if next == self.scroll {
            return false;
        }
        self.scroll = next;
        true
    }

    /// The region the keyboard is in.
    pub fn region(&self) -> KeybindingsRegion {
        self.region
    }

    /// Moves the keyboard to `region`.
    pub fn set_region(&mut self, region: KeybindingsRegion) {
        self.region = region;
    }

    /// Whether a recording is in progress.
    pub fn is_recording(&self) -> bool {
        self.capture.is_some()
    }

    /// The row of the table being recorded, if a recording is in progress.
    pub fn recording_row(&self) -> Option<usize> {
        self.capture.as_ref().map(|(index, _)| *index)
    }

    /// The pending first step, spelled with its modifiers — what the status
    /// strip shows while the chord waits for its second.
    pub fn pending_step(&self) -> Option<String> {
        self.capture
            .as_ref()
            .and_then(|(_, capture)| capture.pending_step())
            .map(|step| step.name())
    }

    /// **Starts** a recording of the row at `index`, and says whether it did.
    ///
    /// `false` when the row is not there — a recording of nothing would
    /// capture the next press and throw it away.
    pub fn start_recording(&mut self, index: usize) -> bool {
        if index >= self.bindings.len() {
            return false;
        }
        self.capture = Some((index, Capture::armed(self.timeout)));
        true
    }

    /// **Ends** the recording without writing anything.
    pub fn cancel_recording(&mut self) {
        self.capture = None;
    }

    /// A press, while a recording is in progress.
    ///
    /// The machine owns the rules (`emuterra_session::keybinds::Capture` —
    /// the settings-input plan's **T3**): `Esc` **cancels** and is never
    /// recorded, the keys the surface owns (`Enter`, `Tab`, `BackTab`) are
    /// ignored, a **repeat** of the step in hand is dropped, and a different
    /// second step inside the timeout completes the chord. A press the window
    /// can name no step for — a pure modifier, the `F(0)` sentinel — changes
    /// nothing (the capture analysis' F3 and AC-11).
    pub fn press_key(&mut self, key: emuterra_termcore::Key, now: Instant) -> Recorded {
        let Some(step) = crate::app::capture_step(&key) else {
            return Recorded::Ignored;
        };
        let Some((row, capture)) = self.capture.as_mut() else {
            return Recorded::Ignored;
        };
        let outcome = capture.press(step, now);
        // The row's number is copied **before** the machine's answer moves on,
        // so the table below is read without holding the capture's borrow.
        let row = *row;
        match outcome {
            Captured::Ignored => Recorded::Ignored,
            Captured::Cancelled => {
                self.capture = None;
                Recorded::Cancelled
            }
            Captured::Pending => Recorded::Pending,
            Captured::Done(sequence) => {
                // The chord is the two steps — **one** — spelled by the grammar
                // itself, not by a hand-built string beside it.
                self.capture = None;
                let action = self.bindings.get(row).map(|b| b.action).unwrap_or_default();
                Recorded::Sequence {
                    action,
                    sequence: format_sequence(&sequence),
                }
            }
        }
    }

    /// The moment the pending first step **expires**, and the sequence it
    /// becomes.
    ///
    /// The timeout drops the prefix: a first step nobody completed is the
    /// whole sequence, and the page writes it.
    pub fn expire(&mut self, now: Instant) -> Option<(&'static str, String)> {
        let (index, capture) = self.capture.as_mut()?;
        let sequence = capture.expire(now)?;
        let action = self
            .bindings
            .get(*index)
            .map(|b| b.action)
            .unwrap_or_default();
        self.capture = None;
        Some((action, format_sequence(&sequence)))
    }

    /// The page **rebuilt** from the settings.
    ///
    /// The page is rebuilt after every write, because the list shows the
    /// sequence **in force** — a page that still shows the old sequence after
    /// a write is a page that looks like the write failed.
    pub fn rebuild(
        &mut self,
        settings: &emuterra_session::Settings,
        path: Option<&Path>,
        timeout: Duration,
    ) {
        self.bindings = emuterra_session::keybinds::bindings(settings, path);
        self.timeout = timeout;
        self.refilter();
    }

    /// The **empty** state of a table with no actions — the sentence and the
    /// action that fills it.
    ///
    /// The page reads the **table**: the list's own sentence, and not a second
    /// one beside it.
    pub fn empty_state(&self) -> crate::chrome::EmptyState {
        crate::empty_states::empty_state(crate::empty_states::ListId::Keybindings)
    }

    /// The summary line: how many actions the page lists.
    ///
    /// The count is the **catalogue's** rule (`plural.rule`), so one action
    /// is "1 action" and not "1 actions".
    pub fn summary(&self) -> String {
        let count = self.visible.len();
        let text = count.to_string();
        tr_counted!(SUMMARY_KEYS, count, "count" => &text)
    }
}

/// The page's **foot** buttons — *Record* and *Reset*.
///
/// The **Windows footer rule**: the page's own answers stand at the foot's
/// right edge, and the **primary** is the action the page exists for.
pub fn foot_buttons() -> Vec<crate::modal::ModalButton> {
    use crate::modal::ModalButton;
    vec![
        // **Record** is the action the page exists for.
        ModalButton::new(RECORD_KEY, tr!("keybindings-dialog.record")).primary(),
        // **Reset** puts one default back and asks first (the reset
        // confirmation), so it is an ordinary secondary button: red words
        // beside the primary are reserved for what cannot be undone.
        ModalButton::new(RESET_KEY, tr!("keybindings-dialog.reset")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use emuterra_termcore::KeyCode;

    fn key(code: KeyCode, ctrl: bool, shift: bool) -> emuterra_termcore::Key {
        emuterra_termcore::Key {
            code,
            ctrl,
            shift,
            alt: false,
        }
    }

    fn a_binding(action: &'static str, sequence: &str) -> Binding {
        Binding {
            action,
            key: action,
            sequence: sequence.to_string(),
            default: "ctrl+q",
            context: emuterra_session::keybinds::Context::Global,
            plan_row: None,
            source: emuterra_session::keybinds::Source::Default,
        }
    }

    #[test]
    fn the_search_narrows_the_table() {
        let mut page = KeybindingsPage::new(
            vec![
                a_binding("close_tab", "ctrl+w"),
                a_binding("quit", "ctrl+q"),
            ],
            Duration::from_millis(1000),
        );
        assert_eq!(page.visible().len(), 2);
        page.set_search("quit");
        assert_eq!(page.visible().len(), 1, "the search narrows the list");
        assert_eq!(page.visible()[0].action, "quit");
        page.set_search("");
        assert_eq!(
            page.visible().len(),
            2,
            "and an empty search shows them all"
        );
    }

    #[test]
    fn a_chord_is_recorded_within_the_timeout() {
        let mut page = KeybindingsPage::new(
            vec![a_binding("close_tab", "ctrl+w")],
            Duration::from_millis(1000),
        );
        page.select(0);
        assert!(page.start_recording(0));
        let now = Instant::now();
        assert_eq!(
            page.press_key(key(KeyCode::Char('k'), true, false), now),
            Recorded::Pending
        );
        assert_eq!(page.pending_step(), Some("ctrl+k".to_string()));
        match page.press_key(key(KeyCode::Char('t'), false, false), now) {
            Recorded::Sequence { action, sequence } => {
                assert_eq!(action, "close_tab");
                assert_eq!(sequence, "ctrl+k t");
            }
            other => panic!("the chord is a sequence: {other:?}"),
        }
        assert!(!page.is_recording(), "and the recording is over");
    }

    #[test]
    fn esc_cancels_the_recording_and_is_never_recorded() {
        let mut page = KeybindingsPage::new(
            vec![a_binding("close_tab", "ctrl+w")],
            Duration::from_millis(1000),
        );
        page.start_recording(0);
        assert_eq!(
            page.press_key(key(KeyCode::Escape, false, false), Instant::now()),
            Recorded::Cancelled
        );
        assert!(!page.is_recording());
    }

    #[test]
    fn a_repeat_is_not_the_chords_second_step() {
        let mut page = KeybindingsPage::new(
            vec![a_binding("close_tab", "ctrl+w")],
            Duration::from_millis(1000),
        );
        page.start_recording(0);
        let now = Instant::now();
        assert_eq!(
            page.press_key(key(KeyCode::Char('k'), true, false), now),
            Recorded::Pending
        );
        assert_eq!(
            page.press_key(key(KeyCode::Char('k'), true, false), now),
            Recorded::Pending,
            "a repeat is not the chord's second step"
        );
    }

    #[test]
    fn the_summary_counts_the_visible_rows() {
        let page = KeybindingsPage::new(
            vec![
                a_binding("close_tab", "ctrl+w"),
                a_binding("quit", "ctrl+q"),
            ],
            Duration::from_millis(1000),
        );
        let summary = page.summary();
        assert!(
            summary.contains('2'),
            "the summary counts the rows: {summary}"
        );
    }

    #[test]
    fn a_conflict_is_refused_and_names_the_owner() {
        let bindings = vec![
            a_binding("close_tab", "ctrl+w"),
            a_binding("quit", "ctrl+q"),
        ];
        let mut settings = emuterra_session::Settings::default();
        let err = write(&mut settings, None, &bindings, "quit", "ctrl+w")
            .expect_err("the sequence is taken")
            .to_string();
        assert!(
            err.contains("ctrl+w"),
            "the refusal names the sequence: {err}"
        );
        assert!(err.contains("close_tab"), "and the owner: {err}");
    }
}
