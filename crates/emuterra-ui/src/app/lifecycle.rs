use super::*;

/// What the window's **own clock** says.
///
/// The quiet asks — the caret's blink, the scrollbar's fade, the edge's
/// tooltip — answer two questions: does the window need a frame, and when does
/// it have to come back. They are one value because they are one answer.
struct FrameClock {
    /// Whether the window asks for a frame.
    needs_frame: bool,
    /// Whether the frame is the caret's alone.
    caret_only: bool,
    /// When the window has to come back.
    deadline: Option<std::time::Instant>,
}

/// What one frame's **pane pump** produced.
///
/// The pump is the one step of the tick that reads every session, and it has
/// more than one answer: a pane that ended, a background tab that has
/// something to say, a bell, and whether the pane the person is looking at
/// produced bytes. They are one value rather than four, because they are one
/// frame's facts.
struct PumpOutcome {
    /// Whether the frame has something new to show.
    changed: bool,
    /// The panes that ended, and why.
    ended: Vec<(usize, String)>,
    /// The panes whose tab is not the one being shown and that have output.
    background_activity: Vec<crate::pane_tree::PaneId>,
    /// The panes whose tab is not the one being shown and that rang the bell.
    background_bells: Vec<crate::pane_tree::PaneId>,
    /// Whether the pane being shown rang the bell.
    active_bell_flash: bool,
    /// Whether the pane being shown produced bytes.
    active_output: bool,
    /// The tab the person is looking at, read by the pump.
    ///
    /// The background panes are marked on the tabs that are **not** this one,
    /// and the pump is what knows which tab that is.
    active_tab_index: Option<usize>,
}

impl TerminalApp {
    /// Starts due SSH reconnects and keeps the automatic retry countdown visible.
    pub(super) fn tick_reconnects(&mut self, now: std::time::Instant) -> bool {
        if !self.settings.bool_or_default("ssh.auto_reconnect") {
            return false;
        }
        let due: Vec<usize> = self
            .panes
            .iter()
            .enumerate()
            .filter(|(_, pane)| {
                pane.reconnect
                    .as_ref()
                    .is_some_and(|state| !state.in_flight && state.retry_at <= now)
            })
            .map(|(index, _)| index)
            .collect();
        let mut changed = false;
        for index in due {
            changed |= self.connect_placeholder(index);
        }
        if let Some(state) = self
            .active_pane()
            .and_then(|pane| pane.reconnect.as_ref())
            .filter(|state| !state.dismissed && !state.in_flight)
        {
            let seconds = state
                .retry_at
                .saturating_duration_since(now)
                .as_secs()
                .saturating_add(1);
            let note = tr!("session.retry-countdown", "seconds" => &seconds.to_string());
            if self.note != note {
                self.note = note;
                changed = true;
            }
        }
        changed
    }
}

impl TerminalApp {
    /// Asks for the window to close, and releases anything waiting on it.
    ///
    /// **One writer of `closing_requested`**, which is what makes the release of the
    /// prompt workers a property of *closing* rather than a line three call sites
    /// each remembered to add: the menu's Quit, the tab that took the last pane, the
    /// cross on the last tab and `Ctrl+Q` all come through here.
    pub fn request_close(&mut self) {
        self.closing_requested = true;
        self.cancel_pending_prompts();
    }
}
impl TerminalApp {
    /// How many frames have been **drawn and presented**.
    ///
    /// The observer runs at the end of the event loop's tick, *before* the
    /// first frame is drawn, so a caller that wants to know that a frame was
    /// really on the screen asks this and not the observer. The updater's
    /// first-frame marker means "the first frame was presented", and this is
    /// how it knows.
    pub fn frames_drawn(&self) -> u64 {
        self.perf.frames_total
    }

    /// The observer, called with the window's own state.
    ///
    /// The `Arc` is **cloned out** first: the closure is handed `&TerminalApp`,
    /// and borrowing `self` while `self.observer` is borrowed is a borrow the
    /// compiler is right to refuse.
    pub(super) fn observe(&self) {
        let Some(observer) = self.observer.clone() else {
            return;
        };
        observer(self);
    }
}
impl TerminalApp {
    pub fn on_open_session(
        self,
        connect: impl Fn(
                &crate::connect::ConnectTarget,
                crate::prompt::PromptBridge,
            ) -> Result<Session, String>
            + Send
            + Sync
            + 'static,
    ) -> Self {
        self.on_open_session_with_size(move |target, bridge, _size| connect(target, bridge))
    }

    /// As [`Self::on_open_session`], with the pane's initial terminal size.
    pub fn on_open_session_with_size(
        mut self,
        connect: impl Fn(
                &crate::connect::ConnectTarget,
                crate::prompt::PromptBridge,
                emuterra_core::WindowSize,
            ) -> Result<Session, String>
            + Send
            + Sync
            + 'static,
    ) -> Self {
        self.connector = Some(std::sync::Arc::new(connect));
        let (tx, rx) = std::sync::mpsc::channel();
        self.opening = Some(tx);
        self.opened = Some(rx);
        // **Only if there is no channel already.** The window can be given one
        // from outside (`with_prompt_channel`), and a channel that is replaced
        // here would leave the caller holding a bridge whose inbox nobody
        // polls — every question it asks would wait for ever.
        if self.prompts.is_none() {
            self.prompts = Some(crate::prompt::prompt_channel());
        }
        self
    }
}
impl TerminalApp {
    /// Create the window and the shell, in that order.
    pub(super) fn open(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        // The **accessibility adapter** has to be made while the window is still
        // **invisible**: the adapter panics if the window is already visible,
        // because the platform's screen reader has to be attached before the
        // window is mapped.
        //
        // So the window is created hidden when the tree is wanted, the adapter
        // is made, and the window is shown straight after. A window with no
        // tree is created visible and nothing else happens — the one path is
        // the same path with a flag, and a second door is a second thing that
        // can disagree about how a window is built.
        let wants_adapter = self.screen_reader.wants_adapter();
        // The **geometry file** the window reads and writes. It is the caller's
        // path when `main.rs` handed one over — the **composed** paths, so a
        // capture's file is the capture directory's — and the platform's path
        // for an application built without one (a test).
        let geometry_path = self.geometry_path.clone().unwrap_or_else(|| {
            // The product always hands a path; this is the test/example case.
            // The log is what keeps a dropped hand-over from returning the
            // capture defect silently.
            let path = crate::window::platform_geometry_path();
            tracing::warn!(
                "no geometry path was handed to the application; using the platform's {}",
                path.display()
            );
            path
        });
        let window = match Window::with_visibility(
            event_loop,
            crate::window::WINDOW_TITLE,
            self.metrics,
            self.faces.clone(),
            !wants_adapter,
            &geometry_path,
        ) {
            Ok(w) => w,
            // No window means no terminal; there is nothing to retry and nothing
            // to show, so the loop is finished rather than spinning.
            Err(_) => {
                event_loop.exit();
                return;
            }
        };
        // The **surface's refusal** is discovered when the window is created,
        // after `main.rs` composed the opening note. The window recorded the
        // reason on a process-wide value.
        //
        // The sentence is a **notice**, not a strip note: a fallback is a fact
        // worth saying **once**, and the sentence stayed on the strip for the
        // whole session. The notice carries the **short** fact (a notice is
        // drawn in the corner and a long sentence overflows the window), the
        // **full** sentence — with the driver's own detail — is kept on the
        // **Diagnostics** page, and the strip is left free. A window drawn by
        // the **adapter's absence** already has its sentence in `faults` from
        // before the window existed, so this is the surface's sentence and not a
        // second copy of that one.
        if self.renderer_fallback.is_none() {
            if let Some(detail) = crate::software::surface_refusal() {
                // The **full** sentence — with the driver's own detail — is
                // kept for the **Diagnostics** page, and the **notice** says
                // the short fact: a notice is drawn in the corner, and a long
                // sentence overflows the window.
                self.renderer_fallback = Some(crate::software::surface_refused(detail));
                self.raise_notice(
                    crate::notice::NoticeKind::Fact,
                    emuterra_session::tr!("software.cpu-fallback-notice").to_string(),
                );
            }
        }
        if wants_adapter {
            self.make_a11y_adapter(event_loop, window.window());
            // The adapter is attached; the window may be shown.
            window.set_visible(true);
        }
        let size = window.window().inner_size();
        // The window's own **scale factor**, and the one number the whole
        // window's geometry is derived from.
        //
        // It is read here, from the window that was just created, and applied
        // before the grid is computed: a cell that is twice as big on a HiDPI
        // display has to be known **before** the first `SIGWINCH`, or the
        // program in the pane is told about a size the window does not have.
        let surface_scale = window.window().scale_factor() as f32;
        // The window is owned by the app from here on, so the scale can be
        // applied to the **renderer** as well as to the app's own metrics.
        self.window = Some(window);
        self.resolve_dialog_windows();
        // Ligatures follow `terminal.font_ligatures` from the first frame: the
        // shapers are built from the terminal faces' bytes only when it is on.
        if let Some(w) = self.window.as_mut() {
            w.set_ligatures_enabled(self.settings.bool_or_default("terminal.font_ligatures"));
        }
        self.apply_scale(surface_scale);
        let (cols, rows) = self.terminal_grid((size.width, size.height));
        let pixels = self.pixel_sizes_for_grids(&[(cols, rows)])[0];
        // A session the caller already supplied (an SSH channel) is kept: the
        // connection was made before the loop started and must not be replaced by
        // a local shell.
        // A session the caller already supplied (an SSH channel) is kept: the
        // connection was made before the loop started and must not be replaced by
        // a local shell. So the pane list is the authority, and this is its first
        // entry rather than a separate field.
        let session = match self.panes.first_mut() {
            Some(pane) => {
                // The remote PTY was requested at a size of our choosing; the
                // window may be a different one now.
                let _ = pane
                    .session
                    .resize_with_pixels(cols, rows, pixels.0, pixels.1);
                self.applied = self.pane_grids((size.width, size.height));
                self.applied_pixels = self.pixel_sizes_for_grids(&self.applied);
                self.active_tab = crate::tabs::tab_of_session(self.home_tab(), 0);
                // The broadcast's selection is every tab at start-up — the
                // window's whole point of the default.
                self.broadcast_tabs = (0..self.tabs.len()).collect();
                return;
            }
            None => {
                // The shell comes from the settings, not from a literal: on
                // Windows this is `cmd.exe`, and a Windows binary that asked for
                // `/bin/sh` exited immediately with no window and no message.
                //
                // It is the **same** field every other local pane uses, so the
                // first tab of a window and the tenth run the shell the person
                // asked for.
                match Session::spawn_with_plan(
                    &self.local_shell_plan,
                    cols,
                    rows,
                    self.terminal_config.clone(),
                ) {
                    Ok(s) => s,
                    Err(_) => {
                        event_loop.exit();
                        return;
                    }
                }
            }
        };
        // The window's **first** pane, and the tab that holds it: a session opens
        // in a tab of its own.
        let id = self.pane_ids.allocate();
        self.panes = vec![Pane::new(
            id,
            session,
            self.path_label.clone(),
            None,
            emuterra_session::layout::PaneOrigin::Local { program: None },
        )];
        self.tabs = vec![Tab::of_one(id, self.tab_ids.allocate())];
        // The first tab is selected for the broadcast, as every tab is by
        // default.
        self.broadcast_tabs = std::iter::once(0).collect();
        self.applied = self.pane_grids((size.width, size.height));
        self.applied_pixels = self.pixel_sizes_for_grids(&self.applied);
        // start-up is **unchanged** — a local shell opens — and it is the tab **after**
        // Home, which is then the active one. So the window never opens on an empty
        // page, and Home is where a person goes when they close it.
        self.active_tab = crate::tabs::tab_of_session(self.home_tab(), 0);
    }

    /// Make the **accessibility adapter** for this window.
    ///
    /// ## Why the handlers are ours and not the adapter's
    ///
    /// Because the adapter has two ways to be built: with an event-loop proxy
    /// (the events arrive as winit events) or with **direct handlers** (the
    /// events arrive on the adapter's own thread). The window's event loop
    /// carries `winit::event_loop::Event<()>`, and AccessKit's event is a
    /// **different** type — so the proxy would have to be a proxy for a type
    /// this window's loop does not carry. The direct handlers are therefore
    /// the way, and the one thing they have to do is **tell the window that
    /// somebody is listening**.
    ///
    /// ## Why the initial tree is `None`
    ///
    /// Because the tree is a function of the window's state, and the state is
    /// the window's — the handler runs on the adapter's thread and cannot read
    /// it. So the handler says "somebody is listening" and the **next frame**
    /// publishes the whole tree, which is what the adapter's own rule asks for
    /// when the initial tree was `None`.
    pub(super) fn make_a11y_adapter(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        window: &winit::window::Window,
    ) {
        let active = std::sync::Arc::clone(&self.a11y_active);
        // The **wake-up**: the tree is published by a frame, and an idle window
        // draws no frame. The window's own loop carries `()`, and a `()` is
        // enough to wake it — the payload is not needed, because the only
        // reason the loop is woken is "somebody is listening", and the flag
        // already says so.
        //
        // **No proxy** is the state of an application that was driven without
        // an event loop (a test). The wake-up is then a no-op, and the tree is
        // published by the next frame **if** there is one.
        let wake: Box<dyn Fn() + Send + Sync> = match self.a11y_proxy.clone() {
            Some(proxy) => Box::new(move || {
                let _ = proxy.send_event(());
            }),
            None => Box::new(|| {}),
        };
        self.a11y = Some(accesskit_winit::Adapter::with_direct_handlers(
            event_loop,
            window,
            crate::a11y::Activation {
                active: std::sync::Arc::clone(&active),
                wake,
            },
            crate::a11y::Action,
            crate::a11y::Deactivation { active },
        ));
    }

    /// The **tree** for this frame, or `None` when nobody is listening.
    ///
    /// ## Why it is built only when somebody is listening
    ///
    /// Because the tree is not cheap: it names every row the sidebar shows,
    /// every tab and every row of the open dialog, and it does that **every
    /// frame** while it is being watched. A window nobody is reading pays
    /// nothing.
    pub(super) fn a11y_tree(
        &self,
        state: &chrome::ChromeState<'_>,
        map: &chrome::HitMap,
    ) -> Option<crate::a11y::Tree> {
        if !self.a11y_active.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        let contents = crate::a11y::Contents {
            title: crate::window::WINDOW_TITLE,
            chrome: state,
            // A **page** is not a dialog: its rows are the page's own nodes,
            // and the tree never calls a page a dialog.
            modal: match self.panel_container {
                PanelContainer::Sheet => self.modal.as_ref(),
                PanelContainer::Page => None,
            },
            terminal: self.terminal_view(),
            focus: self.focus,
            tab_overflow: map.tab_scroll_left.is_some(),
            // The sheet's strip arrows: published only while the frame's hit
            // map holds them, the same rule as the window's own strip arrows
            // above.
            sheet_arrows: map
                .modal_buttons
                .iter()
                .any(|spot| matches!(spot.hit, chrome::Hit::SheetPrev)),
        };
        Some(crate::a11y::tree(&contents))
    }

    /// The terminal's **visible** rows, as the tree sees them.
    ///
    /// ## Why the rows and not the grid
    ///
    /// Because "the visible rows" is a question about the **viewport**: the
    /// grid holds the scrollback too, and a tree that read the grid would read
    /// text the person cannot see. The viewport's own rule
    /// ([`emuterra_termcore::Grid::viewport_row_text`]) is the one the copy
    /// path follows as well, for the same reason.
    pub(super) fn terminal_view(&self) -> Option<crate::a11y::Terminal> {
        let pane = self.active_pane_index()?;
        let grid = self.panes.get(pane)?.session.terminal().grid();
        let rows = (0..grid.rows())
            .map(|r| grid.viewport_row_text(r))
            .collect();
        let cursor = grid.cursor();
        Some(crate::a11y::Terminal {
            rows,
            caret: Some(crate::a11y::Caret {
                row: cursor.row,
                col: cursor.col,
            }),
            selection: self.visible_selection(pane, grid),
        })
    }

    /// The **selection**, as the tree sees it: the visible rows it covers and
    /// the columns it covers there.
    ///
    /// ## Why the **visible** rows
    ///
    /// Because the tree publishes the visible rows and not the scrollback: a
    /// selection that reaches into the history has no rows to point at, and
    /// saying so is better than pointing at a row the person cannot see.
    ///
    /// ## Why the **other pane's** selection is not published
    ///
    /// Because a selection belongs to the pane it was made in
    /// ([`Self::selection_pane`]), and the tree is about the **active** pane.
    /// A selection in another pane is not a selection of this terminal.
    fn visible_selection(
        &self,
        pane: usize,
        grid: &emuterra_termcore::Grid,
    ) -> Option<crate::a11y::Selection> {
        let selection = self.selection.as_ref()?;
        if self.selection_pane.is_none()
            || self.panes.get(pane).map(|p| p.id) != self.selection_pane
        {
            return None;
        }
        // A selection that is no longer valid for this grid has **no** text,
        // and a selection that names other text is worse than none.
        if !selection.is_valid_for(grid) {
            return None;
        }
        let top = grid.viewport_top();
        let mut start: Option<(u16, u16)> = None;
        let mut end: Option<(u16, u16)> = None;
        for row in 0..grid.rows() {
            let index = top + row as usize;
            let id = grid.line_id_of(index);
            let Some((lo, hi)) = selection.spans_for_row(id, grid.cols()) else {
                continue;
            };
            if start.is_none() {
                start = Some((row, lo));
            }
            end = Some((row, hi));
        }
        let (start_row, start_col) = start?;
        let (end_row, end_col) = end?;
        Some(crate::a11y::Selection {
            start_row,
            start_col,
            end_row,
            end_col,
        })
    }

    /// Publish the tree to the screen reader.
    ///
    /// The **whole** tree every time: the adapter's own rule says that a tree
    /// published after an initial tree of `None` must be complete, and a
    /// partial update would be a second thing that can disagree with the
    /// picture.
    pub(super) fn publish_a11y(&mut self, tree: Option<crate::a11y::Tree>) {
        let Some(tree) = tree else { return };
        let Some(adapter) = self.a11y.as_mut() else {
            return;
        };
        adapter.update_if_active(move || tree.update);
    }

    /// Tell the **accessibility adapter** about a window event.
    ///
    /// The adapter needs the window's focus and its geometry to place the tree,
    /// and it is told **before** the window handles the event — a tree placed
    /// against the window's old size is a tree in the wrong place.
    ///
    /// **Nothing** happens when there is no adapter: the setting turned the
    /// tree off, and a window with no tree pays nothing.
    pub(super) fn a11y_process_event(&mut self, event: &winit::event::WindowEvent) {
        let (Some(adapter), Some(window)) = (self.a11y.as_mut(), self.window.as_ref()) else {
            return;
        };
        adapter.process_event(window.window(), event);
    }
}
impl TerminalApp {
    /// The window's **own clock**: the frame it asks for, and when it has to
    /// be back.
    ///
    /// The **quiet asks** — the caret's blink, the scrollbar's fade, the edge's
    /// tooltip, the drag's preview, the held arrow, the badge, the panel's
    /// animation, the scheduled update and the strip's clock — are one
    /// question with two answers: does the window need a frame, and when does
    /// it have to come back. They are asked here so that the tick's own
    /// answer is not buried in them.
    fn frame_clock(
        &mut self,
        mut needs_frame: bool,
        mut caret_only: bool,
        mut deadline: Option<std::time::Instant>,
    ) -> FrameClock {
        // `scrollbar_fade_due` is the **request** (one frame, at the moment the bar's
        // visibility changes) and `scrollbar_fade_edge_away` is the **deadline** that
        // makes the frame happen at that instant rather than up to a frame period later.
        //
        // Without this the bar would linger until the next event of any kind — a window
        // nobody touches would keep a 6 px stripe over its margin forever, which is the
        // `auto` mode's whole reason for existing.
        if self.scrollbar_fade_due() {
            needs_frame = true;
            caret_only = false;
            if let Some(edge) = self.scrollbar_fade_edge_away() {
                deadline = earlier(deadline, std::time::Instant::now() + edge);
            }
        }
        // The sidebar edge's **tooltip**, with the same two halves the caret's blink
        // has — the **request** (one frame, at the moment the tooltip becomes due) and
        // the **deadline** that makes the frame happen at that instant rather than up
        // to a frame period later.
        //
        // Without the deadline the tooltip would appear only when something else woke
        // the window, and a pointer resting on the edge is not something that does.
        if self.tooltip_due() {
            needs_frame = true;
            caret_only = false;
        } else if let Some(edge) = self.tooltip_edge_away() {
            deadline = earlier(deadline, std::time::Instant::now() + edge);
        }
        // A **drag** over the window: the preview follows the pointer, and
        // `winit` sends no `CursorMoved` during an OLE drag — so the window
        // has to come back on its own to read where the pointer is. The
        // deadline is short, and it exists only while a drag is over the
        // window: an idle window still idles.
        if !self.drag_files.hovered().is_empty() {
            deadline = earlier(
                deadline,
                std::time::Instant::now() + std::time::Duration::from_millis(50),
            );
        }
        // A **held** tab-strip arrow: the deadline is the moment its next step is due,
        // so a held arrow moves at 120 ms rather than at the frame cap.
        if let Some(due) = self.tab_scroll_hold_deadline() {
            deadline = earlier(deadline, due);
        }
        // The **badge's** tooltip, with the same two halves — the request (one
        // frame, at the moment the tooltip becomes due) and the deadline that
        // makes the frame happen at that instant.
        //
        // **One** frame per hover and not one per tick: the badge's clock says
        // when the tooltip became due and says it **once**, so a pointer resting
        // on a badge does not repaint the window for ever.
        if self
            .badge_tooltip
            .take_due(std::time::Instant::now(), self.tooltip_delay_ms)
        {
            needs_frame = true;
            caret_only = false;
        } else if let Some(remaining) = self
            .badge_tooltip
            .until_due(std::time::Instant::now(), self.tooltip_delay_ms)
        {
            deadline = earlier(deadline, std::time::Instant::now() + remaining);
        }
        // The **Settings row's** tooltip, by the same two halves.
        if self
            .setting_tooltip
            .take_due(std::time::Instant::now(), self.tooltip_delay_ms)
        {
            needs_frame = true;
            caret_only = false;
        } else if let Some(remaining) = self
            .setting_tooltip
            .until_due(std::time::Instant::now(), self.tooltip_delay_ms)
        {
            deadline = earlier(deadline, std::time::Instant::now() + remaining);
        }
        // The **host row's** tooltip, by the same two halves.
        if self
            .host_tooltip
            .take_due(std::time::Instant::now(), self.tooltip_delay_ms)
        {
            needs_frame = true;
            caret_only = false;
        } else if let Some(remaining) = self
            .host_tooltip
            .until_due(std::time::Instant::now(), self.tooltip_delay_ms)
        {
            deadline = earlier(deadline, std::time::Instant::now() + remaining);
        }
        // ## The request and the deadline, and why both are here
        //
        // The request is one frame per tick **while something is moving**, and the
        // deadline is the moment the animation ends: without the deadline the last
        // frame would come up to a whole frame period late, and the panel would sit
        // at 99 % of its fade for a sixth of a second.
        //
        // And when nothing is moving the answer is `None` and **no frame is
        // asked for**: a window that asked for a frame every tick would repaint for
        // ever over an animation that has already finished — which is what the
        // polish bar's criterion 6 (input→pixel under 16 ms) is measured against.
        let now = std::time::Instant::now();
        if let Some(until) = self.animator.until_next_frame(now) {
            needs_frame = true;
            caret_only = false;
            deadline = earlier(deadline, now + until);
        }
        // The **scheduled update check**: a window that
        // is open across an interval wakes **at** the end of it, and sleeps until
        // then instead of polling. The deadline is the window's own answer and the
        // loop's business, like every other one here — and `None` is a window that
        // never asks on its own, which is what a switch that is off and a window
        // with nowhere to remember an answer both mean.
        if let Some(at) = self.update_check_deadline() {
            deadline = earlier(deadline, at);
        }
        // The **clock** in the status strip: it changes every second, and the
        // strip is drawn per frame. A window that sleeps until the next second
        // wakes exactly when the clock has changed, and the frame it asks for
        // is the one that shows it — the strip's band is the frame's damage
        // (the draw's own clock comparison).
        //
        // This is the one reason a quiet window asks for a frame, and it asks
        // for **one** frame per second.
        //
        // And only once the window has drawn a frame: a window that has never
        // drawn is asked for its first frame by the rule above, and comparing
        // the clock with a strip that has never been drawn would ask for a
        // frame on every wake-up for ever.
        if self.frames_drawn() > 0 && self.frame_clock_now() != self.last_drawn_clock {
            needs_frame = true;
        }
        FrameClock {
            needs_frame,
            caret_only,
            deadline,
        }
    }

    /// The **proofs** in flight, and the frames they count down.
    ///
    /// Every `--*-verify` counts its own frames down here and then reads the
    /// surface back, and the readback is only meaningful when the frames before
    /// it were drawn — so a proof in flight keeps the old "one frame per tick"
    /// behaviour. Outside a proof this is `false` and an idle window draws
    /// nothing.
    // The proof, once enough frames have gone by for the shell to answer.
    //
    // Read back **after** drawing, and counted per frame rather than per call:
    // `about_to_wait` can fire several times for one redraw, and a frame count
    // that counted calls would claim more frames than were drawn.
    // The zoom proof, first: it needs a sized window, and it is the only proof the zoom
    // has. It is **four steps** rather than two, and each pair of them is one measurement:
    //
    //   1. phase one counts down — the shell has had time to print — and then **waits for
    //      the window to settle** before reading the ink that the zoom will be compared
    //      against. Reading it while the banner is still arriving is how three runs of
    //      `ci/mouse-demo.sh` produced three different pairs (`2340 -> 2498`, `2237 ->
    //      2498`, `2236 -> 2613`) for one correct atlas.
    //   2. the zoom is **applied**, and the settle is forgotten: a resize clears a
    //      pty-backed grid until the shell redraws, so the very next frames are a blank
    //      grid, not a bigger font. Reading them measured 874 pixels against a 3270
    //      before and reported "not re-rasterised" — true of the **screen**, false of the
    //      **atlas**.
    //   3. phase two counts down and then waits for the window to settle **again**.
    //   4. the surface is read back and the verdict printed.
    //
    // A measurement taken before the thing it measures has settled is a measurement of the
    // transition, and a transition is not what was asked about.
    fn step_proofs(&mut self, needs_frame: &mut bool) {
        if let Some(wait) = self.zoom_settle.take() {
            let until = match wait {
                ZoomSettle::Before { until } | ZoomSettle::After { until } => until,
            };
            if self.settled() {
                match wait {
                    ZoomSettle::Before { .. } => self.apply_the_zoom_for_the_proof(),
                    ZoomSettle::After { .. } => self.report_the_zoom(),
                }
            } else if std::time::Instant::now() >= until {
                let which = match wait {
                    ZoomSettle::Before { .. } => "before",
                    ZoomSettle::After { .. } => "after",
                };
                println!(
                    "the window never stopped moving {which} the zoom: it was still changing \
                     {} ms after the wait began, and it had been unchanged for {} of the {} a \
                     readback waits for, so nothing is proven about the zoom",
                    self.settle_ms.saturating_mul(2),
                    self.settle_quiet_ms(),
                    self.settle_ms
                );
                std::process::exit(1);
            } else {
                self.zoom_settle = Some(match wait {
                    ZoomSettle::Before { .. } => ZoomSettle::Before { until },
                    ZoomSettle::After { .. } => ZoomSettle::After { until },
                });
            }
        }
        if let Some(left) = self.zoom_readback_frames.as_mut() {
            *left = left.saturating_sub(1);
            if *left == 0 {
                self.zoom_readback_frames = None;
                // **Arm** the settle rather than reading: the wait for the repaint is a
                // *condition*, and reading on a timer was the thing that was wrong.
                self.zoom_settle = Some(ZoomSettle::After {
                    until: self.zoom_readback_deadline(),
                });
            }
        }

        // Phase one: let the shell print, then **arm** the first settle.
        if let Some(left) = self.zoom_proof_frames.as_mut() {
            *left = left.saturating_sub(1);
            if *left == 0 {
                self.zoom_proof_frames = None;
                self.zoom_settle = Some(ZoomSettle::Before {
                    until: self.zoom_readback_deadline(),
                });
            }
        }

        // The menu proof runs before the verify proof and returns, because it needs a sized
        // window and its own exit: a run that proved the menu and then waited 180 more frames
        // would be a slower way to say the same thing.
        if self.scroll_proof.is_some() {
            self.step_scroll_proof();
        }
        // The selection's colour, after a **drag** the display server sent. The
        // counter is the wait for that drag; the readback happens only once a
        // selection exists **and** the window has settled, because a readback
        // taken mid-drag would measure a transition.
        if let Some(left) = self.selection_proof_frames {
            if self.selection().is_some() && self.settled() {
                self.selection_proof_frames = None;
                match self.prove_the_selection_draws() {
                    Some((covered, before, compared)) => {
                        println!(
                            "the selection coloured {covered} of {compared} pixels of the \
                             terminal band ({before} of them before it was made)"
                        );
                        std::process::exit(if covered > before { 0 } else { 1 });
                    }
                    None => {
                        println!(
                            "the surface could not be read back, or the selection is not valid \
                             for the grid, so nothing is proven about the selection's colour"
                        );
                        std::process::exit(1);
                    }
                }
            } else if left == 0 {
                self.selection_proof_frames = None;
                println!(
                    "no selection was made within the frames this run was given, so nothing is \
                     proven about the selection's colour"
                );
                std::process::exit(1);
            } else {
                self.selection_proof_frames = Some(left - 1);
            }
        }
        if let Some(left) = self.panel_proof_frames.as_mut() {
            *left = left.saturating_sub(1);
            if *left == 0 {
                self.panel_proof_frames = None;
                match self.prove_the_panel_dims() {
                    Some((
                        sidebar_differing,
                        sidebar_compared,
                        panel_differing,
                        panel_compared,
                    )) => {
                        println!(
                            "the panel dimmed {sidebar_differing} of {sidebar_compared} pixels of \
                             the sidebar band, and toggling the dim changed {panel_differing} of \
                             {panel_compared} pixels inside the panel's own band"
                        );
                        let ok = sidebar_differing > 0 && panel_differing == 0;
                        std::process::exit(if ok { 0 } else { 1 });
                    }
                    None => {
                        println!(
                            "the surface could not be read back, so nothing is proven about the \
                             panel's dim"
                        );
                        std::process::exit(1);
                    }
                }
            }
        }

        if let Some(left) = self.menu_proof_frames.as_mut() {
            *left = left.saturating_sub(1);
            if *left == 0 {
                self.menu_proof_frames = None;
                match self.prove_the_menu_draws() {
                    Some((differing, total)) => {
                        println!(
                            "the context menu changed {differing} of {total} pixels when it \
                             opened"
                        );
                        std::process::exit(if differing > 0 { 0 } else { 1 });
                    }
                    None => {
                        println!(
                            "the surface could not be read back, so nothing is proven about \
                             the menu"
                        );
                        std::process::exit(1);
                    }
                }
            }
        }

        if let Some(left) = self.menu_bar_proof_frames.as_mut() {
            *left = left.saturating_sub(1);
            if *left == 0 {
                self.menu_bar_proof_frames = None;
                match self.prove_the_menu_bar_draws() {
                    Some((differing, total)) => {
                        println!(
                            "the menu bar's drop-down changed {differing} of {total} pixels when \
                             it opened"
                        );
                        std::process::exit(if differing > 0 { 0 } else { 1 });
                    }
                    None => {
                        println!(
                            "the surface could not be read back, so nothing is proven about \
                             the menu bar's drop-down"
                        );
                        std::process::exit(1);
                    }
                }
            }
        }

        if let Some(left) = self.shot.as_mut() {
            // `--shot`'s countdown. The frame that reaches zero is the one the
            // **draw** photographs, so this only moves the counter and asks for
            // frames (`proof_wants_frames` does the asking).
            if left.frames > 0 {
                left.frames -= 1;
                *needs_frame = true;
            }
        }
    }

    /// The per-frame work: take finished connections, then read every pane.
    ///
    /// Split out of [`TerminalApp::about_to_wait`] so that it can be **tested** —
    /// the event loop needs a window and a display server, and "every pane is read,
    /// not only the visible one" is a property of this method and not of winit.
    /// The mutation check is what demanded it: pumping only the active pane changed
    /// nothing in the suite.
    ///
    /// Returns whether this tick produced **something a frame has to show**: a
    /// connection finished, a pane read bytes, a session ended, or one of the
    /// channels the window polls delivered a panel, a prompt, a search step or a
    /// note. `about_to_wait` asks for a redraw only when the answer is `true`, and
    /// that is what makes an idle window idle: the loop still wakes at the frame cap
    /// to poll the sessions (`ControlFlow::WaitUntil`), but a tick with nothing new
    /// draws nothing. Before this, every tick ended with an unconditional
    /// `request_redraw`, so twenty idle panes redrew the whole window sixty times a
    /// second — `gui_idle_cpu_20_sessions`, 306 % of one core on the software
    /// rasteriser.
    pub fn tick(&mut self) -> bool {
        // One flag, set by every step below that can change what a frame draws. A
        // step that returns nothing visible leaves it alone: a tick with no damage
        // must ask for no frame, or the window is back to redrawing sixty times a
        // second over a screen that did not change.
        let mut changed = false;
        changed |= self.tick_conflict_dialog();
        changed |= self.tick_move_batch();
        changed |= self.tick_when_done();
        // The **display-scale capture**: the window is
        // told that its monitor changed, and it posts the `WM_DPICHANGED` that
        // Windows would send. It is polled **here** — on the tick, before the
        // frame — because the message it posts is handled by the window's own
        // event loop, and the scale it moves to is applied there.
        //
        // A window without the capture has no capture to poll, and pays nothing.
        if self.dpi_capture.is_some() {
            let hwnd = self.native_hwnd();
            let scale = self.surface_scale;
            if let Some(capture) = self.dpi_capture.as_mut() {
                capture.poll(hwnd, scale);
            }
        }
        // A failure of the dark title bar (Windows) recorded while the window was
        // created, after the opening note was composed: it reaches the strip here.
        if let Some(detail) = crate::theme::take_title_bar_failure() {
            self.note = tr!("status.title-bar-failed", "detail" => &detail);
            changed = true;
        }
        // The **catalogue's** own gap: a key that **no** catalogue has is
        // shown as the key itself, and the guide promises that the program
        // **says so**, naming the key — so a missing translation is a fact a
        // person can act on and not a silent change of language. The strip
        // says it **once**: the note is kept, so a later note about the work
        // is not taken away by this one.
        if let Some(note) = super::init::language_fallback_note() {
            if self.language_note.as_deref() != Some(note.as_str()) {
                self.language_note = Some(note.clone());
                self.note = note;
                changed = true;
            }
        }
        // A zoom asked for by `Ctrl+wheel` is applied **here**, and not in the wheel handler,
        // because it needs the window — and the wheel handler runs inside a `match` arm that
        // already borrows it. One place, and it runs before the frame is drawn, so the frame
        // after the notch is already at the new size.
        changed |= self.apply_pending_zoom();

        // A **held** tab-strip arrow: the press moved one tab and this is the repeat.
        // On the tick and not on a timer of its own, for the reason every other clock
        // in this window is here: a frame is where a deadline is noticed. The same
        // call takes the grid's page arrow — one gesture, and one reading of the
        // clock.
        changed |= self.tick_held_arrows_at(std::time::Instant::now());

        // Text that was handed to the window before it opened is put in the pane
        // **here**, for the same reason the zoom is: the pane does not exist
        // before the window does, so the text cannot be written any earlier.
        changed |= self.apply_pending_text();
        // And the **demo state** a capture asked for, after the text — a selection
        // over the corpus needs the corpus to be in the grid, and a search needs
        // something to find.
        changed |= self.apply_pending_demo_state();
        // The **model's answer**, if the worker has finished. Polled here and
        // not waited for: the window draws while the endpoint answers, and a
        // call that outlives the window is dropped with it.
        changed |= self.poll_ai_answer();
        // What the tunnel runtime said is taken **here** too, so an
        // answer that arrives while the window sits still draws a whole frame.
        changed |= self.refresh_tunnels();
        // The tunnel's connection is opened on the tunnels' worker — later
        // than the panel's row — and a store that refused the write has to
        // reach the person who ticked *Remember the password*.
        changed |= self.say_tunnel_password_reports();

        // The **file picker's** answer: the operating system's dialog is up
        // on a worker thread and the window keeps drawing, and this is the
        // only place its channel is read — so the download and the upload
        // happen in the frame the answer arrives in.
        changed |= self.tick_file_pick();

        // The scrollback's own fault, on the status strip — **once**, when it
        // happens. A history that could not be read back shows a placeholder
        // row, and a placeholder row with no sentence is a bug a person cannot
        // report.
        changed |= self.say_the_scrollback_fault();

        // The **notices'** lifetimes: a fact ends by itself, and the frame
        // is where that is noticed — the same reason every other clock in
        // this window is here.
        changed |= self.expire_notices();

        // Connections that finished while the loop was asleep. Collect their
        // notes before handling prompt actions, so a same-frame connection result
        // cannot overwrite feedback from an action such as copying a fingerprint.
        // This remains before the pane pump, so an arrived session is pumped in
        // the same frame and can already have painted its first prompt.
        changed |= self.collect_opened_inner();

        // The two halves of the prompt bridge, in the order they must happen.
        //
        // **Answers first, then questions.** A panel that was just answered closes, and a
        // worker that has been parked since the panel opened is released before a second
        // panel is opened over it — a window that opened the next question first would show
        // a dialog to somebody who is already typing an answer to the first one.
        changed |= self.answer_prompts();
        changed |= self.open_next_prompt();

        // The **requests that arrived over the socket**.
        //
        // Here and not on the socket's thread: the window owns its panes, and
        // a thread that changed them would be a second opinion about what the
        // window shows. The socket's thread only ever **waits**.
        changed |= self.drain_ipc() > 0;

        // What the **rotation's worker** has said. It runs on a thread of its
        // own and reaches the window through a channel, and this is the only
        // place that channel is read — so the steps of a rotation appear on
        // the panel as they happen.
        self.keep_long_note();
        self.keep_failed_rows();
        changed |= self.tick_rotation();
        changed |= self.tick_remote_keys();
        // The **vault's unlock**: it asks the master password on a thread of
        // its own and reaches the window through a channel, and this is the
        // only place that channel is read — so the host panel comes back
        // with the store's answer.
        changed |= self.tick_vault_unlock();
        changed |= self.tick_key_batch();
        // What the **updater's worker** has said. The check runs on a thread
        // of its own — the window's thread draws, it does not wait for a
        // server — and reaches the window through a channel.
        changed |= self.tick_update();
        // Use sudo: what the browser's sudo worker has said.
        changed |= self.tick_sudo();
        // The same channel shape, and the same rule that the window's thread
        // never waits for a server — but this one asks by itself, on the start
        // and then every `update.check_interval_h`, and it is the reason the
        // interval means what the guide says it means.
        changed |= self.tick_update_schedule();

        // The **search's** next block. One block per frame, so a search of a
        // hundred thousand lines is read over a hundred frames instead of freezing
        // the window for the length of the history.
        //
        // It asks for its own frame (`step_search` ends with `request_redraw`), so
        // its progress does not have to come back through this flag.
        self.tick_search();

        // The **keybindings panel's** pending chord prefix. The timeout drops
        // the prefix — a first step nobody completed is the whole sequence —
        // and the frame is where the deadline is noticed.
        self.keybindings_expire(std::time::Instant::now());
        // The settings-input plan **T6**: the same rule for the **Settings
        // page's** armed capture, beside the panel's — one machine, one
        // place its deadline is noticed.
        self.settings_capture_expire(std::time::Instant::now());

        // The rows of a **parallel run**. The run happens on a thread of its
        // own and reaches the window through a channel, and this is the only
        // place that channel is read — so the rows of a run appear on the panel
        // as they arrive.
        changed |= self.drain_parallel();

        // The **key generation** that is running (QA5C): the same shape as the
        // run's worker — a thread of its own that reports through a channel.
        changed |= self.drain_keygen();

        // A local **move** that runs on its worker (CODE-A-9).
        changed |= self.drain_local_files();

        changed |= self.tick_reconnects(std::time::Instant::now());

        // The **layout file**: the write is **debounced**, and the frame is where
        // the deadline is noticed. A window that is killed before the deadline
        // keeps the file it had, which is whole — the write is atomic.
        self.tick_layout();
        self.tick_geometry();
        self.tick_settings_file();
        changed |= self.tick_bookmarks_file();

        // The **panes'** pump: the shells read before the frame is drawn.
        let mut pump = self.pump_panes();
        changed |= pump.changed;
        if pump.active_output {
            self.typed_ssh_scan_pending = true;
            self.typed_ssh_last_output_at = Some(std::time::Instant::now());
        }
        let typed_ssh_scan_due = crate::typed_ssh_offer::typed_ssh_scan_due(
            self.typed_ssh_scan_pending,
            self.typed_ssh_last_output_at,
            std::time::Instant::now(),
        );
        if typed_ssh_scan_due {
            self.typed_ssh_scan_pending = false;
            self.refresh_typed_ssh_command();
            let prompt_changed = self.active_pane().is_some_and(|pane| {
                let grid = pane.session.terminal().grid();
                let line = grid.viewport_row_text(grid.cursor().row);
                crate::typed_ssh_offer::remote_shell_prompt(&line)
                    || line.to_ascii_lowercase().contains("permission denied")
            });
            if prompt_changed {
                changed |= self.observe_typed_ssh_password();
            }
            changed |= self.maybe_offer_typed_ssh();
        }
        if !pump.background_activity.is_empty() {
            for pane_id in pump.background_activity {
                if let Some((index, tab)) = self
                    .tabs
                    .iter_mut()
                    .enumerate()
                    .find(|(_, tab)| tab.tree.leaves().contains(&pane_id))
                {
                    if Some(index) != pump.active_tab_index {
                        tab.attention = true;
                    }
                }
            }
        }
        if pump.active_bell_flash {
            self.bell_flash_pending = true;
        }
        for pane_id in pump.background_bells {
            if let Some((index, tab)) = self
                .tabs
                .iter_mut()
                .enumerate()
                .find(|(_, tab)| tab.tree.leaves().contains(&pane_id))
            {
                if Some(index) != pump.active_tab_index {
                    tab.attention = true;
                }
            }
        }
        // A **serial device** that went away: the pane says so and offers the
        // reconnect (QA5C). It is asked **after** the pump, because the pump
        // is what learns that the device is gone.
        changed |= self.note_serial_devices();
        // A **serial log** that stopped: the strip says so, once — a log that
        // stopped silently is a log a person trusts when they should not.
        changed |= self.note_serial_log_failures();
        // **Highest index first**, because closing a pane renumbers the ones above
        // it, and the indices were collected before anything was closed.
        pump.ended.sort_by_key(|(index, _)| *index);
        for (index, reason) in pump.ended.into_iter().rev() {
            self.end_pane(index, &reason);
            changed = true;
        }
        // The SFTP browser follows the active session.
        //
        // The **Files page** is the browser's other reader: its remote pane is
        // the browser's listing, so the page follows the session too — and a
        // browser that was opened while a connect was running attaches to the
        // session that arrived.
        if (self.side_tab == chrome::SideTab::Sftp || self.files_page_is_shown())
            && !self.panes.is_empty()
        {
            let before = self.sftp_owner;
            if !self.sftp_follow_active() {
                self.open_sftp_pane();
                // The page's remote pane is the browser's listing: it is the
                // browser that changed, so the page is filled again.
                self.files_fill_remote();
            }
            // A browser that was put back is a change the frame has to draw.
            if self.sftp_owner != before {
                changed = true;
            }
        }
        // The **wait for a listing** has phases of its own — the dimmed rows, the
        // load bar after 300 ms, *Still waiting* after 10 s — and a phase that
        // changes with no byte arriving is still a frame to draw. The bar runs
        // while it shows, so those ticks draw too; an idle pane draws nothing.
        let phase = self
            .sftp
            .as_ref()
            .map(|pane| pane.load_phase(std::time::Instant::now()))
            .unwrap_or_default();
        if phase != self.sftp_last_phase || phase.shows_bar() {
            changed = true;
        }
        self.sftp_last_phase = phase;
        // A **remote** session whose channel closed (the server went away, the
        // link dropped, or the keepalive found nothing there) is not a live
        // session any more: the pane says so and offers the reconnect. A local
        // shell's end is the shell's own business.
        let stopped: Vec<usize> = self
            .panes
            .iter()
            .enumerate()
            .filter(|(_, pane)| {
                pane.origin.is_host() && pane.tab.connected && pane.session.is_eof()
            })
            .map(|(index, _)| index)
            .collect();
        for index in stopped {
            self.mark_session_stopped(index);
            changed = true;
        }
        self.poll_prompt_watches();
        changed |= self.drain_images();
        // The **clipboard** requests a program made (`OSC 52`). After the pump,
        // for the same reason the images are: a request that arrived with this
        // frame's output is acted on in this frame.
        changed |= self.drain_osc52();
        // The host panel's **reveal ends by itself**, and the clipboard is
        // cleared when the copy's time is up. Both are asked here, because the
        // panel has no timer of its own and the window's loop is the only clock
        // that ticks. The **drop preview**: while a drag is over the window,
        // the pointer's place is read from the platform, because `winit` sends
        // no `CursorMoved` during an OLE drag and the label has to follow the
        // pointer.
        changed |= self.tick_drop_preview();
        changed |= self.tick_host_panel();
        // A **tree row being carried**: the folder the pointer rests on opens
        // and the tree scrolls at its edge.
        changed |= self.tick_tree_drag();
        // The **sealed startup macro** of the bookmark the session belongs to.
        // It is driven **after** the panes were read, so a `wait_for` matches
        // the text that is on the screen now and not the text of the previous
        // frame.
        changed |= self.tick_startup_macro(std::time::Instant::now());
        // The **macro that is playing**. It is driven here too, and for the
        // same reason: a `wait_for` matches the text that is on the screen
        // now.
        changed |= self.tick_macro_playback(std::time::Instant::now());
        // The **pending MCP waits**: after the pump, so the wait sees the
        // output of this frame and never sleeps on the UI thread.
        changed |= self.tick_mcp_waits_at(std::time::Instant::now());
        changed |= self.tick_mcp_activity_at(std::time::Instant::now());
        changed
    }

    /// The **panes'** pump for one frame, and what it produced.
    ///
    /// Read the shells *before* drawing, so the frame shows what just arrived.
    ///
    /// This does not block: the master is non-blocking, so a shell that has not
    /// written yet costs one `read` returning `EWOULDBLOCK`.
    ///
    /// **Every** pane, not only the visible one. A background SSH session is still
    /// receiving output into a buffer nobody reads; reading it here is what keeps
    /// that buffer from growing for as long as the tab is in the background, and
    /// it is why switching to a background tab shows what it said while it was
    /// hidden rather than a frozen screen.
    ///
    /// ## A pane that faults does **not** take the window with it
    ///
    /// Each pane's pump is wrapped in `catch_unwind`, and a fault the transport
    /// reports ends **that** pane and only that pane: the tab closes, the reason
    /// goes on the status strip, and the other tabs carry on.
    ///
    /// The pump's answers — a pane that ended, a background tab that has
    /// something to say, a bell — are the frame's facts, and they are one
    /// value rather than four.
    fn pump_panes(&mut self) -> PumpOutcome {
        let mut changed = false;
        let mut ended: Vec<(usize, String)> = Vec::new();
        let mut background_activity = Vec::new();
        let mut background_bells = Vec::new();
        let mut active_bell_flash = false;
        // ## A **time budget** per frame
        //
        // The panes' reads are bounded in bytes, which is not a bound in time: ten flooded
        // panes at a megabyte each kept the tick for seconds, and the socket's request, the
        // keys and the frame all waited behind them. The pane the person is looking at is
        // served first and has the budget to itself; the others **share** one budget and are
        // served round-robin from where the last frame stopped, so none is starved. What is
        // not read this frame stays in the transport's queue for the next one.
        let n = self.panes.len();
        let now = std::time::Instant::now();
        let active_deadline = now + PUMP_BUDGET;
        let active = self.active_pane_index();
        let background_deadline = now + PUMP_BUDGET * 2;
        let active_tab_index = self.active_session_tab();
        let mut order: Vec<usize> = Vec::with_capacity(n);
        order.extend(active);
        let start = if n == 0 { 0 } else { self.pump_rotor % n };
        order.extend(
            (0..n)
                .map(|k| (start + k) % n)
                .filter(|i| Some(*i) != active),
        );
        let mut first_unserved: Option<usize> = None;
        let mut active_output = false;
        for index in order {
            let deadline = if Some(index) == active {
                active_deadline
            } else {
                background_deadline
            };
            if first_unserved.is_none()
                && Some(index) != active
                && std::time::Instant::now() >= deadline
            {
                first_unserved = Some(index);
            }
            let pane = &mut self.panes[index];
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                pane.session.pump_until(Some(deadline))
            }));
            match outcome {
                // Bytes were parsed — the frame has something new to show. A session
                // that reached its **end** is a change too, even with no bytes: the
                // tab's own row and the status strip say so, and nothing else would
                // ask for that frame (the shell printed nothing on its way out).
                Ok(Ok(parsed)) => {
                    let finished = pane.session.is_eof();
                    let bell = pane
                        .session
                        .terminal_mut()
                        .take_bell_event(std::time::Instant::now());
                    let bell_mode = super::tabs::BellMode::from_setting(
                        self.settings.str_or_default("terminal.bell"),
                    );
                    let handled_bell = bell && bell_mode.enabled();
                    changed |= parsed > 0 || finished || handled_bell;
                    active_output |= Some(index) == active && parsed > 0;
                    if handled_bell && bell_mode.sound {
                        #[cfg(windows)]
                        {
                            #[link(name = "user32")]
                            unsafe extern "system" {
                                #[link_name = "MessageBeep"]
                                fn message_beep(kind: u32) -> i32;
                            }
                            // SAFETY: MessageBeep is a process-independent Win32 API with
                            // no pointer arguments; the system chooses the configured sound.
                            unsafe {
                                message_beep(u32::MAX);
                            }
                        }
                    }
                    let tab_is_active = self
                        .tabs
                        .iter()
                        .position(|tab| tab.tree.leaves().contains(&pane.id))
                        .is_some_and(|tab_index| Some(tab_index) == active_tab_index);
                    if super::tabs::should_mark_background_activity(
                        self.settings.bool_or_default("ui.background_activity"),
                        tab_is_active,
                        parsed,
                        finished,
                    ) {
                        background_activity.push(pane.id);
                    }
                    if handled_bell && !tab_is_active {
                        background_bells.push(pane.id);
                    } else if handled_bell
                        && bell_mode.visual_flash(
                            crate::motion::ReducedMotion::prefers_reduced_motion(
                                &crate::motion::SystemReducedMotion,
                            ),
                        )
                    {
                        active_bell_flash = true;
                    }
                }
                // The code that **serves** this session panicked. The session is
                // over and the reason is a defect of this program.
                Ok(Err(crate::session::SessionError::Fault(reason))) => ended.push((index, reason)),
                // An ordinary I/O error is **not** an end: the session may still be
                // there, and a transient error must not close a tab.
                Ok(Err(_)) => {}
                // A panic in the session's own code — the parser, the grid. The
                // same path, and the same sentence.
                Err(payload) => ended.push((index, session_panic_reason(payload))),
            }
        }
        // The next frame starts the background round where this one ran out of time.
        self.pump_rotor = first_unserved.unwrap_or(start + 1);
        PumpOutcome {
            changed,
            ended,
            background_activity,
            background_bells,
            active_bell_flash,
            active_output,
            active_tab_index,
        }
    }

    /// The host panel's own time: the reveal and the clipboard.
    pub(super) fn tick_host_panel(&mut self) -> bool {
        let mut changed = false;
        let revealed = self.host_panel.as_mut().is_some_and(|p| p.tick());
        if revealed {
            self.rebuild_host_panel();
            self.note = tr!("status.password-hidden");
            changed = true;
        }
        let due = self
            .host_panel
            .as_ref()
            .is_some_and(|p| p.clipboard_is_due());
        if due {
            if let Some(state) = self.host_panel.as_mut() {
                state.clear_clipboard_timer();
            }
            match self.clipboard.set_text("") {
                Ok(()) => self.note = tr!("status.copied-password-cleared"),
                Err(e) => {
                    self.note = tr!("status.clipboard-clear-failed", "e" => &e.to_string());
                }
            }
            changed = true;
        }
        changed
    }
}
impl TerminalApp {
    /// Where the grid's cell (0, 0) is in the window, for hit-testing an image.
    ///
    /// The **layout's** rectangle and not a recomputation: `layout_for` is what
    /// the painter used, and a second implementation of "where is the grid" is
    /// how a click lands on the wrong image.
    pub fn grid_origin(&self) -> (f32, f32) {
        let l = self.layout_for(self.last_size);
        (l.terminal.x, l.terminal.y)
    }
}
impl TerminalApp {
    /// The cell size and the grid's size, which a placement is clamped to.
    pub(super) fn cell_and_grid(&self) -> ((f32, f32), (u16, u16)) {
        let cell = (
            self.metrics.cell_width.max(1.0),
            self.metrics.cell_height.max(1.0),
        );
        let grid = self
            .active_pane()
            .map(|p| {
                let g = p.session.terminal().grid();
                (g.cols(), g.rows())
            })
            .unwrap_or((1, 1));
        (cell, grid)
    }
}
impl TerminalApp {
    /// The loop's **wake-up**.
    ///
    /// The proxy is how the accessibility adapter's thread wakes the loop, and
    /// the loop is the only thing that can hand one out — so the router
    /// (`windows.rs`) gives it to every window it opens.
    pub fn set_wakeup(&mut self, wakeup: winit::event_loop::EventLoopProxy<()>) {
        // The IPC thread wakes the loop through the **same** proxy: the loop
        // has one proxy, and a second one would be a second thing that has to
        // be kept alive.
        if let Some(ipc) = self.ipc_wakeup.as_ref() {
            ipc.set(wakeup.clone());
        }
        self.a11y_proxy = Some(wakeup);
    }

    /// Hands the window the **IPC bridge**.
    ///
    /// The bridge is the window's end of the channel the socket's thread
    /// writes into, and the wake-up is the way that thread says "there is
    /// something for you". Both are given **together**, because a bridge
    /// without a wake-up is a request that waits for the next frame, and a
    /// wake-up without a bridge is a window that wakes for nothing.
    pub fn with_ipc(
        mut self,
        bridge: crate::ipc_server::IpcBridge,
        wakeup: crate::ipc_server::Wakeup,
    ) -> Self {
        self.ipc = Some(bridge);
        self.ipc_wakeup = Some(wakeup);
        self
    }

    /// Carries out the requests that arrived over the socket.
    ///
    /// Called from the **tick**, and not from the socket's thread: the window
    /// owns its panes, and a thread that changed them would be a second
    /// opinion about what the window shows.
    ///
    /// Public so a test — or an event loop other than winit's — can drive the
    /// same step the window drives.
    pub fn drain_ipc(&mut self) -> usize {
        let Some(bridge) = self.ipc.as_ref() else {
            return 0;
        };
        let requests = bridge.drain();
        let count = requests.len();
        for request in requests {
            crate::ipc_server::carry_out(self, request);
        }
        count
    }

    /// How many requests are waiting for this window.
    pub fn pending_ipc_requests(&self) -> usize {
        self.ipc.as_ref().map_or(0, |bridge| bridge.pending())
    }

    /// Create the window and answer the id it has.
    ///
    /// The window is created **once**: a window that is already open keeps the
    /// id it has, so the router's table stays right.
    pub fn open_window(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
    ) -> Option<winit::window::WindowId> {
        if self.window.is_none() {
            self.open(event_loop);
        }
        let id = self.window.as_ref().map(|w| w.window().id());
        // The window's own id: the entry of the registry that is **this**
        // window, and the one *Move to window…* leaves out.
        self.window_id = id;
        id
    }

    /// A **user event** — and the only one this window has.
    ///
    /// It is the **accessibility adapter's** wake-up: a screen reader has
    /// asked for the tree, and the tree is published by a **frame**. A
    /// window that is idle draws no frame, so without this the reader would
    /// wait for ever on a window nobody is typing into.
    pub fn on_user_event(&mut self) {
        self.request_redraw();
    }

    /// One **window event**, routed to this window by `windows.rs`.
    ///
    /// The window is **not** the handler any more: the router is, and it
    /// gives the window the events that carry its own id. What the window
    /// answers is what the router needs to know — whether the window stays,
    /// whether it closes, or whether the program is finished.
    pub fn on_window_event(
        &mut self,
        event: winit::event::WindowEvent,
    ) -> crate::windows::RoutedOutcome {
        use winit::event::WindowEvent as E;
        // The **accessibility adapter** is told about every window event
        // **before** the window handles it: the adapter needs the focus and
        // the geometry to place the tree, and a tree placed against the
        // window's old size is a tree in the wrong place.
        self.a11y_process_event(&event);
        // While a dialog window shows the panel the owner takes **no** keyboard
        // or pointer-button input: Windows disables the window too, X11 does
        // not, and a key that reached the terminal behind a password prompt
        // would be a leak.
        if self.dialog_open
            && matches!(
                event,
                E::KeyboardInput { .. }
                    | E::MouseInput { .. }
                    | E::MouseWheel { .. }
                    | E::Ime(_)
                    | E::DroppedFile(_)
                    | E::HoveredFile(_)
            )
        {
            return crate::windows::RoutedOutcome::Stay;
        }
        match event {
            E::CloseRequested => self.on_close_requested(),
            E::Resized(size) => self.on_resized(size),
            E::ScaleFactorChanged { scale_factor, .. } => {
                self.on_scale_factor_changed(scale_factor)
            }
            E::ModifiersChanged(m) => self.on_modifiers_changed(m),
            E::HoveredFile(path) => self.on_hovered_file(path),
            E::HoveredFileCancelled => self.on_hovered_file_cancelled(),
            E::DroppedFile(path) => self.on_dropped_file_event(path),
            E::Focused(focused) => self.on_focused(focused),
            E::KeyboardInput { event, .. } => self.on_keyboard_input(event),
            E::Ime(winit::event::Ime::Commit(text)) => self.on_ime_commit(text),
            E::CursorMoved { position, .. } => self.on_cursor_moved(position),
            E::CursorLeft { .. } => self.on_cursor_left(),
            E::MouseInput { state, button, .. } => self.on_mouse_input(state, button),
            E::MouseWheel { delta, .. } => self.on_mouse_wheel(delta),
            E::RedrawRequested => {
                self.draw();
                crate::windows::RoutedOutcome::Stay
            }
            _ => crate::windows::RoutedOutcome::Stay,
        }
    }

    /// The window's own answer to the event.
    fn on_close_requested(&mut self) -> crate::windows::RoutedOutcome {
        // A window with **sessions** asks before it goes, when
        // `general.confirm_close_with_sessions` says so.
        //
        // The question is asked **instead** of the close, not after it:
        // a window that closed and then asked would have closed.
        if self.close_needs_confirm() {
            self.ask_close_confirm(CloseScope::Window);
            return crate::windows::RoutedOutcome::Stay;
        }
        // The **registry**: the window is gone, so the other windows must
        // not offer it.
        self.forget_in_registry();
        // Drop the window before exiting, while the surface's device is
        // still alive — the drop order `window.rs` is about.
        self.close_window();
        self.panes.clear();
        self.tabs.clear();
        self.cancel_pending_prompts();
        // The **router** ends the program — or not: this window closes, and
        // the router closes the program only when it was the last one.
        crate::windows::RoutedOutcome::Close
    }

    /// The window's own answer to the event.
    fn on_resized(&mut self, size: winit::dpi::PhysicalSize<u32>) -> crate::windows::RoutedOutcome {
        let inner_before = self.window.as_ref().map(|w| w.window().inner_size());
        if let Some(w) = self.window.as_mut() {
            w.reconfigure();
        }
        self.sync_size();
        let inner_after = self.window.as_ref().map(|w| w.window().inner_size());
        tracing::info!(
            target: "emuterra_ui::window_resize",
            winit_event = "Resized",
            event_width = size.width,
            event_height = size.height,
            inner_size_before = ?inner_before,
            inner_size_after = ?inner_after,
            "winit window size event"
        );
        // The surface was just reconfigured and holds nothing the compositor
        // can show: the tick asks for a frame only on damage, so the resize
        // itself has to ask. Before the redraw was gated, the next tick
        // covered this.
        self.request_redraw();
        crate::windows::RoutedOutcome::Stay
    }

    /// The window's own answer to the event.
    // A new scale factor means every cached icon is rasterised at the **wrong
    // size**. The cache is keyed by `(use, px)` so it would simply miss and
    // rasterise again — into a store that already holds the old ones, which fills
    // up and starts **refusing** uploads. That refusal is permanent: a refused
    // icon is a letter on a plate for the rest of the session.
    //
    // It also means the whole window is drawn at a different size: the cell, the
    // chrome's bands and the grid's column count all follow the scale. So the
    // scale is **applied** here, through the one function that applies it, and
    // not merely noted.
    fn on_scale_factor_changed(&mut self, scale_factor: f64) -> crate::windows::RoutedOutcome {
        let inner_size = self.window.as_ref().map(|w| w.window().inner_size());
        tracing::info!(
            target: "emuterra_ui::window_resize",
            winit_event = "ScaleFactorChanged",
            scale_factor,
            inner_size = ?inner_size,
            "winit window size event"
        );
        if let Some(w) = self.window.as_mut() {
            w.clear_icons();
        }
        self.apply_scale(scale_factor as f32);
        // Every cached icon and every cell's size just changed: the frame
        // has to be drawn, and the tick no longer draws for free.
        self.request_redraw();
        crate::windows::RoutedOutcome::Stay
    }

    /// The window's own answer to the event.
    fn on_modifiers_changed(
        &mut self,
        m: winit::event::Modifiers,
    ) -> crate::windows::RoutedOutcome {
        // winit reports modifiers on their own event, not on the key
        // event, so the state has to be remembered. Tracking it is also
        // what makes a `ctrl+q` release-safe: the quit is decided on the
        // press with the modifiers that were held then.
        //
        // A **change** asks for a frame: the menu bar's mnemonic underlines
        // are drawn from this state, and a window with a steady caret and
        // no output draws no frames at all, so the underline could
        // otherwise wait for unrelated damage or stay painted after `Alt`
        // came up.
        self.mods_changed(m.state());
        crate::windows::RoutedOutcome::Stay
    }

    /// The window's own answer to the event.
    // A file is **over the window**: the drag's list is named here, file by
    // file, before any drop. The window keeps it so a two-file drop is
    // carried out **once** with both paths, and so the region the pointer
    // is over can be read while the drag is still on the screen.
    fn on_hovered_file(&mut self, path: std::path::PathBuf) -> crate::windows::RoutedOutcome {
        self.drag_hover(path);
        // The **preview**: the drag is over the window, and the label says
        // what it will do where it is released.
        if self.refresh_drop_preview() {
            self.request_redraw();
        }
        crate::windows::RoutedOutcome::Stay
    }

    /// The window's own answer to the event.
    // The drag left without dropping: nothing is carried out.
    fn on_hovered_file_cancelled(&mut self) -> crate::windows::RoutedOutcome {
        self.drag_cancelled();
        self.request_redraw();
        crate::windows::RoutedOutcome::Stay
    }

    /// The window's own answer to the event.
    // A file was **dropped on the window**, and **where** the pointer is
    // decides what it means: the paths are written into the terminal's
    // input line, or the file is uploaded into the folder under the
    // pointer, or.
    fn on_dropped_file_event(&mut self, path: std::path::PathBuf) -> crate::windows::RoutedOutcome {
        let at =
            crate::drop_point::drop_point(self.window.as_ref().map(|w| w.window()), self.cursor);
        let region = at.map_or(crate::drop_upload::DropRegion::Other, |point| {
            self.drop_region_at(point)
        });
        self.on_drag_dropped(path, region);
        self.request_redraw();
        crate::windows::RoutedOutcome::Stay
    }

    /// The window's own answer to the event.
    // The caret goes hollow while this window does not have the keyboard.
    // Before this arm the window kept a filled block over whatever the
    // shell's last prompt was, in another window entirely — and a filled
    // block hides the character under it, so the last thing typed stayed
    // invisible for as long as the focus was elsewhere.
    //
    // The redraw is asked for **only on a change**, for the reason
    // `CursorMoved` is: winit sends `Focused` again after things that did
    // not change it, and every one of those would be a frame.
    fn on_focused(&mut self, focused: bool) -> crate::windows::RoutedOutcome {
        if self.set_focused(focused) {
            self.request_redraw();
            // xterm's mode `1004` — the program that asked for the focus
            // reports is told when the window gained and lost the keyboard.
            // **Only on a change**, for the same reason the redraw is asked
            // for only on a change: winit sends `Focused` again after
            // things that did not change it.
            self.report_focus(focused);
            // A listing is a snapshot; coming back to the
            // window re-reads the Files page's two panes, so a file
            // removed elsewhere disappears.
            if focused && self.files_page_is_shown() {
                self.files_refresh_after_transfer();
            }
        }
        crate::windows::RoutedOutcome::Stay
    }

    /// The window's own answer to the event.
    fn on_keyboard_input(
        &mut self,
        event: winit::event::KeyEvent,
    ) -> crate::windows::RoutedOutcome {
        // **Only the press.** A `KeyEvent` arrives twice per keystroke
        // — pressed and released — and acting on both writes every
        // character to the shell twice. `repeat` is deliberately not
        // filtered: holding a key down must repeat, which is what makes
        // backspace through a long line usable.
        if event.state != winit::event::ElementState::Pressed {
            return crate::windows::RoutedOutcome::Stay;
        }
        // All of it — the input mark, the quick-connect row's first refusal and
        // `action_for` — is `press`. See its doc comment for why the handler is not
        // allowed to do any of it: a line inside `window_event` is not reachable by
        // a test, and the mutation "the input mark is never taken" was uncaught
        // until this function existed. The open context menu takes the keyboard
        // **first**. While it is open, `Up`/`Down`/`Enter`/`Esc` belong to the menu
        // and **every other key closes it and is consumed** — nothing reaches
        // `press`, so no chord the menu prints can do something else while the menu
        // is showing.
        let key = key_from(event.logical_key, self.mods);
        // The menu bar's drop-down takes the keyboard **first**, for the reason
        // the context menu's does: a key the panel does not own must not reach the
        // shell or the window's bindings, or a chord printed beside a row could do
        // something else while the panel was showing.
        if self.menu_bar_key(key) {
            self.request_redraw();
            return crate::windows::RoutedOutcome::Stay;
        }
        if self.menu_key(key) {
            self.request_redraw();
            return crate::windows::RoutedOutcome::Stay;
        }
        // The frame the press needs is asked for **here**, by
        // [`TerminalApp::window_press`], and not by `press` itself: the
        // key path is the window's bookkeeping, and a test drives the
        // same function a `KeyboardInput` event does.
        //
        // Without it a character typed into a **field** — quick connect, a
        // panel's input — never appeared until something else damaged the
        // window (the status clock's second, a program's output): the field
        // changes the window's own state and not the terminal's grid, so
        // the damage gate that stopped drawing every tick had nothing to
        // see. The terminal kept working, which is why the freeze looked
        // like a field bug.
        if let Some(action) = self.window_press(key) {
            // The **quit** is the router's business: the window says what
            // the action did, and the router ends the program — or closes
            // this window only.
            let quit = matches!(&action, Action::Quit);
            if self.act(action) {
                return if quit {
                    crate::windows::RoutedOutcome::Quit
                } else {
                    crate::windows::RoutedOutcome::Close
                };
            }
        }
        crate::windows::RoutedOutcome::Stay
    }

    /// The window's own answer to the event.
    fn on_ime_commit(&mut self, text: String) -> crate::windows::RoutedOutcome {
        // IME composition commits text as a separate winit event;
        // there is no key chord to encode for it. Route the committed
        // UTF-8 bytes through the same write boundary as ordinary text
        // so macro recording sees exactly what the PTY receives.
        if self.focus == Focus::Terminal && !text.is_empty() {
            self.apply(Action::Write(text.into_bytes()));
            self.request_redraw();
        }
        crate::windows::RoutedOutcome::Stay
    }

    /// The window's own answer to the event.
    fn on_cursor_moved(
        &mut self,
        position: winit::dpi::PhysicalPosition<f64>,
    ) -> crate::windows::RoutedOutcome {
        // The pointer's position is remembered **and** its target resolved.
        // Only a change in the target asks for a frame: winit reports a
        // `CursorMoved` per motion, and redrawing on each of them would
        // mean a window that never idles.
        let moved = self.on_pointer_moved(position.x as f32, position.y as f32);
        // A **drag** over the window: the preview follows the pointer,
        // because the same drag means different things in different places.
        if !self.drag_files.hovered().is_empty() && self.refresh_drop_preview() {
            self.request_redraw();
        }
        // The shape over the splitter is `ColResize`. **Before** the redraw
        // question, and separately from it, because a drag step can move the
        // edge without changing what the pointer is over — and a cursor that
        // lags a frame behind the edge looks as though the edge has slipped.
        self.sync_pointer_shape();
        if moved {
            self.request_redraw();
        }
        crate::windows::RoutedOutcome::Stay
    }

    /// The window's own answer to the event.
    fn on_cursor_left(&mut self) -> crate::windows::RoutedOutcome {
        // `MouseInput` carries no position, so the last in-window cursor point
        // must not stand in for a release that happened after the pointer left.
        // In particular, a middle press begun on the terminal grid is no longer
        // eligible to paste from outside the window.
        self.cursor = None;
        self.middle_press_on_terminal = false;
        if self.hovered.take().is_some() {
            self.request_redraw();
        }
        crate::windows::RoutedOutcome::Stay
    }

    /// The window's own answer to the event.
    fn on_mouse_input(
        &mut self,
        state: winit::event::ElementState,
        button: winit::event::MouseButton,
    ) -> crate::windows::RoutedOutcome {
        // **Only the press**, like the keyboard: acting on both edges of a
        // click would open a session twice.
        //
        // The **release** is the one exception: the **drag** of a row
        // between the Files page's panes ends there, and a release that
        // ends no drag is nothing at all.
        if state == winit::event::ElementState::Released
            && button == winit::event::MouseButton::Left
        {
            // The **left** button and not any of them: the drag
            // starts on the left press, and a release of another
            // button would end a drag the person never made.
            if self.files_drag_release() {
                // The gesture is over for the rest of the window too: the
                // pressed look, the selection drag and the hand all end.
                self.on_button_released();
                self.sync_pointer_shape();
                self.request_redraw();
                return crate::windows::RoutedOutcome::Stay;
            }
        }
        if state == winit::event::ElementState::Pressed {
            // A click anywhere goes to the **open context menu first**. A menu that
            // lets the click fall through to the window underneath is a menu that
            // stays open while a session connects, and the next click hits something
            // the person did not mean.
            if self.menu_click(self.cursor.unwrap_or((0.0, 0.0))) {
                self.request_redraw();
                return crate::windows::RoutedOutcome::Stay;
            }

            // The **fourth** button goes **up** in the SFTP pane.
            if button == winit::event::MouseButton::Other(4)
                && state == winit::event::ElementState::Pressed
                && self.side_tab == chrome::SideTab::Sftp
                && self.sftp.is_some()
            {
                self.sftp_go_up();
                self.request_redraw();
                return crate::windows::RoutedOutcome::Stay;
            }
            let button = match button {
                winit::event::MouseButton::Left => Some(crate::mouse::Button::Left),
                winit::event::MouseButton::Right => Some(crate::mouse::Button::Right),
                winit::event::MouseButton::Middle => Some(crate::mouse::Button::Middle),
                _ => None,
            };
            if let Some(button) = button {
                // A program that asked for the mouse gets the press, and the
                // window's own handling does **not** run — except when the
                // bypass modifier is held, which is what keeps the selection
                // and the context menu reachable while `vim` has the mouse.
                let handled = self.on_pointer_press(button, self.cursor.unwrap_or((0.0, 0.0)));
                // The close question's *Close*, answered with the **mouse** —
                // the same answer the keyboard gives.
                if let Some(outcome) = self.take_close_answer() {
                    return outcome;
                }
                if handled {
                    return crate::windows::RoutedOutcome::Stay;
                }
                if button != crate::mouse::Button::Left {
                    self.perf.mark_input(std::time::Instant::now());
                    if self.on_button(button, self.cursor.unwrap_or((0.0, 0.0))) {
                        self.request_redraw();
                        return crate::windows::RoutedOutcome::Stay;
                    }
                }
            }
        } else {
            // The release a program is waiting for. It is reported
            // **once**, even when the pointer left the window before the
            // button came up — a program that counts presses and releases
            // would wait for ever otherwise.
            let released = match button {
                winit::event::MouseButton::Left => Some(crate::mouse::Button::Left),
                winit::event::MouseButton::Right => Some(crate::mouse::Button::Right),
                winit::event::MouseButton::Middle => Some(crate::mouse::Button::Middle),
                _ => None,
            };
            if let Some(button) = released {
                self.on_pointer_release(button);
            }
            // The **panel's** drag ends with the button. It is asked here,
            // beside the program's release, because a drag that outlived the
            // button would follow the pointer across the window with nothing
            // held.
            if button == winit::event::MouseButton::Left {
                self.end_modal_drag();
            }
            // The release. It carries no position in winit 0.30, so the only
            // thing that can be done is to clear the pressed look — and doing
            // it **here**, before the next press, is what stops a button from
            // staying lit because the release happened while the pointer was
            // outside the window.
            if button == winit::event::MouseButton::Left {
                // This is where a splitter drag **ends** and where the width is
                // written. Doing it in the same call as the redraw question keeps
                // "the edge moved" and "the file has the width" one gesture rather
                // than two places that can be reached separately.
                self.on_button_released();
                // The drag is over, so the shape is the pointer's position again.
                self.sync_pointer_shape();
                self.request_redraw();
            }
            // A middle-button release over a tab closes it.
            if button == winit::event::MouseButton::Middle && self.on_middle_released() {
                self.perf.mark_input(std::time::Instant::now());
                // Same as a cross click: the last tab leaves the window with
                // nothing to show, and `on_middle_released` has set the flag.
                if std::mem::take(&mut self.closing_requested) {
                    self.close_window();
                    self.panes.clear();
                    self.tabs.clear();
                    return crate::windows::RoutedOutcome::Close;
                }
                self.request_redraw();
            }
        }
        if state == winit::event::ElementState::Pressed && button == winit::event::MouseButton::Left
        {
            self.perf.mark_input(std::time::Instant::now());
            // The position **at the press**. `MouseInput` carries no
            // position in winit 0.30, so the last `CursorMoved` is the only
            // source — and a window that has never seen one must not answer
            // for `(0, 0)`, which is the top-left corner of the menu bar.
            if let Some((x, y)) = self.cursor {
                // The window's own answer to the press. It is **exactly**
                // the path the press took before the mouse reporting
                // existed, and the bypass modifier is what routes a press
                // here while a program has the mouse.
                //
                // `window_click` and not `press_in_terminal`: the click
                // asks for the frame its result needs in the same
                // function, for the reason [`TerminalApp::window_press`]
                // does (a click that focuses a field damages nothing
                // else).
                let _ = self.window_click((x, y));
                // The close question's *Close*, clicked on the panel's own
                // button: the click is handled **here**, by `window_click`,
                // and not by the press above — so the answer has to be read
                // after it as well.
                if let Some(outcome) = self.take_close_answer() {
                    return outcome;
                }
                // Closing the last tab leaves nothing to show, so the window
                // goes with it. `click_at` cannot exit the loop itself — it
                // has no loop — so it sets the flag and this is where the flag
                // is read.
                if std::mem::take(&mut self.closing_requested) {
                    self.close_window();
                    self.panes.clear();
                    self.tabs.clear();
                    return crate::windows::RoutedOutcome::Close;
                }
            }
        }
        crate::windows::RoutedOutcome::Stay
    }

    /// The window's own answer to the event.
    fn on_mouse_wheel(
        &mut self,
        delta: winit::event::MouseScrollDelta,
    ) -> crate::windows::RoutedOutcome {
        //
        // `phase` is a [`winit::event::TouchPhase`] in 0.30, which says
        // nothing about **which kind** of device sent the event, so the two
        // cannot be told apart from it — checked in the winit source rather
        // than guessed. The delta's *variant* is the signal instead, and this
        // is the honest version of that rule rather than a claim to more:
        //
        // * `LineDelta` is a real wheel, in lines. Used as it is.
        // * `PixelDelta` is a touchpad on X11 and can be a wheel on Windows,
        //   so it is converted by the row height — which is wrong for a
        //   Windows wheel that sends one large pixel notch, and that case is
        //   bounded by the clamp rather than by being detected.
        //
        // A hard-coded 40 px would be worse: it is wrong on every display that
        // is not 96 dpi, and the row height is already known.
        //
        // The **translation** into [`crate::mouse::WheelDelta`] is the only place
        // winit's types are named, and the **sign** is settled once, in
        // [`crate::mouse::wheel_lines`]. This arm used to open-code the conversion
        // **twice** and negate the pixel variant both times, so a touchpad — and
        // every wheel under Wayland, where winit reports pixels for a real wheel —
        // scrolled backwards.
        let from_platform = match delta {
            // `LineDelta` already carries `f32` in winit 0.30 — a cast here was
            // flagged by clippy and, before that, would have been wrong on a
            // version where it does not.
            winit::event::MouseScrollDelta::LineDelta(_, y) => crate::mouse::WheelDelta::Lines(y),
            winit::event::MouseScrollDelta::PixelDelta(d) => {
                crate::mouse::WheelDelta::Pixels(d.y as f32)
            }
        };
        // Found by `ci/mouse-demo.sh`, which sends each gesture on its own and reads
        // the window's own count: the right button gave 3 samples, the middle button 1,
        // and **the wheel gave 0** — because nothing marked it, so nothing measured
        // it. The wheel was scrolling and the instrument did not know.
        //
        // Only for a **non-zero** delta: a touchpad reports 0.0 all the time, and
        // marking those would fill the 256-entry ring with no-op samples and make a
        // p95 of it meaningless.
        if !from_platform.is_zero() {
            self.perf.mark_input(std::time::Instant::now());
        }
        if self.on_wheel_delta(from_platform) {
            self.request_redraw();
        }
        crate::windows::RoutedOutcome::Stay
    }

    /// Whether a `--*-verify` proof is counting frames down right now.
    ///
    /// Every proof in this file counts its frames **in `about_to_wait`** and then
    /// reads the surface back from `Window::prove_drawn`, which renders what it
    /// reads. A proof whose frames were skipped would be a readback of a screen
    /// nobody drew, so a proof in flight keeps the old "one frame per tick"
    /// behaviour — and that is the only case in which an idle window still draws.
    ///
    /// It is written **before** `about_to_wait` on purpose: `tests/instrumentation.rs`
    /// takes that function's body as "everything after `fn about_to_wait(` up to the
    /// closing brace of the `impl`", so the last method of the `impl` is the one whose
    /// tail that test can pin.
    pub(super) fn proof_wants_frames(&self) -> bool {
        self.verify_frames.is_some()
            || self.shot.is_some()
            // The **presented-capture handshake** asks for frames too: its answer is
            // a *drawn* frame, and an idle window that draws nothing would leave the
            // driver's request unanswered until the caret blinked or output arrived.
            || self.readback_capture.is_some()
            || self.zoom_proof_frames.is_some()
            || self.zoom_readback_frames.is_some()
            || self.zoom_settle.is_some()
            || self.selection_proof_frames.is_some()
            || self.panel_proof_frames.is_some()
            || self.menu_proof_frames.is_some()
            || self.menu_bar_proof_frames.is_some()
            || self.scroll_proof.is_some()
    }

    /// The window's tick — and the **deadline** the loop should sleep until.
    ///
    /// The deadline is the window's own answer and not the loop's: with several
    /// windows the router takes the **earliest** of them, because a window that
    /// blinks its caret must not wait for another window's frame cap.
    ///
    /// The name is the winit one and the **body** is the old one: the tick ends
    /// by asking for a frame **only when something has to be drawn**, and never
    /// draws the frame itself (`tests/instrumentation.rs` holds that down over this
    /// very source).
    ///
    /// ## The redraw is damage-gated, and the wake-up is not
    ///
    /// The two are different questions and this function answers both. The loop still
    /// wakes at `terminal.max_fps` because the sessions are **polled** — `tick()` is
    /// what reads their ptys, and there is no wake-up from a pty fd — so the frame
    /// cap is the poll's clock. But a tick whose answer is "nothing new" asks for
    /// **no frame**: every tick ended with an unconditional `request_redraw`, so an
    /// idle window redrew its whole surface sixty times a second. On the software
    /// rasteriser that cost **306 % of one core** for twenty idle panes
    /// (`gui_idle_cpu_20_sessions`); with nothing to draw, the same window now spends
    /// its time in the pipe reads alone.
    pub fn about_to_wait(&mut self) -> Option<std::time::Instant> {
        // The **wake-up count**: one tick is one wake-up, and the count is what
        // says whether an idle window wakes often or rarely.
        self.ticks = self.ticks.saturating_add(1);
        // The **registry**: the other windows of the process see this one by
        // its first tab's title, and the title changes when the tab does. It
        // is written here because the tick is the one place that runs when
        // the window is showing something new.
        self.publish_registry_title();
        self.expire_chord(std::time::Instant::now());
        // A window that has **never** drawn has to draw: the surface holds nothing
        // until it does, and the first-frame marker and every proof ask
        // `frames_drawn() > 0`. Read **before** `tick()` and not as a
        // short-circuit, because the tick has work to do either way.
        //
        // And a window that does **not exist** has nothing to draw: there is no
        // surface to draw on, so asking for the frame would be asking for
        // nothing. That is the case a headless test is in, and it is the case
        // that lets the test below say "an idle window asked for no frame".
        let first_frame = self.frames_drawn() == 0 && self.window.is_some();
        let mut needs_frame = self.tick();
        // The **tick's** answer is a loud one: the window's own state changed
        // (a program printed, a worker answered, a notice expired), so the
        // frame that follows is not the caret's alone.
        let tick_asked = needs_frame;
        needs_frame |= first_frame;
        // Whether the frame this tick asks for is the **caret's alone**. Every
        // other reason for a frame clears it.
        let mut caret_only = false;
        // The observer sees the state **after** the tick, so what it is told is
        // what the frame is about to draw.
        self.observe();
        // Paced, not spun: `WaitUntil` is the frame cap and the reason this
        // machine's display server is not starved into a broken pipe
        // (`close_leak.rs`). The cap comes from the settings, not from a literal.
        let fps = self.max_fps.clamp(1, 240);
        let period = std::time::Duration::from_secs_f64(1.0 / f64::from(fps));
        // The **poll clock** — and this is the whole of the idle question.
        //
        // The frame cap is the clock the **sessions** are polled on: a pty fd
        // cannot wake the loop, so a session that is being read needs the loop
        // to come back. The same is true of the **workers** — the answers that
        // arrive on a thread of its own are read on the tick, and those threads
        // do not wake the window.
        //
        // A window with **neither** has nothing to poll: it wakes for the clock
        // in its status strip and for the deadlines it owes, and for nothing
        // else.
        let mut deadline = if self.needs_the_frame_cap() {
            Some(std::time::Instant::now() + period)
        } else {
            self.quiet_deadline(period)
        };

        // The caret blinks, and this is the only reason an idle window asks for a
        // frame at all.
        //
        // ## The two halves, and why both are here
        //
        // `cursor_blink_due` is the **request**: one frame per blink edge, and
        // nothing in between. `cursor_blink_edge_away` is the **deadline**: without
        // it the loop would sleep a whole frame period and the caret would change
        // up to a frame late — visible as a caret that jumps rather than blinks,
        // because the edge and the wakeup would not be the same instant.
        //
        // And a window with **no pane** has no caret to blink: the blink is a
        // timer that never stops, and a window that has nothing to show must
        // not keep a timer running for a caret it does not draw.
        if self.active_pane_index().is_some() && self.cursor_blink_due() {
            needs_frame = true;
            // The blink is the one reason a frame may be asked for **alone**:
            // the caret's cell is the whole of what changed.
            caret_only = true;
            if let Some(edge) = self.cursor_blink_edge_away() {
                deadline = earlier(deadline, std::time::Instant::now() + edge);
            }
        }

        // The window's **own clock**: the frame it asks for, and when it has
        // to be back.
        let clock = self.frame_clock(needs_frame, caret_only, deadline);
        needs_frame = clock.needs_frame;
        caret_only = clock.caret_only;
        deadline = clock.deadline;

        // A **proof** in flight keeps drawing: every `--*-verify` counts its own
        // frames down in this function and then reads the surface back, and the
        // readback is only meaningful when the frames before it were drawn. Outside
        // a proof this is `false` and an idle window draws nothing.
        needs_frame |= self.proof_wants_frames();
        if self.proof_wants_frames() {
            caret_only = false;
        }

        // The **loud** asks: a key, a click, a resize — anything that changed
        // the window's own state since the last frame. They are counted, and
        // the count is what says whether the frame is the caret's alone.
        //
        // The count is read **before** this tick's own quiet asks, and the
        // quiet asks do not count: the blink does not ask for a redraw, it
        // sets the flag on the frame that is asked for.
        self.caret_only_frame = caret_only
            && !tick_asked
            && !first_frame
            && self.redraw_requests == self.last_drawn_redraws;
        // The **deadline** is the window's answer, and the router's business:
        // the loop is told to sleep until the earliest deadline of all the
        // windows, and this window's own is returned below.

        // **No `self.draw()` here.** The redraw request at the end of this function is the
        // draw: `RedrawRequested` arrives as an event and `window_event` calls `draw()` for
        // it — **when there is one**, because the request is gated on `needs_frame`. Calling
        // `draw()` here as well meant **every tick drew the frame twice** — once here and
        // once for the request below.
        //
        // Twice.
        //
        // A direct draw as well as the redraw request, so that a frame happens even when
        // the request is coalesced, would be
        // and an event that carries one is not something to work around by drawing twice.

        // The **proofs** in flight, and the frames they count down.
        self.step_proofs(&mut needs_frame);

        if let Some(left) = self.verify_frames.as_mut() {
            *left = left.saturating_sub(1);
            if *left == 0 {
                self.verify_frames = None;
                // How many frames the run was asked to draw, read **before** the
                // counter is cleared. It is not the same number as `FrameProof::
                // frames`, which is hard-coded to 1 because it counts the two renders
                // the readback itself performs. Printing that one after a 240-frame
                // run said "after 1 frame(s)", which is a **false** sentence in the
                // one message whose whole job is not to be false.
                let asked = self.verify_frames_was;
                // The grid is taken out **before** the window is borrowed mutably:
                // `prove_drawn` needs `&mut Window`, and holding a borrow of a pane
                // across that is a borrow the compiler is right to refuse. The grid
                // reference is short-lived enough for the readback that follows.
                let grid = match self.active_pane_index() {
                    Some(p) => self.panes[p].session.terminal().grid(),
                    None => return deadline,
                };
                let proof = self.window.as_mut().and_then(|w| w.prove_drawn(grid));
                // The exit code carries the verdict, so a CI job does not have to
                // parse the sentence: **a readback that failed is a failure**, not
                // a run that reported nothing and looked green.
                let drawn = match &proof {
                    Some(proof) => {
                        println!(
                            "drawn on the real surface: {} non-background pixels of {} \
                             total, read back after {} drawn frame(s) ({} the readback \
                             itself rendered)",
                            proof.non_background_pixels, proof.total_pixels, asked, proof.frames
                        );
                        proof.non_background_pixels > 0
                    }
                    None => {
                        println!("the surface could not be read back, so nothing is proven");
                        false
                    }
                };
                // **Before** the exit, because `std::process::exit` runs no `Drop` and the
                // report is written, not unwound. It also runs no destructor of `PtyPair`'s
                // — which is safe here for a separate reason: closing the pty master sends
                // the child its SIGHUP, so the shell does not survive. Measured: 17 `sh`
                // processes before a `--verify` run and 17 after.
                self.write_metrics_report();
                // The **text** the window holds, for the person who has the picture.
                // Printed after the proof and before the exit, so the two are in the
                // same log and in that order: the verdict first, then the words.
                if self.dump_grid {
                    self.print_grid();
                }
                // Leave: a verify run that kept the window open would hang a CI job.
                std::process::exit(if drawn { 0 } else { 1 });
            }
        }

        // The **device maintenance poll**, and this is the tick it was asked for: the
        // once-a-second clock the quiet window already wakes on, and the first tick
        // that asks for no frame — the end of a burst.
        //
        // ## Why here and not in the draw
        //
        // Because a poll inside the frame is a poll **every** frame, and that
        // measured +7.3 % of a core. The window counts its submitted frames at
        // its own present door and nothing more; the decision and the wgpu call
        // live on this side of it, where the cadence can say "not yet" and pay a
        // compare. `!needs_frame` is the burst's last frame having gone by: the
        // frames after the last poll are otherwise held until the next second.
        //
        // ## Why it costs an idle window nothing
        //
        // A window with nothing outstanding is not polled at all (see
        // [`crate::window::Window::poll_device`]), so this line does not put a
        // wake-up into the loop and does not put work into `gui_idle_cpu_0_sessions`.
        //
        // Above the redraw request and not after it: the request is the last
        // thing the tick does, and `tests/instrumentation.rs` holds that down.
        if let Some(w) = self.window.as_mut() {
            w.poll_device(!needs_frame);
        }
        // The one place a frame is asked for. `needs_frame` is the tick's answer,
        // the due checks' answer and the proofs' answer — and **nothing else
        // requests a frame from here**, so a tick with no damage is a tick with no
        // draw. The loop still wakes: the deadline below is the pty poll's clock.
        if needs_frame {
            // The **count** of the frames the window asked for, in the same
            // block and **before** the request: the request is still the last
            // thing the tick does.
            self.frames_asked = self.frames_asked.saturating_add(1);
            if let Some(w) = self.window.as_ref() {
                w.request_redraw();
            }
        }
        deadline
    }
}

/// The earlier of two deadlines — and **no deadline** is later than any.
///
/// The window's deadlines are an `Option`: `None` means "this window needs no
/// wake-up", which is what the router turns into `ControlFlow::Wait`. So the
/// earlier of "no deadline" and a moment is that moment, and the earlier of two
/// moments is the first of them.
fn earlier(
    deadline: Option<std::time::Instant>,
    at: std::time::Instant,
) -> Option<std::time::Instant> {
    Some(match deadline {
        Some(d) if d < at => d,
        _ => at,
    })
}

impl TerminalApp {
    /// Whether the window must wake at the **frame cap**.
    ///
    /// The frame cap is the clock of the things the window **polls**, and it is
    /// the only clock they have:
    ///
    /// * a **session** is read on the tick, and a pty fd cannot wake the loop,
    ///   so a live session needs the loop to come back on its own;
    /// * a **worker** — the AI's answer, the tunnel's report, the updater's
    ///   check — arrives on a thread of its own and is read on the tick, and
    ///   those threads do not wake the window either.
    pub fn needs_the_frame_cap(&self) -> bool {
        // A session that is still open. A pane whose session has ended has
        // nothing to read, and a pane that is not there at all cannot be read.
        if self.panes.iter().any(|pane| !pane.session.is_eof()) {
            return true;
        }
        self.has_pending_work()
    }

    /// Whether a worker of the window's own is running.
    ///
    /// ## What is in the list, and what is not
    ///
    /// The list is the **work in flight**: the things that are *waiting* for
    /// an answer. The window has to wake at the frame cap for them, because
    /// their answer arrives on a thread of its own and the thread does not
    /// wake the window.
    ///
    /// The **models** of the window's panels are **not** in the list: the
    /// tunnel runtime, the transfer queue, the file manager, the vault, the
    /// rotation — each of them keeps its handle for as long as its panel is
    /// open, and the tunnel runtime keeps it for the **whole life of the
    /// window**. A list that counted those would pin the frame cap on for
    /// ever after the first use of a panel, which is the idle overshoot this
    /// method exists to remove.
    ///
    /// ## What the ones that are not in the list cost
    ///
    /// Their answer is read on the next wake-up, and the next wake-up of a
    /// quiet window is **at most a second away** (the clock in the status
    /// strip). A progress list that updates once a second is a progress list
    /// a person can read; a session's output is not in this list at all — a
    /// live session keeps the frame cap on its own.
    fn has_pending_work(&self) -> bool {
        // A **connection** that is on its way: the connect thread's answer
        // comes back on a channel, and the channel is the window's own
        // plumbing — it is always there, so the count is what says whether a
        // connection is in flight.
        self.connecting > 0
            // A **tree row being carried** needs the tick: the folder it rests on
            // opens, and the tree scrolls, while the pointer is still.
            || self.tree_drag_active()
            // The **prompt** the window asked and nobody answered yet.
            || self.prompt_open.is_some()
            // The **AI's** answer, on a thread of its own. The channel is
            // dropped when the answer is read.
            || self.ai_answer.is_some()
            // The browser's **sudo** open, on a thread of its own.
            || self.sudo_opening.is_some()
            // The **updater's** check, on a thread of its own.
            || self
                .update
                .as_ref()
                .is_some_and(|state| state.checking.is_some())
            // The **scheduled** updater's check, on a thread of its own: the same
            // reason, the same shape.
            || self
                .update_schedule
                .as_ref()
                .is_some_and(crate::update_schedule::Scheduler::is_running)
            // A **search** that is still reading the scrollback: one block per
            // frame, and a frame is what it asks for.
            || self.searcher.is_some()
            // The **macros**: a playback and a startup macro both wait for text
            // that has not been printed yet.
            || self.macro_playback.is_some()
            || self.startup_macro.is_some()
            // The **overlay** (F12) counts its own numbers per frame.
            || self.overlay
    }

    /// The next moment a quiet window has something to do.
    ///
    /// ## The clock is the floor
    ///
    /// The status strip shows the time, and the time changes every second: a
    /// window that sleeps for longer than that shows a clock that is behind.
    /// So the quiet window's next deadline is the **next second** — one wake-up
    /// a second, and not one more.
    ///
    /// ## The deadlines it owes
    ///
    /// A note that goes away by itself, a key chord whose prefix is dropped: both
    /// are the window's own deadlines, and both are earlier than the next
    /// second often enough to be worth the two lines.
    ///
    /// ## What it does **not** promise
    ///
    /// Work that arrives on a thread of its own is not in this list — that is
    /// [`Self::has_pending_work`]'s job, and a window with work in flight is not
    /// quiet. A deadline that is missed here is picked up by the next wake-up,
    /// which is the next second at the latest.
    fn quiet_deadline(&self, period: std::time::Duration) -> Option<std::time::Instant> {
        let now = std::time::Instant::now();
        // A window that has **never** drawn has to draw: the surface holds
        // nothing until it does, and the first-frame marker and every proof
        // ask `frames_drawn() > 0`. The frame cap is the clock until the first
        // frame is there — not a millisecond, because a frame that could not
        // be drawn would then be asked for a thousand times a second.
        if self.window.is_some() && self.frames_drawn() == 0 {
            return Some(now + period);
        }
        // The **clock**: the next second, and not the next whole second after
        // this one. The part of the second that has passed is the **wall
        // clock's** — the monotonic clock has no wall-clock second of its own,
        // and the two drift by milliseconds over a day, which is nothing next
        // to the second the deadline is about.
        let sub = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|since| since.subsec_millis() as u64)
            .unwrap_or(0);
        let mut deadline = now + std::time::Duration::from_millis(1000u64.saturating_sub(sub));
        // The **note** on the strip, which goes away by itself. Only while it
        // is still to come: a deadline in the past is not a deadline.
        if let Some(at) = self.note_deadline().filter(|at| *at > now) {
            deadline = deadline.min(at);
        }
        // The **chord** whose first step nobody completed.
        if let Some((_, at)) = self.chord_pending.filter(|(_, at)| *at > now) {
            deadline = deadline.min(at);
        }
        // And the last word: a deadline in the past would wake the loop at once
        // and spin it, which is a worse fault than a wake-up a millisecond
        // late. One millisecond is the floor.
        Some(deadline.max(now + std::time::Duration::from_millis(1)))
    }

    /// How many **frames the window asked for** since it was made.
    ///
    /// The counter is the answer to "does an idle window draw?" — the number of
    /// times the tick reached the redraw request. It is the window's own count,
    /// and the report carries it so that a reader can see the wake-ups and the
    /// frames side by side.
    pub fn frames_asked_for(&self) -> u64 {
        self.frames_asked
    }

    /// How many times the window's loop has asked the window to wake up.
    pub fn ticks(&self) -> u64 {
        self.ticks
    }
}
