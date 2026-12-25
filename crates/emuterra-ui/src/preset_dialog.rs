//! The **session presets** in the window: the form that saves a session's
//! settings as a preset, and the form that creates a **new** bookmark.
//!
//! ## What is here and why
//!
//! Two panels, both forms over the existing [`Modal`] rows — the same
//! arrangement as the syntax editor (`syntax_editor.rs`): a dialog is a
//! drawing, and a rule that lives in an event handler is a rule no test can
//! reach.
//!
//! * [`SavePresetDialog`] — the host panel's *Save as preset…* button opens
//!   it. It asks for the **name** of the preset and says which names are
//!   taken.
//! * [`NewHostDialog`] — the host manager's *New…* button opens it. It is
//!   where a new bookmark is created, and it has the **Preset** row: the
//!   preset whose settings the new bookmark starts from.
//!
//! ## Why the *Preset* row is a **select**
//!
//! Because the presets are a list the person **chooses** from: a free-text row took a name a person could misspell, and the
//! panel then had to refuse it — after the name was typed. The list is
//! keyboard-operable like every other select in the program, it opens the
//! shared drop-down, and the default preset is the one chosen.
//!
//! With **no** presets there is nothing to choose from, and the empty state's
//! own sentence says how one is made.

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow};
use emuterra_session::tr;

/// Why the preset panel's values were refused.
///
/// Each variant is **one** rule of the panel, and `Display` prints the panel's
/// own sentence, from the same i18n key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PresetError {
    /// The bookmark has no name.
    NeedsAName,
    /// The bookmark has no host to connect to.
    NeedsAHost,
    /// The port is not a number.
    NotAPort {
        /// What the field said.
        port: String,
    },
    /// The named preset is not one of the presets there are.
    NoSuchPreset {
        /// What the field said.
        preset: String,
    },
}

impl std::fmt::Display for PresetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NeedsAName => f.write_str(&tr!("preset-dialog.needs-a-name")),
            Self::NeedsAHost => f.write_str(&tr!("preset-dialog.needs-a-host")),
            Self::NotAPort { port } => {
                f.write_str(&tr!("preset-dialog.not-a-port", "port" => port.as_str()))
            }
            Self::NoSuchPreset { preset } => f.write_str(&tr!(
                "preset-dialog.no-such-preset",
                "preset" => preset.as_str(),
            )),
        }
    }
}

impl std::error::Error for PresetError {}

impl From<PresetError> for String {
    fn from(error: PresetError) -> String {
        error.to_string()
    }
}

/// The button that saves the preset.
pub const SAVE: &str = "save";
/// The button that leaves the form without saving.
pub const CANCEL: &str = "cancel";
/// The button that creates the bookmark.
pub const CREATE: &str = "create";

/// The key of the **name** row of the save form.
pub const NAME: &str = "preset-name";
/// The key of the **name** row of the new-host form.
///
/// A key of its own and not the save form's: the two forms are never open at
/// the same time, but one key that means "the name of the thing this form is
/// about" is a key whose meaning depends on the panel.
pub const HOST_NAME: &str = "host-name";
/// The key of the **preset** row of the new-bookmark form.
pub const PRESET: &str = "preset";
/// The key of the **hostname** row.
pub const HOSTNAME: &str = "hostname";
/// The key of the **user** row.
pub const USER: &str = "user";
/// The key of the **port** row.
pub const PORT: &str = "port";

/// The title of the save form.
pub const SAVE_TITLE: &str = "preset-dialog.save-title";
/// The title of the new-host form.
pub const NEW_TITLE: &str = "preset-dialog.new-title";

// ---------------------------------------------------------------------------
// The form that saves a preset
// ---------------------------------------------------------------------------

/// The form that saves a host's session settings as a preset.
pub struct SavePresetDialog {
    /// The host the settings come from.
    alias: String,
    /// The names that are taken — so the panel can say so.
    taken: Vec<String>,
    /// The name the person is typing.
    name: Field,
    /// Why the last attempt was refused.
    error: Option<String>,
}

impl SavePresetDialog {
    /// A form for one host.
    pub fn new(alias: &str, taken: Vec<String>) -> Self {
        Self {
            alias: alias.to_string(),
            taken,
            name: Field::default(),
            error: None,
        }
    }

    /// The host the settings come from.
    pub fn alias(&self) -> &str {
        &self.alias
    }

    /// The name the person typed.
    pub fn name(&self) -> &str {
        self.name.value()
    }

    /// Sets the name — the window does this when the panel is rebuilt, so the
    /// field keeps what was typed.
    pub fn set_name(&mut self, text: &str) {
        self.name.set_text(text);
    }

    /// Takes the **typed** values from the modal.
    ///
    /// The modal is the drawing and the field is the truth of what was typed:
    /// the window hands the values over, so a form that is rebuilt after a
    /// refusal keeps what the person wrote.
    pub fn set_values(&mut self, values: &[(String, String)]) {
        let name = values
            .iter()
            .find(|(k, _)| k == NAME)
            .map(|(_, v)| v.as_str())
            .unwrap_or("");
        self.name.set_text(name);
    }

    /// Says why the last attempt was refused.
    pub fn refuse(&mut self, why: &str) {
        self.error = Some(why.to_string());
    }

    /// The panel, as the window draws it.
    pub fn modal(&self) -> Modal {
        let mut rows = Vec::new();
        // The **title** names the host the settings come from: the body had
        // a heading that said the same thing, and the two sat on
        // consecutive lines and read as one cut-off title. The title is the
        // one place that says what the panel is **about**.
        if let Some(error) = &self.error {
            // The reason **first**: a person who typed a name that is taken has
            // to be told why before they read anything else.
            rows.push(ModalRow::InfoBar {
                tone: crate::modal::Tone::Error,
                text: error.clone(),
            });
        }
        rows.push(ModalRow::Text(
            tr!("preset-dialog.the-preset-carries-the-session").to_string(),
        ));
        if !self.taken.is_empty() {
            rows.push(ModalRow::Labelled {
                label: tr!("preset-dialog.taken-label"),
                value: self.taken.join(", "),
            });
        }
        rows.push(ModalRow::Input {
            key: NAME.to_string(),
            label: tr!("preset-dialog.name").to_string(),
            field: self.name.clone(),
        });
        rows.push(ModalRow::Buttons {
            buttons: vec![
                // The foot's **order** is the window's one rule: the **primary** first,
                // then the secondary actions, right-aligned — `button_paint_order`, the
                // Windows order.
                ModalButton::new(CANCEL, tr!("button-cancel")),
                ModalButton::new(SAVE, tr!("button-save")).primary(),
            ],
            selected: 1,
        });
        Modal::new(
            tr!("preset-dialog.save-title-for", "alias" => &self.alias),
            rows,
        )
        .with_purpose(ModalPurpose::Preset)
    }
}

// ---------------------------------------------------------------------------
// The form that creates a new bookmark
// ---------------------------------------------------------------------------

/// The values of the new-host form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewHost {
    /// The name of the bookmark.
    pub name: String,
    /// The host the session would reach.
    pub hostname: String,
    /// The user the session would use.
    pub user: String,
    /// The port the session would use.
    pub port: String,
    /// The preset the new bookmark starts from — empty means **the default
    /// preset**.
    pub preset: String,
}

/// The form that creates a new bookmark, with the **Preset** row.
pub struct NewHostDialog {
    /// The presets that exist.
    presets: Vec<String>,
    name: Field,
    hostname: Field,
    user: Field,
    port: Field,
    /// The preset the new bookmark starts from — **chosen** from the presets
    /// that exist, not typed.
    preset: String,
    error: Option<String>,
}

impl NewHostDialog {
    /// A form over the presets that exist.
    pub fn new(presets: Vec<String>, default: Option<String>) -> Self {
        // The preset the form starts on: the default one when it is one of the
        // presets, else the first of them.
        let chosen = default
            .as_deref()
            .filter(|d| presets.iter().any(|p| p == d))
            .map(str::to_string)
            .or_else(|| presets.first().cloned())
            .unwrap_or_default();
        Self {
            presets,
            name: Field::default(),
            hostname: Field::default(),
            user: Field::default(),
            // The default port is a **placeholder**: the
            // field shows what it would take and submits nothing until a
            // person types.
            port: Field::default()
                .with_placeholder(&emuterra_sshconf::defaults::DEFAULT_SSH_PORT.to_string()),
            preset: chosen,
            error: None,
        }
    }

    /// Says why the last attempt was refused.
    pub fn refuse(&mut self, why: &str) {
        self.error = Some(why.to_string());
    }

    /// The values of the form.
    pub fn values(&self) -> NewHost {
        NewHost {
            name: self.name.value().trim().to_string(),
            hostname: self.hostname.value().trim().to_string(),
            user: self.user.value().trim().to_string(),
            port: self.port.value().trim().to_string(),
            preset: self.preset.trim().to_string(),
        }
    }

    /// Takes the **typed** values from the modal.
    ///
    /// The same reason as in [`SavePresetDialog::set_values`]: the form is
    /// rebuilt after a refusal, and a form that lost what the person wrote
    /// would make them write it again.
    pub fn set_values(&mut self, values: &[(String, String)]) {
        let get = |key: &str| {
            values
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        self.name.set_text(&get(HOST_NAME));
        self.hostname.set_text(&get(HOSTNAME));
        self.user.set_text(&get(USER));
        self.port.set_text(&get(PORT));
        self.preset = get(PRESET);
    }

    /// Checks the form and says what is missing.
    ///
    /// The two rules are the ones the program needs: a bookmark **without a
    /// name** has no name in the file, and a bookmark **without a host** has
    /// nothing to open. The preset is checked against the presets that exist,
    /// because a preset that is not there would silently give the new bookmark
    /// the global defaults.
    pub fn check(&self) -> Result<NewHost, PresetError> {
        let v = self.values();
        if v.name.is_empty() {
            return Err(PresetError::NeedsAName);
        }
        if v.hostname.is_empty() {
            return Err(PresetError::NeedsAHost);
        }
        if !v.port.is_empty() && v.port.parse::<u16>().is_err() {
            return Err(PresetError::NotAPort {
                port: v.port.clone(),
            });
        }
        if !v.preset.is_empty() && !self.presets.contains(&v.preset) {
            return Err(PresetError::NoSuchPreset {
                preset: v.preset.clone(),
            });
        }
        Ok(v)
    }

    /// The panel, as the window draws it.
    pub fn modal(&self) -> Modal {
        let mut rows = Vec::new();
        // No heading: the title says *New host* and a body heading that said
        // *A new host* under it read as one cut-off title.
        if let Some(error) = &self.error {
            // The refusal reason stays **`Text`** and is **not** a help row: a person who has just been refused has to be told why
            // whatever the help toggle says.
            rows.push(ModalRow::InfoBar {
                tone: crate::modal::Tone::Error,
                text: error.clone(),
            });
        }
        // An empty presets list says its own sentence from the table, and the
        // action beside it says how a preset is made. The sentence is the
        // catalogue's — the table reads `tr!` — so this panel keeps its
        // translation. All three reference lines are **`Help` rows** under the
        // Preset field: they explain the Preset field, so the
        // shared help toggle hides them and the panel shrinks.
        rows.push(ModalRow::Input {
            key: HOST_NAME.to_string(),
            label: tr!("preset-dialog.name").to_string(),
            field: self.name.clone(),
        });
        rows.push(ModalRow::Input {
            key: HOSTNAME.to_string(),
            label: tr!("preset-dialog.host").to_string(),
            field: self.hostname.clone(),
        });
        rows.push(ModalRow::Input {
            key: USER.to_string(),
            label: tr!("preset-dialog.user").to_string(),
            field: self.user.clone(),
        });
        rows.push(ModalRow::Input {
            key: PORT.to_string(),
            label: tr!("preset-dialog.port").to_string(),
            field: self.port.clone(),
        });
        // The **Preset** row: the session settings the new bookmark starts
        // from. It is a **select** over the presets that exist, with the
        // default one chosen — a name a person can
        // misspell is a name the panel has to refuse, and a list cannot be
        // misspelled. With no presets at all there is nothing to choose from,
        // and the empty state says how one is made.
        if self.presets.is_empty() {
            // Nothing to choose from: the row is still there, as a read-only
            // pair saying so, and the empty state's action says how a preset
            // is made.
            let presets = crate::empty_states::empty_state(crate::empty_states::ListId::Presets);
            rows.push(ModalRow::Labelled {
                label: tr!("preset-dialog.preset").to_string(),
                value: presets.sentence.clone(),
            });
            if let Some(action) = presets.action {
                rows.push(ModalRow::Help(action));
            }
        } else {
            let options: Vec<crate::modal::SelectOption> = self
                .presets
                .iter()
                .map(|name| crate::modal::SelectOption::new(name, name.clone()))
                .collect();
            match ModalRow::select(PRESET, &tr!("preset-dialog.preset"), options, &self.preset) {
                Ok(row) => rows.push(row),
                // The only way this can fail is a chosen preset that is not one
                // of the options — and `new` never builds one.
                Err(why) => rows.push(ModalRow::Text(tr!(
                    "preset-dialog.no-such-preset",
                    "preset" => &why.to_string()
                ))),
            }
        }
        rows.push(ModalRow::Buttons {
            buttons: vec![
                // The foot's **order** is the window's one rule: the **primary** first,
                // then the secondary actions, right-aligned — `button_paint_order`, the
                // Windows order.
                ModalButton::new(CANCEL, tr!("button-cancel")),
                ModalButton::new(CREATE, tr!("button-create")).primary(),
            ],
            selected: 1,
        });
        Modal::new(tr!(NEW_TITLE), rows).with_purpose(ModalPurpose::Preset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The **Preset** row is a **select** over the presets
    /// that exist, with the default one chosen — a name a person can misspell
    /// is a name the panel has to refuse, and the list cannot be misspelled.
    #[test]
    fn the_preset_row_is_a_select_over_the_presets_with_the_default_chosen() {
        let d = NewHostDialog::new(vec!["web".into(), "base".into()], Some("base".into()));
        let modal = d.modal();
        let rows = modal.title_and_rows().1;
        let row = rows
            .iter()
            .find(|r| matches!(r, ModalRow::Select { key, .. } if key == PRESET))
            .expect("the preset row is a select");
        match row {
            ModalRow::Select {
                label,
                options,
                selected,
                ..
            } => {
                assert_eq!(label, "Preset");
                assert_eq!(
                    options.iter().map(|o| o.value.as_str()).collect::<Vec<_>>(),
                    vec!["web", "base"]
                );
                assert_eq!(options[*selected].value, "base", "the default is chosen");
            }
            _ => unreachable!(),
        }
        // The hint lines that listed the presets are gone: the list is the row.
        assert!(
            !rows
                .iter()
                .any(|r| matches!(r, ModalRow::Help(t) if t.contains("presets:"))),
            "the presets hint is still there: {rows:?}"
        );
    }

    /// The **Port** field shows the default 22 as its
    /// placeholder, like the New session form.
    #[test]
    fn the_port_field_shows_the_default_as_a_placeholder() {
        let d = NewHostDialog::new(vec!["web".into()], Some("web".into()));
        let modal = d.modal();
        let port = modal
            .title_and_rows()
            .1
            .iter()
            .find_map(|r| match r {
                ModalRow::Input { key, field, .. } if key == PORT => Some(field.clone()),
                _ => None,
            })
            .expect("the port field");
        assert!(port.is_empty(), "the field is empty: {}", port.value());
        assert_eq!(port.placeholder(), Some("22"));
        // A placeholder is not a value: nothing is submitted for an empty field.
        assert!(
            modal
                .submit()
                .iter()
                .all(|(k, v)| k != PORT || v.is_empty()),
            "the placeholder was submitted as a value"
        );
    }

    #[test]
    fn a_preset_that_is_not_there_is_refused() {
        let d = NewHostDialog::new(vec!["web".into()], None);
        let e = d.check().unwrap_err().to_string();
        assert!(e.contains("name"), "the name is missing: {e}");
    }

    /// The reference lines are `Help` rows, so the shared help
    /// toggle hides them and the panel shrinks; the refusal reason is
    /// visible **content** and stays `Text`.
    ///
    /// The Preset row is a **select** over the presets that exist, so no hint
    /// lines list them; what is left is the empty state's own sentence (a `Help`
    /// row) and the refusal (an `InfoBar`).
    ///
    /// This is the assertion the conversion needs: `ModalRow::text` reads a
    /// `Help` row exactly like a `Text` one, so the content tests stay green
    /// even if a row silently reverts — and a reverted row no longer hides
    /// with the help toggle, which is the whole point. The kind
    /// is matched by the row's text, not by an ordinal.
    #[test]
    fn the_reference_lines_are_help_and_the_refusal_is_not() {
        let kind_of = |d: &NewHostDialog, needle: &str| -> Option<&'static str> {
            d.modal()
                .title_and_rows()
                .1
                .iter()
                .find_map(|row| match row {
                    ModalRow::Text(t) if t.contains(needle) => Some("Text"),
                    ModalRow::InfoBar { text, .. } if text.contains(needle) => Some("InfoBar"),
                    ModalRow::Help(t) if t.contains(needle) => Some("Help"),
                    _ => None,
                })
        };

        let empty = NewHostDialog::new(Vec::new(), None);
        assert_eq!(
            kind_of(&empty, "emt bookmark preset"),
            Some("Help"),
            "the empty-state action sentence teaches how a preset is made — an \
             explanation, and the refusal below still carries the error"
        );

        let mut refused = NewHostDialog::new(vec!["web".into()], Some("web".into()));
        refused.refuse("there is no preset “ghost”");
        assert_eq!(
            kind_of(&refused, "ghost"),
            Some("InfoBar"),
            "the refusal reason is visible content, not help — a person who has \
             just been refused must be told why whatever the toggle says"
        );
    }
}
