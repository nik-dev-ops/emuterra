use super::*;

impl TerminalApp {
    /// Opens the **key-generation dialog**.
    pub fn open_keygen_dialog(&mut self) -> bool {
        let modal = crate::keygen_dialog::modal(&self.keygen_defaults);
        // The key generator is a centred **pop-up** and not a tab. Every
        // confirm and every short form is a pop-up; only the big surfaces
        // (Settings, Files, Help, Diagnostics, Commands, About, Home) are
        // tabs.
        self.open_modal(modal, crate::icons::dialog_icon("dialog.keygen"));
        true
    }

    /// The **values** the key-generation panel starts with.
    ///
    /// The schema's own by default — and a caller that wants another file
    /// says so here, the way it says where the macros live.
    pub fn with_keygen_defaults(mut self, defaults: crate::keygen_dialog::Defaults) -> Self {
        self.keygen_defaults = defaults;
        self
    }

    /// Starts the panel on the kind of key `ssh.keygen_type` names. A file
    /// still named after the previous kind is renamed after the new one; a
    /// file with another name stays.
    pub(crate) fn follow_keygen_type(&mut self) {
        let kind = emuterra_session::hosts::keygen_type(&self.settings).to_string();
        let defaults = &mut self.keygen_defaults;
        let path = std::path::Path::new(&defaults.path);
        let usual = format!("id_{}", defaults.key_type);
        if path.file_name().is_some_and(|name| name == usual.as_str()) {
            let renamed = path.with_file_name(format!("id_{kind}"));
            defaults.path = renamed.to_string_lossy().into_owned();
        }
        defaults.key_type = kind;
    }

    pub(crate) fn keygen_dialog_is_open(&self) -> bool {
        self.modal
            .as_ref()
            .is_some_and(|m| m.title == tr!(crate::keygen_dialog::TITLE))
    }

    pub(crate) fn keygen_dialog_button(&mut self, button: &str, values: Vec<(String, String)>) {
        match button {
            crate::keygen_dialog::CANCEL => {
                // A generation that is **running**: the *Cancel* stops it and
                // nothing is written (QA5C). The panel stays open, so the
                // person can press *Generate* again.
                if let Some(worker) = self.keygen_worker.as_ref() {
                    worker.cancel();
                    self.note = tr!("status.keygen-cancelled").to_string();
                    self.request_redraw();
                    return;
                }
                self.close_modal();
            }
            crate::keygen_dialog::GENERATE => {
                if self.keygen_worker.is_some() {
                    self.note = tr!("status.keygen-already-running").to_string();
                    return;
                }
                let request = match crate::keygen_dialog::read(&values) {
                    Ok(request) => request,
                    Err(why) => {
                        self.note = why.to_string();
                        return;
                    }
                };
                // The generation runs on a **worker thread**: the window stays
                // responsive and the *Cancel* can be pressed while the key is
                // being made (QA5C).
                self.keygen_worker = Some(crate::keygen_dialog::KeygenWorker::start(request));
                self.note = tr!("status.keygen-started").to_string();
                self.request_redraw();
            }
            _ => {}
        }
    }

    /// Takes what the **key generation** said, and puts it on the screen.
    ///
    /// Called every frame, for the reason [`Self::drain_parallel`] gives: the
    /// worker reports through a channel and the window is the only thing that
    /// reads it.
    pub fn drain_keygen(&mut self) -> bool {
        let Some(worker) = self.keygen_worker.as_mut() else {
            return false;
        };
        let Some(outcome) = worker.drain() else {
            return false;
        };
        self.keygen_worker = None;
        match outcome {
            crate::keygen_dialog::KeygenOutcome::Written(pair) => {
                self.close_modal();
                self.note = crate::keygen_dialog::fingerprint_note(&pair);
                // The **fact**: the key was saved. The path is the pair's
                // own — the file that was written — and not the request's,
                // which is what was asked for.
                let path = pair.private_path.display().to_string();
                let text = emuterra_session::tr!("notice.key-saved", "path" => &path);
                self.raise_notice(crate::notice::NoticeKind::KeySaved, text);
            }
            crate::keygen_dialog::KeygenOutcome::Cancelled => {
                self.note = tr!("status.keygen-cancelled").to_string();
            }
            crate::keygen_dialog::KeygenOutcome::Failed(why) => self.note = why,
        }
        self.request_redraw();
        true
    }

    /// Whether a **key** is being made right now.
    pub fn keygen_is_running(&self) -> bool {
        self.keygen_worker.is_some()
    }
}
impl TerminalApp {
    // --- the keybindings page ----------------------------------
    //
    // The **rules** live in `crate::keybindings_page` where a test can reach
    // them, and the window asks: it opens the page, hands it the presses, and
    // rebuilds it when the settings changed. The same arrangement as the
    // other pages.

    /// How long a pending chord prefix waits for the press that completes it.
    ///
    /// `keyboard.chord_timeout_ms` — the schema's own key, read out of the
    /// image the window holds. The bounds are the schema's, and the clamp is
    /// the belt to that braces: a value the schema would have refused must not
    /// become a wait of an hour.
    pub(crate) fn chord_timeout(&self) -> std::time::Duration {
        let ms = self
            .settings
            .num_or_default("keyboard.chord_timeout_ms")
            .clamp(200.0, 5000.0);
        std::time::Duration::from_millis(ms as u64)
    }
}
impl TerminalApp {
    // --- the rotation --------------------------------------

    /// Starts the **rotation** of a host's key.
    ///
    /// The rotation runs on a **worker thread** and reports through a channel
    /// the window drains — the window is never touched by the worker.
    pub fn open_rotation(&mut self, alias: &str) -> bool {
        let Some(source) = self.rotation_source.clone() else {
            self.note = tr!("status.rotation-unavailable");
            return false;
        };
        // A run that was closed while it went on is shown again. A finished one
        // is shown once more for its own host.
        if let Some(state) = self.kept_rotation.take() {
            if !state.finished() || state.alias() == alias {
                let modal = state.modal();
                self.open_modal(modal, crate::icons::dialog_icon("dialog.key-run"));
                self.rotation = Some(state);
                return true;
            }
        }
        // **The form first**: what will happen — an install or a rotation,
        // decided by whether the host has a private key — and the key the host
        // gets by default, with a *Key* row that overrides it.
        let Some(facts) = crate::rotate_dialog::host_facts(alias, &source) else {
            self.note = tr!("status.alias-no-bookmark", "alias" => alias);
            return false;
        };
        let modal = crate::rotate_dialog::setup_modal(&facts);
        self.key_setup = Some(facts);
        // The rotation is a **floating panel**, not a page: the form is short
        // and a page gave it a whole tab and a whole band, and the panel is
        // **sized to its own rows** — so the form stands where the person
        // asked for it and takes the room its words need.
        self.open_modal(modal, crate::icons::dialog_icon("dialog.key-rotation"));
        true
    }

    /// **Browse…** on the key form: the OS's *Open* dialog, in the keys
    /// directory, off the event loop. One picker at a time (the upload's
    /// busy rule).
    pub(crate) fn browse_for_key(&mut self) {
        let Some(source) = self.rotation_source.clone() else {
            return;
        };
        // The **one** picker door: one picker at a time (the upload's busy
        // rule), and the pending answer is never thrown away.
        if !self.acquire_picker(
            crate::app::files::PickerAsk::KeyFile,
            crate::rotate_dialog::browse_request(&source),
        ) {
            self.set_key_status(
                tr!("sftp-picker.busy").to_string(),
                crate::modal::Tone::Error,
            );
            return;
        }
        self.set_key_status(String::new(), crate::modal::Tone::Plain);
        self.note = crate::file_dialog::ask_open();
    }
}
impl TerminalApp {
    /// Writes `text` into the key form's private-key path row.
    pub(crate) fn set_key_field(&mut self, text: &str) {
        let Some(modal) = self.modal.as_mut() else {
            return;
        };
        for row in &mut modal.rows {
            if let crate::modal::ModalRow::Input { key, field, .. } = row {
                if key == crate::rotate_dialog::KEY_PATH_FIELD
                    || key == crate::rotate_dialog::KEY_FIELD
                {
                    field.set_text(text);
                }
            }
        }
    }

    /// The install form's path and Browse controls exist only while the
    /// existing-key option is selected.
    pub(crate) fn sync_install_key_fields(&mut self) {
        let Some((host, folder, key_type)) = self.key_setup.as_ref().and_then(|facts| {
            (facts.operation == crate::rotate_dialog::Operation::Install)
                .then(|| (facts.name.clone(), facts.folder.clone(), facts.key_type))
        }) else {
            return;
        };
        let Some(modal) = self.modal.as_mut() else {
            return;
        };
        let selected = modal.rows.iter().find_map(|row| match row {
            crate::modal::ModalRow::Select {
                key,
                options,
                selected,
                ..
            } if key == crate::rotate_dialog::KEY_FIELD => {
                options.get(*selected).map(|option| option.value.clone())
            }
            _ => None,
        });
        let wants_path = selected.as_deref() == Some("existing");
        let has_path = modal.rows.iter().any(|row| matches!(
            row,
            crate::modal::ModalRow::Input { key, .. } if key == crate::rotate_dialog::KEY_PATH_FIELD
        ));
        if wants_path && !has_path {
            let at = modal.rows.iter().position(|row| matches!(
                row,
                crate::modal::ModalRow::Select { key, .. } if key == crate::rotate_dialog::KEY_FIELD
            )).map_or(modal.rows.len(), |index| index + 1);
            modal.rows.insert(
                at,
                crate::modal::ModalRow::Input {
                    key: crate::rotate_dialog::KEY_PATH_FIELD.to_string(),
                    label: emuterra_session::tr!("rotate-dialog.path").to_string(),
                    field: crate::field::Field::default(),
                },
            );
            modal.rows.insert(
                at + 1,
                crate::modal::ModalRow::Buttons {
                    buttons: vec![crate::modal::ModalButton::new(
                        crate::rotate_dialog::BROWSE,
                        crate::rotate_dialog::browse_label(),
                    )
                    .trailing()],
                    selected: 0,
                },
            );
        } else if !wants_path && has_path {
            modal.rows.retain(|row| !matches!(
                row,
                crate::modal::ModalRow::Input { key, .. } if key == crate::rotate_dialog::KEY_PATH_FIELD
            ) && !matches!(row, crate::modal::ModalRow::Buttons { buttons, .. }
                if buttons.iter().any(|button| button.key == crate::rotate_dialog::BROWSE)));
            modal.focus = modal.focus.min(modal.rows.len().saturating_sub(1));
        }
        let file = match selected.as_deref() {
            Some("host") => crate::rotate_dialog::new_key_file(&host, key_type),
            Some("group") => folder.map_or_else(
                || emuterra_session::tr!("rotate-dialog.install-existing-file"),
                |folder| emuterra_session::tr!("rotate-dialog.install-folder-key", "folder" => &folder),
            ),
            Some("existing") => emuterra_session::tr!("rotate-dialog.install-existing-file"),
            _ => return,
        };
        // The sentence is a catalogue value in two languages — the shipped
        // Serbian renders it with a capital the old lowercase match never
        // saw, so there the row already silently stopped following the
        // choice, and any wording edit in either language breaks the reader
        // without a sound. The in-place re-word keeps the row's index, the
        // panel's row count and the focus walk.
        crate::rotate_dialog::set_install_key_help(&mut modal.rows, &file);
    }

    /// Says `text` in the key form's status row.
    pub(crate) fn set_key_status(&mut self, text: String, tone: crate::modal::Tone) {
        let Some(modal) = self.modal.as_mut() else {
            return;
        };
        if let Some(row) = modal
            .rows
            .iter_mut()
            .find(|r| matches!(r, crate::modal::ModalRow::Status { .. }))
        {
            *row = crate::modal::ModalRow::Status { text, tone };
        }
        self.request_redraw();
    }

    /// Starts the run the form describes, with the *Key* row's choice.
    ///
    /// The run is on a **worker thread** and reports through a channel the
    /// window drains — the window is never touched by the worker.
    pub(crate) fn start_key_run(&mut self, values: &[(String, String)]) -> bool {
        let Some(facts) = self.key_setup.take() else {
            return false;
        };
        let Some(source) = self.rotation_source.clone() else {
            return false;
        };
        let Some(bridge) = self.prompt_bridge() else {
            self.note = tr!("status.rotation-no-host-key");
            return false;
        };
        let explicit = crate::rotate_dialog::key_choice(values);
        let worker = crate::rotate_dialog::start(
            &facts.name,
            facts.operation,
            explicit,
            source,
            bridge.for_panel(crate::prompt::PanelOrigin::KeyRun),
        );
        let state =
            crate::rotate_dialog::RotationState::for_operation(&facts.name, facts.operation);
        let modal = state.modal();
        // The panel that is going away takes its **state** with it, so the
        // rotation's state is set **after** the dismissal — and the **worker**
        // is set with it, because the worker outlives the panel.
        self.close_modal();
        self.rotation = Some(state);
        self.rotation_worker = Some(worker);
        // The rotation's **progress** is a centred **pop-up** too: the same
        // rule as every other short form.
        self.open_modal(modal, crate::icons::dialog_icon("dialog.key-run"));
        true
    }
}
impl TerminalApp {
    /// Opens the key install's run panel in the state a failed connect leaves
    /// it, for a capture (`--show-dialog key-run-failed`). Nothing connects.
    pub fn key_run_failed_for_capture(&mut self) -> bool {
        use crate::rotate_dialog::{RotationEvent, RotationState};
        use emuterra_core::rotate::{
            FilesState, RotationError, RotationErrorKind, ServerState, Step,
        };
        let mut state = RotationState::for_operation(
            "intra-docker-dev",
            emuterra_core::key_scope::Operation::Install,
        );
        state.record(RotationEvent::Finished(Box::new(Err(RotationError {
            step: Step::Append,
            kind: RotationErrorKind::Connect,
            detail: "the server could not be reached: Connection failed: No such host is known. (os error 11001) while resolving the address of the host intra-docker-dev"
                .into(),
            server_state: ServerState::Unknown,
            files_state: FilesState::Untouched,
        }))));
        let modal = state.modal();
        self.rotation = Some(state);
        self.open_modal(modal, crate::icons::dialog_icon("dialog.key-run"));
        true
    }
}
impl TerminalApp {
    /// Opens the **folder checklist** of the folder at `path`. Nothing runs
    /// until a row's *Run* is pressed.
    pub fn open_key_batch(&mut self, path: &str) -> bool {
        let Some(source) = self.rotation_source.clone() else {
            self.note = tr!("status.folder-checklist-unavailable");
            return false;
        };
        match crate::key_batch_dialog::KeyBatch::open(path, &source) {
            Ok(batch) => {
                let modal = batch.modal();
                self.key_batch = Some(batch);
                // The folder checklist is a centred **pop-up** and not a
                // tab. Every confirm and every short form is a pop-up; only
                // the big surfaces (Settings, Files, Help, Diagnostics,
                // Commands, About, Home) are tabs.
                self.open_modal(modal, crate::icons::dialog_icon("dialog.key-batch"));
                true
            }
            Err(e) => {
                self.note = tr!("status.folder-read-failed", "path" => path, "e" => &e.to_string());
                false
            }
        }
    }
}
impl TerminalApp {
    /// Takes what the checklist's running row said and redraws the panel.
    pub(crate) fn tick_key_batch(&mut self) -> bool {
        let Some(source) = self.rotation_source.clone() else {
            return false;
        };
        let Some(batch) = self.key_batch.as_mut() else {
            return false;
        };
        if !batch.tick(&source) {
            return false;
        }
        let modal = batch.modal();
        self.replace_modal(modal);
        true
    }

    /// Opens the **folder key** panel: the key the folder at `path` chose
    /// for its hosts, and the three ways to change it.
    pub fn open_folder_key(&mut self, path: &str) -> bool {
        let Some(source) = self.rotation_source.clone() else {
            self.note = tr!("status.folder-key-unavailable");
            return false;
        };
        let modal = crate::folder_key_dialog::modal(path, &source, None);
        self.folder_key_panel = Some(path.to_string());
        // The folder key is a **floating panel**, not a page: the form is short
        // and a page gave it a whole tab and a whole band, and the panel is
        // **sized to its own rows** — the same shape the *Install key* form
        // has, and the same new design.
        self.open_modal(modal, crate::icons::dialog_icon("dialog.folder-key"));
        true
    }

    /// Whether the folder key panel is open.
    pub fn folder_key_is_open(&self) -> bool {
        self.folder_key_panel.is_some()
    }

    /// A button of the folder key panel.
    pub(crate) fn folder_key_button(&mut self, button: &str, values: &[(String, String)]) {
        let (Some(path), Some(source)) =
            (self.folder_key_panel.clone(), self.rotation_source.clone())
        else {
            return;
        };
        if button == crate::folder_key_dialog::CLOSE {
            self.close_modal();
            return;
        }
        // **Browse…** is not a change to the folder: it asks the OS for a file
        // and puts the answer in the field.
        if button == crate::folder_key_dialog::BROWSE {
            self.browse_for_folder_key();
            return;
        }
        let said = crate::folder_key_dialog::apply(&path, &source, button, values);
        self.note = said.clone();
        let modal = crate::folder_key_dialog::modal(&path, &source, Some(&said));
        self.replace_modal(modal);
    }

    /// **Browse…** on the folder key panel: the OS's *Open* dialog, in the keys
    /// directory, off the event loop. One picker at a time (the upload's busy
    /// rule).
    pub(crate) fn browse_for_folder_key(&mut self) {
        let Some(source) = self.rotation_source.clone() else {
            return;
        };
        // The **one** picker door — the upload's busy rule.
        if !self.acquire_picker(
            crate::app::files::PickerAsk::FolderKeyFile,
            crate::rotate_dialog::browse_request(&source),
        ) {
            return;
        }
        self.note = crate::file_dialog::ask_open();
    }

    /// The folder key panel's *Browse…* answer: a chosen path fills the *Key
    /// file* row, a cancel leaves it as it was, and a refusal is said in the
    /// status strip.
    pub(crate) fn folder_key_file_answered(
        &mut self,
        answer: Result<crate::file_dialog::Pick, crate::file_dialog::PickerError>,
    ) {
        match answer {
            Ok(crate::file_dialog::Pick::Cancelled) => {
                self.note = tr!("sftp-picker.cancelled").to_string();
            }
            Ok(crate::file_dialog::Pick::Chosen(paths)) => {
                let Some(chosen) = paths.into_iter().next() else {
                    self.note = tr!("status.nothing-chosen");
                    return;
                };
                match crate::rotate_dialog::key_from_pick(&chosen) {
                    Ok(picked) => {
                        self.set_folder_key_field(&picked.path.display().to_string());
                        self.note = picked.note.unwrap_or_default();
                    }
                    Err(refusal) => self.note = refusal.to_string(),
                }
            }
            Err(crate::file_dialog::PickerError::NoPicker) => {
                self.note = tr!("rotate-dialog.no-picker");
            }
            Err(other) => self.note = other.to_string(),
        }
    }

    /// Writes `text` into the folder key panel's *Key file* row.
    pub(crate) fn set_folder_key_field(&mut self, text: &str) {
        let Some(modal) = self.modal.as_mut() else {
            return;
        };
        for row in &mut modal.rows {
            if let crate::modal::ModalRow::Input { key, field, .. } = row {
                if key == crate::folder_key_dialog::FILE_FIELD {
                    field.set_text(text);
                }
            }
        }
        self.request_redraw();
    }

    /// The **folder path** of a folder row of the tree: its label and the
    /// labels of the folders above it, joined — `B/C` for the row `C` under
    /// `B`. A folder is named by its whole path.
    pub fn folder_path_of_row(&self, i: usize) -> Option<String> {
        let row = self.tree.get(i)?;
        if !matches!(row.kind, chrome::RowKind::Folder { .. }) {
            return None;
        }
        let mut segments = vec![row.label.clone()];
        let mut depth = row.depth;
        for above in self.tree[..i].iter().rev() {
            if depth == 0 {
                break;
            }
            if matches!(above.kind, chrome::RowKind::Folder { .. }) && above.depth < depth {
                segments.push(above.label.clone());
                depth = above.depth;
            }
        }
        segments.reverse();
        Some(segments.join(&emuterra_session::bookmarks::FOLDER_SEPARATOR.to_string()))
    }

    /// The folder path of the **selected** row, if it is a folder.
    pub fn selected_folder_path(&self) -> Option<String> {
        self.folder_path_of_row(self.selected_row?)
    }

    /// Whether the **rotation** is open.
    pub fn rotation_is_open(&self) -> bool {
        self.rotation.is_some()
    }

    /// The rotation's state, if it is open.
    pub fn rotation_state(&self) -> Option<&crate::rotate_dialog::RotationState> {
        self.rotation.as_ref()
    }

    /// A run whose panel is closed: its events go to the kept state, and its
    /// end is said in a notice, the whole error in the status details.
    fn tick_kept_rotation(&mut self) -> bool {
        use emuterra_core::key_scope::Operation;
        let (Some(state), Some(worker)) =
            (self.kept_rotation.as_mut(), self.rotation_worker.as_mut())
        else {
            return false;
        };
        if state.finished() || !worker.drain(state) {
            return false;
        }
        if !state.finished() {
            return true;
        }
        let host = state.alias().to_string();
        let failure = state.failure_text();
        let summary = match (state.operation(), failure.is_some()) {
            (Operation::Install, false) => tr!("notice.key-installed", "host" => &host),
            (Operation::Install, true) => tr!("notice.key-install-failed", "host" => &host),
            (Operation::Rotate, false) => tr!("notice.key-rotated", "host" => &host),
            (Operation::Rotate, true) => tr!("notice.key-rotate-failed", "host" => &host),
        };
        if let Some(why) = failure {
            self.remember_event(format!("{summary}\n{why}"));
        }
        self.raise_notice(crate::notice::NoticeKind::Fact, summary);
        true
    }

    /// Takes what the worker has said and puts it on the screen.
    ///
    /// Called every frame: the worker's events arrive on a channel, and the
    /// window is the only thing that reads it.
    pub(crate) fn tick_rotation(&mut self) -> bool {
        if self.tick_kept_rotation() {
            return true;
        }
        let Some(state) = self.rotation.as_mut() else {
            return false;
        };
        let Some(worker) = self.rotation_worker.as_mut() else {
            return false;
        };
        if !worker.drain(state) {
            return false;
        }
        let modal = state.modal();
        self.replace_modal(modal);
        true
    }
}
