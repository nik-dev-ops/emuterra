use super::*;

impl TerminalApp {
    /// The sheet's **rows** (board 1 of the dialog-windows spec).
    ///
    /// The **model's** fields for the shown section, the panel's own
    /// **actions** and the foot — the sections are a navigation list
    /// ([`crate::modal::ModalRow::Nav`]), so the painter never sees the model
    /// and the model never sees the painter.
    ///
    /// The rows are **rebuilt** from the model and the panel after every press
    /// that changed either of them, so a row cannot show a value the sheet no
    /// longer holds.
    ///
    /// ## The shape
    ///
    /// **[host name, notice?, navigation list, the section's groups and fields…,
    /// the foot]**. The foot is the **last** row and says **Save** and **Cancel**
    /// (a verb, never *OK*); its status says how many changes are
    /// not saved.
    ///
    /// ## The password's form
    ///
    /// The panel's own **change form** (the two typed passwords) takes the
    /// sheet's place while it is open — the sheet gives way to it, the way it
    /// gives way to the rotation and the preset: two panels over one keyboard
    /// is a window where the next keystroke goes somewhere the person did not
    /// choose.
    pub(crate) fn sheet_modal(&self) -> Option<crate::modal::Modal> {
        let sheet = self.session_sheet.as_ref()?;
        let panel = self.host_panel.as_ref()?;

        // The **password's form** is the panel's own panel while it is open.
        if panel.is_changing() {
            return Some(panel.modal());
        }

        let (rows, _nav) = self.sheet_rows(sheet.tab());
        // The navigation list is not a keyboard stop (the section chords move
        // it), so the keyboard starts on the first editable control. A read-only
        // sheet (a config-only host) has none: its first focus is the foot's
        // primary button (Import to edit), not a body action (B7).
        let editable = |row: &crate::modal::ModalRow| {
            row.focusable() && !matches!(row, crate::modal::ModalRow::Buttons { .. })
        };
        let first = rows
            .iter()
            .position(editable)
            .unwrap_or_else(|| rows.len().saturating_sub(1));
        // The title names the session: most sections do not show its name.
        let title = tr!("host-details-dialog.title-for", "host" => panel.alias());
        // The first line is the host's name, which is content however long it
        // is, never an intro to fold into the help.
        let mut modal = crate::modal::Modal::new_with_first_row(
            title,
            rows,
            crate::modal::FirstRowKind::Question,
        )
        .with_purpose(crate::modal::ModalPurpose::Host)
        .with_focus(first);
        modal.footer_status = self.sheet_footer_status();
        // Every section's rows, so the window opens as tall as the tallest one.
        modal.measure_sections = crate::session_sheet::Tab::ALL
            .iter()
            .map(|tab| self.sheet_rows(*tab).0)
            .collect();
        Some(modal)
    }

    /// The legacy-algorithms expander's summary: the switch's value, pending or saved.
    fn legacy_summary(&self) -> String {
        let on = self
            .session_sheet
            .as_ref()
            .map(|sheet| {
                let fields = sheet.fields(crate::session_sheet::Tab::Advanced, &self.settings);
                fields
                    .iter()
                    .find(|f| f.key == crate::session_sheet::LEGACY_ALGORITHMS)
                    .map(|f| sheet.value_of(&fields, f.key).unwrap_or(&f.value) == "true")
                    .unwrap_or(false)
            })
            .unwrap_or(false);
        if on {
            tr!("session-sheet.legacy-on")
        } else {
            tr!("session-sheet.legacy-off")
        }
    }

    /// The footer's status: how many changes the sheet holds and has not written.
    pub(crate) fn sheet_footer_status(&self) -> Option<String> {
        let sheet = self.session_sheet.as_ref()?;
        let count = sheet.pending().len();
        (count > 0).then(|| {
            emuterra_session::tr_counted!(
                crate::session_sheet::UNSAVED_KEYS,
                count,
                "count" => &count.to_string()
            )
        })
    }

    /// The sheet's rows as `tab` draws them, and the navigation list's index.
    fn sheet_rows(&self, tab: crate::session_sheet::Tab) -> (Vec<crate::modal::ModalRow>, usize) {
        use crate::modal::{ModalButton, ModalRow, Tone};
        use crate::session_sheet::{self as sheet_keys, Tab};
        let (Some(sheet), Some(panel)) = (self.session_sheet.as_ref(), self.host_panel.as_ref())
        else {
            return (Vec::new(), 0);
        };
        let settings = &self.settings;
        let selected = Tab::ALL.iter().position(|t| *t == tab).unwrap_or(0);

        let mut rows: Vec<ModalRow> = Vec::new();
        // The **host's name** — the sheet's own first line. The title bar says
        // *what* the panel is (*Edit session*) and this row says **whose**.
        rows.push(ModalRow::Text(sheet.host().alias.clone()));
        // The **notice** — a host that lives only in the ssh config has no
        // writable model of its own, and the sheet says so.
        // The way out (*Import*) is a button at the end of **Basic**.
        if let Some(notice) = sheet.notice() {
            rows.push(ModalRow::InfoBar {
                tone: Tone::Accent,
                text: notice.text(),
            });
        }
        // The **navigation list** — one row, five sections.
        let nav = rows.len();
        rows.push(ModalRow::Nav {
            items: Tab::ALL.iter().map(|t| t.title()).collect(),
            selected,
        });

        let fields = sheet.fields(tab, settings);
        let section = |keys: &[&str]| -> Vec<crate::session_sheet::SessionField> {
            keys.iter()
                .filter_map(|key| fields.iter().find(|field| field.key == *key).cloned())
                .collect()
        };
        match tab {
            Tab::Basic => {
                self.sheet_section(
                    &mut rows,
                    tr!("session-sheet.section-connection"),
                    &section(&[
                        sheet_keys::ALIAS,
                        sheet_keys::HOSTNAME,
                        sheet_keys::PORT,
                        sheet_keys::USER,
                    ]),
                    &fields,
                );
                self.sheet_section(
                    &mut rows,
                    tr!("session-sheet.section-sign-in"),
                    &section(&[
                        sheet_keys::AUTH_MODE,
                        sheet_keys::PASSWORD,
                        sheet_keys::AUTH_REMEMBER,
                        sheet_keys::IDENTITY_FILE,
                    ]),
                    &fields,
                );
                self.sheet_section(
                    &mut rows,
                    tr!("session-sheet.section-organization"),
                    &section(&[sheet_keys::TAGS]),
                    &fields,
                );
            }
            Tab::Advanced => {
                self.sheet_section(
                    &mut rows,
                    tr!("session-sheet.section-options"),
                    &section(&[
                        sheet_keys::PROXY_JUMP,
                        sheet_keys::STRICT_HOST_KEY_CHECKING,
                        sheet_keys::SFTP_MODE,
                        sheet_keys::STARTUP_MACRO,
                    ]),
                    &fields,
                );
                // The **legacy algorithms** are an advanced option, so the switch
                // stands inside an expander whose header says the current value.
                let legacy = section(&[sheet_keys::LEGACY_ALGORITHMS]);
                if let Some(field) = legacy.first() {
                    let mut inner = Vec::new();
                    self.sheet_field_rows(&mut inner, field, &fields);
                    inner.push(ModalRow::Help(tr!("session-sheet.legacy-help")));
                    rows.push(ModalRow::Expander {
                        key: sheet_keys::LEGACY_ALGORITHMS.to_string(),
                        title: tr!("session-sheet.legacy-title"),
                        summary: self.legacy_summary(),
                        open: false,
                        rows: inner,
                    });
                }
            }
            Tab::Terminal => {
                self.sheet_section(
                    &mut rows,
                    tr!("session-sheet.section-terminal"),
                    &fields,
                    &fields,
                );
            }
            Tab::Keys => {
                // The tab is one link, and one line says what it is — a page
                // that is a bare link on an empty body reads as a page that
                // failed to load.
                rows.push(ModalRow::Text(tr!("session-sheet.keys-explanation")));
                self.sheet_section(
                    &mut rows,
                    tr!("session-sheet.section-shortcuts"),
                    &fields,
                    &fields,
                );
            }
            Tab::Note => {
                if fields.is_empty() {
                    rows.push(ModalRow::InfoBar {
                        tone: Tone::Accent,
                        text: tr!("session-sheet.note-needs-bookmark"),
                    });
                } else {
                    self.sheet_section(&mut rows, tab.group_legend(), &fields, &fields);
                }
            }
        }

        // *Import* (a host with no bookmark) is about the whole session and stands at
        // the end of **Basic**; *Save as preset…* is a whole-session command too, and
        // stands at the foot's left so it takes no row of its own.
        let mut host_actions: Vec<ModalButton> = Vec::new();
        if let Some(action) = sheet.notice().and_then(|notice| notice.action()) {
            host_actions.push(ModalButton::new(action, tr!("button-import")));
        }
        // A host that lives only in the ssh config has nothing to save: Import is
        // the foot's primary ("Import to edit"), Save is not shown and the body
        // has no Import button.
        let mut foot = match host_actions.pop() {
            Some(action) => vec![
                ModalButton::new(&action.key, tr!("session-sheet.import-to-edit")).primary(),
                ModalButton::new("cancel", tr!("button-cancel")),
            ],
            None => vec![
                ModalButton::new("ok", tr!("button-save")).primary(),
                ModalButton::new("cancel", tr!("button-cancel")),
            ],
        };
        if tab == Tab::Basic {
            foot.extend(
                panel
                    .action_buttons()
                    .into_iter()
                    .filter(|b| HOST_ACTIONS.contains(&b.key.as_str()))
                    .map(ModalButton::in_foot_left),
            );
        }
        // The **foot**: **Save** is the primary action and the default (`Enter` on
        // a foot is *accept*), **Cancel** goes last. The keys are the model's own
        // (`ok`, `cancel`).
        rows.push(ModalRow::Buttons {
            buttons: foot,
            selected: 0,
        });
        (rows, nav)
    }

    /// One **section**: its title and its fields' rows. A section with no field
    /// draws nothing, so a config-only host has no empty heading.
    fn sheet_section(
        &self,
        rows: &mut Vec<crate::modal::ModalRow>,
        title: String,
        section: &[crate::session_sheet::SessionField],
        fields: &[crate::session_sheet::SessionField],
    ) {
        if section.is_empty() {
            return;
        }
        rows.push(crate::modal::ModalRow::Group(title));
        for field in section {
            self.sheet_field_rows(rows, field, fields);
        }
    }

    /// The rows of one **field**: its control, then what belongs under it — the
    /// key's *Browse…* and actions, the password's actions, the macro's help and
    /// the sentence a refused value carries (the refusal is
    /// **visible**, and visible **at the row** it belongs to).
    fn sheet_field_rows(
        &self,
        rows: &mut Vec<crate::modal::ModalRow>,
        field: &crate::session_sheet::SessionField,
        fields: &[crate::session_sheet::SessionField],
    ) {
        use crate::modal::{ModalButton, ModalRow};
        let (Some(sheet), Some(panel)) = (self.session_sheet.as_ref(), self.host_panel.as_ref())
        else {
            return;
        };
        rows.push(self.sheet_field_row(field, fields));
        // A typed password asks to be typed again, directly under the field.
        if field.key == crate::session_sheet::PASSWORD
            && sheet.is_pending(crate::session_sheet::PASSWORD)
        {
            rows.push(ModalRow::Input {
                key: crate::session_sheet::PASSWORD_CONFIRM.to_string(),
                label: tr!("session-sheet.password-confirm"),
                field: crate::field::Field::with_text(sheet.password_confirm()).masked(true),
            });
            if let Some(message) = sheet.message_of(crate::session_sheet::PASSWORD_CONFIRM) {
                rows.push(ModalRow::Status {
                    text: message.text(crate::session_sheet::PASSWORD_CONFIRM),
                    tone: crate::modal::Tone::Error,
                });
            }
        }
        // The key file is a **path**: the field takes the whole value column and its
        // actions stand in **one** row right under it, aligned to the value column —
        // *Browse...* (a path is picked, not typed; the New session form's own picker),
        // then the key's own action (install or rotate) and the server's keys.
        if field.key == crate::session_sheet::IDENTITY_FILE {
            let mut key_actions: Vec<ModalButton> = Vec::new();
            if field.editable {
                key_actions.push(
                    ModalButton::new(crate::connect_dialog::BROWSE, tr!("connect-dialog.browse"))
                        .compact(),
                );
            }
            key_actions.extend(
                panel
                    .action_buttons()
                    .into_iter()
                    .filter(|b| KEY_ACTIONS.contains(&b.key.as_str()))
                    .map(ModalButton::compact),
            );
            if !key_actions.is_empty() {
                rows.push(ModalRow::Buttons {
                    buttons: key_actions,
                    selected: 0,
                });
            }
        }
        // The password's own **actions** stand under the password, and only
        // there: *Show*, *Copy* and *Forget* are about that one row. The
        // **store's** note — why the store could not answer — stands beside the
        // row it explains.
        if field.key == crate::session_sheet::PASSWORD {
            if let Some(note) = panel.store_note() {
                rows.push(ModalRow::Text(note));
            }
        }
        // *Remember the password* stands directly under the password, and the
        // password's actions follow it: they are about the password row above.
        if field.key == crate::session_sheet::AUTH_REMEMBER {
            let actions: Vec<ModalButton> = panel
                .action_buttons()
                .into_iter()
                .filter(|b| {
                    !KEY_ACTIONS.contains(&b.key.as_str())
                        && !HOST_ACTIONS.contains(&b.key.as_str())
                })
                .map(ModalButton::compact)
                .collect();
            if !actions.is_empty() {
                rows.push(ModalRow::Buttons {
                    buttons: actions,
                    selected: 0,
                });
            }
        }
        if field.key == crate::session_sheet::STARTUP_MACRO {
            // The help sits **under its control** and says the one thing the
            // row's own value cannot: when the macro runs.
            rows.push(ModalRow::Help(tr!("session-sheet.startup-macro-help")));
        }
        if field.key == crate::session_sheet::NOTE {
            rows.push(ModalRow::Help(tr!("session-sheet.note-help")));
        }
        if field.key == crate::session_sheet::IDENTITY_FILE {
            if let Some(name) = sheet.identity_hint() {
                rows.push(ModalRow::Status {
                    text: tr!("session-sheet.identity-private-used", "name" => name),
                    tone: crate::modal::Tone::Plain,
                });
            }
        }
        if let Some(message) = sheet.message_of(field.key) {
            rows.push(ModalRow::Status {
                text: message.text(field.key),
                tone: match message {
                    crate::settings_page::RowMessage::Clamped { .. } => crate::modal::Tone::Warning,
                    crate::settings_page::RowMessage::Refused { .. } => crate::modal::Tone::Error,
                },
            });
        }
    }

    /// The password field changed to `shown`. Untouched, it shows the mask (or the
    /// revealed value); text typed after the mask replaces the stored password, and
    /// a typed value is pending until Save. The *Confirm password* row appears
    /// under the field while a value is pending.
    fn sync_password_field(&mut self, row: usize, shown: &str) {
        use crate::session_sheet::PASSWORD;
        let placeholder = self.password_placeholder();
        let revealed = self
            .host_panel
            .as_ref()
            .and_then(|panel| panel.revealed_secret())
            .map(|secret| secret.expose().to_string());
        // What the person typed: nothing when the field still shows what it was
        // given, the tail after the mask when they typed after it, else the text.
        let typed: Option<String> =
            if shown == placeholder || revealed.as_deref() == Some(shown) || shown.is_empty() {
                None
            } else if !placeholder.is_empty() && shown.starts_with(&placeholder) {
                Some(shown[placeholder.len()..].to_string())
            } else if !placeholder.is_empty() && placeholder.starts_with(shown) {
                None
            } else {
                Some(shown.to_string())
            };
        let settings = self.settings.clone();
        if let Some(sheet) = self.session_sheet.as_mut() {
            let fields = sheet.current_fields(&settings);
            match &typed {
                Some(text) => {
                    sheet.edit(&fields, PASSWORD, text);
                }
                None => {
                    sheet.unpending(PASSWORD);
                }
            }
        }
        // The field itself shows the typed text, or the mask again.
        let show = typed.clone().unwrap_or(placeholder);
        let pending = typed.is_some();
        let confirm = self
            .session_sheet
            .as_ref()
            .map(|sheet| sheet.password_confirm().to_string())
            .unwrap_or_default();
        if let Some(modal) = self.modal.as_mut() {
            if let Some(crate::modal::ModalRow::Input { field, .. }) = modal.rows.get_mut(row) {
                if field.value() != show {
                    field.set_text(&show);
                }
            }
            let has_confirm = matches!(
                modal.rows.get(row + 1),
                Some(crate::modal::ModalRow::Input { key, .. })
                    if key == crate::session_sheet::PASSWORD_CONFIRM
            );
            if pending && !has_confirm {
                modal.rows.insert(
                    row + 1,
                    crate::modal::ModalRow::Input {
                        key: crate::session_sheet::PASSWORD_CONFIRM.to_string(),
                        label: tr!("session-sheet.password-confirm"),
                        field: crate::field::Field::with_text(&confirm).masked(true),
                    },
                );
            } else if !pending && has_confirm {
                modal.rows.remove(row + 1);
                if matches!(
                    modal.rows.get(row + 1),
                    Some(crate::modal::ModalRow::Status { .. })
                ) {
                    modal.rows.remove(row + 1);
                }
            }
        }
    }

    /// The text a saved password's untouched field shows: one bullet per grapheme
    /// (the mask, never the value), or nothing when no password is saved.
    fn password_placeholder(&self) -> String {
        match self.host_panel.as_ref() {
            Some(panel) if panel.password_graphemes() > 0 => panel.password_mask(),
            _ => String::new(),
        }
    }

    /// The password **field**: a masked input. Untouched it shows the mask of the
    /// saved password (or the revealed value while *Show* is on); typing replaces
    /// the stored password, and a typed value is pending until Save.
    fn password_input_row(
        &self,
        field: &crate::session_sheet::SessionField,
    ) -> crate::modal::ModalRow {
        let typed = self
            .session_sheet
            .as_ref()
            .and_then(|sheet| sheet.pending().get(crate::session_sheet::PASSWORD).cloned());
        let revealed = self
            .host_panel
            .as_ref()
            .and_then(|panel| panel.revealed_secret());
        // While *Show* is on (and nothing is typed) the row is the read-only secret
        // row, so every projection still says the mask and only the painter draws the
        // value; *Hide* brings the editable field back.
        if let (None, Some(secret)) = (&typed, &revealed) {
            return crate::modal::ModalRow::Secret {
                key: field.key.to_string(),
                label: field.label.clone(),
                hidden: self.password_placeholder(),
                revealed: Some(secret.clone()),
            };
        }
        let text = typed.unwrap_or_else(|| self.password_placeholder());
        crate::modal::ModalRow::Input {
            key: field.key.to_string(),
            label: field.label.clone(),
            field: crate::field::Field::with_text(&text).masked(true),
        }
    }

    /// One **field** of the sheet, as a row.
    ///
    /// The value a person sees is the **pending** one when there is one and the
    /// saved one otherwise ([`crate::session_sheet::SessionSheet::value_of`]),
    /// and a field nobody may change is drawn, never edited.
    /// The words a combo's `choice` is shown as: the label the editable select
    /// and the read-only row share.
    fn combo_choice_label(&self, key: &str, choice: &str) -> String {
        match (key, choice) {
            (crate::session_sheet::AUTH_MODE, _) => {
                crate::setting_labels::value_label("ssh.password_policy", choice)
            }
            (crate::session_sheet::SFTP_MODE, "auto") => tr!("session-sheet.sftp-mode-auto"),
            (crate::session_sheet::SFTP_MODE, "sftp") => tr!("session-sheet.sftp-mode-sftp"),
            (crate::session_sheet::SFTP_MODE, "scp") => tr!("session-sheet.sftp-mode-scp"),
            (crate::session_sheet::STRICT_HOST_KEY_CHECKING, choice) => {
                self.host_key_choice_label(choice)
            }
            _ => choice.to_string(),
        }
    }

    pub(crate) fn sheet_field_row(
        &self,
        field: &crate::session_sheet::SessionField,
        fields: &[crate::session_sheet::SessionField],
    ) -> crate::modal::ModalRow {
        use crate::modal::ModalRow;
        use crate::session_sheet::FieldKind;

        let sheet = self.session_sheet.as_ref();
        let value = sheet
            .and_then(|sheet| sheet.value_of(fields, field.key))
            .unwrap_or(field.value.as_str())
            .to_string();

        // A **secret** is one row that is never the value: the mask is one
        // bullet per **grapheme** of the saved password, so
        // revealing it does not resize the sheet and the sheet's own foot
        // never goes out of view.
        // A host that lives only in the ssh config has no password to hold
        // either: the row says so instead of showing an empty field.
        let config_only = sheet.is_some_and(|sheet| {
            sheet
                .notice()
                .is_some_and(|notice| notice.action().is_some())
        });
        if field.secret && field.editable && !config_only {
            return self.password_input_row(field);
        }

        // A **link** is a place to go, not a value to
        // write: it names the place where the program's own settings live,
        // words): it names the place where the program's own settings live,
        // so the sheet does not become a second editor of the same facts. The row carries the **destination** and the
        // words that name it — and the words are **drawn as a link** and
        // **followed** when the person presses `Enter` or clicks them: a word
        // that names a place and cannot be followed is a sentence that looks
        // like a door.
        if field.kind == FieldKind::Link {
            return ModalRow::Link {
                key: value,
                label: field.label.clone(),
            };
        }

        // A field nobody may change is **drawn**, never edited: a row a person cannot change is a row they did not
        // change, and a control that looks editable and is not is a control
        // that lies. The **Keys** tab's rows, a config-only host's
        // attributes and the read-only part of a host's auth are all here.
        //
        // The drawn pair is a **labelled** row: the field's label in the
        // sheet's label column and its value in the control column — one
        // `{:<18}`-padded sentence was glue the painter could not align with
        // the form's own columns.
        if !field.editable || field.secret {
            // Values are words, and an empty one says so: `true` is
            // Yes, a choice is the label the editable select shows.
            let shown = if field.secret {
                let mask = self.password_placeholder();
                if mask.is_empty() {
                    tr!("session-sheet.value-not-set")
                } else {
                    mask
                }
            } else if value.is_empty() {
                tr!("session-sheet.value-not-set")
            } else if field.kind == FieldKind::Checkbox {
                if value == "true" {
                    tr!("settings-value-word-yes")
                } else {
                    tr!("settings-value-word-no")
                }
            } else if field.kind == FieldKind::Combo && field.choices.contains(&value.as_str()) {
                self.combo_choice_label(field.key, &value)
            } else {
                value
            };
            return ModalRow::Labelled {
                label: field.label.clone(),
                value: shown,
            };
        }

        // The **Startup macro** row is a **choice**, never a name to type: the
        // fixed set is the macros this machine has, and a name spelled wrong is a
        // host that connects and runs nothing. The sheet's own `choices` carry the
        // *schema's* vocabulary, and this list is the machine's — so the window
        // builds the row here, where the macro directory lives.
        if field.key == crate::session_sheet::STARTUP_MACRO && field.editable {
            return self.startup_macro_row(field);
        }

        // **Syntax highlighting** is a fixed set too: the built-in definitions
        // and the user's own files that exist — the same list the pane's *Syntax
        // highlighting* submenu offers, so the two cannot differ.
        if field.key == crate::session_sheet::SYNTAX {
            let mut options: Vec<crate::modal::SelectOption> =
                crate::syntax::menu_items(&self.syntax_dir())
                    .into_iter()
                    .map(|item| crate::modal::SelectOption::new(item.name, item.label))
                    .collect();
            if !value.is_empty() && !options.iter().any(|option| option.value == value) {
                options.push(crate::modal::SelectOption::new(&value, value.clone()));
            }
            let selected = options
                .iter()
                .position(|option| option.value == value)
                .unwrap_or(0);
            return ModalRow::Select {
                key: field.key.to_string(),
                label: field.label.clone(),
                options,
                selected,
            };
        }

        match field.kind {
            FieldKind::Text if field.key == crate::session_sheet::TAGS => ModalRow::Tags {
                key: field.key.to_string(),
                label: field.label.clone(),
                tags: value
                    .split(',')
                    .map(str::trim)
                    .filter(|tag| !tag.is_empty())
                    .map(str::to_string)
                    .collect(),
                input: crate::field::Field::default(),
            },
            FieldKind::Text => ModalRow::Input {
                key: field.key.to_string(),
                label: field.label.clone(),
                field: crate::field::Field::with_text(&value),
            },
            // The note has no label column: the section header names it and the
            // field spans the content.
            FieldKind::Multiline => ModalRow::Input {
                key: field.key.to_string(),
                label: String::new(),
                field: crate::field::Field::with_text(&value).multiline(NOTE_ROWS),
            },
            FieldKind::Checkbox => ModalRow::Choice {
                key: field.key.to_string(),
                label: field.label.clone(),
                selected: value == "true",
            },
            FieldKind::Combo => {
                let options: Vec<crate::modal::SelectOption> = field
                    .choices
                    .iter()
                    .map(|choice| {
                        let choice = *choice;
                        crate::modal::SelectOption::new(
                            choice,
                            self.combo_choice_label(field.key, choice),
                        )
                    })
                    .collect();
                let selected = options
                    .iter()
                    .position(|option| option.value == value)
                    .unwrap_or(0);
                ModalRow::Select {
                    key: field.key.to_string(),
                    label: field.label.clone(),
                    options,
                    selected,
                }
            }
            // The link is drawn above; a kind that is neither a value nor a
            // link has no row of its own, and the labelled pair — the label
            // and the text — is the honest answer.
            FieldKind::Link => ModalRow::Labelled {
                label: field.label.clone(),
                value,
            },
        }
    }

    /// The words of one *Host key checking* choice.
    ///
    /// *Inherit* names the SSH config's own word, so the person sees what
    /// "from the config" means for this host before choosing it.
    fn host_key_choice_label(&self, choice: &str) -> String {
        match choice {
            "ask" => tr!("session-sheet.host-key-checking-ask"),
            "accept-new" => tr!("session-sheet.host-key-checking-accept-new"),
            "yes" => tr!("session-sheet.host-key-checking-yes"),
            "no" => tr!("session-sheet.host-key-checking-no"),
            _ => {
                let word = self
                    .session_sheet
                    .as_ref()
                    .and_then(|sheet| sheet.host().inherited_host_key_checking.clone())
                    .unwrap_or_else(|| "ask".to_string());
                tr!("session-sheet.host-key-checking-inherit", "word" => &word)
            }
        }
    }

    /// The sheet's **section**, copied out of the panel's navigation list.
    ///
    /// The list's row is rebuilt from the model, so this copy is a no-op unless
    /// the row's selection was moved by something other than the sheet itself.
    pub(crate) fn sync_sheet_tab(&mut self) {
        let tab = self.modal.as_ref().and_then(|modal| {
            modal.rows.iter().find_map(|row| match row {
                crate::modal::ModalRow::Nav { items, selected } => crate::session_sheet::Tab::ALL
                    .get((*selected).min(items.len().saturating_sub(1)))
                    .copied(),
                _ => None,
            })
        });
        let Some(tab) = tab else {
            return;
        };
        let moved = match self.session_sheet.as_ref() {
            Some(sheet) => sheet.tab() != tab,
            None => false,
        };
        if !moved {
            return;
        }
        if let Some(sheet) = self.session_sheet.as_mut() {
            sheet.select(tab);
        }
        // The rows are the tab's fields: the new tab's rows are drawn.
        self.rebuild_host_panel_on_the_strip();
    }

    /// The sheet's **link** is followed: the sheet goes and the place it named
    /// opens.
    ///
    /// ## What goes with the sheet
    ///
    /// The **pending values**: a link is a place to go, and the person did not
    /// ask to write anything — so the sheet closes the way it closes when it
    /// is dismissed, and the values that were not written go with it. The
    /// sheet can be opened again, and the files are as they were.
    ///
    /// ## Why the destination is a **name**
    ///
    /// Because a destination the window does not know is a destination it
    /// cannot open, and a link that answers nothing is a link that lies. The
    /// model's own name for the place is the contract, and this is the one
    /// place that reads it.
    pub(crate) fn follow_sheet_link(&mut self, destination: &str) -> bool {
        match destination {
            crate::session_sheet::SETTINGS_TERMINAL => {
                self.close_modal();
                self.show_settings_page_section(emuterra_session::sections::TERMINAL)
            }
            // The **Keys** tab's link: the shortcuts are the program's one, and
            // they are edited in the Keybindings panel — so the sheet goes and
            // the panel opens, the same way the Terminal tab's link goes to
            // the Settings page.
            crate::session_sheet::KEYBINDINGS => {
                self.close_modal();
                self.open_keybindings_page()
            }
            _ => false,
        }
    }

    /// The sheet's **pending value** of one row, copied out of the panel.
    ///
    /// The **model** is the truth: the pending map is what a commit writes,
    /// and the panel is where the person types. So a value is copied **when
    /// the person changed it** — and the window knows when that is, because it
    /// knows the key. A copy on **every** key would take a pending value the
    /// panel has not seen — a value made through another door — and drop it,
    /// and a sheet that loses a value on the way to the foot loses work.
    ///
    /// `changed` is **what the door did**, and the row's own kind says
    /// whether that is a change of *its* value: a text field changes when
    /// text is typed, a checkbox when it is turned, a select when its choice
    /// is stepped. A click on a text field puts the caret in it and changes
    /// nothing, and a door that changes nothing copies nothing.
    pub(crate) fn sync_sheet_value(&mut self, row_index: usize, changed: SheetChange) {
        let row = row_index;
        let TerminalApp {
            session_sheet,
            modal,
            settings,
            ..
        } = self;
        let Some(sheet) = session_sheet.as_mut() else {
            return;
        };
        let Some(modal) = modal.as_ref() else {
            return;
        };
        let Some(row) = modal.rows.get(row) else {
            return;
        };
        let (field_key, value) = match row {
            crate::modal::ModalRow::Input { key, field, .. } => {
                if changed != SheetChange::Text {
                    return;
                }
                if key == crate::session_sheet::PASSWORD_CONFIRM {
                    sheet.set_password_confirm(field.value());
                    sheet.unsay(crate::session_sheet::PASSWORD_CONFIRM);
                    return;
                }
                if key == crate::session_sheet::PASSWORD {
                    let shown = field.value().to_string();
                    self.sync_password_field(row_index, &shown);
                    return;
                }
                (key.clone(), field.value().to_string())
            }
            crate::modal::ModalRow::Tags {
                key, tags, input, ..
            } => {
                if changed != SheetChange::Text {
                    return;
                }
                let mut value = tags.join(", ");
                let pending = input.value().trim();
                if !pending.is_empty() {
                    if !value.is_empty() {
                        value.push_str(", ");
                    }
                    value.push_str(pending);
                }
                (key.clone(), value)
            }
            crate::modal::ModalRow::Choice { key, selected, .. }
            | crate::modal::ModalRow::ChoiceColumn { key, selected, .. } => {
                if changed != SheetChange::Toggle {
                    return;
                }
                (key.clone(), selected.to_string())
            }
            crate::modal::ModalRow::Select {
                key,
                options,
                selected,
                ..
            } => {
                if changed != SheetChange::Step {
                    return;
                }
                (
                    key.clone(),
                    options
                        .get(*selected)
                        .map(|option| option.value.clone())
                        .unwrap_or_default(),
                )
            }
            _ => return,
        };
        let fields = sheet.current_fields(settings);
        let Some(field) = fields.iter().find(|field| field.key == field_key) else {
            return;
        };
        if !field.editable {
            return;
        }
        let is_identity = field_key == crate::session_sheet::IDENTITY_FILE;
        let state_before = (
            sheet.identity_hint().is_some(),
            sheet.message_of(&field_key).is_some(),
        );
        sheet.edit(&fields, &field_key, &value);
        let state_after = (
            sheet.identity_hint().is_some(),
            sheet.message_of(&field_key).is_some(),
        );
        // A picked `.pub` path became its private sibling: the row shows that.
        if is_identity {
            let shown = sheet
                .value_of(&fields, &field_key)
                .unwrap_or_default()
                .to_string();
            if shown != value {
                for row in self.modal.iter_mut().flat_map(|m| m.rows.iter_mut()) {
                    if let crate::modal::ModalRow::Input { key, field, .. } = row {
                        if *key == field_key {
                            field.set_text(&shown);
                        }
                    }
                }
            }
        }
        // The footer's count follows the pending map the edit just changed.
        let status = self.sheet_footer_status();
        let summary = self.legacy_summary();
        if let Some(modal) = self.modal.as_mut() {
            modal.footer_status = status;
            for row in modal.rows.iter_mut() {
                if let crate::modal::ModalRow::Expander {
                    key, summary: s, ..
                } = row
                {
                    if key == crate::session_sheet::LEGACY_ALGORITHMS {
                        *s = summary.clone();
                    }
                }
            }
        }
        // The hint or the error under the *Key file* row appeared or went.
        if is_identity && state_before != state_after {
            self.rebuild_host_panel();
            self.request_redraw();
        }
    }

    /// A click on item `index` of the panel's navigation list shows that
    /// section. `false` when the row is not the open sheet's list, so the caller
    /// goes on with the click as any other list's.
    pub fn sheet_nav_click(&mut self, row: usize, index: usize) -> bool {
        let is_nav = self.sheet_is_on_screen()
            && matches!(
                self.modal.as_ref().and_then(|modal| modal.rows.get(row)),
                Some(crate::modal::ModalRow::Nav { .. })
            );
        if is_nav {
            self.sheet_show_tab(index);
        }
        is_nav
    }

    /// The sheet shows the tab at `index` — the **pointer's** door to the
    /// chord's answer.
    pub(crate) fn sheet_show_tab(&mut self, index: usize) {
        let Some(tab) = crate::session_sheet::Tab::ALL.get(index).copied() else {
            return;
        };
        let Some(sheet) = self.session_sheet.as_mut() else {
            return;
        };
        if sheet.tab() == tab {
            return;
        }
        sheet.select(tab);
        self.rebuild_host_panel_on_the_strip();
    }

    /// The chord that moves the **sheet's** tab, if the key is it.
    ///
    /// `Ctrl`+`Tab` and `Ctrl`+`Shift`+`Tab` are the **window's** cycle
    /// chords, and the open panel owns them while it is open: a sheet whose
    /// `Ctrl`+`Tab` also moved the window's session would change **two**
    /// things with one key — and the window's cycle is what the person gets
    /// back when the panel is closed. `Ctrl`+`PageUp` / `Ctrl`+`PageDown`
    /// are the **Windows dialog** chord for the same cycle — the
    /// previous/next part — and the open panel owns them the same way, for
    /// the same reason. The strip's arrows answer to the same rule.
    pub(crate) fn sheet_tab_chord(key: Key) -> Option<i32> {
        if !key.ctrl || key.alt {
            return None;
        }
        match key.code {
            KeyCode::Tab => Some(if key.shift { -1 } else { 1 }),
            KeyCode::PageUp => Some(-1),
            KeyCode::PageDown => Some(1),
            _ => None,
        }
    }

    /// The sheet's **tab** moves by `delta`.
    ///
    /// The chord's own rule is the **window's** cycle rule: it **wraps**. A
    /// person who pressed `Ctrl`+`Tab` to leave the last tab expects to be
    /// at the first one, and the sheet's strip is not a place where the
    /// chord stops at the ends.
    pub(crate) fn sheet_move_tab(&mut self, delta: i32) {
        let tabs = crate::session_sheet::Tab::ALL;
        let next = {
            let Some(sheet) = self.session_sheet.as_ref() else {
                return;
            };
            let current = tabs.iter().position(|tab| *tab == sheet.tab()).unwrap_or(0) as i32;
            let len = tabs.len() as i32;
            (((current + delta) % len) + len) % len
        };
        if let Some(sheet) = self.session_sheet.as_mut() {
            sheet.select(tabs[next as usize]);
        }
        self.rebuild_host_panel_on_the_strip();
    }

    /// Whether the **sheet** is the panel on the screen right now.
    ///
    /// The sheet's model and the panel's own **change form** are two panels:
    /// the form is open while the model waits, and the model's tab is not
    /// what is on the screen then.
    pub(crate) fn sheet_is_on_screen(&self) -> bool {
        self.session_sheet.is_some()
            && !self
                .host_panel
                .as_ref()
                .is_some_and(crate::host_details_dialog::HostPanel::is_changing)
    }

    // --- the session sheet's transaction
    // --------------------------------------------------
    //
    // The sheet is a **form** and these are its foot buttons. The rules live in
    // `session_sheet.rs` — the plan takes the pending values apart, each writer
    // gets its own write — and the window asks: the bookmark file
    // through the **store** (`replace_bookmark`, the alias and the edits one
    // bookmark in one locked edit), the settings through **one**
    // `Settings::update_many`, and the typed password through the **panel's**
    // store, under the key the files hold after the commit. The
    // sheet says which it wrote.

    /// The sheet's state, if it is open.
    pub fn session_sheet(&self) -> Option<&crate::session_sheet::SessionSheet> {
        self.session_sheet.as_ref()
    }

    /// The **tab** the session sheet shows, by name.
    ///
    /// The sheet is a modal over the grid, so its tab is the one thing about
    /// it that the modal's **rows** do not say: the rows say what the shown
    /// tab holds, and this says which tab it is. It is `None` when no sheet is
    /// open, and the name is the tab's own — the word the painter draws.
    pub fn session_sheet_tab(&self) -> Option<String> {
        self.session_sheet.as_ref().map(|sheet| sheet.tab().title())
    }

    /// The sheet's state for **editing**, if it is open.
    pub fn session_sheet_mut(&mut self) -> Option<&mut crate::session_sheet::SessionSheet> {
        self.session_sheet.as_mut()
    }

    /// **Save** — the pending fields are written in the two file writes and the
    /// store's write; the window closes the sheet when nothing is left pending.
    pub fn session_sheet_commit(&mut self) -> bool {
        self.write_session_sheet()
    }

    /// **Cancel** — the pending values are dropped and **nothing is written**.
    ///
    /// The rows' messages go with the values they answer (the same rule
    /// [`Self::settings_cancel`] keeps), and the sheet's `wrote` record stays —
    /// it is about what the files hold, and what holds is not undone. Whether
    /// there was a transaction to cancel.
    pub fn session_sheet_cancel(&mut self) -> bool {
        let had_something = {
            let Some(sheet) = self.session_sheet.as_mut() else {
                return false;
            };
            let had = sheet.has_pending() || sheet.has_messages();
            sheet.cancel();
            had
        };
        if had_something {
            self.request_redraw();
        }
        had_something
    }

    /// The one write of the sheet's transaction: the plan, then the writers.
    ///
    /// ## The writes, in their order
    ///
    /// The commit is **two writes in two files** plus the
    /// credential store, and the sheet says which:
    ///
    /// 1. the **settings file** — `Settings::update_many`, one batch, the
    ///    empty batch today: no sheet field is a schema key yet, and the
    ///    machinery is the page's, unchanged (so a key that arrives later
    ///    needs no new writer);
    /// 2. the **bookmark file** — `BookmarkStore::replace_bookmark`, the
    ///    alias and the parsed edits as **one** bookmark in **one** locked
    ///    edit: the store's refusal refuses the whole write,
    ///    and the file cannot be torn (the alias changed, the hostname did
    ///    not). The rule is the one `rename_bookmark` shares, so the shell's
    ///    `emt bookmark rename` cannot disagree;
    /// 3. the **files' truth** — the sheet adopts the re-derived details, and
    ///    the **panel** follows (the details, the alias, and the key the
    ///    password is written under);
    /// 4. the **credential store** — the panel's
    ///    [`HostPanel::sheet_commit_password`], under the key step 3
    ///    re-minted, so the password belongs to the address the file holds
    ///    **after** the commit.
    ///
    /// ## What the sheet is told
    ///
    /// A written key **loses** its pending value and its row message; a
    /// refused key **keeps** both. When the
    /// bookmark write succeeded the sheet re-reads the host from the files —
    /// the window re-derives the details the same way
    /// [`Self::open_host_details`] does — adopts them, and records where it
    /// wrote.
    ///
    /// ## The borrows
    ///
    /// The plan is taken from the sheet **once** (owned); the writes then
    /// touch disjoint fields (`session_sheet`, `host_panel`, `settings`,
    /// `settings_path`, `host_source`) and no `self.` **method** runs while a
    /// field borrow is live — the adoption and the password write are the
    /// places the two fields' borrows are taken, and each is given everything
    /// then.
    ///
    /// [`Self::settings_cancel`]: Self::settings_cancel
    ///
    /// [`HostPanel::sheet_commit_password`]: crate::host_details_dialog::HostPanel::sheet_commit_password
    /// [`Self::open_host_details`]: Self::open_host_details
    /// The **Startup macro** row: *None*, every macro this machine has, and the
    /// one the bookmark already names.
    ///
    /// The name the bookmark holds stays in the list **even when its file is
    /// gone**, labelled as such: a row that dropped it would silently change what
    /// the host runs the moment the person pressed OK on some other row, and a
    /// person who cannot see the value a field holds cannot agree to change it.
    pub(crate) fn startup_macro_row(
        &self,
        field: &crate::session_sheet::SessionField,
    ) -> crate::modal::ModalRow {
        use crate::modal::{ModalRow, SelectOption};
        let mut options = vec![SelectOption {
            value: String::new(),
            label: tr!("session-sheet.startup-macro-none"),
        }];
        for name in self.startup_macro_names() {
            options.push(SelectOption {
                value: name.clone(),
                label: name,
            });
        }
        if !field.value.is_empty() && !options.iter().any(|option| option.value == field.value) {
            options.push(SelectOption {
                value: field.value.clone(),
                label: format!(
                    "{} ({})",
                    field.value,
                    tr!("session-sheet.startup-macro-missing")
                ),
            });
        }
        ModalRow::select(
            crate::session_sheet::STARTUP_MACRO,
            &field.label,
            options,
            &field.value,
        )
        // The list always has *None*, so the select always has a value to hand
        // back; the fall-through is for a name that somehow is not in the options
        // it was just built with, and it says so in the row instead of hiding it
        // — as a **labelled** pair, the label and the reason.
        .unwrap_or_else(|why| ModalRow::Labelled {
            label: field.label.clone(),
            value: why.to_string(),
        })
    }

    /// The host's **startup macro**, as the name the row shows.
    ///
    /// Three answers, not two. No blob is [`StartupMacro::None`]; a blob that
    /// opens is the name inside it; a blob this machine **cannot** open is
    /// [`StartupMacro::Sealed`] — and the row is read-only in that state, because
    /// a row that showed *None* for a macro it could not read would let a press of
    /// **OK** wipe a macro the person never chose to remove.
    pub(crate) fn startup_macro_state(
        &self,
        bookmark: Option<&emuterra_session::bookmarks::Bookmark>,
    ) -> crate::session_sheet::StartupMacro {
        use crate::session_sheet::StartupMacro;
        let Some(blob) = bookmark.and_then(|b| b.startup_macro.clone()) else {
            return StartupMacro::None;
        };
        let Some(store) = self.credential_store() else {
            return StartupMacro::Sealed;
        };
        match emuterra_core::macro_seal::open(&blob, store.as_ref()) {
            Ok(macro_) => StartupMacro::Named(macro_.name),
            Err(_) => StartupMacro::Sealed,
        }
    }

    /// The macro **names** this machine has, for the row's choices.
    ///
    /// An empty list is not an error: a machine that has never recorded a macro
    /// has one honest choice, *None*, and the row says so under itself rather than
    /// offering a list of one and a person wondering where their macros went.
    pub(crate) fn startup_macro_names(&self) -> Vec<String> {
        self.macro_store()
            .and_then(|store| store.list().ok())
            .unwrap_or_default()
    }

    /// The **name** the row holds, sealed into the blob the connect opens.
    ///
    /// `None` is the *None* choice — it clears the field. A name is read from the
    /// macro directory and sealed with the installation key, which is the **same**
    /// seal `open_startup_macro` opens at the connect; storing the steps in the
    /// clear would put a macro that types a password into a terminal in a
    /// plain-text file. The window is the only place that can do this: the
    /// directory and the credential store are both handed to it by its caller, and
    /// the sheet holds neither.
    pub(crate) fn seal_startup_macro(&self, name: &str) -> Result<Option<String>, String> {
        if name.is_empty() {
            return Ok(None);
        }
        let Some(store) = self.macro_store() else {
            return Err(tr!("status.host-manager-unavailable").to_string());
        };
        let macro_ = store.load(name).map_err(|e| e.to_string())?;
        let Some(secrets) = self.credential_store() else {
            return Err(tr!("status.startup-macro-no-credentials", "name" => name).to_string());
        };
        emuterra_core::macro_seal::seal(&macro_, secrets.as_ref())
            .map(Some)
            .map_err(|e| e.to_string())
    }

    pub(crate) fn write_session_sheet(&mut self) -> bool {
        use crate::session_sheet::{ALIAS, PASSWORD};
        use crate::settings_page::RowMessage;
        use emuterra_session::bookmarks::Bookmark;

        // --- the plan, from the sheet, once --------------------------------
        let Some(mut plan) = self.session_sheet.as_ref().map(|sheet| sheet.commit_plan()) else {
            return false;
        };
        if plan.is_empty() {
            return false;
        }
        // A typed password has to match its confirmation: a mismatch refuses the
        // whole Save and says so under the confirm row.
        if plan.password.is_some()
            && !self
                .session_sheet
                .as_ref()
                .is_some_and(|sheet| sheet.password_confirmed())
        {
            if let Some(sheet) = self.session_sheet.as_mut() {
                sheet.say(
                    crate::session_sheet::PASSWORD_CONFIRM,
                    RowMessage::Refused {
                        reason: tr!("host-details-dialog.passwords-differ"),
                    },
                );
            }
            return false;
        }
        // The plan's own judgements speak at the rows first: a value the mode's
        // one judgement or the name rule or the parse refused, or a clamp.
        let mut messages: Vec<(String, RowMessage)> = plan
            .messages
            .iter()
            .map(|(key, message)| ((*key).to_string(), message.clone()))
            .collect();
        // The **startup macro's** row holds a *name*; the bookmark holds the
        // sealed blob. Sealing is the window's work — it has the macro directory
        // and the installation key, and the sheet has neither — so the name is
        // turned into the blob here, before the bookmark is handed to the store.
        //
        // A name with no macro behind it, a store that cannot be read, a seal that
        // refuses: all three are **one row's** refusal, said at that row, while the
        // rest of the commit still writes. That is the sheet's own rule for every
        // refused key; the startup macro is not allowed to be the one key that
        // either silently writes nothing or takes the whole OK down with it.
        if plan
            .edits
            .iter()
            .any(|edit| edit.key == crate::session_sheet::STARTUP_MACRO)
        {
            use crate::session_sheet::AttrValue;
            let mut kept = Vec::with_capacity(plan.edits.len());
            for edit in std::mem::take(&mut plan.edits) {
                let AttrValue::StartupMacroName(name) = &edit.value else {
                    kept.push(edit);
                    continue;
                };
                match self.seal_startup_macro(name) {
                    Ok(blob) => kept.push(crate::session_sheet::AttrEdit {
                        key: edit.key,
                        value: AttrValue::StartupMacro(blob),
                    }),
                    Err(why) => {
                        messages.push((edit.key.to_string(), RowMessage::Refused { reason: why }))
                    }
                }
            }
            plan.edits = kept;
        }
        // The alias the sheet was opened for, for the re-read (a rename looks
        // the host up under the new name).
        let opened_alias = self
            .session_sheet
            .as_ref()
            .map(|sheet| sheet.host().alias.clone())
            .unwrap_or_default();

        let mut wrote = crate::session_sheet::Wrote::default();
        let mut note: Option<String> = None;
        let mut written_settings: Vec<String> = Vec::new();
        let mut bookmark_written: bool = false;
        let mut bookmark_after: Option<Bookmark> = None;
        // Whether the write **moved the address** the password lives under.
        let mut address_changed: bool = false;

        // --- 1. the settings file: one batch, the page's machinery ---------
        if !plan.pairs.is_empty() {
            match self.settings_path.clone() {
                Some(path) => {
                    let outcomes = match emuterra_session::Settings::update_many(&path, &plan.pairs)
                    {
                        Ok(outcomes) => outcomes,
                        Err(why) => {
                            // A key nobody's schema has aborts the batch
                            // **before** any touch of the disk (the page's
                            // rule): every row says so, nothing was written.
                            for (key, _) in &plan.pairs {
                                messages.push((
                                    key.clone(),
                                    RowMessage::Refused {
                                        reason: why.to_string(),
                                    },
                                ));
                            }
                            Vec::new()
                        }
                    };
                    for ((key, value), outcome) in plan.pairs.iter().zip(outcomes) {
                        // The **one** rule for a batch's outcomes — the page's
                        // and the sheet's. The image moves to the value the
                        // file now holds — the **clamped** one — and the row
                        // names the number the person asked for.
                        let (shown, message) = settings_outcome(value, outcome);
                        if let Some(message) = message {
                            messages.push((key.clone(), message));
                        }
                        let Some(shown) = shown else {
                            // A refused key keeps its pending value and its
                            // row's sentence, and the others still land.
                            continue;
                        };
                        if let Err(why) = self.settings.set(key, &shown) {
                            messages.push((
                                key.clone(),
                                RowMessage::Refused {
                                    reason: why.to_string(),
                                },
                            ));
                        } else {
                            written_settings.push(key.clone());
                        }
                    }
                }
                None => {
                    for (key, _) in &plan.pairs {
                        messages.push((
                            key.clone(),
                            RowMessage::Refused {
                                reason: tr!("status.settings-store-missing").to_string(),
                            },
                        ));
                    }
                }
            }
            wrote.settings = written_settings.clone();
        }

        // --- 2. the bookmark file: the store's writer -----------------------
        if !plan.edits.is_empty() || plan.rename.is_some() {
            let Some(bookmark) = self
                .session_sheet
                .as_ref()
                .and_then(|sheet| sheet.bookmark().cloned())
            else {
                // A host with no bookmark writes **nothing** for its
                // attributes, so there are no edits in the plan
                // to begin with; the arm keeps the write honest rather than
                // trusting the parse.
                return false;
            };
            let Some(store) = self.bookmark_store() else {
                for edit in &plan.edits {
                    messages.push((
                        edit.key.to_string(),
                        RowMessage::Refused {
                            reason: tr!("status.bookmarks-store-missing").to_string(),
                        },
                    ));
                }
                return false;
            };
            // The write is **one** bookmark in **one** locked edit of the
            // store: the old bookmark with the sheet's parsed
            // edits and the new alias, handed to `replace_bookmark` — the rule
            // `rename_bookmark` shares, the same one the shell's `emt
            // bookmark rename` goes through. Two writes of the same commit
            // would be two transactions, and a failure between them would tear
            // the file (the alias changed, the hostname did not); the store's
            // one edit has no between, so the store's refusal — a taken name,
            // a bookmark that is not there, a lock, the file — refuses the
            // **whole** write: nothing is written, and every pending value
            // stays for the next OK. The store is handed the **edits**, not
            // the sheet's snapshot: the edits are applied to the bookmark **as
            // the file holds it now**, inside the lock — so a `emt
            // bookmark edit` that ran since the sheet opened is not taken away
            // by this commit. The **name** is the store's: it is the rule's,
            // and a caller cannot hand over a name the rule has not agreed to.
            let new_name = plan.rename.clone().unwrap_or_else(|| bookmark.name.clone());
            // Whether the write **moved the address** the password is stored
            // under: the bookmark's address before the write and the one after
            // it. The person is told, because the old
            // secret stays in the store and a store that holds a secret
            // nobody knows about is a secret waiting to be used by the wrong
            // host.
            let address_before = (
                bookmark.hostname.clone(),
                bookmark.port,
                bookmark.user.clone(),
            );
            let edits = &plan.edits;
            match store.replace_bookmark(&bookmark.name, &new_name, |slot| {
                for edit in edits {
                    edit.apply_to(slot);
                }
                Ok(())
            }) {
                Ok(all) => {
                    bookmark_written = true;
                    // The **rename is a write**: the alias is in the file, so
                    // the sheet must say so — the sentence names the file, the
                    // row loses its pending value and the sheet closes. A
                    // commit that renamed the host and said "wrote nothing"
                    // was a commit that wrote the file and did not say so.
                    wrote.attributes = plan.edit_keys();
                    if plan.rename.is_some() {
                        wrote.attributes.push(ALIAS);
                    }
                    // The file's own answer is the sheet's truth: the adopted
                    // bookmark is the one the store now holds, and not a copy
                    // the window might have guessed into being.
                    let final_name = plan.rename.clone().unwrap_or_else(|| bookmark.name.clone());
                    bookmark_after = all
                        .iter()
                        .find(|bookmark| bookmark.name == final_name)
                        .cloned();
                    // The row reads back the **name inside the blob the file holds
                    // now** — the store's own answer, taken into the sheet — rather
                    // than repeating the name the person asked for. The two differ
                    // when a sealed macro calls itself by another name inside the
                    // blob, and a row that showed the request instead of the result
                    // would be a row that lies about what it wrote.
                    let startup = self.startup_macro_state(bookmark_after.as_ref());
                    if let Some(sheet) = self.session_sheet.as_mut() {
                        sheet.set_startup_macro(startup);
                    }
                    // The **address** the file holds now, against the one it
                    // held before: a password written under the old address
                    // stays in the store, and the person is told.
                    if let Some(after) = &bookmark_after {
                        address_changed = address_before
                            != (after.hostname.clone(), after.port, after.user.clone());
                    }
                    wrote.address_changed = address_changed;
                    if bookmark_after.is_none() {
                        // The write said `Ok` and the entry is not there: the
                        // sheet is told, and keeps the state it had rather
                        // than adopting a nothing.
                        note = Some(tr!(
                            "status.bookmark-missing-after-write",
                            "name" => &final_name
                        ));
                    }
                }
                Err(why) => {
                    // The one write refused: a **taken** name is a value
                    // problem, and the alias row is where the fix happens;
                    // an I/O fact or a lock is a fact for the status strip —
                    // the values are not the problem. Nothing was written,
                    // so the pending values stay and the sheet says nothing
                    // about a write that did not happen.
                    if plan.rename.is_some() {
                        messages.push((
                            crate::session_sheet::ALIAS.to_string(),
                            RowMessage::Refused {
                                reason: why.to_string(),
                            },
                        ));
                    } else {
                        note = Some(why.to_string());
                    }
                }
            }
        }

        // --- 3. the files' truth: the panel and the sheet follow the commit ---------------------------------------------
        //
        // The sheet adopts the re-derived details — the window derives them
        // exactly the way [`Self::open_host_details`] does, from the files
        // **after** the write — and the **panel** follows too: its snapshot
        // (the details, the alias and the key the password is written under)
        // is re-minted from the same facts, so the three cannot disagree
        // about the host. The key is then the address the **file** holds —
        // the details' effective values with the sheet's written edits in
        // them — and not the panel's pre-commit snapshot.
        //
        // A write the store refused leaves both where they were: no adoption
        // invented from nothing, for the same rule the sheet keeps.
        //
        // [`Self::open_host_details`]: Self::open_host_details
        let mut adopted: Option<emuterra_core::host_details::HostDetails> = None;
        let mut adopted_bookmark: Option<Bookmark> = None;
        if let Some(bookmark) = bookmark_after.as_ref() {
            if let Some(mut source) = self.host_source.clone() {
                if source.agent.is_none() {
                    source.agent = emuterra_core::host_details::AgentSnapshot::read_blocking(
                        &emuterra_sshcore::AgentSource::Environment,
                    );
                }
                // The lookup is by the alias the **file** holds now — a rename
                // happened, and the host is under the new name.
                let lookup_alias = plan.rename.as_deref().unwrap_or(opened_alias.as_str());
                match emuterra_core::host_details::host_details(
                    lookup_alias,
                    &source.ssh_config,
                    &source.bookmarks,
                    source.store.as_ref(),
                    source.agent.as_ref(),
                ) {
                    Ok(details) => {
                        adopted = Some(details);
                        adopted_bookmark = Some(bookmark.clone());
                    }
                    Err(why) => note = Some(why.to_string()),
                }
            }
        }
        if let Some(details) = adopted {
            if let Some(panel) = self.host_panel.as_mut() {
                panel.adopt(details.clone());
            }
            if let Some(sheet) = self.session_sheet.as_mut() {
                sheet.adopt(details, adopted_bookmark);
            }
            // The panel's rows follow the snapshot (the same a button press
            // does): rows drawn from the old details would be the one place
            // the window still disagrees about the host.
            self.rebuild_host_panel();
            // The tree's rows follow too: a bookmark's own facts are its
            // badges, and a tree that waited for the file watcher would show
            // the old badge beside a sheet that already says the new value.
            self.refresh_tree();
        }
        // The **key** the password is written under is the address the sheet
        // holds **after** the commit: the file's own merged
        // bookmark's address, and **not** a re-read that can fail. A password
        // written under the **old** address is a password nobody can use, and
        // a re-read that fails is exactly when that would happen — so the key
        // is minted here, after the adoption, and the adoption does not touch
        // it.
        if let Some(after) = bookmark_after.as_ref() {
            if let Some(panel) = self.host_panel.as_mut() {
                panel.adopt_address(&after.hostname, after.port, &after.user);
            }
        }
        // --- 4. the credential store: the panel's writer, under the key the
        //        files hold now ---------------------------------------------
        if let Some(typed) = &plan.password {
            // The key the password is written under is the panel's — already
            // **re-minted** by the adoption above when the commit changed the
            // address: the password belongs to the address the
            // file holds **after** the commit, never to the panel's
            // pre-commit snapshot. A commit the bookmark file refused wrote
            // no address, so the effective one is unchanged and the old key
            // is the right one.
            let panel_ref = self.host_panel.as_mut();
            let sheet_ref = self.session_sheet.as_mut();
            match (panel_ref, sheet_ref) {
                (Some(panel), Some(sheet)) => {
                    if typed.expose().is_empty() {
                        messages.push((
                            crate::session_sheet::PASSWORD.to_string(),
                            RowMessage::Refused {
                                reason: emuterra_session::tr!(
                                    crate::host_details_dialog::EMPTY_PASSWORD
                                ),
                            },
                        ));
                    } else {
                        match panel.sheet_commit_password(sheet, typed) {
                            Ok(()) => wrote.password = true,
                            Err(why) => note = Some(why.to_string()),
                        }
                    }
                }
                (None, Some(_)) => {
                    // A sheet is opened **with** the panel, so a missing
                    // counterpart is the close race's edge and not a design:
                    // the strip says what did not happen, and the pending
                    // value stays so it is not lost.
                    note = Some(tr!("status.password-not-committed").to_string());
                }
                _ => {}
            }
        }

        // --- the sheet's own verdict: rows, the sentence --------------------
        let wrote_anything =
            !wrote.settings.is_empty() || !wrote.attributes.is_empty() || wrote.password;
        if let Some(sheet) = self.session_sheet.as_mut() {
            // The **written** keys lose their pending value and their earlier
            // sentence **first**, and the messages are said after: a value the
            // schema **clamped** is written **and** its row says what was
            // asked for (the page's rule), and saying the message first and
            // clearing it after erased it.
            for key in &written_settings {
                sheet.unpending(key);
                sheet.unsay(key);
            }
            for (key, message) in &messages {
                sheet.say(key, message.clone());
            }
            if bookmark_written {
                for key in &wrote.attributes {
                    sheet.unpending(key);
                    sheet.unsay(key);
                }
                if plan.rename.is_some() {
                    // The alias went with the **one** write: it
                    // is no longer an edit, and its row loses any earlier
                    // sentence about it.
                    sheet.unpending(ALIAS);
                    sheet.unsay(ALIAS);
                }
            }
            if wrote.password {
                sheet.unpending(PASSWORD);
                sheet.unsay(PASSWORD);
            }
            if wrote_anything {
                sheet.record_wrote(wrote.clone());
            }
        }
        if !written_settings.is_empty() {
            // The write's side effects are the one rule both writers share,
            // the page's (`after_settings_write` wants borrowed keys).
            self.after_settings_write(
                &written_settings
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
            );
        }
        if let Some(why) = note {
            self.note = why;
        } else if wrote_anything {
            // The sheet says which it wrote, and the strip carries it too.
            self.note = self
                .session_sheet
                .as_ref()
                .and_then(|sheet| sheet.wrote())
                .map(|wrote| wrote.sentence())
                .unwrap_or_default();
        }
        if wrote_anything || !messages.is_empty() {
            self.request_redraw();
        }
        wrote_anything
    }

    /// Forgets the **saved password** of a host.
    ///
    /// It goes through the **host panel**, so the rule — the key the password
    /// is stored under, the store it is deleted from — is the panel's and not
    /// a second implementation of it. The host menu's *Forget password* row
    /// and the panel's *Forget* button are one operation with two doors.
    pub fn forget_password_of(&mut self, alias: &str) {
        if !self.open_host_details(alias) {
            return;
        }
        let Some(panel) = self.host_panel.as_mut() else {
            return;
        };
        match panel.forget() {
            Ok(()) => self.note = tr!("status.password-forgotten"),
            Err(why) => self.note = why.to_string(),
        }
        self.rebuild_host_panel();
    }
}

/// The panel's actions that belong to the **key file** row.
/// Visible lines of the note's field.
const NOTE_ROWS: usize = 14;

const KEY_ACTIONS: [&str; 3] = [
    crate::host_details_dialog::INSTALL,
    crate::host_details_dialog::ROTATE,
    crate::host_details_dialog::REMOTE_KEYS,
];

/// The panel's actions that belong to the **whole host**.
const HOST_ACTIONS: [&str; 1] = [crate::host_details_dialog::SAVE_AS_PRESET];
