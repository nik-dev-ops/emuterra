use super::*;

impl TerminalApp {
    /// Bring the session to the window's current size.
    ///
    /// The comparison against `applied` is what keeps a drag from sending a
    /// `SIGWINCH` per pixel: the child's `stty` and every full-screen program
    /// redraw on that signal, so a resize that has not changed the cell count
    /// must not raise it.
    pub(super) fn sync_size(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let size = window.window().inner_size();
        self.apply_size((size.width, size.height));
    }
}
impl TerminalApp {
    /// How long a settle wait is given before the run gives up on it.
    ///
    /// **Twice [`Self::settle_ms`]**, because the wait has to cover the settle *and* whatever
    /// changes after it: a shell repainting at a new cell size takes more than one settle window,
    /// and a run that gives up early measures a transition. Generous rather than tight is the
    /// right side to err on — the defect this whole rule exists for is a readback taken early.
    ///
    /// A **deadline** and not a frame count, for the reason [`PROOF_SETTLE_MS`] gives: this loop
    /// turns once per event, so a budget in frames is a budget that can be spent in a millisecond.
    pub(super) fn zoom_readback_deadline(&self) -> std::time::Instant {
        std::time::Instant::now()
            + std::time::Duration::from_millis(self.settle_ms.saturating_mul(2))
    }
}
impl TerminalApp {
    /// Applies the font size a zoom asked for, if there is one. Whether it happened.
    ///
    /// ## Why this is deferred to `tick` and not done in the handler that asked
    ///
    /// Because it is three things, and doing two of them where the request arrives is how a
    /// zoom ends up **half** applied: the atlas is re-rasterised, the renderer's cell size
    /// changes, and the grid is resized (every pane, including the background ones whose
    /// `stty` is now wrong). And `tick` is the one place that runs after every input and
    /// before the next frame.
    ///
    /// ## Why the face is not handed to the zoom
    ///
    /// The cell width is the face's **advance**, and `with_font_pt` keeps the ratio the
    /// advance was measured at rather than asking for the face again. That is exact, not an
    /// approximation: `fontdue` scales an advance by `px / units_per_em` without rounding,
    /// so the advance at 26 pt is the advance at 13 pt times two, to the last bit. A zoom
    /// that re-measured would get the same answer — and a zoom that recomputed the width
    /// from `font_pt × cell_aspect` would get a **different** one, which is the defect this
    /// shape removes. `a_zoom_back_to_the_same_size_changes_nothing` in `metrics.rs` is the
    /// assertion.
    ///
    /// ## What is **not** here: the chrome's size
    ///
    /// It used to be, on the way past: `self.chrome.font_px = font_px;` and a note that said
    /// so. The **font** zoom moves `terminal.font_size` and nothing else: the chrome's text
    /// size is `ui.chrome_font_pt` scaled by `ui.ui_scale`, and a font zoom that resized the
    /// menus would take the one set of controls a person can reach when they cannot read the
    /// rest away.
    ///
    /// The interface has a zoom of its own (`TerminalApp::zoom_ui_by`), driven by the same
    /// three chords and the same wheel when the part of the window **clicked last** is not
    /// the terminal. It moves `ui.ui_scale × self.chrome_zoom` and rebuilds the chrome,
    /// whose layout scales with it; it does **not** touch this function's metrics, so the
    /// terminal keeps its font size. The two numbers are separate by decision and a click
    /// picks one of them — `TerminalApp::note_click_target` and `mouse::zoom_target`.
    ///
    /// Returns whether the size changed, so a caller can skip a frame.
    pub fn apply_pending_zoom(&mut self) -> bool {
        let Some(pt) = self.zoom_pending.take() else {
            return false;
        };
        if pt <= 0.0 || !pt.is_finite() {
            // Not clamped silently: the schema already bounds `terminal.font_size` and the
            // zoom clamps to `min_font_size`..=`max_font_size`, so a value that is not a
            // positive finite number did not come from either and is a bug worth saying so
            // about.
            self.note = tr!("status.bad-font-size", "pt" => &pt.to_string());
            return false;
        }
        let metrics = self.metrics.with_font_pt(pt);
        let Some(window) = self.window.as_mut() else {
            // No window yet: the request is **kept**, because a person who zooms before the
            // window maps has asked for a size and dropping it would make the first notch
            // work and every notch after it not.
            self.zoom_pending = Some(pt);
            return false;
        };
        if !window.set_font_size(metrics) {
            return false;
        }
        self.zoomed_state(pt)
    }
}
impl TerminalApp {
    /// Asks for a zoom in some direction, from **any** route.
    ///
    /// `Ctrl+wheel`, `Ctrl+plus`, `Ctrl+minus` and `Ctrl+0` all come through here, so the
    /// four gestures cannot disagree about what a step is, what the limits are, or what the
    /// status strip says. It only **records** the size: applying it needs the atlas, and that
    /// happens in [`TerminalApp::apply_pending_zoom`] from `tick`.
    ///
    /// Returns whether the window should redraw — which is `true` even when the answer was
    /// "the font is already at its limit", because the refusal is said on the bar and the bar
    /// is the thing that changed.
    pub fn zoom_by(&mut self, zoom: crate::mouse::Zoom) -> bool {
        // The zoom works in **points**, because `terminal.font_size` and the schema's
        // `min_font_size` / `max_font_size` are in points and a clamp against px would be a
        // clamp against a different ruler.
        let current = self.metrics.font_pt;
        if !self.mouse.zoom_would_change(current, zoom) {
            let limit = match zoom {
                crate::mouse::Zoom::In => self.mouse.font_max,
                crate::mouse::Zoom::Out | crate::mouse::Zoom::Reset => self.mouse.font_min,
            };
            // Two different sentences, because two different facts: one is already at the
            // bound the zoom tried to leave, the other has nothing to undo.
            let text = if (current - limit).abs() < f32::EPSILON {
                let limit = format!("{limit}");
                tr!("status.font-at-limit", "limit" => &limit)
            } else {
                let current = format!("{current}");
                tr!("status.font-size-is", "current" => &current)
            };
            self.say_for(text);
            return true;
        }
        self.zoom_pending = Some(self.mouse.zoomed(current, zoom));
        true
    }

    /// The interface's **runtime zoom factor**: `1.0` is the person's own `ui.ui_scale`.
    ///
    /// Public because the factor is the number the zoom's bounds are expressed in, and a
    /// caller — a test, or a panel that shows the current scale — should ask the window
    /// rather than divide two pixel sizes back out of `ChromeConfig`.
    pub fn chrome_zoom(&self) -> f32 {
        self.chrome_zoom
    }

    /// Asks for an **interface** zoom: the chrome's scale, in the direction `zoom`.
    ///
    /// The number this moves is `ui.ui_scale ×` the runtime factor, so the setting stays
    /// the setting and the runtime factor is a view of it — the same shape the terminal's
    /// `terminal.font_size` and its runtime size have. The chrome is rebuilt here and not in
    /// `tick`: it needs no atlas (the chrome's labels are measured per frame from
    /// `ChromeConfig.font_px`) and no surface, so a frame after the gesture is already at the
    /// new scale.
    ///
    /// Returns whether the window should redraw — `true` even when the answer was "already
    /// at its limit", because the refusal is said on the bar and the bar changed.
    pub fn zoom_ui_by(&mut self, zoom: crate::mouse::Zoom) -> bool {
        let base = self.settings.num_or_default("ui.ui_scale");
        let step = self.mouse.zoom_step;
        if !chrome_zoom_would_change(self.chrome_zoom, zoom, step, base) {
            let (min, max) = ui_scale_range();
            let limit = match zoom {
                crate::mouse::Zoom::In => max,
                crate::mouse::Zoom::Out | crate::mouse::Zoom::Reset => min,
            };
            let reached = base * self.chrome_zoom;
            // The same two sentences the font path uses, about the interface's own number.
            let text = if (reached - limit).abs() < 0.005 {
                let limit = format!("{limit:.2}");
                tr!("status.interface-at-limit", "limit" => &limit)
            } else {
                let reached = format!("{reached:.2}");
                tr!("status.interface-is", "reached" => &reached)
            };
            self.say_for(text);
            return true;
        }
        self.chrome_zoom = chrome_zoomed(self.chrome_zoom, zoom, step, base);
        self.chrome = self.chrome_with_zoom(self.chrome_zoom);
        // The side-tab strip and the splitter are scaled, so the terminal band can move with
        // the interface: the grid is brought to the size the new layout gives it, and a pane
        // whose cell count changed is told once.
        self.sync_size();
        self.say_for(ui_zoom_note(
            base * self.chrome_zoom,
            &self.bindings.zoom_reset.spec(),
        ));
        true
    }
}
impl TerminalApp {
    /// Which number the zoom chords and `Ctrl`+wheel move — see [`Self::note_click_target`].
    pub fn zoom_focus(&self) -> crate::mouse::ZoomTarget {
        self.zoom_focus
    }

    /// A zoom from `Ctrl+plus` / `Ctrl+minus` / `Ctrl+0` or `Ctrl+wheel`, at the **focus**:
    /// the terminal's font when the terminal was clicked last, the interface's scale when
    /// anything else was.
    ///
    /// It reads the stored target and never the pointer: a pointer that moved after the
    /// click — over a menu on its way to the shell, off the window, back — changes nothing,
    /// because the chord follows the **focus** and so does the zoom.
    pub fn zoom_focused(&mut self, zoom: crate::mouse::Zoom) -> bool {
        match self.zoom_focus {
            crate::mouse::ZoomTarget::Terminal => self.zoom_by(zoom),
            crate::mouse::ZoomTarget::Chrome => self.zoom_ui_by(zoom),
        }
    }
}
