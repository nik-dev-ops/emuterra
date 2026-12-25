//! The **macro step editor**: a macro's steps as an editable list.
//!
//! ## What the editor is
//!
//! A macro is a name and a list of steps (`emuterra_session::macros::Step`).
//! The *Rename…* panel changes the name; this editor changes the **steps**:
//! the text a step sends, the delay of a pause, the text and timeout of a
//! `wait-for`, the order of the steps, and which steps there are.
//!
//! ## One model, no second format
//!
//! The editor holds the steps in memory and *Save* hands them to the store
//! (`MacroStore::save`) — the function `emt macro import` and the
//! recorder use — so the file the editor writes is the file the command line
//! reads. *Cancel* drops the editor's copy; the store is untouched.
//!
//! ## What a person can type
//!
//! The text of a `keys` step is shown in the macro file's own escaped form
//! (`\r`, `\x1b[A`, `\\`): a key chord is bytes, and the escaped form is the
//! one way to write every byte. A step the editor cannot change (a mouse
//! gesture, a folder's inner steps) is shown, can be moved and deleted, and is
//! saved exactly as it was.
//!
//! ## The steps the **recorder** does not write
//!
//! A recording writes the bytes, the gestures and the pauses — and the
//! playback knows three more steps: a **wait for a text**, a **call** of
//! another macro and a **folder** of steps. The editor writes them, so a
//! person can author a macro the recorder cannot record: a step that waits
//! for a prompt, a step that runs another macro, a step that groups the
//! others.
//!
//! ## The two fields follow the selection
//!
//! `Text` and `Delay` always belong to the **selected** step: moving the
//! selection writes the fields into the step that was selected and loads the
//! new one's — see [`StepEditor::select`].

use crate::modal::{ListItem, Modal, ModalButton, ModalRow, SelectOption};
use emuterra_session::macros::{escape_bytes, unescape_bytes, Step};
use emuterra_session::tr;
use emuterra_session::tr_counted;

/// The list of steps.
pub const LIST_KEY: &str = "steps";
/// The field of the text (or the key bytes, or the name) of the selected step.
pub const TEXT_KEY: &str = "step-text";
/// The field of the delay (or the timeout) of the selected step.
pub const MS_KEY: &str = "step-ms";
/// *Move up*.
pub const UP: &str = "step-up";
/// *Move down*.
pub const DOWN: &str = "step-down";
/// *Delete step*.
pub const DELETE: &str = "step-delete";
/// *Add text step*.
pub const ADD_TEXT: &str = "step-add-text";
/// *Add key step*.
pub const ADD_KEY: &str = "step-add-key";
/// *Add paste step*.
pub const ADD_PASTE: &str = "step-add-paste";
/// *Record key*.
pub const RECORD_KEY: &str = "step-record-key";
/// Key picker.
pub const KEY_PICKER: &str = "step-key-picker";
/// *Add wait step*.
pub const ADD_WAIT: &str = "step-add-wait";
/// *Add wait-for step* — wait until a text is on the screen.
pub const ADD_WAIT_FOR: &str = "step-add-wait-for";
/// *Add call step* — run another macro.
pub const ADD_CALL: &str = "step-add-call";
/// *Add folder step* — a named group of steps.
pub const ADD_FOLDER: &str = "step-add-folder";
/// The *Add step…* menu — one select row of the seven kinds.
pub const ADD_STEP: &str = "step-add";
/// The neutral first entry of the *Add step…* menu: no kind is chosen until
/// the person chooses one.
pub const ADD_STEP_CHOOSE: &str = "step-add-choose";
/// The kinds the *Add step…* menu offers, in its order.
pub const ADD_STEP_KINDS: [&str; 7] = [
    ADD_TEXT,
    ADD_KEY,
    ADD_PASTE,
    ADD_WAIT,
    ADD_WAIT_FOR,
    ADD_CALL,
    ADD_FOLDER,
];
/// *Save*.
pub const SAVE: &str = "save";
/// *Cancel*.
pub const CANCEL: &str = "cancel";

/// The **counted** rows of a folder step's own sentence — *one*, *few* and
/// *many*.
///
/// The count is counted the **catalogue's** way (`plural.rule`), so one step
/// is "(1 step)" and not "(1 steps)".
pub const FOLDER_KEYS: [&str; 3] = [
    "macro-steps.folder-one",
    "macro-steps.folder-few",
    "macro-steps.folder-many",
];

/// What is wrong with a field's value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldError {
    /// The text is not a valid escaped byte string.
    Text(String),
    /// The delay is not a whole number of milliseconds.
    Ms(String),
}

/// The editor's copy of a macro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepEditor {
    /// The macro's name (the file's stem).
    pub name: String,
    /// The steps, in order.
    pub steps: Vec<Step>,
    /// The selected step.
    pub selected: usize,
    /// The editor is waiting for one key chord to add.
    pub recording_key: bool,
    /// The Add key action opened the dropdown and awaits confirmation.
    pub key_picker_armed: bool,
    /// The **pane** the macro was recorded in — the pane's identity as a
    /// number.
    ///
    /// The editor keeps it, because *Save* writes the macro **whole**: an
    /// editor that dropped the pane would make the macro play into the
    /// active pane instead of the one it was recorded in.
    pub pane: Option<u64>,
}

impl StepEditor {
    /// An editor over a macro's steps, with the first step selected.
    pub fn new(name: impl Into<String>, steps: Vec<Step>) -> Self {
        StepEditor {
            name: name.into(),
            steps,
            selected: 0,
            recording_key: false,
            key_picker_armed: false,
            pane: None,
        }
    }

    /// The same editor, for a macro that was recorded in that pane.
    pub fn in_pane(mut self, pane: u64) -> Self {
        self.pane = Some(pane);
        self
    }

    /// The sentence a step is listed as.
    pub fn label(step: &Step) -> String {
        match step {
            Step::Keys(bytes) => {
                if bytes.starts_with(b"\x1b[200~") && bytes.ends_with(b"\x1b[201~") {
                    tr!("macro-steps.paste", "text" => &chips(&escape_bytes(&bytes[6..bytes.len() - 6])))
                } else if is_key_bytes(bytes) {
                    tr!("macro-steps.key", "key" => &chips(&escape_bytes(bytes)))
                } else {
                    tr!("macro-steps.text", "text" => &chips(&escape_bytes(bytes)))
                }
            }
            Step::Sleep(ms) => tr!("macro-steps.wait", "ms" => &ms.to_string()),
            Step::WaitFor { text, timeout_ms } => {
                let timeout = match timeout_ms {
                    Some(ms) => tr!("macro-steps.wait-ms", "ms" => &ms.to_string()),
                    None => tr!("macro-steps.wait-default"),
                };
                tr!("macro-steps.wait-for", "text" => text, "timeout" => &timeout)
            }
            Step::Mouse(gesture) => tr!(
                "macro-steps.mouse",
                "kind" => gesture.kind.as_str(),
                "row" => &gesture.row.to_string(),
                "col" => &gesture.col.to_string(),
            ),
            Step::Call(name) => tr!("macro-steps.call", "name" => name),
            Step::Folder { name, steps } => {
                let count = steps.len();
                let text = count.to_string();
                tr_counted!(FOLDER_KEYS, count, "name" => name, "count" => &text)
            }
            Step::Paused(why) => tr!("macro-steps.paused", "why" => why),
        }
    }

    /// What the two fields show for a step: the text and the delay.
    pub fn fields_of(step: &Step) -> (String, String) {
        match step {
            Step::Keys(bytes) => (escape_bytes(bytes), String::new()),
            Step::Sleep(ms) => (String::new(), ms.to_string()),
            Step::WaitFor { text, timeout_ms } => (
                text.clone(),
                timeout_ms.map(|ms| ms.to_string()).unwrap_or_default(),
            ),
            Step::Call(name) => (name.clone(), String::new()),
            Step::Folder { name, .. } => (name.clone(), String::new()),
            Step::Paused(why) => (why.clone(), String::new()),
            Step::Mouse(_) => (String::new(), String::new()),
        }
    }

    /// Writes the two fields into the selected step.
    ///
    /// A value that is refused changes **nothing**: the step keeps what it had,
    /// so a half-typed escape never reaches the saved macro.
    pub fn apply_fields(&mut self, text: &str, ms: &str) -> Result<(), FieldError> {
        let Some(step) = self.steps.get_mut(self.selected) else {
            return Ok(());
        };
        let ms = ms.trim();
        let parse_ms = |value: &str| {
            value
                .parse::<u64>()
                .map_err(|_| FieldError::Ms(value.to_string()))
        };
        match step {
            Step::Keys(bytes) => *bytes = unescape_bytes(text).map_err(FieldError::Text)?,
            Step::Sleep(value) => *value = parse_ms(ms)?,
            Step::WaitFor {
                text: wait_text,
                timeout_ms,
            } => {
                let parsed = if ms.is_empty() {
                    None
                } else {
                    Some(parse_ms(ms)?)
                };
                *wait_text = text.to_string();
                *timeout_ms = parsed;
            }
            Step::Call(name) | Step::Paused(name) => *name = text.to_string(),
            Step::Folder { name, .. } => *name = text.to_string(),
            Step::Mouse(_) => {}
        }
        Ok(())
    }

    /// Makes `index` the selected step (clamped to the list).
    pub fn select(&mut self, index: usize) {
        self.selected = index.min(self.steps.len().saturating_sub(1));
    }

    /// Moves the selected step one place **up**. `false` at the top.
    pub fn move_up(&mut self) -> bool {
        if self.selected == 0 || self.selected >= self.steps.len() {
            return false;
        }
        self.steps.swap(self.selected, self.selected - 1);
        self.selected -= 1;
        true
    }

    /// Moves the selected step one place **down**. `false` at the bottom.
    pub fn move_down(&mut self) -> bool {
        if self.selected + 1 >= self.steps.len() {
            return false;
        }
        self.steps.swap(self.selected, self.selected + 1);
        self.selected += 1;
        true
    }

    /// Removes the selected step. `false` when there is none.
    ///
    /// A **folder** is not thrown away with its steps: the group's own steps take
    /// the group's place, in order, and the selection lands on the first of them.
    /// *Delete step* is therefore also the way **out** of a group — which matters
    /// because the editor lists a folder as one row and its steps are not rows of
    /// their own: a delete that dropped them would be a delete of work the person
    /// never chose to lose.
    pub fn delete(&mut self) -> bool {
        if self.selected >= self.steps.len() {
            return false;
        }
        let grouped = matches!(
            self.steps.get(self.selected),
            Some(Step::Folder { steps, .. }) if !steps.is_empty()
        );
        if grouped {
            let removed = self.steps.remove(self.selected);
            let Step::Folder { steps, .. } = removed else {
                return false;
            };
            self.steps.splice(self.selected..self.selected, steps);
            self.select(self.selected);
            return true;
        }
        self.steps.remove(self.selected);
        self.select(self.selected);
        true
    }

    /// Inserts `step` after the selected one and selects it — or **into** it, when
    /// the selected step is a folder.
    ///
    /// The group the person has selected is the group they are working in: *Add
    /// folder* used to make an **empty** folder that no button could put a step
    /// into, so the only thing a group could ever be was empty — and the row's own
    /// count, which the panel draws, said nothing. Now the add-buttons add inside
    /// the selected folder, and the folder keeps the selection so a second press
    /// adds a second step beside the first.
    fn insert_after_selected(&mut self, step: Step) {
        if let Some(Step::Folder { steps, .. }) = self.steps.get_mut(self.selected) {
            steps.push(step);
            return;
        }
        let at = if self.steps.is_empty() {
            0
        } else {
            (self.selected + 1).min(self.steps.len())
        };
        self.steps.insert(at, step);
        self.selected = at;
    }

    /// Adds an empty **text** step after the selected one.
    pub fn add_text(&mut self) {
        self.insert_after_selected(Step::Keys(Vec::new()));
    }

    /// Adds a key step after the selection.
    pub fn add_key(&mut self, bytes: Vec<u8>) {
        self.insert_after_selected(Step::Keys(bytes));
    }

    /// Starts capturing the next key chord.
    pub fn record_next_key(&mut self) {
        self.recording_key = true;
    }

    /// Completes the pending key capture.
    pub fn captured_key(&mut self, bytes: Vec<u8>) -> bool {
        if !self.recording_key {
            return false;
        }
        self.recording_key = false;
        self.add_key(bytes);
        true
    }

    /// Adds a **wait** step (one second) after the selected one.
    pub fn add_wait(&mut self) {
        self.insert_after_selected(Step::Sleep(1000));
    }

    /// Adds a **wait for a text** step after the selected one.
    ///
    /// The text is empty and the timeout is the playback's own default: the
    /// two fields of the editor carry the rest, and a step with no text waits
    /// for nothing — which the playback's timeout ends.
    pub fn add_wait_for(&mut self) {
        self.insert_after_selected(Step::WaitFor {
            text: String::new(),
            timeout_ms: None,
        });
    }

    /// Adds a **call** step after the selected one.
    ///
    /// The name is empty: the field carries the name of the macro to run, and
    /// a call that names no macro is refused when the macro is **loaded** —
    /// before the first byte is sent.
    pub fn add_call(&mut self) {
        self.insert_after_selected(Step::Call(String::new()));
    }

    /// Adds a **folder** step — and takes the selected step with it.
    ///
    /// The folder is the selected step's **new group**: the step moves inside, the
    /// folder stands where the step stood, and the selection stays on the folder so
    /// the name field is ready. *Add folder* used to make an **empty** folder — a
    /// group nothing could fill, because the editor lists one row per group and the
    /// add-buttons had no notion of putting a step inside one. With the group's own
    /// steps now reachable by *Delete step* (which ungroups) and fillable by the
    /// add-buttons (which add into the selected group), the button makes something
    /// a person can use.
    ///
    /// With no step to take — an empty list, or a folder already selected, which
    /// is the group they are working in — it makes an empty group beside it, the
    /// way it did before.
    pub fn add_folder(&mut self) {
        let take = match self.steps.get(self.selected) {
            Some(Step::Folder { .. }) => None,
            Some(_) => Some(self.selected),
            None => None,
        };
        let Some(index) = take else {
            // The empty group stands **beside** the selected one, not inside it:
            // the add-buttons put a *step* into the selected group, and a group
            // made while a group is selected is a new group, not a nested one —
            // the editor lists one row per top-level step, and a group nobody can
            // select is a group nobody can empty.
            let at = if self.steps.is_empty() {
                0
            } else {
                (self.selected + 1).min(self.steps.len())
            };
            self.steps.insert(
                at,
                Step::Folder {
                    name: String::new(),
                    steps: Vec::new(),
                },
            );
            self.selected = at;
            return;
        };
        let step = self.steps.remove(index);
        self.steps.insert(
            index,
            Step::Folder {
                name: String::new(),
                steps: vec![step],
            },
        );
        self.selected = index;
    }

    fn list_row(&self) -> ModalRow {
        let items = self
            .steps
            .iter()
            .map(|step| ListItem::new(Self::label(step), Self::kind_word(step)))
            .collect();
        // The list is at least eight rows tall, even for a short macro: the
        // editor's body then fills the window and the focus ring encloses the
        // last row whole.
        let mut row =
            ModalRow::list_with_empty_and_rows(LIST_KEY, items, 8, tr!("macro-steps.empty"));
        if let ModalRow::List {
            selected,
            scroll,
            visible,
            ..
        } = &mut row
        {
            *selected = self.selected.min(self.steps.len().saturating_sub(1));
            if !self.steps.is_empty() {
                *visible = (*visible).max(8);
            }
            *scroll = (*selected + 1).saturating_sub(*visible);
        }
        row
    }

    /// The word in the list's kind column: a person reads *Text*,
    /// *Wait*, *Wait for*, *Call macro* — never the file format's identifiers.
    pub fn kind_word(step: &Step) -> String {
        match step {
            Step::Keys(bytes) => {
                if bytes.starts_with(b"\x1b[200~") && bytes.ends_with(b"\x1b[201~") {
                    tr!("macro-steps.kind-paste")
                } else if is_key_bytes(bytes) {
                    tr!("macro-steps.kind-key")
                } else {
                    tr!("macro-steps.kind-text")
                }
            }
            Step::Sleep(_) => tr!("macro-steps.kind-wait"),
            Step::WaitFor { .. } => tr!("macro-steps.kind-wait-for"),
            Step::Mouse(_) => tr!("macro-steps.kind-mouse"),
            Step::Call(_) => tr!("macro-steps.kind-call"),
            Step::Folder { .. } => tr!("macro-steps.kind-folder"),
            Step::Paused(_) => tr!("macro-steps.kind-paused"),
        }
    }

    fn add_step_row() -> ModalRow {
        ModalRow::Select {
            key: ADD_STEP.to_string(),
            label: tr!("macro-steps.add-step"),
            options: std::iter::once(SelectOption::new(
                ADD_STEP_CHOOSE,
                tr!("macro-steps.kind-choose"),
            ))
            .chain([
                SelectOption::new(ADD_TEXT, tr!("macro-steps.kind-text")),
                SelectOption::new(ADD_KEY, tr!("macro-steps.kind-key")),
                SelectOption::new(ADD_PASTE, tr!("macro-steps.kind-paste")),
                SelectOption::new(ADD_WAIT, tr!("macro-steps.kind-wait")),
                SelectOption::new(ADD_WAIT_FOR, tr!("macro-steps.kind-wait-for")),
                SelectOption::new(ADD_CALL, tr!("macro-steps.kind-call")),
                SelectOption::new(ADD_FOLDER, tr!("macro-steps.kind-folder")),
            ])
            .collect(),
            selected: 0,
        }
    }

    fn current_fields(&self) -> (String, String) {
        self.steps
            .get(self.selected)
            .map(Self::fields_of)
            .unwrap_or_default()
    }

    /// The selected step, if there is one.
    fn selected_step(&self) -> Option<&Step> {
        self.steps.get(self.selected)
    }

    /// The **label** of the text field — it says what the field holds, and
    /// what it holds is the step's own business.
    ///
    /// A field called *Step content* that asks for the name of a macro would
    /// be a field nobody understands.
    fn text_label(&self) -> String {
        match self.selected_step() {
            Some(Step::WaitFor { .. }) => tr!("macro-steps.value-wait-for").to_string(),
            Some(Step::Call(_)) => tr!("macro-steps.value-call").to_string(),
            Some(Step::Folder { .. }) => tr!("macro-steps.value-folder").to_string(),
            _ => tr!("macro-steps.value").to_string(),
        }
    }

    /// The **help** under the two fields — the sentence that says what the
    /// fields of **this** step are for.
    fn help(&self) -> String {
        if self.recording_key {
            return tr!("macro-steps.recording-key-help").to_string();
        }
        if self.key_picker_armed {
            return tr!("macro-steps.key-picker-help").to_string();
        }
        match self.selected_step() {
            Some(Step::WaitFor { .. }) => tr!("macro-steps.help-wait-for").to_string(),
            Some(Step::Call(_)) => tr!("macro-steps.help-call").to_string(),
            Some(Step::Folder { .. }) => tr!("macro-steps.help-folder").to_string(),
            Some(Step::Mouse(_)) => tr!("macro-steps.help-mouse").to_string(),
            Some(Step::Sleep(_)) | None => String::new(),
            _ => tr!("macro-steps.escaped-help").to_string(),
        }
    }

    /// The panel the window draws.
    pub fn modal(&self) -> Modal {
        let (text, ms) = self.current_fields();
        let mut rows = vec![
            ModalRow::Group(tr!("macro-steps.steps")),
            self.list_row(),
            // Directly under the list: one action menu of the seven kinds, and
            // the actions on the selected step in one row, the destructive one
            // set off by a 24 px gap.
            Self::add_step_row(),
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new(UP, tr!("macro-steps.up")),
                    ModalButton::new(DOWN, tr!("macro-steps.down")),
                    ModalButton::new(RECORD_KEY, tr!("macro-steps.record-key")),
                    // **Delete step** throws the step away, so it wears the
                    // danger fill.
                    ModalButton::new(DELETE, tr!("macro-steps.delete"))
                        .danger()
                        .separated(),
                ],
                selected: 0,
            },
            ModalRow::Group(tr!("macro-steps.section-step")),
        ];
        let step = self.selected_step();
        let shows_text = matches!(
            step,
            Some(Step::Keys(_))
                | Some(Step::WaitFor { .. })
                | Some(Step::Call(_))
                | Some(Step::Folder { .. })
                | Some(Step::Paused(_))
        );
        let shows_ms = matches!(step, Some(Step::Sleep(_)) | Some(Step::WaitFor { .. }));
        let shows_picker =
            self.key_picker_armed || matches!(step, Some(Step::Keys(bytes)) if is_key_bytes(bytes));
        if shows_text {
            rows.push(ModalRow::Input {
                key: TEXT_KEY.to_string(),
                label: self.text_label(),
                field: crate::field::Field::with_text(&text),
            });
        }
        if shows_ms {
            rows.push(ModalRow::Input {
                // The row's key says what the value **is** — a wait in
                // milliseconds — and `control_width` owns both halves of the
                // answer: the number's field and the `ms` painted after it
                //. The name carries no unit: the word
                // is the shared `settings-page.unit-ms` row, in both languages.
                key: MS_KEY.to_string(),
                label: tr!("macro-steps.ms"),
                field: crate::field::Field::with_text(&ms),
            });
        }
        if shows_picker {
            rows.push(ModalRow::Select {
                key: KEY_PICKER.to_string(),
                label: tr!("macro-steps.key-picker"),
                options: key_options(),
                selected: 0,
            });
        }
        // The help stands under all the step's fields it explains.
        let help = self.help();
        if !help.is_empty() {
            rows.push(ModalRow::Help(help));
        }
        rows.push(ModalRow::Buttons {
            buttons: vec![
                // The foot's **order** is the window's one rule: the **primary** first,
                // then the secondary actions, right-aligned — `button_paint_order`, the
                // Windows order.
                ModalButton::new(CANCEL, tr!("button-cancel")),
                // **Save** is the action the panel exists for: the editor's
                // answer is the saved macro.
                ModalButton::new(SAVE, tr!("button-save")).primary(),
            ],
            selected: 1,
        });
        Modal::new_keep_groups(tr!("macro-steps.title"), rows).with_help_kind("macro-steps-modal")
    }

    /// Brings an **open** panel in line with the editor: the list, its
    /// selection, the selected step's fields and their kinds.
    ///
    /// The focus stays where it was, so a button pressed with the keyboard is
    /// still the focused button afterwards.
    pub fn refresh(&self, modal: &mut Modal, reload_fields: bool) {
        let mut rebuilt = self.modal();
        let old_focus = modal.focus;
        let was_last = old_focus + 1 == modal.rows.len();
        let popup = modal
            .select_popup
            .clone()
            .filter(|popup| match modal.rows.get(popup.row) {
                Some(ModalRow::Select { key, .. }) => matches!(
                    rebuilt.rows.get(popup.row),
                    Some(ModalRow::Select { key: next, .. }) if next == key
                ),
                _ => false,
            });
        if !reload_fields {
            // Keep the typed field objects (value and caret) while the kind is
            // the same: a rebuild must not move the caret to the end.
            for row in &mut rebuilt.rows {
                if let ModalRow::Input { key, field, .. } = row {
                    if let Some(old) = modal.rows.iter().find_map(|r| match r {
                        ModalRow::Input {
                            key: k, field: f, ..
                        } if k == key => Some(f),
                        _ => None,
                    }) {
                        *field = old.clone();
                    }
                }
            }
        }
        modal.adopt_rows(rebuilt);
        modal.select_popup = popup;
        modal.focus = if was_last {
            modal.rows.len().saturating_sub(1)
        } else {
            old_focus.min(modal.rows.len().saturating_sub(1))
        };
    }
}

/// Options for the real terminal-key dropdown.
fn key_options() -> Vec<crate::modal::SelectOption> {
    let mut options = vec![
        ("Enter".to_string(), b"\r".to_vec()),
        ("Tab".to_string(), b"\t".to_vec()),
        ("Esc".to_string(), b"\x1b".to_vec()),
        ("Backspace".to_string(), b"\x7f".to_vec()),
        ("Up".to_string(), b"\x1b[A".to_vec()),
        ("Down".to_string(), b"\x1b[B".to_vec()),
        ("Left".to_string(), b"\x1b[D".to_vec()),
        ("Right".to_string(), b"\x1b[C".to_vec()),
        ("Home".to_string(), b"\x1b[H".to_vec()),
        ("End".to_string(), b"\x1b[F".to_vec()),
        ("PgUp".to_string(), b"\x1b[5~".to_vec()),
        ("PgDn".to_string(), b"\x1b[6~".to_vec()),
    ];
    for n in 1..=12 {
        options.push((format!("F{n}"), function_key(n)));
    }
    for c in b'a'..=b'z' {
        options.push((format!("Ctrl+{}", c as char), vec![c - b'a' + 1]));
        options.push((format!("Alt+{}", c as char), vec![0x1b, c]));
    }
    options
        .into_iter()
        .map(|(label, bytes)| crate::modal::SelectOption::new(&escape_bytes(&bytes), label))
        .collect()
}

fn function_key(n: u8) -> Vec<u8> {
    let code = match n {
        1 => b"11~".as_slice(),
        2 => b"12~",
        3 => b"13~",
        4 => b"14~",
        5 => b"15~",
        6 => b"17~",
        7 => b"18~",
        8 => b"19~",
        9 => b"20~",
        10 => b"21~",
        11 => b"23~",
        _ => b"24~",
    };
    let mut bytes = b"\x1b[".to_vec();
    bytes.extend_from_slice(code);
    bytes
}

/// The key picker selection as bytes.
pub fn picked_key(modal: &Modal) -> Option<Vec<u8>> {
    modal.rows.iter().find_map(|row| match row {
        ModalRow::Select {
            key,
            options,
            selected,
            ..
        } if key == KEY_PICKER => options
            .get(*selected)
            .and_then(|option| unescape_bytes(&option.value).ok()),
        _ => None,
    })
}

/// Whether a byte step is a single conventional terminal key sequence.
fn is_key_bytes(bytes: &[u8]) -> bool {
    matches!(
        bytes,
        b"\r"
            | b"\t"
            | b"\x1b"
            | b"\x7f"
            | b"\x1b[A"
            | b"\x1b[B"
            | b"\x1b[C"
            | b"\x1b[D"
            | b"\x1b[H"
            | b"\x1b[F"
            | b"\x1b[5~"
            | b"\x1b[6~"
            | b"\x1bOA"
            | b"\x1bOB"
            | b"\x1bOC"
            | b"\x1bOD"
    ) || (bytes.len() == 1 && (1..=26).contains(&bytes[0]))
        || (bytes.len() == 2 && bytes[0] == 0x1b && bytes[1].is_ascii_alphabetic())
        || (bytes.starts_with(b"\x1b[") && bytes.ends_with(b"~"))
}

/// Shows the terminal's common special-key bytes as readable chips.
fn chips(text: &str) -> String {
    let mut replacements = vec![
        ("\\r", "{Enter}"),
        ("\\t", "{Tab}"),
        ("\\x1b[A", "{Up}"),
        ("\\x1b[B", "{Down}"),
        ("\\x1b[C", "{Right}"),
        ("\\x1b[D", "{Left}"),
        ("\\x1bOA", "{Up}"),
        ("\\x1bOB", "{Down}"),
        ("\\x1bOC", "{Right}"),
        ("\\x1bOD", "{Left}"),
        ("\\x1b[H", "{Home}"),
        ("\\x1b[F", "{End}"),
        ("\\x1b[5~", "{PgUp}"),
        ("\\x1b[6~", "{PgDn}"),
        ("\\x1b", "{Esc}"),
        ("\\x7f", "{Backspace}"),
    ]
    .into_iter()
    .map(|(from, to)| (from.to_string(), to.to_string()))
    .collect::<Vec<_>>();
    for (n, code) in [11, 12, 13, 14, 15, 17, 18, 19, 20, 21, 23, 24]
        .into_iter()
        .enumerate()
    {
        replacements.push((format!("\\x1b[{code}~"), format!("{{F{}}}", n + 1)));
    }
    for c in b'a'..=b'z' {
        replacements.push((
            format!("\\x1b{}", c as char),
            format!("{{Alt+{}}}", c as char),
        ));
    }
    let text = replacements
        .into_iter()
        .fold(text.to_string(), |value, (from, to)| {
            value.replace(&from, &to)
        });
    (1u8..=26).fold(text, |value: String, byte| {
        let letter = (b'A' + byte - 1) as char;
        value.replace(&format!("\\x{byte:02x}"), &format!("{{Ctrl+{letter}}}"))
    })
}

/// The selected item of the panel's step list.
pub fn list_selected(modal: &Modal) -> Option<usize> {
    modal.rows.iter().find_map(|row| match row {
        ModalRow::List { key, selected, .. } if key == LIST_KEY => Some(*selected),
        _ => None,
    })
}

/// What the two fields of the panel hold now: the text and the delay.
pub fn field_values(modal: &Modal) -> (String, String) {
    let mut text = String::new();
    let mut ms = String::new();
    for row in &modal.rows {
        if let ModalRow::Input { key, field, .. } = row {
            if key == TEXT_KEY {
                text = field.value().to_string();
            } else if key == MS_KEY {
                ms = field.value().to_string();
            }
        }
    }
    (text, ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> StepEditor {
        StepEditor::new(
            "demo",
            vec![
                Step::Keys(b"ls\r".to_vec()),
                Step::Sleep(500),
                Step::WaitFor {
                    text: "$ ".into(),
                    timeout_ms: None,
                },
            ],
        )
    }

    #[test]
    fn text_and_delay_are_edited_in_the_selected_step() {
        let mut e = editor();
        e.apply_fields("pwd\\r", "").unwrap();
        assert_eq!(e.steps[0], Step::Keys(b"pwd\r".to_vec()));
        e.select(1);
        e.apply_fields("", "250").unwrap();
        assert_eq!(e.steps[1], Step::Sleep(250));
        e.select(2);
        e.apply_fields("done", "3000").unwrap();
        assert_eq!(
            e.steps[2],
            Step::WaitFor {
                text: "done".into(),
                timeout_ms: Some(3000)
            }
        );
    }

    #[test]
    fn a_refused_value_changes_nothing() {
        let mut e = editor();
        assert!(matches!(
            e.apply_fields("\\q", ""),
            Err(FieldError::Text(_))
        ));
        assert_eq!(e.steps[0], Step::Keys(b"ls\r".to_vec()));
        e.select(1);
        assert!(matches!(e.apply_fields("", "x"), Err(FieldError::Ms(_))));
        assert_eq!(e.steps[1], Step::Sleep(500));
    }

    #[test]
    fn steps_move_delete_and_are_added() {
        let mut e = editor();
        assert!(!e.move_up());
        assert!(e.move_down());
        assert_eq!(e.steps[1], Step::Keys(b"ls\r".to_vec()));
        assert_eq!(e.selected, 1);
        assert!(e.delete());
        assert_eq!(e.steps.len(), 2);
        e.add_text();
        assert_eq!(e.steps[e.selected], Step::Keys(Vec::new()));
        e.add_wait();
        assert_eq!(e.steps[e.selected], Step::Sleep(1000));
        assert_eq!(e.steps.len(), 4);
    }

    /// *Add folder* groups the step that is selected.
    ///
    /// The button used to make an **empty** folder — a group nothing could fill —
    /// and the row's own count was therefore always zero.
    #[test]
    fn add_folder_takes_the_selected_step_with_it() {
        let mut e = editor();
        e.select(1);
        e.add_folder();
        let Step::Folder { steps, .. } = &e.steps[1] else {
            panic!("the selected step became a group: {:?}", e.steps);
        };
        assert_eq!(steps.len(), 1, "the group holds the step it was made from");
        assert_eq!(steps[0], Step::Sleep(500), "the step it held");
        assert_eq!(
            e.selected, 1,
            "the selection stays on the group, so the name field is ready"
        );
        assert_eq!(
            e.steps.len(),
            3,
            "the step is inside the group, not beside it"
        );
    }

    /// The add-buttons fill the **selected group**.
    #[test]
    fn the_add_buttons_fill_the_selected_folder() {
        let mut e = editor();
        // The first step is selected; *Add folder* groups it, and the two presses
        // after it go **inside** the group the selection stands on.
        e.add_folder();
        e.add_text();
        e.add_wait();
        let Step::Folder { steps, .. } = &e.steps[e.selected] else {
            panic!("the folder is still selected: {:?}", e.steps);
        };
        assert_eq!(
            steps,
            &vec![
                Step::Keys(b"ls\r".to_vec()),
                Step::Keys(Vec::new()),
                Step::Sleep(1000)
            ],
            "the grouped step first, then the two the buttons added"
        );
        assert_eq!(
            e.steps.len(),
            3,
            "the top level is unchanged by steps added into a group: {:?}",
            e.steps
        );
        assert_eq!(
            e.selected, 0,
            "the group keeps the selection, so a second press joins the first"
        );
    }

    /// *Delete step* on a group **ungroups** it — the steps come back, in order.
    #[test]
    fn deleting_a_folder_puts_its_steps_back() {
        let mut e = editor();
        e.select(1);
        e.add_folder();
        e.add_wait();
        // The group at index 1 holds two steps: the wait that was there, and the
        // new one.
        let Step::Folder { steps, .. } = &e.steps[1] else {
            panic!("the group is at 1: {:?}", e.steps);
        };
        assert_eq!(steps.len(), 2);
        assert!(e.delete());
        assert_eq!(
            e.steps[1..3],
            [Step::Sleep(500), Step::Sleep(1000)],
            "the group's steps took its place, in order: {:?}",
            e.steps
        );
        assert_eq!(e.selected, 1, "the selection landed on the first of them");

        // An **empty** group is just removed — there is nothing to bring back. The
        // way to make one is to press *Add folder* while a group is selected: the
        // selected group is the one being filled, so the new group stands beside it.
        let mut e = editor();
        e.add_folder();
        e.add_folder();
        assert_eq!(e.steps.len(), 4, "the second group is beside the first");
        let Step::Folder { steps, .. } = &e.steps[1] else {
            panic!("the new group is at 1: {:?}", e.steps);
        };
        assert!(steps.is_empty(), "the group beside a group is empty");
        assert!(e.delete());
        assert_eq!(
            e.steps.len(),
            3,
            "the empty group is gone, nothing came back"
        );
    }
}
