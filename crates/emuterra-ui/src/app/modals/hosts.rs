use super::*;

/// The values the Connect form starts with when a typed `ssh` is saved.
///
/// ## Why a function and not a literal in the button
///
/// Because this is the **rule** of the offer's Save: the host, the port, the
/// user and the jump host come from the command, and the **identity file**
/// comes from `-i` when the command named one — and is **empty** when it did
/// not. An empty field is not a missing value: it says "this host uses the
/// keys `ssh(1)` itself would use", and the connect offers those
/// (`emuterra_core::connect::default_identity_files`) before any password is
/// asked for.
pub(crate) fn typed_ssh_initial(
    command: &emuterra_session::typed_ssh::ParsedSshCommand,
) -> crate::connect_dialog::Initial {
    crate::connect_dialog::Initial {
        host: command.host.clone(),
        port: command.port.map(|p| p.to_string()).unwrap_or_default(),
        user: command.user.clone().unwrap_or_default(),
        identity_file: command.identity_file.clone().unwrap_or_default(),
        proxy_jump: command.jump.clone().unwrap_or_default(),
        name: command.host.clone(),
        save: true,
        // The offer follows a connect that succeeded.
        connected: true,
        ..Default::default()
    }
}

/// Quotes process arguments as POSIX shell words for the shared SSH parser.
fn shell_join(args: Vec<String>) -> String {
    args.into_iter()
        .map(|arg| format!("'{}'", arg.replace('\'', "'\\''")))
        .collect::<Vec<_>>()
        .join(" ")
}

impl TerminalApp {
    /// Refreshes typed-SSH command state after output arrived in the active local pane.
    /// The row scan is incremental; the same cached command serves password capture
    /// and the save-offer check in this tick and any immediate keyboard event.
    pub(crate) fn refresh_typed_ssh_command(&mut self) {
        let Some(index) = self.active_pane_index() else {
            self.typed_ssh_command_line = None;
            self.typed_ssh_last_scanned_position = None;
            return;
        };
        let Some(pane) = self.panes.get(index) else {
            return;
        };
        let pane_id = pane.id;
        if pane.session.is_remote() {
            self.typed_ssh_command_line = None;
            self.typed_ssh_last_scanned_position = None;
            return;
        }
        let prior_position = self
            .typed_ssh_last_scanned_position
            .filter(|(id, _)| *id == pane_id)
            .map(|(_, position)| position);
        let (candidate, position) = {
            let grid = pane.session.terminal().grid();
            let position = grid
                .scrollback_len()
                .saturating_add(usize::from(grid.cursor().row));
            let command = grid
                .commands()
                .into_iter()
                .find(|cmd| cmd.exit.is_none())
                .map(|cmd| cmd.text)
                .or_else(|| pane.session.foreground_command_line().map(shell_join));
            let fallback = if command.is_none() && cfg!(windows) {
                crate::typed_ssh_offer::windows_command_from_grid_since(grid, prior_position)
            } else {
                None
            };
            (command.or(fallback), position)
        };
        self.typed_ssh_last_scanned_position = Some((pane_id, position));
        if let Some(candidate) = candidate {
            self.typed_ssh_command_line = Some((pane_id, candidate));
        } else if self
            .typed_ssh_command_line
            .as_ref()
            .is_some_and(|(cached_id, _)| *cached_id != pane_id)
        {
            self.typed_ssh_command_line = None;
        }
    }

    /// Tracks the SSH prompt in the active local PTY and moves a submitted password
    /// into the zeroizing secret type only after a remote shell prompt appears,
    /// bound to the target of the live command that was asked for it.
    pub(crate) fn observe_typed_ssh_password(&mut self) -> bool {
        let refresh_for_password_prompt = self.active_pane().is_some_and(|pane| {
            let grid = pane.session.terminal().grid();
            let line = grid.viewport_row_text(grid.cursor().row);
            line.to_ascii_lowercase().contains("password:")
                && !self
                    .typed_ssh_command_line
                    .as_ref()
                    .is_some_and(|(pane_id, _)| *pane_id == pane.id)
        });
        if refresh_for_password_prompt {
            self.refresh_typed_ssh_command();
        }
        let vault_available = self
            .credential_store()
            .is_some_and(|store| store.display_name() == "the encrypted vault file");
        let enabled = self.settings.bool_or_default("ssh.save_passwords")
            && self.settings.bool_or_default("ssh.offer_save_typed")
            && vault_available;
        let Some(index) = self.active_pane_index() else {
            self.typed_ssh_capture.authentication_failed();
            return false;
        };
        let Some(pane) = self.panes.get(index) else {
            return false;
        };
        if pane.session.is_remote() {
            self.typed_ssh_capture.authentication_failed();
            return false;
        }
        let command_line = self
            .typed_ssh_command_line
            .as_ref()
            .filter(|(pane_id, _)| *pane_id == pane.id)
            .map(|(_, command)| command.clone());
        let Some(command_line) = command_line else {
            self.typed_ssh_capture.authentication_failed();
            return false;
        };
        let Ok(parsed) = emuterra_session::typed_ssh::parse_typed_ssh(&command_line) else {
            self.typed_ssh_capture.authentication_failed();
            return false;
        };
        let grid = pane.session.terminal().grid();
        let line = grid.viewport_row_text(grid.cursor().row);
        if line.to_ascii_lowercase().contains("permission denied") {
            self.typed_ssh_capture.authentication_failed();
            self.typed_ssh_password = None;
            return false;
        }
        let echo_off = pane.session.echo_is_off();
        let capturing = self
            .typed_ssh_capture
            .observe_prompt(&line, echo_off, enabled);
        if !capturing {
            let prompt = line
                .trim()
                .chars()
                .last()
                .is_some_and(|c| matches!(c, '$' | '#' | '>'));
            if prompt {
                // **Only a taken answer changes the slot.** `login_succeeded` hands
                // the buffer over once and answers `None` every frame afterwards, so
                // writing its result unconditionally would drop the captured
                // password on the frame after the offer opened — and the person is
                // reading that offer for a second or more before they press *Save*.
                // The window would then save the host and silently no password,
                // under an offer that said the password was captured. Everything
                // that discards it does so by name: *Never*, *Not now*, closing the
                // form, and a `Permission denied` row.
                if let Some(secret) = self.typed_ssh_capture.login_succeeded() {
                    // The answer is bound to **this** attempt: `parsed` is the live
                    // `ssh` command of the pane that showed the prompt, read in the
                    // same frame the answer was taken. The slot can then never be
                    // asked about a host it was not typed for.
                    self.typed_ssh_password = Some(
                        crate::typed_ssh_offer::CapturedSshPassword::new(secret, &parsed),
                    );
                }
            }
        }
        capturing
    }

    /// Whether the typed-SSH password capture is **armed right now**, against the
    /// grid as it stands.
    ///
    /// *Does the keystroke arm the capture, or did a frame already do it?* A test
    /// that only checks the captured password cannot tell the two apart — the
    /// delayed fixture could not — so the window answers the question directly.
    /// Read-only, and it exposes no secret: the buffer stays inside the capture.
    pub fn typed_ssh_capture_armed(&self) -> bool {
        self.typed_ssh_capture.is_capturing()
    }

    /// Checks the active local terminal's live OSC 133 command and, after a prompt-like
    /// remote shell line appears, offers to save the parsed SSH target.
    pub(crate) fn maybe_offer_typed_ssh(&mut self) -> bool {
        if !self.settings.bool_or_default("ssh.offer_save_typed")
            || self.modal_is_open()
            || self.typed_ssh_pending.is_some()
        {
            return false;
        }
        let Some(index) = self.active_pane_index() else {
            return false;
        };
        let Some(pane) = self.panes.get(index) else {
            return false;
        };
        if pane.session.is_remote() {
            return false;
        }
        let grid = pane.session.terminal().grid();
        let command_line = self
            .typed_ssh_command_line
            .as_ref()
            .filter(|(pane_id, _)| *pane_id == pane.id)
            .map(|(_, command)| command.clone());
        let Some(command_line) = command_line else {
            return false;
        };
        let Ok(parsed) = emuterra_session::typed_ssh::parse_typed_ssh(&command_line) else {
            return false;
        };
        let cursor_row = grid.viewport_row_text(grid.cursor().row);
        let succeeded = crate::typed_ssh_offer::remote_shell_prompt(&cursor_row);
        if !self.may_offer_to_save(&parsed, succeeded) {
            self.typed_ssh_password = None;
            return false;
        }
        // **The slot holds one attempt's answer, and this is not necessarily
        // that attempt.** An answer typed at another `user@host:port`'s prompt is
        // not this offer's captured password, and the attempt that produced it is
        // gone from this door: the offer is built from the pane's live command, so
        // the attempt the answer belongs to has already been replaced — typically
        // an offer another panel blocked, then a second `ssh` that authenticated
        // with a key and never refilled the capture. Drop the foreign answer here,
        // and the question can only say what is true for the host in front of the
        // person; *Save* below then has nothing to mis-store, either.
        if self.typed_ssh_password.as_ref().is_some_and(|captured| {
            !captured.belongs_to(
                parsed.user.as_deref().unwrap_or(""),
                &parsed.host,
                parsed
                    .port
                    .unwrap_or(emuterra_sshconf::defaults::DEFAULT_SSH_PORT),
            )
        }) {
            self.typed_ssh_password = None;
        }
        // The shell running `ssh` is not the host's session: it keeps its name.
        self.offered_session = None;
        self.ask_to_save(parsed);
        true
    }

    /// Whether a connect to this target may be offered for saving: the offer
    /// is on, and the host is neither saved nor already answered for.
    fn may_offer_to_save(
        &self,
        parsed: &emuterra_session::typed_ssh::ParsedSshCommand,
        succeeded: bool,
    ) -> bool {
        let user = parsed.user.as_deref().unwrap_or("");
        let bookmarked = self
            .bookmark_store()
            .and_then(|s| s.load().ok())
            .is_some_and(|all| {
                all.iter().any(|b| {
                    (b.hostname.eq_ignore_ascii_case(&parsed.host)
                        || b.alias
                            .as_deref()
                            .is_some_and(|a| a.eq_ignore_ascii_case(&parsed.host)))
                        && (user.is_empty() || b.user.eq_ignore_ascii_case(user))
                        && parsed.port.unwrap_or(22) == b.port
                })
            });
        // A listed host named by its alias alone is saved, wherever it is from.
        let listed = user.is_empty()
            && parsed.port.is_none()
            && self
                .host_facts
                .iter()
                .any(|f| f.alias.eq_ignore_ascii_case(&parsed.host));
        let suppressed = self
            .settings
            .get_list("ssh.typed_ssh_never_hosts")
            .is_some_and(|hosts| hosts.iter().any(|h| h.eq_ignore_ascii_case(&parsed.host)))
            || self
                .typed_ssh_offered
                .contains(&parsed.host.to_ascii_lowercase());
        emuterra_session::typed_ssh::offer_is_allowed(
            succeeded,
            bookmarked || listed,
            suppressed,
            self.settings.bool_or_default("ssh.offer_save_typed"),
        )
    }

    fn ask_to_save(&mut self, parsed: emuterra_session::typed_ssh::ParsedSshCommand) {
        let label = parsed
            .user
            .as_deref()
            .map(|user| format!("{user}@{}", parsed.host))
            .unwrap_or_else(|| parsed.host.clone());
        self.typed_ssh_pending = Some(parsed);
        self.open_modal(
            crate::typed_ssh_offer::offer_modal(&label, self.typed_ssh_password.is_some()),
            crate::icons::dialog_icon("dialog.typed-ssh"),
        );
    }

    /// Raises the save offer of a search connect, once no other panel is open.
    pub(crate) fn raise_waiting_save_offer(&mut self) -> bool {
        if self.modal_is_open() || self.typed_ssh_pending.is_some() {
            return false;
        }
        let Some((parsed, pane)) = self.save_offer_ready.take() else {
            return false;
        };
        if !self.may_offer_to_save(&parsed, true) {
            return false;
        }
        // No password was captured for a connect the window made itself.
        self.typed_ssh_password = None;
        self.offered_session = pane.map(|pane| (pane, parsed.clone()));
        self.ask_to_save(parsed);
        true
    }

    /// Answers the typed SSH save question.
    pub(super) fn typed_ssh_offer_button(&mut self, button: &str) {
        let Some(command) = self.typed_ssh_pending.take() else {
            self.close_modal();
            return;
        };
        let host = command.host.clone();
        match button {
            crate::typed_ssh_offer::SAVE_OFFER => {
                let initial = typed_ssh_initial(&command);
                let modal = crate::connect_dialog::modal_with(&self.connect_defaults, &initial);
                self.open_modal(modal, crate::icons::dialog_icon("dialog.typed-ssh"));
            }
            crate::typed_ssh_offer::NEVER => {
                self.typed_ssh_password = None;
                let mut hosts = self
                    .settings
                    .get_list("ssh.typed_ssh_never_hosts")
                    .unwrap_or_default();
                if !hosts.iter().any(|h| h.eq_ignore_ascii_case(&host)) {
                    hosts.push(host.clone());
                    hosts.sort_unstable();
                    let value =
                        toml::Value::Array(hosts.into_iter().map(toml::Value::String).collect())
                            .to_string();
                    self.persist("ssh.typed_ssh_never_hosts", &value);
                }
                self.typed_ssh_offered.insert(host.to_ascii_lowercase());
                self.close_modal();
            }
            _ => {
                self.typed_ssh_password = None;
                self.typed_ssh_offered.insert(host.to_ascii_lowercase());
                self.close_modal();
            }
        }
    }

    // --- the Connect dialog -------------------------------

    /// Opens the **Connect dialog** — the Quick-connect field's long form.
    ///
    /// It is a **form** and not a question: the panel stays open when a value is
    /// refused, and the reason goes to the status strip, so a person who typed a
    /// port that is not a port sees what is wrong instead of a panel that
    /// vanished.
    pub fn open_connect_dialog(&mut self) -> bool {
        let modal = crate::connect_dialog::modal(&self.connect_defaults);
        self.connect_editing = None;
        // The connect form is a centred **pop-up** and not a tab. Every
        // confirm and every short form is a pop-up; only the big surfaces
        // (Settings, Files, Help, Diagnostics, Commands, About, Home) are
        // tabs.
        self.open_modal(modal, crate::icons::dialog_icon("dialog.connect"));
        true
    }

    /// Whether the **Connect dialog** is open.
    pub fn connect_dialog_is_open(&self) -> bool {
        self.modal_purpose() == Some(crate::modal::ModalPurpose::Connect)
    }

    /// The Connect form's **disclosure**: the *Bookmark name* and *Folder*
    /// rows are there when *Save as bookmark* is on and **not** there when it
    /// is off.
    ///
    /// ## Why the panel is **rebuilt** and not patched
    ///
    /// Because the two rows are a **disclosure** and not a pair of hidden
    /// fields: a form that keeps two empty fields under a box that is off
    /// shows the fields and asks for them. The rebuild carries the values the
    /// person typed over, so nothing is lost when the box is ticked and
    /// unticked.
    ///
    /// And the reason the disclosure is there at all: the *New session* form
    /// is eleven rows long and a small window (1169 × 635) holds nine of them — a popup
    /// that loses a row is a popup whose last field cannot be reached.
    pub(crate) fn sync_connect_disclosure(&mut self) {
        if !self.connect_dialog_is_open() {
            return;
        }
        // The Connect button and the foot's note follow the host on every
        // keystroke.
        if let Some(modal) = self.modal.as_mut() {
            crate::connect_dialog::apply_validation(modal);
        }
        let Some(modal) = self.modal.as_ref() else {
            return;
        };
        let save = modal.rows.iter().find_map(|row| match row {
            crate::modal::ModalRow::Choice { key, selected, .. }
                if key == crate::connect_dialog::SAVE =>
            {
                Some(*selected)
            }
            _ => None,
        });
        let Some(save) = save else {
            return;
        };
        let has_rows = modal.rows.iter().any(|row| {
            matches!(row, crate::modal::ModalRow::Input { key, .. } if key == crate::connect_dialog::BOOKMARK_NAME)
        });
        if has_rows == save {
            return;
        }
        // The values the person typed, carried over the rebuild.
        let values = modal.submit();
        let value_of = |key: &str| {
            values
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
                .unwrap_or_default()
        };
        let initial = crate::connect_dialog::Initial {
            host: value_of(crate::connect_dialog::HOST),
            port: value_of(crate::connect_dialog::PORT),
            user: value_of(crate::connect_dialog::USER),
            password: crate::connect_dialog::password_of(&values),
            identity_file: value_of(crate::connect_dialog::IDENTITY_FILE),
            proxy_jump: value_of(crate::connect_dialog::PROXY_JUMP),
            name: value_of(crate::connect_dialog::BOOKMARK_NAME),
            folder: value_of(crate::connect_dialog::FOLDER),
            save,
            // The **choices** the person made are carried over the rebuild too:
            // a rebuild that forgot the auth mode would put the person back on
            // the default and lose the choice they made.
            auth_mode: Some(value_of(crate::connect_dialog::AUTH_MODE))
                .filter(|value| !value.is_empty()),
            legacy: Some(value_of(crate::connect_dialog::LEGACY) == "true"),
            editing: self.connect_editing.is_some(),
            connected: false,
        };
        let rebuilt = crate::connect_dialog::modal_with(&self.connect_defaults, &initial);
        let Some(modal) = self.modal.as_mut() else {
            return;
        };
        // The **focus** stays on the box that was ticked, and the rebuilt
        // panel's own focus (the host field) is only used when the focus
        // would be past the last row.
        modal.adopt_rows(rebuilt);
        crate::connect_dialog::apply_validation(modal);
        self.request_redraw();
    }

    /// A **button** of the Connect dialog was pressed.
    ///
    /// *Cancel* closes the panel and *Connect* submits it — and the submit is
    /// the same code path as `Enter`, because a form that behaves differently
    /// depending on how it was answered is a form with two answers to one
    /// question.
    pub(crate) fn connect_dialog_button(&mut self, button: String, values: Vec<(String, String)>) {
        match button.as_str() {
            crate::connect_dialog::CANCEL => {
                self.connect_editing = None;
                self.close_modal();
            }
            crate::connect_dialog::CONNECT => self.connect_dialog_submit(values),
            crate::connect_dialog::BROWSE => self.browse_for_connect_key(),
            _ => {}
        }
    }

    /// The Connect form's **Browse…**: the OS's own Open
    /// dialog, filtered for key files, opening in the person's `.ssh` folder.
    ///
    /// The answer arrives on a worker thread and is drained by
    /// [`Self::tick_file_pick`], which fills the *Identity file* row.
    pub(crate) fn browse_for_connect_key(&mut self) {
        let mut request = crate::file_dialog::PickRequest::open()
            .with_filter(
                tr!("connect-dialog.key-filter"),
                // No `*.pub` and no `id_*` (which would match `id_ed25519.pub`): a public
                // key cannot sign in. "All files" is still the second entry.
                &[
                    "*.pem",
                    "*.key",
                    "id_rsa",
                    "id_dsa",
                    "id_ecdsa",
                    "id_ed25519",
                    "id_ecdsa_sk",
                    "id_ed25519_sk",
                ],
            )
            .with_filter(tr!("connect-dialog.all-files"), &["*"]);
        let ssh_dir = self
            .state_paths
            .as_ref()
            .and_then(|paths| paths.ssh_config_file().parent().map(|p| p.to_path_buf()));
        if let Some(dir) = ssh_dir.filter(|d| d.is_dir()) {
            request = request.in_folder(dir);
        }
        // The **one** picker door: one picker at a time, and the pending
        // answer is never thrown away.
        if !self.acquire_picker(crate::app::files::PickerAsk::ConnectKey, request) {
            return;
        }
        self.note = crate::file_dialog::ask_open();
    }

    /// The Connect form's Browse answer: the chosen key file fills the
    /// *Identity file* row. A cancel changes nothing.
    pub(crate) fn connect_key_file_answered(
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
                // A `.pub` file is the public half: its private sibling is the key.
                use emuterra_fsutil::identity_key::{resolve_identity_path, IdentityPath};
                let in_sheet = self.session_sheet.is_some() && self.host_panel.is_some();
                match resolve_identity_path(&chosen) {
                    IdentityPath::PrivateSibling { private } if !in_sheet => {
                        let name = private
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        self.set_connect_identity_field(&private.display().to_string());
                        self.note = tr!("session-sheet.identity-private-used", "name" => &name);
                    }
                    IdentityPath::PublicOnly(_) if !in_sheet => {
                        self.note = tr!("session-sheet.identity-is-public");
                    }
                    _ => {
                        // The session sheet's own `edit` judges the path itself.
                        self.set_connect_identity_field(&chosen.display().to_string());
                        self.note = String::new();
                    }
                }
            }
            Err(crate::file_dialog::PickerError::NoPicker) => {
                self.note = tr!("rotate-dialog.no-picker");
            }
            Err(other) => self.note = other.to_string(),
        }
    }

    /// Writes `text` into the Connect form's *Identity file* row.
    pub(crate) fn set_connect_identity_field(&mut self, text: &str) {
        // The session editor's key file is a **sheet** value: the pick is an
        // edit of the field, and the panel is drawn again from the model.
        if self.session_sheet.is_some() && self.host_panel.is_some() {
            let settings = self.settings.clone();
            if let Some(sheet) = self.session_sheet.as_mut() {
                let fields = sheet.current_fields(&settings);
                sheet.edit(&fields, crate::session_sheet::IDENTITY_FILE, text);
            }
            self.rebuild_host_panel();
            self.request_redraw();
            return;
        }
        let Some(modal) = self.modal.as_mut() else {
            return;
        };
        for row in &mut modal.rows {
            if let crate::modal::ModalRow::Input { key, field, .. } = row {
                if key == crate::connect_dialog::IDENTITY_FILE {
                    field.set_text(text);
                }
            }
        }
        self.request_redraw();
    }

    /// The Connect dialog was **submitted**: the values it collected.
    ///
    /// ## The order, and why the bookmark comes first
    ///
    /// The bookmark is written **before** the connect, so a session that cannot
    /// be opened still leaves the host saved — and a bookmark that could not be
    /// written stops the connect, because a person who asked for a bookmark and
    /// did not get one should be told before the window starts a handshake.
    pub(crate) fn connect_dialog_submit(&mut self, values: Vec<(String, String)>) {
        let defaults = self.connect_defaults.clone();
        // A form with no *Save as bookmark* box that edits no host is the one
        // the save offer opened over a session that is already there.
        let stores_only = self.connect_editing.is_none()
            && !values
                .iter()
                .any(|(key, _)| key == crate::connect_dialog::SAVE);
        let request = match crate::connect_dialog::read(&values, &defaults) {
            // An **edit** always saves: its form has no *Save as bookmark* box.
            Ok(mut request) => {
                if self.connect_editing.is_some() || stores_only {
                    request.save = true;
                }
                request
            }
            Err(why) => {
                // The panel **stays open**: the values are still there, and a
                // form that closed on a wrong value loses what was typed.
                self.note = why.to_string();
                return;
            }
        };

        let mut saved = None;
        if request.save {
            match self.save_connect_bookmark(&request) {
                Ok(name) => {
                    self.store_typed_ssh_password(&request);
                    saved = Some(name);
                }
                Err(why) => {
                    self.note = why;
                    return;
                }
            }
        }

        // An **edit** does not open a session: the person asked to change the
        // host's values, and a session that opened itself would be a second
        // thing they did not ask for.
        if let Some(alias) = self.connect_editing.clone() {
            self.connect_editing = None;
            self.close_modal();
            self.note = match saved {
                Some(name) => tr!("status.bookmark-saved", "name" => &name.to_string()),
                None => tr!("status.bookmark-alias-saved", "alias" => &alias.to_string()),
            };
            return;
        }

        if stores_only {
            self.close_modal();
            if let Some(name) = saved {
                self.give_the_session_its_name(&request, &name);
                self.note = tr!("status.bookmark-saved", "name" => &name.to_string());
            }
            return;
        }

        let target = crate::connect::ConnectTarget {
            name: request.host.clone(),
            port: Some(request.port),
            user: Some(request.user.clone()),
            policy: crate::connect_dialog::policy_of(&request.auth_mode),
            command_line: {
                // **The key the person named is the key the connect offers.** The
                // same directive the bookmark carries, and for the same reason: a
                // dialog that collected an identity path and then dialled the
                // config's key was a form whose field did nothing but wait for
                // the *Save* switch. `IdentityFile` accumulates, so this entry
                // goes **first**.
                let mut directives = Vec::new();
                let identity = request.identity_file.trim();
                if !identity.is_empty() {
                    directives.push(("IdentityFile".to_string(), identity.to_string()));
                }
                let jump = request.proxy_jump.trim();
                if !jump.is_empty() {
                    directives.push(("ProxyJump".to_string(), jump.to_string()));
                }
                directives
            },
        };
        self.close_modal();
        if let (Some(password), Some(cache)) = (
            crate::connect_dialog::password_of(&values),
            self.credential_cache.as_ref(),
        ) {
            cache.give(&request.host, request.port, &request.user, password);
        }
        let _ = self.start_connecting_target(target);
        if let Some(name) = saved {
            // **After** the connect, so the note says both: the bookmark is
            // saved and the session is on its way. The note is cleared when the
            // session opens, and by then the bookmark is in the sidebar.
            self.note = tr!("status.bookmark-saved-with-note", "name" => &name.to_string(), "note" => &self.note.to_string());
        }
    }

    // --- the tree's own menu ---------------------

    /// The session the offer was made for takes the saved host's name, so the
    /// tab, a reconnect and a restored layout are the bookmark's. A form that
    /// was changed to name another target leaves the session as it is.
    fn give_the_session_its_name(
        &mut self,
        request: &crate::connect_dialog::ConnectRequest,
        name: &str,
    ) {
        let Some((id, offered)) = self.offered_session.take() else {
            return;
        };
        let same = offered.host.eq_ignore_ascii_case(&request.host)
            && offered.port.unwrap_or(22) == request.port;
        let Some(index) = self.pane_index_of(id).filter(|_| same) else {
            return;
        };
        let target = self.target_for(name).ok();
        if let Some(pane) = self.panes.get_mut(index) {
            pane.tab.title = name.to_string();
            pane.origin = emuterra_session::layout::PaneOrigin::host(name.to_string());
            if target.is_some() {
                pane.target = target;
            }
        }
        self.mark_open_rows();
        self.note_layout_change();
    }

    /// Stores a captured password only after the typed SSH form was explicitly saved,
    /// and only for the target whose prompt took it.
    fn store_typed_ssh_password(&mut self, request: &crate::connect_dialog::ConnectRequest) {
        let Some(store) = self.credential_store() else {
            self.typed_ssh_password = None;
            return;
        };
        if store.display_name() != "the encrypted vault file" {
            self.typed_ssh_password = None;
            return;
        }
        let Some(captured) = self.typed_ssh_password.take() else {
            return;
        };
        // **A password does not follow an edit to another host.** The form comes
        // pre-filled from the attempt, but the person can change the host, the
        // port or the user before *Connect* — and the answer was typed at the
        // prompt of the target the command named, not the one the form now names.
        // Storing it under the edited key would hand one host a password some
        // other host's prompt asked for, so a foreign answer is dropped here.
        if !captured.belongs_to(&request.user, &request.host, request.port) {
            // The trace names the fact and never the secret.
            tracing::debug!(
                "the captured typed SSH password belongs to another target and was discarded"
            );
            return;
        }
        let secret = captured.secret;
        let key = emuterra_secrets::SecretKey::ssh(&request.host, request.port, &request.user);
        std::thread::spawn(move || {
            // The error names the store, never the secret; the person saved the
            // host, so a lost password must at least leave a trace in the log.
            match store.prepare() {
                Ok(()) => {
                    if let Err(error) = store.set(&key, &secret) {
                        tracing::warn!(%error, "the typed SSH password could not be stored");
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "the credential store could not be prepared for the typed SSH password");
                }
            }
        });
    }

    /// The **bookmark store** the window writes the bookmarks through.
    ///
    /// It is built from the window's **host source** — the paths the caller
    /// handed over — and it is the **same** store the CLI builds, so the two
    /// write `bookmarks.toml` the same way: atomically, under a lock, with
    /// rotated backups.
    pub(crate) fn bookmark_store(&self) -> Option<emuterra_session::bookmarks::BookmarkStore> {
        let source = self.host_source.as_ref()?;
        Some(match source.settings_path.as_ref() {
            Some(settings) => emuterra_session::bookmarks::BookmarkStore::with_settings(
                source.bookmarks.clone(),
                settings.clone(),
            ),
            None => emuterra_session::bookmarks::BookmarkStore::new(source.bookmarks.clone()),
        })
    }
}
impl TerminalApp {
    /// Opens the **Connect dialog** for a **new** session — in a folder when
    /// the tree's menu named one.
    ///
    /// *Save as bookmark* is **on**: a session a person adds to a tree is a
    /// session they want to find again, and the tree is the list of the
    /// sessions they chose.
    pub fn open_connect_dialog_for(&mut self, folder: Option<String>) -> bool {
        let initial = crate::connect_dialog::Initial {
            folder: folder.unwrap_or_default(),
            save: true,
            ..Default::default()
        };
        let modal = crate::connect_dialog::modal_with(&self.connect_defaults, &initial);
        self.connect_editing = None;
        // The connect form is a centred **pop-up** and not a tab — the
        // same rule as the long form above.
        self.open_modal(modal, crate::icons::dialog_icon("dialog.connect"));
        true
    }

    /// Opens the **Connect dialog** over an **existing** host — the *Edit…*
    /// row of the tree's menu.
    ///
    /// ## The **alias-only** bookmark
    ///
    /// An imported bookmark carries **no** host values: the ssh config holds
    /// them. The panel is filled with the config's values and the status strip
    /// says where they came from — because a person who edits such a host is
    /// copying the config's values into the bookmark, and a copy that does not
    /// say so is a surprise.
    pub fn open_edit_session(&mut self) -> bool {
        let Some(alias) = self.selected_host_alias() else {
            self.note = tr!("status.no-host-selected");
            return false;
        };
        let Some(store) = self.bookmark_store() else {
            self.note = tr!("status.bookmarks-not-readable");
            return false;
        };
        let bookmarks = match store.load() {
            Ok(b) => b,
            Err(e) => {
                self.note = tr!("status.bookmarks-read-failed", "e" => &e.to_string());
                return false;
            }
        };
        let Some(bookmark) = bookmarks.iter().find(|b| b.name == alias) else {
            self.note = tr!("status.no-such-bookmark", "alias" => &alias.to_string());
            return false;
        };
        let folder = bookmark.group.clone().unwrap_or_default();
        let (hostname, port, user, from_config) = if bookmark.is_alias_only() {
            let config = self
                .host_source
                .as_ref()
                .map(|s| s.ssh_config.clone())
                .unwrap_or_default();
            let (resolved, _, _) = emuterra_core::resolve_alias_with_config(&alias, &config);
            (resolved.hostname, resolved.port, resolved.user, true)
        } else {
            (
                bookmark.hostname.clone(),
                bookmark.port,
                bookmark.user.clone(),
                false,
            )
        };
        let initial = crate::connect_dialog::Initial {
            host: hostname,
            port: port.to_string(),
            user,
            password: None,
            identity_file: bookmark.identity_file.clone().unwrap_or_default(),
            proxy_jump: bookmark
                .passthrough
                .get("proxy_jump")
                .and_then(toml::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            name: alias.clone(),
            folder,
            save: true,
            auth_mode: None,
            legacy: None,
            editing: true,
            connected: false,
        };
        self.connect_editing = Some(alias.clone());
        let modal = crate::connect_dialog::modal_with(&self.connect_defaults, &initial);
        self.open_modal(modal, crate::icons::dialog_icon("dialog.edit-session"));
        if from_config {
            self.note = tr!("status.bookmark-values-from-config", "alias" => &alias.to_string());
        }
        true
    }

    /// Deletes an empty **folder**, offering an eight-second Undo.
    ///
    /// ## A folder that holds hosts is **refused**
    ///
    /// Removing the folder would take the hosts out of the tree with it, and
    /// a person who asked to remove a folder did not ask to remove the hosts
    /// in it. The refusal **says how many** hosts are in it, and it writes
    /// **nothing**: the file is byte for byte what it was.
    ///
    pub fn delete_folder(&mut self, path: &str) -> bool {
        let Some(store) = self.bookmark_store() else {
            self.note = tr!("status.bookmarks-not-readable");
            return false;
        };
        let hosts = match store.hosts_in_folder(path) {
            Ok(n) => n,
            Err(e) => {
                self.note = tr!("status.bookmarks-read-failed", "e" => &e.to_string());
                return false;
            }
        };
        if hosts > 0 {
            self.note = tr!(
                FOLDER_HOSTS_KEYS[host_count_row(hosts)],
                "path" => path,
                "hosts" => &hosts.to_string()
            );
            return false;
        }
        let folder = match store.folders() {
            Ok(folders) => folders.into_iter().find(|folder| folder.path == path),
            Err(error) => {
                self.note = tr!("status.bookmarks-read-failed", "e" => &error.to_string());
                return false;
            }
        };
        let Some(folder) = folder else { return false };
        match store.remove_folder(path) {
            Ok(_) => {
                self.offer_undo_delete(super::super::UndoDelete::Folder(folder), path);
                self.refresh_tree();
                true
            }
            Err(error) => {
                self.note = tr!("status.bookmarks-read-failed", "e" => &error.to_string());
                false
            }
        }
    }

    /// Deletes a bookmark immediately and keeps its complete record for Undo.
    pub(crate) fn delete_bookmark_with_undo(&mut self, alias: &str) -> bool {
        let Some(store) = self.bookmark_store() else {
            self.note = tr!("status.bookmarks-not-writable");
            return false;
        };
        let bookmark = match store.load() {
            Ok(bookmarks) => bookmarks
                .into_iter()
                .find(|bookmark| bookmark.name == alias),
            Err(error) => {
                self.note = tr!("status.bookmarks-read-failed", "e" => &error.to_string());
                return false;
            }
        };
        let Some(bookmark) = bookmark else {
            return false;
        };
        match store.remove(alias) {
            Ok(_) => {
                self.offer_undo_delete(super::super::UndoDelete::Bookmark(bookmark), alias);
                self.refresh_tree();
                true
            }
            Err(error) => {
                self.note = tr!("status.bookmarks-read-failed", "e" => &error.to_string());
                false
            }
        }
    }

    /// **Duplicates** the selected host, under a name that is not taken.
    pub fn duplicate_selected_host(&mut self) -> bool {
        let Some(alias) = self.selected_host_alias() else {
            self.note = tr!("status.no-host-selected");
            return false;
        };
        let Some(store) = self.bookmark_store() else {
            self.note = tr!("status.bookmarks-not-writable");
            return false;
        };
        let bookmarks = match store.load() {
            Ok(b) => b,
            Err(e) => {
                self.note = tr!("status.bookmarks-read-failed", "e" => &e.to_string());
                return false;
            }
        };
        let taken: Vec<String> = bookmarks.iter().map(|b| b.name.clone()).collect();
        let name = crate::tree_menu::duplicate_name(&alias, |c| taken.iter().any(|t| t == c));
        match store.duplicate_bookmark(&alias, &name) {
            Ok(_) => {
                self.refresh_tree();
                self.note = tr!("status.bookmark-copied", "alias" => &alias.to_string(), "name" => &name.to_string());
                true
            }
            Err(e) => {
                self.note = e.to_string();
                false
            }
        }
    }
}
impl TerminalApp {
    /// Writes the request's bookmark, through the **store**.
    ///
    /// The store is the only place in the program allowed to write
    /// `bookmarks.toml`, and it is built with the settings file so the
    /// window's save and the CLI's save write the file the same way.
    pub(crate) fn save_connect_bookmark(
        &mut self,
        request: &crate::connect_dialog::ConnectRequest,
    ) -> Result<String, String> {
        let Some(store) = self.bookmark_store() else {
            return Err(tr!("status.bookmark-store-missing").to_string());
        };
        // An **edit** writes over the host it was opened for, and a **new**
        // session refuses a name that is taken.
        let bookmark = match self.connect_editing.clone() {
            Some(alias) => crate::connect_dialog::save_editing(&store, request, &alias)
                .map_err(|e| e.to_string())?,
            None => crate::connect_dialog::save(&store, request).map_err(|e| e.to_string())?,
        };
        // The sidebar is the **visible** proof that the bookmark exists, so the
        // tree is re-read: a bookmark that was written and does not appear is a
        // bookmark nobody can reach.
        self.refresh_tree();
        Ok(bookmark.name)
    }

    /// The alias of the **selected** host row, if there is one.
    ///
    /// The tree row's **label** is the host's alias — `the_tree` in `main.rs`
    /// builds it that way — so the panel opens the host the person clicked.
    pub fn selected_host_alias(&self) -> Option<String> {
        let i = self.selected_row?;
        let row = self.tree.get(i)?;
        if !matches!(row.kind, chrome::RowKind::Session) {
            return None;
        }
        Some(row.label.clone())
    }

    /// Opens the panel of one host.
    ///
    /// A host the program does not know is a **note in the status strip**, not a
    /// panel with nothing in it: an empty panel looks like a host with nothing
    /// to say, and the difference matters.
    pub fn open_host_details(&mut self, alias: &str) -> bool {
        let Some(source) = self.host_source.clone() else {
            self.note = tr!("status.host-panel-unavailable");
            return false;
        };
        // The **agent** is read **here** and not at start-up: a socket that is
        // not there fails at once, and a window that paid for it on every start
        // would be slower for a panel nobody opened.
        let mut source = source;
        if source.agent.is_none() {
            source.agent = emuterra_core::host_details::AgentSnapshot::read_blocking(
                &emuterra_sshcore::AgentSource::Environment,
            );
        }
        match crate::host_details_dialog::HostPanel::open(alias, &source) {
            Ok(panel) => {
                self.host_panel = Some(panel);
                // The **session sheet** opens with the panel: the form over the
                // same host, built from the **same** details the panel mints its
                // key from, and the host's **bookmark**, read through the store
                // — the sheet's writable model. Neither holds a
                // second image of the files: the sheet's fields are rebuilt from
                // these facts, and the window keeps only the sheet's own pending
                // edits.
                let bookmark = self.bookmark_store().and_then(|store| {
                    store
                        .load()
                        .ok()?
                        .into_iter()
                        .find(|bookmark| bookmark.name == alias)
                });
                // INVARIANT: the panel was put in by **this** call, a few
                // lines above, and nothing took it out in between.
                let details = self.host_panel.as_ref().expect("the panel was just put in");
                // The startup macro's row shows a **name**, and the bookmark holds
                // a sealed blob. The window opens it here, once, so the sheet reads
                // a word — and reads the redaction rather than *None* when this
                // machine cannot open it, which is what keeps a press of OK from
                // wiping a macro nobody chose to remove.
                let startup = self.startup_macro_state(bookmark.as_ref());
                let mut sheet =
                    crate::session_sheet::SessionSheet::new(details.details().clone(), bookmark);
                sheet.set_startup_macro(startup);
                self.session_sheet = Some(sheet);
                // The panel over the grid **is** the sheet now — the four
                // tabs, the tab's fields, the panel's own actions and the
                // foot, built from the sheet and the panel here, and rebuilt
                // from them by every later button.
                // The old snapshot rows are gone with the modal builder the
                // panel keeps for itself.
                let modal = self
                    .sheet_modal()
                    // INVARIANT: the sheet was put in by **this** call and the
                    // panel is still there; the modal is built from the two.
                    .expect("the sheet and the panel were just put in");
                self.open_modal(modal, crate::icons::dialog_icon("dialog.host-details"));
                true
            }
            Err(e) => {
                self.note = e.to_string();
                false
            }
        }
    }

    /// Starts the **unlock** of the store behind the host panel.
    ///
    /// The question — the master password — is asked on a **worker**: the
    /// window's event loop draws the panels, and a store that asked from the
    /// thread that draws them would wait for an answer only that thread can
    /// give. The panel gives way to the question, and the panel comes back
    /// when the answer arrives ([`Self::tick_vault_unlock`]).
    pub(crate) fn start_vault_unlock(&mut self) {
        let Some(source) = self.host_source.clone() else {
            return;
        };
        let Some(alias) = self
            .host_panel
            .as_ref()
            .map(|panel| panel.alias().to_string())
        else {
            return;
        };
        self.vault_unlock = Some(crate::vault_unlock::VaultUnlockWorker::start(
            &alias,
            source.store,
        ));
        // The panel gives way to the question: two panels over one keyboard is
        // a window where the next keystroke goes somewhere the person did not
        // choose.
        self.close_modal();
    }

    /// Takes what the unlock worker has said and puts it on the screen.
    ///
    /// Called every frame: the worker's answer arrives on a channel, and the
    /// window is the only thing that reads it.
    ///
    /// The panel comes back **either way**: after an unlock it can answer, and
    /// after a refusal it says why — the store's note is drawn, so a person
    /// who dismissed the question is not left with "no saved password".
    pub(crate) fn tick_vault_unlock(&mut self) -> bool {
        let (alias, outcome) = {
            let Some(worker) = self.vault_unlock.as_mut() else {
                return false;
            };
            let Some(outcome) = worker.drain() else {
                return false;
            };
            (worker.alias().to_string(), outcome)
        };
        self.vault_unlock = None;
        self.note = match outcome {
            Ok(()) => tr!("status.vault-unlocked").to_string(),
            Err(_) => tr!("status.vault-still-locked").to_string(),
        };
        // The panel is opened **again**: the details are read once more, and
        // this time the store can answer.
        self.open_host_details(&alias);
        true
    }

    /// Whether the host panel is open.
    pub fn host_panel_is_open(&self) -> bool {
        self.host_panel.is_some()
    }

    /// The host panel's state, if it is open.
    pub fn host_panel(&self) -> Option<&crate::host_details_dialog::HostPanel> {
        self.host_panel.as_ref()
    }

    /// A **button** of the sheet was pressed.
    ///
    /// Every way a press reaches it — the keyboard's `Enter` on a buttons row
    /// ([`TerminalApp::modal_chosen`]), a click on a button in the hit map and
    /// the foot's default — answers here, so the keyboard and the pointer keep
    /// answering alike.
    ///
    /// ## The three faces of the row
    ///
    /// The sheet's single actions row carries the panel's **side effects**
    /// (*Show*, *Copy*, *Forget* — they happen at once), the
    /// **give-ways** (*Import…* for a host with no bookmark, the rotation, the
    /// *Save as preset…* form — the panel is closed because the next form owns
    /// the keyboard) and *Close*; the **foot** carries Save · Cancel,
    /// the page's own. The foot's *OK* commits and closes **only when nothing
    /// stayed pending** — a value the write refused keeps its pending value and
    /// its row's sentence, and a sheet that
    /// closed over them would take the work with it. *Cancel* drops everything
    /// and closes; the rows are rebuilt from the files' truth by
    /// [`Self::rebuild_host_panel`].
    pub(crate) fn host_panel_button(&mut self, button: String) {
        use crate::host_details_dialog as panel;
        let Some(state) = self.host_panel.as_mut() else {
            return;
        };
        match button.as_str() {
            // **Unlock**: the store is locked and cannot answer, so the panel
            // asks for the master password — on a **worker**, because the
            // question waits for an answer the event loop has to give.
            panel::UNLOCK => {
                self.start_vault_unlock();
            }
            // **OK** (in window clothes): commit, then close —
            // but only if nothing stayed pending. A write that was refused
            // leaves its value pending and its sentence on the row, and the
            // sheet stays open for the next OK.
            "ok" => {
                self.session_sheet_commit();
                if self
                    .session_sheet
                    .as_ref()
                    .is_some_and(|sheet| sheet.has_pending())
                {
                    self.rebuild_host_panel();
                } else {
                    self.close_modal();
                }
            }
            // **Cancel**: the pending values are dropped (the sheet keeps what
            // its `Wrote` says about earlier writes) and the sheet closes.
            "cancel" => {
                self.session_sheet_cancel();
                self.close_modal();
            }
            // **Browse…** beside the key file: the same picker as New session's.
            crate::connect_dialog::BROWSE => self.browse_for_connect_key(),
            panel::SHOW => {
                // The sheet's *Show*: the same reveal on the same clock — and
                // the row that answers for it is the panel's, so a press the
                // sheet cannot honour (no saved password) reveals nothing.
                state.sheet_show();
                self.rebuild_host_panel();
            }
            panel::HIDE => {
                state.hide();
                self.rebuild_host_panel();
            }
            panel::COPY => {
                // The sheet's *Copy*: the typed value when there is one, the
                // saved one otherwise, and the sheet says which.
                match self.session_sheet.as_ref() {
                    Some(sheet) => match state.sheet_copy(sheet, self.clipboard.as_mut()) {
                        Ok(copied) => self.note = copied.sentence(),
                        Err(why) => self.note = why.to_string(),
                    },
                    None => self.note = tr!("status.sheet-not-open").to_string(),
                }
            }
            panel::FORGET => {
                // The sheet's *Forget*: the store's deletion **before** the
                // sheet says the password is gone — the order the panel's own
                // *Forget* keeps, so a refusal leaves the sheet saying the
                // password is still saved.
                //
                // The two borrows are the two models: the panel's (which
                // deletes) and the sheet's (which learns). They are disjoint
                // fields of the window, so both are taken and neither method
                // runs through `self` while the other is out.
                let note = match self.session_sheet.as_mut() {
                    Some(sheet) => state.sheet_forget(sheet),
                    None => Ok(()),
                };
                let outcome = note.err();
                if let Some(why) = outcome {
                    self.note = why.to_string();
                } else {
                    self.note = tr!("status.password-forgotten");
                }
                // The group and the actions follow: a store with no password
                // has no rows about one.
                self.rebuild_host_panel();
            }
            panel::ROTATE | panel::INSTALL => {
                // The **rotation**. The panel gives way to it: the
                // rotation's own panel shows the five steps, and two panels
                // over one keyboard is a window where the next keystroke
                // goes somewhere the person did not choose.
                let alias = state.alias().to_string();
                self.host_panel = None;
                self.close_modal();
                self.open_rotation(&alias);
            }
            panel::REMOTE_KEYS => {
                let alias = state.alias().to_string();
                self.host_panel = None;
                self.close_modal();
                self.open_remote_keys(&alias);
            }
            panel::SAVE_AS_PRESET => {
                // The **preset**: the form that asks for the name and saves the
                // host's session settings. The panel gives way to it: two
                // panels over one keyboard is a window where the next keystroke
                // goes somewhere the person did not choose.
                let alias = state.alias().to_string();
                self.host_panel = None;
                self.close_modal();
                self.open_save_preset(&alias);
            }
            // **Import**: the host with no bookmark gets one.
            // The sheet gives way to the **import checklist** — the same
            // checklist the host manager's *Import…* opens, and the one that
            // writes the host's own bookmark — and the host the sheet was
            // opened for is ticked in it, because the sheet said *import it*
            // and the checklist that opened with it unticked would ask the
            // person to find it again.
            crate::session_sheet::IMPORT_ACTION => {
                let alias = state.alias().to_string();
                self.host_panel = None;
                self.close_modal();
                self.open_import_checklist_for(&alias);
            }
            panel::CLOSE => {
                self.close_modal();
            }
            _ => {}
        }
    }

    /// The host panel's form was **submitted** — the two typed passwords.
    ///
    /// The values are read from the panel and handed over **as they are**: they
    /// are turned into a `Secret` by the panel, and a `Secret` is what the store
    /// gets. They never become a `ModalResult`, whose `Debug` would print them.
    pub(crate) fn host_panel_submit(&mut self, values: Vec<(String, String)>) {
        let Some(state) = self.host_panel.as_mut() else {
            return;
        };
        let first = value_of(&values, "new-password");
        let second = value_of(&values, "confirm-password");
        if let Err(why) = state.save_password(first, second) {
            self.note = why.to_string();
        } else {
            self.note = tr!("status.password-saved");
        }
        self.rebuild_host_panel();
    }

    /// Puts the panel's current state back on the screen.
    pub(crate) fn rebuild_host_panel(&mut self) {
        let Some(modal) = self.sheet_modal() else {
            return;
        };
        self.replace_modal(modal);
    }

    /// The same, with the **focus on the strip**.
    ///
    /// The tab changed, and the strip is what changed: the focus follows it,
    /// so the person who moved the tab is looking at the strip they moved —
    /// and not at a field of the new tab that happens to sit where the old
    /// field was.
    pub(crate) fn rebuild_host_panel_on_the_strip(&mut self) {
        let Some(modal) = self.sheet_modal() else {
            return;
        };
        // A section chosen with the keyboard on the list leaves the keyboard on the
        // list; any other way in puts it on the first control of the section.
        let on_list = self
            .modal
            .as_ref()
            .is_some_and(|m| matches!(m.focused(), Some(crate::modal::ModalRow::Nav { .. })));
        self.replace_modal(modal);
        if let Some(modal) = self.modal.as_mut() {
            let target = if on_list {
                modal
                    .rows
                    .iter()
                    .position(|row| matches!(row, crate::modal::ModalRow::Nav { .. }))
            } else {
                modal.rows.iter().position(|row| row.focusable())
            };
            if let Some(index) = target {
                modal.focus = index;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The report: a host typed as `ssh user@host` and saved from the offer
    /// must not come back as a bookmark that asks for a password — the key
    /// that was already in place is the one the connect tries first.
    #[test]
    fn a_typed_key_login_saves_a_bookmark_whose_plan_tries_the_default_key_first() {
        let command = emuterra_session::typed_ssh::parse_typed_ssh("ssh deploy@192.0.2.10")
            .expect("the typed command parses");
        let initial = typed_ssh_initial(&command);
        // No password was captured and no `-i` was given: the form must not
        // invent a key, and it must not open in a state that forces a password.
        assert!(initial.identity_file.is_empty());
        assert!(initial.save, "the offer's Save asks for a bookmark");

        let defaults = crate::connect_dialog::Defaults::default();
        let modal = crate::connect_dialog::modal_with(&defaults, &initial);
        let request = crate::connect_dialog::read(&modal.submit(), &defaults)
            .expect("the form's own values read back");

        let dir = tempfile::tempdir().expect("a temporary directory");
        let bookmarks = dir.path().join("bookmarks.toml");
        let config = dir.path().join("config");
        std::fs::write(&config, "").expect("an empty ssh config");
        let store = emuterra_session::bookmarks::BookmarkStore::new(bookmarks.clone());
        let bookmark = crate::connect_dialog::save(&store, &request).expect("the bookmark saves");
        assert!(
            bookmark.identity_file.is_none(),
            "nothing was typed, so the bookmark names no key of its own yet"
        );

        let home = tempfile::tempdir().expect("a temporary home");
        std::fs::create_dir_all(home.path().join(".ssh")).expect("the .ssh directory");
        std::fs::write(home.path().join(".ssh").join("id_ed25519"), "not a key")
            .expect("the key file");

        let target = emuterra_core::target_for(&bookmark.name, &config, Some(&bookmarks))
            .expect("the bookmark is a target")
            .target;
        let resolved = crate::connect::resolve_target(&target, &config);
        let plan = emuterra_core::connect::auth_plan_for(&resolved, Some(home.path()), 3);
        let key_at = plan
            .steps
            .iter()
            .position(|step| {
                matches!(
                    step,
                    emuterra_sshcore::AuthStep::PublicKeyFile(path)
                        if *path == home.path().join(".ssh").join("id_ed25519")
                )
            })
            .expect("the default key is tried");
        let password_at = plan
            .steps
            .iter()
            .position(|step| matches!(step, emuterra_sshcore::AuthStep::Password { .. }))
            .expect("the password is still there as a fallback");
        assert!(
            key_at < password_at,
            "the key must be tried before any password: {:?}",
            plan.steps
        );
    }
}
