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
    /// The session the transfer is for, and its connection.
    pub(crate) connection: Option<super::edit::Connection>,
}

/// A **move** whose originals are removed once every copy has arrived. It
/// follows its own planned rows, never a row of the same name.
pub(crate) struct MoveBatch {
    /// The transfers of the move.
    pub(crate) items: Vec<MoveItem>,
    /// Whether the originals are on this machine.
    pub(crate) local: bool,
    /// The connection the move was asked over.
    pub(crate) connection: Option<super::edit::Connection>,
}

/// One original of a move.
pub(crate) struct MoveItem {
    /// The planned row it was queued as.
    pub(crate) planned: u64,
    /// The original.
    pub(crate) source: String,
    /// What arrived, once all its files have ended well.
    pub(crate) copied: Option<Vec<emuterra_core::transfer::CopiedFile>>,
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
            connection: match pane {
                Some(index) => self.connection_of(index),
                None => self.browser_connection(),
            },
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
            connection,
        } = pending;
        // The session the question was asked for, or nothing is sent.
        let pane = match &connection {
            Some(connection) => match self.connection_index(connection) {
                Some(index) => Some(index),
                None => {
                    self.note = tr!("transfer-confirm.session-gone");
                    return;
                }
            },
            None => None,
        };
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
            self.pending_move = Some((confirm.direction == Direction::Upload, connection));
        }
        self.run_confirmed_plan(plan, confirm.direction, !answer.background, pane);
        self.pending_move = None;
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
            let busy: Vec<crate::pane_tree::PaneId> = self
                .queue_workers
                .iter()
                .filter(|entry| {
                    let span = entry.id_base..entry.id_base + crate::queue_worker::WORKER_ID_SPAN;
                    rows.iter().any(|row| {
                        !row.state.is_finished()
                            && (span.contains(&row.id) || entry.planned.contains(&row.id))
                    })
                })
                .map(|entry| entry.owner)
                .collect();
            self.when_done_panes.extend(busy);
            return false;
        }
        if !self.when_done_armed {
            return false;
        }
        self.when_done_armed = false;
        let owners = std::mem::take(&mut self.when_done_panes);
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
                // The sessions that did the work, whichever is showing.
                for owner in owners {
                    if let Some(index) = self.pane_index_of(owner) {
                        self.note = tr!("transfer-queue.when-done-closed");
                        self.close_pane(index);
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// Puts a **local** move's bookkeeping in place, for a test: each item is
    /// a planned row and the original it copies.
    #[doc(hidden)]
    pub fn begin_local_move_for_test(&mut self, items: Vec<(u64, String)>) {
        self.move_batches.push(MoveBatch {
            items: items
                .into_iter()
                .map(|(planned, source)| MoveItem {
                    planned,
                    source,
                    copied: None,
                })
                .collect(),
            local: true,
            connection: None,
        });
    }

    /// Whether the planned row `id` belongs to a move.
    pub(crate) fn row_is_moving(&self, id: u64) -> bool {
        self.move_batches
            .iter()
            .any(|batch| batch.items.iter().any(|item| item.planned == id))
    }

    /// Keeps the originals of the move that `planned` belongs to, and says so.
    pub(crate) fn keep_originals(&mut self, planned: u64, why: Option<&str>) {
        let before = self.move_batches.len();
        self.move_batches
            .retain(|batch| batch.items.iter().all(|item| item.planned != planned));
        if self.move_batches.len() == before {
            return;
        }
        self.note = match why {
            Some(why) => tr!("transfer-confirm.originals-kept", "why" => why),
            None => tr!("transfer-confirm.move-kept"),
        };
    }

    /// How one planned transfer of a move ended.
    #[doc(hidden)]
    pub fn move_outcome(
        &mut self,
        planned: u64,
        result: Result<Vec<emuterra_core::transfer::CopiedFile>, String>,
    ) {
        match result {
            Err(why) => self.keep_originals(planned, Some(&why)),
            Ok(files) => {
                if let Some(item) = self
                    .move_batches
                    .iter_mut()
                    .flat_map(|batch| batch.items.iter_mut())
                    .find(|item| item.planned == planned)
                {
                    item.copied = Some(files);
                }
            }
        }
    }

    /// Removes the originals of every move that has arrived in full, and keeps
    /// those of a move one of whose rows failed, was cancelled, or whose
    /// session is gone.
    pub(crate) fn tick_move_batch(&mut self) -> bool {
        use crate::transfer_queue::QueueState as S;
        let over: Vec<u64> = self
            .move_batches
            .iter()
            .filter_map(|batch| {
                let waiting = batch.items.iter().filter(|item| item.copied.is_none());
                let gone = batch
                    .connection
                    .as_ref()
                    .is_some_and(|connection| self.connection_index(connection).is_none());
                waiting
                    .filter(|item| {
                        gone || self.files.as_ref().is_some_and(|tab| {
                            tab.queue.rows().iter().any(|row| {
                                row.id == item.planned
                                    && matches!(row.state, S::Failed | S::Cancelled)
                            })
                        })
                    })
                    .map(|item| item.planned)
                    .next()
            })
            .collect();
        let mut changed = !over.is_empty();
        for planned in over {
            self.keep_originals(planned, None);
        }
        while let Some(at) = self
            .move_batches
            .iter()
            .position(|batch| batch.items.iter().all(|item| item.copied.is_some()))
        {
            let batch = self.move_batches.remove(at);
            self.remove_originals(batch);
            changed = true;
        }
        changed
    }

    fn remove_originals(&mut self, batch: MoveBatch) {
        let copied: emuterra_core::sftp::Copied = batch
            .items
            .iter()
            .flat_map(|item| item.copied.iter().flatten())
            .map(|file| {
                let source = if batch.local {
                    file.local.to_string_lossy().into_owned()
                } else {
                    file.remote.clone()
                };
                (source, (file.size, file.mtime))
            })
            .collect();
        let originals = batch.items.into_iter().map(|item| item.source);
        if batch.local {
            // On the local files worker; its answer says what stayed.
            let originals = originals.map(std::path::PathBuf::from).collect();
            if !self.local_files.remove_moved(originals, copied) {
                self.note = tr!("status.local-files-gone");
            }
        } else {
            // Over the move's own host; a refusal is said by the worker's note.
            let originals = originals.collect();
            self.ask_worker(batch.connection.as_ref(), |worker| {
                worker.remove_moved(originals, copied)
            });
        }
    }

    /// Says how the removal of a move's originals went.
    pub(crate) fn say_originals(&mut self, left: &[emuterra_core::sftp::MoveLeft]) {
        use emuterra_core::sftp::MoveLeft;
        if left.is_empty() {
            self.note = tr!("transfer-confirm.move-done");
            return;
        }
        let why = left
            .iter()
            .map(|entry| match entry {
                MoveLeft::NotCopied(path) => {
                    tr!("transfer-confirm.entry-not-copied", "path" => path)
                }
                MoveLeft::Changed(path) => tr!("transfer-confirm.entry-changed", "path" => path),
                MoveLeft::Failed(path, why) => format!("{path}: {why}"),
            })
            .collect::<Vec<_>>()
            .join("; ");
        self.note = tr!("transfer-confirm.originals-kept", "why" => &why);
    }
}
