//! The sidebar browser's second pass: the toolbar's state, its new actions,
//! the floating lists and the columns.

use super::*;
use crate::chrome::{SftpTool, SftpToolState, SFTP_TOOLS};
use crate::path_box::{FloatList, FloatOwner, PathPlacement};

impl TerminalApp {
    /// A key of the sidebar, read live from its setting.
    pub(crate) fn sidebar_key(&self, setting: &str) -> Option<Binding> {
        parse_binding(self.settings.str_or_default(setting))
    }

    /// Whether the key pressed is the one `setting` holds.
    pub(crate) fn sidebar_key_is(&self, setting: &str, key: &Key) -> bool {
        self.sidebar_key(setting).is_some_and(|b| b.matches(key))
    }

    /// What each toolbar button can do now, in [`SFTP_TOOLS`] order.
    pub fn sftp_tool_states(&self) -> Vec<SftpToolState> {
        let Some(pane) = self.sftp.as_ref() else {
            return SFTP_TOOLS
                .iter()
                .map(|_| SftpToolState::off(tr!("sftp-tool.reason-no-remote")))
                .collect();
        };
        let selection = !pane.target_rows().is_empty();
        SFTP_TOOLS
            .iter()
            .map(|tool| match tool {
                SftpTool::Up if pane.path() == "/" => {
                    SftpToolState::off(tr!("sftp-tool.reason-root"))
                }
                SftpTool::Download | SftpTool::Delete if !selection => {
                    SftpToolState::off(tr!("sftp-tool.reason-no-selection"))
                }
                SftpTool::Sudo if pane.is_scp() => {
                    SftpToolState::off(tr!("sftp-tool.reason-sudo-scp"))
                }
                SftpTool::Sudo if self.sudo_is_opening() => {
                    SftpToolState::off(tr!("sftp-tool.reason-sudo-busy"))
                }
                SftpTool::Sudo => SftpToolState {
                    pressed: pane.is_sudo(),
                    ..SftpToolState::on()
                },
                SftpTool::PathToTerminal if self.active_pane().is_none() => {
                    SftpToolState::off(tr!("sftp-tool.reason-no-terminal"))
                }
                SftpTool::Hidden => SftpToolState {
                    pressed: pane.shows_hidden(),
                    ..SftpToolState::on()
                },
                SftpTool::FollowCwd => SftpToolState {
                    pressed: pane.follows_terminal(),
                    ..SftpToolState::on()
                },
                _ => SftpToolState::on(),
            })
            .collect()
    }

    /// The tooltip of a toolbar button: its name, its key from the keymap, and
    /// why it cannot act when it cannot.
    pub fn sftp_tool_tooltip(&self, tool: SftpTool) -> String {
        let mut text = tool.name();
        if let Some(setting) = tool.key_setting() {
            let keys = self.settings.str_or_default(setting);
            if !keys.trim().is_empty() {
                if let Some(sequence) = emuterra_session::keybinds::parse_sequence(keys) {
                    let shown = emuterra_session::keybinds::format_sequence(&sequence);
                    text = format!("{text} ({shown})");
                }
            }
        }
        let reason = SFTP_TOOLS
            .iter()
            .position(|t| *t == tool)
            .and_then(|i| self.sftp_tool_states().get(i).cloned())
            .and_then(|state| state.reason);
        if let Some(reason) = reason {
            text = format!("{text} \u{2014} {reason}");
        }
        text
    }

    /// `New file…` in the browser's folder.
    pub fn sftp_new_file(&mut self) {
        let Some(directory) = self.sftp.as_ref().map(|pane| pane.path().to_string()) else {
            self.note = tr!("file-ops.no-remote");
            return;
        };
        self.file_ops_from_sftp = true;
        self.open_file_ops(crate::file_ops_dialog::FileOp::NewFile { directory });
    }

    /// Shows or hides the hidden entries of the browser.
    pub fn sftp_toggle_hidden(&mut self) {
        if let Some(pane) = self.sftp.as_mut() {
            pane.model().toggle_hidden();
        }
        self.files_fill_remote();
        self.request_redraw();
    }

    /// Turns *follow the terminal's folder* on or off, and keeps the choice in
    /// the settings.
    pub fn sftp_toggle_follow(&mut self) {
        let Some(pane) = self.sftp.as_mut() else {
            return;
        };
        let follow = !pane.follows_terminal();
        pane.set_follow_terminal(follow);
        self.sftp_settings.follow_terminal_cwd = follow;
        self.apply_setting(
            "sftp.follow_terminal_cwd",
            if follow { "true" } else { "false" },
        );
        self.request_redraw();
    }

    /// The selected full paths, or the folder when nothing is selected.
    pub(crate) fn sftp_paths_or_folder(&self) -> Vec<String> {
        let paths = self.sftp_target_paths();
        if !paths.is_empty() {
            return paths;
        }
        self.sftp
            .as_ref()
            .map(|pane| vec![pane.path().to_string()])
            .unwrap_or_default()
    }

    /// `Path to terminal`: the selected paths, each quoted for the shell and
    /// separated by a space, typed at the prompt **without Enter**.
    pub fn sftp_path_to_terminal(&mut self) {
        let words: Vec<String> = self
            .sftp_paths_or_folder()
            .iter()
            .map(|path| path_quoted(path))
            .collect();
        let text = path_words(&words);
        let Some(index) = self.active_pane_index() else {
            self.note = tr!("status.path-to-terminal-none");
            return;
        };
        let Some(pane) = self.panes.get_mut(index) else {
            self.note = tr!("status.path-to-terminal-none");
            return;
        };
        match pane.session.write_input(text.as_bytes()) {
            Ok(()) => {
                self.note = tr!("status.path-to-terminal", "count" => &words.len().to_string())
            }
            Err(_) => self.note = tr!("status.path-to-terminal-none"),
        }
    }

    // ── The floating lists ─────────────────────────────────────────────────

    /// Opens the path box's drop-down for the sidebar.
    pub fn sftp_open_path_menu(&mut self) {
        let Some(pane) = self.sftp.as_ref() else {
            return;
        };
        let limit = self.sftp_state_history_limit();
        let history = pane
            .alias()
            .map(|alias| self.sftp_state.history(alias).to_vec())
            .unwrap_or_default();
        let options = crate::path_box::menu_options(pane.path(), None, &history, limit);
        self.sftp_float = Some(FloatList::open(
            FloatOwner::Path(PathPlacement::Sidebar),
            options,
        ));
        self.request_redraw();
    }

    /// `sftp.path_history`: how many visited folders are remembered per host.
    pub(crate) fn sftp_state_history_limit(&self) -> usize {
        self.settings
            .str_or_default("sftp.path_history")
            .trim()
            .parse()
            .unwrap_or(10)
    }

    /// Opens the toolbar's *More* menu: the tools that did not fit.
    pub fn sftp_open_more_menu(&mut self, folded: &[SftpTool]) {
        let states = self.sftp_tool_states();
        let mut options = Vec::new();
        let mut disabled = Vec::new();
        for tool in folded {
            let index = SFTP_TOOLS.iter().position(|t| t == tool).unwrap_or(0);
            if states.get(index).is_some_and(|s| !s.enabled) {
                disabled.push(options.len());
            }
            options.push(crate::chrome::DropdownOption {
                value: format!("{index}"),
                label: tool.name(),
            });
        }
        let mut list = FloatList::open(FloatOwner::SidebarMore, options);
        list.disabled = disabled;
        self.sftp_float = Some(list);
        self.request_redraw();
    }

    /// Opens the column header's menu: a tick per column, then *Reset columns*.
    pub fn sftp_open_columns_menu(&mut self) {
        let shown = self.sftp_columns();
        let mut options: Vec<crate::chrome::DropdownOption> = crate::sidebar_columns::ALL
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
        let mut list = FloatList::open(FloatOwner::SidebarColumns, options);
        // The name column is always there.
        list.disabled.push(0);
        self.sftp_float = Some(list);
        self.request_redraw();
    }

    /// A click while a floating list is open. A click on an entry chooses it,
    /// one on the list's frame is spent, any other closes the list. Returns
    /// `true` when the click is spent.
    pub(crate) fn sftp_float_click(&mut self, x: f32, y: f32) -> bool {
        let Some(float) = self.sftp_float.clone() else {
            return false;
        };
        let l = self.layout_for(self.size_now());
        let m = self.measurer();
        let layout = if float.owner.is_page() {
            let Some(page) = self.files_page_layout() else {
                self.sftp_close_float();
                return false;
            };
            chrome::files_float_layout(&self.chrome, &m, &page, &float)
        } else {
            chrome::sftp_float_layout(&l, &self.chrome, &m, self.sftp_optional_rows(), &float)
        };
        if layout.contains(x, y) {
            if let Some(index) = layout.option_at(x, y) {
                self.sftp_float_pick(index);
            }
            return true;
        }
        // The control that opened the list closes it and nothing else.
        let hit = self.hit_at(x, y);
        let own = match float.owner {
            FloatOwner::Path(PathPlacement::Sidebar) => hit == chrome::Hit::SftpPathArrow,
            FloatOwner::Path(PathPlacement::Page(side)) => hit == chrome::Hit::FilesPathArrow(side),
            FloatOwner::SidebarMore => hit == chrome::Hit::SftpTool(SftpTool::More),
            FloatOwner::SidebarColumns
            | FloatOwner::PageColumns(_)
            | FloatOwner::QueueSpeed
            | FloatOwner::QueueWhenDone => false,
        };
        self.sftp_close_float();
        own
    }

    /// Closes the floating list.
    pub fn sftp_close_float(&mut self) {
        if self.sftp_float.take().is_some() {
            self.request_redraw();
        }
    }

    /// The entry `index` of the open floating list was chosen.
    pub fn sftp_float_pick(&mut self, index: usize) {
        let Some(list) = self.sftp_float.as_ref() else {
            return;
        };
        if !list.is_enabled(index) {
            return;
        }
        let value = list.value_at(index).unwrap_or_default().to_string();
        let owner = list.owner;
        self.sftp_float = None;
        match owner {
            FloatOwner::Path(PathPlacement::Sidebar) => {
                self.sftp_open_typed(&value);
            }
            FloatOwner::Path(PathPlacement::Page(side)) => self.files_open_typed(side, &value),
            FloatOwner::PageColumns(side) => self.files_column_menu_pick(side, &value),
            FloatOwner::QueueSpeed | FloatOwner::QueueWhenDone => {
                self.files_queue_menu_pick(&value)
            }
            FloatOwner::SidebarColumns => {
                if value == "reset" {
                    self.sftp_reset_columns();
                } else if let Some(column) = value
                    .strip_prefix("col:")
                    .and_then(crate::sidebar_columns::Column::parse)
                {
                    self.sftp_toggle_column(column);
                }
            }
            FloatOwner::SidebarMore => {
                if let Some(tool) = value.parse::<usize>().ok().and_then(|i| SFTP_TOOLS.get(i)) {
                    self.sftp_tool_action(*tool);
                }
            }
        }
        self.request_redraw();
    }

    /// Opens a path chosen from the list or typed: a refused one keeps the
    /// box's text and shows its reason.
    pub(crate) fn sftp_open_typed(&mut self, path: &str) {
        if let Some(pane) = self.sftp.as_mut() {
            pane.open_typed(path);
        }
        self.sync_sftp_path_field();
    }

    /// A key while a floating list is open.
    pub(crate) fn sftp_float_key(&mut self, key: &Key) -> bool {
        use crate::chrome::DropdownAction;
        let Some(list) = self.sftp_float.as_ref() else {
            return false;
        };
        let count = list.options.len();
        let action = crate::chrome::dropdown_key(key, count, count.max(1), list.list.selected);
        match action {
            DropdownAction::Close => self.sftp_close_float(),
            DropdownAction::Pick(index) => self.sftp_float_pick(index),
            DropdownAction::Move(index) => {
                if let Some(list) = self.sftp_float.as_mut() {
                    list.list.selected = index;
                }
                self.request_redraw();
            }
            DropdownAction::Pass => {}
        }
        true
    }

    // ── The columns ─────────────────────────────────────────────────────────

    /// The columns of the sidebar: the person's choice in the state file, else
    /// the setting.
    pub fn sftp_columns(&self) -> Vec<crate::sidebar_columns::Column> {
        let chosen = self
            .sftp_state
            .pane("sidebar")
            .and_then(|state| state.columns.clone());
        match chosen {
            Some(list) => crate::sidebar_columns::parse_list(&list.join(",")),
            None => crate::sidebar_columns::parse_list(
                self.settings.str_or_default("sftp.columns_sidebar"),
            ),
        }
    }

    /// The columns as the painter and the hit map read them.
    pub fn sftp_column_views(&self) -> Vec<crate::chrome::SftpColumnView> {
        let Some(pane) = self.sftp.as_ref() else {
            return Vec::new();
        };
        let state = self.sftp_state.pane("sidebar");
        let model = pane.model_ref();
        let sorted_by = model
            .is_sorted()
            .then(|| (model.sort_column(), model.is_descending()));
        self.sftp_columns()
            .into_iter()
            .map(|column| crate::chrome::SftpColumnView {
                column,
                label: column.label(),
                width: state
                    .and_then(|s| s.widths.get(column.key()).copied())
                    .unwrap_or(0),
                sorted: sorted_by.and_then(|(sort, descending)| {
                    (column.sort() == Some(sort)).then_some(descending)
                }),
            })
            .collect()
    }

    /// The status line under the rows.
    pub fn sftp_status_line(&self) -> String {
        let Some(pane) = self.sftp.as_ref() else {
            return String::new();
        };
        let model = pane.model_ref();
        crate::sidebar_columns::status_line(
            model.rows().len(),
            model.selection_len(),
            model.selected_bytes(),
            model.hidden_count(),
            model.filter(),
        )
    }

    /// Sorts by a column: a second click on the same one reverses it. The
    /// choice is remembered for the placement.
    pub fn sftp_sort_by(&mut self, column: crate::sidebar_columns::Column) {
        let Some(sort) = column.sort() else {
            return;
        };
        if let Some(pane) = self.sftp.as_mut() {
            pane.model().sort_by(sort);
        }
        self.remember_sidebar_arrangement();
        self.request_redraw();
    }

    /// Writes the sidebar's sort into the state file.
    pub(crate) fn remember_sidebar_arrangement(&mut self) {
        let Some(pane) = self.sftp.as_ref() else {
            return;
        };
        let model = pane.model_ref();
        let sort = model
            .is_sorted()
            .then(|| model.sort_column().as_str().to_string());
        let descending = model.is_descending();
        let state = self.sftp_state.pane_mut("sidebar");
        state.sort = sort;
        state.descending = descending;
        self.save_sftp_state();
    }

    /// Ticks or unticks a column of the sidebar.
    pub fn sftp_toggle_column(&mut self, column: crate::sidebar_columns::Column) {
        let next = crate::sidebar_columns::toggled(&self.sftp_columns(), column);
        self.sftp_state.pane_mut("sidebar").columns =
            Some(crate::sidebar_columns::write_list(&next));
        self.save_sftp_state();
        self.request_redraw();
    }

    /// *Reset columns*: the setting decides again, and the dragged widths go.
    pub fn sftp_reset_columns(&mut self) {
        let state = self.sftp_state.pane_mut("sidebar");
        state.columns = None;
        state.widths.clear();
        self.save_sftp_state();
        self.request_redraw();
    }

    /// The tools whose buttons are folded into *More* on this frame.
    pub fn sftp_folded_tools(&self) -> Vec<SftpTool> {
        let map = self.hit_map();
        SFTP_TOOLS
            .iter()
            .copied()
            .filter(|tool| {
                !map.sftp_tools
                    .iter()
                    .any(|spot| spot.hit == chrome::Hit::SftpTool(*tool))
            })
            .collect()
    }

    /// A click on the path box's arrow or on *More*.
    pub(crate) fn sftp_chrome_click(&mut self, hit: chrome::Hit) -> bool {
        self.sftp_path_focus = false;
        self.sftp_focus = true;
        if self.focus != Focus::Terminal {
            self.focus_terminal();
        }
        match hit {
            chrome::Hit::SftpPathArrow => self.sftp_open_path_menu(),
            chrome::Hit::SftpTool(SftpTool::More) => {
                let folded = self.sftp_folded_tools();
                self.sftp_open_more_menu(&folded);
            }
            chrome::Hit::SftpHeader(i) => {
                if let Some(column) = self.sftp_columns().get(i).copied() {
                    self.sftp_sort_by(column);
                }
            }
            chrome::Hit::SftpColumnEdge(i) => self.sftp_start_column_drag(i),
            _ => return false,
        }
        true
    }

    /// The optional rows the sidebar pane has now: the one answer for the
    /// painter, the hit map and these handlers.
    pub(crate) fn sftp_optional_rows(&self) -> chrome::SftpRows {
        self.sftp_pane_view()
            .map(|view| chrome::SftpRows::of(&view))
            .unwrap_or_default()
    }

    /// A press on a separator: the drag starts from the width it has now.
    fn sftp_start_column_drag(&mut self, index: usize) {
        let columns = self.sftp_column_views();
        let l = self.layout_for(self.size_now());
        let m = self.measurer();
        let place = chrome::sftp_pane_layout_for(&l, &self.chrome, &m, self.sftp_optional_rows());
        let bands = chrome::sftp_column_bands(&m, &self.chrome, place.header, &columns);
        let (Some(view), Some(band)) = (columns.get(index), bands.get(index)) else {
            return;
        };
        // The name takes what is left: its edge drags the next column.
        let target = if view.column == crate::sidebar_columns::Column::Name {
            index + 1
        } else {
            index
        };
        let Some(target_view) = columns.get(target) else {
            return;
        };
        let Some(target_band) = bands.get(target) else {
            return;
        };
        let _ = band;
        self.sftp_column_drag = Some((
            target_view.column,
            self.cursor.map_or(0.0, |c| c.0),
            target_band.w / self.chrome.scale.max(0.01),
        ));
    }

    /// The pointer moved with a separator held: the column is wider or
    /// narrower by the travel (the column to the right of the name, so a drag
    /// to the left widens it).
    pub(crate) fn sftp_column_drag_to(&mut self, x: f32) -> bool {
        let Some((column, from, start)) = self.sftp_column_drag else {
            return false;
        };
        let travel = (x - from) / self.chrome.scale.max(0.01);
        // The separator after the name moves the next column's left edge; the
        // other separators move their own column's right edge.
        let columns = self.sftp_columns();
        let after_name = columns.get(1) == Some(&column);
        let signed = if after_name { -travel } else { travel };
        let width = (start + signed).clamp(24.0, 400.0);
        self.sftp_set_column_width(column, width as u32);
        true
    }

    /// The button went up: the dragged width is written to the state file.
    pub(crate) fn sftp_column_drag_end(&mut self) -> bool {
        if self.sftp_column_drag.take().is_some() {
            self.save_sftp_state();
            return true;
        }
        false
    }

    /// Remembers the width a separator was dragged to.
    pub fn sftp_set_column_width(&mut self, column: crate::sidebar_columns::Column, width: u32) {
        self.sftp_state
            .pane_mut("sidebar")
            .widths
            .insert(column.key().to_string(), width);
        self.request_redraw();
    }

    /// Writes the state file.
    pub(crate) fn save_sftp_state(&mut self) {
        let Some(path) = self.sftp_settings.state_path.clone() else {
            return;
        };
        if let Err(error) = emuterra_session::sftp_state::save(&path, &self.sftp_state) {
            tracing::warn!(error = %error, "the SFTP state file could not be written");
        }
    }
}

/// One path as one shell word: left bare when it has only safe characters,
/// else single-quoted.
pub(crate) fn path_quoted(path: &str) -> String {
    let safe = !path.is_empty()
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-+=:,@%".contains(c));
    if safe {
        path.to_string()
    } else {
        emuterra_core::remote_keys::accounts::sh_quote(path)
    }
}

/// The words as the line typed at the prompt: space-separated, with a space
/// at the end so the next word can follow, and never an Enter.
pub(crate) fn path_words(words: &[String]) -> String {
    let mut text = words.join(" ");
    text.push(' ');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_safe_path_stays_bare_and_any_other_is_quoted() {
        assert_eq!(path_quoted("/srv/log/a.txt"), "/srv/log/a.txt");
        assert_eq!(path_quoted("/srv/my file"), "'/srv/my file'");
        assert_eq!(path_quoted("/srv/it's"), "'/srv/it'\\''s'");
    }

    #[test]
    fn the_words_are_typed_with_spaces_and_without_enter() {
        let text = path_words(&["/a".to_string(), "'/b c'".to_string()]);
        assert_eq!(text, "/a '/b c' ");
        assert!(!text.contains('\n') && !text.contains('\r'));
    }
}
