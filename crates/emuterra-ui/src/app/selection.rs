use super::*;

impl TerminalApp {
    /// The band the current match's row occupies, or `None` when it is off screen.
    ///
    /// **`None` is the answer for a match the reader has scrolled away from**, and it is
    /// the reason this is a function of the size rather than a band built once: the
    /// painter and this call have to agree, and both derive it from
    /// [`Self::layout_for`] and the grid's own numbers.
    pub fn search_highlight(&self, size: (u32, u32)) -> Option<chrome::Band> {
        let l = self.layout_for(size);
        self.search_highlight_in(&l)
    }

    /// The same band, over a layout somebody else has already computed.
    ///
    /// **A function and not a second expression** for the reason `search_bar` and the
    /// painter are one: the marker a person sees and the marker a test reads have to be
    /// the same rectangle, and computing the layout twice to get there is how two copies
    /// of one answer come to differ.
    pub(super) fn search_highlight_in(&self, l: &chrome::Layout) -> Option<chrome::Band> {
        let index = self.match_index(self.search_current())?;
        let row = viewport_row_of(index, self.active_scrollback_len(), self.viewport_top())?;
        if l.terminal.is_empty() {
            return None;
        }
        let h = self.metrics.cell_height;
        if h <= 0.0 {
            return None;
        }
        let y = l.terminal.y + row as f32 * h;
        if y + h > l.terminal.y + l.terminal.h {
            return None;
        }
        Some(chrome::Band::at(l.terminal.x, y, l.terminal.w, h))
    }
}
impl TerminalApp {
    /// The **background overrides** of the matches that are on the screen.
    ///
    /// Every match on the screen is drawn, not only the current one: a person reading
    /// a log wants to see where the other hits are, and a bar with one marker and
    /// nothing on the text is a bar that says "there is one somewhere".
    ///
    /// ## The rows are the **visible** ones
    ///
    /// A row that is not on the screen cannot be painted, and the overrides are
    /// handed to the renderer in the screen's own rows.
    ///
    /// ## The colour is the caller's
    ///
    /// `terminal.search_match` for the other matches and `terminal.search_current` for
    /// the one the view is on — and the **terminal's own background** as the text
    /// colour over both, because the two are light and the text on them has to be
    /// readable.
    pub fn search_highlights(&self, pane: usize) -> Vec<emuterra_termgpu::pipeline::CellHighlight> {
        let Some(grid) = self.panes.get(pane).map(|p| p.session.terminal().grid()) else {
            return Vec::new();
        };
        let current = self.search_current();
        let cols = grid.cols();
        let mut out = Vec::new();
        for row in 0..grid.rows() {
            let id = Self::viewport_line_id(grid, row);
            for m in &self.search_matches {
                let Some((start, end)) = match_span(*m, id, cols) else {
                    continue;
                };
                if end <= start {
                    continue;
                }
                let (bg, fg) = if current == Some(*m) {
                    (self.metrics.search_current_color, self.metrics.background)
                } else {
                    (self.metrics.search_match_color, self.metrics.background)
                };
                out.push(emuterra_termgpu::pipeline::CellHighlight::with_foreground(
                    row, start, end, bg, fg,
                ));
            }
        }
        out
    }
}
impl TerminalApp {
    /// Selects the page's row at `index` in the order it draws them, and scrolls it
    /// into view.
    ///
    /// The index is the **hit's** index and the key is the page's, so the row a
    /// click names is the row the keyboard then acts on — one lookup, from the same
    /// order the layout measured.
    pub(super) fn select_settings_row(&mut self, index: usize) {
        let settings = self.settings.clone();
        let Some(key) = self.settings_page.row_keys(&settings).get(index).copied() else {
            return;
        };
        // `select_row` is the **one** way to be on a row: it sets the
        // category and the scroll from the page's own order.
        // A click on a row of the page being shown must not scroll the page —
        // `select_row` puts the row at the top (right for a search jump), so the
        // scroll the person had is put back and only the reveal may change it.
        let (category, scroll) = (self.settings_page.category, self.settings_page.scroll);
        self.settings_page.select_row(key);
        if self.settings_page.category == category {
            self.settings_page.scroll = scroll;
        }
        // A jump turns the page **down**: the row becomes the page's first row,
        // which is the page's own convention for a jump.
        self.reveal_settings_row(crate::settings_page::PageTurn::Down);
    }
}
impl TerminalApp {
    /// Selects row `i` of [`Self::tree`], and reports whether that was a change.
    ///
    /// ## Why it reveals the row
    ///
    /// Because a selection nobody can see is not a selection. The sidebar shows about
    /// twenty rows of a tree with eighty in it, so `Down` at the bottom of the screen
    /// would move the selection off the bottom edge and keep going — a keyboard that
    /// works and appears broken. [`Self::reveal_row`] scrolls by the smallest amount
    /// that puts the row inside the sidebar, and reports whether it moved, so the
    /// redraw is asked for only when something did.
    pub fn select_row(&mut self, i: usize) -> bool {
        if i >= self.tree.len() {
            return false;
        }
        let changed = self.selected_row != Some(i);
        self.selected_row = Some(i);
        self.reveal_row(i);
        changed
    }
}
impl TerminalApp {
    /// **Selects** the macro at that index — the row of the panel.
    ///
    /// A row that is not there is not selected: the panel's rows are the
    /// macros, and a selection that pointed past the end would make *Play*
    /// and *Delete* work on nothing.
    pub fn select_macro(&mut self, index: usize) {
        if index < self.macro_names.len() {
            self.macro_selected = Some(index);
        }
    }
}
impl TerminalApp {
    pub fn select_tab(&mut self, index: usize) -> bool {
        let Some(kind) = crate::tabs::tab_at(self.home_tab(), self.tabs.len(), self.pages(), index)
        else {
            return false;
        };
        self.active_tab = index;
        if let Some(session_index) = kind.session() {
            if let Some(tab) = self.tabs.get_mut(session_index) {
                tab.attention = false;
            }
        }
        // The page holds the keyboard while its tab is the one showing, and gives it
        // back the moment another tab is shown — by a click on the strip, by
        // `Ctrl+Tab` or by the page's own close. One rule, one place, so a page that
        // kept the keys while a session was showing is impossible.
        //
        // The rule is **every** page's: the Help, the Diagnostics, the Commands and
        // the form page keep it too, and a page that took the keyboard while a
        // **session** was showing would swallow the person's typing into a form they
        // cannot see.
        self.focus = match kind {
            crate::tabs::TabKind::Settings => Focus::Settings,
            crate::tabs::TabKind::Help => Focus::Help,
            crate::tabs::TabKind::Diagnostics => Focus::Diagnostics,
            crate::tabs::TabKind::Commands => Focus::Commands,
            crate::tabs::TabKind::Hosts => Focus::Hosts,
            crate::tabs::TabKind::Keybindings => Focus::Keybindings,
            crate::tabs::TabKind::Form => Focus::Form,
            _ if self.focus.is_a_page() => Focus::Terminal,
            _ => self.focus,
        };
        // The cursor follows the tab the person is looking at, so leaving the strip
        // and coming back does not land on a tab that is no longer open.
        if self.tab_cursor.is_some() {
            self.tab_cursor = Some(index);
        }
        // The tab that was chosen is scrolled into view — a click on a tab,
        // `Ctrl+Tab` and a new session all reach here or the same scroll call.
        self.scroll_active_tab_into_view();
        // In the grid there is no strip to scroll: the grid's **page** follows
        // the tab, so `Ctrl+Tab` from a page's last tile shows the next page.
        self.follow_active_tile_page();
        true
    }
}
impl TerminalApp {
    /// The pane the selection belongs to, when there is one.
    ///
    /// The answer is the pane's **index** now, resolved from the identity the
    /// selection travels with: a pane that is gone has no index, and a
    /// selection whose pane is gone is no selection at all.
    pub fn selection_pane(&self) -> Option<usize> {
        self.selection_pane_index()
    }

    /// The window's index of the pane the selection belongs to.
    pub(super) fn selection_pane_index(&self) -> Option<usize> {
        self.selection_pane.and_then(|id| self.pane_index_of(id))
    }
}
impl TerminalApp {
    /// Selects **everything**: the whole history and the whole screen.
    ///
    /// The context menu's *Select All* row and the `Ctrl+Shift+A` chord are
    /// **one** feature, and this is the call both of them make.
    ///
    /// ## Where the selection ends
    ///
    /// At the **last line that carries something** — the last row of the
    /// screen that has text in it, and not the bottom of the screen. The
    /// rows below the cursor are blank, and a selection that reached them
    /// would copy a screenful of empty lines.
    ///
    /// ## Why the whole history
    ///
    /// Because "everything" means everything: a person who asks for *Select
    /// All* and then copies wants the output of the command they are
    /// looking at, and the output is usually **above** the screen.
    pub fn select_all(&mut self) {
        let Some(pane) = self.active_pane_index() else {
            self.note = tr!("status.select-all-no-session");
            return;
        };
        let Some(grid) = self.panes.get(pane).map(|p| p.session.terminal().grid()) else {
            return;
        };
        let start = emuterra_termcore::selection::Point::new(grid.first_line_id(), 0);
        let Some(end) = last_content_point(grid) else {
            self.note = tr!("status.select-all-nothing");
            return;
        };
        let selection = emuterra_termcore::selection::Selection::of(
            grid,
            start,
            end,
            emuterra_termcore::selection::SelectionMode::Stream,
        );
        self.selection = Some(selection);
        self.selection_pane = self.pane_id(pane);
        self.note = tr!("status.selected-everything");
        self.request_redraw();
    }

    /// Selects from the **cursor** back to the start of the line it is on.
    ///
    /// The context menu's *Select to Line Start* row and the
    /// `Ctrl+Shift+Home` chord are one feature.
    ///
    /// The **logical** line and not the row: a row that fills the width
    /// continues into the next one, and "the start of the line" is where
    /// the text of that line began.
    pub fn select_to_line_start(&mut self) {
        self.select_from_the_cursor(true);
    }

    /// Selects from the **cursor** to the end of the line it is on.
    ///
    /// The context menu's *Select to Line End* row and the `Ctrl+Shift+End`
    /// chord are one feature.
    pub fn select_to_line_end(&mut self) {
        self.select_from_the_cursor(false);
    }

    /// The selection from the cursor to one end of its line.
    ///
    /// One function and two callers, so the two halves cannot disagree about
    /// what "the line" is — the same arrangement the copy rows use.
    pub(super) fn select_from_the_cursor(&mut self, to_start: bool) {
        let Some(pane) = self.active_pane_index() else {
            self.note = tr!("status.no-session");
            return;
        };
        let Some(grid) = self.panes.get(pane).map(|p| p.session.terminal().grid()) else {
            return;
        };
        let Some(cursor) = cursor_point(grid) else {
            return;
        };
        let (start, end) = emuterra_termcore::selection::line_at(grid, cursor);
        let other = if to_start { start } else { end };
        let selection = emuterra_termcore::selection::Selection::of(
            grid,
            cursor,
            other,
            emuterra_termcore::selection::SelectionMode::Stream,
        );
        self.selection = Some(selection);
        self.selection_pane = self.pane_id(pane);
        self.note = if to_start {
            tr!("status.selected-to-line-start")
        } else {
            tr!("status.selected-to-line-end")
        };
        self.request_redraw();
    }

    /// Selects the **word** at the point the context menu was opened at.
    ///
    /// The menu's *Select Word* row selects at the **point the menu was
    /// opened**, which is the same place a double click would select at —
    /// and the menu is closed before the row is carried out, so the point
    /// has to be kept (see [`Self::context_point`]).
    pub(super) fn select_word_at_the_menu_point(&mut self) {
        self.select_at_the_menu_point(true);
    }

    /// Selects the **line** at the point the context menu was opened at.
    ///
    /// The menu's *Select Line* row selects at the point the menu was
    /// opened — the same place a triple click would select at.
    pub(super) fn select_line_at_the_menu_point(&mut self) {
        self.select_at_the_menu_point(false);
    }

    /// The selection of the word or of the line at the menu's point.
    ///
    /// One function and two callers, for the reason
    /// [`Self::select_from_the_cursor`] gives.
    pub(super) fn select_at_the_menu_point(&mut self, word: bool) {
        let Some(at) = self.context_point else {
            self.note = tr!("status.menu-no-point");
            return;
        };
        let size = self.size_now();
        let Some((pane, row, col, _)) = self.pointer_target(size, at.0, at.1) else {
            self.note = tr!("status.menu-not-over-session");
            return;
        };
        let Some(grid) = self.panes.get(pane).map(|p| p.session.terminal().grid()) else {
            return;
        };
        let Some(point) = self.point_at(pane, row, col) else {
            self.note = tr!("status.menu-not-over-session");
            return;
        };
        let (start, end) = if word {
            emuterra_termcore::selection::word_at(grid, point, &self.selection_word_chars)
        } else {
            emuterra_termcore::selection::line_at(grid, point)
        };
        let mode = if word {
            emuterra_termcore::selection::SelectionMode::Stream
        } else {
            emuterra_termcore::selection::SelectionMode::Line
        };
        let selection = emuterra_termcore::selection::Selection::of(grid, start, end, mode);
        self.selection = Some(selection);
        self.selection_pane = self.pane_id(pane);
        self.note = if word {
            tr!("status.selected-word")
        } else {
            tr!("status.selected-line")
        };
        self.request_redraw();
    }
}
impl TerminalApp {
    /// Whether **copy mode** is on.
    pub fn copy_mode_is_on(&self) -> bool {
        self.copy_mode.is_some()
    }

    /// The **copy mode's cursor** as a background override, when it is on the
    /// screen.
    ///
    /// One cell, and it is the **current** colour — the same one the current
    /// search match is drawn in — because the cursor and the current match
    /// are the same kind of thing: the one place the window is pointing at.
    ///
    /// A cursor that is **off screen** draws nothing: the view follows the
    /// cursor, so a cursor that is not on the screen is a cursor the view has
    /// not caught up with yet.
    pub fn copy_mode_cursor_highlight(
        &self,
        pane: usize,
    ) -> Vec<emuterra_termgpu::pipeline::CellHighlight> {
        let Some(mode) = self.copy_mode.as_ref() else {
            return Vec::new();
        };
        let Some(pane) = self.panes.get(pane) else {
            return Vec::new();
        };
        let grid = pane.session.terminal().grid();
        let first = grid.first_line_id().0;
        let Some(relative) = mode.cursor.line.0.checked_sub(first) else {
            return Vec::new();
        };
        let index = relative as usize;
        let Some(row) = viewport_row_of(index, grid.scrollback_len(), grid.viewport_top()) else {
            return Vec::new();
        };
        if row >= grid.rows() as usize {
            return Vec::new();
        }
        let col = mode.cursor.col;
        if col >= grid.cols() {
            return Vec::new();
        }
        vec![emuterra_termgpu::pipeline::CellHighlight::with_foreground(
            row as u16,
            col,
            col + 1,
            self.metrics.search_current_color,
            self.metrics.background,
        )]
    }

    /// The copy mode's **cursor**, for the painter and for a test.
    pub fn copy_mode_cursor(&self) -> Option<emuterra_termcore::selection::Point> {
        self.copy_mode.as_ref().map(|mode| mode.cursor)
    }

    /// Answers a key **in copy mode**, and **consumes** it.
    ///
    /// ## Every key is consumed
    ///
    /// A key the machine does not answer is
    /// [`crate::copy_mode::CopyEffect::Ignored`] — and it is **still consumed**:
    /// a key that fell through to the shell would be a letter typed into the
    /// program while a person was reading the scrollback.
    ///
    /// ## What the window does with the machine's answer
    ///
    /// * **moved / selected** — the view follows the cursor and the window's
    ///   own selection is the machine's, so the text the copy would take is
    ///   the text that is painted;
    /// * **yanked** — the text goes through the **same copy** the `Ctrl+Shift+C`
    ///   chord uses, so the limit, the confirmation and the HTML are one copy's;
    /// * **search** — the window's own search engine answers it, and the cursor
    ///   goes to the match;
    /// * **leave** — the mode ends and **nothing** is sent.
    pub(super) fn copy_mode_press(&mut self, key: Key) {
        let Some(pane) = self.active_pane_index() else {
            self.leave_copy_mode();
            return;
        };
        let Some(copy_key) = crate::copy_mode::CopyKey::from_terminal_key(&key) else {
            // A key the mode cannot answer — a function key, a `Tab` — is
            // **consumed** and nothing happens: it is the window's key now.
            return;
        };
        // The machine's answer and the state it left behind, in **one**
        // scope: the grid is the pane's and the machine is the window's, and
        // both are borrowed while the machine answers — and both are dropped
        // before the window does anything with the answer.
        let mut answered = None;
        if let Some(grid) = self.panes.get(pane).map(|p| p.session.terminal().grid()) {
            if let Some(mode) = self.copy_mode.as_mut() {
                let before = mode.selection;
                let effect = mode.key(grid, copy_key, grid.rows());
                answered = Some((effect, mode.selection, mode.cursor, before));
            }
        }
        let Some((effect, selection, cursor, before)) = answered else {
            self.leave_copy_mode();
            return;
        };
        match effect {
            crate::copy_mode::CopyEffect::Moved | crate::copy_mode::CopyEffect::Selected => {
                // The machine's selection **is** the window's selection: it is
                // the selection model's selection, and the copy and the paint
                // read the same one.
                if let Some(selection) = selection {
                    self.set_selection(pane, selection);
                }
                self.follow_copy_cursor(cursor);
                self.request_redraw();
            }
            crate::copy_mode::CopyEffect::Yank(_text) => {
                // The copy goes through the **same door** as the `Ctrl+Shift+C`
                // chord: the limit, the confirmation and the HTML are that
                // function's, and a copy that had a second door would be two
                // copies that could disagree.
                //
                // The selection the machine took is the one it held **before**
                // the key — `y` takes it out of the machine, and the copy
                // needs it.
                if let Some(selection) = before {
                    self.set_selection(pane, selection);
                    self.copy_to_clipboard();
                }
                // The copy has already said what it copied — the mode's own
                // sentence would be the last word, and the copy's sentence is
                // the one a person wants to read.
                self.end_copy_mode();
            }
            crate::copy_mode::CopyEffect::Search(direction) => {
                self.copy_mode_search(direction);
            }
            crate::copy_mode::CopyEffect::Leave => {
                self.leave_copy_mode();
            }
            crate::copy_mode::CopyEffect::Ignored => {
                // **Nothing happens, and nothing is sent.** The key was
                // consumed: it is the window's key now.
            }
        }
    }

    /// The copy mode's **search** — the window's own engine.
    ///
    /// `/` and `?` **start** a search: the scrollback search bar opens and the
    /// needle is typed there, so there is **one** search in the program and
    /// not two. `n` and `N` move among the matches the running search found.
    ///
    /// A search that has not run yet and a `n` open the bar as well: a person
    /// who pressed `n` before `/` meant "search", and a key that does
    /// nothing at all is the outcome this project keeps naming.
    pub(super) fn copy_mode_search(&mut self, direction: crate::copy_mode::Direction) {
        use crate::copy_mode::Direction;
        match direction {
            Direction::Forward | Direction::Backward => {
                self.toggle_search();
            }
            Direction::Next | Direction::Previous => {
                if self.search_at.is_none() {
                    self.toggle_search();
                } else {
                    // `n` is the **next** match and `N` the previous one; the
                    // window's own direction for the next one is the **older**
                    // match, and `N` is the other way.
                    self.advance_search(direction == Direction::Next);
                }
            }
        }
    }

    /// Moves the copy mode's cursor onto the **current match**.
    ///
    /// The window's search names a match by its **stable id** and the
    /// machine moves by index and column, so the bridge is the machine's
    /// own [`crate::copy_mode::CopyMode::place_cursor`].
    ///
    /// It is called from [`Self::advance_search`] — the one place where the
    /// match the view is on changes — so the cursor and the view cannot
    /// disagree about which match is the current one.
    pub(super) fn copy_mode_cursor_to_match(&mut self) {
        let Some(current) = self.search_current() else {
            return;
        };
        let Some(pane) = self.active_pane_index() else {
            return;
        };
        let Some(grid) = self.panes.get(pane).map(|p| p.session.terminal().grid()) else {
            return;
        };
        if let Some(mode) = self.copy_mode.as_mut() {
            mode.place_cursor(grid, current.start);
        }
    }
}
