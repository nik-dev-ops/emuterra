use super::*;

impl TerminalApp {
    /// Makes the private copies of edited files under `directory` — a test's
    /// own, so that nothing is written to this machine's cache.
    #[doc(hidden)]
    pub fn set_edit_cache_dir(&mut self, directory: std::path::PathBuf) {
        self.edit_cache = directory;
    }

    /// The pane at `index` and the connection it has now.
    pub(crate) fn connection_of(&self, index: usize) -> Option<Connection> {
        let pane = self.panes.get(index)?;
        Some(Connection {
            pane: pane.id,
            channels: pane
                .session
                .sync_channels()
                .map(|channels| std::sync::Arc::downgrade(&channels)),
        })
    }

    /// The pane whose folder the remote list shows — the one an operation on
    /// that list is asked from.
    pub(crate) fn browser_connection(&self) -> Option<Connection> {
        let index = self
            .sftp_owner
            .and_then(|owner| self.panes.iter().position(|pane| pane.id == owner))
            .or_else(|| self.active_pane_index())?;
        self.connection_of(index)
    }

    /// Where the pane of `connection` is now; `None` when the pane is closed,
    /// has lost its connection or has connected again since.
    pub(crate) fn connection_index(&self, connection: &Connection) -> Option<usize> {
        let index = self
            .panes
            .iter()
            .position(|pane| pane.id == connection.pane)?;
        let pane = &self.panes[index];
        let same = match (&connection.channels, pane.session.sync_channels()) {
            (Some(then), Some(now)) => then.ptr_eq(&std::sync::Arc::downgrade(&now)),
            (None, None) => true,
            _ => false,
        };
        (same && pane.tab.connected).then_some(index)
    }

    /// Hands `request` to the edit worker of `connection`, starting one when
    /// that connection has none. `false`, with the reason on the strip, when
    /// there is no remote side to ask.
    pub(crate) fn ask_edit_worker(
        &mut self,
        connection: Option<Connection>,
        request: crate::edit_worker::EditRequest,
    ) -> bool {
        let Some(connection) = connection else {
            self.note = tr!("edit.no-remote");
            return false;
        };
        let Some(index) = self.connection_index(&connection) else {
            self.note = tr!("edit.session-gone");
            return false;
        };
        let mine = |handle: &EditHandle| {
            handle.connection.as_ref().is_some_and(|theirs| {
                theirs.pane == connection.pane
                    && match (&theirs.channels, &connection.channels) {
                        (Some(a), Some(b)) => a.ptr_eq(b),
                        (a, b) => a.is_none() && b.is_none(),
                    }
            })
        };
        if let Some(handle) = self.edit_workers.iter_mut().find(|handle| mine(handle)) {
            if handle.worker.send(request.clone()) {
                return true;
            }
            // Its channel could not be opened: a new one is tried.
            handle.connection = None;
        }
        let Some(pane) = self.panes.get(index) else {
            return false;
        };
        // **SCP mode** has no SFTP channel: this feature needs one, and the
        // strip says so instead of failing later with the refusal.
        if pane.session.is_scp() {
            self.note = tr!("status.scp-needs-sftp");
            return false;
        }
        let Some(channels) = pane.session.sync_channels() else {
            self.note = tr!("edit.no-remote");
            return false;
        };
        if self.edit_cache.as_os_str().is_empty() {
            self.note = tr!("edit.no-cache");
            return false;
        }
        let host = pane.tab.title.clone();
        let edit = emuterra_core::edit::EditSettings::from_settings(&self.settings);
        let worker = crate::edit_worker::EditWorker::start(
            channels,
            self.settings.bool_or_default("ssh.sftp_subsystem"),
            self.settings.clone(),
            host.clone(),
            edit,
            self.edit_cache.clone(),
            self.file_opener.clone(),
        );
        let asked = worker.send(request);
        self.edit_next_id += 1;
        self.edit_workers.push(EditHandle {
            id: self.edit_next_id,
            connection: Some(connection),
            host,
            worker,
        });
        if !asked {
            self.note = tr!("edit.no-remote");
        }
        asked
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
        let connection = self.browser_connection();
        self.edit_start_on(connection, path);
    }

    /// Starts the edit of `path` on the host of `connection`.
    fn edit_start_on(&mut self, connection: Option<Connection>, path: String) {
        let request = crate::edit_worker::EditRequest::Edit { remote: path };
        if self.ask_edit_worker(connection, request) {
            self.note = tr!("edit.started");
        }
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

    /// **Downloads** a file from the server into the local pane's folder —
    /// through the transfer queue, which asks before it replaces anything.
    pub(crate) fn files_download(&mut self, path: String) {
        let connection = self.browser_connection();
        self.download_on(connection, path);
    }

    /// Downloads `path` from the host of `connection`.
    fn download_on(&mut self, connection: Option<Connection>, path: String) {
        let Some(connection) = connection else {
            self.note = tr!("edit.no-remote");
            return;
        };
        let Some(index) = self.connection_index(&connection) else {
            self.note = tr!("edit.session-gone");
            return;
        };
        // The destination is the **local pane's** folder, and the pane is
        // built when it is not open: a double click in the SFTP side tab must
        // not need the Files tab to have been opened first.
        self.ensure_files_tab();
        let Some(folder) = self
            .files
            .as_ref()
            .map(|tab| tab.local_path.to_string_lossy().into_owned())
        else {
            self.note = tr!("edit.no-local");
            return;
        };
        let name = path.rsplit('/').next().unwrap_or("file").to_string();
        // The name is the server's: it becomes one component of the folder.
        match emuterra_core::copy::destination_path(&folder, &name) {
            Ok(chosen) => {
                let item = SftpDownloadItem {
                    remote: path,
                    name,
                    is_folder: false,
                };
                self.queue_the_download(vec![item], chosen.into(), Some(index));
            }
            Err(reason) => self.note = reason.to_string(),
        }
    }

    /// **Asks** what to do with the file the person double-clicked.
    pub(crate) fn files_ask(&mut self, path: String) {
        self.edit_panel = Some(EditPanel::Ask { path });
        self.edit_ask_owner = self.browser_connection();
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
        self.show_edit_conflict(path, None);
    }

    /// The conflict panel, naming the file and the host it is on.
    fn show_edit_conflict(&mut self, path: String, host: Option<&str>) {
        let name = path.rsplit('/').next().unwrap_or("file").to_string();
        self.edit_panel = Some(EditPanel::Conflict { path: path.clone() });
        let panel = crate::modal::Modal::new(
            tr!("edit.conflict.title"),
            vec![
                crate::modal::ModalRow::Text(tr!("edit.conflict.text")),
                crate::modal::ModalRow::Text(match host {
                    Some(host) => {
                        tr!("edit.conflict.file", "path" => path.as_str(), "host" => host)
                    }
                    None => path.clone(),
                }),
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
                let connection = self.edit_ask_owner.take();
                self.edit_start_on(connection, path);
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
                    let connection = self.edit_ask_owner.take();
                    self.download_on(connection, path);
                }
                true
            }
            (EDIT_OVERWRITE, EditPanel::Conflict { path }) => {
                self.close_edit_panel();
                self.edit_answer(path, emuterra_core::edit::ConflictChoice::Overwrite);
                true
            }
            (EDIT_SAVE_AS, EditPanel::Conflict { path }) => {
                let name = value_of(values, crate::file_ops_dialog::NAME).to_string();
                self.close_edit_panel();
                self.edit_answer(path, emuterra_core::edit::ConflictChoice::SaveAs(name));
                true
            }
            (EDIT_DISCARD, EditPanel::Conflict { path }) => {
                self.close_edit_panel();
                self.edit_answer(path, emuterra_core::edit::ConflictChoice::Discard);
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
    pub(crate) fn edit_answer(
        &mut self,
        remote: String,
        choice: emuterra_core::edit::ConflictChoice,
    ) {
        let asking = self.edit_asking.take();
        let asked = self
            .edit_workers
            .iter()
            .find(|handle| Some(handle.id) == asking)
            .is_some_and(|handle| {
                handle
                    .worker
                    .send(crate::edit_worker::EditRequest::Resolve { remote, choice })
            });
        if !asked {
            self.note = tr!("edit.no-remote");
        }
    }
}
impl TerminalApp {
    /// Takes the **answers** the edit workers have given, and applies them.
    ///
    /// The drain is **not** a wait: the answers that have arrived are applied,
    /// and the ones that have not are waited for on the **next** frame.
    pub fn collect_edit_events(&mut self) -> bool {
        let mut changed = self.end_stale_edit_workers();
        let mut events = Vec::new();
        for handle in &mut self.edit_workers {
            for event in handle.worker.drain() {
                events.push((handle.id, handle.connection.is_some(), event));
            }
        }
        self.edit_workers.retain(|handle| !handle.worker.is_over());
        changed |= !events.is_empty();
        for (id, live, event) in events {
            self.edit_event(id, live, event);
        }
        // One question at a time, and never over another panel.
        if self.modal.is_none() {
            while let Some((id, path)) = self.edit_conflicts.pop_front() {
                let Some(host) = self
                    .edit_workers
                    .iter()
                    .find(|handle| handle.id == id && handle.connection.is_some())
                    .map(|handle| handle.host.clone())
                else {
                    continue;
                };
                self.edit_asking = Some(id);
                self.show_edit_conflict(path, Some(&host));
                changed = true;
                break;
            }
        }
        changed
    }

    /// Ends the workers of panes that are closed, have lost their connection
    /// or have connected again. Their questions go with them.
    fn end_stale_edit_workers(&mut self) -> bool {
        let stale: Vec<u64> = self
            .edit_workers
            .iter()
            .filter(|handle| {
                handle
                    .connection
                    .as_ref()
                    .is_some_and(|connection| self.connection_index(connection).is_none())
            })
            .map(|handle| handle.id)
            .collect();
        for id in &stale {
            if let Some(handle) = self.edit_workers.iter_mut().find(|h| h.id == *id) {
                handle.connection = None;
                handle.worker.end();
            }
            self.edit_conflicts.retain(|(asked, _)| asked != id);
            if self.edit_asking == Some(*id) {
                self.edit_asking = None;
                if matches!(self.edit_panel, Some(EditPanel::Conflict { .. })) {
                    self.close_edit_panel();
                }
            }
        }
        !stale.is_empty()
    }

    /// One answer of the worker `id`.
    fn edit_event(&mut self, id: u64, live: bool, event: crate::edit_worker::EditEvent) {
        match event {
            crate::edit_worker::EditEvent::Fetched { local, .. } => {
                // The browser's **Open** outcome: the file the download
                // dialog confirmed is opened with the window's own opener,
                // and every other fetch says where the file is.
                if !self.sftp_open_fetched(&local) {
                    let shown = local.display().to_string();
                    self.note = tr!("edit.downloaded", "path" => &shown);
                }
            }
            crate::edit_worker::EditEvent::Editing { .. } => {
                self.note = tr!("edit.started");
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
                if live {
                    let question = (id, remote);
                    if !self.edit_conflicts.contains(&question) {
                        self.edit_conflicts.push_back(question);
                    }
                }
            }
            crate::edit_worker::EditEvent::Finished { remote } => {
                self.note = tr!("edit.finished", "path" => &remote);
            }
            crate::edit_worker::EditEvent::SaveFailed { copy, reason } => {
                let copy = copy.display().to_string();
                self.note = tr!("edit.save-failed", "reason" => &reason, "path" => &copy);
            }
            crate::edit_worker::EditEvent::Kept { remote, copy } => {
                let copy = copy.display().to_string();
                self.note = tr!("edit.kept", "remote" => &remote, "path" => &copy);
                self.remember_failure(crate::status_details::StatusEvent::new(
                    crate::status_details::StatusEventKind::FileOperation,
                    None,
                    self.note.clone(),
                ));
            }
            crate::edit_worker::EditEvent::Failed { reason } => {
                self.note = tr!("edit.failed", "reason" => &reason);
            }
        }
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

/// The pane an operation was asked from and the connection it had then. A
/// pane that connects again has a new one.
#[derive(Debug, Clone)]
pub(crate) struct Connection {
    /// The pane.
    pub(crate) pane: crate::pane_tree::PaneId,
    /// Its connection; `None` for a pane with no remote side.
    channels: Option<std::sync::Weak<emuterra_sshcore::sync_session::SessionChannels>>,
}

/// The edit worker of one connection.
pub(crate) struct EditHandle {
    /// What the worker's questions are known by.
    id: u64,
    /// The connection it serves; `None` once it has been told to end.
    connection: Option<Connection>,
    /// The host, as a question names it.
    host: String,
    /// The worker.
    worker: crate::edit_worker::EditWorker,
}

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
