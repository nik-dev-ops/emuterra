//! The window's side of the **transfer confirmation**: what asks it, what a
//! confirmed answer starts, and the delete that a move waits for.

use super::*;
use crate::transfer_queue::PlannedTransfer;
use emuterra_core::transfer::Direction;

/// A transfer that is waiting for the person's *yes*.
pub(crate) struct PendingConfirm {
    /// What the form shows.
    pub(crate) confirm: crate::transfer_confirm::Confirm,
    /// The plan, with the destinations of the **prefilled** folder.
    pub(crate) plan: Vec<PlannedTransfer>,
    /// The session the transfer is for.
    pub(crate) pane: Option<usize>,
}

/// A **move** whose originals are deleted once every copy is done.
pub(crate) struct MoveBatch {
    /// The names of the queue rows that carry the copies.
    pub(crate) names: Vec<String>,
    /// The originals: path and whether it is a folder.
    pub(crate) originals: Vec<(String, bool)>,
    /// Whether the originals are on this machine.
    pub(crate) local: bool,
}

impl TerminalApp {
    /// Asks the confirmation — or, when the person turned it off, runs the
    /// plan at once. `folder` is the destination folder the plan was made for.
    pub(crate) fn confirm_or_run(
        &mut self,
        plan: Vec<PlannedTransfer>,
        direction: Direction,
        moves: bool,
        folder: String,
        pane: Option<usize>,
    ) {
        let asks = self.settings.bool_or_default("sftp.confirm_transfer");
        // A move always asks: it ends in a delete.
        if !asks && !moves {
            self.run_confirmed_plan(plan, direction, false, pane);
            return;
        }
        let confirm = crate::transfer_confirm::Confirm {
            direction,
            moves,
            names: plan.iter().map(|item| item.name().to_string()).collect(),
            folder,
            folder_is_local: direction == Direction::Download,
            summary: crate::transfer_confirm::settings_summary(&self.settings),
            background: self.settings.bool_or_default("sftp.transfer_background"),
        };
        self.open_modal(
            confirm.modal(),
            crate::icons::dialog_icon("dialog.files-conflict"),
        );
        self.transfer_confirm = Some(PendingConfirm {
            confirm,
            plan,
            pane,
        });
    }

    /// A button of the confirmation form.
    pub(crate) fn transfer_confirm_answered(&mut self, button: &str, values: &[(String, String)]) {
        use crate::transfer_confirm as tc;
        if button == tc::BROWSE {
            // The form stays up; the folder picker fills the field.
            let folder = values
                .iter()
                .find(|(key, _)| key == tc::FOLDER)
                .map(|(_, value)| value.clone())
                .unwrap_or_default();
            let mut request = crate::file_dialog::PickRequest::open().directory(true);
            if !folder.is_empty() {
                request = request.in_folder(folder);
            }
            self.acquire_picker(PickerAsk::ConfirmFolder, request);
            return;
        }
        if button == tc::CHANGE {
            self.show_settings_page_section("Transfer");
            return;
        }
        let Some(pending) = self.transfer_confirm.take() else {
            return;
        };
        if button != tc::GO {
            self.close_modal();
            self.note = tr!("sftp-picker.cancelled").to_string();
            return;
        }
        let answer = match tc::read_answer(values) {
            Ok(answer) => answer,
            Err(reason) => {
                // The form stays: a refused folder must not throw it away.
                self.note = reason;
                self.transfer_confirm = Some(pending);
                return;
            }
        };
        self.close_modal();
        if answer.dont_ask {
            self.apply_setting("sftp.confirm_transfer", "false");
        }
        self.apply_setting(
            "sftp.transfer_background",
            if answer.background { "true" } else { "false" },
        );
        let PendingConfirm {
            confirm,
            plan,
            pane,
        } = pending;
        // The destinations follow the folder the person left in the field.
        let plan: Vec<PlannedTransfer> = plan
            .into_iter()
            .filter_map(|mut item| {
                match emuterra_core::copy::destination_path(&answer.folder, &item.name()) {
                    Ok(destination) => {
                        item.destination = destination;
                        Some(item)
                    }
                    Err(reason) => {
                        self.note = reason.to_string();
                        None
                    }
                }
            })
            .collect();
        if plan.is_empty() {
            return;
        }
        if confirm.moves {
            self.move_batch = Some(MoveBatch {
                names: plan.iter().map(|item| item.name().to_string()).collect(),
                originals: plan
                    .iter()
                    .map(|item| (item.source.clone(), item.is_folder))
                    .collect(),
                local: confirm.direction == Direction::Upload,
            });
        }
        self.run_confirmed_plan(plan, confirm.direction, !answer.background, pane);
    }

    /// Queues the plan. When it was not asked to run in the background the
    /// Files page comes forward so the person watches it.
    pub(crate) fn run_confirmed_plan(
        &mut self,
        plan: Vec<PlannedTransfer>,
        direction: Direction,
        watch: bool,
        pane: Option<usize>,
    ) {
        let count = plan.len();
        self.sftp_planned = plan.clone();
        let started = self.enqueue_plan_on(pane, plan, direction);
        self.note = if started {
            tr!(counted_key(QUEUED_TRANSFERS_ONLY_KEYS, count), "count" => &count.to_string())
        } else {
            let reason =
                tr!(counted_key(TRANSFERS_WAITING_KEYS, count), "count" => &count.to_string());
            self.say_transfer_not_started(reason.clone(), None);
            reason
        };
        if watch {
            self.open_files_tab();
        }
    }

    /// The folder picker of the form's *Browse…* answered.
    pub(crate) fn confirm_folder_answered(
        &mut self,
        answer: Result<crate::file_dialog::Pick, crate::file_dialog::PickerError>,
    ) {
        if let Ok(crate::file_dialog::Pick::Chosen(paths)) = answer {
            if let (Some(chosen), Some(modal)) = (paths.into_iter().next(), self.modal.as_mut()) {
                for row in &mut modal.rows {
                    if let crate::modal::ModalRow::Input { key, field, .. } = row {
                        if key == crate::transfer_confirm::FOLDER {
                            *field = crate::field::Field::with_text(&chosen.display().to_string());
                        }
                    }
                }
                self.request_redraw();
            }
        }
    }

    /// Whether the confirmation form is the open panel.
    pub(crate) fn transfer_confirm_is_open(&self) -> bool {
        self.transfer_confirm.is_some() && self.modal_is_open()
    }

    /// What `transfer.when_done` says, once, when the queue that had work
    /// has none left that is moving, waiting or paused and none failed.
    pub(crate) fn tick_when_done(&mut self) -> bool {
        use crate::transfer_queue::QueueState as S;
        let Some(tab) = self.files.as_ref() else {
            return false;
        };
        let rows = tab.queue.rows();
        let live = rows
            .iter()
            .any(|row| matches!(row.state, S::Queued | S::Running | S::Verifying | S::Paused));
        let failed = rows.iter().any(|row| row.state == S::Failed);
        if live {
            self.when_done_armed = true;
            return false;
        }
        if !self.when_done_armed {
            return false;
        }
        self.when_done_armed = false;
        if failed {
            // A queue with a failure is not "done": nothing is closed behind it.
            return false;
        }
        match self.settings.str_or_default("transfer.when_done") {
            "notify" => {
                self.note = tr!("transfer-queue.when-done-notice");
                true
            }
            "close_session" => {
                if let Some(index) = self.active_pane_index() {
                    self.note = tr!("transfer-queue.when-done-closed");
                    self.close_pane(index);
                }
                true
            }
            _ => false,
        }
    }

    /// Puts a **local** move's bookkeeping in place: the queue rows named
    /// `names` carry the copies, and `originals` (paths on this machine) are
    /// deleted once all of them are done. The window sets this itself when a
    /// confirmed move starts; this is the way a test starts the same.
    #[doc(hidden)]
    pub fn begin_local_move_for_test(&mut self, names: Vec<String>, originals: Vec<String>) {
        self.move_batch = Some(MoveBatch {
            names,
            originals: originals.into_iter().map(|path| (path, false)).collect(),
            local: true,
        });
    }

    /// Deletes the originals of a **move** once every copy is done — and keeps
    /// them, with a note, when any copy did not finish.
    pub(crate) fn tick_move_batch(&mut self) -> bool {
        let Some(batch) = self.move_batch.as_ref() else {
            return false;
        };
        use crate::transfer_queue::QueueState as S;
        let Some(tab) = self.files.as_ref() else {
            return false;
        };
        let rows = tab.queue.rows();
        let mut all_done = true;
        let mut broken = false;
        for name in &batch.names {
            let mine: Vec<_> = rows.iter().filter(|row| &row.name == name).collect();
            if mine.is_empty() {
                // The row has not appeared yet (a question may hold it).
                all_done = false;
                continue;
            }
            for row in mine {
                match row.state {
                    S::Done => {}
                    S::Failed | S::Cancelled => broken = true,
                    _ => all_done = false,
                }
            }
        }
        if broken {
            self.move_batch = None;
            self.note = tr!("transfer-confirm.move-kept");
            return true;
        }
        if !all_done {
            return false;
        }
        let Some(batch) = self.move_batch.take() else {
            return false;
        };
        for (path, directory) in &batch.originals {
            if batch.local {
                let path = std::path::PathBuf::from(path);
                let _ = if *directory {
                    std::fs::remove_dir_all(&path)
                } else {
                    std::fs::remove_file(&path)
                };
            } else {
                self.ask_worker(|worker| worker.remove(path, *directory));
            }
        }
        if batch.local {
            if let Some(path) = self.files.as_ref().map(|tab| tab.local_path.clone()) {
                self.files_read_local(path);
            }
        }
        self.note = tr!("transfer-confirm.move-done");
        true
    }
}
