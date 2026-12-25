//! The window's side of the sidebar's **transfer panel**: what it shows, its
//! height handle and its keys.
//!
//! The panel draws the rows of the **same** queue the Files page draws, and its
//! buttons are the table's own actions, so there is no second state here: a
//! pause in the sidebar is a pause on the page and the other way round. The
//! only state of its own is how tall the person made it, whether it has the
//! keyboard, and for how long a finished row is left on show.

use super::*;
use crate::chrome::{
    QueueBulk, SidebarQueueRow, SidebarQueueView, PANEL_DEFAULT_ROWS, PANEL_MAX_ROWS,
};
use crate::transfer_queue::QueueState;

/// How long a transfer that has finished stays in the panel.
pub const DONE_LINGER: std::time::Duration = std::time::Duration::from_secs(4);

impl TerminalApp {
    /// How many rows the person wants the panel to show.
    pub(crate) fn sidebar_queue_pref(&self) -> u32 {
        self.sftp_state
            .sidebar_queue_rows
            .unwrap_or(PANEL_DEFAULT_ROWS)
            .clamp(1, PANEL_MAX_ROWS as u32)
    }

    /// The panel's view: the live rows of the queue, most recent first, and
    /// the totals. Empty (no panel) while nothing is moving, waiting, paused
    /// or failed, and a few seconds after the last finish.
    pub fn sftp_queue_view(&self) -> SidebarQueueView {
        let Some(tab) = self.files.as_ref() else {
            return SidebarQueueView::default();
        };
        let now = std::time::Instant::now();
        let mut seen = self.sidebar_done_seen.borrow_mut();
        seen.retain(|id, _| {
            tab.queue
                .rows()
                .iter()
                .any(|row| row.id == *id && row.state == QueueState::Done)
        });
        let mut rows = Vec::new();
        for (index, row) in tab.queue.rows().iter().enumerate() {
            let shown = match row.state {
                QueueState::Queued
                | QueueState::Running
                | QueueState::Verifying
                | QueueState::Paused
                | QueueState::Failed => true,
                QueueState::Done => {
                    let first = *seen.entry(row.id).or_insert(now);
                    now.saturating_duration_since(first) < DONE_LINGER
                }
                QueueState::Cancelled => false,
            };
            if !shown {
                continue;
            }
            let details = row.details.as_ref();
            let speed = details
                .map(|d| d.speed_bps)
                .filter(|bps| *bps > 0)
                .map(crate::transfer_queue::rate_text);
            let eta = details
                .and_then(|d| d.eta_seconds)
                .map(crate::transfer_queue::eta_label);
            rows.push(SidebarQueueRow {
                index,
                id: row.id,
                name: row.name.clone(),
                state: row.state,
                done: row.done,
                total: row.total,
                speed: speed.filter(|_| row.state.is_active() || row.state == QueueState::Running),
                eta,
                error: (row.state == QueueState::Failed)
                    .then(|| row.note.clone().unwrap_or_else(|| row.text())),
                chosen: tab.chosen == Some(row.id),
            });
        }
        rows.reverse();
        if rows.is_empty() {
            return SidebarQueueView::default();
        }
        let counts = tab.queue.counts(self.files_elapsed());
        let mut totals = Vec::new();
        if counts.active > 0 {
            totals.push(tr!("transfer-queue.count-active", "count" => &counts.active.to_string()));
            if counts.throughput_bps > 0 {
                totals.push(crate::transfer_queue::rate_text(counts.throughput_bps));
            }
        }
        for (count, key) in [
            (counts.waiting, "transfer-queue.count-waiting"),
            (counts.paused, "transfer-queue.count-paused"),
            (counts.failed, "transfer-queue.count-failed"),
            (counts.done, "transfer-queue.count-done"),
        ] {
            if count > 0 {
                totals.push(tr!(key, "count" => &count.to_string()));
            }
        }
        let bulk = if tab.queue.rows().iter().any(|row| row.state.is_active()) {
            Some(QueueBulk::PauseAll)
        } else if tab
            .queue
            .rows()
            .iter()
            .any(|row| row.state == QueueState::Paused)
        {
            Some(QueueBulk::ResumeAll)
        } else {
            None
        };
        SidebarQueueView {
            totals,
            rows,
            pref_rows: self.sidebar_queue_pref(),
            bulk,
            focused: self.sidebar_queue_focus && self.sftp_pane_has_keyboard(),
        }
    }

    /// A press on the panel's top edge: the height follows the pointer.
    pub(crate) fn sidebar_queue_start_drag(&mut self) {
        let (_, y) = self.cursor.unwrap_or((0.0, 0.0));
        let row_h = crate::chrome::panel_row_height(&self.chrome).max(1.0);
        self.files_layout_drag = Some(LayoutDrag::SidebarGrip {
            from_y: y,
            start: self.sidebar_queue_pref(),
            row_h,
        });
    }

    /// The panel's own keys while it has the keyboard: Up and Down choose a
    /// transfer, Space and Enter pause or resume it (retry a failed one),
    /// Delete cancels it (dismisses a finished one), Tab and Esc go back to the
    /// list. Every key is consumed.
    pub(crate) fn sidebar_queue_press(&mut self, key: Key) -> bool {
        let view = self.sftp_queue_view();
        if view.rows.is_empty() {
            self.sidebar_queue_focus = false;
            return false;
        }
        let plain = !key.ctrl && !key.alt;
        let position = view.rows.iter().position(|row| row.chosen);
        match key.code {
            KeyCode::Up | KeyCode::Down if plain => {
                let last = view.rows.len() - 1;
                let next = match (position, key.code) {
                    (None, _) => 0,
                    (Some(i), KeyCode::Up) => i.saturating_sub(1),
                    (Some(i), _) => (i + 1).min(last),
                };
                if let Some(tab) = self.files.as_mut() {
                    tab.chosen = Some(view.rows[next].id);
                }
            }
            KeyCode::Tab | KeyCode::Escape if plain => {
                self.sidebar_queue_focus = false;
            }
            KeyCode::Enter | KeyCode::Char(' ') if plain => {
                if let Some(row) = position.map(|i| &view.rows[i]) {
                    let action = match row.state {
                        QueueState::Paused => Some(crate::chrome::RowAction::Resume),
                        QueueState::Failed => Some(crate::chrome::RowAction::Retry),
                        state if state.is_active() => Some(crate::chrome::RowAction::Pause),
                        _ => None,
                    };
                    if let Some(action) = action {
                        self.files_row_action(row.id, action);
                    }
                }
            }
            KeyCode::Delete if plain => {
                if let Some(row) = position.map(|i| &view.rows[i]) {
                    let action = if row.state.is_finished() {
                        crate::chrome::RowAction::Remove
                    } else {
                        crate::chrome::RowAction::Cancel
                    };
                    self.files_row_action(row.id, action);
                }
            }
            _ => {}
        }
        self.request_redraw();
        true
    }

    /// `Tab` in the list: the keyboard goes to the panel when it is there.
    pub(crate) fn sidebar_queue_enter(&mut self) -> bool {
        let view = self.sftp_queue_view();
        if view.rows.is_empty() {
            return false;
        }
        self.sidebar_queue_focus = true;
        if !view.rows.iter().any(|row| row.chosen) {
            if let Some(tab) = self.files.as_mut() {
                tab.chosen = Some(view.rows[0].id);
            }
        }
        self.request_redraw();
        true
    }

    /// The tooltip of a transfer row of the panel: a failed transfer's reason,
    /// otherwise the full name.
    pub fn sidebar_queue_tooltip(&self, index: usize) -> Option<String> {
        let view = self.sftp_queue_view();
        let row = view.rows.iter().find(|row| row.index == index)?;
        Some(match &row.error {
            Some(reason) => format!("{} — {reason}", row.name),
            None => row.name.clone(),
        })
    }
}
