use super::*;

impl TerminalApp {
    /// Moves the strip's window by `steps` session tabs, clamped.
    ///
    /// The **one** function behind the wheel, the two arrows and (through the tick) a
    /// held arrow. It asks [`crate::chrome::tab_strip`] for the maxima rather than
    /// counting widths here, so a change to the strip's arithmetic cannot make the
    /// window scroll somewhere the strip does not draw.
    pub fn scroll_tabs_by(&mut self, steps: i32) -> bool {
        if steps == 0 {
            return false;
        }
        let l = self.layout_for(self.size_now());
        let tabs = self.tab_titles();
        let m = self.measurer();
        let plan = crate::chrome::tab_strip(&l, &self.chrome, &m, &tabs, self.tab_scroll);
        if !plan.overflow {
            self.tab_scroll = 0;
            return false;
        }
        let next =
            (plan.scroll as i64 + i64::from(steps)).clamp(0, plan.max_scroll as i64) as usize;
        if next == plan.scroll {
            self.tab_scroll = plan.scroll;
            return false;
        }
        self.tab_scroll = next;
        self.request_redraw();
        true
    }

    /// Scrolls the strip so the **active** tab is in its window.
    ///
    /// Called when the active tab **changes** (a click, `Ctrl+Tab`, a new session, a
    /// tab closed) and on a resize — not on every frame, because a person who
    /// scrolled away from the active tab to look at the others must be able to stay
    /// there.
    pub fn scroll_active_tab_into_view(&mut self) -> bool {
        let active = self.active_tab;
        self.scroll_tab_into_view(active)
    }

    /// The same rule for **any** strip index: the tab the cursor is on must be in the
    /// window too.
    ///
    /// `Ctrl+F6`, `Left`/`Right` and `Enter` are the strip's keyboard path, and a
    /// cursor that moved past the window's edge would be a ring drawn off the strip —
    /// the keyboard would be able to reach a tab it cannot show.
    pub(super) fn scroll_tab_into_view(&mut self, tab: usize) -> bool {
        let l = self.layout_for(self.size_now());
        let tabs = self.tab_titles();
        let m = self.measurer();
        let mut plan = crate::chrome::tab_strip(&l, &self.chrome, &m, &tabs, self.tab_scroll);
        if !plan.overflow {
            self.tab_scroll = 0;
            return false;
        }
        // Home is pinned and always visible; a session tab is found by its strip
        // index, which is the same number the plan's spots carry.
        if tab == 0 && self.home_tab() {
            self.tab_scroll = plan.scroll;
            return false;
        }
        if plan.shows(tab) {
            self.tab_scroll = plan.scroll;
            return false;
        }
        let session = tab.saturating_sub(usize::from(self.home_tab()));
        if session < plan.scroll {
            // It is behind the window: put it first.
            self.tab_scroll = session;
            return true;
        }
        // It is ahead of the window: walk the window forward until it appears. The
        // loop is bounded by `max_scroll` and the window always moves by one, so it
        // cannot spin on a plan that does not change.
        while plan.scroll < plan.max_scroll && !plan.shows(tab) {
            plan = crate::chrome::tab_strip(
                &l,
                &self.chrome,
                &m,
                &tabs,
                plan.scroll.saturating_add(1),
            );
        }
        if plan.shows(tab) {
            self.tab_scroll = plan.scroll;
            true
        } else {
            false
        }
    }
}
impl TerminalApp {
    // -- the broadcast's synchronised scrolling -----

    /// The panes that follow the source, and how much history each one has.
    ///
    /// **Every pane in the window but the source**: the selection says which panes
    /// receive *input*, and the synchronised scrolling stays the whole window's — a
    /// pane that scrolled on its own while its neighbours followed would read as a
    /// broken scroll. The source is the pane that had the focus when the broadcast
    /// was turned on.
    pub(super) fn scroll_followers(&self) -> Vec<crate::scroll_sync::Follower> {
        let Some(source) = self.scroll_source else {
            return Vec::new();
        };
        self.panes
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != source)
            .map(|(index, pane)| {
                crate::scroll_sync::Follower::new(index, pane.session.terminal().scrollback_len())
            })
            .collect()
    }
}
impl TerminalApp {
    /// Moves the viewport so the **current match** is on screen, through the grid's own
    /// viewport.
    ///
    /// **The offset, not the difference from where the view is** — well, it is both:
    /// the target offset is `history - index` and the movement is the difference between
    /// that and the current one, because [`Grid::scroll_by`] is relative and the grid is
    /// the only thing allowed to own `viewport_top`.
    ///
    /// A match that is already on screen costs nothing: `saturating_sub` gives `0` for a
    /// screen row, which is the live view, and `scroll_by(0)` moves nothing.
    ///
    /// ## The index is **derived** from the match's line, every time
    ///
    /// The match names its line by the **stable id**, and the id is turned into the
    /// grid's own index here — now, not when the match was found. An index taken when
    /// the match was found would slide as the history was trimmed, and the view would
    /// scroll to a line the match is not on.
    ///
    /// ## The row it lands on is **below the search strip**
    ///
    /// The strip is drawn over the grid's top rows, so a match put at row `0` is a match
    /// hidden under the plate that found it — the search would answer with its own back.
    /// The target therefore carries the strip's own height
    /// ([`TerminalApp::search_covered_rows`], the chrome's arithmetic): the match lands
    /// on the first row the strip does **not** cover.
    pub(super) fn scroll_to_match(&mut self) {
        let Some(index) = self.match_index(self.search_current()) else {
            return;
        };
        let history = self.active_scrollback_len();
        // `history + keep_clear - index`, and the two saturating halves are the
        // answers that are not the ordinary one: a match **newer** than the strip's
        // rows is already below it (`0`, the live view), and a match in the first
        // rows of the whole history cannot be put lower than the history lets it be.
        let keep_clear = self.search_covered_rows();
        let target = history.saturating_add(keep_clear).saturating_sub(index);
        let Some(pane) = self.active_pane_mut() else {
            return;
        };
        let from = pane.session.terminal().viewport_top();
        let delta = target as i64 - from as i64;
        if pane.session.terminal_mut().scroll_by(delta) {
            // The same clock a wheel notch restarts: the bar is what tells a person
            // where the view went, and a search that moved it and left the bar faded
            // is a search whose effect cannot be seen.
            self.note_scroll();
            // The search moved the view by the person's hand, so the panes
            // that follow move with it.
            if let Some(active) = self.active_pane_index() {
                self.sync_manual_scroll(active);
            }
        }
    }
}
impl TerminalApp {
    /// Scrolls the panel by `rows`, and says whether it moved.
    ///
    /// **Clamped**, for the reason the scrollback viewport clamps: an offset past the end
    /// is a panel showing nothing, which reads as a broken window rather than as the
    /// bottom of a list.
    pub fn scroll_modal(&mut self, rows: i64) -> bool {
        let last = self.last_modal_row();
        if last == 0 {
            // **A window that has never been laid out** — a headless test, or the first
            // frame — reports zero visible rows, and clamping to `rows` there would let
            // a panel scroll to a row nothing is drawing. Nothing to scroll is the honest
            // answer, and it is also the only one that leaves the panel readable.
            return false;
        }
        let from = self.modal_scroll as i64;
        let to = (from + rows).clamp(0, last as i64) as usize;
        if to == self.modal_scroll {
            return false;
        }
        self.modal_scroll = to;
        self.request_redraw();
        true
    }
}
impl TerminalApp {
    /// Scrolls the **form page** by `rows`, and says whether it moved.
    ///
    /// The page's own scroll and the page's own clamp: the page's rows are
    /// taller than the band at 800×600, and a page that cannot scroll is a
    /// page whose tail rows are lost.
    pub fn scroll_form_page(&mut self, rows: i64) -> bool {
        let Some(layout) = self.form_page_layout_now() else {
            return false;
        };
        let last = layout.max_scroll;
        if last == 0 && rows >= 0 {
            return false;
        }
        let from = self.modal_scroll as i64;
        let to = (from + rows).clamp(0, last as i64) as usize;
        if to == self.modal_scroll {
            return false;
        }
        self.modal_scroll = to;
        self.request_redraw();
        true
    }
}
impl TerminalApp {
    /// ## Positive is **towards the top** — and the offset therefore goes **down**
    ///
    /// Positive is what a wheel pushed away reports ([`crate::mouse::wheel_lines`]), and a
    /// wheel pushed away reveals what is **above**. `tree_scroll` is the opposite of a
    /// viewport offset: it is how far the list has been pushed **up** off the top of the
    /// sidebar, so "towards the top of the list" is `tree_scroll` **decreasing**.
    ///
    /// ## Why this sign was wrong, and what it cost
    ///
    /// The old doc said *"Positive is **down**, that matches `LineDelta`"* — which is half
    /// the winit rule quoted and the wrong half of it. `LineDelta`'s positive `y` moves the
    /// content down; this offset already *is* that movement, so it had to be added rather
    /// than subtracted, and a wheel went the other way from what every other terminal does.
    ///
    /// It was not visible in a screenshot and not visible in the tests, because the tests
    /// asserted the same wrong convention: `tree_scrolling.rs` asked for "a positive scroll
    /// goes down" and passed. Two wrong halves agreeing is exactly what a convention has to
    /// be checked against **its source** for, and the source here is winit's own doc comment.
    ///
    /// **Lines, not pixels**, because a wheel notch is a line of text to everybody except
    /// the code that receives it, and a pixel-per-notch step is either unusably slow or
    /// unusably fast depending on the row height.
    pub fn scroll_tree(&mut self, lines: f32) -> bool {
        let before = self.tree_scroll;
        self.tree_scroll -= lines * self.chrome.tree_row_pitch;
        self.clamp_scroll();
        self.tree_scroll != before
    }
}
impl TerminalApp {
    /// Moves the scrollback by `rows`. Whether anything moved.
    ///
    /// Positive is **towards older** output, which is what a wheel pushed away does and what
    /// [`crate::mouse::wheel`] already decided.
    pub(super) fn scroll_scrollback(&mut self, rows: i64) -> bool {
        let Some(index) = self.active_pane_index() else {
            return false;
        };
        let Some(pane) = self.panes.get_mut(index) else {
            return false;
        };
        // The **viewport**, and not [`Grid::scroll_up`]: that moves lines out of the screen
        // into the history, which is what the *parser* does when the shell scrolls, and
        // scrolling back with `scroll_down` afterwards would bring back **blank lines** —
        // `scroll_down` inserts blanks. The viewport is the axis a wheel belongs to.
        let moved = pane.session.terminal_mut().scroll_by(rows);
        if moved {
            // A wheel notch restarts the auto scrollbar's fade, so the bar is on screen
            // for as long as the person is looking at where it went. Only when something
            // **moved**: a wheel notch in a terminal with no scrollback is a no-op, and a
            // no-op that re-shows the bar is a stripe over the margin for 1200 ms after a
            // gesture that did nothing.
            self.note_scroll();
            // A wheel is a scroll **by hand**, and that is what carries the
            // source's place to the panes that follow — or takes this pane out of
            // the synchronisation when it is not the source.
            self.sync_manual_scroll(index);
        }
        moved
    }
}
impl TerminalApp {
    /// How long ago the last scroll gesture was, in milliseconds.
    ///
    /// The clock the auto scrollbar's fade reads, and **separate** from
    /// [`Self::cursor_elapsed_ms`]'s: that one is restarted by every keystroke because the
    /// caret blinks, and a caret's clock is the wrong clock for a bar that appears when
    /// the **view** moves. They are two different events with two different half-lives.
    ///
    /// **`u64::MAX` before anything has scrolled**, which is the one value that makes
    /// `elapsed < fade` false for every fade a person can set.
    pub fn scroll_elapsed_ms(&self) -> u64 {
        match self.last_scroll {
            Some(at) => std::time::Instant::now()
                .saturating_duration_since(at)
                .as_millis() as u64,
            None => u64::MAX,
        }
    }
}
impl TerminalApp {
    /// Scrolls the Help page's table by `rows` lines.
    ///
    /// A positive `rows` moves the table **down** — the same sign the panel's
    /// own scroll uses.
    pub(super) fn scroll_help_page(&mut self, rows: i64) -> bool {
        let rows_table = crate::help_page::binding_rows(&self.bindings);
        let lines = self.help_page.lines(&rows_table);
        let moved = self.help_page.scroll_by(lines.len(), rows as isize);
        if moved {
            self.request_redraw();
        }
        moved
    }
}
