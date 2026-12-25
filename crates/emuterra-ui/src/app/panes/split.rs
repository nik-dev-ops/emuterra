use super::*;

/// A program's **name** — its file name without the extension.
///
/// `powershell.exe`, `C:\Windows\System32\cmd.exe` and `/bin/bash` are
/// `powershell`, `cmd` and `bash`: the header names the shell, not the path it
/// was started from. An empty answer is `None`, so the caller falls back to the
/// catalogue's own word for a local pane.
fn program_name(program: &std::ffi::OsStr) -> Option<String> {
    let stem = std::path::Path::new(program).file_stem()?;
    let name = stem.to_string_lossy().trim().to_string();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

impl TerminalApp {
    // -----------------------------------------------------------------------
    // Split panes
    // -----------------------------------------------------------------------

    /// Cuts the active pane in two and opens a **local** shell beside it.
    ///
    /// Returns whether the cut happened. `false` with the reason in
    /// [`Self::note`] is the **refused** case, and it is a refusal rather than an
    /// error: a 24-column pane cannot be cut into two readable halves, and the
    /// person who asked needs to know whether to widen the window or lower
    /// `ui.split_min_cols`.
    ///
    /// ## The new pane is a **local shell**, never a second SSH connection
    ///
    /// A split of an ssh pane now opens a placeholder for a new session to the **same host**
    /// (the person dials it with Connect), and the split menu's *Same host* / *Local shell*
    /// rows choose which; a local pane is always a local shell. The text below is the original
    /// L6 reasoning, kept for the local case.
    ///
    /// "Each new pane starts a **local shell** — a split of a remote session cannot invent a
    /// second SSH connection without asking." Two reasons and one rule: an SSH handshake takes
    /// seconds and would leave the window showing half a prompt for all of it, and a connection
    /// the person did not ask for is a connection to a machine they may not have credentials
    /// for on this window. So the pane is [`crate::session::Session::spawn`] and the connector
    /// is never consulted — which is what
    /// `splitting_opens_a_local_shell_and_never_invents_a_remote_one` proves by installing a
    /// connector that panics.
    ///
    /// ## The new pane goes **into the same tab**, and is active
    ///
    /// The new pane takes the **second** half of the cut and the pane that was cut keeps the
    /// first — so the pane that asked for the split does not change size. Active because the
    /// person asked for the new half to see it.
    ///
    /// ## **Either** half may be cut again
    ///
    /// That is what the tree buys over the old chain: a cut inside the left half and a cut
    /// inside the right half are two cuts, and neither has to be "the second half of the cut
    /// above it".
    pub fn split_pane(&mut self, axis: crate::split::SplitAxis) -> bool {
        // The picker's choice is for **this** cut only: taken first, so an early
        // return cannot leave it to the next split.
        let bookmark = self.split_bookmark.take();
        let Some(active) = self.active_pane_index() else {
            self.note = tr!("status.home-no-pane");
            return false;
        };
        let Some(tab_index) = self.active_session_tab() else {
            self.note = tr!("status.home-no-pane");
            return false;
        };
        // The pane's grid has to be **current** before it is cut. `split_cells` works
        // in cells, and a grid left over from before the last cut would hand the new
        // pane twice the cells its rectangle holds, and repeated cuts would be refused
        // because the stale grid had run out of columns.
        //
        // `apply_size` is what a real window already does every frame, so this is not
        // extra work in a window; the `size == (0, 0)` guard is the state a window with
        // no frame drawn yet is in, where the session's own size is the only answer.
        let size = self.size_now();
        if size != (0, 0) {
            self.apply_size(size);
        }
        let grid = self.panes[active].session.terminal().grid();
        let existing = (grid.cols(), grid.rows());
        let (min_cols, min_rows) = self.split_minimums();
        let Some((_, new_grid)) = crate::split::split_size(existing, axis, min_cols, min_rows)
        else {
            self.note = crate::split::refusal(existing, axis, min_cols, min_rows);
            return false;
        };
        // A split **to a bookmark** resolves its target before the cut,
        // so a name that cannot be resolved leaves the tree as it was.
        let bookmark_target = match bookmark {
            Some(name) => match self.target_for(&name) {
                Ok(target) => Some((name, target)),
                Err(e) => {
                    self.note = e;
                    return false;
                }
            },
            None => None,
        };
        // The new pane's **identity**, and the tree's answer to "where does it go":
        // the **second** half of the cut, with the pane that was cut keeping the
        // first. The cut is made **before** the shell is started, so a shell that
        // does not start leaves the tree as it was.
        let id = self.pane_ids.allocate();
        let cut = self.tabs[tab_index]
            .tree
            .split_leaf(self.panes[active].id, axis, id);
        if !cut {
            // The tree refused the cut: the pane is not in the tab's tree, or the
            // new pane already is. The pane that would have gone in is not
            // created, and nothing on screen moves.
            self.note = tr!("status.pane-not-cuttable");
            return false;
        }
        // A split of an ssh pane opens a new session to the **same host** and
        // the tab keeps its title. The new pane is a placeholder that the window's own
        // connect path fills.
        if bookmark_target.is_some() || (self.panes[active].origin.is_host() && !self.split_local) {
            let (origin, target) = match &bookmark_target {
                Some((name, target)) => (
                    emuterra_session::layout::PaneOrigin::host(name.clone()),
                    Some(target.clone()),
                ),
                None => (
                    self.panes[active].origin.clone(),
                    self.panes[active].target.clone(),
                ),
            };
            let title = self.panes[active].tab.title.clone();
            let name = origin.host_name().unwrap_or_default().to_string();
            let sentence = emuterra_session::tr!("layout.placeholder", "host" => name.as_str());
            let mut session = Session::placeholder(new_grid.0, new_grid.1);
            let button = Self::write_pane_button(
                &mut session,
                format!("\r\n  {sentence}"),
                tr!("session.connect-button"),
                PaneButtonStyle::of(&self.chrome, true),
            );
            let mut pane = Pane::new(id, session, title, None, origin);
            pane.tab.connected = false;
            pane.tab.kind = crate::chrome::SessionKind::Remote;
            pane.target = target;
            pane.retry_button = button;
            self.panes.push(pane);
            self.tabs[tab_index].focused = id;
            if size != (0, 0) {
                self.apply_size(size);
            } else {
                self.applied = Vec::new();
            }
            let index = self.panes.len() - 1;
            self.connect_placeholder(index);
            self.note_layout_change();
            self.request_redraw();
            return true;
        }
        match crate::session::Session::spawn_with_plan(
            &self.local_shell_plan,
            new_grid.0,
            new_grid.1,
            self.terminal_config.clone(),
        ) {
            Ok(session) => {
                let mut session = session;
                session
                    .terminal_mut()
                    .set_output_scroll(self.scroll_on_output);
                let title = self.panes[active].tab.title.clone();
                self.panes.push(Pane::new(
                    id,
                    session,
                    title,
                    None,
                    emuterra_session::layout::PaneOrigin::Local { program: None },
                ));
                self.tabs[tab_index].focused = id;
                // The **cut** is a change of the panes' sizes, so the programs
                // are told now: the pane that was cut keeps the **first** half
                // and the new one the second, and neither of them is at the
                // size it was before the cut.
                if size != (0, 0) {
                    self.apply_size(size);
                } else {
                    // No window yet: there is no grid to apply, and the stale
                    // one must not be believed to be current.
                    self.applied = Vec::new();
                }
                self.note_layout_change();
                self.request_redraw();
                true
            }
            Err(e) => {
                // The cut is **not** made, so the existing pane keeps its rectangle
                // rather than being left with a divider to a pane that is not there:
                // the tree's new leaf goes, and the space goes back to its sibling.
                self.tabs[tab_index].tree.close_leaf(id);
                self.note = tr!("status.local-shell-failed", "e" => &e.to_string());
                false
            }
        }
    }

    /// The two halves' minima, out of the chrome config the caller resolved.
    pub fn split_minimums(&self) -> (u16, u16) {
        (self.chrome.split_min_cols, self.chrome.split_min_rows)
    }
}
impl TerminalApp {
    // ── The panes of the active tab ─────
    //
    // The **focus cycle**, the **swap**, the **quad** and *Split Here*. Four
    // operations, and they are all about **the panes of the tab that is
    // showing** — not the tabs, and not the panes of a tab behind it.

    /// The terminal band the panes of the active tab are drawn in.
    ///
    /// The **band** and not the window's size, because the reading order and
    /// the swap are both about the rectangles the panes are drawn in.
    pub(crate) fn terminal_band(&self) -> chrome::Band {
        self.layout_for(self.size_now()).terminal
    }

    /// The **reading order** of the active tab's panes.
    ///
    /// Top to bottom, left to right — the order a person reads the screen in,
    /// and **not** the tree's own order: a tree is a shape and a screen is a
    /// picture, and the two orders differ as soon as the tree is cut in the
    /// other half.
    pub(crate) fn reading_order(&self) -> Vec<crate::pane_tree::PaneId> {
        let Some(index) = self.active_session_tab() else {
            return Vec::new();
        };
        let Some(tab) = self.tabs.get(index) else {
            return Vec::new();
        };
        tab.tree.leaves_in_reading_order(self.terminal_band())
    }

    /// Moves the focus to the **next** pane of the active tab, in reading order.
    pub fn next_pane(&mut self) -> bool {
        self.cycle_pane(true)
    }

    /// Moves the focus to the **previous** pane of the active tab, in reading
    /// order.
    pub fn prev_pane(&mut self) -> bool {
        self.cycle_pane(false)
    }

    /// Moves the focus along the active tab's panes, and reports whether it
    /// moved.
    ///
    /// ## The **reading order**, and not the tree's
    ///
    /// "Leaves in **reading order** (top-to-bottom, left-to-right by rectangle,
    /// not by tree order — a person reads the screen, not the tree)". The
    /// tree's `next` and `prev` answer that question themselves, and this is
    /// the one door the window uses.
    ///
    /// ## The cycle **wraps round**
    ///
    /// The tree's `next` wraps, and a cycle that stopped at the end of the
    /// screen would be a cycle a person has to watch to use. A tab with **one**
    /// pane has no cycle: the focus stays where it is and nothing is drawn.
    pub fn cycle_pane(&mut self, forward: bool) -> bool {
        let Some(tab_index) = self.active_session_tab() else {
            return false;
        };
        let band = self.terminal_band();
        let Some(tab) = self.tabs.get(tab_index) else {
            return false;
        };
        let focused = tab.focused;
        let next = if forward {
            tab.tree.next(focused, band)
        } else {
            tab.tree.prev(focused, band)
        };
        let Some(next) = next else {
            return false;
        };
        if next == focused {
            return false;
        }
        if let Some(tab) = self.tabs.get_mut(tab_index) {
            tab.focused = next;
        }
        self.request_redraw();
        true
    }

    /// Exchanges the focused pane with its neighbour, and reports whether it did.
    ///
    /// ## The **session** moves and the rectangle does not
    ///
    /// The tree does it by exchanging the two **identities** at the two leaves —
    /// so the pane that had the focus moves to its neighbour's rectangle, and the
    /// cut (and its ratio) stays exactly where it was.
    ///
    /// ## The applied grids travel with the panes
    ///
    /// The window's `applied` list is the size **each pane's program** is at,
    /// and the program's size belongs to the pane and not to the rectangle it
    /// is drawn in. So the two entries are exchanged with the panes — otherwise
    /// the pane that moved would be told the size of the rectangle it left.
    pub fn swap_pane(&mut self, forward: bool) -> bool {
        let Some(tab_index) = self.active_session_tab() else {
            return false;
        };
        let band = self.terminal_band();
        let (focused, neighbour) = {
            let Some(tab) = self.tabs.get(tab_index) else {
                return false;
            };
            let order = self.reading_order();
            let Some(i) = order.iter().position(|p| *p == tab.focused) else {
                return false;
            };
            let j = if forward {
                (i + 1) % order.len()
            } else {
                (i + order.len() - 1) % order.len()
            };
            if i == j {
                return false;
            }
            (tab.focused, order[j])
        };
        let Some(tab) = self.tabs.get_mut(tab_index) else {
            return false;
        };
        if !tab.tree.swap(focused, forward, band) {
            return false;
        }
        let (a, b) = (self.pane_index_of(focused), self.pane_index_of(neighbour));
        if let (Some(a), Some(b)) = (a, b) {
            if a < self.applied.len() && b < self.applied.len() {
                self.applied.swap(a, b);
            }
        }
        self.request_redraw();
        true
    }

    /// Turns the focused pane into **four** panes.
    ///
    /// ## The cut is made **before** the shells are started
    ///
    /// For the reason [`Self::split_pane`] gives: a shell that does not start
    /// must leave the tree as it was, and the only way to undo a cut is to
    /// close the leaves that were cut in.
    ///
    /// ## The three new panes are **local shells**
    ///
    /// For the reason [`Self::split_pane`] gives: a split of a remote session
    /// cannot invent a second SSH connection without asking.
    pub fn split_into_four(&mut self) -> bool {
        let Some(active) = self.active_pane_index() else {
            self.note = tr!("status.home-no-pane");
            return false;
        };
        let Some(tab_index) = self.active_session_tab() else {
            self.note = tr!("status.home-no-pane");
            return false;
        };
        let id = self.panes[active].id;
        let new_ids = [
            self.pane_ids.allocate(),
            self.pane_ids.allocate(),
            self.pane_ids.allocate(),
        ];
        // The grid each **quadrant** will have, and the minima: a pane that is
        // too small to hold four is refused **before** anything is cut, so the
        // tree is never left with a quadrant nobody can use.
        let band = self.terminal_band();
        let rect = self
            .tabs
            .get(tab_index)
            .and_then(|tab| tab.tree.rects(band).into_iter().find(|(p, _)| *p == id))
            .map(|(_, rect)| rect);
        let (min_cols, min_rows) = self.split_minimums();
        let grid = match rect {
            // A rectangle of **no** size is the rectangle of a window that has
            // no frame yet — the band is empty and every rectangle in it is
            // empty. It is the same case as no rectangle at all.
            Some(rect) if rect.w > 0.0 && rect.h > 0.0 => {
                let quarter = (
                    (rect.w.max(0.0) / 2.0) as u32,
                    (rect.h.max(0.0) / 2.0) as u32,
                );
                self.grid_of_pixels(quarter.0, quarter.1)
            }
            // **No window yet**: the band is empty, and there is no rectangle to
            // halve — so the pane's **own grid** is the answer, halved. It is
            // the same rule `split_pane` follows (the session's own size is
            // the only answer when no frame has been drawn), and it is what
            // lets a window that has no display yet cut a quad at all.
            _ => {
                let grid = self.panes[active].session.terminal().grid();
                ((grid.cols() / 2).max(1), (grid.rows() / 2).max(1))
            }
        };
        if grid.0 < min_cols || grid.1 < min_rows {
            self.note = tr!("status.pane-too-small", "cols" => &grid.0.to_string(), "rows" => &grid.1.to_string(), "min_cols" => &min_cols.to_string(), "min_rows" => &min_rows.to_string());
            return false;
        }
        let cut = self.tabs[tab_index].tree.quad(id, new_ids);
        if !cut {
            self.note = tr!("status.pane-not-cuttable");
            return false;
        }
        let mut sessions = Vec::new();
        for _ in new_ids {
            match crate::session::Session::spawn_with_plan(
                &self.local_shell_plan,
                grid.0,
                grid.1,
                self.terminal_config.clone(),
            ) {
                Ok(session) => {
                    let mut session = session;
                    session
                        .terminal_mut()
                        .set_output_scroll(self.scroll_on_output);
                    sessions.push(session);
                }
                Err(e) => {
                    // The cut is **not** made: the three leaves go, and the pane
                    // that was cut takes their place again.
                    for new in new_ids {
                        self.tabs[tab_index].tree.close_leaf(new);
                    }
                    self.note = tr!("status.local-shell-failed", "e" => &e.to_string());
                    return false;
                }
            }
        }
        for (new, session) in new_ids.into_iter().zip(sessions) {
            self.panes.push(Pane::new(
                new,
                session,
                tr!("pane.local").to_string(),
                None,
                emuterra_session::layout::PaneOrigin::Local { program: None },
            ));
        }
        // The four panes are **four** sizes now, and the programs are told.
        let size = self.size_now();
        if size != (0, 0) {
            self.apply_size(size);
        } else {
            self.applied = Vec::new();
        }
        // The layout file: the quad is a change of the shape.
        self.note_layout_change();
        self.request_redraw();
        true
    }

    /// *Split Here* — cuts the pane under the pointer along its **longer** side.
    ///
    /// ## Which pane
    ///
    /// The one the menu was opened on — the pointer's own pane — and not the
    /// focused one: a person who right-clicks a pane means that pane.
    ///
    /// ## Which way
    ///
    /// The pane is cut **across its longer dimension**: a pane that is wider
    /// than it is tall is cut side by side, and a pane that is taller than it
    /// is wide is cut one above the other. The cut is therefore always the one
    /// that gives two usable halves, and never the one that gives two slivers.
    pub fn split_here(&mut self) -> bool {
        let pane = self.context_split_pane.or_else(|| self.active_pane_index());
        let Some(pane) = pane else {
            self.note = tr!("status.no-pane-to-split");
            return false;
        };
        let size = self.size_now();
        let Some(rect) = self
            .pane_bands(size)
            .into_iter()
            .find(|(p, _)| *p == pane)
            .map(|(_, rect)| rect)
        else {
            self.note = tr!("status.no-pane-to-split");
            return false;
        };
        let axis = if rect.w >= rect.h {
            crate::split::SplitAxis::Vertical
        } else {
            crate::split::SplitAxis::Horizontal
        };
        // The pane the pointer is on becomes the focused one, so the cut is
        // made in the pane the person aimed at.
        self.focus_pane(pane);
        self.split_pane(axis)
    }

    /// The grid a rectangle of pixels holds.
    pub(crate) fn grid_of_pixels(&self, width: u32, height: u32) -> (u16, u16) {
        grid_size(width, height, &self.metrics)
    }

    /// The cell size, in pixels — what a minimum in columns or rows is turned into.
    pub fn cell_size(&self) -> (f32, f32) {
        (
            self.metrics.cell_width.max(1.0),
            self.metrics.cell_height.max(1.0),
        )
    }

    /// How many cuts exist, across every tab.
    ///
    /// The number a test asks when it wants to know whether a cut was left behind,
    /// and it is **every** tab rather than the active one because a refused split
    /// must leave nothing anywhere — a divider on a tab nobody is looking at is
    /// still a pane that is missing its partner.
    pub fn split_count(&self) -> usize {
        self.tabs.iter().map(|tab| tab.tree.cut_count()).sum()
    }

    /// Every pane **on the screen**, in drawing order, with the tab and the tile
    /// it belongs to.
    ///
    /// ## Normal: the active tab's tree
    ///
    /// The active tab's `tree.rects(band)`, filtered to panes this window
    /// actually holds. One pane, one rectangle, and the unsplit answer is the
    /// whole terminal band — so every caller that used to ask
    /// [`crate::chrome::Layout::terminal`] asks this instead, and a cut is the
    /// only thing that can change it.
    ///
    /// ## Tiles: one band per tab of the page
    ///
    /// The tabs of the current page, one [`crate::tile_view::tile_cells`] band
    /// each, and each band's pane is that tab's **focused** pane — a tile is a
    /// tab's one session, and the tab's own split layout comes back when the
    /// grid is left.
    ///
    /// ## Why the **tree** and not a chain
    ///
    /// Because a tab is a tree of panes, and the tree answers "where is this
    /// pane drawn" in one call ([`crate::pane_tree::PaneNode::rects`]).
    pub fn visible_panes(&self, size: (u32, u32)) -> Vec<VisiblePane> {
        let l = self.layout_for(size);
        match &self.view {
            ViewMode::Normal => {
                let Some(index) = self.active_session_tab() else {
                    return Vec::new();
                };
                let Some(tab) = self.tabs.get(index) else {
                    return Vec::new();
                };
                tab.tree
                    .rects(l.terminal)
                    .into_iter()
                    .filter_map(|(id, band)| {
                        self.pane_index_of(id).map(|pane| VisiblePane {
                            tab: index,
                            pane,
                            band,
                            tile: None,
                        })
                    })
                    .collect()
            }
            ViewMode::Tiles(tiles) => {
                let page = tiles.page_tabs(self.tabs.len());
                tile_view::tile_cells(l.terminal, tiles.layout, &page)
                    .into_iter()
                    .filter_map(|cell| {
                        let tab = self.tabs.get(cell.tab)?;
                        let pane = self.pane_index_of(tab.focused)?;
                        Some(VisiblePane {
                            tab: cell.tab,
                            pane,
                            band: cell.body,
                            tile: Some(cell.slot),
                        })
                    })
                    .collect()
            }
        }
    }

    /// The rectangle each visible pane's **grid** is drawn in — its band, inset
    /// by `terminal.padding_px` when the pane is one of several.
    ///
    /// `visible_panes` is the list; this is the one rule that turns a band into
    /// the rectangle the cells start at. It is here and not in two callers
    /// because the drawer, the pointer's target and the PTY's size must agree to
    /// the pixel: a grid drawn at the padded rectangle and clicked at the bare
    /// one puts every character one padding to the right of the one clicked.
    pub(crate) fn pane_inner(&self, vp: &VisiblePane, l: &Layout, count: usize) -> chrome::Band {
        let pad = self.chrome.terminal_padding.max(0.0);
        // A tile is always inset: it is one of several by construction, and one
        // tile of a single-cell grid must not keep the pane's full-bleed margin
        // or its cells would start at the very edge of the header drawn above.
        let inner = if vp.tile.is_some() || count > 1 {
            crate::split::grid_band(vp.band, pad)
        } else {
            l.terminal
        };
        // The **identity header**: a tab of several panes gives each one a
        // strip above its cells, and the strip's height comes out of the grid's
        // own rectangle — so the cells, the pointer's target and the PTY's size
        // all agree that the grid starts below the header. A tile is a tab's
        // one session and has no header.
        if vp.tile.is_none() && self.pane_headers_shown() {
            let header = self.pane_header_height();
            chrome::Band::at(
                inner.x,
                inner.y + header,
                inner.w,
                (inner.h - header).max(0.0),
            )
        } else {
            inner
        }
    }

    /// The height of a pane's **identity header**, in pixels.
    ///
    /// One row of the grid: the height comes from the **grid metrics** and not
    /// from a chrome setting, so the rows a split pane loses are exactly the rows
    /// the header takes — `rows(band) - 1` — and the number is the same one the
    /// PTY is resized to.
    pub fn pane_header_height(&self) -> f32 {
        self.metrics.cell_height.max(1.0)
    }

    /// Whether the panes on the screen carry identity headers.
    ///
    /// **More than one pane in the tab**, and not the tile view: a tile is a tab's
    /// focused session and the tab's own split layout is untouched behind the
    /// grid, so a header there would name a pane the tile is not showing.
    pub(crate) fn pane_headers_shown(&self) -> bool {
        if self.in_tiles() {
            return false;
        }
        let Some(index) = self.active_session_tab() else {
            return false;
        };
        self.tabs
            .get(index)
            .is_some_and(|tab| tab.tree.leaves().len() > 1)
    }

    /// The name of the **shell** a local pane runs — the program's file name.
    ///
    /// The configured shell, not the tab's title: a person may rename a tab, and
    /// the header says what the pane **is**. `powershell.exe` is `powershell`.
    pub fn local_shell_name(&self) -> String {
        program_name(&self.local_shell_plan.program).unwrap_or_else(|| tr!("pane.local"))
    }

    /// The identity header of every visible pane, in pane order.
    ///
    /// Empty for a single-pane tab and for the tile view — there is nothing to
    /// tell apart, and a header would take a row of the grid for nothing.
    ///
    /// The text is built **here**, once: the painter draws it verbatim and the
    /// accessibility tree names the pane with it, so the picture, the screen
    /// reader and the test read one string.
    pub fn pane_headers(&self, size: (u32, u32)) -> Vec<chrome::PaneHeader> {
        if !self.pane_headers_shown() {
            return Vec::new();
        }
        let l = self.layout_for(size);
        let panes = self.visible_panes(size);
        let count = panes.len();
        let header = self.pane_header_height();
        let active = self.active_pane_index();
        panes
            .iter()
            .filter_map(|vp| {
                let pane = self.panes.get(vp.pane)?;
                let grid = self.pane_inner(vp, &l, count);
                Some(chrome::PaneHeader {
                    pane: vp.pane,
                    band: chrome::Band::at(grid.x, grid.y - header, grid.w, header),
                    text: self.pane_header_text(vp.pane, Some(vp.pane) == active),
                    disconnected: !pane.tab.connected,
                })
            })
            .collect()
    }

    /// The words one pane's header carries.
    ///
    /// The **session's identity**: the alias and user a host was dialled with, the
    /// shell a local pane runs, the device a serial pane holds — never the tab's
    /// title, which a person may change. The active pane's mark is part of the
    /// text, and a pane that is not connected says so in words.
    pub(crate) fn pane_header_text(&self, index: usize, active: bool) -> String {
        let Some(pane) = self.panes.get(index) else {
            return String::new();
        };
        let origin = match &pane.origin {
            emuterra_session::layout::PaneOrigin::Host {
                name,
                user: Some(user),
                ..
            } => format!("{user}@{name}"),
            emuterra_session::layout::PaneOrigin::Host { name, .. } => name.clone(),
            emuterra_session::layout::PaneOrigin::Local { program } => program
                .as_deref()
                .and_then(|p| program_name(std::ffi::OsStr::new(p)))
                .unwrap_or_else(|| self.local_shell_name()),
        };
        // A **serial** pane has no alias: its identity is the tree row's label,
        // and the device's own port when the row was never named.
        let identity = if pane.tab.kind == chrome::SessionKind::Serial {
            pane.identity
                .clone()
                .or_else(|| pane.session.serial_status().map(|status| status.port))
                .unwrap_or(origin)
        } else {
            origin
        };
        let mut text = if active {
            format!("{}{identity}", chrome::ACTIVE_MARKER)
        } else {
            identity
        };
        if !pane.tab.connected {
            text.push_str(&format!(" \u{2014} {}", tr!("pane.disconnected")));
        }
        text
    }

    /// The rectangle each visible pane is drawn in, in pane order.
    ///
    /// The old name of [`Self::visible_panes`]'s bands, kept because the split
    /// tests and the clipping tests ask it by that name: `(pane, band)`.
    pub fn pane_bands(&self, size: (u32, u32)) -> Vec<(usize, chrome::Band)> {
        self.visible_panes(size)
            .into_iter()
            .map(|vp| (vp.pane, vp.band))
            .collect()
    }

    /// Every visible pane's cells and corner, clipped to that pane's own band.
    ///
    /// The drawer's one source of snapshots and origins, and **public** so the
    /// split-clipping tests can ask about the cells that are actually painted
    /// rather than about a copy of the arithmetic. See [`PaneDrawing`] for why
    /// the snapshot is clipped instead of a scissor being passed to the
    /// renderer.
    ///
    /// One pane keeps the whole terminal band, which is the origin
    /// [`crate::chrome::Layout::terminal`] already carries; a split insets each
    /// half by `terminal.padding_px` with [`crate::split::grid_band`]. That
    /// rectangle is also the one [`Self::pane_grids`] sizes the program to, so
    /// the grid fits its own band at rest and the clip only bites while a drag
    /// has not resized the program yet.
    pub fn pane_drawings(&self, size: (u32, u32)) -> Vec<PaneDrawing> {
        let panes = self.visible_panes(size);
        if panes.is_empty() {
            return Vec::new();
        }
        let l = self.layout_for(size);
        let cell = (self.metrics.cell_width, self.metrics.cell_height);
        panes
            .iter()
            .filter_map(|vp| {
                let p = self.panes.get(vp.pane)?;
                let inner = self.pane_inner(vp, &l, panes.len());
                // The frame the person **sees**: the live screen, or the frame
                // that is held while a program asks for synchronised output
                // (DEC mode `2026`). A program that redraws the whole screen
                // writes it in pieces, and a window that showed every piece
                // would flicker.
                let snapshot = p.session.terminal().presented_snapshot();
                Some(PaneDrawing {
                    pane: vp.pane,
                    snapshot: clip_snapshot_to_band(&snapshot, inner, cell),
                    at: (inner.x, inner.y),
                })
            })
            .collect()
    }

    /// The dividers of the visible panes, in the form the chrome and the hit map take.
    ///
    /// `pane` is the **window's** pane index of the pane that **owns** the cut — the
    /// first pane of its first half — because that is what `Hit::PaneDivider`'s value
    /// means and what a drag needs to find its cut again.
    pub fn split_dividers(&self, size: (u32, u32)) -> Vec<chrome::PaneDivider> {
        // A tile is a tab's focused pane and has no cuts of its own: the tab's
        // split layout is untouched behind the grid and comes back when the grid
        // is left, so a divider drawn over a tile would belong to a cut that is
        // not on the screen.
        if self.in_tiles() {
            return Vec::new();
        }
        let band = self.layout_for(size).terminal;
        let Some(index) = self.active_session_tab() else {
            return Vec::new();
        };
        let Some(tab) = self.tabs.get(index) else {
            return Vec::new();
        };
        tab.tree
            .dividers(band)
            .into_iter()
            .filter_map(|d| {
                let owner = tab.tree.owner_of(&d.path)?;
                let pane = self.pane_index_of(owner)?;
                Some(chrome::PaneDivider {
                    pane,
                    axis: d.axis,
                    at: d.at,
                    band: d.hit_band(self.chrome.splitter_hit_px),
                })
            })
            .collect()
    }

    /// The ratio of the divider at `index`, for a press that is about to drag it.
    ///
    /// The press records the ratio **once**, and every motion of the gesture is
    /// measured from it; see [`Self::drag_start_ratio`]. `None` for an index the
    /// current frame has no divider for — a press can only come from the frame's
    /// own hit map, so this is a defensive answer rather than a path a person
    /// meets.
    pub(crate) fn divider_ratio(&self, index: usize) -> Option<f32> {
        let tab_index = self.active_session_tab()?;
        let band = self.layout_for(self.size_now()).terminal;
        let tab = self.tabs.get(tab_index)?;
        let divider = tab.tree.dividers(band).into_iter().nth(index)?;
        tab.tree.ratio_at(&divider.path)
    }

    /// Moves the divider at `index` to `to` (on the axis its own cut names), from
    /// `from`.
    ///
    /// **The whole of a divider drag**, and it is one call into
    /// [`crate::split::drag_ratio`]: the parent rectangle, the ratio the drag began
    /// at, the schema's minimum turned into pixels by the measured cell size and
    /// `ui.splitter_hit_px` are all it needs. A drag added to in two places therefore
    /// cannot be clamped in one of them.
    ///
    /// ## The divider is named by its **index**
    ///
    /// Because the window's hit map names a divider by its index in the list of
    /// dividers — and not by the pane that owns the cut: a tree's two cuts **can**
    /// share an owner (the left spine of `Split(Split(a, b), c)` has two cuts whose
    /// first halves are the same pane), and two targets that carry the same value
    /// are one target to a person.
    pub fn drag_divider_to(&mut self, index: usize, from: f32, to: f32) -> bool {
        let Some(tab_index) = self.active_session_tab() else {
            return false;
        };
        let band = self.layout_for(self.size_now()).terminal;
        let Some(tab) = self.tabs.get(tab_index) else {
            return false;
        };
        let Some(divider) = tab.tree.dividers(band).into_iter().nth(index) else {
            return false;
        };
        let Some(current) = tab.tree.ratio_at(&divider.path) else {
            return false;
        };
        // **The ratio the drag began at**: the pointer's travel is measured from
        // the press, so rebuilding the splitter from `current` re-applies every
        // earlier step and the divider runs away. A direct call with no press (the
        // older one-step tests, and a caller that names its own `from`) keeps the
        // current ratio, which is the meaning it always had.
        let start = self.drag_start_ratio.unwrap_or(current);
        let split = crate::split::Split::at_ratio(divider.axis, start);
        let (min_cols, min_rows) = self.split_minimums();
        let min_px = crate::split::minimum_px(split.axis, min_cols, min_rows, self.cell_size());
        let Some(ratio) = crate::split::drag_ratio(
            divider.parent,
            &split,
            from,
            to,
            min_px,
            self.chrome.splitter_hit_px,
        ) else {
            return false;
        };
        let moved = (ratio - current).abs() > f32::EPSILON;
        if moved {
            let Some(tab) = self.tabs.get_mut(tab_index) else {
                return false;
            };
            tab.tree.set_ratio(&divider, ratio);
            // **The applied grids are NOT cleared here.** They are the size
            // **each pane's program** is at, and the program is not resized
            // while the divider is being dragged: the divider moves under the
            // pointer and the programs are resized **once**, when the button is
            // released. Clearing the list here would make the window believe the
            // programs are at no size at all — and the scrollback's own
            // arithmetic reads that list.
            //
            // The **layout file**: the ratio is part of the shape, and the
            // debounce means the whole drag is **one** write.
            self.note_layout_change();
            self.request_redraw();
        }
        moved
    }

    /// Makes pane `index` the one the keyboard goes to — a click inside it.
    ///
    /// ## The pane's **tab** becomes the active one
    ///
    /// Because a pane belongs to a tab and a tab is what the strip shows: a click
    /// in a pane of a background tab brings that **tab** forward, and the pane
    /// itself becomes the tab's focused one.
    ///
    /// Refuses the Home tab, which owns no pane, rather than inventing one, for the
    /// reason [`Self::active_pane_index`] answers `Option`.
    pub fn focus_pane(&mut self, index: usize) -> bool {
        let Some(pane) = self.panes.get(index) else {
            return false;
        };
        let id = pane.id;
        let Some(tab_index) = self.session_tab_of_pane(index) else {
            return false;
        };
        let strip = crate::tabs::tab_of_session(self.home_tab(), tab_index);
        let already = strip == self.active_tab
            && self
                .tabs
                .get(tab_index)
                .is_some_and(|tab| tab.focused == id);
        if already {
            return false;
        }
        if let Some(tab) = self.tabs.get_mut(tab_index) {
            tab.focused = id;
        }
        self.active_tab = strip;
        self.applied = Vec::new();
        // Focusing a pane of a background tab brings that tab forward, and the
        // strip scrolls to it.
        self.scroll_active_tab_into_view();
        self.request_redraw();
        true
    }

    /// The pane whose rectangle contains `(x, y)`, or `None` when the point is not
    /// over one.
    ///
    /// **Over the terminal band and nothing else**: the chrome is not a pane, and a
    /// click on a toolbar button must not change which session has the keyboard. The
    /// caller asks this only after the hit map has said `Terminal`, which is also
    /// where a divider is caught — a click on a 6 px divider is a click on the edge,
    /// and the drag decides what it means.
    pub fn pane_at(&self, size: (u32, u32), x: f32, y: f32) -> Option<usize> {
        self.pane_bands(size)
            .into_iter()
            .find(|(_, b)| x >= b.x && x < b.x + b.w && y >= b.y && y < b.y + b.h)
            .map(|(pane, _)| pane)
    }

    /// Closes the tab at `index`, and reports whether any tab is left.
    ///
    /// ## Why `false` means "close the window"
    ///
    /// A window with no tabs has nothing to show and no way to get a tab back — the `+`
    /// button lives in the tab bar, which is drawn over the terminal area, and a
    /// terminal that is not there cannot be typed into.
    ///
    /// **Unless the Home tab is on**, and then it is not dead state at all: there is a
    /// start page behind the tab bar with a *Start local terminal* button on it, so a
    /// person who closes their last session gets a window they can carry on in rather
    /// than a closed one.
    /// `tests/panes.rs::closing_every_session_tab_leaves_home_and_ not_an_empty_window`
    /// is what holds it.
    ///
    /// ## Which tab becomes active
    ///
    /// **The one that took its place**, not "the next one along" and not "the last
    /// one". Closing tab 1 of 4 shows what was in tab 2, because that is the content
    /// that used to be to the right of the cross. `min(index, len-1)` produces
    /// exactly that for the active tab, and `index - 1` for one before it, which is
    /// the same content shifted left. A person who closes four tabs in a row should
    /// end up looking at the first one, not at an arbitrary survivor.
    ///
    /// The arithmetic lives in [`crate::tabs::active_after_close`], in **tab** space, so
    /// the Home floor and this rule are one function rather than two pieces of index
    /// arithmetic in the window.
    ///
    /// `index` is a **pane** index, not a tab index: `close_tab` is what converts.
    ///
    /// ## A tab goes with its **last** pane
    ///
    /// Because a tab is a **tree** of panes and a tab never shows an empty pane: closing
    /// the last pane of a tab closes the tab too, and the tab that took its place
    /// becomes the active one. What named a pane goes when the pane goes (CODE-A-2).
    ///
    /// The selection and the copy that waits for an answer name their pane by
    /// **identity**, so they survive a pane closing *above* them — the pane they
    /// belong to only moves down an index. A pane that is **gone** is another
    /// matter: its selection is not a selection of the pane that took its
    /// place, and a panel that asked about a copy of a pane that is gone has
    /// nothing left to answer.
    fn forget_what_named_the_pane(&mut self, id: crate::pane_tree::PaneId) {
        if self.selection_pane == Some(id) {
            self.selection = None;
            self.selection_pane = None;
        }
        if self
            .pending_copy
            .as_ref()
            .is_some_and(|pending| pending.pane == id)
        {
            self.pending_copy = None;
            self.close_modal();
        }
    }

    pub fn close_pane(&mut self, index: usize) -> bool {
        let home = self.home_tab();
        if index >= self.panes.len() {
            // Nothing was closed, so the window's fate is whatever it already was.
            return !self.panes.is_empty() || home;
        }
        let id = self.panes[index].id;
        let Some(tab_index) = self.session_tab_of_pane(index) else {
            return !self.panes.is_empty() || home;
        };
        self.forget_what_named_the_pane(id);
        // The **bookmark's** tunnels are the session's: they stop with
        // it.
        self.stop_bookmark_tunnels(id);
        // The SFTP worker owns this exact authenticated session channel. Its
        // cancel path must journal and clean up before the pane drops it.
        self.stop_queue_worker_for_owner(id);
        // The **forwards of the configuration** are the session's, and the
        // session is closed: they stop with it.
        self.stop_config_forwards(id);
        let before = self.tabs.len();
        // The pane leaves the tab's tree, and the **sibling** takes the cut's place:
        // the space the closed pane had is the sibling's, and the cut that made it
        // goes with it.
        let focus = self.tabs[tab_index].tree.close_leaf(id);
        let was_focused = self.tabs[tab_index].focused == id;
        let tab_closes = focus.is_none();
        if tab_closes {
            // The **last** pane of the tab: the tab goes with it.
            self.tabs.remove(tab_index);
        } else if was_focused {
            if let Some(focus) = focus {
                self.tabs[tab_index].focused = focus;
            }
        }
        let closed = self.panes.remove(index);
        self.release_credential_of(&closed);
        // The pane's grid and scrollback are freed **now**, and the allocator is told to give
        // the pages back.
        drop(closed);
        crate::mem_trim::trim();
        // The synchronised scrolling names its panes by **index**, and the panes
        // above the closed one shift down by one — so the model is told the pane
        // is gone, and a source above the closed pane is moved down with it. A
        // detached pane above it is forgotten for the same reason: the index it
        // was detached under names another pane now.
        self.scroll_sync.remove_pane(index);
        if let Some(source) = self.scroll_source {
            self.scroll_source = if source == index {
                None
            } else if source > index {
                Some(source - 1)
            } else {
                Some(source)
            };
        }
        // The closed pane's row cache goes with it, and so does every cache after
        // it — the panes above shift **down** by one, so keeping them would hand
        // pane `i + 1`'s rows to pane `i`. Called here rather than in the draw
        // loop because a closed pane's span for a text nobody will ever see is
        // not a thing anybody can notice later.
        self.forget_syntax_caches_above(self.panes.len());
        // The tab that is left is known now, so the strip can be recomputed: the
        // rule is in **tab** space and the tab that took the closed one's place is
        // what is showing.
        //
        // **Only when the tab went.** Closing one pane of a tab that holds others
        // closes **no** tab, and the tab that is showing does not move: the rule
        // is about a tab that took a **tab's** place, and there is no such tab.
        self.active_tab = if tab_closes {
            crate::tabs::active_after_close(home, before, self.pages(), self.active_tab, tab_index)
        } else {
            self.active_tab
        };
        // A tab that went leaves the broadcast's selection, and every tab behind
        // it shifts down (so the set names the same sessions); the strip then shows
        // the tab that took its place.
        if tab_closes {
            self.tab_closed(tab_index);
            self.scroll_active_tab_into_view();
            // The grid's page follows the tab that took the closed one's place,
            // so a close never leaves the grid showing a page with no focused
            // tile on it.
            self.follow_active_tile_page();
        }
        self.applied = Vec::new();
        // The layout file: a closed pane is a change of the shape, and the
        // file is due.
        self.note_layout_change();
        !self.panes.is_empty() || home
    }

    // ── The panes that move between windows ──

    /// The **identity** of the pane at `index` — the window's own numbering is
    /// its bookkeeping, and the identity is what a tree, a layout file and a
    /// **move** between two windows name a pane by.
    pub fn pane_id(&self, index: usize) -> Option<crate::pane_tree::PaneId> {
        self.panes.get(index).map(|pane| pane.id)
    }

    /// The pane the keyboard is in, by its **identity**.
    ///
    /// The identity and not the index: a pane names itself by its identity
    /// everywhere, and a pane on its way to another window is still the
    /// same pane.
    pub fn focused_pane_id(&self) -> Option<crate::pane_tree::PaneId> {
        let tab = self.tabs.get(self.active_session_tab()?)?;
        Some(tab.focused)
    }

    /// Take the pane out of this window — **the session moves with it**.
    ///
    /// ## The same rules as a close
    ///
    /// Because a pane that leaves is a pane that closed: the sibling takes
    /// the space, the tab goes with its last pane, and the window's own
    /// bookkeeping — the scroll sync's panes, the syntax caches, the applied
    /// sizes — is told that a pane is gone. Those rules are
    /// [`Self::close_pane`]'s and they are not written out twice here.
    ///
    /// ## What is **different**
    ///
    /// The pane is **returned**, and the session in it is the session that was
    /// running: the same transport, the same grid, the same scrollback.
    /// Nothing is respawned and no byte is copied.
    pub fn take_pane(&mut self, id: crate::pane_tree::PaneId) -> Option<Pane> {
        let index = self.pane_index_of(id)?;
        let tab_index = self.session_tab_of_pane(index)?;
        self.forget_what_named_the_pane(id);
        let home = self.home_tab();
        let before = self.tabs.len();
        // The pane leaves the tab's tree, and the **sibling** takes the cut's
        // place — the same rule a close follows.
        let focus = self.tabs[tab_index].tree.close_leaf(id);
        let was_focused = self.tabs[tab_index].focused == id;
        let tab_closes = focus.is_none();
        if tab_closes {
            // The **last** pane of the tab: the tab goes with it.
            self.tabs.remove(tab_index);
        } else if was_focused {
            if let Some(focus) = focus {
                self.tabs[tab_index].focused = focus;
            }
        }
        let pane = self.panes.remove(index);
        // The synchronised scrolling names its panes by **index**, and the
        // panes above the gone one shift down by one — the same bookkeeping a
        // close does.
        self.scroll_sync.remove_pane(index);
        if let Some(source) = self.scroll_source {
            self.scroll_source = if source == index {
                None
            } else if source > index {
                Some(source - 1)
            } else {
                Some(source)
            };
        }
        // The syntax caches are per pane, and the panes above shift down.
        self.forget_syntax_caches_above(self.panes.len());
        self.active_tab = if tab_closes {
            crate::tabs::active_after_close(home, before, self.pages(), self.active_tab, tab_index)
        } else {
            self.active_tab
        };
        // The tab that left leaves the broadcast's selection, and every tab
        // behind it shifts down; the strip shows the tab that took its place.
        if tab_closes {
            self.tab_closed(tab_index);
            self.scroll_active_tab_into_view();
            // The grid's page follows the tab that took the closed one's place,
            // so a close never leaves the grid showing a page with no focused
            // tile on it.
            self.follow_active_tile_page();
        }
        // The sizes are applied again on the next frame: the panes that are
        // left have a new rectangle.
        self.applied = Vec::new();
        // The layout file: a pane that left is a change of the shape, and
        // the file is due.
        self.note_layout_change();
        Some(pane)
    }

    /// Take a pane **into** this window, as a **new tab**.
    ///
    /// ## Why a **tab** and not a pane of the tab that has the focus
    ///
    /// Because the pane arrives from **another window**: it has no place in
    /// this window's tree, and a tree is a shape a person cuts. A pane that
    /// arrives is a tab of its own until somebody cuts it.
    ///
    /// ## What is **not** done here
    ///
    /// The session is **not** started again and the scrollback is **not**
    /// copied: the pane that arrives is the pane that left.
    pub fn adopt_pane(&mut self, pane: Pane) {
        let id = pane.id;
        self.panes.push(pane);
        self.tabs.push(Tab::of_one(id, self.tab_ids.allocate()));
        // The new pane is **active**: the person moved it here to look at it.
        self.note_active_tab(crate::tabs::tab_of_session(
            self.home_tab(),
            self.tabs.len() - 1,
        ));
        // It is a new tab, so it joins the broadcast's selection, and the strip
        // scrolls to the tab the person just moved here.
        self.tab_opened(self.tabs.len() - 1);
        self.scroll_active_tab_into_view();
        // The pane's grid is **this** window's, exactly as it is for a pane
        // that was opened here.
        let size = self.size_now();
        if size != (0, 0) {
            self.apply_size(size);
        } else {
            self.applied = Vec::new();
        }
        self.note_layout_change();
    }
}
impl TerminalApp {
    /// A session that ended with a **fault**: the tab closes, the reason goes on
    /// the status strip, and the window carries on.
    ///
    /// ## Why the tab **closes**
    ///
    /// Because a pane whose reader is gone is a pane that will never show
    /// anything again, and it looks exactly like a pane that is waiting for a
    /// keypress. A person would type into it and watch nothing happen. A tab
    /// that says what happened is worth more than a tab that is quietly dead.
    ///
    /// ## Why a session that ends **normally** keeps its tab
    ///
    /// Because its output is still on the screen and a person may be reading
    /// it; closing the tab would take it away. The two are the same kind of
    /// event — the session ended — and they differ in what the window does with
    /// a tab whose server is gone.
    pub(crate) fn end_pane(&mut self, index: usize, reason: &str) {
        self.note = tr!("status.session-ended", "reason" => reason);
        self.close_pane(index);
    }

    /// The grid a new pane should start with: the **active** pane's, because a new tab
    /// is opened next to the one being looked at.
    ///
    /// Falls back to the layout's own answer when there is no pane, so `+` works in a
    /// window that has not opened one yet.
    pub(crate) fn grid_for_new_pane(&self) -> Option<(u16, u16)> {
        if let Some(pane) = self.active_pane() {
            let g = pane.session.terminal().grid();
            return Some((g.cols(), g.rows()));
        }
        let (w, h) = self.last_size;
        if w == 0 || h == 0 {
            return None;
        }
        Some(grid_size(w, h, &self.metrics))
    }
}
