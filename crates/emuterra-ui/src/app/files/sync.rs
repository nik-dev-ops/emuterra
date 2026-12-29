use super::*;

impl TerminalApp {
    // ── The sync panel ────────────────────────────────
    //
    // The **folder comparison** and the **sync**: the plan is shown before
    // anything is written, and the removals are asked for every time. Every
    // action goes through `emuterra-core`'s `sync` module — the one
    // `emt sync` calls — so the plan a person approves in the window
    // and the plan a script runs are the same plan.

    /// Whether the **sync panel** is open.
    pub fn sync_panel_is_open(&self) -> bool {
        self.sync_panel.is_some()
    }

    /// `F9` — the **sync panel** opens.
    ///
    /// The source is the **local pane's** folder — the pane the person is
    /// looking at — and the destination is typed in: the window has **one**
    /// local pane, and the folder to sync into is the person's own.
    ///
    /// ## The server's pane
    ///
    /// When the session has a **remote side**, the destination is the
    /// **server's pane** — the folder the browser is looking at — and the
    /// comparison and the run happen on the **worker**. A session without a
    /// remote side gets the panel of two folders of this machine, as before.
    pub fn files_sync(&mut self) {
        let source = self
            .files
            .as_ref()
            .map(|tab| tab.local_path.to_string_lossy().into_owned())
            .unwrap_or_default();
        let algo = self.settings_algo();
        let remote = self.files_remote_directory();
        let host = match remote {
            Some(_) => self.start_sync_worker(),
            None => None,
        };
        let panel = match (remote, host) {
            (Some(path), Some(host)) => {
                let mut panel = crate::sync_dialog::SyncPanel::with_remote(
                    source,
                    path,
                    crate::sync_dialog::RemoteEnd::Destination,
                    algo,
                    false,
                );
                panel.set_host(host);
                panel
            }
            _ => crate::sync_dialog::SyncPanel::new(source, String::new(), algo, false),
        };
        self.sync_panel = Some(panel);
        self.open_sync_panel();
    }

    /// Starts a **sync worker** over the connection of the pane whose folder
    /// is in the panel, and answers that host's name.
    ///
    /// `None` when that pane has no remote side: the panel then compares two
    /// folders of this machine. Every panel gets a worker of its own, so that
    /// none reaches the host an earlier one was opened on.
    pub(crate) fn start_sync_worker(&mut self) -> Option<String> {
        self.end_sync_worker();
        let connection = self.browser_connection()?;
        let pane = self.panes.get(self.connection_index(&connection)?)?;
        // **SCP mode** has no SFTP channel: this feature needs one, and the
        // strip says so instead of failing later with the refusal.
        if pane.session.is_scp() {
            self.note = tr!("status.scp-needs-sftp");
            return None;
        }
        let channels = pane.session.sync_channels()?;
        let host = pane.tab.title.clone();
        let worker = crate::sftp_worker::SyncWorker::start(
            channels,
            self.settings.bool_or_default("ssh.sftp_subsystem"),
            self.settings.clone(),
            self.settings_algo(),
        );
        self.sync_worker = Some((connection, worker));
        Some(host)
    }

    /// Ends the sync worker without waiting for what it is doing.
    pub(crate) fn end_sync_worker(&mut self) {
        if let Some((_, worker)) = self.sync_worker.take() {
            crate::app::window::drop_off_thread(worker);
        }
    }

    /// The panel's worker, while the session it belongs to is still there;
    /// otherwise the reason is said.
    fn live_sync_worker(&mut self) -> Option<&crate::sftp_worker::SyncWorker> {
        let Some((connection, _)) = self.sync_worker.as_ref() else {
            self.note = tr!("sync-panel.no-remote");
            return None;
        };
        if self.connection_index(connection).is_none() {
            self.end_sync_worker();
            self.note = tr!("sync-panel.session-gone");
            return None;
        }
        self.sync_worker.as_ref().map(|(_, worker)| worker)
    }

    /// Puts the **sync panel** up.
    pub(crate) fn open_sync_panel(&mut self) {
        let Some(panel) = self.sync_panel.as_ref() else {
            return;
        };
        let modal = panel.modal().clone();
        self.open_modal(modal, crate::icons::dialog_icon("dialog.files-sync"));
    }

    /// Closes the **sync panel**.
    pub(crate) fn close_sync_panel(&mut self) {
        self.sync_panel = None;
        self.close_modal();
    }

    /// The algorithm the checksums are taken with — the **settings'** own.
    pub(crate) fn settings_algo(&self) -> emuterra_transfer::verify::ChecksumAlgo {
        emuterra_transfer::verify::Verifier::from_settings(&self.settings).algo()
    }

    /// A button of the **sync panel** was pressed.
    ///
    /// The panel **stays open** when the answer is refused — the person is
    /// told why and may fix it.
    pub fn sync_button(&mut self, key: &str, values: &[(String, String)]) -> bool {
        match key {
            crate::sync_dialog::CANCEL => {
                self.close_sync_panel();
                true
            }
            crate::sync_dialog::COMPARE => {
                self.sync_compare(values);
                true
            }
            crate::sync_dialog::RUN => {
                self.sync_run(values);
                true
            }
            crate::sync_dialog::COMPARE_TEXT => {
                self.sync_compare_text();
                true
            }
            _ => false,
        }
    }

    /// **Compares** the two folders and shows the plan.
    pub(crate) fn sync_compare(&mut self, values: &[(String, String)]) {
        self.sync_read_fields(values);
        if self.sync_panel_is_remote() {
            self.sync_request_compare();
            return;
        }
        let Some(panel) = self.sync_panel.as_mut() else {
            return;
        };
        match panel.compare() {
            Ok(()) => {
                let copies = panel.plan().map(|plan| plan.copies.len()).unwrap_or(0);
                let removals = panel.plan().map(|plan| plan.removals.len()).unwrap_or(0);
                self.note = tr!(
                    "sync-panel.plan-summary",
                    "copied" => &copies.to_string(),
                    "removed" => &removals.to_string()
                );
                self.replace_sync_panel();
            }
            Err(reason) => {
                self.note = reason.to_string();
            }
        }
    }

    /// **Runs** the plan — after it was shown.
    pub(crate) fn sync_run(&mut self, values: &[(String, String)]) {
        self.sync_read_fields(values);
        if self.sync_panel_is_remote() {
            self.sync_request_run();
            return;
        }
        let Some(panel) = self.sync_panel.as_mut() else {
            return;
        };
        match panel.run() {
            Ok(report) => {
                let copied = report.copied.len();
                let removed = report.removed.len();
                self.note = tr!("sync-panel.done", "copied" => &copied.to_string(), "removed" => &removed.to_string());
                self.replace_sync_panel();
            }
            Err(reason) => {
                self.note = reason.to_string();
            }
        }
    }

    /// Whether the panel's comparison is **over the server**.
    pub(crate) fn sync_panel_is_remote(&self) -> bool {
        self.sync_panel
            .as_ref()
            .and_then(|panel| panel.remote_end())
            .is_some()
    }

    /// Asks the **worker** to compare the two folders — and returns at once.
    ///
    /// The answer arrives as an event, and the panel shows the plan when it
    /// does: a frame must never wait for the network.
    pub(crate) fn sync_request_compare(&mut self) {
        if self.live_sync_worker().is_none() {
            return;
        }
        let (Some((_, worker)), Some(panel)) =
            (self.sync_worker.as_ref(), self.sync_panel.as_ref())
        else {
            return;
        };
        if panel.request_compare(worker) {
            self.note = tr!("sync-panel.comparing");
            self.replace_sync_panel();
        } else {
            self.note = tr!("sync-panel.no-remote");
        }
    }

    /// Asks the **worker** to carry the plan out — and returns at once.
    pub(crate) fn sync_request_run(&mut self) {
        if self.live_sync_worker().is_none() {
            return;
        }
        let (Some((_, worker)), Some(panel)) =
            (self.sync_worker.as_ref(), self.sync_panel.as_ref())
        else {
            return;
        };
        match panel.request_run(worker) {
            Ok(true) => {
                self.note = tr!("sync-panel.running");
                self.replace_sync_panel();
            }
            Ok(false) => self.note = tr!("sync-panel.no-remote"),
            Err(reason) => self.note = reason.to_string(),
        }
    }

    /// Takes the **answers** the worker has given, and applies them.
    ///
    /// The drain is **not** a wait: the answers that have arrived are applied,
    /// and the ones that have not are waited for on the **next** frame.
    pub fn collect_sync_events(&mut self) -> bool {
        let Some((_, worker)) = self.sync_worker.as_mut() else {
            return false;
        };
        let events = worker.drain();
        if events.is_empty() {
            return false;
        }
        for event in events {
            match event {
                crate::sftp_worker::SyncEvent::Compared { plan } => {
                    let copies = plan.copies.len();
                    let removals = plan.removals.len();
                    if let Some(panel) = self.sync_panel.as_mut() {
                        panel.show_plan(plan);
                    }
                    self.note = tr!(
                        "sync-panel.plan-summary",
                        "copied" => &copies.to_string(),
                        "removed" => &removals.to_string()
                    );
                    self.replace_sync_panel();
                }
                crate::sftp_worker::SyncEvent::Ran { report } => {
                    let copied = report.copied.len();
                    let removed = report.removed.len();
                    self.note = tr!(
                        "sync-panel.done",
                        "copied" => &copied.to_string(),
                        "removed" => &removed.to_string()
                    );
                    self.replace_sync_panel();
                }
                crate::sftp_worker::SyncEvent::Text {
                    outcome,
                    left,
                    right,
                } => {
                    let panel = crate::diff_view::diff_panel(&left, &right, &outcome);
                    // The **diff view** is its own panel: the sync panel's rows
                    // are gone with it, and `F9` opens the sync panel again.
                    self.sync_panel = None;
                    self.open_modal(panel, crate::icons::dialog_icon("dialog.files-sync"));
                }
                crate::sftp_worker::SyncEvent::Failed { reason } => {
                    self.note = reason.to_string();
                }
            }
        }
        true
    }

    /// **Compares a pair as text** — the diff view of the plan's chosen row.
    ///
    /// The pair is the file of the **source** and the file of the
    /// **destination** that has the same name, and the comparison is the
    /// crate's own Myers walk (the one `emt diff --text` calls).
    pub(crate) fn sync_compare_text(&mut self) {
        let Some(index) = self.modal.as_ref().and_then(|modal| {
            modal.rows.iter().find_map(|row| match row {
                crate::modal::ModalRow::List { key, selected, .. }
                    if key == crate::sync_dialog::PLAN =>
                {
                    Some(*selected)
                }
                _ => None,
            })
        }) else {
            return;
        };
        if self.sync_panel_is_remote() {
            self.sync_request_text(index);
            return;
        }
        let Some((left, right)) = self
            .sync_panel
            .as_ref()
            .and_then(|panel| panel.text_pair(index))
        else {
            self.note = tr!("sync-panel.no-pair");
            return;
        };
        let settings = emuterra_transfer::textdiff::DiffSettings::from_settings(&self.settings);
        let outcome = match crate::diff_view::compare_text(&left, &right, &settings) {
            Ok(outcome) => outcome,
            Err(reason) => {
                self.note = reason.to_string();
                return;
            }
        };
        let panel = crate::diff_view::diff_panel(
            &left.to_string_lossy(),
            &right.to_string_lossy(),
            &outcome,
        );
        // The **diff view** is its own panel: the sync panel's rows are gone
        // with it, and `F9` opens the sync panel again.
        self.sync_panel = None;
        self.open_modal(panel, crate::icons::dialog_icon("dialog.files-sync"));
    }

    /// Asks the **worker** to compare one pair as text — and returns at once.
    ///
    /// A pair whose one side is on the server is read over the network, and
    /// the reading happens on the worker's thread: a frame must never wait
    /// for the network.
    pub(crate) fn sync_request_text(&mut self, index: usize) {
        if self.live_sync_worker().is_none() {
            return;
        }
        let Some((_, worker)) = self.sync_worker.as_ref() else {
            return;
        };
        let settings = emuterra_transfer::textdiff::DiffSettings::from_settings(&self.settings);
        let Some(sent) = self
            .sync_panel
            .as_ref()
            .and_then(|panel| panel.request_text(worker, index, settings))
        else {
            self.note = tr!("sync-panel.no-pair");
            return;
        };
        if !sent {
            self.note = tr!("sync-panel.no-remote");
        }
    }

    /// Reads the panel's **fields** into the panel's own state.
    pub(crate) fn sync_read_fields(&mut self, values: &[(String, String)]) {
        let source = value_of(values, crate::sync_dialog::SOURCE).to_string();
        let destination = value_of(values, crate::sync_dialog::DESTINATION).to_string();
        let delete = value_of(values, crate::sync_dialog::DELETE_EXTRAS) == "true";
        let Some(panel) = self.sync_panel.as_mut() else {
            return;
        };
        panel.set_source(source);
        panel.set_destination(destination);
        if delete != panel.delete_extras() {
            if let Err(reason) = panel.set_delete_extras(delete) {
                self.note = reason.to_string();
            }
        }
    }

    /// The panel's rows, put back on the screen.
    pub(crate) fn replace_sync_panel(&mut self) {
        let Some(panel) = self.sync_panel.as_ref() else {
            return;
        };
        let modal = panel.modal().clone();
        self.replace_modal(modal);
    }

    /// The **sync panel** follows every keystroke.
    ///
    /// The box that ticks the removals is **live**: the plan is recomputed
    /// when it changes, so the plan on the screen is the plan that will run —
    /// a person who ticks the box sees the files it will remove before they
    /// press *Run*.
    ///
    /// Over the **server** the new plan is asked of the **worker**: the
    /// comparison walks the server's tree, and the frame must not wait for
    /// it.
    pub(crate) fn refresh_sync_panel(&mut self) {
        if self.sync_panel.is_none() {
            return;
        }
        let Some(values) = self.modal.as_ref().map(|modal| modal.submit()) else {
            return;
        };
        let delete = value_of(&values, crate::sync_dialog::DELETE_EXTRAS) == "true";
        let Some(panel) = self.sync_panel.as_mut() else {
            return;
        };
        if delete == panel.delete_extras() {
            return;
        }
        let outcome = panel.set_delete_extras(delete);
        match outcome {
            Ok(()) => {
                if self.sync_panel_is_remote() {
                    self.sync_request_compare();
                } else {
                    self.replace_sync_panel();
                }
            }
            Err(reason) => self.note = reason.to_string(),
        }
    }
}
