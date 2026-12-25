//! The window's side of the Files page's **queue table** and **Commander
//! layout**: the splitter and the height handle, the speed and when-done
//! menus, *Pause all* and *Resume all*, a batch's disclosure, and the
//! sidebar's transfer line.

use super::*;
use crate::path_box::{FloatList, FloatOwner};

/// What a held layout handle moves.
#[derive(Debug, Clone, Copy)]
pub(crate) enum LayoutDrag {
    /// The splitter: the pointer's x when it was pressed, and the share then.
    Splitter { from_x: f32, start: u32, width: f32 },
    /// The queue's top edge: the pointer's y when it was pressed, and the
    /// rows then.
    Grip { from_y: f32, start: u32, row_h: f32 },
    /// The sidebar transfer panel's top edge: the pointer's y when it was
    /// pressed, the rows then and a row's height.
    SidebarGrip { from_y: f32, start: u32, row_h: f32 },
}

/// The presets of the *Speed limit* menu, in KiB/s (`0` is no limit).
pub const SPEED_PRESETS: [u64; 5] = [0, 1024, 5 * 1024, 10 * 1024, 50 * 1024];

/// The words of one speed, in the menu and on the button.
pub fn speed_words(kib: u64) -> String {
    if kib == 0 {
        tr!("transfer-queue.speed-unlimited")
    } else if kib.is_multiple_of(1024) {
        tr!("transfer-queue.speed-mib", "mib" => &(kib / 1024).to_string())
    } else {
        format!("{kib} KiB/s")
    }
}

/// The one line the sidebar shows while anything is queued:
/// `2 transfers · 38 % · 1.2 MiB/s`, and the share (`0.0..=1.0`) of its bar.
/// `None` when nothing is queued or moving.
pub fn sidebar_transfer_line(rows: &[crate::transfer_queue::QueueRow]) -> Option<(String, f32)> {
    use crate::transfer_queue::QueueState as S;
    let live: Vec<_> = rows
        .iter()
        .filter(|row| matches!(row.state, S::Queued | S::Running | S::Verifying | S::Paused))
        .collect();
    if live.is_empty() {
        return None;
    }
    let done: u64 = live.iter().map(|row| row.done).sum();
    let total: u64 = live.iter().map(|row| row.total).sum();
    let share = if total == 0 {
        0.0
    } else {
        (done as f64 / total as f64).clamp(0.0, 1.0) as f32
    };
    let speed: u64 = live
        .iter()
        .filter_map(|row| row.details.as_ref())
        .map(|details| details.speed_bps)
        .sum();
    let text = tr!(
        "transfer-queue.line",
        "count" => &live.len().to_string(),
        "percent" => &((share * 100.0).round() as u32).to_string(),
        "speed" => &crate::transfer_queue::rate_text(speed)
    );
    Some((text, share))
}

impl TerminalApp {
    /// A press on the splitter or the queue's height handle.
    pub(crate) fn files_start_layout_drag(&mut self, splitter: bool) {
        let Some(layout) = self.files_page_layout() else {
            return;
        };
        let Some(tab) = self.files.as_ref() else {
            return;
        };
        let (x, y) = self.cursor.unwrap_or((0.0, 0.0));
        self.files_layout_drag = Some(if splitter {
            LayoutDrag::Splitter {
                from_x: x,
                start: tab.split_permille,
                width: layout.page.w.max(1.0),
            }
        } else {
            LayoutDrag::Grip {
                from_y: y,
                start: tab.queue_lines,
                row_h: layout.queue_header.h.max(1.0),
            }
        });
    }

    /// The pointer moved with a handle held.
    pub(crate) fn files_layout_drag_to(&mut self, x: f32, y: f32) -> bool {
        let Some(drag) = self.files_layout_drag else {
            return false;
        };
        if let LayoutDrag::SidebarGrip {
            from_y,
            start,
            row_h,
        } = drag
        {
            // Dragging **up** makes the panel taller.
            let rows = ((from_y - y) / row_h).round() as i64;
            self.sftp_state.sidebar_queue_rows =
                Some((start as i64 + rows).clamp(1, crate::chrome::PANEL_MAX_ROWS as i64) as u32);
            self.request_redraw();
            return true;
        }
        let Some(tab) = self.files.as_mut() else {
            return true;
        };
        match drag {
            LayoutDrag::Splitter {
                from_x,
                start,
                width,
            } => {
                let moved = ((x - from_x) / width * 1000.0).round() as i64;
                tab.split_permille = (start as i64 + moved).clamp(200, 800) as u32;
            }
            LayoutDrag::SidebarGrip { .. } => {}
            LayoutDrag::Grip {
                from_y,
                start,
                row_h,
            } => {
                // Dragging **up** makes the table taller.
                let rows = ((from_y - y) / row_h).round() as i64;
                tab.queue_lines = (start as i64 + rows).clamp(2, 30) as u32;
            }
        }
        self.request_redraw();
        true
    }

    /// The button went up: the arrangement is written.
    pub(crate) fn files_layout_drag_end(&mut self) -> bool {
        if self.files_layout_drag.take().is_some() {
            self.remember_sftp_state();
            return true;
        }
        false
    }

    /// *Speed limit ▾* and *When done ▾*: the menu opens over the button.
    pub(crate) fn files_open_queue_menu(&mut self, owner: FloatOwner) {
        let options = match owner {
            FloatOwner::QueueSpeed => {
                let current = self.queue_speed_kib();
                let mut options: Vec<crate::chrome::DropdownOption> = SPEED_PRESETS
                    .iter()
                    .map(|kib| crate::chrome::DropdownOption {
                        value: format!("speed:{kib}"),
                        label: format!(
                            "{}{}",
                            if *kib == current { "> " } else { "  " },
                            speed_words(*kib)
                        ),
                    })
                    .collect();
                options.push(crate::chrome::DropdownOption {
                    value: "speed:custom".to_string(),
                    label: format!("  {}", tr!("transfer-queue.speed-custom")),
                });
                options
            }
            _ => {
                let current = self
                    .settings
                    .str_or_default("transfer.when_done")
                    .to_string();
                [
                    ("nothing", "transfer-queue.when-nothing"),
                    ("close_session", "transfer-queue.when-close"),
                    ("notify", "transfer-queue.when-notify"),
                ]
                .iter()
                .map(|(value, key)| crate::chrome::DropdownOption {
                    value: format!("when:{value}"),
                    label: format!(
                        "{}{}",
                        if *value == current {
                            "\u{2713} "
                        } else {
                            "    "
                        },
                        tr!(key)
                    ),
                })
                .collect()
            }
        };
        self.sftp_float = Some(FloatList::open(owner, options));
        self.request_redraw();
    }

    /// The speed limit in force, in KiB/s.
    pub(crate) fn queue_speed_kib(&self) -> u64 {
        match &self.queue_shared {
            Some(shared) => shared.speed.kib(),
            None => {
                u64::try_from(self.settings.int_or_default("transfer.speed_limit_kib")).unwrap_or(0)
            }
        }
    }

    /// An entry of the speed or when-done menu was chosen.
    pub(crate) fn files_queue_menu_pick(&mut self, value: &str) {
        if let Some(kib) = value.strip_prefix("speed:") {
            if kib == "custom" {
                self.open_speed_dialog();
            } else if let Ok(kib) = kib.parse::<u64>() {
                self.set_queue_speed(kib);
            }
        } else if let Some(when) = value.strip_prefix("when:") {
            self.apply_setting("transfer.when_done", when);
        }
    }

    /// Sets the limit: the running queues feel it at once, and the setting
    /// keeps it for the next start.
    pub(crate) fn set_queue_speed(&mut self, kib: u64) {
        if let Some(shared) = &self.queue_shared {
            shared.speed.set_kib(kib);
        }
        self.apply_setting("transfer.speed_limit_kib", &kib.to_string());
    }

    /// The *Custom…* speed form.
    fn open_speed_dialog(&mut self) {
        let modal = crate::modal::Modal::new(
            tr!("transfer-queue.speed-title"),
            vec![
                crate::modal::ModalRow::Input {
                    key: SPEED_FIELD.to_string(),
                    label: tr!("transfer-queue.speed-kib-label"),
                    field: crate::field::Field::with_text(&self.queue_speed_kib().to_string()),
                },
                crate::modal::ModalRow::Buttons {
                    buttons: vec![
                        crate::modal::ModalButton::new(SPEED_OK, tr!("button-ok")).primary(),
                        crate::modal::ModalButton::new(SPEED_CANCEL, tr!("button-cancel")),
                    ],
                    selected: 0,
                },
            ],
        )
        .with_help_kind("transfer-speed");
        self.speed_dialog = true;
        self.open_modal(modal, crate::icons::dialog_icon("dialog.files-conflict"));
    }

    /// Whether the custom speed form is the open panel.
    pub(crate) fn speed_dialog_is_open(&self) -> bool {
        self.speed_dialog && self.modal_is_open()
    }

    /// A button of the custom speed form.
    pub(crate) fn speed_dialog_answered(&mut self, button: &str, values: &[(String, String)]) {
        if button != SPEED_OK {
            self.speed_dialog = false;
            self.close_modal();
            return;
        }
        let text = values
            .iter()
            .find(|(key, _)| key == SPEED_FIELD)
            .map(|(_, value)| value.trim().to_string())
            .unwrap_or_default();
        match text.parse::<u64>() {
            Ok(kib) => {
                self.speed_dialog = false;
                self.close_modal();
                self.set_queue_speed(kib);
            }
            // The form stays: a refused value must not throw it away.
            Err(_) => self.note = tr!("transfer-queue.speed-bad"),
        }
    }

    /// *Pause all* and *Resume all*.
    pub(crate) fn files_pause_all(&mut self, pause: bool) {
        use crate::transfer_queue::QueueState as S;
        let ids: Vec<u64> = self
            .files
            .as_ref()
            .map(|tab| {
                tab.queue
                    .rows()
                    .iter()
                    .filter(|row| {
                        if pause {
                            matches!(row.state, S::Running | S::Queued | S::Verifying)
                        } else {
                            row.state == S::Paused
                        }
                    })
                    .map(|row| row.id)
                    .collect()
            })
            .unwrap_or_default();
        for id in &ids {
            if pause {
                self.queue_worker_ask(Some(*id), crate::queue_worker::QueueRequest::Pause);
            } else {
                self.queue_worker_ask(Some(*id), crate::queue_worker::QueueRequest::Resume);
            }
        }
        self.note = if ids.is_empty() {
            tr!("transfer-queue.nothing-to-do")
        } else {
            String::new()
        };
        self.refresh_files_panel();
    }

    /// The sidebar's transfer line: the Files page opens with the queue's
    /// first moving row chosen.
    pub(crate) fn files_open_at_queue(&mut self) {
        self.show_files_page();
        if let Some(tab) = self.files.as_mut() {
            let first = tab
                .queue
                .rows()
                .iter()
                .find(|row| !row.state.is_finished())
                .map(|row| row.id);
            if first.is_some() {
                tab.chosen = first;
            }
        }
        self.request_redraw();
    }

    /// A batch's disclosure triangle: its files are shown or hidden.
    pub(crate) fn files_toggle_batch(&mut self, group: u64) {
        if let Some(tab) = self.files.as_mut() {
            if !tab.queue_open.remove(&group) {
                tab.queue_open.insert(group);
            }
        }
        self.request_redraw();
    }

    /// `Enter` or a double click on a queue row: a row that needs an answer
    /// opens its question (the dialog of its batch); a batch opens or closes.
    pub(crate) fn files_queue_activate(&mut self, index: usize) {
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        let Some(row) = tab.queue.rows().get(index).cloned() else {
            return;
        };
        tab.chosen = Some(row.id);
        if let Some(question) = tab.questions.iter().find(|q| q.id == row.id) {
            // The dialog of the batch is asked again.
            let batch = question.batch_id;
            self.conflict_dismissed
                .retain(|dismissed| *dismissed != batch);
            return;
        }
        if let Some(group) = row
            .details
            .as_ref()
            .filter(|d| d.file_count > Some(1) && d.group == Some(row.id))
            .and_then(|d| d.group)
        {
            self.files_toggle_batch(group);
        }
    }
}

/// The custom speed form's field.
pub const SPEED_FIELD: &str = "speed-kib";
/// Its *OK*.
pub const SPEED_OK: &str = "speed-ok";
/// Its *Cancel*.
pub const SPEED_CANCEL: &str = "speed-cancel";
