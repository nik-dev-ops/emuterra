use super::*;

impl TerminalApp {
    /// The focus change, sent to the program that asked for it.
    ///
    /// xterm's mode `1004`. The bytes go to the **active** pane, because the
    /// program that is drawing is the one with the keyboard.
    pub fn report_focus(&mut self, gained: bool) -> bool {
        let Some(pane) = self.active_pane_index() else {
            return false;
        };
        let modes = *self.panes[pane].session.terminal().grid().modes();
        let Some(bytes) = crate::mouse::focus_report_with(&self.mouse, &modes, gained) else {
            return false;
        };
        self.write_bytes_to_pane(pane, bytes)
    }
}
impl TerminalApp {
    /// The caret's settings, for a caller that has to name one.
    pub fn cursor_config(&self) -> crate::cursor::CursorConfig {
        self.caret
    }

    /// Whether the window currently has the keyboard.
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Record whether the window has the keyboard, and whether that is a **change**.
    ///
    /// The `bool` is the redraw request, and it is why this is a method rather
    /// than a field write in the `Focused` arm of `window_event`: a focus change
    /// swaps a filled caret for a hollow one, and every repeated `Focused(true)`
    /// winit sends afterwards must not redraw.
    ///
    /// The win side restarts the blink's clock, by the same argument every
    /// terminal uses: a caret that blinks in a window somebody is typing
    /// somewhere else is a distraction, and one that stays dark for a whole period
    /// after the keyboard comes back is worse.
    pub fn set_focused(&mut self, focused: bool) -> bool {
        if self.focused == focused {
            return false;
        }
        self.focused = focused;
        self.note_input_at(std::time::Instant::now());
        true
    }

    /// Records the held modifiers, and whether that is a **change**.
    ///
    /// ## Why this is a method and not a field write
    ///
    /// For the same reason [`TerminalApp::set_focused`] is one, and for the same
    /// measurement behind it: the modifier state decides what the wheel means, and "the
    /// window is being asked to page" is a question no test can ask while the only door
    /// is a `ModifiersChanged` event. It asks "would `Shift`+wheel bring the view home",
    /// and the answer is a line inside `window_event` — the shape of thing this file has
    /// been removing all along.
    ///
    /// The `bool` is "this changed"; the **event arm** is [`Self::mods_changed`], and
    /// that is what asks for a frame over it. The modifier decides what the chrome draws
    /// — the menu bar's mnemonic underline is the one that is visible with no other input
    /// — so a change cannot wait for "the gesture that follows", because with a steady
    /// caret and no output there is no next frame at all.
    pub fn set_mods(&mut self, mods: winit::keyboard::ModifiersState) -> bool {
        if self.mods == mods {
            return false;
        }
        self.mods = mods;
        true
    }

    /// The `ModifiersChanged` event: remember the state, and ask for a frame when
    /// it **changed**.
    ///
    /// ## Why the change asks, and the repetition does not
    ///
    /// [`ChromeState::alt_held`] is drawn from this state: the bar's mnemonic
    /// underlines appear while `Alt` is held and must go when it is released,
    /// including the release that follows opening a menu with it. With
    /// `terminal.cursor_blink = false` and an idle window there are **no frames at
    /// all**, so a painter that waited for the next unrelated damage would leave
    /// the underline either late or painted forever. winit sends `ModifiersChanged`
    /// again after things that did not change it, so a repeat must **not** ask: one
    /// frame per real change.
    pub fn mods_changed(&mut self, mods: winit::keyboard::ModifiersState) -> bool {
        let changed = self.set_mods(mods);
        if changed {
            self.request_redraw();
        }
        changed
    }

    /// Whether the held modifiers include the window's **`Alt`/meta** key.
    ///
    /// ## One predicate, two readers
    ///
    /// The painter's [`ChromeState::alt_held`] and the keyboard's [`Key::alt`]
    /// must be the same fact. They were two spellings — the painter read `ALT`
    /// alone, [`key_from`] read `ALT || SUPER` — so on a Unix session that
    /// delivers `Super` for the `Win` key, `Win+T` opened the Terminal menu with
    /// **no underline**. [`alt_held_by`] is the rule, `key_from` and this method
    /// both call it, and the painter reads this method through the state.
    pub fn alt_is_held(&self) -> bool {
        alt_held_by(self.mods)
    }

    /// The caret's rectangles for a cell of `cell` pixels, **right now**.
    ///
    /// `thickness` is the window's `terminal.decor_thickness_px`, which is why it
    /// is a parameter: a bar cursor is a rule standing on end and an underline
    /// cursor is a rule on its side, so the number that already governs underlines
    /// and strikeouts governs them.
    ///
    /// A getter rather than only a call inside [`TerminalApp::draw`] because this
    /// is the decision a person sees and a test has to be able to ask about: "does
    /// the window lose focus into a hollow caret" is otherwise answerable only
    /// with a display server and a pixel diff.
    pub fn cursor_rects_in(&self, cell: (f32, f32), thickness: f32) -> Vec<(f32, f32, f32, f32)> {
        crate::cursor::cursor_rects(
            self.caret.shape,
            self.focused,
            self.cursor_lit,
            cell,
            thickness,
        )
    }

    /// How long since the last keystroke, in milliseconds.
    pub fn cursor_elapsed_ms(&self) -> u64 {
        std::time::Instant::now()
            .saturating_duration_since(self.last_input)
            .as_millis() as u64
    }

    /// Whether the caret is lit this instant.
    pub(super) fn cursor_lit_now(&self) -> bool {
        crate::cursor::blink_on(
            self.cursor_elapsed_ms(),
            self.caret.blink_ms,
            self.caret.blink,
        )
    }
}
impl TerminalApp {
    /// Whether the caret has **blinked since the last frame**, and remembers the
    /// answer.
    pub fn cursor_blink_due(&mut self) -> bool {
        let lit = self.cursor_lit_now();
        if lit == self.cursor_lit {
            return false;
        }
        self.cursor_lit = lit;
        true
    }

    /// How long until the caret's lit state next changes, for the event loop's
    /// deadline. `None` when it never will, so there is nothing to shorten the
    /// wait to.
    pub fn cursor_blink_edge_away(&self) -> Option<std::time::Duration> {
        crate::cursor::next_blink_edge(
            self.cursor_elapsed_ms(),
            self.caret.blink_ms,
            self.caret.blink,
        )
    }

    /// Whether the terminal's scrollbar has **faded** since the last frame, and remembers
    /// the answer.
    ///
    /// The mirror of [`Self::cursor_blink_due`] and for the same reason: a state that
    /// changes on its own has to be able to ask for exactly one frame at the change. The
    /// remembered `visible` is what makes it *one* frame rather than a stream.
    pub fn scrollbar_fade_due(&mut self) -> bool {
        let now = self.scrollbar_visible_now();
        if now == self.scrollbar_shown {
            return false;
        }
        self.scrollbar_shown = now;
        true
    }

    /// How long until the terminal's scrollbar next changes visibility, for the event
    /// loop's deadline. `None` when it never will — `terminal.scrollbar = "always"`, a
    /// view that is scrolled back, or a terminal with no scrollback.
    pub fn scrollbar_fade_edge_away(&self) -> Option<std::time::Duration> {
        let fade = self.chrome.scrollbar_fade_ms;
        if self.viewport_top() > 0 || self.active_scrollback_len() == 0 {
            return None;
        }
        match self.chrome.scrollbar.as_str() {
            // No edge: it is either always drawn or never, and a clock has no say in it.
            "always" | "never" => None,
            _ => {
                let elapsed = self.scroll_elapsed_ms();
                (elapsed < fade).then(|| std::time::Duration::from_millis(fade - elapsed + 1))
            }
        }
    }

    /// Whether the bar would be drawn this instant, from the schema and the two clocks.
    pub(super) fn scrollbar_visible_now(&self) -> bool {
        chrome::scrollbar_visible(
            &self.chrome.scrollbar,
            self.viewport_top() > 0,
            self.scroll_elapsed_ms(),
            self.chrome.scrollbar_fade_ms,
        )
    }

    /// The application's bindings, for the callers that have to name one.
    ///
    /// A getter and not a public field for the same reason [`TerminalApp::note`] is one: the
    /// status strip has to be able to say *which* key does something (`14.3 pt (Ctrl+0
    /// resets)`), and a caller that could write the struct could also break the promise that
    /// every binding in it parses.
    pub fn bindings(&self) -> &Bindings {
        &self.bindings
    }

    /// Says something on the bottom bar **for a while**.
    ///
    /// The difference from writing [`Self::note`] is that this note goes away: a zoom's new
    /// size is worth reading once, and a bar still showing `14.3 pt` while somebody runs a
    /// command is a bar whose middle column is a lie about what is happening now.
    ///
    /// `ui.note_ms = 0` means "until the next message", which is why the lifetime is not
    /// compared against zero here — the reader is told a note has no deadline when it has
    /// none, which [`Self::note_deadline`] answers.
    pub fn say_for(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.note_expiry = if self.note_ms == 0 {
            None
        } else {
            Some((
                text.clone(),
                std::time::Instant::now() + std::time::Duration::from_millis(self.note_ms),
            ))
        };
        self.note = text;
    }
}
impl TerminalApp {
    pub(super) fn double_click_window(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.double_click_ms.unwrap_or_else(|| {
            emuterra_session::defaults::default_i64("ui.double_click_ms") as u64
        }))
    }

    /// Installs the handler every click goes through.
    ///
    /// `FnMut` rather than `Fn` so a handler can count clicks or remember the last
    /// one without interior mutability, and `Send` because the application may move
    /// the whole struct to another thread.
    pub fn on_click(
        mut self,
        handler: impl FnMut(chrome::Hit, Option<String>, Clicks) + Send + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}
