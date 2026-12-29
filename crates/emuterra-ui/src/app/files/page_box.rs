//! The Files page's path box and column header: the same path box, drop-down
//! and column menu as the sidebar, read from the same model code.

use super::*;
use crate::path_box::{FloatList, FloatOwner, PathPlacement};
use crate::sidebar_columns::{self, Column};
use crate::transfer_queue::{PaneSide, PAGE_COLUMNS};

/// The state file's name for a pane of the page.
fn kind_of(side: PaneSide) -> &'static str {
    match side {
        PaneSide::Local => "local",
        PaneSide::Remote => "remote",
    }
}

/// The columns a list holds that the page can show, Name first.
fn page_only(columns: Vec<Column>) -> Vec<Column> {
    columns
        .into_iter()
        .filter(|column| PAGE_COLUMNS.contains(column))
        .collect()
}

impl TerminalApp {
    /// `sftp.columns_page`: the columns a pane shows until its header's menu
    /// says otherwise.
    pub(crate) fn files_default_columns(&self) -> Vec<Column> {
        page_only(sidebar_columns::parse_list(
            self.settings.str_or_default("sftp.columns_page"),
        ))
    }

    /// The columns of one pane: the person's choice in the state file, else
    /// the setting.
    pub fn files_columns_of(&self, side: PaneSide) -> Vec<Column> {
        match self
            .sftp_state
            .pane(kind_of(side))
            .and_then(|state| state.columns.clone())
        {
            Some(list) => page_only(sidebar_columns::parse_list(&list.join(","))),
            None => self.files_default_columns(),
        }
    }

    /// Puts the chosen columns into the tab. A changed set forgets the widths
    /// (they belong to the columns that were there).
    pub(crate) fn files_sync_columns(&mut self) {
        let local = self.files_columns_of(PaneSide::Local);
        let remote = self.files_columns_of(PaneSide::Remote);
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        if tab.local_cols != local {
            tab.local_cols = local;
            tab.local_widths.clear();
        }
        if tab.remote_cols != remote {
            tab.remote_cols = remote;
            tab.remote_widths.clear();
        }
    }

    // ── The path box's drop-down ───────────────────────────────────────────

    /// Opens (or closes, when it is open for this pane) the drop-down of a
    /// pane's path box: the parents of the folder and the folders visited.
    pub(crate) fn files_toggle_path_menu(&mut self, side: PaneSide) {
        let own = self
            .sftp_float
            .as_ref()
            .is_some_and(|float| float.owner == FloatOwner::Path(PathPlacement::Page(side)));
        if own {
            self.sftp_close_float();
        } else {
            self.files_open_path_menu(side);
        }
    }

    /// Opens the drop-down of a pane's path box.
    pub(crate) fn files_open_path_menu(&mut self, side: PaneSide) {
        let path = self.files_path_value(side);
        let alias = match side {
            PaneSide::Local => Some("local".to_string()),
            PaneSide::Remote => self.files.as_ref().and_then(|tab| tab.remote_alias.clone()),
        };
        let limit = self.sftp_state_history_limit();
        let history = alias
            .map(|alias| self.sftp_state.history(&alias).to_vec())
            .unwrap_or_default();
        let options = crate::path_box::menu_options(&path, None, &history, limit);
        if let Some(tab) = self.files.as_mut() {
            tab.focus = side;
        }
        self.files_path_edit = None;
        self.sftp_float = Some(FloatList::open(
            FloatOwner::Path(PathPlacement::Page(side)),
            options,
        ));
        self.request_redraw();
    }

    /// A folder chosen from the drop-down: it opens like a typed path, and a
    /// refusal shows its reason.
    pub(crate) fn files_open_typed(&mut self, side: PaneSide, path: &str) {
        if let Some(tab) = self.files.as_mut() {
            tab.focus = side;
        }
        self.files_go_to(side, path);
    }

    /// The reason the page's remote pane refused a typed path, if it did.
    pub(crate) fn files_path_error(&self) -> Option<String> {
        let tab = self.files.as_ref()?;
        if !tab.remote_available {
            return None;
        }
        self.sftp
            .as_ref()
            .and_then(|pane| pane.path_error())
            .map(str::to_string)
    }

    /// After a listing arrived: a path typed in the page's remote box that the
    /// server refused comes back with its text kept and the wrong part
    /// selected; the reason is in the pane's status line.
    pub(crate) fn files_path_settle(&mut self) {
        let Some(pane) = self.sftp.as_ref() else {
            return;
        };
        if pane.is_listing() || self.files_path_pending_typed.is_none() {
            return;
        }
        let Some(typed) = self.files_path_pending_typed.take() else {
            return;
        };
        if pane.path_error().is_some() {
            self.files_path_edit = Some(PaneSide::Remote);
            self.files_path_field.set_text(&typed);
            let (start, end) = crate::path_box::wrong_part(&typed);
            self.files_path_field.select_range(start, end);
        }
    }

    // ── Tab completion ─────────────────────────────────────────────────────

    /// `Tab` in a path box: completes the last folder name. When the typed
    /// parent is the folder the pane shows, the pane's own rows answer; any
    /// other parent is listed **by the worker** (the event loop never waits on
    /// a server) and the answer completes the text when it arrives.
    pub(crate) fn path_complete(&mut self, placement: PathPlacement) {
        let typed = match placement {
            PathPlacement::Sidebar => self.sftp_path_field.value().to_string(),
            PathPlacement::Page(_) => self.files_path_field.value().to_string(),
        };
        let (parent, _) = crate::path_box::completion_parent(&typed);
        let listed: Option<Vec<String>> = match placement {
            PathPlacement::Sidebar | PathPlacement::Page(PaneSide::Remote) => {
                self.sftp.as_ref().and_then(|pane| {
                    (parent == pane.path()).then(|| {
                        pane.model_ref()
                            .rows()
                            .iter()
                            .filter(|row| row.entry.kind.is_dir())
                            .map(|row| row.entry.name.clone())
                            .collect()
                    })
                })
            }
            PathPlacement::Page(PaneSide::Local) => self.files.as_ref().and_then(|tab| {
                (std::path::Path::new(&parent) == tab.local_path).then(|| {
                    tab.local
                        .rows()
                        .iter()
                        .filter(|row| row.entry.kind.is_dir())
                        .map(|row| row.entry.name.clone())
                        .collect()
                })
            }),
        };
        if let Some(folders) = listed {
            self.apply_completion(placement, &folders);
            return;
        }
        // Another folder: the worker lists it (a remote one; the local pane
        // completes from its own listing only).
        let remote = !matches!(placement, PathPlacement::Page(PaneSide::Local));
        let asked = remote
            && !parent.is_empty()
            && self
                .sftp
                .as_mut()
                .and_then(|pane| pane.worker_mut())
                .is_some_and(|worker| worker.complete(&parent));
        if asked {
            self.path_completion = Some((placement, parent));
        } else {
            self.note = tr!("path-box.no-completion");
        }
        self.request_redraw();
    }

    /// The worker listed the folder `Tab` asked about.
    pub(crate) fn path_completion_arrived(&mut self, parent: &str, folders: Option<Vec<String>>) {
        let Some((placement, wanted)) = self.path_completion.take() else {
            return;
        };
        if wanted != parent {
            // An older question: the newest one is still waiting.
            self.path_completion = Some((placement, wanted));
            return;
        }
        let still_typing = match placement {
            PathPlacement::Sidebar => self.sftp_path_focus,
            PathPlacement::Page(side) => self.files_path_edit == Some(side),
        };
        match folders {
            Some(folders) if still_typing => self.apply_completion(placement, &folders),
            Some(_) => {}
            None => {
                self.note = tr!("path-box.no-completion");
                self.request_redraw();
            }
        }
    }

    /// Writes the completion of the typed text into the box it was typed in.
    fn apply_completion(&mut self, placement: PathPlacement, folders: &[String]) {
        let field = match placement {
            PathPlacement::Sidebar => &mut self.sftp_path_field,
            PathPlacement::Page(_) => &mut self.files_path_field,
        };
        let typed = field.value().to_string();
        match crate::path_box::complete(&typed, folders, false) {
            crate::path_box::Completion::Unique(full) => field.set_text(&full),
            crate::path_box::Completion::Partial(full, count) => {
                field.set_text(&full);
                self.note = tr!("path-box.completions", "count" => &count.to_string());
            }
            crate::path_box::Completion::None => {
                self.note = tr!("path-box.no-completion");
            }
        }
        self.request_redraw();
    }

    // ── The column menu and the separators ────────────────────────────────

    /// Opens a pane's column menu: a tick per column, then *Reset columns*.
    pub(crate) fn files_open_columns_menu(&mut self, side: PaneSide) {
        let shown = self.files_columns_of(side);
        let mut options: Vec<crate::chrome::DropdownOption> = PAGE_COLUMNS
            .iter()
            .map(|column| crate::chrome::DropdownOption {
                value: format!("col:{}", column.key()),
                label: format!(
                    "{}{}",
                    if shown.contains(column) {
                        "\u{2713} "
                    } else {
                        "    "
                    },
                    column.label()
                ),
            })
            .collect();
        options.push(crate::chrome::DropdownOption {
            value: "reset".to_string(),
            label: tr!("sidebar-columns.reset"),
        });
        let mut list = FloatList::open(FloatOwner::PageColumns(side), options);
        // The name column is always there.
        list.disabled.push(0);
        if let Some(tab) = self.files.as_mut() {
            tab.focus = side;
        }
        self.sftp_float = Some(list);
        self.request_redraw();
    }

    /// An entry of a column menu was chosen.
    pub(crate) fn files_column_menu_pick(&mut self, side: PaneSide, value: &str) {
        if value == "reset" {
            let state = self.sftp_state.pane_mut(kind_of(side));
            state.columns = None;
            state.widths.clear();
        } else if let Some(column) = value.strip_prefix("col:").and_then(Column::parse) {
            let next = page_only(sidebar_columns::toggled(
                &self.files_columns_of(side),
                column,
            ));
            let state = self.sftp_state.pane_mut(kind_of(side));
            state.columns = Some(sidebar_columns::write_list(&next));
            state.widths.clear();
        }
        self.files_sync_columns();
        self.remember_sftp_state();
        self.request_redraw();
    }

    /// A press on the separator after column `index`: the drag starts from the
    /// width that column has now. The Name column takes what is left, so its
    /// separator drags the next column's left edge.
    pub(crate) fn files_start_column_drag(&mut self, side: PaneSide, index: usize) {
        let Some(layout) = self.files_page_layout() else {
            return;
        };
        let columns = match side {
            PaneSide::Local => &layout.local_columns,
            PaneSide::Remote => &layout.remote_columns,
        };
        let target = if index == 0 { 1 } else { index };
        let Some(band) = columns.columns.get(target) else {
            return;
        };
        self.files_column_drag = Some((
            side,
            target,
            self.cursor.map_or(0.0, |c| c.0),
            band.w,
            index == 0,
        ));
    }

    /// The pointer moved with a separator held.
    pub(crate) fn files_column_drag_to(&mut self, x: f32) -> bool {
        let Some((side, target, from, start, after_name)) = self.files_column_drag else {
            return false;
        };
        let travel = x - from;
        let signed = if after_name { -travel } else { travel };
        let floor = 24.0 * self.chrome.scale;
        let width = (start + signed).clamp(floor, 600.0 * self.chrome.scale);
        let Some(tab) = self.files.as_mut() else {
            return true;
        };
        let (widths, count) = match side {
            PaneSide::Local => (&mut tab.local_widths, tab.local_cols.len()),
            PaneSide::Remote => (&mut tab.remote_widths, tab.remote_cols.len()),
        };
        if widths.len() < count {
            widths.resize(count, 0);
        }
        if let Some(slot) = widths.get_mut(target) {
            *slot = width.round() as u32;
        }
        self.request_redraw();
        true
    }

    /// The button went up: the dragged width is written to the state file.
    pub(crate) fn files_column_drag_end(&mut self) -> bool {
        let queue = self.files_queue_column_drag.take().is_some();
        if self.files_column_drag.take().is_some() || queue {
            self.remember_sftp_state();
            return true;
        }
        false
    }

    /// A press on the separator after the queue table's data column `index`:
    /// a double click fits the column to its content, a single press takes
    /// hold of it.
    pub(crate) fn files_queue_edge_press(&mut self, index: usize, double: bool) {
        let Some(layout) = self.files_page_layout() else {
            return;
        };
        if double {
            let Some(page) = self.files_page_chrome() else {
                return;
            };
            let m = chrome::Measurer::new(&self.faces.ui, self.chrome.font_px);
            let Some(fit) = chrome::files_queue_fit(&self.chrome, &m, &page)
                .get(index)
                .copied()
            else {
                return;
            };
            self.files_queue_column_set(&layout, index, fit.ceil());
            self.remember_sftp_state();
            return;
        }
        let Some((_, width)) = layout.queue_cols.get(index).copied() else {
            return;
        };
        self.files_queue_column_drag = Some((index, self.cursor.map_or(0.0, |c| c.0), width));
    }

    /// Sets data column `index` of the queue table to `width` (clamped to the
    /// column's minimum and to what the other columns leave of the table).
    fn files_queue_column_set(
        &mut self,
        layout: &crate::chrome::FilesPageLayout,
        index: usize,
        width: f32,
    ) {
        let table = layout.queue_cols[7].0 - layout.queue_cols[0].0;
        let others: f32 = (0..7)
            .filter(|i| *i != index)
            .map(|i| layout.queue_mins[i])
            .sum();
        let floor = layout.queue_mins[index];
        let width = width.min((table - others).max(floor)).max(floor);
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        if tab.queue_widths.len() < 7 {
            tab.queue_widths.resize(7, 0);
        }
        tab.queue_widths[index] = width.round() as u32;
        self.request_redraw();
    }

    /// The pointer moved with a queue-table separator held.
    pub(crate) fn files_queue_column_drag_to(&mut self, x: f32) -> bool {
        let Some((index, from, start)) = self.files_queue_column_drag else {
            return false;
        };
        let Some(layout) = self.files_page_layout() else {
            return true;
        };
        self.files_queue_column_set(&layout, index, start + (x - from));
        true
    }
}
