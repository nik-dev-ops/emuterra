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
        let (local_is_source, name) = (
            question.direction == emuterra_core::transfer::Direction::Upload,
            question.name.clone(),
        );
        let zone = self.page_zone();
        let side = |pane: &crate::file_pane::FilePane| -> String {
            let entry = pane
                .rows()
                .iter()
                .find(|row| row.entry.name == name)
                .map(|row| &row.entry);
            crate::conflict_dialog::describe(
                entry.map(|e| e.size),
                entry
                    .and_then(|e| e.modified)
                    .map(|seconds| crate::clock::from_unix_with(seconds, zone).date()),
            )
        };
        let (source, destination) = if local_is_source {
            (side(&tab.local), side(&tab.remote))
        } else {
            (side(&tab.remote), side(&tab.local))
        };
        // *Resume* needs a file whose destination is shorter than its source.
        let sizes = |pane: &crate::file_pane::FilePane| -> Option<u64> {
            pane.rows()
                .iter()
                .find(|row| row.entry.name == name)
                .map(|row| row.entry.size)
        };
        let (source_pane, destination_pane) = if local_is_source {
            (&tab.local, &tab.remote)
        } else {
            (&tab.remote, &tab.local)
        };
        let can_resume = !question.transfer.is_folder
            && emuterra_viewmodel::queue::can_resume(sizes(source_pane), sizes(destination_pane));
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
    pub(crate) fn files_row_action(&mut self, id: u64, action: crate::chrome::RowAction) {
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
            A::Retry | A::Restart => {
                let plan = self
                    .files
                    .as_ref()
                    .and_then(|tab| tab.retry_plan_for(&row.name));
                if let Some((direction, transfer)) = plan {
                    if let Some(tab) = self.files.as_mut() {
                        tab.queue.remove(id);
                        tab.prune_retry_plans();
                    }
                    if row.state.is_finished() {
                        self.forget_queue_rows(&[id]);
                    }
                    self.enqueue_plan(vec![transfer], direction);
                }
            }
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
