use super::*;
use std::sync::Arc;

impl TerminalApp {
    pub(crate) fn begin_journal_action(
        &mut self,
        task: emuterra_transfer::journal::JournalTask,
        resume: bool,
    ) {
        let action = if resume {
            super::PendingJournalAction::Resume(task.clone())
        } else {
            super::PendingJournalAction::Cancel(task.clone())
        };
        let pane = (0..self.panes.len()).find(|index| self.queue_identity(*index).1 == task.target);
        if let Some(pane) = pane {
            if self
                .panes
                .get(pane)
                .and_then(|pane| pane.session.sync_channels())
                .is_some()
            {
                self.dispatch_journal_action_on(pane, action);
                return;
            }
        }
        // A task of a host this window does not know any more cannot be
        // cancelled over its connection: Cancel forgets it here, and the
        // offer stops naming a transfer nobody can reach.
        if !resume && !self.journal_host_is_known(&task.alias) {
            let forgotten = self.forget_journal_tasks(&[task]);
            self.note = tr!("files.offer-forgotten", "count" => &forgotten.to_string());
            return;
        }
        self.pending_journal_action = Some(action);
        if self.start_connecting(&task.alias).is_err() {
            self.pending_journal_action = None;
        }
    }

    /// Removes journal tasks without a connection: the record goes, and a
    /// download's local part file with it. A remote part stays where it is,
    /// because the host is the one thing this path does not have.
    ///
    /// Returns how many tasks were removed, and reads the offer again.
    pub(crate) fn forget_journal_tasks(
        &mut self,
        tasks: &[emuterra_transfer::journal::JournalTask],
    ) -> usize {
        let path = self.journal_path();
        let mut sink =
            emuterra_transfer::journal::JournalSink::new(path, std::time::Duration::ZERO);
        let mut removed = Vec::new();
        let _ = sink.transact(std::time::Instant::now(), true, |mut journal| {
            for task in tasks {
                if let Some(gone) = journal.remove_task(&task.id, &task.target) {
                    removed.push(gone);
                }
            }
            Some(journal)
        });
        for task in &removed {
            if task.direction == emuterra_transfer::journal::TransferDirection::ToLocal {
                if let Some(part) = emuterra_transfer::sweep::part_file_of(task) {
                    let _ = std::fs::remove_file(part);
                }
            }
        }
        if let Some(tab) = self.files.as_mut() {
            tab.chosen_offer = None;
        }
        self.files_read_offer();
        removed.len()
    }

    /// Whether a journal task's host is one of the person's sessions.
    fn journal_host_is_known(&self, alias: &str) -> bool {
        self.all_rows
            .iter()
            .any(|row| row.kind == chrome::RowKind::Session && row.label == alias)
    }

    /// The offered tasks whose host this window does not know.
    pub(crate) fn offers_of_unknown_hosts(&self) -> Vec<emuterra_transfer::journal::JournalTask> {
        self.files
            .as_ref()
            .map(|tab| {
                tab.offer_tasks
                    .iter()
                    .filter(|task| !self.journal_host_is_known(&task.alias))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(crate) fn complete_pending_journal_action(&mut self, pane: usize) {
        let Some(action) = self.pending_journal_action.take() else {
            return;
        };
        let target = match &action {
            super::PendingJournalAction::Resume(task)
            | super::PendingJournalAction::Cancel(task) => task.target.as_str(),
        };
        if self.queue_identity(pane).1 != target {
            self.pending_journal_action = Some(action);
            return;
        }
        self.dispatch_journal_action_on(pane, action);
    }

    fn dispatch_journal_action_on(&mut self, pane: usize, action: super::PendingJournalAction) {
        let Some(owner) = self.panes.get(pane).map(|pane| pane.id) else {
            self.pending_journal_action = Some(action);
            return;
        };
        if !self.start_queue_worker_on(Some(pane)) {
            self.note = "The transfer's host could not be connected.".to_string();
            self.pending_journal_action = Some(action);
            return;
        }
        let request = match action {
            super::PendingJournalAction::Resume(task) => {
                crate::queue_worker::QueueRequest::ResumeJournal(task)
            }
            super::PendingJournalAction::Cancel(task) => {
                crate::queue_worker::QueueRequest::CancelJournal(task)
            }
        };
        let sent = self
            .queue_workers
            .iter()
            .find(|entry| entry.owner == owner)
            .is_some_and(|entry| entry.worker.send(request));
        if !sent {
            self.note = "The transfer's host worker is unavailable.".to_string();
        }
    }

    /// The **download plan** into `folder`: the selection (or the cursor) of
    /// the remote pane, one `copy::destination_path` per entry.
    ///
    /// A **pure** plan so a test can read the two paths without a server, and
    /// the same plan the dialog queues: the destination is the folder the
    /// person typed (or the local pane's, before they change it), and a folder
    /// is a tree for the queue.
    pub fn sftp_download_plan_to(
        &self,
        folder: &str,
    ) -> (Vec<crate::transfer_queue::PlannedTransfer>, Vec<String>) {
        let Some(pane) = self.sftp.as_ref() else {
            return (Vec::new(), vec![tr!("sftp-picker.no-browser").to_string()]);
        };
        let mut transfers = Vec::new();
        let mut refusals = Vec::new();
        for row in pane.target_rows() {
            let source = pane.full_path(&row.entry.name);
            let destination = match emuterra_core::copy::destination_path(folder, &row.entry.name) {
                Ok(path) => path,
                Err(reason) => {
                    refusals.push(reason.to_string());
                    continue;
                }
            };
            transfers.push(crate::transfer_queue::PlannedTransfer {
                source,
                destination,
                is_folder: row.entry.kind.is_dir(),
                files: None,
            });
        }
        if transfers.is_empty() && refusals.is_empty() {
            refusals.push(tr!("sftp-picker.nothing-selected").to_string());
        }
        (transfers, refusals)
    }

    /// The **download plan** the browser's menu builds today: the selection
    /// (or the cursor) into the **local pane's folder**.
    ///
    /// The dialog starts from the same folder and calls
    /// [`Self::sftp_download_plan_to`] with whatever the person typed; this
    /// getter is the default the dialog starts from, and a test's way to read
    /// it without a dialog.
    pub fn sftp_download_plan(&self) -> (Vec<crate::transfer_queue::PlannedTransfer>, Vec<String>) {
        let Some(tab) = self.files.as_ref() else {
            return (
                Vec::new(),
                vec![tr!("status.local-pane-not-open").to_string()],
            );
        };
        let folder = tab.local_path.to_string_lossy().into_owned();
        self.sftp_download_plan_to(&folder)
    }

    /// The folder the **download** dialog opens in.
    ///
    /// The key `sftp.download_dir` and nothing else: the key says where a
    /// download lands, and the dialog opens **there**, so the person sees
    /// the folder the answer will land in. An **empty** key means the
    /// platform's own default place — the dialog's own "last folder", or the
    /// person's home.
    ///
    /// ## The one reader of the key
    ///
    /// The window's own image of the settings, and **not** the Files tab's
    /// copy of it: the tab's copy is a **snapshot** from when the tab was
    /// built, and a download asked after the person changed the key must
    /// open in the **new** folder. Two readers of one key is two answers
    /// waiting to disagree, and this is the one that answers.
    ///
    /// ## Why the last folder is gone
    ///
    /// Because a program that remembers a folder in memory and nowhere else
    /// asks the same question twice, and answers it differently the second
    /// time. The key is the one place the answer lives.
    pub(crate) fn sftp_download_folder(&self) -> String {
        self.settings
            .str_or_default("sftp.download_dir")
            .trim()
            .to_string()
    }

    /// **Download…** in the browser's menu and toolbar: asks with the
    /// **operating system's own Save dialog** and queues what the person
    /// chose.
    ///
    /// ## Why the OS's dialog and not a panel
    ///
    /// Because a person picks a file the way they pick a file in every other
    /// program: with the operating system's own dialog, which knows the
    /// places, the shortcuts and the recent files. A **text field** with a
    /// path in it is not that.
    ///
    /// ## The answer
    ///
    /// It comes back on a **worker thread** — the dialog is modal to itself,
    /// and a picker on the window's thread would freeze the terminal behind
    /// it — and the window drains it on its next tick
    /// ([`Self::tick_file_pick`]).
    pub fn download_with_picker(&mut self) {
        let Some(pane) = self.sftp.as_ref() else {
            self.note = tr!("sftp-picker.no-browser").to_string();
            return;
        };
        let items: Vec<SftpDownloadItem> = pane
            .target_rows()
            .into_iter()
            .map(|row| SftpDownloadItem {
                remote: pane.full_path(&row.entry.name),
                name: row.entry.name,
                is_folder: row.entry.kind.is_dir(),
            })
            .collect();
        if items.is_empty() {
            self.note = tr!("sftp-picker.nothing-selected").to_string();
            return;
        }
        self.ask_where_the_download_goes(items, None);
    }

    /// The **download** of the **page's own** remote pane — with the
    /// **operating system's** Save dialog.
    ///
    /// ## The page's own selection, and not the browser's
    ///
    /// The SFTP **side tab**'s browser has a download of its own, and it acts
    /// on the browser's own selection. The Files **page** is a different
    /// surface: the person clicked a row in **this** page, and the button
    /// belongs to **this** page — so the selection it acts on is the page's
    /// remote pane's own, and the folder it opens in is the page's own remote
    /// folder.
    ///
    /// Before this, the page's *Download* asked the **browser** for its
    /// selection: the person clicked a row in the page, pressed *Download*,
    /// and the window said *"nothing is selected — click a row first"* — the
    /// click had been thrown away.
    pub fn files_download_with_picker(&mut self) {
        let Some(tab) = self.files.as_ref() else {
            self.note = tr!("file-ops.no-remote").to_string();
            return;
        };
        if !tab.remote_available {
            self.note = tr!("file-ops.no-remote").to_string();
            return;
        }
        // The page's remote pane's **own** selection.
        let folder = tab.remote_path.clone();
        let items: Vec<SftpDownloadItem> = tab
            .remote
            .rows()
            .iter()
            .filter(|row| tab.remote.is_selected(row.id))
            .map(|row| SftpDownloadItem {
                remote: crate::drop_upload::remote_path(&folder, &row.entry.name),
                name: row.entry.name.clone(),
                is_folder: row.entry.kind.is_dir(),
            })
            .collect();
        if items.is_empty() {
            self.note = tr!("sftp-picker.nothing-selected").to_string();
            return;
        }
        self.ask_where_the_download_goes(items, None);
    }

    /// The **upload** to the **page's own** remote folder — with the
    /// **operating system's** Open dialog.
    ///
    /// The destination is the folder the **page** shows, and the files are
    /// the ones the person chose in the **OS's** dialog — the page's local
    /// pane's selection is the page's own way to upload, and this is the
    /// **OS's**.
    pub fn files_upload_with_picker(&mut self) {
        // With a file selected in the local pane, *Upload…* uploads
        // it; the picker is only for a page with nothing selected.
        if self.files.as_ref().is_some_and(|tab| tab.remote_available) {
            // Only a **selected** row counts (a click selects); a pane the
            // person has not chosen in asks the picker as before.
            let has_selection = self.files.as_ref().is_some_and(|tab| {
                tab.local.selection_len() > 0
                    && !tab
                        .plan_copy(crate::transfer_queue::PaneSide::Local)
                        .is_empty()
            });
            if has_selection {
                self.files_upload_local_selection();
                return;
            }
        }
        self.files_upload_asking(false);
    }

    /// Queues the local pane's selection as uploads.
    pub(crate) fn files_upload_local_selection(&mut self) {
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        let side = crate::transfer_queue::PaneSide::Local;
        let plan = tab.plan_copy(side);
        let refusals = tab.plan_copy_refusals(side);
        if plan.is_empty() {
            self.note = refusals
                .first()
                .cloned()
                .unwrap_or_else(|| tr!("status.nothing-selected-pick-row"));
            return;
        }
        let count = plan.len();
        let started = self.enqueue_plan(plan, emuterra_core::transfer::Direction::Upload);
        self.note = if started {
            tr!(counted_key(QUEUED_TRANSFERS_ONLY_KEYS, count), "count" => &count.to_string())
        } else {
            tr!(counted_key(TRANSFERS_WAITING_NO_REMOTE_KEYS, count), "count" => &count.to_string())
        };
    }

    /// **Upload folder…** from the page: the OS's **directory** dialog, and
    /// the chosen folder queued as a tree.
    pub fn files_upload_folder_with_picker(&mut self) {
        self.files_upload_asking(true);
    }

    pub(crate) fn files_upload_asking(&mut self, directory: bool) {
        // The **one** picker door: a picker that is already up keeps its
        // answer, and this ask is refused.
        if self.picker_busy() {
            return;
        }
        let Some(tab) = self.files.as_ref() else {
            self.note = tr!("file-ops.no-remote").to_string();
            return;
        };
        if !tab.remote_available {
            self.note = tr!("file-ops.no-remote").to_string();
            return;
        }
        let remote = tab.remote_path.clone();
        let request = crate::file_dialog::PickRequest::open()
            .multiple(!directory)
            .directory(directory);
        // The **one** picker door: a picker that is already up keeps its
        // answer, and this ask is refused.
        if !self.acquire_picker(PickerAsk::Upload { remote }, request) {
            return;
        }
        self.note = crate::file_dialog::ask_open();
    }

    /// Puts the **Save** dialog up for a download.
    ///
    /// The dialog **opens in** the key's folder and **suggests** the first
    /// item's name: the person is choosing where one file goes, and the
    /// suggestion is the name the file already has.
    pub(crate) fn ask_where_the_download_goes(
        &mut self,
        items: Vec<SftpDownloadItem>,
        open_after: Option<String>,
    ) {
        // The plan of the **last** flow is the plan of this one, from the
        // moment the flow starts: a window that still says where it queued
        // something after the person has been asked again is a window
        // answering about the wrong thing. The **one** picker door clears it.
        let folder = self.sftp_download_folder();
        // The confirmation form replaces the Save dialog: the folder is a
        // field, and *Browse…* is the picker. The **Open** outcome keeps the
        // dialog: it fetches one file to a place the person names.
        let asks = self.settings.bool_or_default("sftp.confirm_transfer");
        if open_after.is_none() && (asks || !folder.is_empty()) {
            let folder = folder.clone();
            let folder = if folder.is_empty() {
                self.files
                    .as_ref()
                    .map(|tab| tab.local_path.to_string_lossy().into_owned())
                    .unwrap_or_default()
            } else {
                folder
            };
            if !folder.is_empty() {
                let mut plan = Vec::new();
                for item in &items {
                    match emuterra_core::copy::destination_path(&folder, &item.name) {
                        Ok(destination) => plan.push(crate::transfer_queue::PlannedTransfer {
                            source: item.remote.clone(),
                            destination,
                            is_folder: item.is_folder,
                            files: None,
                        }),
                        Err(reason) => self.note = reason.to_string(),
                    }
                }
                if !plan.is_empty() {
                    let pane = self.pending_operation_pane(self.file_operation_owner());
                    self.confirm_or_run(
                        plan,
                        emuterra_core::transfer::Direction::Download,
                        false,
                        folder,
                        pane,
                    );
                }
                return;
            }
        }
        let name = items
            .first()
            .map(|item| item.name.clone())
            .unwrap_or_default();
        let mut request = crate::file_dialog::PickRequest::save(&name);
        if !folder.is_empty() {
            request = request.in_folder(folder);
        }
        // **One** picker at a time: the guard is in the door, and the door is
        // the one every download comes through — the browser's *Open* of a
        // binary file comes through it too.
        if !self.acquire_picker(PickerAsk::Download { items, open_after }, request) {
            return;
        }
        self.note = crate::file_dialog::ask_save();
    }

    /// The **Open** outcome of a remote file that downloads: the same dialog
    /// with **one** entry, and the fetched file opened afterwards.
    pub(crate) fn open_sftp_open_download(&mut self, remote: String, name: String) {
        self.ask_where_the_download_goes(
            vec![SftpDownloadItem {
                name,
                remote: remote.clone(),
                is_folder: false,
            }],
            Some(remote),
        );
    }

    /// **Upload…**: asks with the **operating system's own Open dialog** and
    /// queues every file the person chose.
    ///
    /// The **local pane's selection** is still a way to upload
    /// ([`Self::sftp_upload`]) — it is the **page's own** answer — and this is
    /// the **OS's**.
    pub fn upload_with_picker(&mut self) {
        self.upload_asking(false);
    }

    /// **Upload folder…**: the OS's **directory** dialog, the folder queued
    /// as a tree the way a dropped folder is.
    pub fn upload_folder_with_picker(&mut self) {
        self.upload_asking(true);
    }

    pub(crate) fn upload_asking(&mut self, directory: bool) {
        // **One** picker at a time — the download's own rule, in the one door.
        if self.picker_busy() {
            return;
        }
        let Some(pane) = self.sftp.as_ref() else {
            self.note = tr!("sftp-picker.no-browser").to_string();
            return;
        };
        let remote = pane.path().to_string();
        let request = crate::file_dialog::PickRequest::open()
            .multiple(!directory)
            .directory(directory);
        // **One** picker at a time — the download's own rule, in the one door.
        if !self.acquire_picker(PickerAsk::Upload { remote }, request) {
            return;
        }
        self.note = crate::file_dialog::ask_open();
    }

    /// The transfers the window **planned** — where each file goes.
    ///
    /// The queue's rows are the engine's projection and carry the file's
    /// **name**; the **destination** is the plan's, and the plan is the
    /// person's own answer.
    pub fn sftp_planned_transfers(&self) -> Vec<crate::transfer_queue::PlannedTransfer> {
        self.sftp_planned.clone()
    }

    /// The picker's answer, when it has arrived.
    ///
    /// The OS's dialog runs on a **worker thread** and the window keeps
    /// drawing; this is the only place its channel is read, so the download
    /// and the upload happen in the frame the answer arrives in.
    ///
    /// ## The session the answer belongs to
    ///
    /// The dialog was opened **for** a session, and the person's answer is an
    /// answer about that one. The window of time between the question and the
    /// answer is exactly where the failure lived: a tab that closed, a connect
    /// that finished in the background and took the focus, or a reordered
    /// strip used to move the bytes to whatever session was showing when the
    /// dialog answered. The owner is resolved **here**, once, and handed down
    /// as a pane: a session that is gone ends in a sentence and in **nothing
    /// queued**, and a session that is merely in another tab still gets its
    /// own transfer.
    pub fn tick_file_pick(&mut self) -> bool {
        let Some(answer) = self.sftp_pick.as_ref().and_then(|pick| match pick {
            SftpPick::Download { handle, .. } => handle.answer(),
            SftpPick::Upload { handle, .. } => handle.answer(),
            SftpPick::KeyFile { handle } => handle.answer(),
            SftpPick::FolderKeyFile { handle } => handle.answer(),
            SftpPick::RemoteKeyFile { handle } => handle.answer(),
            SftpPick::ConnectKeyFile { handle } => handle.answer(),
            SftpPick::ConfirmFolder { handle } => handle.answer(),
        }) else {
            return false;
        };
        // INVARIANT: the pick was taken by **this** line's caller path — the
        // `if let Some(..)` above only runs when a pick is there, and the
        // take is the only one.
        let pick = self.sftp_pick.take().expect("the pick is there");
        match pick {
            SftpPick::Download {
                items,
                open_after,
                connection,
                ..
            } => match self.pending_connection_pane(connection) {
                Some(pane) => self.download_answered(items, open_after, Some(pane), answer),
                None => self.note = tr!("sftp-picker.session-gone"),
            },
            SftpPick::Upload {
                remote, connection, ..
            } => match self.pending_connection_pane(connection) {
                Some(pane) => self.upload_answered(remote, Some(pane), answer),
                None => self.note = tr!("sftp-picker.session-gone"),
            },
            SftpPick::KeyFile { .. } => self.key_file_answered(answer),
            SftpPick::FolderKeyFile { .. } => self.folder_key_file_answered(answer),
            SftpPick::RemoteKeyFile { .. } => self.remote_key_file_answered(answer),
            SftpPick::ConnectKeyFile { .. } => self.connect_key_file_answered(answer),
            SftpPick::ConfirmFolder { .. } => self.confirm_folder_answered(answer),
        }
        true
    }

    /// The **download's** answer.
    ///
    /// ## The cancel
    ///
    /// A person who changed their mind gets **no error** and **nothing** is
    /// queued.
    ///
    /// ## The fallback
    ///
    /// A machine with **no picker** is not a failure either: the page's **own pane** is the person's browser, and the
    /// file is still chosen — in the app's own window.
    pub(crate) fn download_answered(
        &mut self,
        items: Vec<SftpDownloadItem>,
        open_after: Option<String>,
        pane: Option<usize>,
        answer: Result<crate::file_dialog::Pick, crate::file_dialog::PickerError>,
    ) {
        match answer {
            Ok(crate::file_dialog::Pick::Cancelled) => {
                self.note = tr!("sftp-picker.cancelled").to_string();
            }
            Ok(crate::file_dialog::Pick::Chosen(paths)) => {
                let Some(chosen) = paths.into_iter().next() else {
                    // An answer with **no file** in it is not an answer, and
                    // the window says so: a person left looking at "the
                    // download is asking" would wait for ever.
                    self.note = tr!("status.nothing-chosen");
                    return;
                };
                match open_after {
                    // The **Open** outcome: one file, through the edit worker,
                    // and the window's opener when it lands.
                    Some(remote) => self.fetch_and_open(remote, chosen, pane),
                    // **Download…**: the queue and not a second mover — a
                    // folder is a tree, and the queue is what knows how to
                    // move one.
                    None => self.queue_the_download(items, chosen, pane),
                }
            }
            Err(crate::file_dialog::PickerError::NoPicker) => {
                self.open_files_tab();
                self.note = tr!("sftp-picker.no-picker").to_string();
            }
            Err(why) => self.note = why.to_string(),
        }
    }

    /// Fetches one remote file to the place the person chose, and opens it.
    ///
    /// `pane` is the session the dialog was asked for: the fetch goes over
    /// **that** session's channel and not over the one showing now.
    pub(crate) fn fetch_and_open(
        &mut self,
        remote: String,
        local: std::path::PathBuf,
        pane: Option<usize>,
    ) {
        self.sftp_open_after_fetch = Some(local.clone());
        let connection = match pane {
            Some(index) => self.connection_of(index),
            None => self.browser_connection(),
        };
        let request = crate::edit_worker::EditRequest::Fetch { remote, local };
        if self.ask_edit_worker(connection, request) {
            self.note = tr!("edit.downloading").to_string();
        }
    }

    /// Queues the download **to the place the person chose**.
    ///
    /// ## The chosen path and the other items
    ///
    /// The chosen path is the destination of the **first** item: the person
    /// chose a **file**, and the name in the dialog is the name that file
    /// gets. Every **other** item lands **beside** it — in the same folder,
    /// with its own name — because a selection is a group and a group goes
    /// to one place.
    pub(crate) fn queue_the_download(
        &mut self,
        items: Vec<SftpDownloadItem>,
        chosen: std::path::PathBuf,
        pane: Option<usize>,
    ) {
        let folder = chosen
            .parent()
            .map(|parent| parent.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut transfers = Vec::new();
        let mut refusals = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let destination = if index == 0 {
                chosen.to_string_lossy().into_owned()
            } else {
                match emuterra_core::copy::destination_path(&folder, &item.name) {
                    Ok(path) => path,
                    Err(reason) => {
                        refusals.push(reason.to_string());
                        continue;
                    }
                }
            };
            transfers.push(crate::transfer_queue::PlannedTransfer {
                source: item.remote.clone(),
                destination,
                is_folder: item.is_folder,
                files: None,
            });
        }
        if transfers.is_empty() {
            self.note = refusals
                .first()
                .cloned()
                .unwrap_or_else(|| tr!("status.nothing-selected"));
            return;
        }
        let count = transfers.len();
        let count_text = count.to_string();
        self.sftp_planned = transfers.clone();
        let started = self.enqueue_plan_on(
            pane,
            transfers,
            emuterra_core::transfer::Direction::Download,
        );
        self.note = match (refusals.first(), started) {
            (Some(reason), _) => {
                tr!(counted_key(QUEUED_TRANSFERS_KEYS, count), "count" => &count.to_string(), "reason" => &reason.to_string())
            }
            (None, true) => tr!(
                counted_key(SFTP_DOWNLOAD_QUEUED_KEYS, count),
                "count" => &count_text,
                "folder" => &folder
            ),
            (None, false) => {
                // The transfer could **not start**: the details keep the
                // reason and the host it was for.
                let reason =
                    tr!(counted_key(TRANSFERS_WAITING_KEYS, count), "count" => &count.to_string());
                self.say_transfer_not_started(reason.clone(), None);
                reason
            }
        };
    }

    /// The **upload's** answer.
    ///
    /// Every chosen file becomes **one queue row**, and the row's source is
    /// the file the person chose. A cancel queues nothing and says no error; a machine with no picker opens the page's own pane.
    ///
    /// `pane` is the session the dialog was asked for; the queue that moves
    /// the bytes is started over **that** session.
    pub(crate) fn upload_answered(
        &mut self,
        remote: String,
        pane: Option<usize>,
        answer: Result<crate::file_dialog::Pick, crate::file_dialog::PickerError>,
    ) {
        match answer {
            Ok(crate::file_dialog::Pick::Cancelled) => {
                self.note = tr!("sftp-picker.cancelled").to_string();
            }
            Ok(crate::file_dialog::Pick::Chosen(paths)) => {
                let mut transfers = Vec::new();
                let mut refusals = Vec::new();
                for path in paths {
                    let Some(name) = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                    else {
                        refusals.push(tr!(
                            "status.path-has-no-name",
                            "path" => &path.display().to_string()
                        ));
                        continue;
                    };
                    let destination = match emuterra_core::copy::destination_path(&remote, &name) {
                        Ok(path) => path,
                        Err(reason) => {
                            refusals.push(reason.to_string());
                            continue;
                        }
                    };
                    transfers.push(crate::transfer_queue::PlannedTransfer {
                        source: path.to_string_lossy().into_owned(),
                        destination,
                        is_folder: path.is_dir(),
                        files: None,
                    });
                }
                if transfers.is_empty() {
                    self.note = refusals
                        .first()
                        .cloned()
                        .unwrap_or_else(|| tr!("status.nothing-chosen"));
                    return;
                }
                if refusals.is_empty() {
                    self.confirm_or_run(
                        transfers,
                        emuterra_core::transfer::Direction::Upload,
                        false,
                        remote,
                        pane,
                    );
                    return;
                }
                let count = transfers.len();
                let count_text = count.to_string();
                self.sftp_planned = transfers.clone();
                let started = self.enqueue_plan_on(
                    pane,
                    transfers,
                    emuterra_core::transfer::Direction::Upload,
                );
                self.note = match (refusals.first(), started) {
                    (Some(reason), _) => {
                        tr!(counted_key(QUEUED_TRANSFERS_KEYS, count), "count" => &count.to_string(), "reason" => &reason.to_string())
                    }
                    (None, true) => tr!(
                        counted_key(SFTP_PICKER_QUEUED_UPLOAD_KEYS, count),
                        "count" => &count_text
                    ),
                    (None, false) => {
                        // The transfer could **not start**: the details keep the
                        // reason and the host it was for.
                        let reason = tr!(counted_key(TRANSFERS_WAITING_KEYS, count), "count" => &count.to_string());
                        self.say_transfer_not_started(reason.clone(), None);
                        reason
                    }
                };
            }
            Err(crate::file_dialog::PickerError::NoPicker) => {
                self.open_files_tab();
                self.note = tr!("sftp-picker.no-picker").to_string();
            }
            Err(why) => self.note = why.to_string(),
        }
    }

    /// The **fetched file** of an *Open* outcome — the one door the edit
    /// worker's answer and a caller's own fetch both use.
    ///
    /// `true` when this path was the one the dialog asked to open. A file that
    /// was fetched by an *Edit* or by a download is **not** opened by this: it
    /// has no pending path, so a saved file cannot launch a program.
    pub fn sftp_open_fetched(&mut self, local: &std::path::Path) -> bool {
        if self.sftp_open_after_fetch.as_deref() != Some(local) {
            return false;
        }
        self.sftp_open_after_fetch = None;
        let path = local.to_string_lossy().into_owned();
        match self.file_opener.open_file(local) {
            Ok(()) => self.note = tr!("sftp-download.opened", "path" => &path),
            Err(reason) => {
                self.note = tr!(
                    "sftp-download.open-failed",
                    "path" => &path,
                    "reason" => &reason
                )
            }
        }
        true
    }

    /// The local file an **Open** outcome is waiting for, if it is waiting for
    /// one.
    pub fn sftp_pending_open(&self) -> Option<&std::path::Path> {
        self.sftp_open_after_fetch.as_deref()
    }

    /// The **upload plan**: the **local** pane's selection into the browser's
    /// **current remote folder** — not the Files tab's remote path.
    pub fn sftp_upload_plan(&self) -> (Vec<crate::transfer_queue::PlannedTransfer>, Vec<String>) {
        let Some(pane) = self.sftp.as_ref() else {
            return (Vec::new(), vec![tr!("sftp-picker.no-browser").to_string()]);
        };
        let Some(tab) = self.files.as_ref() else {
            return (
                Vec::new(),
                vec![tr!("status.local-pane-not-open").to_string()],
            );
        };
        let source_dir = tab.local_path.to_string_lossy().into_owned();
        let mut rows: Vec<crate::file_pane::Row> = tab
            .local
            .rows()
            .iter()
            .filter(|row| tab.local.is_selected(row.id))
            .cloned()
            .collect();
        if rows.is_empty() {
            rows.extend(tab.local.cursor().cloned());
        }
        let mut transfers = Vec::new();
        let mut refusals = Vec::new();
        for row in rows {
            let source = match emuterra_core::copy::destination_path(&source_dir, &row.entry.name) {
                Ok(path) => path,
                Err(reason) => {
                    refusals.push(reason.to_string());
                    continue;
                }
            };
            let destination =
                match emuterra_core::copy::destination_path(pane.path(), &row.entry.name) {
                    Ok(path) => path,
                    Err(reason) => {
                        refusals.push(reason.to_string());
                        continue;
                    }
                };
            transfers.push(crate::transfer_queue::PlannedTransfer {
                source,
                destination,
                is_folder: row.entry.kind.is_dir(),
                files: None,
            });
        }
        if transfers.is_empty() && refusals.is_empty() {
            refusals.push(tr!("status.local-pane-nothing-selected").to_string());
        }
        (transfers, refusals)
    }

    /// **Uploads** the local pane's selection into the browser's folder.
    pub fn sftp_upload(&mut self) {
        self.ensure_files_tab();
        let (plan, refusals) = self.sftp_upload_plan();
        if plan.is_empty() {
            // There is nothing to upload yet because the local pane has not
            // been asked to pick a file.
            let local_has_rows = self
                .files
                .as_ref()
                .is_some_and(|tab| !tab.local.rows().is_empty());
            if local_has_rows {
                self.open_files_tab();
                self.note = tr!("status.sftp-pick-local-file");
            } else {
                self.note = refusals
                    .first()
                    .cloned()
                    .unwrap_or_else(|| tr!("status.nothing-selected"));
            }
            return;
        }
        let count = plan.len();
        self.sftp_planned = plan.clone();
        let started = self.enqueue_plan(plan, emuterra_core::transfer::Direction::Upload);
        self.note = match (refusals.first(), started) {
            (Some(reason), _) => {
                tr!(counted_key(QUEUED_TRANSFERS_KEYS, count), "count" => &count.to_string(), "reason" => &reason.to_string())
            }
            (None, true) => {
                tr!(counted_key(QUEUED_UPLOADS_KEYS, count), "count" => &count.to_string())
            }
            (None, false) => {
                // The transfer could **not start**: the details keep the
                // reason and the host it was for.
                let reason =
                    tr!(counted_key(TRANSFERS_WAITING_KEYS, count), "count" => &count.to_string());
                self.say_transfer_not_started(reason.clone(), None);
                reason
            }
        };
    }
}
impl TerminalApp {
    /// Tells the **queue workers** about one row.
    ///
    /// The call never waits: every worker's channel is unbounded and the
    /// frame only sends. The window keeps one worker per host now, and the
    /// row's id names its owner — `id_base + engine id` — so the ask is
    /// broadcast and every worker that does not own the number drops it
    /// (`QueueWorker::send`), exactly as the engine behind a lone worker
    /// ignored an id it had never handed out.
    pub(crate) fn queue_worker_ask(
        &self,
        id: Option<u64>,
        ask: impl FnOnce(u64) -> crate::queue_worker::QueueRequest,
    ) {
        let Some(id) = id else {
            return;
        };
        let request = ask(id);
        for entry in self.queue_workers.iter() {
            entry.worker.send(request.clone());
        }
    }

    /// The window's **shared flight-and-memory account**, raised from the
    /// schema the first time a host's worker starts and kept for every
    /// worker after it: one ceiling of files in flight and one ceiling of
    /// buffered bytes across all the hosts.
    pub(crate) fn queue_shared(&mut self) -> crate::queue_worker::QueueShared {
        if let Some(shared) = &self.queue_shared {
            return shared.clone();
        }
        let shared = crate::queue_worker::QueueShared::from_settings(&self.settings);
        self.queue_shared = Some(shared.clone());
        shared
    }

    /// The next worker's id base: the window's queue ids are `base + engine
    /// id`, and the base steps so no two workers ever hand out the same
    /// number. The base stays under `PLANNED_ID_BASE`, the space of the
    /// window's own planned rows.
    fn next_queue_worker_base(&mut self) -> u64 {
        let slot = self.queue_worker_seq % crate::queue_worker::ID_SLOTS;
        self.queue_worker_seq += 1;
        slot * crate::queue_worker::WORKER_ID_SPAN
    }
}
/// How many finished transfers the window remembers.
///
/// The set of the finished ids is there so that a row that is published
/// twice does not raise two notices — and it is **bounded**: a queue that
/// has moved on does not need the ids of every transfer it ever finished.
pub const QUEUE_FINISHED_HISTORY: usize = 4096;

impl TerminalApp {
    /// Starts the **queue worker** — over the session's own connection.
    ///
    /// The worker is started **once per host**: a second plan for the same
    /// session reuses the worker that is there, because dropping a worker
    /// that is in the middle of a transfer would make the window **wait**
    /// for the network. A plan for **another** session starts that
    /// session's own worker and leaves the first one moving — the finding
    /// this replaces was that queueing host B stopped and drained host A's
    /// transfers. A worker whose channel could not be opened is **gone**,
    /// and the next plan starts a new one instead of asking a dead thread.
    ///
    /// `false` when the session has no remote side — there is then nothing
    /// to move, and the window says so.
    pub(crate) fn start_queue_worker(&mut self) -> bool {
        self.start_queue_worker_on(None)
    }

    /// Starts the **queue worker** over a session the caller names.
    ///
    /// ## Why the session is an argument
    ///
    /// Because a plan can arrive **later** than the moment its question was
    /// asked — the file dialog's answer, a row's conflict answer — and by then
    /// the active pane is not the person's promise. `Some` names the pane the
    /// operation was created for and the engine rides **that** session's
    /// channel; `None` is the window's own rule, the active pane, for the
    /// flows that have no pending question behind them.
    pub(crate) fn start_queue_worker_on(&mut self, pane: Option<usize>) -> bool {
        let Some(pane) = pane.or_else(|| self.active_pane_index()) else {
            return false;
        };
        let Some(owner) = self.panes.get(pane).map(|pane| pane.id) else {
            return false;
        };
        // The host's *Use sudo* decides the channel the transfers ride. A
        // running worker keeps the channel it has; when the switch has
        // changed and nothing is queued, it is replaced by one of the right
        // kind.
        let want_sudo = !self
            .panes
            .get(pane)
            .is_some_and(|target| target.session.is_scp())
            && {
                let alias = self.queue_identity(pane).0;
                self.sftp_state
                    .use_sudo(&alias, self.settings.bool_or_default("sftp.use_sudo"))
            };
        if let Some(entry) = self
            .queue_workers
            .iter()
            .find(|entry| entry.owner == owner && entry.worker.is_running())
        {
            // Idle is **this worker's** idleness: no plan it was sent is still
            // waiting to be taken, and every row it owns (its slice of the id
            // space) is finished. The rows of the plan being queued right now
            // are planned rows and not the worker's: counting them made the
            // queue never idle, so a switch of *Use sudo* never took effect
            // for the transfers that came after the queue had drained.
            let (base, span) = (entry.id_base, crate::queue_worker::WORKER_ID_SPAN);
            let idle = entry.planned.is_empty()
                && self.files.as_ref().is_none_or(|tab| {
                    tab.queue.rows().iter().all(|row| {
                        !(base..base + span).contains(&row.id) || row.state.is_finished()
                    })
                });
            match crate::queue_worker::channel_switch(entry.sudo, want_sudo, idle) {
                crate::queue_worker::ChannelSwitch::Keep => return true,
                crate::queue_worker::ChannelSwitch::Wait => {
                    // A running queue switches channel only when it is idle: say
                    // so instead of leaving the person to wonder.
                    self.note = crate::queue_worker::sudo_switch_note(want_sudo);
                    return true;
                }
                crate::queue_worker::ChannelSwitch::Replace => {}
            }
        }
        // A dead worker of this session — a channel that would not open —
        // is dropped before the replacement asks for the same connection.
        // **No other session's worker is touched**: each host's transfers
        // live and die with their own session.
        self.stop_queue_worker_for_owner(owner);
        if let Some(opener) = self.queue_stream_opener.clone() {
            return self.start_queue_worker_over(pane, owner, want_sudo, opener);
        }
        let Some(channels) = self
            .panes
            .get(pane)
            .and_then(|target| target.session.sync_channels())
        else {
            return false;
        };
        let subsystem = self.settings.bool_or_default("ssh.sftp_subsystem");
        let settings = self.worker_settings();
        // The **durable identity** of this pane's connection: the journal
        // is written against the alias the connect dialled and the resolved
        // `user@host:port` store key, and **never** against the tab's
        // title. A title is a label — two panes of one host carry the same
        // one, a renamed tab changes it, and a record keyed by it lets one
        // worker own another's resume history and leaves `emt transfer
        // resume` dialling a name.
        let (alias, target) = self.queue_identity(pane);
        let id_base = self.next_queue_worker_base();
        // **SCP mode**: no engine, the files run one by one over exec
        // channels. One file per host at a time is its own small ceiling;
        // the shared account governs the engines.
        if self
            .panes
            .get(pane)
            .is_some_and(|target| target.session.is_scp())
        {
            self.queue_workers
                .push(crate::queue_worker::HostQueueWorker {
                    owner,
                    id_base,
                    alias: alias.clone(),
                    planned: Vec::new(),
                    sudo: false,
                    worker: crate::queue_worker::QueueWorker::start_scp_hosted(
                        channels,
                        settings,
                        id_base,
                        Some(alias),
                    ),
                });
            return true;
        }
        let shared = self.queue_shared();
        let sudo = if want_sudo {
            self.queue_sudo_open(&alias)
        } else {
            None
        };
        self.queue_workers
            .push(crate::queue_worker::HostQueueWorker {
                owner,
                id_base,
                alias: alias.clone(),
                planned: Vec::new(),
                sudo: sudo.is_some(),
                worker: crate::queue_worker::QueueWorker::start_hosted_with(
                    channels,
                    subsystem,
                    settings,
                    alias,
                    target,
                    id_base,
                    Some(shared),
                    sudo,
                ),
            });
        true
    }

    /// Starts the worker of `pane` over the streams a test's fake transport
    /// opens (`queue_stream_opener`); everything around it — the sudo switch,
    /// the shared account, the rows, the plan — is the product's own.
    fn start_queue_worker_over(
        &mut self,
        pane: usize,
        owner: crate::pane_tree::PaneId,
        want_sudo: bool,
        opener: crate::queue_worker::QueueStreamOpener,
    ) -> bool {
        let settings = self.worker_settings();
        let (alias, target) = self.queue_identity(pane);
        let id_base = self.next_queue_worker_base();
        let shared = self.queue_shared();
        self.queue_workers
            .push(crate::queue_worker::HostQueueWorker {
                owner,
                id_base,
                alias: alias.clone(),
                planned: Vec::new(),
                sudo: want_sudo,
                worker: crate::queue_worker::QueueWorker::start_hosted_over(
                    settings,
                    alias,
                    target,
                    id_base,
                    Some(shared),
                    move || opener(want_sudo),
                ),
            });
        true
    }

    /// The **durable identity** of a pane's connection: the alias the
    /// connect dialled — the name the command line resolves again on a
    /// resume — and the canonical `user@host:port` store key the journal
    /// carries as its target.
    ///
    /// ## Why not the title
    ///
    /// Because the title is a **presentation** fact: two panes opened for
    /// one host share it as often as not, one tab's title changes when the
    /// person renames it, and a journal keyed by those labels lets one
    /// worker erase another's recovery records and leaves a later resume
    /// aiming at a name instead of a destination.
    ///
    /// The identity is what the pane was **dialled with** — `pane.target`,
    /// the very thing Reconnect dials again — or where the pane came from,
    /// its origin's alias; the store key is the resolution the connect did
    /// against the same configuration the window reads its tree from.
    pub(crate) fn queue_identity(&self, pane: usize) -> (String, String) {
        let Some(pane) = self.panes.get(pane) else {
            return ("session".to_string(), "session".to_string());
        };
        let dialed = pane.target.clone();
        let alias = dialed
            .as_ref()
            .map(|target| target.name.clone())
            .or_else(|| pane.origin.host_name().map(str::to_owned))
            .unwrap_or_else(|| pane.tab.title.clone());
        let ssh_config = self
            .ssh_config_path
            .as_deref()
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let target = dialed.unwrap_or_else(|| crate::connect::ConnectTarget::named(&alias));
        let resolved = crate::connect::resolve_target(&target, &ssh_config);
        let key = format!("{}@{}:{}", resolved.user, resolved.hostname, resolved.port);
        (alias, key)
    }

    /// The **host** a transfer was made for — the alias a failure names.
    ///
    /// `None` is the active pane, which is the rule of the flows that do
    /// not name a pane of their own.
    fn transfer_subject(&self, pane: Option<usize>) -> Option<String> {
        pane.or_else(|| self.active_pane_index())
            .map(|pane| self.queue_identity(pane).0)
            .filter(|alias| !alias.is_empty())
    }

    /// Says that a transfer could **not start**, and **keeps** it.
    ///
    /// The strip says the sentence; the details keep it with the host it
    /// was for.
    pub(super) fn say_transfer_not_started(&mut self, reason: String, pane: Option<usize>) {
        let subject = self.transfer_subject(pane);
        self.say_failure(crate::status_details::StatusEvent::new(
            crate::status_details::StatusEventKind::Transfer,
            subject,
            reason,
        ));
    }

    /// The **host** a worker's rows belong to — the alias the connect
    /// dialled, which is what a failure has to name so that a person
    /// reading the details knows **whose** transfer failed.
    fn queue_worker_alias(&self, worker: usize) -> Option<String> {
        self.queue_workers
            .get(worker)
            .map(|entry| entry.alias.clone())
            .filter(|alias| !alias.is_empty())
    }

    /// Stops **one session's** transfers — and only its own. Closing a tab
    /// or losing a connection must stop the worker that session owns and
    /// leave every other host moving.
    pub(crate) fn stop_queue_worker_for_owner(&mut self, owner: crate::pane_tree::PaneId) {
        let Some(at) = self
            .queue_workers
            .iter()
            .position(|entry| entry.owner == owner)
        else {
            return;
        };
        let entry = self.queue_workers.remove(at);
        let crate::queue_worker::HostQueueWorker { mut worker, .. } = entry;
        worker.stop();
        for event in worker.drain() {
            if let crate::queue_worker::QueueEvent::Rows(rows) = event {
                self.files_queue_merge(rows);
            }
        }
        // Every other host's worker keeps moving: closing one tab stops one
        // session's transfers and nothing else.
    }

    /// Queues a plan: the window's rows first, then the worker that moves the
    /// bytes.
    ///
    /// `false` when there is no remote side — and the plan's rows then **say
    /// why** instead of waiting for a transfer that will never start.
    ///
    /// The plan is queued for **the session showing now**; a plan that arrives
    /// late answers to [`Self::enqueue_plan_on`] instead.
    pub(crate) fn enqueue_plan(
        &mut self,
        transfers: Vec<crate::transfer_queue::PlannedTransfer>,
        direction: emuterra_core::transfer::Direction,
    ) -> bool {
        self.enqueue_plan_on(None, transfers, direction)
    }

    /// Queues a plan **for the session the caller names**.
    ///
    /// `None` is the flow that is not delayed: the person pressed *Copy* on a
    /// page that is showing, and the active pane is the session they mean.
    /// `Some(pane)` is an answer that arrived late — the file dialog's, or a
    /// row's — and the bytes then go over the session the question was asked
    /// for, not over whichever tab happens to be showing. The identity
    /// travels into every **conflict question** the row asks, so a second
    /// delay cannot resolve the answer against a third session.
    pub(crate) fn enqueue_plan_on(
        &mut self,
        pane: Option<usize>,
        transfers: Vec<crate::transfer_queue::PlannedTransfer>,
        direction: emuterra_core::transfer::Direction,
    ) -> bool {
        self.enqueue_plan_into(pane, transfers, direction, None)
    }

    /// [`Self::enqueue_plan_on`] into a **named** destination folder — a drag
    /// dropped on a folder row lands there and not in the pane's current
    /// folder, and the conflict question asks about that folder's names.
    pub(crate) fn enqueue_plan_into(
        &mut self,
        pane: Option<usize>,
        transfers: Vec<crate::transfer_queue::PlannedTransfer>,
        direction: emuterra_core::transfer::Direction,
        into: Option<crate::transfer_queue::Destination>,
    ) -> bool {
        let index = pane.or_else(|| self.active_pane_index());
        let owner = index
            .and_then(|index| self.panes.get(index))
            .map(|pane| pane.id);
        let host = index.map(|index| self.queue_identity(index).0);
        self.ensure_files_tab();
        let Some(tab) = self.files.as_mut() else {
            return false;
        };
        let planned = tab.enqueue_ids(transfers.clone());
        if let Some((local, connection)) = self.pending_move.take() {
            self.move_batches.push(super::MoveBatch {
                items: planned
                    .iter()
                    .zip(&transfers)
                    .map(|(id, transfer)| super::confirm::MoveItem {
                        planned: *id,
                        source: transfer.source.clone(),
                        copied: None,
                    })
                    .collect(),
                local,
                connection,
            });
        }
        let Some(tab) = self.files.as_mut() else {
            return false;
        };
        // The **conflict** question: the destination is
        // the **other** pane's current folder, and the names it holds are
        // that pane's own. A transfer whose name is there already asks **in
        // its row**, and the global key `sftp.copy_mode` is the **default**
        // and not a lock: a person who answered one row has not answered the
        // next one.
        let destination = match (into, direction) {
            (Some(into), _) => into,
            (None, emuterra_core::transfer::Direction::Upload) => tab.destination_remote(),
            (None, emuterra_core::transfer::Direction::Download) => tab.destination_local(),
        };
        let mode = tab.copy_mode;
        if let Some(host) = host {
            let plans = planned
                .iter()
                .zip(&transfers)
                .map(|(id, transfer)| crate::transfer_queue::RetryPlan {
                    id: *id,
                    direction,
                    transfer: transfer.clone(),
                    owner,
                    host: host.clone(),
                    destination: destination.clone(),
                })
                .collect();
            tab.remember_retry_plans(plans);
        }
        let ready =
            tab.ask_conflicts_for(mode, direction, transfers, &planned, &destination, owner);
        let asking: Vec<u64> = planned
            .iter()
            .copied()
            .filter(|id| tab.question_of(*id).is_some())
            .collect();
        if let Some(connection) = index.and_then(|index| self.connection_of(index)) {
            for id in &asking {
                self.question_connections.insert(*id, connection.clone());
            }
        }
        // A file the mode skips is not copied, so a move keeps its originals.
        for id in &planned {
            if !asking.contains(id) && !ready.iter().any(|(sent, ..)| sent == id) {
                self.keep_originals(*id, None);
            }
        }
        self.refresh_files_panel();
        // Every transfer is waiting for an answer: nothing goes to the worker
        // yet, and the rows are there with their questions.
        if ready.is_empty() {
            return true;
        }
        // A session with **no remote side** keeps the rows the person queued
        // and cannot move them: the strip says why, and the rows stay the
        // plan's own — a row that was failed for a pane that never had a
        // server would blame the file.
        if !self.start_queue_worker_on(pane) {
            return false;
        }
        // The **merge** rule travels with the plan: a folder that is
        // there already is merged, and the rule says what happens to the
        // files that are on **both** sides. The transfers that carry
        // **different** rules go in **different** plans, because a plan
        // carries one rule.
        let mut groups: Vec<(
            crate::transfer_queue::ConflictRule,
            Vec<(u64, crate::transfer_queue::PlannedTransfer)>,
        )> = Vec::new();
        for (id, transfer, rule) in ready {
            let group = match groups.iter_mut().find(|(existing, _)| *existing == rule) {
                Some((_, transfers)) => transfers,
                None => {
                    groups.push((rule, Vec::new()));
                    &mut groups.last_mut().expect("the group was just pushed").1
                }
            };
            group.push((id, transfer));
        }
        let moving: Vec<u64> = planned
            .iter()
            .copied()
            .filter(|id| self.row_is_moving(*id))
            .collect();
        let mut sent = false;
        for (rule, transfers) in groups {
            let (ids, transfers): (Vec<u64>, Vec<crate::transfer_queue::PlannedTransfer>) =
                transfers.into_iter().unzip();
            let plan = crate::queue_worker::QueuePlan {
                planned: ids.clone(),
                direction,
                transfers,
                conflict: rule,
            };
            let request = if plan.planned.iter().any(|id| moving.contains(id)) {
                crate::queue_worker::QueueRequest::EnqueueMove(plan)
            } else {
                crate::queue_worker::QueueRequest::Enqueue(plan)
            };
            // The plan goes to **that session's** worker; the planned ids
            // are recorded with it so a later `Failed` answer knows which
            // rows were this host's.
            if let Some(entry) = self
                .queue_workers
                .iter_mut()
                .find(|entry| Some(entry.owner) == owner)
            {
                entry.planned.extend(ids);
                sent |= entry.worker.send(request);
            }
        }
        sent
    }

    /// Answers one row's **conflict** question — and **only** that row.
    ///
    /// The **skip** sends nothing: the row says so and the question is
    /// closed. Every other answer sends the transfer on its way.
    ///
    /// ## The session the row belongs to
    ///
    /// The row asked its question when the plan was queued, and it carries the
    /// session that plan was made for. A row answered after that session has
    /// closed is **cancelled** with the sentence that says why: the engine of
    /// whichever session is showing now must not be started to move bytes
    /// nobody approved it for.
    pub fn files_answer_question(
        &mut self,
        id: u64,
        answer: crate::transfer_queue::ConflictAnswer,
    ) -> bool {
        let ids = self
            .files
            .as_ref()
            .map(|tab| tab.batch_question_ids(id))
            .unwrap_or_default();
        if ids.is_empty() {
            return false;
        }
        let mut answered = false;
        for question_id in ids {
            answered |= self.files_answer_question_one(question_id, answer);
        }
        answered
    }

    fn files_answer_question_one(
        &mut self,
        id: u64,
        answer: crate::transfer_queue::ConflictAnswer,
    ) -> bool {
        let Some(question) = self
            .files
            .as_ref()
            .and_then(|tab| tab.question_of(id).cloned())
        else {
            return false;
        };
        let direction = question.direction;
        // The connection the row was queued over, not only its pane: a pane
        // that connected again may be on another host.
        let (pane, gone) = match self.question_connections.remove(&id) {
            Some(connection) => {
                let pane = self.connection_index(&connection);
                (pane, pane.is_none())
            }
            None => {
                let pane = self.pending_operation_pane(question.owner);
                (pane, question.owner.is_some() && pane.is_none())
            }
        };
        if gone {
            // The session the row was queued for is gone: the answer cannot
            // travel, and the row says so instead of waiting for an engine
            // that would move it over another host. The question is closed
            // with the row — one that answers nothing must not go on asking.
            if let Some(tab) = self.files.as_mut() {
                tab.take_question(id);
                for row in tab.queue.rows_mut() {
                    if row.id == id {
                        row.state = crate::transfer_queue::QueueState::Cancelled;
                        row.note = Some(tr!("transfer-queue.session-gone"));
                    }
                }
            }
            self.note = tr!("transfer-queue.session-gone");
            self.refresh_files_panel();
            return true;
        }
        let Some(tab) = self.files.as_mut() else {
            return false;
        };
        let Some((transfer, conflict)) = tab.answer_question(id, answer) else {
            // The **skip**: the transfer does not go, and the row says so
            // rather than sitting in the queue for ever.
            if let Some(tab) = self.files.as_mut() {
                for row in tab.queue.rows_mut() {
                    if row.id == id {
                        row.state = crate::transfer_queue::QueueState::Cancelled;
                        row.note = Some(tr!("transfer-queue.skipped"));
                    }
                }
            }
            self.note = tr!("transfer-queue.skipped");
            self.refresh_files_panel();
            return true;
        };
        self.refresh_files_panel();
        if !self.start_queue_worker_on(pane) {
            return false;
        }
        let plan = crate::queue_worker::QueuePlan {
            planned: vec![id],
            direction,
            transfers: vec![transfer],
            conflict,
        };
        let owner_answered = pane
            .or_else(|| self.active_pane_index())
            .and_then(|index| self.panes.get(index))
            .map(|pane| pane.id);
        let request = if self.row_is_moving(id) {
            crate::queue_worker::QueueRequest::EnqueueMove(plan)
        } else {
            crate::queue_worker::QueueRequest::Enqueue(plan)
        };
        match self
            .queue_workers
            .iter_mut()
            .find(|entry| Some(entry.owner) == owner_answered)
        {
            Some(entry) => {
                entry.planned.push(id);
                entry.worker.send(request)
            }
            None => false,
        }
    }

    /// Marks the planned rows that no engine took over as **failed**, with the
    /// sentence that says why.
    pub(crate) fn fail_planned(&mut self, planned: &[u64], reason: &str) {
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        for row in tab.queue.rows_mut() {
            if planned.contains(&row.id) && row.state == crate::transfer_queue::QueueState::Queued {
                row.state = crate::transfer_queue::QueueState::Failed;
                row.note = Some(reason.to_string());
            }
        }
        self.refresh_files_panel();
    }

    /// Takes the **answers** every queue worker has given, and applies them.
    ///
    /// The drain is **not** a wait: the answers that have arrived are applied,
    /// and the ones that have not are waited for on the **next** frame. The
    /// window now holds **one worker per host**, so the frame asks each of
    /// them in turn and the answers land in the **one** queue list, every row
    /// with its own host and state.
    pub fn collect_queue_events(&mut self) -> bool {
        // (worker, planned rows of that worker, event) — the planned scope is
        // (which worker answered, its planned rows, the event) — the planned
        // scope is what a `Failed` answer is allowed to bury: one host's
        // channel that would not open fails **that host's** waiting rows, not
        // another host's.
        //
        // The planned rows are **shared**, not copied: the list was cloned for
        // **every** answer, so a queue of ten thousand files cloned a list of
        // ten thousand numbers ten thousand times. The **session** each answer
        // came from travels with it: whose folders the engine just wrote is
        // the pane's identity, and it is what the completion refresh goes to —
        // not whichever browser happens to be showing.
        let mut pending: Vec<(
            usize,
            crate::pane_tree::PaneId,
            Arc<Vec<u64>>,
            crate::queue_worker::QueueEvent,
        )> = Vec::new();
        for (index, entry) in self.queue_workers.iter_mut().enumerate() {
            let owner = entry.owner;
            let planned = Arc::new(entry.planned.clone());
            for event in entry.worker.drain() {
                pending.push((index, owner, Arc::clone(&planned), event));
            }
        }
        if pending.is_empty() {
            return false;
        }
        // The sessions whose rows **finished** in this drain.
        let mut landed: Vec<crate::pane_tree::PaneId> = Vec::new();
        for (worker, owner, own_planned, event) in pending {
            match event {
                crate::queue_worker::QueueEvent::Taken(planned) => {
                    // The engine took these rows over: they are **its** rows
                    // now, and the window's list of the rows that are still
                    // waiting does not keep them.
                    if let Some(entry) = self.queue_workers.get_mut(worker) {
                        entry.planned.retain(|id| !planned.contains(id));
                    }
                    if let Some(tab) = self.files.as_mut() {
                        for id in planned {
                            tab.queue.remove(id);
                        }
                    }
                }
                crate::queue_worker::QueueEvent::Moved { planned, result } => {
                    self.move_outcome(planned, result);
                }
                crate::queue_worker::QueueEvent::Rows(rows) => {
                    let newly_done: Vec<u64> = rows
                        .iter()
                        .filter(|row| {
                            row.state == crate::transfer_queue::QueueState::Done
                                && !self.queue_finished.contains(&row.id)
                        })
                        .map(|row| row.id)
                        .collect();
                    // The **fact**: a transfer finished. The names are read
                    // here, where the rows are — the queue is the engine's
                    // own list and the notice says what the engine did.
                    for row in rows.iter().filter(|row| {
                        row.state == crate::transfer_queue::QueueState::Done
                            && newly_done.contains(&row.id)
                    }) {
                        let name = row.name.clone();
                        let text = emuterra_session::tr!(
                            "notice.transfer-finished",
                            "name" => &name
                        );
                        self.raise_notice(crate::notice::NoticeKind::TransferFinished, text);
                    }
                    for id in &newly_done {
                        self.queue_finished.insert(*id);
                    }
                    // The **history** of the finished transfers is bounded:
                    // the set is there so that a row that is published twice
                    // does not raise two notices, and a queue that has moved
                    // on does not need the ids of every transfer it ever
                    // finished.
                    if self.queue_finished.len() > QUEUE_FINISHED_HISTORY {
                        self.queue_finished.clear();
                    }
                    for row in &rows {
                        if row.state == crate::transfer_queue::QueueState::Failed {
                            if let Some(note) = &row.note {
                                // The **details** keep the reason: the strip is one line and the
                                // next message takes it away, and a transfer
                                // that failed is a thing a person has to be
                                // able to read afterwards. The **host** rides
                                // with it — the one queue list holds several
                                // hosts' rows, and two transfers can fail with
                                // the same sentence.
                                let event = crate::status_details::StatusEvent::new(
                                    crate::status_details::StatusEventKind::Transfer,
                                    row.host.clone().or_else(|| self.queue_worker_alias(worker)),
                                    tr!("drop.failed", "reason" => note),
                                );
                                if self.drop_name.as_deref() == Some(row.name.as_str()) {
                                    self.say_failure(event);
                                    self.drop_name = None;
                                } else if self.queue_reported.insert(row.id) {
                                    self.remember_failure(event);
                                }
                            }
                        }
                        if row.state == crate::transfer_queue::QueueState::Done
                            && self.drop_name.as_deref() == Some(row.name.as_str())
                        {
                            self.note = tr!("drop.uploaded", "name" => row.name.as_str());
                            self.drop_name = None;
                        }
                    }
                    self.files_queue_merge(rows);
                    if !newly_done.is_empty() && !landed.contains(&owner) {
                        landed.push(owner);
                    }
                }
                crate::queue_worker::QueueEvent::Progress { done, total } => {
                    let name = self.drop_name.clone().unwrap_or_default();
                    if !name.is_empty() {
                        self.note = tr!(
                            "drop.progress",
                            "name" => &name,
                            "done" => &done.to_string(),
                            "total" => &total.to_string()
                        );
                    }
                }
                crate::queue_worker::QueueEvent::Refused {
                    planned,
                    name,
                    reason,
                } => {
                    // The row was refused: it will never become the
                    // engine's, so the worker's list of the rows that are
                    // still waiting does not keep it.
                    if let Some(entry) = self.queue_workers.get_mut(worker) {
                        entry.planned.retain(|id| *id != planned);
                    }
                    if let Some(tab) = self.files.as_mut() {
                        for row in tab.queue.rows_mut() {
                            if row.id == planned {
                                row.state = crate::transfer_queue::QueueState::Failed;
                                row.note = Some(reason.clone());
                            }
                        }
                    }
                    if self.drop_name.as_deref() == Some(name.as_str()) {
                        self.drop_name = None;
                    }
                    // The **details** keep the refusal and the host it
                    // belongs to.
                    self.queue_reported.insert(planned);
                    self.say_failure(crate::status_details::StatusEvent::new(
                        crate::status_details::StatusEventKind::Transfer,
                        self.queue_worker_alias(worker),
                        tr!("drop.failed", "reason" => &format!("{name}: {reason}")),
                    ));
                }
                crate::queue_worker::QueueEvent::Failed { reason } => {
                    let planned: Vec<u64> = self
                        .files
                        .as_ref()
                        .map(|tab| {
                            tab.queue
                                .rows()
                                .iter()
                                .filter(|row| {
                                    row.id >= crate::transfer_queue::PLANNED_ID_BASE
                                        && row.state == crate::transfer_queue::QueueState::Queued
                                        && own_planned.contains(&row.id)
                                })
                                .map(|row| row.id)
                                .collect()
                        })
                        .unwrap_or_default();
                    self.fail_planned(&planned, &reason);
                    self.drop_name = None;
                    // The **details** keep the failure and the host it
                    // belongs to.
                    for id in &planned {
                        self.queue_reported.insert(*id);
                    }
                    self.say_failure(crate::status_details::StatusEvent::new(
                        crate::status_details::StatusEventKind::Transfer,
                        self.queue_worker_alias(worker),
                        tr!("drop.failed", "reason" => &reason),
                    ));
                }
                crate::queue_worker::QueueEvent::JournalActionFinished { id, target } => {
                    if let Some(tab) = self.files.as_mut() {
                        tab.offer_tasks
                            .retain(|task| task.id != id || task.target != target);
                        if tab
                            .chosen_offer
                            .as_ref()
                            .is_some_and(|(chosen_id, chosen_target)| {
                                chosen_id == &id && chosen_target == &target
                            })
                        {
                            tab.chosen_offer = None;
                        }
                    }
                    self.refresh_files_panel();
                }
                crate::queue_worker::QueueEvent::Idle => {}
            }
        }
        if !landed.is_empty() {
            self.files_transfer_completed(&landed);
        }
        true
    }

    /// Reads the folders a finished transfer **wrote**, on the host whose
    /// worker wrote them.
    ///
    /// ## The failure this replaces
    ///
    /// The drain took the answers of every host's worker but kept only the
    /// planned ids of the one that sent them, and the completion refresh went
    /// to `self.sftp` — whichever browser happens to be showing. The browser
    /// of a session that is not showing lives in the stash, and coming back to
    /// it put the old folder back on the screen: upload to A, work on B, return
    /// to A, and A still does not show the file that arrived — while B was
    /// re-listed for nothing, and a person repeats an upload that already
    /// worked.
    ///
    /// ## What each case does
    ///
    /// * the host that finished **is** the browser on the screen: that browser
    ///   is listed again and the local folder is read again, as before — both
    ///   are in front of the person;
    /// * the host that finished is **not** showing and its browser is in the
    ///   stash: the browser is marked out of date and asked again on the frame
    ///   the person comes back to it. Listing a folder nobody is looking at
    ///   costs a network round trip per finished row, and the answer would
    ///   land on a frame that has something else to draw;
    /// * the host that finished has **no** browser: there is nothing to mark,
    ///   and a browser opened later reads the folder fresh.
    ///
    /// The **local** folder is one and is every host's destination, so a
    /// background completion can have landed a file in it — but the disk is
    /// not walked for a page nobody is looking at: the page is marked stale
    /// and reads the folder when it is opened.
    pub(crate) fn files_transfer_completed(&mut self, owners: &[crate::pane_tree::PaneId]) {
        if owners.is_empty() {
            return;
        }
        if owners.iter().any(|owner| self.sftp_owner == Some(*owner)) {
            self.files_refresh_after_transfer();
            return;
        }
        for owner in owners {
            self.sftp_mark_stale(*owner);
        }
        if self.files_page_is_shown() {
            // The page is up: the folder on the screen is read again now.
            self.files_refresh_local();
            self.refresh_files_panel();
        } else if let Some(tab) = self.files.as_mut() {
            tab.local_stale = true;
        }
    }

    /// Reads the **local** folder again — this machine's own, through the
    /// local-files worker (CODE-A-9).
    ///
    /// The read lives here because it is the machine's and not the server's:
    /// the pane waits in its loading state while the worker reads, and the
    /// answer lands on the frame that drains the worker.
    pub(crate) fn files_refresh_local(&mut self) {
        let Some(path) = self.files.as_ref().map(|tab| tab.local_path.clone()) else {
            return;
        };
        if let Some(tab) = self.files.as_mut() {
            tab.local_stale = false;
        }
        self.files_read_local(path);
    }

    /// Lists the **destination** again after a transfer — the pane shows the
    /// file the engine put there.
    ///
    /// The local listing is read here (it is this machine's and it is
    /// synchronous); the remote pane is asked, and its answer arrives on the
    /// frame that drains the SFTP worker — the same one listing the tab
    /// already draws.
    pub(crate) fn files_refresh_after_transfer(&mut self) {
        self.files_refresh_local();
        self.sftp_refresh();
        self.refresh_files_panel();
    }

    /// Puts the **engine's own rows** into the queue of the Files tab.
    ///
    /// The rows are a projection of the engine's tasks: a row that is already
    /// there is **replaced**, and a row that is new is **added**. The Files
    /// tab is built if it is not there — a queue that only exists while the
    /// panel is open is a queue nobody can watch.
    pub fn files_queue_merge(&mut self, rows: Vec<crate::transfer_queue::QueueRow>) {
        self.ensure_files_tab();
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        tab.queue.merge(rows);
        tab.prune_retry_plans();
        self.refresh_files_panel();
    }
}

/// One row of the **Download** dialog.
///
/// The row is kept as facts — the name, the remote path and whether it is a
/// folder — and **not** as a `PlannedTransfer`, because the destination is not
/// known until the person has typed it: the dialog is the question, and the
/// plan is the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SftpDownloadItem {
    /// The entry's own name.
    pub name: String,
    /// Its full path on the server.
    pub remote: String,
    /// Whether the entry is a folder — a tree for the queue.
    pub is_folder: bool,
}

/// What the **one** pending picker is for.
///
/// The kinds are the flows that ask the operating system for a file. They are
/// named **here** so that the slot has **one** door: a front end says which
/// flow it is, and the door keeps the invariant (one picker at a time).
pub enum PickerAsk {
    /// An **upload**: the files the person chose go to `remote`.
    Upload {
        /// The remote folder the files go into.
        remote: String,
    },
    /// A **download**: `items` go where the person chooses.
    Download {
        /// The entries the download is about.
        items: Vec<SftpDownloadItem>,
        /// The remote path of a file that is **opened** after it arrives.
        open_after: Option<String>,
    },
    /// The transfer confirmation's **Browse…**: a folder.
    ConfirmFolder,
    /// The Connect form's **Browse…**: the identity file.
    ConnectKey,
    /// The key form's **Browse…**: the key file.
    KeyFile,
    /// The folder key panel's **Browse…**: the key file.
    FolderKeyFile,
    /// The server keys add form's **Browse…**: a public key file.
    RemoteKeyFile,
}

impl TerminalApp {
    /// The **one** door to the operating system's file picker.
    ///
    /// ## One picker at a time
    ///
    /// The OS's dialog is up on its own thread, and a second one would be a
    /// second dialog on the screen — with the first one's answer thrown away.
    /// The guard lives **here**, in the door every ask comes through, and not
    /// in a front end: a door that only some callers guard is a door that is
    /// sometimes open twice.
    ///
    /// ## The refusal costs nothing
    ///
    /// The dialog is **not** started when the slot is taken: the answer is
    /// refused before the question is asked, so a refused ask never puts a
    /// window on the screen and never replaces the pending answer.
    pub(crate) fn acquire_picker(
        &mut self,
        ask: PickerAsk,
        request: crate::file_dialog::PickRequest,
    ) -> bool {
        if self.picker_busy() {
            return false;
        }
        // The plan of the **last** flow is the plan of this one, from the
        // moment the flow starts: a window that still says where it queued
        // something after the person has been asked again is a window
        // answering about the wrong thing. The key pickers plan no transfer,
        // so they leave the plan alone.
        if matches!(ask, PickerAsk::Upload { .. } | PickerAsk::Download { .. }) {
            self.sftp_planned.clear();
        }
        let pick = match ask {
            PickerAsk::Upload { remote } => {
                let connection = self.browser_connection();
                let handle = self.file_picker.pick_open(request);
                SftpPick::Upload {
                    remote,
                    connection,
                    handle,
                }
            }
            PickerAsk::Download { items, open_after } => {
                let connection = self.browser_connection();
                let handle = self.file_picker.pick_save(request);
                SftpPick::Download {
                    items,
                    open_after,
                    connection,
                    handle,
                }
            }
            PickerAsk::ConfirmFolder => {
                let handle = self.file_picker.pick_open(request);
                SftpPick::ConfirmFolder { handle }
            }
            PickerAsk::ConnectKey => {
                let handle = self.file_picker.pick_open(request);
                SftpPick::ConnectKeyFile { handle }
            }
            PickerAsk::KeyFile => {
                let handle = self.file_picker.pick_open(request);
                SftpPick::KeyFile { handle }
            }
            PickerAsk::FolderKeyFile => {
                let handle = self.file_picker.pick_open(request);
                SftpPick::FolderKeyFile { handle }
            }
            PickerAsk::RemoteKeyFile => {
                let handle = self.file_picker.pick_open(request);
                SftpPick::RemoteKeyFile { handle }
            }
        };
        self.sftp_pick = Some(pick);
        true
    }

    /// Whether a picker is **already up** — and says so.
    ///
    /// The same door's first question, asked on its own where a flow has to
    /// know the answer before it can build its question (the sidebar's
    /// upload asks *whether* there is a browser before it asks the operating
    /// system for a file).
    pub(crate) fn picker_busy(&mut self) -> bool {
        if self.sftp_pick.is_some() {
            self.note = tr!("sftp-picker.busy").to_string();
            true
        } else {
            false
        }
    }

    /// The session a **delayed file operation** is created for.
    ///
    /// ## The browser's pane, and why it is the answer
    ///
    /// A dialog that asks where the files go is asked about **the folder the
    /// browser shows**, and the browser belongs to one session — the pane
    /// [`Self::sftp_owner`] names. The pane **identity** and not its index: a
    /// tab that closes renumbers the panes above it, a split renumbers the
    /// tab's own, and a background connect that arrives with a new tab makes
    /// the active pane another session's. The id is the same session through
    /// all three.
    ///
    /// A window with no browser yet has no session to bind, and answers
    /// `None`: such a dialog cannot be up, because every ask needs the
    /// browser's folder first.
    pub(crate) fn file_operation_owner(&self) -> Option<crate::pane_tree::PaneId> {
        self.sftp_owner
            .or_else(|| self.active_pane().map(|pane| pane.id))
    }

    /// The pane a dialog's answer may act on: the one it was asked from,
    /// while that still has the connection it had then. `None` for the
    /// connection is the window's older rule, the active pane.
    pub(crate) fn pending_connection_pane(
        &self,
        connection: Option<super::edit::Connection>,
    ) -> Option<usize> {
        match connection {
            Some(connection) => self.connection_index(&connection),
            None => self.active_pane_index(),
        }
    }

    /// The pane a pending operation may act on: the session it was **created
    /// for** while that pane is open, and `None` when it has closed.
    ///
    /// `None` for an operation that named no session — the window's older
    /// rule, the active pane, is the answer then.
    pub(crate) fn pending_operation_pane(
        &self,
        owner: Option<crate::pane_tree::PaneId>,
    ) -> Option<usize> {
        match owner {
            Some(id) => self.pane_index_of(id),
            None => self.active_pane_index(),
        }
    }
}

/// The **file picker** that is up, waiting for an answer.
///
/// The operating system's own dialog is modal to itself, so it runs on a
/// **worker thread** and the answer comes back through a channel the window
/// drains on its next tick ([`TerminalApp::tick_file_pick`]).
pub(crate) enum SftpPick {
    /// The **download**: where the selection goes.
    Download {
        /// The entries the person chose when the dialog opened.
        items: Vec<SftpDownloadItem>,
        /// The remote path of the single file an **Open** outcome is waiting
        /// for.
        ///
        /// `Some` when the dialog was opened by the browser's *Open* of a
        /// binary file (or by `sftp.double_click_action = "download"`): the
        /// file is fetched through the **edit worker** and opened with the
        /// window's own opener. `None` for *Download…*, whose selection goes
        /// through the transfer queue.
        open_after: Option<String>,
        /// The pane it was asked from and the connection it had.
        connection: Option<super::edit::Connection>,
        /// The answer, when it arrives.
        handle: crate::file_dialog::PickHandle,
    },
    /// The **upload**: which files come.
    Upload {
        /// The remote folder the files go into.
        remote: String,
        /// The pane it was asked from and the connection it had.
        connection: Option<super::edit::Connection>,
        /// The answer, when it arrives.
        handle: crate::file_dialog::PickHandle,
    },
    /// The key form's **Browse…**: one key file for the *Key* row.
    KeyFile {
        /// The answer, when it arrives.
        handle: crate::file_dialog::PickHandle,
    },
    /// The folder key panel's **Browse…**: one key file for the *Key file* row.
    FolderKeyFile {
        /// The answer, when it arrives.
        handle: crate::file_dialog::PickHandle,
    },
    /// The server keys add form's **Browse…**: one public key file.
    RemoteKeyFile {
        /// The answer, when it arrives.
        handle: crate::file_dialog::PickHandle,
    },
    /// The transfer confirmation's **Browse…**: one folder.
    ConfirmFolder {
        /// The answer, when it arrives.
        handle: crate::file_dialog::PickHandle,
    },
    /// The Connect form's **Browse…**: one key file for the *Identity file*
    /// row.
    ConnectKeyFile {
        /// The answer, when it arrives.
        handle: crate::file_dialog::PickHandle,
    },
}
