use super::*;

impl TerminalApp {
    /// Starts the **edit worker** — over the session's own connection.
    ///
    /// The worker is started **once**: a second edit reuses the one that is
    /// there, because dropping a worker that is in the middle of a fetch
    /// would make the window **wait** for the network.
    ///
    /// `false` when the session has no remote side — there is then nothing to
    /// edit, and the window says so.
    pub(crate) fn start_edit_worker(&mut self) -> bool {
        self.start_edit_worker_on(None)
    }

    /// Starts the **edit worker** over a session the caller names.
    ///
    /// ## Why the session is an argument
    ///
    /// Because the answer of a file dialog is late: the *Open* of a remote
    /// file fetches it over the session the browser was showing when the
    /// dialog was asked, and not over whichever tab became active while the
    /// person chose the destination. `None` is the window's own rule — the
    /// active pane — for the flows that are not delayed.
    pub(crate) fn start_edit_worker_on(&mut self, pane: Option<usize>) -> bool {
        if self.edit_worker.is_some() {
            return true;
        }
        let Some(index) = pane.or_else(|| self.active_pane_index()) else {
            return false;
        };
        // **SCP mode** has no SFTP channel: this feature needs one, and the
        // strip says so instead of failing later with the refusal.
        if self
            .panes
            .get(index)
            .is_some_and(|target| target.session.is_scp())
        {
            self.note = tr!("status.scp-needs-sftp");
            return false;
        }
        let Some(channels) = self
            .panes
            .get(index)
            .and_then(|target| target.session.sync_channels())
        else {
            return false;
        };
        let subsystem = self.settings.bool_or_default("ssh.sftp_subsystem");
        let settings = self.settings.clone();
        let edit = emuterra_core::edit::EditSettings::from_settings(&settings);
        // The **name** the worker answers under: the browser's alias for the
        // session showing, and the pane's own tab title for a session named
        // by the caller — the two are the host's name, and a fetch that
        // arrives under another host's name would be a lie in the panel.
        let alias = match pane {
            Some(_) => self
                .panes
                .get(index)
                .map(|target| target.tab.title.clone())
                .unwrap_or_else(|| "session".to_string()),
            None => self
                .sftp
                .as_ref()
                .and_then(|browser| browser.alias())
                .unwrap_or("session")
                .to_string(),
        };
        self.edit_worker = Some(crate::edit_worker::EditWorker::start(
            channels,
            subsystem,
            settings,
            alias,
            edit.editor,
            edit.poll_ms,
        ));
        true
    }

    /// The Files tab's list was **activated** — a double click or `Enter`.
    ///
    /// The **remote** side follows `sftp.double_click_action`, and the
    /// **local** side does nothing: a file of this machine is opened by the
    /// program that owns it, and the Files tab is not that program.
    ///
    /// The panel **stays open**: the activation is a question about one file,
    /// and the pane around it is still there.
    pub(crate) fn files_activation(&mut self, key: &str, index: usize) -> bool {
        if !self.files_page_is_shown() {
            return false;
        }
        match key {
            crate::transfer_queue::REMOTE_LIST => {
                self.files_double_click(index);
                true
            }
            crate::transfer_queue::LOCAL_LIST => {
                // `Enter` on a local **folder** goes into it; on a file it does
                // nothing (the file's own program opens it, not this tab).
                let is_dir = self
                    .files
                    .as_ref()
                    .and_then(|tab| tab.local.rows().get(index))
                    .is_some_and(|row| row.entry.kind.is_dir());
                if is_dir {
                    self.files_double_click_local(index);
                }
                true
            }
            crate::transfer_queue::QUEUE_LIST => {
                self.files_queue_activate(index);
                true
            }
            _ => false,
        }
    }

    /// The **Edit** row — the entry under the cursor is edited.
    pub fn files_edit(&mut self) {
        if self.files_focus_side() == crate::transfer_queue::PaneSide::Local {
            // A local file needs no fetch: it is opened where it is.
            let file = self.files.as_ref().and_then(|tab| {
                let row = tab.local.cursor()?;
                (!row.entry.kind.is_dir()).then(|| tab.local_path.join(&row.entry.name))
            });
            let Some(path) = file else {
                self.note = tr!("file-ops.no-entry");
                return;
            };
            let shown = path.to_string_lossy().into_owned();
            self.note = match self.file_opener.open_file(&path) {
                Ok(()) => tr!("files.opened", "path" => &shown),
                Err(why) => tr!(
                    "file-ops.refused",
                    "operation" => tr!("file-ops.operation.stat").as_str(),
                    "path" => shown.as_str(),
                    "reason" => why.to_string().as_str()
                ),
            };
            return;
        }
        let Some(path) = self.files_remote_cursor_path() else {
            self.note = tr!("file-ops.no-entry");
            return;
        };
        self.files_edit_start(path);
    }

    /// Starts the edit of a file on the server.
    pub(crate) fn files_edit_start(&mut self, path: String) {
        if !self.start_edit_worker() {
            self.note = tr!("edit.no-remote");
            return;
        }
        let asked = self.edit_worker.as_ref().is_some_and(|worker| {
            worker.send(crate::edit_worker::EditRequest::Edit {
                remote: path.clone(),
            })
        });
        if !asked {
            self.note = tr!("edit.no-remote");
            return;
        }
        self.edit_target = Some(path);
        self.note = tr!("edit.started");
    }

    /// A **double click** on a row of the Files tab's remote pane.
    ///
    /// The **setting** decides, by the same rule as the sidebar's browser:
    /// `preview` edits a text file and downloads anything else, `download`
    /// fetches the file, and `ask` asks the person.
    /// There is **no** "edit" value — the *Edit* row is a row of its own.
    ///
    /// The **index** is the row that was activated — the row under the
    /// pointer, and not the cursor, which is where the keyboard is.
    pub fn files_double_click(&mut self, index: usize) {
        let Some(path) = self.files_remote_path_at(index) else {
            self.note = tr!("file-ops.no-entry");
            return;
        };
        let name = path.rsplit('/').next().unwrap_or(&path).to_string();
        match self.sftp_open_choice(&name) {
            crate::sftp_pane::OpenChoice::Edit => self.files_edit_start(path),
            crate::sftp_pane::OpenChoice::Download => self.files_download(path),
            crate::sftp_pane::OpenChoice::Ask => {
                self.edit_panel_from_sftp = false;
                self.files_ask(path);
            }
        }
    }

    /// A **double click** on a row of the **local** pane.
    ///
    /// The file is **this machine's own**, so there is nothing to download and
    /// nothing to ask: the operating system's own opener opens it, the same
    /// door the program's own files are opened with.
    ///
    /// The **rule** is not here — which gesture means what is the schema's
    /// own key (`sftp.double_click_action`), and this is the local side of
    /// it.
    pub fn files_double_click_local(&mut self, index: usize) {
        let Some(tab) = self.files.as_ref() else {
            return;
        };
        let Some(row) = tab.local.rows().get(index) else {
            return;
        };
        let path = tab.local_path.join(&row.entry.name);
        if row.entry.kind.is_dir() {
            // A **folder** is not a file the operating system opens.
            self.files_read_local(path);
            return;
        }
        let shown = path.to_string_lossy().into_owned();
        match self.file_opener.open_file(&path) {
            Ok(()) => self.note = tr!("files.opened", "path" => &shown),
            Err(reason) => {
                self.note = tr!("files.open-failed", "path" => &shown, "reason" => &reason)
            }
        }
    }

    /// **Downloads** a file from the server into the local pane's folder.
    pub(crate) fn files_download(&mut self, path: String) {
        if !self.start_edit_worker() {
            self.note = tr!("edit.no-remote");
            return;
        }
        // The destination is the **local pane's** folder, and the pane is
        // built when it is not open: a double click in the SFTP side tab must
        // not need the Files tab to have been opened first. A local folder
        // that cannot be read still has a path, and the transfer says what
        // went wrong.
        self.ensure_files_tab();
        let name = path.rsplit('/').next().unwrap_or("file").to_string();
        let Some(local) = self.files.as_ref().map(|tab| tab.local_path.join(&name)) else {
            self.note = tr!("edit.no-local");
            return;
        };
        let asked = self.edit_worker.as_ref().is_some_and(|worker| {
            worker.send(crate::edit_worker::EditRequest::Fetch {
                remote: path,
                local,
            })
        });
        if !asked {
            self.note = tr!("edit.no-remote");
            return;
        }
        self.note = tr!("edit.downloading");
    }

    /// **Asks** what to do with the file the person double-clicked.
    pub(crate) fn files_ask(&mut self, path: String) {
        self.edit_panel = Some(EditPanel::Ask { path });
        let panel = crate::modal::Modal::new(
            tr!("edit.ask.title"),
            vec![
                crate::modal::ModalRow::Text(tr!("edit.ask.text")),
                crate::modal::ModalRow::Buttons {
                    buttons: vec![
                        // **Open in the editor** is the action the panel
                        // exists for.
                        crate::modal::ModalButton::new(EDIT_OPEN, tr!("edit.ask.open")).primary(),
                        crate::modal::ModalButton::new(EDIT_DOWNLOAD, tr!("edit.ask.download")),
                        crate::modal::ModalButton::new(
                            crate::file_ops_dialog::CANCEL,
                            tr!("button-cancel"),
                        ),
                    ],
                    selected: 0,
                },
            ],
        )
        .with_help_kind("edit-files-ask");
        self.open_modal(panel, crate::icons::dialog_icon("dialog.files-edit"));
    }

    /// Whether an **edit panel** is open.
    pub fn edit_panel_is_open(&self) -> bool {
        self.edit_panel.is_some()
    }

    /// The **conflict** panel — the server's file changed.
    ///
    /// **Public** so that the panel's **foot** can be checked from outside
    /// the window: the default button is a fact about the panel, and a
    /// panel that cannot be opened on its own cannot be claimed about.
    pub fn files_edit_conflict(&mut self, path: String) {
        let name = path.rsplit('/').next().unwrap_or("file").to_string();
        self.edit_panel = Some(EditPanel::Conflict { path: path.clone() });
        let panel = crate::modal::Modal::new(
            tr!("edit.conflict.title"),
            vec![
                crate::modal::ModalRow::Text(tr!("edit.conflict.text")),
                crate::modal::ModalRow::Input {
                    key: crate::file_ops_dialog::NAME.to_string(),
                    label: tr!("edit.conflict.label"),
                    field: crate::field::Field::with_text(&format!("{name}.new")),
                },
                crate::modal::ModalRow::Buttons {
                    buttons: vec![
                        // The two destructive answers: *Overwrite* throws the
                        // server's copy away and *Discard* throws the person's
                        // copy away. **Save as…** is the one that keeps both,
                        // so it is the panel's primary action.
                        crate::modal::ModalButton::new(
                            EDIT_OVERWRITE,
                            tr!("edit.conflict.overwrite"),
                        )
                        .destructive_primary(),
                        crate::modal::ModalButton::new(EDIT_SAVE_AS, tr!("edit.conflict.save-as"))
                            .primary(),
                        crate::modal::ModalButton::new(EDIT_DISCARD, tr!("edit.conflict.discard"))
                            .destructive_primary(),
                        crate::modal::ModalButton::new(
                            crate::file_ops_dialog::CANCEL,
                            tr!("button-cancel"),
                        ),
                    ],
                    // **The default is *Save as…*** — the answer that keeps
                    // **both** copies, and the panel's own primary action.
                    // The two danger answers sit at **0** (*Overwrite*) and
                    // **2** (*Discard*), so a stray `Enter` can never be the
                    // one that throws a copy away.
                    selected: 1,
                },
            ],
        )
        .with_help_kind("edit-files-edit-conflict");
        self.open_modal(panel, crate::icons::dialog_icon("dialog.files-conflict"));
    }

    /// Closes an **edit panel** and puts the Files tab's panel back.
    ///
    /// The panel was **in** the Files tab, and the tab's own panel — with its
    /// two panes and its queue — is where the person goes back to.
    pub(crate) fn close_edit_panel(&mut self) {
        self.edit_panel = None;
        let from_sftp = std::mem::take(&mut self.edit_panel_from_sftp);
        self.close_modal();
        if !from_sftp && self.files.is_some() {
            self.show_files_page();
        }
    }

    /// A button of an **edit panel** was pressed.
    pub fn edit_button(&mut self, button: &str, values: &[(String, String)]) -> bool {
        let Some(panel) = self.edit_panel.clone() else {
            return false;
        };
        match (button, panel) {
            (EDIT_OPEN, EditPanel::Ask { path }) => {
                self.close_edit_panel();
                self.files_edit_start(path);
                true
            }
            (EDIT_DOWNLOAD, EditPanel::Ask { path }) => {
                let from_sftp = self.edit_panel_from_sftp;
                let name = path.rsplit('/').next().unwrap_or("file").to_string();
                self.close_edit_panel();
                if from_sftp {
                    // The browser's *Open* → *Download* asks **where** too,
                    // the same dialog as its *Download…* row.
                    self.open_sftp_open_download(path, name);
                } else {
                    self.files_download(path);
                }
                true
            }
            (EDIT_OVERWRITE, EditPanel::Conflict { .. }) => {
                self.close_edit_panel();
                self.edit_answer(emuterra_core::edit::ConflictChoice::Overwrite);
                true
            }
            (EDIT_SAVE_AS, EditPanel::Conflict { .. }) => {
                let name = value_of(values, crate::file_ops_dialog::NAME).to_string();
                self.close_edit_panel();
                self.edit_answer(emuterra_core::edit::ConflictChoice::SaveAs(name));
                true
            }
            (EDIT_DISCARD, EditPanel::Conflict { .. }) => {
                self.close_edit_panel();
                self.edit_answer(emuterra_core::edit::ConflictChoice::Discard);
                true
            }
            (crate::file_ops_dialog::CANCEL, _) => {
                self.close_edit_panel();
                true
            }
            _ => false,
        }
    }

    /// Sends the **answer** to the conflict to the worker.
    pub(crate) fn edit_answer(&mut self, choice: emuterra_core::edit::ConflictChoice) {
        let asked = self
            .edit_worker
            .as_ref()
            .is_some_and(|worker| worker.send(crate::edit_worker::EditRequest::Resolve { choice }));
        if !asked {
            self.note = tr!("edit.no-remote");
        }
    }
}
impl TerminalApp {
    /// Takes the **answers** the edit worker has given, and applies them.
    ///
    /// The drain is **not** a wait: the answers that have arrived are applied,
    /// and the ones that have not are waited for on the **next** frame.
    pub fn collect_edit_events(&mut self) -> bool {
        let Some(worker) = self.edit_worker.as_mut() else {
            return false;
        };
        let events = worker.drain();
        if events.is_empty() {
            return false;
        }
        for event in events {
            match event {
                crate::edit_worker::EditEvent::Fetched { remote, local } => {
                    // The browser's **Open** outcome: the file the download
                    // dialog confirmed is opened with the window's own opener,
                    // and every other fetch keeps the download's own sentence.
                    if !self.sftp_open_fetched(&local) {
                        self.note = tr!("edit.downloading");
                    }
                    let _ = remote;
                }
                crate::edit_worker::EditEvent::Editing { remote, .. } => {
                    self.note = tr!("edit.started");
                    self.edit_target = Some(remote);
                }
                crate::edit_worker::EditEvent::Uploaded { remote } => {
                    self.note = tr!("edit.uploaded", "path" => &remote);
                }
                crate::edit_worker::EditEvent::SavedAs { path, .. } => {
                    self.note = tr!("edit.saved-as", "path" => &path);
                }
                crate::edit_worker::EditEvent::Discarded { remote } => {
                    self.note = tr!("edit.discarded", "path" => &remote);
                }
                crate::edit_worker::EditEvent::Conflict { remote } => {
                    self.files_edit_conflict(remote);
                }
                crate::edit_worker::EditEvent::Finished { remote } => {
                    self.note = tr!("edit.finished", "path" => &remote);
                    self.edit_target = None;
                }
                crate::edit_worker::EditEvent::Failed { reason } => {
                    self.note = tr!("edit.failed", "reason" => &reason);
                }
            }
        }
        true
    }

    /// Asks the server for the attributes of the entry under the cursor.
    pub(crate) fn files_stat_request(&mut self, purpose: crate::file_ops_dialog::StatPurpose) {
        let Some((name, _)) = self.files_remote_cursor() else {
            self.note = tr!("file-ops.no-entry");
            return;
        };
        let Some(directory) = self.files_remote_directory() else {
            self.note = tr!("file-ops.no-remote");
            return;
        };
        let path = crate::file_ops_dialog::join_remote(&directory, &name);
        let asked = self
            .sftp
            .as_mut()
            .and_then(|pane| pane.worker_mut())
            .map(|worker| worker.stat(&path))
            .unwrap_or(false);
        if !asked {
            self.note = tr!("file-ops.no-remote");
            return;
        }
        self.file_ops_from_sftp = false;
        self.file_ops_stat = Some(purpose);
    }
}

// ── The edit of a remote file ───────────────────────────

/// The **panel** the edit is asking.
///
/// ## Why the panel is a **kind** and not a sentence
///
/// Because the two questions are two **facts**: the double click asked what to
/// do with a file, and the server's file changed under the person's hands.
/// They have different answers, and the window has to know which one it is
/// looking at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditPanel {
    /// The double click **asked** what to do with the file — *open in the
    /// editor* or *download*.
    Ask {
        /// The file on the server.
        path: String,
    },
    /// The server's file **changed** since it was fetched — *overwrite*,
    /// *save as …* or *discard*.
    Conflict {
        /// The file on the server.
        path: String,
    },
}

/// The button that opens the file in the editor.
pub const EDIT_OPEN: &str = "edit-open";
/// The button that downloads the file.
pub const EDIT_DOWNLOAD: &str = "edit-download";
/// The button that replaces the server's file.
pub const EDIT_OVERWRITE: &str = "edit-overwrite";
/// The button that writes the copy somewhere else.
pub const EDIT_SAVE_AS: &str = "edit-save-as";
/// The button that throws the copy away.
pub const EDIT_DISCARD: &str = "edit-discard";
