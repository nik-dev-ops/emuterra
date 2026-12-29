use super::*;

/// How many cells fit in a window of `w`×`h` physical pixels.
///
/// Never returns zero in either dimension: a zero-column grid divides by zero in
/// the renderer, and a minimised window reports `0×0`. The clamp is duplicated
/// from `Session::spawn_local` on purpose — this function is what *decides* the
/// size, so the guarantee has to hold here or the resize path reintroduces it.
pub fn grid_size(w: u32, h: u32, metrics: &RenderMetrics) -> (u16, u16) {
    let cols = if metrics.cell_width > 0.0 {
        (w as f32 / metrics.cell_width).floor() as u16
    } else {
        1
    };
    let rows = if metrics.cell_height > 0.0 {
        (h as f32 / metrics.cell_height).floor() as u16
    } else {
        1
    };
    (cols.max(1), rows.max(1))
}

/// One pane's terminal, as the drawer hands it to the renderer.
///
/// ## Why the snapshot is **clipped**
///
/// The renderer clips to the grid it is given: it walks the snapshot's lines and
/// cells and nothing else. A split's programs are **not** resized while its
/// divider is dragged, so the pane's grid keeps the columns it had and the
/// columns past the new band would paint over the neighbour.
/// The snapshot here holds only the
/// cells that fit `band`, so the renderer's own bound is the pane's bound; the
/// cursor travels with it (hidden when it is outside), and the selection and
/// search overrides are per-cell and therefore bounded by the same walk.
///
/// `at` is the cell `(0, 0)`'s pixel corner — the same origin the hit map and
/// [`TerminalApp::pane_grid_origins`] use.
#[derive(Clone, Debug, PartialEq)]
pub struct PaneDrawing {
    /// The window's pane index.
    pub pane: usize,
    /// The cells the renderer may paint: clipped to the pane's band.
    pub snapshot: emuterra_termcore::Snapshot,
    /// Cell `(0, 0)`'s corner, in window pixels.
    pub at: (f32, f32),
}

/// One pane **on the screen**, and the tile it belongs to.
///
/// ## Why one list
///
/// Before the tile view there were two `pane_bands` callers and each asked "the
/// active tab's tree" itself. A tile is a **tab's focused pane** drawn at a
/// rectangle from a grid, so "where is this pane" and "which tab is it" became
/// one question with two shapes of answer — and two callers computing it would
/// disagree the day one of them forgot the tile offset.
///
/// Every consumer reads this list: the snapshots, the missing-glyph probe, the
/// pointer's target, the grid origins, the divider list (empty in tiles), the
/// selection and the search, and the sizes the programs are given.
#[derive(Clone, Debug, PartialEq)]
pub struct VisiblePane {
    /// The **session tab** the pane belongs to (0 is the first session,
    /// whatever Home is).
    pub tab: usize,
    /// The window's pane index.
    pub pane: usize,
    /// The rectangle the pane is drawn in — a tile's body in [`ViewMode::Tiles`],
    /// the tab's own split rectangle in [`ViewMode::Normal`].
    pub band: chrome::Band,
    /// The tile's slot on its page, or `None` in the ordinary window.
    pub tile: Option<usize>,
}

/// `snapshot`, cut to the cells that fit `band` at `cell` pixels each.
///
/// The one arithmetic between "a pane's rectangle" and [`Snapshot::clipped`], so
/// the drawer and a test cannot disagree about how many columns fit. A zero or
/// negative cell size draws nothing (`0` columns and rows): a grid whose cells
/// have no size is a grid a renderer cannot place, and inventing one would paint
/// a column somewhere nobody asked for.
pub fn clip_snapshot_to_band(
    snapshot: &emuterra_termcore::Snapshot,
    band: crate::chrome::Band,
    cell: (f32, f32),
) -> emuterra_termcore::Snapshot {
    let fit = |length: f32, size: f32, most: u16| -> u16 {
        if size <= 0.0 {
            return 0;
        }
        let count = (length.max(0.0) / size).floor();
        // Clamp **before** the cast: a wild length divided by a tiny cell could
        // overflow a `u16`, and a silent wrap would wrap the pane's columns.
        count.min(f32::from(most)) as u16
    };
    let cols = fit(band.w, cell.0, snapshot.cols);
    let rows = fit(band.h, cell.1, snapshot.rows);
    snapshot.clipped(cols, rows)
}

impl std::error::Error for AppError {}

/// What a frame's **parts** were, and whether they were **reused**.
///
/// The answer a test reads: the frame that changes **one cell** reuses the
/// last frame's chrome, and the chrome it reuses is the same one — the same
/// number of instances, laid out the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FramePartsSummary {
    /// Whether the chrome was **reused** rather than rebuilt.
    pub reused: bool,
    /// How many chrome instances the frame carries: its rectangles, its labels
    /// and its icons.
    pub instances: usize,
}

/// The **parts** of a frame — the chrome, the hit map and the accessibility
/// tree.
///
/// ## Why they are a **value**
///
/// Because a frame that changes **one cell** needs the same chrome, the same
/// hit map and the same tree as the frame before it, and building them again
/// is a cost such a frame does not need to pay. The parts are therefore
/// **kept** between the frames and handed to the frame that reuses them.
#[derive(Clone)]
pub(super) struct FrameParts {
    /// The size the parts were built for.
    ///
    /// The chrome is laid out against the window's size, so a window at
    /// another size has another chrome. A **resize** is a loud ask and the
    /// frame after it is never the caret's alone, but the size is checked
    /// anyway: a cache that outlives the layout it was built for is a frame
    /// drawn in the wrong place.
    pub(super) size: (u32, u32),
    /// The chrome: the bands, the labels and the icons.
    pub(super) chrome: emuterra_termgpu::pipeline::Chrome,
    /// The **hit map** — the window's own answer to "what is where".
    pub(super) map: chrome::HitMap,
    /// The **accessibility tree**, when somebody is listening.
    pub(super) tree: Option<crate::a11y::Tree>,
}

pub(super) fn chrome_requires_full_damage(
    previous: Option<&emuterra_termgpu::pipeline::Chrome>,
    current: &emuterra_termgpu::pipeline::Chrome,
) -> bool {
    previous != Some(current)
}

/// Every pane's grid, **with its own** syntax spans and highlight overrides, in the
/// order the renderer walks them.
///
/// One function and three callers — the frame, the gallery's `--shot` and the
/// presented capture's handshake — because all three have to answer the same
/// question with the same bytes: *what did this window draw*. `spans` and
/// `highlights` were built from `snaps` element for element, and a second copy of
/// that pairing is a second place where a pane could be drawn in another pane's
/// colours — which looks like a picture and is a lie about the frame.
pub(super) fn pane_draws<'a>(
    snaps: &'a [(usize, emuterra_termcore::Snapshot, (f32, f32))],
    spans: &'a [Option<Vec<Vec<Span>>>],
    highlights: &'a [Option<Vec<emuterra_termgpu::pipeline::CellHighlight>>],
) -> Vec<emuterra_termgpu::pipeline::GridDraw<'a>> {
    snaps
        .iter()
        .enumerate()
        .map(|(index, (_, snapshot, at))| {
            let syntax = spans
                .get(index)
                .and_then(|list| list.as_ref())
                .map_or(&[][..], |list| list.as_slice());
            let overrides = highlights
                .get(index)
                .and_then(|list| list.as_ref())
                .map_or(&[][..], |list| list.as_slice());
            emuterra_termgpu::pipeline::GridDraw::with_highlights(snapshot, *at, syntax, overrides)
        })
        .collect()
}

impl TerminalApp {
    /// The terminal cell damage the renderer should use for this frame.
    ///
    /// A tile frame paints several independent grids through one renderer door.
    /// Its damage clip is therefore the full visible grid set, and each visible
    /// grid's accumulated damage is consumed before returning it.
    ///
    /// ## An ordinary frame is a **full** frame
    ///
    /// The renderer clears the surface and draws the cells its damage names
    /// ([`emuterra_termgpu::pipeline::Renderer::render_grids_damaged`]), so a
    /// frame that names only the changed rows would wipe everything else.
    ///
    /// The window's **partial** frame is the caret's — the one frame that
    /// carries a pixel scissor and loads the surface instead of clearing it.
    /// Every other frame is a full one, and the grid's own damage is consumed
    /// with it.
    pub fn frame_damage_for(&mut self, size: (u32, u32)) -> emuterra_termcore::DamageRegion {
        if self.in_tiles() {
            let panes: Vec<_> = self
                .visible_panes(size)
                .into_iter()
                .map(|pane| pane.pane)
                .collect();
            for pane in panes {
                if let Some(pane) = self.panes.get_mut(pane) {
                    let _ = pane.session.terminal_mut().grid_mut().take_damage();
                }
            }
            return emuterra_termcore::DamageRegion::Full;
        }
        // The grid's own damage, taken either way: an accumulated damage that
        // is never consumed is a damage that is redrawn for ever.
        let own = self
            .active_pane_index()
            .and_then(|pane| self.panes.get_mut(pane))
            .map(|pane| pane.session.terminal_mut().grid_mut().take_damage())
            .unwrap_or(emuterra_termcore::DamageRegion::Full);
        if self.caret_only_frame {
            return own;
        }
        emuterra_termcore::DamageRegion::Full
    }

    /// Whether the sidebar is collapsed — `ui.sidebar_collapsed`.
    ///
    /// Read through [`Self::chrome`] rather than stored again, so there is one answer to
    /// "is the sidebar closed" in the window and it is the one the layout used.
    pub fn sidebar_is_collapsed(&self) -> bool {
        self.chrome.sidebar_collapsed
    }

    /// The width the sidebar was before it was collapsed, in pixels.
    pub fn sidebar_restore_width(&self) -> f32 {
        self.sidebar_restore
    }

    /// The grid every pane was last **applied** at, in cells, in pane order.
    ///
    /// Read so a test can prove the drag's guard: the cell count is what a resize is
    /// measured against, and `sync_size`'s early return means a drag that crossed no
    /// boundary leaves this list exactly where it was.
    pub fn applied_grid(&self) -> Vec<(u16, u16)> {
        self.applied.clone()
    }

    /// The grid the **active** pane was last applied at.
    ///
    /// Three callers want "the grid on screen" rather than the whole list — the
    /// scroll proof's row count, the metrics report and the zoom's own idea of what
    /// the rows are — and with a split there is more than one grid on screen, so the
    /// question has to be asked of one pane. The **active** one, because it is the one
    /// whose output the reader is looking at.
    pub(super) fn applied_active(&self) -> (u16, u16) {
        match self.active_pane_index() {
            Some(p) => self.applied.get(p).copied().unwrap_or((0, 0)),
            None => (0, 0),
        }
    }

    /// The pointer's shape right now, as a table lookup.
    ///
    /// Pure, and readable without a window: [`crate::splitter::pointer_icon`] is the whole
    /// decision, so the test asks the question the painter would and
    /// [`Self::sync_pointer_shape`] only carries the answer to winit.
    pub fn pointer_shape(&self) -> crate::splitter::PointerIcon {
        let hit = self
            .cursor
            .map_or(chrome::Hit::Nothing, |(x, y)| self.hit_at(x, y));
        if self.modal.is_some() && self.pointer_on_modal_resize() {
            return crate::splitter::PointerIcon::ColResize;
        }
        // A **tree row being carried**: the pointer says whether letting go
        // here would be refused.
        match self.tree_drag_refuses() {
            Some(true) => return crate::splitter::PointerIcon::NotAllowed,
            Some(false) => return crate::splitter::PointerIcon::Grabbing,
            None => {}
        }
        // A **Files page row being dragged** wears the hand too (Windows maps
        // `Grabbing` to the hand, see `sync_pointer_shape`).
        if self.files_drag_is_moving() {
            return crate::splitter::PointerIcon::Grabbing;
        }
        crate::splitter::pointer_icon(&hit, self.drag_from.is_some(), self.hover_url.is_some())
    }

    /// Whether a splitter drag is in progress.
    pub fn is_dragging_the_splitter(&self) -> bool {
        self.drag_from.is_some()
    }
}
impl TerminalApp {
    /// The current frame's click map, or an empty one before the first frame.
    pub fn hit_map(&self) -> chrome::HitMap {
        self.hits.clone().unwrap_or_else(|| chrome::HitMap {
            tree_scroll: 0.0,
            tree_scrollbar: None,
            tree_thumb: None,
            menu: Vec::new(),
            toolbar: Vec::new(),
            side_tabs: Vec::new(),
            splitter: None,
            dividers: Vec::new(),
            tree_rows: Vec::new(),
            tree_tags: Vec::new(),
            // The SFTP pane's rows, empty for the same reason.
            sftp_rows: Vec::new(),
            // The browser's empty space: no browser before the first frame.
            sftp_empty: None,
            // The browser's path field and compact toolbar: none before the
            // first frame, for the same reason.
            sftp_path: None,
            sftp_tools: Vec::new(),
            sftp_extras: Vec::new(),
            sftp_state_buttons: Vec::new(),
            tunnel_rows: Vec::new(),
            tunnel_add: None,
            status_cells: Vec::new(),
            // The macros panel's rows and its four actions, empty for the
            // same reason.
            macro_rows: Vec::new(),
            macro_actions: Vec::new(),
            macro_add: None,
            // No live dots before the first frame, for the reason every other list
            // here is empty rather than absent.
            tree_dots: Vec::new(),
            // The **notices**: none before the first frame, for the same
            // reason.
            notices_hits: Vec::new(),
            // The **page's close control**: no page is showing before the
            // first frame, so there is no cross.
            page_close: None,
            // No badges before the first frame, for the same reason every other
            // list here is empty rather than absent.
            tree_badges: Vec::new(),
            tree_twisties: Vec::new(),
            context_rows: Vec::new(),
            // The menu bar's drop-down's rows, empty for the same reason the context
            // menu's are — no panel is open before the first frame.
            menu_rows: Vec::new(),
            tabs: Vec::new(),
            tab_closes: Vec::new(),
            tab_scroll_left: None,
            tab_scroll_right: None,
            tab_scroll: 0,
            tab_scroll_max: 0,
            tiles: Vec::new(),
            tile_checks: Vec::new(),
            tile_closes: Vec::new(),
            tile_exit: None,
            tile_page_left: None,
            tile_page_right: None,
            new_tab: None,
            shell_choice: None,
            shell_options: Vec::new(),
            home_start: None,
            home_new_session: None,
            home_recent: Vec::new(),
            home_recent_clear: None,
            home_quick_connect: None,
            home_show_hosts: None,
            // No first-run steps and no empty state's action before the first frame,
            // for the reason every other list here is empty rather than absent.
            home_steps: Vec::new(),
            home_step_done: Vec::new(),
            home_step_skip: Vec::new(),
            home_skip: None,
            sidebar_empty: None,
            sidebar_empty_new: None,
            scrollbar: None,
            new_lines_pill: None,
            // No search bar before the first frame, so no switches.
            search_regex: None,
            search_case: None,
            search_needle: None,
            search_prev: None,
            search_next: None,
            search_close: None,
            sidebar_filter: None,
            sidebar_transfers: None,
            // The empty fallback map is built before the first frame, when no panel is
            // open; `Hit::ModalButton` has no target here for the reason every other
            // list here is empty rather than absent.
            modal_buttons: Vec::new(),
            // No page before the first frame, so no page target.
            settings_hits: Vec::new(),
            files_hits: Vec::new(),
            // The **Help page**'s targets: none before the first frame, for
            // the same reason.
            help_hits: Vec::new(),
            // The **Diagnostics page**'s targets: none before the first frame,
            // for the same reason.
            diagnostics_hits: Vec::new(),
            // The **Commands page**'s targets: none before the first frame,
            // for the same reason.
            commands_hits: Vec::new(),
            hosts_hits: Vec::new(),
            keybindings_hits: Vec::new(),
            // The **form page**'s targets: none before the first frame, for
            // the same reason every other list here is empty rather than
            // absent.
            form_hits: Vec::new(),
            terminal: chrome::Spot {
                hit: chrome::Hit::Nothing,
                band: crate::chrome::Band::at(0.0, 0.0, 0.0, 0.0),
            },
        })
    }
}
impl TerminalApp {
    /// The grid that fits in the **terminal band**, not the whole window.
    ///
    /// Sizing the grid against the whole window is the bug that the chrome's
    /// existence makes possible: a sidebar 320 px wide and a menu bar 22 px tall
    /// would give a grid whose last 18 columns are drawn under the sidebar, and
    /// every character the user types there would be invisible.
    pub(super) fn terminal_grid(&self, size: (u32, u32)) -> (u16, u16) {
        let l = self.layout_for(size);
        grid_size(
            l.terminal.w.max(0.0) as u32,
            l.terminal.h.max(0.0) as u32,
            &self.metrics,
        )
    }

    /// The active pane's PTY size, including its cell pixel extent.
    ///
    /// ## Before the window has a size
    ///
    /// A restored host is dialled by the wiring **before** the first frame, when
    /// the window is `0 x 0` and the grid of that is one cell. A remote shell
    /// started on a one-cell PTY drew its prompt into a blank pane for good.
    /// With no size to measure the PTY starts at the classic 80 x 24; the pane
    /// is resized to its real grid when the session arrives (see
    /// `collect_opened_inner`).
    pub fn active_ssh_window_size(&self) -> emuterra_core::WindowSize {
        let (cols, rows) = if self.last_size == (0, 0) {
            (80, 24)
        } else {
            let grids = self.pane_grids(self.last_size);
            self.active_pane_index()
                .and_then(|pane| grids.get(pane).copied())
                .unwrap_or_else(|| self.terminal_grid(self.last_size))
        };
        let (width_px, height_px) = self.pixel_sizes_for_grids(&[(cols, rows)])[0];
        emuterra_core::WindowSize::new(u32::from(cols), u32::from(rows))
            .with_pixels(width_px, height_px)
    }
}
impl TerminalApp {
    /// Builds the click map for `size` and keeps it, **without drawing**.
    ///
    /// `draw()` does this on the way to a frame; this is the same step without the
    /// GPU, which is what makes the click handling testable with no display server —
    /// and what a caller would use to answer "what is at this pixel" without a window.
    pub fn refresh_hits(&mut self, size: (u32, u32)) -> chrome::HitMap {
        // The **refresh** first: the door is the step a frame takes, and a
        // frame takes the answers that arrived before it builds its parts.
        self.frame_refresh();
        let FrameParts { map, .. } = self.frame_parts(size);
        self.hits = Some(map.clone());
        map
    }

    /// The **painted frame** for `size`, without a GPU — the sibling of
    /// [`Self::refresh_hits`].
    ///
    /// The same step `draw` takes on the way to a frame, without a surface: the
    /// rectangles, the labels and the icons a person would see, which is what makes
    /// "is this thing drawn" a question a test can ask. It keeps the frame's map,
    /// exactly as `refresh_hits` does, so a caller that paints and a caller that only
    /// hit-tests read one map.
    pub fn paint_frame(&mut self, size: (u32, u32)) -> emuterra_termgpu::pipeline::Chrome {
        // The **refresh** first, for the reason [`Self::refresh_hits`] gives.
        self.frame_refresh();
        let FrameParts { chrome, map, .. } = self.frame_parts(size);
        self.hits = Some(map);
        chrome
    }

    /// The accessibility **tree** for a window of `size`, built whether or not a
    /// screen reader listens.
    ///
    /// The same builder the frame uses ([`Self::a11y_tree`]): the listener flag is
    /// raised for the one frame and put back, so there is no second copy of the
    /// tree's contents. It exists so a test can read what a screen reader would be
    /// told without an adapter.
    pub fn a11y_snapshot(&mut self, size: (u32, u32)) -> crate::a11y::Tree {
        use std::sync::atomic::Ordering;
        self.frame_refresh();
        let was = self.a11y_active.swap(true, Ordering::Relaxed);
        let parts = self.frame_parts(size);
        self.a11y_active.store(was, Ordering::Relaxed);
        self.hits = Some(parts.map);
        parts
            .tree
            // INVARIANT: the flag was raised by **this** call and lowered by it
            // again; the frame always builds a tree, so the tree is there.
            .expect("the listener flag was raised for this frame")
    }

    /// Takes whatever finished connecting and turns it into tabs, as
    /// [`TerminalApp::about_to_wait`] does every frame.
    ///
    /// Public so a test — or an event loop other than winit's — can drive the same
    /// step the application drives.
    pub fn collect_opened(&mut self) -> bool {
        self.collect_opened_inner()
    }
}
impl TerminalApp {
    /// Installs a click map the application will answer with, without drawing.
    ///
    /// For a caller that built its own chrome — a test, or a front-end with a
    /// different layout. [`TerminalApp::refresh_hits`] builds one from the
    /// application's own state and is what the window uses.
    pub fn install_map(&mut self, map: chrome::HitMap) {
        self.hits = Some(map);
    }
}
impl TerminalApp {
    /// The **tooltip** to draw, if one is due.
    ///
    /// ## When it is due
    ///
    /// The pointer has to have been resting on the sidebar's **edge** for
    /// `ui.tooltip_delay_ms`, and the delay is a **setting**: the edge is a 6 px
    /// strip that the pointer crosses on its way to the terminal, and a hint that
    /// appeared the moment the pointer crossed it would be a hint a person reads on
    /// the way past.
    ///
    /// ## Why it says one thing
    ///
    /// "drag to resize · double-click to hide" — the two gestures that **work**.
    /// A tooltip naming a third gesture nobody has would be a promise, and the
    /// project's rule is that a control says what it is for.
    pub fn tooltip(&self) -> Option<chrome::Tooltip> {
        let mut tip = self.tooltip_text()?;
        // The control the pointer is on: the plate keeps clear of it.
        if let Some(map) = self.hits.as_ref() {
            if let (_, Some(band)) = map.hit_test_band(tip.at.0, tip.at.1) {
                // The terminal and the page behind a hint are not a control.
                if band.h < 120.0 {
                    tip.anchor = Some((band.x, band.y, band.w, band.h));
                }
            }
        }
        Some(tip)
    }

    /// The title of the session tab at `strip_tab`, when the tab cut it.
    fn cut_tab_title(&self, strip_tab: usize) -> Option<String> {
        let tab = self.tab_titles().into_iter().nth(strip_tab)?;
        let band = self
            .hits
            .as_ref()?
            .tabs
            .iter()
            .find(|spot| spot.hit == chrome::Hit::Tab(strip_tab))?
            .band;
        let m = chrome::Measurer::new(&self.faces.ui, self.chrome.font_px);
        let room = chrome::tab_title_room(&self.chrome, band.w, tab.agent);
        (!tab.home && m.ellipsize(&tab.title, room) != tab.title).then_some(tab.title)
    }

    /// The whole text of the pane header or the Commands page cell at `at`,
    /// when what is drawn there was cut.
    pub(crate) fn cut_cell_text(&self, at: (f32, f32)) -> Option<String> {
        let m = chrome::Measurer::new(&self.faces.ui, self.chrome.font_px);
        let cut =
            |text: &str, room: f32| (m.ellipsize(text, room) != text).then(|| text.to_string());
        match self.hit_at(at.0, at.1) {
            chrome::Hit::CommandsRow(index) => {
                let model = self.commands_page_model()?;
                let layout = self.commands_page_layout(&model);
                let cells = chrome::command_cells(&m, &self.chrome, &layout, &model.rows);
                let column = cells.iter().position(|(x, w)| at.0 >= *x && at.0 < x + w)?;
                cut(model.rows.get(index)?.columns.get(column)?, cells[column].1)
            }
            // A header is no target of its own: the hit under it is the terminal's.
            chrome::Hit::Nothing | chrome::Hit::Terminal => {
                let header = self
                    .pane_headers(self.last_size)
                    .into_iter()
                    .find(|header| header.band.contains(at))?;
                let pad = self.chrome.spacing_unit.max(0.0);
                cut(&header.text, (header.band.w - 2.0 * pad).max(0.0))
            }
            _ => None,
        }
    }

    /// The tooltip's sentence and the pointer it is about.
    fn tooltip_text(&self) -> Option<chrome::Tooltip> {
        let at = self.cursor?;
        if let chrome::Hit::ToolbarButton(index) = self.hit_at(at.0, at.1) {
            if let Some(key) = chrome::toolbar_key(index) {
                if let Some(text) = chrome::toolbar_tooltip(key) {
                    return Some(chrome::Tooltip {
                        text,
                        at,
                        anchor: None,
                    });
                }
            }
        }
        if let chrome::Hit::Tab(strip_tab) = self.hit_at(at.0, at.1) {
            // A title that was cut is said first, and alone when the tab has
            // nothing else to say.
            let cut = self.cut_tab_title(strip_tab);
            let with_title = |text: String| match &cut {
                Some(title) => format!("{title} \u{2014} {text}"),
                None => text,
            };
            let session_tab =
                crate::tabs::tab_at(self.home_tab(), self.tabs.len(), self.pages(), strip_tab)
                    .and_then(|kind| kind.session());
            if let Some(tab) = session_tab.and_then(|index| self.tabs.get(index)) {
                let mut badge_ids = vec![tab.id];
                badge_ids.extend(tab.tree.leaves().into_iter().map(|id| id.get()));
                if let Some(tool) = self.mcp_activity.badge_tool(Instant::now(), &badge_ids) {
                    return Some(chrome::Tooltip {
                        text: with_title(tr!("tab.agent-tooltip", "tool" => tool).to_string()),
                        at,
                        anchor: None,
                    });
                }
                if let Some(reason) = self
                    .panes
                    .iter()
                    .find(|pane| pane.id == tab.focused)
                    .and_then(|pane| pane.reconnect.as_ref())
                    .map(|state| state.reason.as_str())
                {
                    return Some(chrome::Tooltip {
                        text: with_title(
                            tr!("tab.disconnected-tooltip", "reason" => reason).to_string(),
                        ),
                        at,
                        anchor: None,
                    });
                }
                if let Some(title) = tab.custom_title.as_deref() {
                    let destination = self
                        .panes
                        .iter()
                        .find(|pane| pane.id == tab.focused)
                        .map(|pane| match &pane.origin {
                            emuterra_session::layout::PaneOrigin::Host { name, .. } => name.clone(),
                            emuterra_session::layout::PaneOrigin::Local { program } => program
                                .clone()
                                .unwrap_or_else(|| tr!("pane.local").to_string()),
                        })
                        .unwrap_or_else(|| tr!("pane.local").to_string());
                    let mut text = tr!("tab.tooltip-with-destination", "title" => title, "destination" => &destination);
                    if self
                        .panes
                        .iter()
                        .find(|pane| pane.id == tab.focused)
                        .is_some_and(|pane| pane.session.uses_shared_connection())
                    {
                        text.push_str(" — ");
                        text.push_str(&tr!("tab.shared-connection"));
                    }
                    return Some(chrome::Tooltip {
                        text,
                        at,
                        anchor: None,
                    });
                }
                if self
                    .panes
                    .iter()
                    .find(|pane| pane.id == tab.focused)
                    .is_some_and(|pane| pane.session.uses_shared_connection())
                {
                    return Some(chrome::Tooltip {
                        text: with_title(tr!("tab.shared-connection").to_string()),
                        at,
                        anchor: None,
                    });
                }
                // A local tab named by the shell and the folder says its **full
                // path** here: the tab is short, the path
                // is the fact the person may want.
                if let Some(pane) = self.panes.iter().find(|pane| pane.id == tab.focused) {
                    let local = pane.tab.kind == crate::chrome::SessionKind::Local
                        && matches!(
                            pane.origin,
                            emuterra_session::layout::PaneOrigin::Local { .. }
                        );
                    if local {
                        let shell_title = pane.session.terminal().title().trim();
                        let cwd = pane.session.terminal().cwd().map(|c| c.path.as_str());
                        if let Some(path) = crate::tabs::local_tab_path(shell_title, cwd) {
                            return Some(chrome::Tooltip {
                                text: with_title(path),
                                at,
                                anchor: None,
                            });
                        }
                    }
                }
                if let Some(text) = cut {
                    return Some(chrome::Tooltip {
                        text,
                        at,
                        anchor: None,
                    });
                }
            }
        }
        if let Some(text) = self.cut_cell_text(at) {
            return Some(chrome::Tooltip {
                text,
                at,
                anchor: None,
            });
        }
        // A category of the Settings side menu whose name is hidden or cut.
        if let chrome::Hit::PageCategory(index) = self.hit_at(at.0, at.1) {
            let layout = self.settings_page_layout();
            let m = chrome::Measurer::new(&self.faces.ui, self.chrome.font_px);
            let name = emuterra_session::sections::SECTIONS
                .get(index)
                .map(|section| crate::settings_page::category_title(section));
            let item = layout.nav.items.iter().find(|item| item.index == index);
            if let (Some(name), Some(item)) = (name, item) {
                if layout.nav.icons_only || m.width(&name) > item.title.w + 0.5 {
                    return Some(chrome::Tooltip {
                        text: name,
                        at,
                        anchor: None,
                    });
                }
            }
        }
        if chrome::Hit::ModalHelpToggle == self.hit_at(at.0, at.1) {
            return Some(chrome::Tooltip {
                text: emuterra_session::tr!("popup-help-toggle"),
                at,
                anchor: None,
            });
        }
        // A **badge names itself**. The badge is a picture of a fact and the
        // tooltip is where the fact is said, so the badge is asked **first** —
        // the edge's hint is about the edge and the two are never both true.
        if let Some((row, i)) = self.badge_tooltip.hovered() {
            if self
                .badge_tooltip
                .due(Instant::now(), self.tooltip_delay_ms)
            {
                // The pointer must **still** be on that badge, and the badge must
                // still be **there**: a tree that scrolled under a resting pointer
                // would otherwise show a sentence about a badge that is gone.
                if let chrome::Hit::TreeBadge(hit_row, hit_i) = self.hit_at(at.0, at.1) {
                    if (hit_row, hit_i) == (row, i) {
                        let tree = self.visible_tree();
                        if let Some(badge) = tree.get(row).and_then(|r| r.badges.get(i)) {
                            let mut text = badge.meaning();
                            // The config-problem badge names the
                            // problems of this host's block, read from the same
                            // collection the Diagnostics page lists.
                            if *badge == emuterra_session::hosts::Badge::ConfigProblem {
                                text = self.config_problem_text(
                                    tree.get(row).map(|r| r.label.as_str()).unwrap_or(""),
                                    text,
                                );
                            }
                            return Some(chrome::Tooltip {
                                text,
                                at,
                                anchor: None,
                            });
                        }
                    }
                }
            }
        }
        // A **host row** says what it opens — name, alias, host name,
        // port, user and sign-in — beside the row, never over it.
        if let Some(tip) = self.host_row_tooltip(at) {
            return Some(tip);
        }
        // The **Transfers panel's** four buttons name their action - the
        // words are the queue's own, and the button is an icon.
        if let chrome::Hit::FilesCommandDisabled(index) = self.hit_at(at.0, at.1) {
            if let Some(entry) = chrome::COMMAND_BAR.get(index) {
                let remote = self.files.as_ref().is_some_and(|tab| tab.remote_available);
                if let Some(reason) = chrome::command_disabled_reason(entry, remote) {
                    return Some(chrome::Tooltip {
                        text: format!("{} - {reason}", chrome::command_word(entry)),
                        at,
                        anchor: None,
                    });
                }
            }
        }
        // A row's icon button names its action.
        if let chrome::Hit::FilesRowAction(_, action) = self.hit_at(at.0, at.1) {
            return Some(chrome::Tooltip {
                text: action.label(),
                at,
                anchor: None,
            });
        }
        // A transfer of the sidebar's panel: the full name, and a failed one's reason.
        if let chrome::Hit::FilesQueueRow(index) = self.hit_at(at.0, at.1) {
            if self.side_tab == chrome::SideTab::Sftp && !self.files_page_is_shown() {
                if let Some(text) = self.sidebar_queue_tooltip(index) {
                    return Some(chrome::Tooltip {
                        text,
                        at,
                        anchor: None,
                    });
                }
            }
        }
        // A path cell of the queue table: the **whole** path, which the cell
        // may have cut in the middle.
        if let chrome::Hit::FilesQueueRow(index) = self.hit_at(at.0, at.1) {
            if let (Some(tab), Some(layout)) = (self.files.as_ref(), self.files_page_layout()) {
                let column = layout
                    .queue_cols
                    .iter()
                    .position(|(x, w)| at.0 >= *x && at.0 < *x + *w);
                if let (Some(row), Some(column @ (1 | 2))) = (tab.queue.rows().get(index), column) {
                    let details = row.details.clone().unwrap_or_default();
                    let text = if column == 1 {
                        if details.source.is_empty() {
                            row.name.clone()
                        } else {
                            details.source
                        }
                    } else {
                        details.destination
                    };
                    if !text.is_empty() {
                        return Some(chrome::Tooltip {
                            text,
                            at,
                            anchor: None,
                        });
                    }
                }
            }
        }
        if let chrome::Hit::FilesQueueButton(key) = self.hit_at(at.0, at.1) {
            // A button that would do nothing says why, after its name.
            let hint = self
                .files
                .as_ref()
                .filter(|tab| !tab.queue_button_enabled(key))
                .map(|_| match key {
                    crate::transfer_queue::PAUSE => tr!("transfer-queue.hint-pause"),
                    crate::transfer_queue::RESUME => tr!("transfer-queue.hint-resume"),
                    crate::transfer_queue::CANCEL_ALL => tr!("transfer-queue.hint-cancel-all"),
                    _ => tr!("transfer-queue.hint-cancel"),
                });
            let label = chrome::files_queue_button_label(key);
            return Some(chrome::Tooltip {
                text: match hint {
                    Some(hint) => format!("{label} — {hint}"),
                    None => label,
                },
                at,
                anchor: None,
            });
        }
        // The sidebar's toolbar is icons only: the tooltip says the word.
        if let chrome::Hit::SftpTool(tool) = self.hit_at(at.0, at.1) {
            return Some(chrome::Tooltip {
                text: self.sftp_tool_tooltip(tool),
                at,
                anchor: None,
            });
        }
        // A pane's Files control names the action and the pane it acts on.
        if let chrome::Hit::FilesTool(side, tool) = self.hit_at(at.0, at.1) {
            let pane = match side {
                crate::transfer_queue::PaneSide::Local => {
                    emuterra_session::tr!("transfer-queue.local-label")
                }
                crate::transfer_queue::PaneSide::Remote => {
                    emuterra_session::tr!("transfer-queue.remote-label")
                }
            };
            return Some(chrome::Tooltip {
                text: format!("{pane}: {}", tool.label()),
                at,
                anchor: None,
            });
        }
        // A setting whose help is collapsed says it here, beside its row.
        if let chrome::Hit::PageRow(index) | chrome::Hit::PageControl(index) =
            self.hit_at(at.0, at.1)
        {
            let page = &self.settings_page;
            let rested = self
                .setting_tooltip
                .due(Instant::now(), self.tooltip_delay_ms);
            if rested && !page.help_expanded && page.edit.is_none() && page.popup.is_none() {
                if let Some(row) = page.row_at(&self.settings, index) {
                    if let Some(doc) = row
                        .doc
                        .filter(|_| !crate::settings_page::help_always_shown(row.key))
                    {
                        return Some(chrome::Tooltip {
                            text: doc.to_string(),
                            at,
                            anchor: None,
                        });
                    }
                }
            }
        }
        // The search strip's three buttons **name the key each one stands
        // for**. No delay: the answer belongs to the control, not to the edge
        // the pointer crossed.
        if let Some(text) = chrome::search_control_tooltip(&self.hit_at(at.0, at.1)) {
            return Some(chrome::Tooltip {
                text,
                at,
                anchor: None,
            });
        }
        // A Files page **row names itself**: the Name cell is cut in the
        // middle when the pane is narrow, and the tooltip is where the whole
        // name is said.
        if let chrome::Hit::FilesRow(side, index) = self.hit_at(at.0, at.1) {
            if let Some(tab) = self.files.as_ref() {
                let (pane, folder) = match side {
                    crate::transfer_queue::PaneSide::Local => {
                        (&tab.local, tab.local_path.to_string_lossy().into_owned())
                    }
                    crate::transfer_queue::PaneSide::Remote => (
                        &tab.remote,
                        crate::sftp_pane::remote_folder(
                            &tab.remote_path,
                            tab.remote_cwd.as_deref(),
                        ),
                    ),
                };
                if let Some(row) = pane.rows().get(index) {
                    // The name and the **full path**: the cell is cut in the
                    // middle when the pane is narrow.
                    return Some(chrome::Tooltip {
                        text: crate::breadcrumb::join(&folder, &row.entry.name),
                        at,
                        anchor: None,
                    });
                }
            }
        }
        // A sidebar browser row names itself with its full path, for the same
        // reason.
        if let chrome::Hit::SftpRow(index) = self.hit_at(at.0, at.1) {
            if let Some(row) = self.sftp_rows().get(index) {
                return Some(chrome::Tooltip {
                    text: crate::breadcrumb::join(&self.sftp_folder(), &row.name),
                    at,
                    anchor: None,
                });
            }
        }
        // The status strip's `⚠ legacy` cell says **which** algorithm, at once:
        // the cell is a short word and the sentence is where the fact is said.
        if chrome::Hit::StatusTunnels == self.hit_at(at.0, at.1) {
            if let Some(text) =
                chrome::status_cell_name(&self.status_strip(""), chrome::StatusCellKind::Tunnels)
            {
                return Some(chrome::Tooltip {
                    text,
                    at,
                    anchor: None,
                });
            }
        }
        if chrome::Hit::StatusRecording == self.hit_at(at.0, at.1) {
            if let Some(text) =
                chrome::status_cell_name(&self.status_strip(""), chrome::StatusCellKind::Recording)
            {
                return Some(chrome::Tooltip {
                    text,
                    at,
                    anchor: None,
                });
            }
        }
        if chrome::Hit::StatusLegacy == self.hit_at(at.0, at.1) {
            if let Some(text) =
                chrome::status_cell_name(&self.status_strip(""), chrome::StatusCellKind::Legacy)
            {
                return Some(chrome::Tooltip {
                    text,
                    at,
                    anchor: None,
                });
            }
        }
        if !crate::menu_bar::tooltip_due(
            self.edge_hover_since,
            Instant::now(),
            self.tooltip_delay_ms,
        ) {
            return None;
        }
        Some(chrome::Tooltip {
            text: crate::menu_bar::sidebar_edge_tooltip(),
            at,
            anchor: None,
        })
    }

    /// Whether the tooltip is due **now**, and when it will be if it is not.
    ///
    /// The two halves the caret's blink has (`cursor_blink_due` /
    /// `cursor_blink_edge_away`): the first asks for the frame, the second shortens
    /// the wait so the frame happens **at** the moment the tooltip appears rather
    /// than up to a frame period later.
    pub fn tooltip_due(&self) -> bool {
        crate::menu_bar::tooltip_due(self.edge_hover_since, Instant::now(), self.tooltip_delay_ms)
    }

    /// How long until the tooltip is due, when it is not due yet.
    ///
    /// `None` when the pointer is not on the edge at all — there is nothing to wait
    /// for, and a deadline for a tooltip that will never appear would wake the
    /// window for nothing.
    pub fn tooltip_edge_away(&self) -> Option<std::time::Duration> {
        let since = self.edge_hover_since?;
        let waited = Instant::now().duration_since(since);
        let delay = std::time::Duration::from_millis(self.tooltip_delay_ms);
        Some(delay.saturating_sub(waited))
    }
}
impl TerminalApp {
    /// The tabs the strip shows, in order, derived from the window's tabs and
    /// `ui.home_tab`.
    ///
    /// **Derived, never stored.** A separate `Vec<Tab>` is a second list that has to
    /// agree with the sessions, and the day it does not is the day the tab strip names
    /// a session that is not open.
    ///
    /// ## The Home tab is in this list, and is not a pane
    ///
    /// The pinned Home tab is first, has no title and owns no session. It is built
    /// here rather than stored, because a `Tab` for it carries no state — the content
    /// behind it is [`Self::home_content`] and the *active* flag is the only thing
    /// that ever differs.
    ///
    /// Its `kind` and `connected` are the neutral values and **nothing reads them**:
    /// `home` decides the icon and the absence of a cross, and `Tab::icon`'s own doc
    /// says so. `SessionKind::Local` is the least surprising filler for a field that
    /// has to hold one of two session kinds.
    ///
    /// ## **One entry per tab**, and the count of the panes behind it
    ///
    /// Because a tab is a **tree** of panes: the halves of a cut share one entry,
    /// named after the **focused** pane, with the number of the other panes behind it
    /// (`web-1 +3`).
    pub fn tab_titles(&self) -> Vec<crate::chrome::Tab> {
        let home = self.home_tab();
        let mut out = Vec::with_capacity(
            self.tabs.len()
                + usize::from(home)
                + usize::from(self.settings_tab)
                + usize::from(self.files_tab),
        );
        if home {
            out.push(crate::chrome::Tab {
                title: String::new(),
                color: None,
                active: self.active_tab == 0,
                kind: crate::chrome::SessionKind::Local,
                connected: false,
                home: true,
                // Home owns no session, so it can never be in the set — and a dot on
                // the pinned tab would claim there is a shell behind it.
                broadcast: false,
                agent: false,
            });
        }
        // The local tabs without a title of their own are numbered in order
        // ("Local", "Local 2", …): a strip of four tabs all called "Local" (or
        // the first called "emuterra") says nothing. A shell that
        // sets one (`OSC 0` / `OSC 2`, the usual `user@host: dir`) is named by it.
        let mut unnamed_locals = 0usize;
        out.extend(self.tabs.iter().enumerate().map(|(i, tab)| {
            let pane = self.panes.iter().find(|p| p.id == tab.focused);
            let mut title = tab
                .custom_title
                .clone()
                .unwrap_or_else(|| pane.map(|p| p.tab.title.clone()).unwrap_or_default());
            if let Some(p) = pane {
                let local = p.tab.kind == crate::chrome::SessionKind::Local
                    && matches!(p.origin, emuterra_session::layout::PaneOrigin::Local { .. });
                // Only the **default** names are replaced: "Local" (the `+` button) and
                // the program's own name the first tab starts with. A title somebody
                // chose (`retitle_active`, a restored layout) is left alone.
                let generic = tab.custom_title.is_none() && is_default_local_title(&p.tab.title);
                if local && generic {
                    let shell_title = p.session.terminal().title().trim();
                    if !shell_title.is_empty() {
                        // A console that titles itself by a **path** is named by
                        // the shell and the last folder (`pwsh — emuterra`), the full
                        // path going to the tooltip; a meaningful name is kept.
                        let program = match &p.origin {
                            emuterra_session::layout::PaneOrigin::Local { program } => {
                                program.as_deref()
                            }
                            _ => None,
                        };
                        let cwd = p.session.terminal().cwd().map(|c| c.path.as_str());
                        title = crate::tabs::local_tab_name(program, shell_title, cwd)
                            .unwrap_or_else(|| shell_title.to_string());
                    } else {
                        unnamed_locals += 1;
                        title = if unnamed_locals == 1 {
                            tr!("pane.local").to_string()
                        } else {
                            tr!("pane.local-numbered", "n" => &unnamed_locals.to_string())
                        };
                    }
                }
            }
            // The panes **behind** the focused one: `+3` is a tab of four panes.
            let others = tab.pane_count().saturating_sub(1);
            let mut title = if others > 0 {
                format!("{title} +{others}")
            } else {
                title
            };
            if tab.attention {
                title.insert_str(0, "! ");
            }
            let mut badge_ids = vec![tab.id];
            badge_ids.extend(tab.tree.leaves().into_iter().map(|id| id.get()));
            let agent = self
                .mcp_activity
                .badge_tool(std::time::Instant::now(), &badge_ids)
                .is_some();
            crate::chrome::Tab {
                title,
                color: tab.color.clone(),
                active: crate::tabs::tab_of_session(home, i) == self.active_tab,
                // The strip draws the session kind's icon and knows whether the session
                // is up. Both are **derived** from the pane's own session when it is
                // created (`Pane::new`) rather than passed in from the click, so a tab
                // can never be drawn as a local shell because a caller filled the field
                // in wrongly.
                kind: pane
                    .map(|p| p.tab.kind)
                    .unwrap_or(crate::chrome::SessionKind::Local),
                connected: pane.map(|p| p.tab.connected).unwrap_or(false),
                // Every session tab is a **session's** tab. The Home tab is built here,
                // and it is the only tab not owned by a pane — that is what "pinned"
                // means.
                home: false,
                // The **broadcast's selection**: the dot the strip draws while this
                // tab is in the set, whether or not the mode is on.
                broadcast: self.broadcast_tabs.contains(&i),
                agent,
            }
        }));
        // The **pages** are the strip's last tabs, and their **order** here is
        // their **indices**' order: the Settings page, the Files page, the Help
        // page, the Diagnostics page, the Commands page — the list
        // `tabs::Pages::kinds()` is. A title pushed in another order is a title
        // over another page's tab, and clicking it opens that page.
        //
        // The **Settings page**, last. It owns no session, so it
        // carries the neutral kind and `connected: false` — nothing reads either
        // for it — and it is **not** `home`, which is what gives it a title, its
        // own icon and the close cross the mockup shows.
        if self.settings_tab {
            out.push(crate::chrome::Tab {
                // The catalogue's word, the same one the window's *Settings* button
                // says, so the tab and the button that opened it are one name.
                title: emuterra_session::tr!("settings-page.tab-title"),
                color: None,
                active: self.active_tab == self.settings_tab_index().unwrap_or(usize::MAX),
                kind: crate::chrome::SessionKind::Settings,
                connected: false,
                home: false,
                broadcast: false,
                agent: false,
            });
        }
        // The **Files page**, last — after the sessions and after the Settings
        // page, so opening it moves no session tab. It owns
        // no session, so it carries the neutral kind.
        if self.files_tab {
            out.push(crate::chrome::Tab {
                // The catalogue's word, the same one the window's *Files…* row
                // says, so the tab and the button that opened it are one name.
                title: emuterra_session::tr!("transfer-queue.files"),
                color: None,
                active: self.active_tab == self.files_tab_index().unwrap_or(usize::MAX),
                kind: crate::chrome::SessionKind::Files,
                connected: false,
                home: false,
                broadcast: false,
                agent: false,
            });
        }
        // The **Help page**, last — after the sessions and after the other
        // pages, so opening it moves no session tab. It
        // owns no session, so it carries the neutral kind.
        if self.help_tab {
            out.push(crate::chrome::Tab {
                // The catalogue's word, the same one the window's *Help* menu
                // row says, so the tab and the row that opened it are one name.
                title: emuterra_session::tr!("help-page.tab-title"),
                color: None,
                active: self.active_tab == self.help_tab_index().unwrap_or(usize::MAX),
                kind: crate::chrome::SessionKind::Help,
                connected: false,
                home: false,
                broadcast: false,
                agent: false,
            });
        }
        // The **Diagnostics page**, last — after the sessions and after the
        // other pages, so opening it moves no session tab.
        // It owns no session, so it carries the neutral kind.
        if self.diagnostics.is_some() {
            out.push(crate::chrome::Tab {
                // The catalogue's word, the same one the window's *Tools* menu
                // row says, so the tab and the row that opened it are one name.
                title: emuterra_session::tr!("diagnostics-page.tab-title"),
                color: None,
                active: self.active_tab == self.diagnostics_tab_index().unwrap_or(usize::MAX),
                kind: crate::chrome::SessionKind::Diagnostics,
                connected: false,
                home: false,
                broadcast: false,
                agent: false,
            });
        }
        // The **Commands page**, last — after the sessions and after the other
        // pages, so opening it moves no session tab. It
        // owns no session, so it carries the neutral kind.
        if self.commands_page.is_some() {
            out.push(crate::chrome::Tab {
                // The catalogue's word, the same one the window's *Terminal*
                // menu row says, so the tab and the row that opened it are one
                // name.
                title: emuterra_session::tr!("commands-page.tab-title"),
                color: None,
                active: self.active_tab == self.commands_tab_index().unwrap_or(usize::MAX),
                kind: crate::chrome::SessionKind::Commands,
                connected: false,
                home: false,
                broadcast: false,
                agent: false,
            });
        }
        // The **Hosts page**, last — after the sessions and after the other
        // pages, so opening it moves no session tab. It owns no session, so
        // it carries the neutral kind.
        if let Some(index) = self.hosts_tab_index() {
            out.push(crate::chrome::Tab {
                // The catalogue's word, the same one the window's *Manage
                // hosts…* row says, so the tab and the row that opened it
                // are one name.
                title: emuterra_session::tr!(crate::hosts_page::TITLE).to_string(),
                color: None,
                active: self.active_tab == index,
                kind: crate::chrome::SessionKind::Hosts,
                connected: false,
                home: false,
                broadcast: false,
                agent: false,
            });
        }
        // The **Keybindings page**, last — after the sessions and after the
        // other pages.
        if let Some(index) = self.keybindings_tab_index() {
            out.push(crate::chrome::Tab {
                title: emuterra_session::tr!(crate::keybindings_page::TITLE).to_string(),
                color: None,
                active: self.active_tab == index,
                kind: crate::chrome::SessionKind::Keybindings,
                connected: false,
                home: false,
                broadcast: false,
                agent: false,
            });
        }
        // The **form page**, last — after the sessions and after the other
        // pages, so opening it moves no session tab. It owns no session, so it
        // carries the neutral kind.
        if let Some(index) = self.form_page_tab_index() {
            out.push(crate::chrome::Tab {
                // The **page's own title** — the panel's own words, so the tab
                // says which form it is.
                title: self
                    .modal
                    .as_ref()
                    .map(|m| m.title.clone())
                    .unwrap_or_default(),
                color: None,
                active: self.active_tab == index,
                kind: crate::chrome::SessionKind::Form,
                connected: false,
                home: false,
                broadcast: false,
                agent: false,
            });
        }
        out
    }
}
impl TerminalApp {
    /// What the bottom bar says about the active pane, right now.
    ///
    /// ## Why this is a function and not six fields in `frame_parts`
    ///
    /// The bar answers "what is this window showing?", and every answer is a fact about
    /// the **active pane's session** — its kind, its name, how far back the view is. Six
    /// of them inline in the frame would be six expressions spread over twenty lines, and
    /// a caller reading the frame could not tell which of them came from where. It is also
    /// the shape a test can ask about without a window.
    pub fn status_strip(&self, _time: &str) -> StatusStrip {
        let pane = self.active_pane();
        let renderer_name = if crate::software::forced_cpu_path().is_some()
            || crate::software::gpu_adapter().is_none()
        {
            "CPU"
        } else {
            "GPU"
        };
        let shown_note = self.shown_note();
        let status_note = if self.opening_note.as_deref() == Some(shown_note) {
            ""
        } else {
            shown_note
        };
        // The **chain**, when the session went through one: the bar shows
        // `k8s-1 → docker-1 → host` — the hops and the host, in the order
        // they are used. The chain **replaces** the endpoint, because the
        // endpoint is the last hop of it and a bar that printed both would
        // say the same thing twice.
        let chain = pane.map(|p| p.session.chain().to_vec()).unwrap_or_default();
        // The **serial** facts of the session, when it is a device. The
        // **device** is the endpoint — the bar says `COM3 115200 8N1` — and
        // the line is the other half of the same fact.
        let serial = pane.and_then(|p| p.session.serial_status());
        let endpoint = if let Some(status) = &serial {
            status.port.clone()
        } else if chain.len() > 1 {
            chain.join(" → ")
        } else {
            // A local shell's default title is the catalogue's word **now**: a title
            // stored in another language, or the English "Local", would say "Local" on the
            // strip while the tab says "Lokalno".
            pane.map(|p| {
                if is_default_local_title(&p.tab.title)
                    && matches!(p.origin, emuterra_session::layout::PaneOrigin::Local { .. })
                {
                    tr!("pane.local").to_string()
                } else {
                    p.tab.title.clone()
                }
            })
            .unwrap_or_else(|| self.path_label.clone())
        };
        let remote = pane.is_some_and(|p| p.session.is_remote());
        // The scrollback offset: `Some(n)` while the viewport is `n` lines above the live
        // bottom, and `None` at the bottom. `viewport_top` is the **grid's** own answer,
        // so the number on the bar is the number the wheel moved and not a second
        // counter this window keeps beside it.
        let scrolled = pane
            .map(|p| p.session.terminal().viewport_top())
            .unwrap_or(0);
        StatusStrip {
            focused: false,
            // `None` is a **local shell**, not a failure: a red dot on `bash` would be
            // the window reporting a fault about itself. `Some(false)` is a connection
            // that was asked for and refused, which is a different fact with a different
            // answer to give.
            connected: if let Some(status) = &serial {
                // A device is **up** or **down**, and the dot says which: a
                // disconnected device is a status and not a closed tab.
                Some(status.connected)
            } else if pane.is_some_and(|p| p.origin.is_host()) {
                // A host's tab says what **its own** connection is: a failed
                // attempt has its own tab, and the red dot never lands on the
                // tab of another session.
                pane.map(|p| p.tab.connected)
            } else if remote {
                Some(!self.session_failed)
            } else {
                None
            },
            endpoint,
            // **Empty, and it says so.** The user and the endpoint come from the
            // `ResolvedHost` the connector resolved, and `Connector` hands back a
            // `Session` — a live channel with no memory of the config it came from. So
            // the bar names the alias, and `bottom_bar_texts` drops the separator when
            // there is no user rather than printing a dangling " · ". Carrying the
            // resolved host on the `Session` would fix it.
            user: String::new(),
            history: (scrolled > 0).then_some(scrolled),
            // The note, and — when there is nothing to say — the reason the theme could
            // not be read. `chrome.theme_problem` has been on the strip since the role
            // refactor and it is the one message a person needs and cannot act on
            // blindly, so it takes the note's place rather than a fourth column.
            //
            // `shown_note` and not `note`: a **transient** note is dropped the moment it
            // expires, and `bottom_bar_texts` drops an empty note, so nothing has to
            // remember to clear it.
            note: if let Some((first, _)) = &self.chord_pending {
                // A pending chord prefix is the thing the next press depends on, so it
                // is said before anything else.
                let shown = key_label(first);
                tr!("status.chord-pending", "key" => shown.as_str())
            } else if let Some(fault) = &self.binding_fault {
                // The **fault** first, for the reason [`Self::note`] gives.
                fault.clone()
            } else if let Some(macro_note) = self.macro_status() {
                // The **macro** — *recording*, *paused at a password prompt* or
                // *playing* — is said **before** the ordinary note, because it
                // is a state the person has to know about while they type: a
                // window that records a password without saying it is recording
                // is the failure this whole feature exists to prevent.
                //
                // The **recorded bytes are not among them**: the strip is drawn
                // over the terminal, and a secret that reached it would be a
                // secret in the window's own scrollback.
                macro_note
            } else if let Some(backlog) = serial
                .as_ref()
                .filter(|s| s.connected)
                .filter(|s| s.backlog > 0)
            {
                // A device that is **not taking output** is said on the bar:
                // the bytes are safe and they are late, and a person who
                // pasted a screenful into a device that stopped listening
                // must know that the device is behind.
                let bytes = backlog.backlog.to_string();
                tr!(
                    "serial.backlog",
                    "port" => backlog.port.as_str(),
                    "bytes" => bytes.as_str()
                )
            } else if let Some(disconnected) = serial.as_ref().filter(|s| !s.connected) {
                // A **disconnected device** is said on the bar, with the
                // reason the port gave: a person who unplugged a cable needs
                // to know what the program saw, and "disconnected" alone does
                // not say whether the device is gone or the line is wrong.
                match &disconnected.reason {
                    Some(reason) => tr!(
                        "serial.disconnected-reason",
                        "port" => disconnected.port.as_str(),
                        "reason" => reason.as_str()
                    ),
                    None => tr!("serial.disconnected", "port" => disconnected.port.as_str()),
                }
            } else if status_note.is_empty() {
                self.chrome.theme_problem.clone().unwrap_or_default()
            } else {
                status_note.to_string()
            },
            // The mode and **the count of panes it would reach** — the panes of the
            // **selected tabs**, which is the same number
            // [`Self::write_targets_for`] hands out, so the bar cannot count
            // differently from the keyboard. `None` while it is off, because
            // "broadcast is on over no panes" and "broadcast is off" are different
            // sentences and the bar must not print either for the other. The **tab
            // count**: the sessions a keystroke reaches — the selection **plus the
            // focused tab when it is excluded**. The ordinary window's split tab
            // still receives with **all** its panes, which is the per-pane scope
            // the bar does not confuse with this one: the number here is the number
            // of sessions reached.
            broadcast: self.broadcast.then(|| self.broadcast_scope_tabs().len()),
            mcp_call: self.mcp_activity.in_flight(),
            // The URL the pointer is over. It is a **hover** and not a note:
            // the note goes away by itself, and this must go away the moment
            // the pointer moves off the URL.
            hover_url: self.hover_url.clone(),
            // Working directories remain available through the session's own details,
            // but do not turn the status strip into a path ticker.
            path: None,
            // The **serial line** in force (`115200 8N1`), when the session is
            // a device — the second half of `COM3 115200 8N1`.
            serial: serial.as_ref().map(|status| status.line.clone()),
            // The last **timed** round trip of an SSH session; `None` for a local
            // shell, a serial line and a connection that has not answered yet — and
            // then the strip draws no cell (never `0 ms`).
            latency_ms: pane
                .and_then(|p| p.session.link_stats())
                .and_then(|link| link.rtt_ms()),
            // The legacy algorithm the session **negotiated** (the profile's own
            // list, asked of what was agreed), `None` for a modern session.
            legacy: self.chrome.legacy_algorithm(
                pane.and_then(|p| p.session.link_stats())
                    .and_then(|link| link.legacy_algorithm()),
            ),
            // The tunnels that are **running** — the number the Tunnels panel's rows
            // say, read from the same panel so the strip cannot count differently.
            tunnels: self.tunnel_panel.running_count(),
            // Whether there is a note to read in **full**: the `Details` cell
            // is a target, and a target that opens an empty panel is a button
            // that does nothing.
            has_details: !self.status_log.is_empty(),
            recording: self
                .macro_recorder
                .as_ref()
                .map(|recorder| recorder.name().to_string()),
            time: emuterra_session::tr!("status.renderer", "name" => renderer_name),
        }
    }

    /// The chrome for one frame: the layout, the window's contents, and the
    /// clock.
    ///
    /// The clock is read **here**, per frame, rather than once at construction: a
    /// status strip that shows the time the window opened is a broken clock.
    ///
    /// The hit map comes back **with** the chrome and is not recomputed by the click
    /// handler, because the two must agree on where a button is and the only way to
    /// guarantee that is to have one answer.
    pub(super) fn frame_parts(&mut self, size: (u32, u32)) -> FrameParts {
        // The **counter** is the proof that a frame which changed one cell did
        // not rebuild the chrome: the number does not move, and a test reads
        // it without a surface.
        self.chrome_builds = self.chrome_builds.saturating_add(1);
        // The sidebar's auto-collapse is decided **before** the layout is built, so this
        // frame's bands and grid already reflect a crossing of the working width. It acts
        // only on a resize across it, never on a steady size.
        self.sync_sidebar_auto_collapse(size);
        let l = self.layout_for(size);
        // **Before** the state, which borrows `self`: the Home tab's content is one of
        // the fields `ChromeState` holds a reference to, and this assignment needs
        // `&mut self`.
        self.frame_resize(size);
        // Hoisted out of the closure below for the same borrow reason: a method call
        // borrows **all** of `self`, and edition 2021's disjoint closure captures only
        // help once there is no `*self` call inside.
        let home_hosts = self.host_count();
        // The rows of the sessions that are **open** carry the live dot, and the
        // dot is the window's own fact about its own panes.
        //
        // **Here** and not in the refresh: the dot is the chrome's own state,
        // and the chrome is built when the parts are built.
        self.mark_open_rows();
        // The pane's **view** for the painter. Built here and not in the
        // painter, for the reason the search marks are: the rows that are on the
        // screen are a fact about the pane, and a painter that worked them out
        // would be a second copy of a decision this window owns.
        self.sftp_view = self.sftp_pane_view();
        // The `Vec` is a local because `ChromeState::search` borrows it for as long as
        // the state lives.
        let search_marks = if self.search_open {
            self.search_marks()
        } else {
            Vec::new()
        };
        let search = Self::frame_search_bar(
            self.search_open,
            &self.search,
            self.chrome.search_regex,
            self.chrome.search_case_sensitive,
            self.search_position(),
            self.search_highlight_in(&l),
            &search_marks,
        );
        // The `Vec` is a local because `ChromeState::dividers` borrows it for as
        // long as the state lives.
        let dividers = self.split_dividers(size);
        // Borrowed for the reason `dividers` above is: the painter must not be told
        // a rectangle that is not the one the grid is drawn in, and the scrollbar's
        // track is read out of this list.
        let pane_headers = self.pane_headers(size);
        let pane_bands = self.frame_pane_bands(size, &pane_headers);
        // The **macros panel**'s view — the macros of this machine, the
        // selected one and whether a recording is running. A **local**
        // because `ChromeState::macros` borrows it for as long as the state
        // lives, and it is built here so the painter cannot show a panel the
        // application does not believe in.
        let macro_view = self.frame_macro_view();
        // The **grid**, when tiles are showing. A **local** for the reason
        // `macro_view` is: `ChromeState::tiles` borrows it, and it is built here
        // so the painter and the hit map cannot read different grids.
        let tiles_view = self.tiles_view();
        // The sidebar's transfer line: what is queued, in one line.
        let transfer_line = self
            .files
            .as_ref()
            .and_then(|tab| crate::app::files::sidebar_transfer_line(tab.queue.rows()));
        // The **Settings page**, when its tab is what is showing. The layout is
        // measured **here**, once, and both the painter and the hit map read it — the
        // same rule `pane_bands` and `dividers` keep, and the reason a page's control
        // cannot be drawn at one place and clicked at another. The groups are a local
        // for the same reason `search_marks` is: the state borrows them for as long
        // as it lives.
        let settings_groups = self.settings_page.rows(
            emuterra_session::sections::SECTIONS
                .get(self.settings_page.category)
                .copied()
                .unwrap_or(""),
            &self.settings,
        );
        let settings_layout = self.settings_page_is_shown().then(|| {
            let m = chrome::Measurer::new(&self.faces.ui, self.chrome.font_px);
            crate::settings_page::page_layout(
                &l.terminal,
                &m,
                &self.chrome,
                &self.settings,
                &self.settings_page,
                &settings_groups,
            )
        });
        let settings_page = settings_layout
            .as_ref()
            .map(|layout| chrome::SettingsPageView {
                page: &self.settings_page,
                settings: &self.settings,
                groups: &settings_groups,
                layout,
            });
        // The **Files page**, when its tab is what is showing. The layout is
        // measured **here**, once, and both the painter and the hit map read
        // it — the same rule the Settings page's own layout keeps, and the
        // reason a page's row cannot be drawn at one place and clicked at
        // another.
        let files_frame = self.files_page_frame(l.terminal);
        // The **Help page**, when its tab is what is showing. The layout is
        // measured **here**, once, and both the painter and the hit map
        // read it — the same rule the Settings page and the Files page
        // keep.
        let help_page = self.help_page_model();
        let help_layout = help_page.as_ref().map(|page| {
            let m = chrome::Measurer::new(&self.faces.ui, self.chrome.font_px);
            chrome::help_page_layout(l.terminal, &self.chrome, &m, page)
        });
        let help_view = match (help_page.as_ref(), help_layout.as_ref()) {
            (Some(page), Some(layout)) => Some(chrome::HelpPageView { page, layout }),
            _ => None,
        };
        let files_view = files_frame
            .as_ref()
            .map(|(page, layout)| chrome::FilesPageView {
                page,
                layout,
                float: self
                    .sftp_float
                    .as_ref()
                    .filter(|float| float.owner.is_page()),
            });
        // The **form page**, when its tab is what is showing. The layout is
        // measured **here**, once, and both the painter and the hit map read
        // it — the same rule the other pages keep.
        //
        // The content is the **panel's own**: the rows, the focus and the
        // title are the open panel's, and the page is the container.
        let form_panel = if self.form_page_is_shown() {
            self.modal.as_ref()
        } else {
            None
        };
        let form_layout = form_panel.as_ref().map(|panel| {
            let m = chrome::Measurer::new(&self.faces.ui, self.chrome.font_px);
            chrome::form_page_layout(l.terminal, &self.chrome, &m, &panel.rows, self.modal_scroll)
        });
        let form_view = match (form_panel.as_ref(), form_layout.as_ref()) {
            (Some(panel), Some(layout)) => Some(chrome::FormPageView {
                title: &panel.title,
                rows: &panel.rows,
                focus: Some(panel.focus),
                layout,
                // The **open list** of a select row: the window's **one**
                // list, the same one the Settings page's choices open.
                select_popup: panel.select_popup.as_ref(),
            }),
            _ => None,
        };
        // The **Diagnostics page**, when its tab is what is showing. The
        // layout is measured **here**, once, and both the painter and the hit
        // map read it — the same rule the Settings page and the Files page
        // keep.
        let diagnostics_page = self.diagnostics_page_model();
        let diagnostics_layout = diagnostics_page
            .as_ref()
            .map(|page| self.diagnostics_page_layout(page));
        let diagnostics_view = match (diagnostics_page.as_ref(), diagnostics_layout.as_ref()) {
            (Some(page), Some(layout)) => Some(chrome::DiagnosticsPageView {
                rows: &page.rows,
                findings: page.findings,
                summary: &page.summary,
                selected: page.selected,
                layout,
                region: page.region,
                empty: page.empty.as_ref(),
            }),
            _ => None,
        };
        // The **Hosts page**, when its tab is what is showing. The layout is
        // measured **here**, once, and both the painter and the hit map read
        // it — the same rule the other pages keep.
        let hosts_page = self.hosts_page_view();
        // The **Keybindings page**, when its tab is what is showing.
        let keybindings_page = self.keybindings_page_view();
        // The **Commands page**, when its tab is what is showing. The layout
        // is measured **here**, once, and both the painter and the hit map
        // read it — the same rule the other pages keep.
        let commands_page = self.commands_page_model();
        let commands_layout = commands_page
            .as_ref()
            .map(|page| self.commands_page_layout(page));
        let commands_view = match (commands_page.as_ref(), commands_layout.as_ref()) {
            (Some(page), Some(layout)) => Some(chrome::CommandsPageView {
                rows: &page.rows,
                summary: &page.summary,
                selected: page.selected,
                layout,
                region: page.region,
                empty: page.empty.as_ref(),
            }),
            _ => None,
        };
        // The bar's titles are read from the catalogue **here**, per frame: a
        // cached copy would freeze the language the window started in, and a
        // language installed after that could never reach the bar. Seven `tr!`
        // reads are cheaper than the invalidation a cache would need.
        let menu = crate::menu_bar::titles();
        let shell_choice_labels: Vec<String> = self
            .local_shell_choices
            .iter()
            .map(|choice| match (choice.label_key, choice.label.as_deref()) {
                (Some(key), _) => tr!(key),
                (_, Some(label)) => label.to_owned(),
                _ => String::new(),
            })
            .collect();
        // The **tunnels panel's** keyboard: the place the focus ring is drawn
        // on the panel's rows. It is the panel's own answer, so the painter
        // and the click handler read the same one.
        self.tunnel_panel.set_keyboard(self.panel_keyboard());
        // The **frame's** own values, gathered for the chrome's state.
        //
        // The state borrows the window's fields and these values, and the
        // painter and the hit map must read the **same** state — so they are
        // gathered in one list and the state is built from it.
        let parts = FrameChrome {
            menu: &menu,
            tabs: &self.tab_titles(),
            shell_choice_labels: &shell_choice_labels,
            dividers: &dividers,
            pane_bands: &pane_bands,
            toolbar: &self.toolbar,
            overlay: &self.overlay_lines,
            context: self.context.as_ref(),
            menu_bar: self.menu_bar.as_ref(),
            tree: if l.sidebar.is_empty() {
                &[]
            } else {
                &self.tree
            },
            sftp: self.sftp_view.as_ref(),
            tunnels: Some(&self.tunnel_panel),
            macros: Some(&macro_view),
            uncollapsed: self.filtered_rows.as_deref().unwrap_or(&self.all_rows),
            sessions_empty: self.bookmarks_empty.as_ref(),
            tiles: tiles_view.as_ref(),
            sidebar_search: self
                .filtered_rows
                .as_ref()
                .map(|_| &self.search_view)
                .filter(|_| self.filter_open || !self.filter.value().is_empty()),
            sidebar_filter: crate::app::sidebar_filter_view(
                &self.filter,
                self.filter_open,
                self.focus == Focus::Filter,
            ),
            transfer_line: transfer_line
                .as_ref()
                .map(|(text, share)| (text.as_str(), *share)),
            home: Self::frame_home(
                self.home_tab(),
                self.active_tab,
                &self.settings,
                &self.recent_connections,
                self.ssh_config_path.as_deref(),
                &self.onboarding,
                home_hosts,
            ),
            search,
            settings_page,
            files_page: files_view,
            help_page: help_view,
            diagnostics_page: diagnostics_view,
            commands_page: commands_view,
            hosts_page,
            keybindings_page,
            form_page: form_view,
            modal: self
                .modal
                .as_ref()
                // Not while a dialog window shows it: the panel is **one** place
                // at a time, and a sheet painted under the dialog would also put
                // its buttons in this window's hit map.
                .filter(|_| self.panel_container == PanelContainer::Sheet && !self.dialog_open)
                .map(|m| chrome::ModalPanel {
                    title: &m.title,
                    rows: &m.rows,
                    help_visible: self.popup_help_visible(),
                    scroll: self.modal_scroll,
                    origin: self.modal_origin,
                    icon: self.modal_icon,
                    // `None` for a read-only panel, so the painter draws no edge and no caret
                    // where there is nothing to type into — the same answer for a heading the
                    // focus landed on and for a panel with no focusable row at all. Every
                    // focusable row has one: the list, the select, the link and the tabs
                    // without a ring would be stops nobody can see, as in a host-key
                    // dialog. Nothing while the close control has it.
                    focus: m
                        .focused()
                        .filter(|r| r.focusable() && !m.close_focused())
                        .map(|_| m.focus),
                    close_focused: m.close_focused(),
                    // The **open list** of a select row.
                    select_popup: m.select_popup.as_ref(),
                }),
            notices: self.notices.live(),
            alt_held: self.alt_is_held(),
            hovered: self.demo_hover.or(self.hovered),
            pressed: self.pressed,
            shell_choice_selected: self.local_shell_choice_selected,
            shell_choice_open: self.local_shell_choice_open,
            selected_row: self.search_choice().or(self.selected_row),
            tree_has_keyboard: self.focus == Focus::Tree,
            focused_tab: self.tab_cursor,
            focused_side_tab: (self.focus == Focus::SideTabs).then_some(self.side_tab_cursor),
            tab_scroll: self.tab_scroll,
            status: chrome::StatusStrip {
                focused: self.focus == Focus::Status,
                ..self.status_strip("")
            },
            side_tab: self.side_tab,
            scrollbar: chrome::Scrollbar {
                history: self.active_scrollback_len(),
                rows: self.page_rows(),
                viewport_top: self.viewport_top(),
                unseen: self.unseen_lines(),
                visible: !self.settings_page_is_shown()
                    && chrome::scrollbar_visible(
                        &self.chrome.scrollbar,
                        self.viewport_top() > 0,
                        self.scroll_elapsed_ms(),
                        self.chrome.scrollbar_fade_ms,
                    ),
            },
            tooltip: self
                .drop_preview_tooltip()
                .or_else(|| self.files_drag_preview_tooltip())
                .or_else(|| self.tooltip()),
        };
        let state = chrome_state_for_frame(parts);
        // The **hit map** and the **accessibility tree**, built from the very
        // state the painter draws from — so the tree and the picture cannot
        // disagree about what the window shows.
        //
        // `None` when nobody is listening: the tree names every row the sidebar
        // shows, and a window nobody is reading pays nothing for it.
        let (map, tree) = self.frame_map_and_tree(&state, &l);
        // **Disjoint fields, spelled out.** `state` borrows `&self.search_view`, the frame's `menu`
        // local and `&self.tree`; the icon resolver needs `&mut self.window`. Passing the fields
        // rather than `&mut self` is what lets the compiler see that those do not overlap — `&mut
        // self` would borrow all of `self` and the two would conflict, correctly. It is **1.0**
        // when nothing is animating, so a window that draws without starting an animation draws the
        // final state: that is the whole of the reduced-motion answer, and it is why the person's
        // own `ui.animations = false` and the operating system's own answer produce the **same**
        // drawing. The frame **times** the motion it takes — the same frame-timing path that
        // records the frame's own `Metrics` — and says how many animations were running, so the F12
        // overlay can answer "what is the animation worth" without a second clock.
        let motion_at = std::time::Instant::now();
        let fade = self.motion_progress(motion_at);
        self.perf.record_motion(
            motion_at.elapsed(),
            usize::from(self.motion_next_frame(motion_at).is_some()),
        );
        let (table_columns, table_width, table_policy) = self.modal.as_ref().map_or_else(
            || (Vec::new(), None, Vec::new()),
            |m| {
                (
                    m.column_widths.clone(),
                    m.table_width,
                    m.table_columns.clone(),
                )
            },
        );
        let mut painted = Self::paint_chrome(
            &mut self.window,
            &self.faces.ui,
            &self.chrome,
            &state,
            &l,
            &map,
            fade,
            &table_columns,
            table_width,
            &table_policy,
        );
        // The **drop target** and the **drag between the panes**: the marks that
        // say where a dragged file would land, **before** the person lets go.
        self.paint_drop_marks(&mut painted, &map);
        // The marks of a **tree row being carried**: the lit folder, the
        // insertion line and the ghost.
        if let Some(view) = self.tree_drag_view() {
            super::tree_drag::paint_marks(&view, &map, &self.chrome, &self.faces.ui, &mut painted);
        }
        self.paint_frame_images(&mut painted, &l);
        FrameParts {
            size,
            chrome: painted,
            map,
            tree,
        }
    }

    /// The scrollback search's **bar**.
    ///
    /// ## Why it is **no closure**
    ///
    /// A closure over `self` borrows all of `self`, and `paint_chrome` needs
    /// `&mut self.window` — so the fields are named one by one, and the bar is
    /// built from them.
    #[allow(clippy::too_many_arguments)]
    fn frame_search_bar<'a>(
        search_open: bool,
        search: &'a crate::field::Field,
        regex: bool,
        case_sensitive: bool,
        count: Option<(usize, usize)>,
        highlight: Option<chrome::Band>,
        marks: &'a [chrome::SearchTick],
    ) -> Option<chrome::SearchBar<'a>> {
        if !search_open {
            return None;
        }
        Some(chrome::SearchBar {
            needle: search.value(),
            // The **field's** caret: the bar draws it where the person is
            // typing and not after the last shown character.
            caret: search.caret(),
            regex,
            case_sensitive,
            count,
            ticks: marks,
            highlight,
        })
    }

    /// The **Home tab**'s content area.
    ///
    /// The Home page, and **only** when Home is the tab being shown. The same
    /// three conditions `home_content` asks about, spelled out here so the
    /// borrow is on the two `str` fields rather than on all of `self` — see
    /// `home_content`'s own doc for why that matters.
    ///
    /// The fields are named one by one, and not `&self`, for the reason the
    /// frame's own doc gives: a borrow of all of `self` would conflict with the
    /// icon resolver's `&mut self.window`.
    #[allow(clippy::too_many_arguments)]
    fn frame_home<'a>(
        home_tab: bool,
        active_tab: usize,
        settings: &'a emuterra_session::Settings,
        recent_connections: &'a [emuterra_session::recent_connections::RecentConnection],
        ssh_config_path: Option<&'a str>,
        onboarding: &'a crate::onboarding::Onboarding,
        home_hosts: usize,
    ) -> Option<chrome::HomeContent<'a>> {
        if !(home_tab && active_tab == 0) {
            return None;
        }
        let recent = if settings.bool_or_default("ui.recent_connections") {
            recent_connections
        } else {
            &[]
        };
        Some(home_content(
            home_hosts,
            ssh_config_path,
            chrome::QuickConnect::Hint,
            // The **first-run steps**: the very rows the window will act on,
            // so a step that is drawn and a step that is pressed are the
            // same step.
            onboarding.steps(),
            recent,
            settings.bool_or_default("ui.recent_connections"),
        ))
    }

    /// The window's **resize**, as the frame sees it.
    ///
    /// A **resize** (and the first frame, which is a resize from nothing)
    /// can put the active tab outside the strip's window. The window is not an
    /// "active tab changed" event, but the tab the person is looking at must
    /// not be the one the strip left behind.
    ///
    /// A smaller window must not strand a dragged panel. The geometry clamps
    /// every frame as well; this keeps the **stored** origin true so a window
    /// that grows again does not put the panel back outside.
    fn frame_resize(&mut self, size: (u32, u32)) {
        let resized = self.last_size != size;
        self.last_size = size;
        if resized {
            self.scroll_active_tab_into_view();
            self.reclamp_modal(size);
        }
    }

    /// Where each visible pane's grid is drawn, and which of them the keyboard
    /// is in.
    fn frame_pane_bands(
        &self,
        size: (u32, u32),
        pane_headers: &[chrome::PaneHeader],
    ) -> Vec<chrome::PaneBand> {
        self.pane_bands(size)
            .into_iter()
            .map(|(pane, band)| chrome::PaneBand {
                pane,
                band,
                active: Some(pane) == self.active_pane_index(),
                // The identity header: the same string the painter draws and
                // the accessibility tree names the pane with.
                header: pane_headers.iter().find(|h| h.pane == pane).cloned(),
            })
            .collect()
    }

    /// The **macros panel**'s view.
    ///
    /// The macros of this machine, the selected one and whether a recording is
    /// running — the panel's own answer, so the painter and the click handler
    /// read the same one.
    fn frame_macro_view(&self) -> chrome::MacroPaneView {
        chrome::MacroPaneView {
            rows: self.macro_names.clone(),
            selected: self.macro_selected,
            recording: self.is_recording(),
            scroll: self.macro_scroll,
            // The **keyboard's** place in the panel: the ring is drawn from
            // it, and it is `None` while the panel does not have the
            // keyboard.
            keyboard: self.panel_keyboard(),
        }
    }

    /// The **hit map** and the **accessibility tree**, built from the very state
    /// the painter draws from.
    ///
    /// The map says where every target is, and the tree names what the window
    /// shows — so the tree and the picture cannot disagree about where a button
    /// is, and the only way to guarantee that is to have one answer.
    ///
    /// The tree is `None` when nobody is listening: it names every row the
    /// sidebar shows, and a window nobody is reading pays nothing for it.
    fn frame_map_and_tree(
        &self,
        state: &ChromeState<'_>,
        l: &chrome::Layout,
    ) -> (chrome::HitMap, Option<crate::a11y::Tree>) {
        let (columns, table_width, table_policy) = self.modal.as_ref().map_or_else(
            || (Vec::new(), None, Vec::new()),
            |m| {
                (
                    m.column_widths.clone(),
                    m.table_width,
                    m.table_columns.clone(),
                )
            },
        );
        let map = chrome::with_table_layout_policy(&columns, table_width, &table_policy, || {
            chrome::hit_map(&self.faces.ui, l, &self.chrome, state, self.tree_scroll)
        });
        let tree = self.a11y_tree(state, &map);
        (map, tree)
    }

    /// The marks that say where a **dragged** file would land.
    ///
    /// The **drop target**: the destination folder row of a drag, marked with
    /// the accent ring — the row the files would land in, said **before** the
    /// person lets go of the drag. The band is the **map's** own: the row is
    /// drawn where the map says it is, so the mark cannot name a row the painter
    /// did not draw.
    ///
    /// The **drag between the panes**: the pane the files
    /// would land in wears the **accent ring** while the button is down. The
    /// Explorer drop's ring above marks a **row**; this one marks a **pane**,
    /// because a row carried from one pane to the other lands in that pane's
    /// folder.
    fn paint_drop_marks(
        &self,
        painted: &mut emuterra_termgpu::pipeline::Chrome,
        map: &chrome::HitMap,
    ) {
        if let Some(preview) = self.drag_files.preview() {
            if let Some(row) = preview.row {
                let wanted = match preview.region {
                    crate::drop_upload::DropRegion::FilesRemote(_) => Some(chrome::Hit::FilesRow(
                        crate::transfer_queue::PaneSide::Remote,
                        row,
                    )),
                    crate::drop_upload::DropRegion::SftpSidebar(_) => {
                        Some(chrome::Hit::SftpRow(row))
                    }
                    _ => None,
                };
                if let Some(wanted) = wanted {
                    let band = map
                        .files_hits
                        .iter()
                        .chain(map.sftp_rows.iter())
                        .find(|spot| spot.hit == wanted)
                        .map(|spot| spot.band);
                    if let Some(band) = band {
                        painted.rects.push(
                            emuterra_termgpu::pipeline::Rect::solid(
                                band.x, band.y, band.w, band.h, [0.0; 4],
                            )
                            .rounded(self.chrome.corner_radius)
                            .bordered(2.0 * self.chrome.scale, self.chrome.accent),
                        );
                    }
                }
            }
        }
        if let Some(side) = self.files_drag_target() {
            // Over a **folder row** the ring is that row's: the files land in
            // that folder, not in the pane's own.
            let folder_band = self.files_drag_target_folder().and_then(|name| {
                let index = self
                    .files
                    .as_ref()?
                    .pane(side)
                    .rows()
                    .iter()
                    .position(|row| row.entry.name == name)?;
                self.hits.as_ref()?.files_hits.iter().find_map(|spot| {
                    (spot.hit == chrome::Hit::FilesRow(side, index)).then_some(spot.band)
                })
            });
            if let Some(layout) = self.files_page_layout() {
                let band = folder_band.unwrap_or(match side {
                    crate::transfer_queue::PaneSide::Local => layout.local,
                    crate::transfer_queue::PaneSide::Remote => layout.remote,
                });
                painted.rects.push(
                    emuterra_termgpu::pipeline::Rect::solid(
                        band.x, band.y, band.w, band.h, [0.0; 4],
                    )
                    .rounded(self.chrome.corner_radius)
                    .bordered(2.0 * self.chrome.scale, self.chrome.accent),
                );
            }
        }
    }

    /// The design's **images** and their placeholders.
    ///
    /// They are added **after** the painter, because the painter draws the
    /// window's chrome and an inline image belongs to the session's grid. The
    /// cell→pixel arithmetic happens here, where the terminal's rectangle is
    /// known, so no other code has to know where the grid starts.
    fn paint_frame_images(
        &self,
        painted: &mut emuterra_termgpu::pipeline::Chrome,
        l: &chrome::Layout,
    ) {
        for q in &self.image_quads {
            painted.images.push(*q);
        }
        for (col, row, text) in &self.image_placeholders {
            if text.is_empty() {
                continue;
            }
            painted.labels.push(emuterra_termgpu::pipeline::Label {
                x: l.terminal.x + f32::from(*col) * self.metrics.cell_width,
                y: l.terminal.y + f32::from(*row) * self.metrics.cell_height,
                text: text.clone(),
                // The placeholder is drawn in the foreground colour of the
                // theme's text, at the same size as the grid's cells would be:
                // it is a piece of **text** where an image would be, and a
                // placeholder in a different typeface reads as a fault.
                color: self.chrome.text_primary,
                // So it is drawn in the **terminal's** face, not the chrome's:
                // it stands in for a cell of grid text.
                face: emuterra_termgpu::pipeline::FaceId::TERMINAL,
                px: self.metrics.glyph_px(),
            });
        }
    }

    /// [`chrome::paint`] with an icon resolver built from the window.
    ///
    /// ## Why it takes the fields and not `&mut self`
    ///
    /// Because of one borrow. `ChromeState` borrows `&self` — the menu, the toolbar, the
    /// tree, the quick-connect text — and the icon resolver needs `&mut self.window`,
    /// since it uploads textures. `&mut self` would borrow all of `self` and the two
    /// would conflict; naming the three fields it actually reads makes the
    /// non-overlap visible to the compiler, which is the whole of the change.
    ///
    /// ## Why the window is moved out and put back
    ///
    /// It does not have to be. `&mut Option<Window>` is enough to lend the window out and
    /// take it back, and the resolver's borrow ends before the frame is drawn. Moving the
    /// `Window` **out** of the option and back would also work, and would drop the window
    /// if the painter panicked — so this takes the option, moves nothing, and leaves the
    /// borrow to the resolver's own lifetime.
    ///
    /// ## The tint closure
    ///
    /// `ChromeConfig` already holds the six `icon_*` roles resolved from the theme, so
    /// the tint is [`crate::icons::tint_of`] and nothing re-reads `settings.toml` per
    /// icon.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_chrome(
        window: &mut Option<crate::window::Window>,
        font: &fontdue::Font,
        cfg: &chrome::ChromeConfig,
        state: &ChromeState<'_>,
        l: &chrome::Layout,
        map: &chrome::HitMap,
        fade: f32,
        table_columns: &[u32],
        table_width: Option<u32>,
        table_policy: &[crate::modal::ColumnSqueeze],
    ) -> emuterra_termgpu::pipeline::Chrome {
        chrome::with_table_layout_policy(table_columns, table_width, table_policy, || {
            match window.as_mut() {
                Some(w) => {
                    let mut resolve = w.icon_resolver(|role| crate::icons::tint_of(cfg, role));
                    chrome::paint_with_motion(font, &mut resolve, l, cfg, state, map, fade)
                }
                // No window: no device, no textures, and the frame is going nowhere. The
                // painter still runs, with no icons, so a test that builds an application
                // without a window gets the chrome it expects rather than nothing.
                None => {
                    let mut none = crate::icons::no_icons();
                    chrome::paint_with_motion(font, &mut none, l, cfg, state, map, fade)
                }
            }
        })
    }
}
impl TerminalApp {
    /// The window's scale, applied to the metrics and to the chrome.
    ///
    /// ## Why this is one function
    ///
    /// The effective scale — the window's scale factor multiplied by
    /// `ui.ui_scale`, or `ui.ui_scale` alone when `ui.dpi_aware` is off — is
    /// computed in **one** place (`emuterra_termgpu::scale::effective_scale`)
    /// and applied in **one** place (here). The terminal's cell, the chrome's
    /// bands, the icon raster size and the grid's column count all come from
    /// it, so a window whose text is at one scale and whose chrome is at
    /// another cannot happen: there is one number and it is used everywhere.
    ///
    /// ## What it touches
    ///
    /// The metrics (the cell size), the chrome (every length it draws in
    /// pixels), the renderer (the new metrics, which re-rasterise the atlas at
    /// the new cell height) and the panes (the grid is re-laid, and a pane
    /// whose cell count changed is told about it).
    pub(super) fn apply_scale(&mut self, surface_scale: f32) {
        // The window's own factor is **remembered**: a chrome rebuilt later — after a
        // settings change or an interface zoom — has to be built at the same surface
        // scale, and `winit` gives it to this function only.
        self.surface_scale = surface_scale;
        let (metrics, chrome) = scaled_window(
            &self.settings,
            self.metrics,
            surface_scale,
            self.chrome_zoom,
        );
        self.metrics = metrics;
        self.chrome = chrome;
        if let Some(w) = self.window.as_mut() {
            w.set_font_size(self.metrics);
        }
        // The grid follows the cell: a bigger cell is fewer columns.
        self.sync_size();
    }

    /// The chrome at the window's scale, `ui.ui_scale` and the **runtime zoom**.
    ///
    /// One function for the three callers that rebuild the chrome — start-up and a
    /// display-scale change ([`Self::apply_scale`]), a settings change
    /// ([`Self::apply_setting`]) and a zoom over a band that is not the terminal
    /// ([`Self::zoom_ui_by`]) — so `ui.ui_scale ×` the factor is applied in **one** place
    /// and a settings change does not quietly undo a live zoom (or keep a stale one).
    pub(super) fn chrome_with_zoom(&self, zoom: f32) -> ChromeConfig {
        let settings = &self.settings;
        let mut chrome = ChromeConfig::from_settings_with_scale(
            settings,
            chrome_scale(settings, self.surface_scale, zoom),
        );
        // The layout's one-cell floor is the measured cell, for the reason
        // `zoomed_state` gives: only the window knows the face.
        chrome.min_terminal_w = self.metrics.cell_width.max(0.0);
        chrome
    }
}
impl TerminalApp {
    /// Brings every pane to the grid `size` holds — if it is not the grid they are already
    /// at. Whether the PTY was asked to resize.
    ///
    /// The comparison against `applied` is what keeps a **drag** from sending a `SIGWINCH`
    /// per pixel: the child's `stty` and every full-screen program redraw on that signal,
    /// so a resize that has not changed the cell count must not raise it. A drag that
    /// crosses no cell boundary sends nothing at all, and
    /// `tests/splitter.rs::a_drag_that_crosses_no_cell_boundary_sends_no_resize` is what
    /// holds that.
    ///
    /// Split out of [`Self::sync_size`] — and away from the window's own `inner_size` — for
    /// exactly that reason: a test cannot build a window, and a rule that can only be
    /// checked with a display server is a rule nobody checks.
    pub(super) fn apply_size(&mut self, size: (u32, u32)) -> bool {
        let wanted = self.pane_grids(size);
        let wanted_pixels = self.pixel_sizes_for_grids(&wanted);
        if wanted == self.applied
            && wanted_pixels == self.applied_pixels
            && wanted.len() == self.panes.len()
        {
            return false;
        }
        // **The size each pane's program is at**, before this call. It is what
        // decides *which* programs are told: a pane whose size did not change
        // is not told, so a resize raises **one** `SIGWINCH` in the child whose
        // size changed and none in the others.
        let button_style = PaneButtonStyle::of(&self.chrome, true);
        let previous = std::mem::replace(&mut self.applied, wanted.clone());
        let previous_pixels = std::mem::replace(&mut self.applied_pixels, wanted_pixels.clone());
        // **Every** pane, not just the active one. A background tab holds a live
        // remote PTY whose `stty` is now wrong; resizing only the visible one leaves
        // full-screen programs wrapping at the old width when the person switches
        // back to it. And **each pane at its own size**: a split's two halves are
        // different widths, so one number for the whole window would leave the
        // narrower one wrapping at the other's width.
        for (i, (pane, (grid, pixels))) in self
            .panes
            .iter_mut()
            .zip(wanted.into_iter().zip(wanted_pixels))
            .enumerate()
        {
            if previous.get(i) != Some(&grid) || previous_pixels.get(i) != Some(&pixels) {
                let _ = pane
                    .session
                    .resize_with_pixels(grid.0, grid.1, pixels.0, pixels.1);
                // A pane the app wrote itself is written again at its new width.
                // — only a pane that is **not connected**: a live session is never
                // written over.
                if let Some((text, label)) = pane
                    .retry_button
                    .as_ref()
                    .filter(|_| !pane.tab.connected)
                    .and_then(|b| b.source.clone())
                {
                    let mut session = Session::placeholder(grid.0, grid.1);
                    pane.retry_button =
                        Self::write_pane_button(&mut session, text, label, button_style);
                    pane.session = session;
                }
            }
        }
        true
    }

    pub(super) fn pixel_sizes_for_grids(&self, grids: &[(u16, u16)]) -> Vec<(u32, u32)> {
        grids
            .iter()
            .map(|(cols, rows)| {
                let width = (f32::from(*cols) * self.metrics.cell_width)
                    .ceil()
                    .clamp(0.0, u32::MAX as f32) as u32;
                let height = (f32::from(*rows) * self.metrics.cell_height)
                    .ceil()
                    .clamp(0.0, u32::MAX as f32) as u32;
                (width, height)
            })
            .collect()
    }

    /// The grid **each** pane should be at, in pane order.
    ///
    /// The panes of the active tab get the grid that fits their own rectangle — which
    /// is a split's two different answers — and every other pane gets the whole
    /// terminal band, because a tab that is not on screen is not tiled: its panes are
    /// laid out as one session until it is looked at again, and it is resized then.
    pub(super) fn pane_grids(&self, size: (u32, u32)) -> Vec<(u16, u16)> {
        let whole = self.terminal_grid(size);
        let mut out = vec![whole; self.panes.len()];
        let l = self.layout_for(size);
        let panes = self.visible_panes(size);
        let count = panes.len();
        for vp in &panes {
            if vp.tile.is_some() {
                // MultiExec tiles are real terminal panes: the program's PTY
                // follows the tile's cell grid just like a split pane does.
                if let Some(slot) = out.get_mut(vp.pane) {
                    let band = self.pane_inner(vp, &l, count);
                    *slot = grid_size(
                        band.w.max(0.0) as u32,
                        band.h.max(0.0) as u32,
                        &self.metrics,
                    );
                }
                continue;
            }
            if let Some(slot) = out.get_mut(vp.pane) {
                let band = self.pane_inner(vp, &l, count);
                *slot = grid_size(
                    band.w.max(0.0) as u32,
                    band.h.max(0.0) as u32,
                    &self.metrics,
                );
            }
        }
        out
    }
}
impl TerminalApp {
    /// The **clock** of this frame — the status strip's time.
    ///
    /// A **capture's** clock is fixed, and the same rule the capture's own
    /// chrome follows: a picture that differs between two runs by the minute
    /// is a picture the gallery cannot judge.
    pub(super) fn frame_clock_now(&self) -> String {
        if self.capturing_a_picture() {
            crate::clock::from_unix(SHOT_CLOCK_UNIX).time()
        } else {
            crate::clock::now().map_or_else(String::new, |s| s.time())
        }
    }

    /// What **this** frame changes: the grid's cells and the pixels it may
    /// write.
    ///
    /// ## The three answers
    ///
    /// * An **ordinary** frame — one that something else asked for — changes
    ///   the whole surface, and carries no clip at all.
    /// * The **caret's** frame changes the **caret's cell** and nothing else:
    ///   one cell of the grid, and one cell of pixels.
    /// * The **clock's** frame changes the **status strip**, because the
    ///   clock is the strip's own text and it changes every second.
    ///
    /// ## Why the clock is in here and not in the caret's cell
    ///
    /// Because the clock is **not** in the terminal: it is in the strip at
    /// the bottom of the window, and a frame that redraws the caret's cell
    /// leaves the strip as it was — with the **old** second on it. So the two
    /// regions are far apart, and the clip is a **list** for that reason.
    pub(super) fn frame_clip(
        &self,
        size: (u32, u32),
        snaps: &[(usize, emuterra_termcore::Snapshot, (f32, f32))],
        caret_only: bool,
    ) -> emuterra_termgpu::pipeline::FrameClip {
        let full = emuterra_termcore::DamageRegion::Full;
        if !caret_only {
            return emuterra_termgpu::pipeline::FrameClip {
                cells: full,
                pixels: Vec::new(),
            };
        }
        // A caret clip is in one grid's cell coordinates and pixel origin. The
        // tile renderer draws several independent grids in the same frame, so
        // replaying that clip over all of them can erase or misplace other
        // panes. Until clips carry one region per grid, redraw the tiled frame.
        if self.in_tiles() {
            return emuterra_termgpu::pipeline::FrameClip {
                cells: full,
                pixels: Vec::new(),
            };
        }
        // The **active pane's** grid, and the place that pane's grid is
        // drawn.
        //
        // The **active** pane and not the first one: the caret is in the pane
        // the keyboard is in, and in a **split** every pane is drawn at its own
        // origin — a clip computed from the first pane's would name a cell in
        // the wrong place, and the caret would not blink there.
        let active = self.active_pane_index();
        let Some((_, snapshot, at)) = snaps
            .iter()
            .find(|(pane, _, _)| Some(*pane) == active)
            .or_else(|| snaps.first())
        else {
            return emuterra_termgpu::pipeline::FrameClip {
                cells: full,
                pixels: Vec::new(),
            };
        };
        // The **caret's neighbourhood**: the caret's cell and one cell on every
        // side, in the window's pixels — and the cells whose ink can reach it, two
        // on every side, in the grid's own cells.
        //
        // Not the caret's cell alone: a glyph's ink is not bound to its cell
        // (descenders overhang the row below), and the clip's background clear
        // wipes whatever lies inside it. With a clip of one cell the row above the
        // caret lost its descenders (`git` -> `ait`) on every blink. The pixels
        // are the three-by-three block; the cells are one ring wider because the
        // ring's own overhang lands in the block.
        let col = snapshot.cursor.col;
        let row = snapshot.cursor.row;
        let (cols, rows) = (snapshot.cols.max(1), snapshot.rows.max(1));
        let cells = emuterra_termcore::DamageRegion::Rect(emuterra_termcore::Rect::new(
            col.saturating_sub(2),
            row.saturating_sub(2),
            col.saturating_add(3).min(cols),
            row.saturating_add(3).min(rows),
        ));
        let near = emuterra_termgpu::pipeline::ClipRect::of_cell(
            col.saturating_sub(1),
            row.saturating_sub(1),
            &self.metrics,
            *at,
        );
        let far = emuterra_termgpu::pipeline::ClipRect::of_cell(
            col.saturating_add(1).min(cols - 1),
            row.saturating_add(1).min(rows - 1),
            &self.metrics,
            *at,
        );
        let mut pixels = vec![emuterra_termgpu::pipeline::ClipRect {
            x0: near.x0,
            y0: near.y0,
            x1: far.x1,
            y1: far.y1,
        }];
        // The **strip**, when the clock's second changed.
        if self.frame_clock != self.last_drawn_clock {
            let band = self.layout_for(size).status_bar;
            pixels.push(emuterra_termgpu::pipeline::ClipRect::of_band(
                band.x, band.y, band.w, band.h,
            ));
        }
        emuterra_termgpu::pipeline::FrameClip { cells, pixels }.clamped_to_surface(size.0, size.1)
    }

    /// The frame's **parts**, and whether they were **reused**.
    ///
    /// ## What a **caret's** frame reuses
    ///
    /// The chrome, the hit map and the tree of the last frame: a frame that
    /// changes one cell changes nothing in them, and building them again is a
    /// cost such a frame does not need to pay.
    ///
    /// ## The two exceptions
    ///
    /// The **clock**: the strip's time is in the chrome, and a frame that
    /// reused the chrome would leave the strip showing the second before
    /// last. And the **size**: the chrome is laid out against the window's
    /// size, and a window at another size has another chrome.
    ///
    /// ## Why the parts are **taken out** of the cache
    ///
    /// Because the frame **draws** them: the renderer takes the chrome by
    /// reference, and the window is borrowed mutably while it draws. The
    /// parts go back into the cache when the frame is done — [`Self::draw`]
    /// is the only caller that does that, and the door
    /// [`Self::frame_parts_for`] does it for a test.
    pub(super) fn frame_parts_cached(
        &mut self,
        size: (u32, u32),
        caret_only: bool,
        clock: &str,
    ) -> (FrameParts, bool) {
        let clock_changed = clock != self.last_drawn_clock;
        self.frame_clock = clock.to_string();
        // Where the images are depends on the scroll: they are recomputed for every frame,
        // and a frame whose images moved is not a caret's frame.
        let images_moved = self.refresh_image_quads();
        let reusable = caret_only
            && !images_moved
            && !clock_changed
            && self.frame_cache.as_ref().is_some_and(|p| p.size == size);
        let parts = if reusable {
            // INVARIANT: `reusable` is true only when `frame_cache` was
            // `is_some()` a few lines above, and nothing took it in between.
            self.frame_cache.take().expect("the cache is there")
        } else {
            self.frame_parts(size)
        };
        (parts, reusable)
    }

    /// The frame's **parts**, the way a frame builds them, and whether the
    /// chrome was **reused**.
    ///
    /// The **clock** is the caller's: the strip's time is the one thing in the
    /// chrome that changes without the window's own state changing, and a
    /// test that cannot say which second the frame shows cannot say whether
    /// the chrome was reused.
    ///
    /// The door is the step [`Self::draw`] takes, without a surface.
    pub fn frame_parts_for(
        &mut self,
        size: (u32, u32),
        caret_only: bool,
        clock: &str,
    ) -> FramePartsSummary {
        let (parts, reused) = self.frame_parts_cached(size, caret_only, clock);
        let summary = FramePartsSummary {
            reused,
            instances: parts.chrome.rects.len()
                + parts.chrome.labels.len()
                + parts.chrome.icons.len(),
        };
        self.last_drawn_clock = std::mem::take(&mut self.frame_clock);
        self.frame_cache = Some(parts);
        summary
    }

    /// The **clip** a frame that changes the caret's cell carries — the grid's
    /// cells and the pixels it may write.
    ///
    /// The door a test uses to ask what a caret's frame would write, without a
    /// surface to write it on.
    pub fn caret_only_clip(&mut self, size: (u32, u32)) -> emuterra_termgpu::pipeline::FrameClip {
        let snaps: Vec<(usize, emuterra_termcore::Snapshot, (f32, f32))> = self
            .pane_drawings(size)
            .into_iter()
            .map(|drawing| (drawing.pane, drawing.snapshot, drawing.at))
            .collect();
        self.frame_clip(size, &snaps, true)
    }

    /// The **clip** an ordinary frame carries — the whole surface, and the
    /// grid's own damage.
    ///
    /// The door a test uses to ask what a frame would write, without a surface
    /// to write it on. The clip is **the window's own**, so a test reads the
    /// frame the renderer is handed and not a copy of the rule.
    pub fn full_frame_clip(&self, size: (u32, u32)) -> emuterra_termgpu::pipeline::FrameClip {
        let snaps: Vec<(usize, emuterra_termcore::Snapshot, (f32, f32))> = self
            .pane_drawings(size)
            .into_iter()
            .map(|drawing| (drawing.pane, drawing.snapshot, drawing.at))
            .collect();
        self.frame_clip(size, &snaps, false)
    }

    /// How many times the **chrome** has been built.
    ///
    /// The number is the **proof** that a frame which changed one cell did
    /// not rebuild the chrome: it does not move.
    pub fn chrome_builds(&self) -> u64 {
        self.chrome_builds
    }

    /// The window's **state**, refreshed before a frame is built.
    ///
    /// ## Why it is not part of `frame_parts`
    ///
    /// Because a **caret's** frame does not build the parts: it reuses the
    /// last frame's chrome, its hit map and its tree. The answers that arrive
    /// while the window sits still — a worker's, a host's — are still
    /// **taken**, because a frame that did not take them would leave them
    /// waiting for a frame that never comes: the caret's blink is the only
    /// reason an idle window draws, and the answer would sit there until
    /// somebody typed.
    ///
    /// ## Why every answer asks for a frame
    ///
    /// Because an answer changes what the window shows, and the frame that
    /// shows it must be a **whole** one: the answer is not in the caret's
    /// cell, and a partial frame would leave it unseen.
    pub(super) fn frame_refresh(&mut self) {
        // The font selects' families, when the worker has finished; the frame
        // keeps asking for a redraw until it has.
        if self.take_font_families() || self.font_families.is_loading() {
            self.request_redraw();
        }
        // The Files page's lists keep their **cursor row** inside the pane's
        // band and the queue's scroll inside its rows, before the frame is
        // measured.
        self.files_keep_in_view();
        // The **tunnels panel**. What the runtime has said is taken first, for
        // the same reason the SFTP pane's answers are: a frame must never
        // **wait** for a host.
        if self.refresh_tunnels() {
            self.request_redraw();
        }
        // The **SFTP pane**. The answers that have arrived are taken first — a
        // frame must never **wait** for the network — and then the pane follows
        // the working directory the terminal reported, when
        // `sftp.follow_terminal_cwd` says it may.
        //
        // **Before** the search bar's borrow of the window, because the drain
        // needs `&mut self` and the search field's needle is a borrow of it.
        if self.collect_sftp_events() {
            self.request_redraw();
        }
        // The **sync panel's** answers — the plan over the server, the run
        // over the server and the text diff of a pair whose one side is
        // remote. The drain is **not** a wait: a frame must never block on a
        // network.
        if self.collect_sync_events() {
            self.request_redraw();
        }
        // The **edit worker's** answers — the fetch, the save and the
        // conflict. The drain is **not** a wait: a frame must never block
        // on a network.
        if self.collect_edit_events() {
            self.request_redraw();
        }
        // The **drop worker's** answers — the bytes that move and the row of
        // the queue. The drain is **not** a wait: a frame must never block on
        // a network.
        if self.collect_queue_events() {
            self.request_redraw();
        }
        if self.sftp_follow_cwd() {
            self.request_redraw();
        }
    }

    /// Draw the shell's grid.
    ///
    /// The renderer belongs to the window's device, so the window draws — the
    /// session only owns the grid. That is the reason `Session` does not hold a
    /// renderer: a `TextureView` from one device cannot be used with another,
    /// and the error that says so names neither the cause nor the fix.
    pub(super) fn draw(&mut self) {
        // Built from `size` and not read back from the window afterwards, so the
        // chrome and the grid are laid out against **one** measurement. Reading it
        // twice and getting two answers is how the grid ends up under the sidebar.
        //
        // The chrome is also built **before** the window is borrowed mutably,
        // because `chrome_for` reads `self` and `render_one_frame_of` writes
        // through it; the other order is a borrow the compiler is right to refuse.
        let Some(size) = self.window.as_ref().map(|w| w.window().inner_size()) else {
            return;
        };
        // The **loud** asks so far, counted **before** the refresh below.
        //
        // The refresh may find an answer and ask for a frame of its own, and
        // that ask must **not** be counted as a part of this frame: the frame
        // that follows it is the one that shows the answer, and it has to be a
        // **whole** one.
        let asked_at = self.redraw_requests;
        // The window's **state**, refreshed before the parts are built.
        self.frame_refresh();
        // The **clock** of this frame. The strip's time changes every second
        // and **nothing asks for a frame** when it does, so the frame that
        // follows compares the two.
        let clock = self.frame_clock_now();
        // The **parts** of the frame: the chrome, the hit map and the
        // accessibility tree.
        //
        // A **caret's** frame changes one cell and nothing else, so the parts
        // are the last frame's — and the clock's frame builds them again, for
        // the clock is the strip's own text.
        let (mut parts, reused) =
            self.frame_parts_cached((size.width, size.height), self.caret_only_frame, &clock);
        if std::mem::take(&mut self.bell_flash_pending) {
            if let Some(active) = self.active_pane_index() {
                if let Some((_, band)) = self
                    .pane_bands((size.width, size.height))
                    .into_iter()
                    .find(|(pane, _)| *pane == active)
                {
                    parts
                        .chrome
                        .rects
                        .push(emuterra_termgpu::pipeline::Rect::solid(
                            band.x,
                            band.y,
                            band.w,
                            band.h,
                            [1.0, 1.0, 1.0, 0.16],
                        ));
                    // The next frame removes the overlay from the retained front buffer.
                    self.request_redraw();
                }
            }
        }
        let chrome = &parts.chrome;
        let chrome_changed = !reused
            && chrome_requires_full_damage(
                self.frame_cache.as_ref().map(|previous| &previous.chrome),
                chrome,
            );
        // Stored **before** the borrow below: `render_one_frame_of` takes
        // `&mut self.window`, and the map would otherwise have to be rebuilt from
        // inside that borrow.
        //
        // The **copy** is the price of the cache: the map is in the parts too,
        // and the next frame takes its copy from there.
        self.hits = Some(parts.map.clone());
        // The Home tab owns **no session**, so the grid it draws is an **empty** one of
        // the terminal's own size — and *not* an early return. An early return would
        // leave the surface showing whatever the last session drew, and a start page
        // over somebody's shell says there is a session on this tab.
        //
        // The empty grid is **taken out** of the field rather than read from it, because
        // `render_one_frame_of` needs `&mut self.window` at the same time and a borrow
        // of one field through a method call would be a borrow of all of `self`. That is
        // the same move `paint_chrome`'s doc describes for the window.
        let mut blank: Option<emuterra_termcore::Grid> = None;
        // **every** pane on screen, each with its own rectangle and therefore its own
        // grid origin. One pane is the ordinary case and takes the one-grid path; two
        // is a split. The snapshots are **taken out** rather than borrowed, because the
        // draw below needs `&mut self.window` and a borrow of any pane's grid would be
        // a borrow of all of `self`. It is the same move the empty Home grid below
        // makes, and it costs what that one costs: one copy of the visible cells per
        // pane per frame, which is what the single-grid path already paid inside the
        // renderer.
        //
        // They come from [`Self::pane_drawings`], which clips each pane to its own
        // band: a drag has not resized the programs yet, so a pane's grid can still
        // be wider than the band it is drawn in.
        let snaps: Vec<(usize, emuterra_termcore::Snapshot, (f32, f32))> = self
            .pane_drawings((size.width, size.height))
            .into_iter()
            .map(|drawing| (drawing.pane, drawing.snapshot, drawing.at))
            .collect();
        // The spans, computed **here** and beside each snapshot rather than inside
        // the renderer.
        //
        // Two reasons, both about borrows. The renderer takes `&Snapshot` and has
        // no `Highlighter` and no `Settings`; and the caches are per pane and
        // survive frames, so they belong to the window's state and not to the
        // device's.
        let spans: Vec<Option<Vec<Vec<Span>>>> = snaps
            .iter()
            .map(|(pane, snapshot, _)| self.syntax_spans(*pane, snapshot))
            .collect();
        // The **selection's** background overrides, computed beside the spans
        // and for the same reason — the renderer takes the overrides and
        // knows nothing about the selection.
        //
        // The selection belongs to **one** pane, so every other pane gets
        // `None`: a selection in the first pane must not paint a rectangle in
        // the second one.
        self.drop_stale_selection();
        let selection = self.selection();
        // The **matches'** background overrides, beside the selection's.
        //
        // The search is over **one** pane — the one the keyboard is in — and every
        // match that is on the screen is drawn, not only the one the view is on: a
        // person reading a log wants to see where the other hits are.
        let search_pane = self.active_pane_index();
        let highlights: Vec<Option<Vec<emuterra_termgpu::pipeline::CellHighlight>>> = snaps
            .iter()
            .map(|(pane, _, _)| {
                let mut list: Vec<emuterra_termgpu::pipeline::CellHighlight> = Vec::new();
                if let Some(selection) = selection.as_ref() {
                    if self.selection_pane.is_some()
                        && self.panes.get(*pane).map(|p| p.id) == self.selection_pane
                    {
                        let grid = self.panes.get(*pane)?.session.terminal().grid();
                        list.extend(selection_highlights(
                            grid,
                            selection,
                            self.metrics.selection_color,
                        ));
                    }
                }
                if search_pane == Some(*pane) {
                    list.extend(self.search_highlights(*pane));
                }
                // The **copy mode's cursor**, in the pane the keyboard is in.
                // It is one cell — the mode's cursor is a **place**, not a
                // range — and it is drawn over the text so that a person can
                // see where the next key will go.
                if search_pane == Some(*pane) {
                    list.extend(self.copy_mode_cursor_highlight(*pane));
                }
                if list.is_empty() {
                    None
                } else {
                    Some(list)
                }
            })
            .collect();
        // The overrides are **clipped with the drawing**: a selection or a search
        // computed over the full grid may name a row or a column the pane's band
        // does not hold, and a split's panes are narrow while a drag has not
        // resized them (see [`PaneDrawing`]). This is the explicit bound; the
        // renderer would already skip those cells because it walks the clipped
        // snapshot's lines.
        let highlights: Vec<Option<Vec<emuterra_termgpu::pipeline::CellHighlight>>> = highlights
            .into_iter()
            .zip(snaps.iter())
            .map(|(list, (_, snapshot, _))| {
                list.map(|list| clip_highlights(&list, snapshot.cols, snapshot.rows))
            })
            .collect();
        // The empty Home grid has no pane index and therefore no cache; it is drawn
        // without spans, which is the same answer as a definition that matched nothing.
        // **A page covers the whole band**, so the shell behind it is not drawn at all:
        // its prompt used to show above the page's category strip. Consume dirty rows
        // before borrowing the grid for the snapshot and draw.
        let damage = self.frame_damage_for((size.width, size.height));
        let grid = match self
            .active_pane_index()
            .filter(|_| !self.grid_hidden_by_page())
        {
            Some(p) => self.panes[p].session.terminal().grid(),
            None => {
                let (cols, rows) = self.terminal_grid((size.width, size.height));
                blank = Some(match self.blank_grid.take() {
                    Some(g) if (g.cols(), g.rows()) == (cols, rows) => g,
                    // The Home tab's grid has **no cursor**: the tab owns no
                    // session, so there is nothing to type into and no caret to
                    // blink at the top-left of the start page.
                    _ => home_grid(cols, rows),
                });
                blank
                    .as_ref()
                    // INVARIANT: the grid was **just** taken from the map or
                    // **just** built; both arms leave a grid in hand.
                    .expect("just taken or just built")
            }
        };
        // The caret's rectangles, recomputed **every frame** rather than only when
        // they change.
        //
        // Every frame, and that is deliberate: the decision needs three pieces of
        // state — the shape from the schema, whether the window has the keyboard,
        // and whether this instant is a lit one — and a cache would have to
        // invalidate on all three. The cost of not caching it is four quads in one
        // batch, and the cost of caching it wrong is a caret that does not blink
        // or does not hollow.
        //
        // `decor_thickness_px` is the thickness, because a bar cursor is a rule
        // standing on end and an underline cursor is a rule on its side: it is the
        // schema's own "how thick a drawn rule is" and a person who wants a fatter
        // caret already has the key.
        //
        // Computed **before** the window is borrowed mutably below, for the same
        // reason `frame_parts` is: a borrow of `self` through a method call is a
        // borrow of all of `self`.
        let caret = self.cursor_rects_in(
            (self.metrics.cell_width, self.metrics.cell_height),
            self.metrics.decor_thickness,
        );
        // The **clip**: what this frame changes.
        //
        // The caret's blink is the one reason an idle window asks for a frame,
        // and a frame that redraws the whole surface for it is a frame that
        // costs the whole surface. So the blink's frame carries the **caret's
        // cell** and nothing else.
        //
        // The **status strip** joins it when the clock's second changed: the
        // clock is the strip's own text, and a frame that does not redraw the
        // strip freezes the clock on the screen.
        let clip = self.frame_clip((size.width, size.height), &snaps, self.caret_only_frame);
        self.last_drawn_clock = std::mem::take(&mut self.frame_clock);
        self.last_drawn_redraws = asked_at;
        // Whether the grid is showing, read **before** the window is borrowed:
        // the one-grid path draws at the chrome's origin, and a tile's grid is at
        // its own body's origin.
        let tiled = self.in_tiles();
        let Some(window) = self.window.as_mut() else {
            self.blank_grid = blank;
            return;
        };
        if chrome_changed {
            window.invalidate_full_frame();
        }
        window.set_damage_region(damage);
        window.set_cursor_rects(&caret);
        // A frame with no pixel scissor is an ordinary frame: letting its
        // `Full` cells replace terminal damage would redraw every grid row.
        window.set_frame_clip(Some(clip));
        // The clock starts before `render_one_frame_of` and stops after it returns, so what
        // is measured is **our** time: building the chrome is before the clock, because it
        // is `frame_parts`, and a person reading "frame 3 ms" wants to know whether the
        // draw or the layout is the cost.
        let started = std::time::Instant::now();
        // A tab is a **tree** of panes, so the number is not two: the 2×2 quad is
        // four grids, and the list is the shape that covers both it and the
        // ordinary cut.
        //
        // The grid doors carry each pane's spans and overrides **beside its own
        // snapshot and origin**, in a `GridDraw`, handed over in the order the
        // renderer walks its `grids` list. `spans` and `highlights` were built from
        // `snaps` element for element, so the three stay paired; a swapped pair is
        // a pane drawn in the other one's colours, which is plausible enough to
        // survive a look.
        let result = if snaps.len() >= 2 || tiled {
            let draws = pane_draws(&snaps, &spans, &highlights);
            if highlights.iter().any(Option::is_some) {
                window.render_snapshots_of_grids_with_overlays(&draws, chrome)
            } else {
                window.render_snapshots_of_grids_with_syntax(&draws, chrome)
            }
        } else {
            // The one-grid path draws `grid`, which **is** the active pane's grid,
            // and `spans[0]` is that same pane's spans — both are taken from the
            // same grid inside the same frame. The Home tab has no pane and
            // therefore no spans, and falls to the ordinary call.
            match spans.first().and_then(|s| s.as_ref()) {
                Some(s) => {
                    let h = highlights
                        .first()
                        .and_then(|h| h.as_ref())
                        .map_or(&[][..], |h| h.as_slice());
                    if h.is_empty() {
                        window.render_one_frame_of_with_syntax(grid, s, chrome)
                    } else {
                        window.render_one_frame_of_with_overlays(grid, s, h, chrome)
                    }
                }
                None => window.render_one_frame_of(grid, chrome),
            }
        };
        // The **gallery capture** (`--shot`): the frame that just went on the
        // screen is read back from the same draws and written as a PPM.
        //
        // It happens **here** and not in `about_to_wait` because `chrome`, `snaps`,
        // `spans`, `highlights` and `tiled` — the whole answer to "what was drawn" —
        // are in this function's hands. Rebuilding them for a photograph would be a
        // second frame, and a second frame is a second answer to a question the
        // picture is supposed to settle.
        //
        // A pending demo state defers the shot: a picture of the wrong state is
        // worse than no picture. The deferral is bounded, so a state that was never
        // built fails the run instead of hanging it.
        if self.shot.as_ref().is_some_and(|shot| shot.frames == 0) {
            if let Some(name) = self.pending_demo_state.clone() {
                self.shot_deferred += 1;
                if self.shot_deferred > 80 {
                    eprintln!("--shot: the demo state `{name}` was never applied");
                    std::process::exit(1);
                }
                if let Some(shot) = self.shot.as_mut() {
                    shot.frames = 30;
                }
            } else if result.is_ok() {
                let draws = pane_draws(&snaps, &spans, &highlights);
                let path = self.shot.as_ref().map(|shot| shot.path.clone());
                let size = window.window().inner_size();
                match (path, window.read_draws(&draws, chrome)) {
                    (Some(path), Some(rgba)) => {
                        match crate::capture::write_ppm(&path, size.width, size.height, &rgba) {
                            Ok(()) => {
                                println!(
                                    "shot: {} ({}x{}, {} bytes of pixels)",
                                    path.display(),
                                    size.width,
                                    size.height,
                                    rgba.len()
                                );
                                std::process::exit(0);
                            }
                            Err(e) => {
                                eprintln!("--shot: {}: {e}", path.display());
                                std::process::exit(1);
                            }
                        }
                    }
                    (_, None) => {
                        eprintln!("--shot: the surface could not be read back");
                        std::process::exit(1);
                    }
                    (None, _) => std::process::exit(1),
                }
            }
        }
        // The **presented-capture handshake** (`--capture-readback`): the frame that
        // just went on the screen photographs itself into the directory the driver
        // is watching, and the driver has a few milliseconds to copy the same
        // rectangle out of the desktop. Unlike the shot this neither counts nor
        // exits — the window is still the window, and the second camera is outside
        // it.
        //
        // It sits **after** the shot's own block for one reason: a frame that is
        // photographed twice is a frame that was presented twice, and the handshake's
        // claim is about the frame the person is looking at.
        if result.is_ok() {
            // The directory is read as a **field**, not through a method: `window`
            // above borrows `self.window` mutably, and a `&self` call would be a
            // borrow of the whole app across the readback that follows.
            if let Some(dir) = self.readback_capture.clone() {
                if let Some(id) = crate::capture::pending_readback_request(&dir) {
                    let draws = pane_draws(&snaps, &spans, &highlights);
                    let size = window.window().inner_size();
                    match window.read_draws(&draws, chrome) {
                        Some(rgba) => {
                            match crate::capture::answer_readback_request(
                                &dir,
                                id,
                                size.width,
                                size.height,
                                &rgba,
                            ) {
                                Ok(path) => println!(
                                    "readback: {id} -> {} ({}x{}, {} bytes of pixels)",
                                    path.display(),
                                    size.width,
                                    size.height,
                                    rgba.len()
                                ),
                                Err(e) => {
                                    eprintln!("--capture-readback: {}: {e}", dir.display())
                                }
                            }
                        }
                        None => {
                            eprintln!("--capture-readback: the surface could not be read back")
                        }
                    }
                }
            }
        }
        // "Startup → the first visible window", measured from `main()`. Recorded **after**
        // the call, so a frame that failed does not claim a first frame — see the field's
        // doc comment.
        if self.first_frame_at.is_none() && result.is_ok() {
            self.first_frame_at = Some(started.elapsed());
        } // One call, so "a failed frame is not counted as a fast one" is a property of
          // [`Metrics::record`] and not of this function remembering to do two things.
        self.perf.record(crate::instrument::FrameOutcome::of(
            started.elapsed(),
            result.as_ref().map(|_| ()),
        ));
        self.last_render_error = crate::instrument::FrameOutcome::error_message(&result);
        if result.is_ok() {
            let presented = std::time::Instant::now();
            for pane in self.panes.iter_mut() {
                if let Some(watch) = pane.session.prompt_watch_mut() {
                    watch.frame_presented(presented);
                }
            }
        }
        // The empty grid goes back, so the Home tab does not allocate one per frame.
        if blank.is_some() {
            self.blank_grid = blank;
        }
        // The **accessibility tree** goes to the screen reader, after the
        // frame: the tree is the frame's own state, and a reader that is told
        // about a picture before it is on the screen is told about a picture
        // that is not there yet.
        self.publish_a11y(parts.tree.clone());
        // The parts go **back** into the cache, so that the next **caret's**
        // frame reuses them.
        //
        // Without this the cache would be **empty** on the next frame, and
        // every blink would build the chrome again — which is the cost the
        // cache is here to remove.
        self.frame_cache = Some(parts);
        self.log_rss();
    }
}
impl TerminalApp {
    /// Shows or hides the overlay, and rebuilds its lines.
    ///
    /// **Rebuilt on the way in and not on every frame**, because [`Metrics::overlay_lines`]
    /// sorts two 256-element vectors and allocates two `String`s. Doing that per frame would
    /// put the overlay's own cost into the frame time it is reporting — and the honest way
    /// to avoid that is to do it when the overlay **changes state**, and accept that the
    /// numbers then move in whole-second steps.
    pub fn toggle_overlay(&mut self) -> bool {
        self.overlay = !self.overlay;
        self.overlay_lines = if self.overlay {
            crate::instrument::overlay_lines(&self.perf)
        } else {
            Vec::new()
        };
        self.overlay
    }

    /// Refreshes the overlay's numbers, if it is showing.
    ///
    /// Called from the loop rather than from the painter, so the painter stays a **pure**
    /// function of its arguments — the same rule `paint` already follows for the clock and
    /// the tree.
    pub fn refresh_overlay(&mut self) {
        if self.overlay {
            self.overlay_lines = crate::instrument::overlay_lines(&self.perf);
        }
    }

    /// Writes one RSS line to the log, if the interval has elapsed.
    ///
    /// Two rules that are not obvious:
    ///
    /// * The **first** sample is written after one full interval, not immediately. A
    ///   window that writes its memory figure at t=0 has measured a process that has not
    ///   drawn anything, and that number is the one a reader would quote.
    /// * An interval of **zero** turns the sampler **off** rather than turning it into a
    ///   per-frame log write. `ui.rss_log_seconds = 0` is the only way to say "every frame",
    ///   and a log that grows without bound is worse than no log.
    // developer's own: developer's log
    pub fn log_rss(&mut self) {
        let now = std::time::Instant::now();
        if !rss_due(now, self.last_rss_log, self.rss_log_every) {
            return;
        }
        // Set **before** writing, so a failing sink does not make this run again on the
        // next frame — which is how one unreadable log path turns into a write attempt on
        // every single frame.
        self.last_rss_log = Some(now);
        let Some(rss) = self.perf.rss_bytes() else {
            return;
        };
        let Some(sink) = self.rss_sink.as_mut() else {
            return;
        };
        use std::io::Write;
        // `write_all` rather than `writeln!`: the latter panics on a closed pipe, and a log
        // file that has been rotated away should cost one ignored error.
        // `date` and `time` from the project's own clock rather than a new dependency on
        // a date crate: the log line wants a human-readable stamp, and `clock::now()` is
        // already the one place that knows what time it is.
        let stamp = crate::clock::now()
            .map(|s| format!("{} {}", s.date(), s.time()))
            .unwrap_or_else(|| "- -".to_string());
        let line = format!(
            "{stamp} rss={} bytes frames={} failed={}\n",
            rss, self.perf.frames_total, self.perf.frames_failed,
        );
        let _ = sink.write_all(line.as_bytes());
        let _ = sink.flush();
    }
}
impl TerminalApp {
    /// Sets the size the **layout** is computed at, for a caller with no window.
    ///
    /// [`Self::frame_parts`] writes this on every frame; it is public because a headless test
    /// drives the same paths the window does (a click, the wheel, `zoom_focused`) and a
    /// rule that can only be exercised with a display server is a rule nobody exercises. In a
    /// running window the next frame overwrites it.
    pub fn set_window_size(&mut self, size: (u32, u32)) {
        self.last_size = size;
    }
}
impl TerminalApp {
    /// Asks the window for a frame, if there is one.
    ///
    /// The ask is counted **whether or not** there is a window: a test builds
    /// the application without one (an `ActiveEventLoop` needs a display
    /// server), so `Window::request_redraw` cannot be observed from a test and
    /// the counter is how [`Self::redraw_requests`] answers "did this gesture
    /// ask for a frame". See [`Self::window_press`] for the defect it exists
    /// for.
    pub(super) fn request_redraw(&mut self) {
        self.redraw_requests = self.redraw_requests.saturating_add(1);
        if let Some(w) = self.window.as_ref() {
            w.request_redraw();
        }
    }

    /// How many times this window has asked for a frame.
    ///
    /// A **test instrument** (see the field's doc): it counts the asks a
    /// gesture made, and it is not the frame count, which is
    /// [`Self::frames_drawn`].
    pub fn redraw_requests(&self) -> u64 {
        self.redraw_requests
    }

    /// How many times the window's icon store has been emptied.
    ///
    /// A **test instrument**, and the only one that can see across the boundary
    /// [`Self::with_window`] creates: an application test has the window's
    /// behaviour but not the window itself, so `tests/theme_icons.rs` asks this
    /// rather than a handle. `0` with no window, which is also true — there is no
    /// store to empty.
    pub fn icon_clears(&self) -> u64 {
        self.window.as_ref().map_or(0, |w| w.icon_clears())
    }

    /// Gives the window the pointer's shape, **only when it changed**.
    ///
    /// ## Why this is a function and not a line in the `CursorMoved` arm
    ///
    /// Two reasons, and both are the kind of thing the event handler should not decide.
    /// winit reports a `CursorMoved` for every mouse motion, so a pointer crossing a
    /// toolbar produces dozens of events a second; and `set_cursor` is a call into the
    /// windowing system that does not need to be made for a state the window is already in.
    /// The decision itself is [`Self::pointer_shape`], which is a pure table lookup and is
    /// what a test asks.
    ///
    /// ## No window, no cursor
    ///
    /// Every test in this crate builds an application without one. The shape is still
    /// recorded, so a window that opens after the first pointer event does not start on the
    /// wrong shape.
    pub fn sync_pointer_shape(&mut self) {
        let shape = self.pointer_shape();
        if shape == self.cursor_icon {
            return;
        }
        self.cursor_icon = shape;
        if let Some(w) = self.window.as_ref() {
            w.window().set_cursor(shape.winit_cursor());
        }
    }
}

/// The metrics and the chrome at a given window **scale**.
///
/// ## Why this is a free function and not a line in the event handler
///
/// A scale change has to move **four** things together — the terminal's cell,
/// the chrome's bands, the icon raster size and the grid's column count — and
/// the rule that says how is one number: the effective scale. A function that
/// a test can call is what makes "the chrome and the grid move together" a
/// claim that can be checked without a display server.
///
/// ## The effective scale
///
/// `emuterra_termgpu::scale::effective_scale` — the window's scale factor
/// multiplied by `ui.ui_scale`, or `ui.ui_scale` alone when `ui.dpi_aware` is
/// off. It is computed there and **only** there, so no two places can
/// disagree about what a 2× display means.
pub fn scaled_window(
    settings: &emuterra_session::Settings,
    metrics: RenderMetrics,
    surface_scale: f32,
    zoom: f32,
) -> (RenderMetrics, ChromeConfig) {
    let effective = emuterra_termgpu::scale::effective_scale_from_settings(settings, surface_scale);
    let metrics = metrics.with_scale(effective);
    let mut chrome = ChromeConfig::from_settings_with_scale(
        settings,
        chrome_scale(settings, surface_scale, zoom),
    );
    // The chrome's own minimum terminal width is the cell's width, and the
    // cell has just changed size.
    chrome.min_terminal_w = metrics.cell_width.max(0.0);
    (metrics, chrome)
}

/// The **chrome's** scale: the effective scale, times the interface's runtime zoom.
///
/// ## Why this is a function and not a line in the window
///
/// `ui.ui_scale ×` the runtime factor is the number the chrome is built at, and it is
/// computed in two callers — [`scaled_window`] at start-up and on a display-scale change, and
/// `TerminalApp::chrome_with_zoom` after a settings change or a live zoom. Two copies of the
/// multiplication is two answers to "how big is the interface", and the one that drifts is
/// the one a person sees after a settings change undoes a zoom they just made.
///
/// `zoom` is the **interface's** factor and it applies to the chrome only: the terminal's cell
/// comes from `terminal.font_size` scaled by the effective scale, and the font zoom is a
/// separate runtime number. A factor that is zero, negative, NaN or infinite is ignored — the
/// bounds are enforced where the factor is stepped ([`chrome_zoomed`]), so a value that is not
/// a factor did not come from there.
pub fn chrome_scale(settings: &emuterra_session::Settings, surface_scale: f32, zoom: f32) -> f32 {
    let effective = emuterra_termgpu::scale::effective_scale_from_settings(settings, surface_scale);
    if zoom.is_finite() && zoom > 0.0 {
        effective * zoom
    } else {
        effective
    }
}

/// The **frame's** own values, gathered for the chrome's state.
///
/// The state borrows the window's fields and the frame's own values, and the
/// painter and the hit map must read the **same** state — so it is built in
/// one place, from one list of values, and handed to both.
struct FrameChrome<'a> {
    /// The menu bar's titles.
    menu: &'a [String],
    /// The tab strip's tabs.
    tabs: &'a [chrome::Tab],
    /// The local shell choices' labels.
    shell_choice_labels: &'a [String],
    /// The cuts between the panes.
    dividers: &'a [chrome::PaneDivider],
    /// Where each visible pane's grid is drawn.
    pane_bands: &'a [chrome::PaneBand],
    /// The toolbar's buttons.
    toolbar: &'a [chrome::ToolbarButton],
    /// The instrumentation overlay's lines.
    overlay: &'a [String],
    /// The terminal's context menu, open or not.
    context: Option<&'a chrome::ContextMenuState>,
    /// The menu bar's open drop-down.
    menu_bar: Option<&'a crate::menu_bar::OpenMenu>,
    /// The rows that are currently on screen.
    tree: &'a [TreeRow],
    /// The SFTP pane, when the side tab is showing it.
    sftp: Option<&'a chrome::SftpPaneView>,
    /// The tunnels panel.
    tunnels: Option<&'a crate::tunnel_panel::TunnelPanel>,
    /// The macros panel.
    macros: Option<&'a chrome::MacroPaneView>,
    /// The same rows **before** any folder was collapsed.
    uncollapsed: &'a [TreeRow],
    /// What the Sessions tab says when the tree is empty.
    sessions_empty: Option<&'a chrome::EmptyState>,
    /// The grid of tiles, when tiles are what is showing.
    tiles: Option<&'a crate::tile_view::TilesView>,
    /// What the sidebar's search says about its rows.
    sidebar_search: Option<&'a crate::sidebar_filter::SearchView>,
    /// The sidebar's filter box.
    sidebar_filter: Option<chrome::SidebarFilter<'a>>,
    transfer_line: Option<(&'a str, f32)>,
    /// The Home tab's content area.
    home: Option<chrome::HomeContent<'a>>,
    /// The scrollback search's bar.
    search: Option<chrome::SearchBar<'a>>,
    /// The Settings page.
    settings_page: Option<chrome::SettingsPageView<'a>>,
    /// The Files page.
    files_page: Option<chrome::FilesPageView<'a>>,
    /// The Help page.
    help_page: Option<chrome::HelpPageView<'a>>,
    /// The Diagnostics page.
    diagnostics_page: Option<chrome::DiagnosticsPageView<'a>>,
    /// The Commands page.
    commands_page: Option<chrome::CommandsPageView<'a>>,
    /// The Hosts page.
    hosts_page: Option<chrome::HostsPageView>,
    /// The Keybindings page.
    keybindings_page: Option<chrome::KeybindingsPageView>,
    /// The form page.
    form_page: Option<chrome::FormPageView<'a>>,
    /// The panel, when a sheet is showing.
    modal: Option<chrome::ModalPanel<'a>>,
    /// The live notices.
    notices: &'a [crate::notice::Notice],
    /// Whether the `Alt` key is down.
    alt_held: bool,
    /// What the pointer is over.
    hovered: Option<chrome::Hit>,
    /// What the left button is held down on.
    pressed: Option<chrome::Hit>,
    /// The selected local shell choice.
    shell_choice_selected: usize,
    /// Whether the shell choice list is open.
    shell_choice_open: bool,
    /// Which row is selected.
    selected_row: Option<usize>,
    /// Whether the session tree has the keyboard.
    tree_has_keyboard: bool,
    /// The tab strip's cursor.
    focused_tab: Option<usize>,
    /// The side tabs' cursor.
    focused_side_tab: Option<usize>,
    /// Where the tab strip is scrolled.
    tab_scroll: usize,
    /// The bottom bar.
    status: chrome::StatusStrip,
    /// Which side tab is open.
    side_tab: chrome::SideTab,
    /// The terminal's scrollbar.
    scrollbar: chrome::Scrollbar,
    /// The hint beside the pointer.
    tooltip: Option<chrome::Tooltip>,
}

/// The chrome's **state**, built from the frame's own values.
///
/// The state is what the painter draws from and what the hit map is built
/// from, and the two must agree about where a button is — so it is built
/// **once**, here, and both read it.
fn chrome_state_for_frame<'a>(parts: FrameChrome<'a>) -> ChromeState<'a> {
    ChromeState {
        // Derived here rather than stored twice: the row's appearance is a
        // function of the focus and the text, and a caller that filled this in
        // could make the row show something the application does not believe.
        sidebar_search: parts.sidebar_search,
        dividers: parts.dividers,
        pane_bands: parts.pane_bands,
        menu: parts.menu,
        // The predicate is the same one `key_from` gives `Key::alt` the name
        // of, so `Super` (the `Win` key on Unix) underlines and opens the same
        // menu.
        alt_held: parts.alt_held,
        toolbar: parts.toolbar,
        // The overlay's lines, borrowed. Rebuilt by `toggle_overlay` and
        // `refresh_overlay`, never here, so the painter stays pure.
        overlay: parts.overlay,
        // The open menu, or `None`. Borrowed, because [`chrome::ContextMenuState`] is
        // three words and copying it per frame would be copying nothing useful.
        context: parts.context,
        // The menu bar's open drop-down, and the tooltip. Both borrowed, for
        // the reason `context` is.
        menu_bar: parts.menu_bar,
        // The **drop preview** is the label beside the pointer, and it is
        // drawn as the chrome's own floating panel — the same plate the
        // tooltips use. A drag over the window says what it will do, and it
        // says it before the person lets go.
        //
        // The **drag between the panes** says it too:
        // a row carried from one pane to the other is a transfer, and
        // the person has to see where it would land before letting go.
        tooltip: parts.tooltip,
        // The mouse's state, copied in for the painter. Borrowed rather than
        // stored on `ChromeState` — they are the application's state, read once
        // per frame, and a painter that owned them could change them.
        hovered: parts.hovered,
        pressed: parts.pressed,
        tabs: parts.tabs,
        shell_choice_labels: parts.shell_choice_labels,
        shell_choice_selected: parts.shell_choice_selected,
        shell_choice_open: parts.shell_choice_open,
        // A **closed column shows no rows**. The band's width is zero when the
        // person collapses the sidebar, when `ui.sidebar_auto_collapse` closes it
        // below the design's working width, and when the window is too narrow for
        // it — and [`chrome::ChromeState::tree`] is the list of rows **currently
        // on screen**, which a closed column has none of. Handing the frame the
        // rows of a column nobody can see is what put five `w = 0.0` targets in
        // the capture hit map and the same five nodes in the accessibility tree:
        // a driver that centred a click on one pressed the side-tab strip, and a
        // reader was offered a row the window would not answer. The window's
        // **own** list is untouched — the keyboard, the folder counts and the
        // reopened frame all read `self.tree`, and the rail that brings the
        // column back is a target of its own.
        tree: parts.tree,
        // The SFTP pane, when the side tab is showing it.
        sftp: parts.sftp,
        // The tunnels panel. The **model**, borrowed: the panel is rebuilt
        // from the runtime's snapshot every frame, and the painter and the
        // hit map must read the same rows.
        tunnels: parts.tunnels,
        // The **macros panel**: the macros of this machine, the selected
        // one and whether a recording is running. Built **here**, for the
        // reason the tree is passed as a reference and not stored twice:
        // the painter must not be able to show a panel the application does
        // not believe in.
        macros: parts.macros,
        // The same rows **before** the collapse, which is what a folder's count is
        // counted over — `chrome::hosts_under` over `tree` would say `PROD (0)`
        // for every closed folder. The **filtered** list and not `all_rows`,
        // because a count taken before the filter is the number in `~/.ssh/config`
        // and not the number on screen.
        sessions_empty: parts.sessions_empty,
        // The sidebar's **filter box**: the text the person typed and the
        // caret in it. The painter needs it because a filter whose text is
        // never drawn is a filter nobody can correct.
        //
        // The **free function**, and not a method, for the reason its own
        // doc gives: the answer borrows the field and not the whole
        // application, so the painter can still take `&mut self.window`.
        sidebar_filter: parts.sidebar_filter,
        transfer_line: parts.transfer_line,
        uncollapsed: parts.uncollapsed,
        selected_row: parts.selected_row,
        // Where the keyboard's navigation is, for the two rings the painter
        // draws. Derived here rather than stored twice: `tab_cursor` is `None`
        // whenever the strip does not have the keyboard, so the ring cannot be
        // drawn on a strip the keys do not reach.
        tree_has_keyboard: parts.tree_has_keyboard,
        focused_tab: parts.focused_tab,
        focused_side_tab: parts.focused_side_tab,
        // Where the tab strip is scrolled. The map clamps it, so a value
        // left behind by a closed tab cannot hide the strip.
        tab_scroll: parts.tab_scroll,
        // The grid, or `None` for the ordinary window. Borrowed, and built
        // from the window's own selection and active tab.
        tiles: parts.tiles,
        // The bottom bar, and the side tab the sidebar is showing. Both are derived
        // here rather than stored twice, for the same reason the quick-connect row is:
        // a caller that filled them in could make the window show something the
        // application does not believe.
        status: parts.status,
        side_tab: parts.side_tab,
        // The Home page, and **only** when Home is the tab being shown. The same
        // three conditions `home_content` asks about, spelled out here so the borrow
        // is on the two `str` fields rather than on all of `self` — see
        // `home_content`'s own doc for why that matters.
        home: parts.home,
        // Every number is the grid's own answer and the flag is
        // `scrollbar_visible`'s — so the bar the painter draws, the bar the hit map
        // makes a target and the bar a drag moves are one object, built once here.
        scrollbar: parts.scrollbar,
        // The **page**, when its tab is the one showing. Built above from the
        // frame's own layout, and `None` otherwise, which is what makes the
        // painter draw nothing and the hit map make no target.
        settings_page: parts.settings_page,
        // The **Files page**, when its tab is the one showing.
        files_page: parts.files_page,
        help_page: parts.help_page,
        // The **Diagnostics page**, when its tab is the one showing.
        diagnostics_page: parts.diagnostics_page,
        // The **Commands page**, when its tab is the one showing.
        commands_page: parts.commands_page,
        // The **Hosts page**, when its tab is the one showing.
        hosts_page: parts.hosts_page,
        // The **Keybindings page**, when its tab is the one showing.
        keybindings_page: parts.keybindings_page,
        // The **form page**, when its tab is the one showing.
        form_page: parts.form_page,
        // The **live notices**: the facts that are on the screen for a
        // moment.
        notices: parts.notices,
        // `None` when it is closed, which is the state the painter reads as "draw
        // nothing" — so closing it needs no other line here.
        search: parts.search,
        // Borrowed like `search`, and `None` when it is closed — which is the state
        // the painter reads as "draw nothing", so closing it needs no other line
        // here. A **page** is not a sheet: it is drawn in the band by the **form
        // page**'s own painter, and the sheet's own painter must not draw it a second
        // time — with a scrim over the window and a title bar over the page's head.
        modal: parts.modal,
    }
}

#[cfg(test)]
mod frame_damage_tests {
    use super::*;

    #[test]
    fn changed_chrome_requires_full_frame_damage() {
        let previous =
            emuterra_termgpu::pipeline::Chrome::plain([0.0, 0.0, 0.0, 1.0], 8.0, 16.0, 80, 24);
        let mut current = previous.clone();
        current.rects.push(emuterra_termgpu::pipeline::Rect::solid(
            0.0,
            0.0,
            8.0,
            8.0,
            [1.0, 0.0, 0.0, 1.0],
        ));

        assert!(chrome_requires_full_damage(Some(&previous), &current));
    }

    #[test]
    fn identical_chrome_preserves_row_only_frames() {
        let chrome =
            emuterra_termgpu::pipeline::Chrome::plain([0.0, 0.0, 0.0, 1.0], 8.0, 16.0, 80, 24);

        assert!(!chrome_requires_full_damage(Some(&chrome), &chrome));
    }
}
