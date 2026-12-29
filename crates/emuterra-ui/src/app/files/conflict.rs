use super::*;

impl TerminalApp {
    /// Opens the **conflict dialog** for the first batch that asks and has not
    /// been dismissed, and notices when the dialog was closed with `Esc`.
    pub(crate) fn tick_conflict_dialog(&mut self) -> bool {
        if let Some(first) = self.conflict_dialog {
            if !self.modal_is_open() {
                // Closed without an answer: the rows keep their inline
                // answers and the batch is not asked again.
                let batch = self
                    .files
                    .as_ref()
                    .and_then(|tab| tab.question_of(first).map(|q| q.batch_id));
                self.conflict_dialog = None;
                if let Some(batch) = batch {
                    self.conflict_dismissed.push(batch);
                }
                return true;
            }
            return false;
        }
        if self.modal_is_open() {
            return false;
        }
        let Some(tab) = self.files.as_ref() else {
            return false;
        };
        let Some(question) = tab
            .questions
            .iter()
            .find(|q| !self.conflict_dismissed.contains(&q.batch_id))
        else {
            return false;
        };
        let remaining = tab
            .questions
            .iter()
            .filter(|q| q.batch_id == question.batch_id)
            .count();
        let name = question.name.clone();
        let zone = self.page_zone();
        let side = |file: Option<crate::transfer_queue::FileFacts>| -> String {
            crate::conflict_dialog::describe(
                file.map(|file| file.size),
                file.and_then(|file| file.modified)
                    .map(|seconds| crate::clock::from_unix_with(seconds, zone).date()),
            )
        };
        // *Resume* needs a file whose destination is shorter than its source.
        let can_resume = !question.transfer.is_folder
            && emuterra_viewmodel::queue::can_resume(
                question.arriving.map(|file| file.size),
                question.existing.map(|file| file.size),
            );
        let (source, destination) = (side(question.arriving), side(question.existing));
        let facts = crate::conflict_dialog::Facts {
            name,
            existing: destination,
            incoming: source,
            remaining,
            can_resume,
        };
        let first = question.id;
        self.conflict_dialog = Some(first);
        self.open_modal(
            crate::conflict_dialog::modal(&facts),
            crate::icons::dialog_icon("dialog.files-conflict"),
        );
        true
    }

    /// A button of the conflict dialog.
    pub(crate) fn conflict_dialog_answered(&mut self, button: &str, values: &[(String, String)]) {
        let Some(first) = self.conflict_dialog.take() else {
            return;
        };
        let apply_all = values
            .iter()
            .any(|(key, value)| key == crate::conflict_dialog::APPLY_ALL && value == "true");
        let batch = self
            .files
            .as_ref()
            .and_then(|tab| tab.question_of(first).map(|q| q.batch_id));
        self.close_modal();
        let Some(answer) = crate::conflict_dialog::answer_of(button) else {
            // Cancel: the rows keep their inline answers.
            if let Some(batch) = batch {
                self.conflict_dismissed.push(batch);
            }
            return;
        };
        if let Some(tab) = self.files.as_mut() {
            if let Some(question) = tab.questions.iter_mut().find(|q| q.id == first) {
                question.apply_to_all = apply_all;
            }
        }
        self.files_answer_question(first, answer);
    }

    /// A button in a transfer row, or the dock's *Clear done*.
    pub fn files_row_action(&mut self, id: u64, action: crate::chrome::RowAction) {
        use crate::chrome::RowAction as A;
        if action == A::ClearDone {
            let cleared = self
                .files
                .as_mut()
                .map(|tab| tab.clear_done_ids())
                .unwrap_or_default();
            self.forget_queue_rows(&cleared);
            self.refresh_files_panel();
            return;
        }
        let Some(row) = self
            .files
            .as_ref()
            .and_then(|tab| tab.queue.rows().iter().find(|row| row.id == id).cloned())
        else {
            return;
        };
        if let Some(tab) = self.files.as_mut() {
            tab.chosen = Some(id);
            // The row's own button: an offer chosen in the bar is not meant.
            tab.chosen_offer = None;
        }
        match action {
            A::Pause => {
                self.files_button(crate::transfer_queue::PAUSE);
            }
            A::Resume => {
                self.files_button(crate::transfer_queue::RESUME);
            }
            A::Cancel => {
                self.files_button(crate::file_ops_dialog::CANCEL);
            }
            A::Retry | A::Restart => self.files_retry_row(&row),
            A::Remove => {
                if row.state.is_finished() {
                    if let Some(tab) = self.files.as_mut() {
                        tab.queue.remove(id);
                        tab.prune_retry_plans();
                        if tab.chosen == Some(id) {
                            tab.chosen = None;
                        }
                    }
                    self.forget_queue_rows(&[id]);
                }
            }
            A::Details => {
                // The whole reason: copied, and named in the status line.
                let reason = row.note.clone().unwrap_or_else(|| row.text());
                let _ = self.clipboard.set_text(&reason);
                self.note = tr!("transfer-queue.details-copied", "name" => &row.name);
            }
            A::ClearDone => {}
        }
        self.refresh_files_panel();
    }

    /// Repeats the transfer of `row`: the same source and destination, on a
    /// session of the same host. Without one the row says so and nothing is
    /// sent.
    fn files_retry_row(&mut self, row: &crate::transfer_queue::QueueRow) {
        let Some(plan) = self.retry_plan_of(row) else {
            self.note = tr!("transfer-queue.retry-unavailable", "name" => &row.name);
            return;
        };
        let Some(pane) = self.pane_for_host(plan.owner, &plan.host) else {
            let sentence = tr!("transfer-queue.retry-session-gone", "host" => &plan.host);
            if let Some(tab) = self.files.as_mut() {
                for kept in tab.queue.rows_mut() {
                    if kept.id == row.id {
                        kept.note = Some(sentence.clone());
                    }
                }
            }
            self.note = sentence;
            return;
        };
        let owner = self.panes.get(pane).map(|pane| pane.id);
        let mut into = plan.destination;
        if let Some(tab) = self.files.as_ref() {
            // What the folder holds now, when it is the one on the screen.
            let listed = match plan.direction {
                emuterra_core::transfer::Direction::Upload => (self.sftp_owner == owner
                    && tab.remote_path == into.folder)
                    .then(|| tab.remote.entry_names()),
                emuterra_core::transfer::Direction::Download => (tab.local_path
                    == std::path::Path::new(&into.folder))
                .then(|| tab.local.entry_names()),
            };
            into.names.extend(listed.unwrap_or_default());
        }
        if let Some(tab) = self.files.as_mut() {
            tab.queue.remove(row.id);
            tab.prune_retry_plans();
        }
        if row.state.is_finished() {
            self.forget_queue_rows(&[row.id]);
        }
        self.enqueue_plan_into(Some(pane), vec![plan.transfer], plan.direction, Some(into));
    }

    /// What a retry of `row` has to repeat. A row of the engine names its own
    /// files and host; a planned one has its plan kept.
    fn retry_plan_of(
        &self,
        row: &crate::transfer_queue::QueueRow,
    ) -> Option<crate::transfer_queue::RetryPlan> {
        let tab = self.files.as_ref()?;
        let (Some(details), Some(host)) = (row.details.as_ref(), row.host.as_ref()) else {
            return tab.retry_plan_for(row.id);
        };
        let upload = details.upload?;
        let folder = if upload {
            match details.destination.rsplit_once('/') {
                Some(("", _)) => "/".to_string(),
                Some((folder, _)) => folder.to_string(),
                None => String::new(),
            }
        } else {
            std::path::Path::new(&details.destination)
                .parent()
                .map(|folder| folder.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        Some(crate::transfer_queue::RetryPlan {
            id: row.id,
            direction: if upload {
                emuterra_core::transfer::Direction::Upload
            } else {
                emuterra_core::transfer::Direction::Download
            },
            transfer: crate::transfer_queue::PlannedTransfer {
                source: details.source.clone(),
                destination: details.destination.clone(),
                is_folder: false,
                files: None,
            },
            owner: None,
            host: host.clone(),
            destination: crate::transfer_queue::Destination::new(folder),
        })
    }

    /// The pane a retry may use: a connected session of `host`, the one the
    /// row was queued for when it is still that.
    fn pane_for_host(&self, owner: Option<crate::pane_tree::PaneId>, host: &str) -> Option<usize> {
        let usable = |index: &usize| {
            self.panes.get(*index).is_some_and(|pane| {
                pane.tab.connected
                    && (pane.session.sync_channels().is_some()
                        || self.queue_stream_opener.is_some())
            }) && self.queue_identity(*index).0 == host
        };
        owner
            .and_then(|owner| self.pane_index_of(owner))
            .filter(usable)
            .or_else(|| (0..self.panes.len()).find(usable))
    }

    /// Tells every queue worker to drop these **finished** rows: out of its
    /// engine, its published tail and the journal. A worker drops the ids
    /// that are not its own, so the ids go to each of them.
    pub(crate) fn forget_queue_rows(&mut self, ids: &[u64]) {
        for entry in &self.queue_workers {
            for id in ids {
                entry
                    .worker
                    .send(crate::queue_worker::QueueRequest::Forget(*id));
            }
        }
        if let Some(tab) = self.files.as_mut() {
            tab.prune_retry_plans();
        }
    }
}
