use super::*;

/// How long the grid's **page arrow** waits before its next step, in milliseconds.
///
/// **The strip's interval, named for its own gesture.** A held page arrow is the
/// same gesture as a held tab arrow — the same press, one step at a time, at the
/// same feel — so the value *is* [`TAB_SCROLL_REPEAT_MS`] and not a second `120`: one
/// product decision, one number, and the two cannot drift apart. The second name
/// exists so each call site reads the gesture it serves; to change the repeat, change
/// the strip's constant.
///
/// **Crate-visible, not `pub`.** Its two readers are in this file (the press and the
/// tick); nothing outside `emuterra-ui` names it, unlike [`TAB_SCROLL_REPEAT_MS`],
/// which `crates/emuterra-ui/tests/tab_scroll.rs` reads to schedule its ticks. A public
/// constant with no outside reader is surface that has to be kept for good, so this one
/// stops at the crate's edge until a caller outside it needs it.
pub(crate) const TILE_PAGE_REPEAT_MS: u64 = TAB_SCROLL_REPEAT_MS;
impl TerminalApp {
    /// Whether the **grid of tiles** is what the window is showing.
    pub fn in_tiles(&self) -> bool {
        self.view.in_tiles()
    }

    /// Whether the grid is showing and was entered through *MultiExec*.
    pub fn multi_exec(&self) -> bool {
        self.view.tiles().is_some_and(|tiles| tiles.multi)
    }

    /// The grid's preset, when tiles are showing.
    pub fn tile_layout(&self) -> Option<TileLayout> {
        self.view.tiles().map(|tiles| tiles.layout)
    }

    /// The page the grid is on, clamped to one that exists, when tiles are
    /// showing.
    pub fn tile_page(&self) -> Option<usize> {
        self.view
            .tiles()
            .map(|tiles| tiles.clamped_page(self.tabs.len()))
    }

    /// How many pages the grid has, when tiles are showing.
    pub fn tile_pages(&self) -> Option<usize> {
        self.view.tiles().map(|tiles| tiles.pages(self.tabs.len()))
    }

    /// The **session tabs on the page the grid is showing**, in order.
    pub fn tile_page_tabs(&self) -> Vec<usize> {
        self.view
            .tiles()
            .map(|tiles| tiles.page_tabs(self.tabs.len()))
            .unwrap_or_default()
    }

    /// Opens the **tile view** with `layout`, without MultiExec.
    ///
    /// The plain tile view leaves the broadcast **off** when it is entered from
    /// the ordinary window: tiles show one tile's keystrokes until
    /// `Ctrl+Shift+B` says otherwise. The broadcast's previous state is
    /// remembered and comes back when the grid is left.
    ///
    /// Choosing another preset **while** the grid is showing keeps everything
    /// else — the page is clamped, the selection is untouched, and a broadcast
    /// the person turned on stays on.
    pub fn open_tiles(&mut self, layout: TileLayout) -> bool {
        let entering = !self.view.in_tiles();
        if let Some(tiles) = self.view.tiles_mut() {
            let tabs = self.tabs.len();
            tiles.layout = layout;
            tiles.page = tiles.page.min(tiles.pages(tabs) - 1);
        } else {
            let previous = std::mem::replace(&mut self.view, ViewMode::Normal);
            let mut tiles = TileView::new(layout, previous);
            tiles.previous_broadcast = self.broadcast;
            tiles.previous_selection = self.broadcast_tabs.clone();
            // The grid opens on the page the tab being looked at is on, so
            // entering it never hides the session in front of the person.
            let active = self.active_session_tab().unwrap_or(0);
            tiles.page = tiles.page_of(active);
            self.view = ViewMode::Tiles(tiles);
            self.broadcast = false;
        }
        self.note = if entering {
            tr!("status.tile-view-on", "label" => &layout.label())
        } else {
            tr!("status.tile-view-label", "label" => &layout.label())
        };
        self.view_changed();
        true
    }
}
impl TerminalApp {
    /// Leaves the grid, restoring the view it came from.
    ///
    /// MultiExec's own broadcast ends; a plain tile view restores the broadcast
    /// it found. The **selection is kept** in both cases — the checkboxes are
    /// the tab strip's dots and the tab menu's tick, and a person who excluded a
    /// session meant it to stay excluded.
    pub fn close_tiles(&mut self) -> bool {
        let Some(tiles) = self.view.tiles() else {
            return false;
        };
        let multi = tiles.multi;
        let previous = (*tiles.previous).clone();
        let previous_broadcast = tiles.previous_broadcast;
        self.view = previous;
        if multi {
            self.broadcast = false;
        } else {
            self.broadcast = previous_broadcast;
        }
        self.tile_page_hold = None;
        self.note = if multi {
            tr!("status.multi-exec-off")
        } else {
            tr!("status.tile-view-off")
        };
        self.view_changed();
        true
    }

    /// Gives the keyboard to the **tile** of session tab `tab`, and keeps the
    /// grid showing. Whether anything changed.
    ///
    /// A tile is the tab's focused pane, so this is a **tab** focus and not a
    /// pane one: the tab's own split layout is untouched, and its focused pane is
    /// the one the tile already drew.
    pub fn focus_tile(&mut self, tab: usize) -> bool {
        if !self.view.in_tiles() || tab >= self.tabs.len() {
            return false;
        }
        let strip = crate::tabs::tab_of_session(self.home_tab(), tab);
        if self.active_tab == strip {
            return false;
        }
        self.active_tab = strip;
        if self.tab_cursor.is_some() {
            self.tab_cursor = Some(strip);
        }
        self.request_redraw();
        true
    }

    /// Moves the grid to the page the **active tab** is on.
    ///
    /// Called when the active tab changes by a door that is not a tile click
    /// (`Ctrl+Tab`, a close, a session that finished), so the grid never shows a
    /// page whose tiles are not the tab the keyboard is in. Whether the page
    /// moved.
    pub(super) fn follow_active_tile_page(&mut self) -> bool {
        let Some(tab) = self.active_session_tab() else {
            return false;
        };
        let Some(view) = self.view.tiles_mut() else {
            return false;
        };
        let page = view.page_of(tab);
        if page == view.page {
            return false;
        }
        view.page = page;
        self.request_redraw();
        true
    }

    /// Closes the tab a tile shows — through the tab's own close, so the "a tab
    /// goes with its last pane" rule is the one every other close follows.
    pub fn close_tile(&mut self, tab: usize) {
        if tab >= self.tabs.len() {
            return;
        }
        let strip = crate::tabs::tab_of_session(self.home_tab(), tab);
        self.close_tab(strip);
    }

    /// Moves the grid to `page`, clamped. Whether it moved.
    pub fn set_tile_page(&mut self, page: usize) -> bool {
        let tabs = self.tabs.len();
        let Some(tiles) = self.view.tiles_mut() else {
            return false;
        };
        let next = page.min(tiles.pages(tabs) - 1);
        if next == tiles.page {
            return false;
        }
        tiles.page = next;
        self.request_redraw();
        true
    }

    /// Moves the grid's page by `steps`, clamped — the one function behind the
    /// wheel, the two page arrows and (through the tick) a held arrow.
    pub fn page_tiles_by(&mut self, steps: i32) -> bool {
        if steps == 0 || !self.view.in_tiles() {
            return false;
        }
        let tabs = self.tabs.len();
        let Some(tiles) = self.view.tiles() else {
            return false;
        };
        let current = tiles.clamped_page(tabs) as i64;
        let max = tiles.pages(tabs) as i64 - 1;
        let next = (current + i64::from(steps)).clamp(0, max);
        if next == current {
            return false;
        }
        if let Some(tiles) = self.view.tiles_mut() {
            tiles.page = next as usize;
        }
        self.request_redraw();
        true
    }

    /// A press on one of the grid's **page arrows** — the tab strip's gesture:
    /// one page now, and a held press repeating through the tick.
    pub(super) fn press_tile_page_arrow(&mut self, direction: i32) {
        self.page_tiles_by(direction);
        self.tile_page_hold = Some(TabScrollHold {
            direction,
            next: std::time::Instant::now() + std::time::Duration::from_millis(TILE_PAGE_REPEAT_MS),
        });
    }

    /// The next step of a held page arrow, if one is due.
    pub(super) fn tick_tile_page_hold(&mut self, now: std::time::Instant) -> bool {
        let Some(hold) = self.tile_page_hold.as_ref() else {
            return false;
        };
        if now < hold.next {
            return false;
        }
        let direction = hold.direction;
        if !self.page_tiles_by(direction) {
            // The grid is at an end: a repeat that cannot move is a timer that
            // wakes the window for nothing, so the hold ends here.
            self.tile_page_hold = None;
            return false;
        }
        if let Some(hold) = self.tile_page_hold.as_mut() {
            hold.next = now + std::time::Duration::from_millis(TILE_PAGE_REPEAT_MS);
        }
        true
    }
}
impl TerminalApp {
    /// The **tile** panes of the selected tabs, in strip order.
    ///
    /// One per tab — the tab's focused pane, which is the pane its tile draws —
    /// because the grid shows one session per tab and a keystroke in MultiExec
    /// must reach exactly the tiles a person sees. Every selected tab counts,
    /// including the tabs on another page: paging must not take a session out of
    /// the broadcast.
    pub fn tile_target_panes(&self) -> Vec<usize> {
        self.broadcast_tabs
            .iter()
            .filter_map(|tab| self.tabs.get(*tab))
            .filter_map(|tab| self.pane_index_of(tab.focused))
            .collect()
    }
}
impl TerminalApp {
    /// The **grid as the painter reads it**, or `None` in the ordinary window.
    ///
    /// The titles are the tab strip's own derivation (the focused pane's title
    /// plus a `+N` for the panes behind it), because a tile is a tab and a tile
    /// header that named a session differently from the tab would be two names
    /// for one thing.
    pub fn tiles_view(&self) -> Option<crate::tile_view::TilesView> {
        let view = self.view.tiles()?;
        let tabs = self.tabs.len();
        let active = self.active_session_tab();
        let tiles = view
            .page_tabs(tabs)
            .into_iter()
            .filter_map(|index| {
                let tab = self.tabs.get(index)?;
                let pane = self.panes.iter().find(|p| p.id == tab.focused);
                let mut title = pane.map(|p| p.tab.title.clone()).unwrap_or_default();
                // The first tab carries the product's name; a tile
                // of a local shell says what it is.
                if is_default_local_title(&title)
                    && pane.is_some_and(|p| {
                        matches!(p.origin, emuterra_session::layout::PaneOrigin::Local { .. })
                    })
                {
                    title = tr!("pane.local").to_string();
                }
                let others = tab.pane_count().saturating_sub(1);
                let title = if others > 0 {
                    format!("{title} +{others}")
                } else {
                    title
                };
                Some(crate::tile_view::TileTab {
                    tab: index,
                    title,
                    selected: self.broadcast_tabs.contains(&index),
                    active: active == Some(index),
                })
            })
            .collect();
        Some(crate::tile_view::TilesView {
            layout: view.layout,
            page: view.clamped_page(tabs),
            pages: view.pages(tabs),
            multi: view.multi,
            tabs: tiles,
        })
    }
}
