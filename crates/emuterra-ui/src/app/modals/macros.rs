use super::*;

/// A **startup macro** that is playing.
///
/// The playback of the **sealed** macro a bookmark carries, and the pane it
/// plays into.
///
/// ## Why the pane is named here
///
/// Because a macro that plays into a pane that is **closed** must stop
/// rather than type into another one: the pane's **identity** is the only
/// thing that says which session the macro was meant for, and a pane that
/// is gone is a session that is gone. An index would name whichever pane
/// shifted into it (CODE-A-3).
#[derive(Debug)]
pub struct StartupMacro {
    /// Which pane the macro plays into.
    pub(crate) pane: crate::pane_tree::PaneId,
    /// The playback itself: the macro engine.
    pub(crate) playback: crate::macro_playback::Playback,
    /// When the playback asks to be asked again, if it is waiting.
    ///
    /// A `sleep` and a `wait_for` are waits, and the engine never sleeps: it
    /// says *until this moment* and the window asks again then.
    pub(crate) until: Option<std::time::Instant>,
}

/// A **macro playback** that is running in the window.
///
/// The playback of a macro the person chose, and the pane it plays into.
///
/// ## Why the pane is named here
///
/// Because a macro that plays into a pane whose session **ended** must stop
/// with the reason, and not type into another one: the pane's **identity** is
/// the only thing that says which session the macro was meant for (CODE-A-3).
#[derive(Debug)]
pub struct MacroPlayback {
    /// Which pane the macro plays into.
    pub(crate) pane: crate::pane_tree::PaneId,
    /// The playback itself: the macro engine.
    pub(crate) playback: crate::macro_playback::Playback,
    /// When the playback asks to be asked again, if it is waiting.
    ///
    /// A `sleep` and a `wait_for` are waits, and the engine never sleeps: it
    /// says *until this moment* and the window asks again then.
    pub(crate) until: Option<std::time::Instant>,
}

pub(crate) const MACRO_NAME_KEY: &str = "macro-name";

/// The key of the **macro name panel**'s *Record* button.
pub(crate) const MACRO_RECORD_BUTTON: &str = "record";

/// The key of the **macro edit panel**'s *Save* button.
pub(crate) const MACRO_SAVE_BUTTON: &str = "save";

/// The key of the macro **export panel**'s file field.
pub(crate) const MACRO_EXPORT_KEY: &str = "macro-export-path";

/// The key of the macro **export panel**'s *Export* button.
pub(crate) const MACRO_EXPORT_BUTTON: &str = "export-macro";
impl TerminalApp {
    /// The **startup macro** that is playing, if one is.
    ///
    /// Public because "a startup macro is playing" is an **answer**, and a
    /// caller (a test, a caller that reports the state) has to be able to ask
    /// for it rather than infer it from silence.
    pub fn startup_macro(&self) -> Option<&crate::macro_playback::Playback> {
        self.startup_macro.as_ref().map(|state| &state.playback)
    }

    /// Drives the **startup macro**.
    ///
    /// The engine is a **pure state machine**: it answers what the window
    /// should do, and the window does it. The time is an argument, so the
    /// window's clock is the only clock there is.
    pub(crate) fn tick_startup_macro(&mut self, now: std::time::Instant) -> bool {
        let Some(mut state) = self.startup_macro.take() else {
            return false;
        };
        // The pane the macro plays into: a pane that is **gone** is a session
        // that is gone, and the macro stops rather than typing into another
        // one. The pane is checked **before** the wait, so closing it ends the
        // macro at once instead of keeping it alive until a sleep that no
        // longer has a target runs out. The pane is named by its identity, so
        // a pane that closed above it cannot hand the macro another terminal
        // (CODE-A-3).
        let Some(index) = self.pane_index_of(state.pane) else {
            self.note = tr!("status.macro-session-gone");
            return true;
        };
        // A playback that is waiting is asked again **when it says**.
        if state.until.is_some_and(|until| now < until) {
            self.startup_macro = Some(state);
            return false;
        }
        let Some(pane) = self.panes.get(index) else {
            self.note = tr!("status.macro-session-gone");
            return true;
        };
        let screen = screen_text_of(pane);
        let effect = state.playback.next(now, &screen);
        let mut changed = false;
        match effect {
            crate::macro_playback::Effect::Send(bytes) => {
                let sent = self
                    .panes
                    .get_mut(index)
                    .map(|pane| pane.session.write_input(&bytes).is_ok())
                    .unwrap_or(false);
                if !sent {
                    self.note = tr!("status.startup-macro-stopped-bytes");
                    return true;
                }
                // The bytes will come back as output; a frame now keeps the step
                // visible even when the shell answers nothing.
                changed = true;
            }
            crate::macro_playback::Effect::Mouse(gesture) => {
                if !self.perform_macro_gesture(index, gesture) {
                    self.note = tr!("status.startup-macro-mouse-outside");
                    return true;
                }
                changed = true;
            }
            crate::macro_playback::Effect::Wait(until) => {
                state.until = Some(until);
            }
            crate::macro_playback::Effect::Done => {
                // The macro is over: nothing is left to drive.
                return false;
            }
            crate::macro_playback::Effect::Stopped(reason) => {
                self.note = tr!("status.startup-macro-stopped", "reason" => &reason.to_string());
                return true;
            }
        }
        self.startup_macro = Some(state);
        changed
    }

    // -----------------------------------------------------------------------
    // The macros in the window
    // -----------------------------------------------------------------------

    /// The **macro directory** the caller named — the builder for
    /// [`TerminalApp::with_macro_dir`].
    ///
    /// The path is **the caller's**: `Paths::macros_dir` reads the
    /// `macro.directory` setting and answers it, and the window resolves no
    /// path of its own.
    pub fn with_macro_dir(mut self, dir: impl Into<std::path::PathBuf>) -> Self {
        self.macro_dir = Some(dir.into());
        self.refresh_macros();
        self
    }

    /// The **store** the macros are read from and written to.
    ///
    /// The store is the one of `emuterra_session::macros`, so the window's
    /// panel and `emt macro …` read and write the **same** files.
    pub(crate) fn macro_store(&self) -> Option<emuterra_session::macros::MacroStore> {
        self.macro_dir
            .as_ref()
            .map(|dir| emuterra_session::macros::MacroStore::new(dir.clone()))
    }

    /// The macros this machine has, **refreshed** from the store.
    ///
    /// The names come from the store and not from the window's own list: a
    /// macro that was added by the command line is a macro the panel must
    /// show, and a panel that kept its own list would be a panel that lies.
    ///
    /// The **selection** follows its macro: a macro that is gone takes its
    /// place with it, and a selection that pointed at another macro would
    /// make *Delete* remove the wrong file.
    pub fn refresh_macros(&mut self) {
        let Some(store) = self.macro_store() else {
            self.macro_names.clear();
            self.macro_selected = None;
            self.panel_keyboard_follow_content();
            return;
        };
        match store.list() {
            Ok(names) => {
                self.macro_names = names;
                if let Some(index) = self.macro_selected {
                    if index >= self.macro_names.len() {
                        self.macro_selected = None;
                    }
                }
            }
            Err(e) => {
                self.macro_names.clear();
                self.macro_selected = None;
                self.note = tr!("status.macros-not-listed", "e" => &e.to_string());
            }
        }
        // The panel's **content** may have changed under the keyboard: the
        // rows that arrived are what the arrows walk and what the ring is
        // drawn on, so the keyboard's place follows them.
        self.panel_keyboard_follow_content();
    }

    /// The macros this machine has, in the store's order.
    pub fn macro_names(&self) -> &[String] {
        &self.macro_names
    }

    /// The **selected** macro, as an index into [`Self::macro_names`].
    pub fn macro_selected(&self) -> Option<usize> {
        self.macro_selected
    }
}
impl TerminalApp {
    /// The name of the **selected** macro.
    pub fn selected_macro_name(&self) -> Option<&str> {
        let index = self.macro_selected?;
        self.macro_names.get(index).map(String::as_str)
    }

    /// Whether a **recording** is running.
    pub fn is_recording(&self) -> bool {
        self.macro_recorder.is_some()
    }

    /// Whether the recording is **paused** at a password prompt.
    pub fn recording_is_paused(&self) -> bool {
        self.macro_recorder
            .as_ref()
            .is_some_and(crate::macro_recorder::Recorder::is_paused)
    }

    /// The macro that is **playing**, if one is.
    pub fn playing_macro(&self) -> Option<&str> {
        self.macro_playback
            .as_ref()
            .map(|state| state.playback.name())
    }

    /// What the **status strip** says about the macros.
    ///
    /// The three sentences: *recording*, *paused at a password
    /// prompt* and *playing*. **The recorded bytes are not among them** — the
    /// strip is drawn over the terminal, and a secret that reached it would be
    /// a secret in the scrollback of the window.
    pub fn macro_status(&self) -> Option<String> {
        if let Some(recorder) = &self.macro_recorder {
            if recorder.is_paused() {
                return Some(tr!("status.macro-recording-paused").to_string());
            }
            return Some(tr!("status.macro-recording", "name" => &recorder.name()));
        }
        self.macro_playback
            .as_ref()
            .map(|state| tr!("status.macro-playing", "name" => &state.playback.name()))
    }

    // -- the doors the recorder is fed from ---------------------------------

    /// The **context** of the place the input went.
    ///
    /// The two facts the recorder's guard needs: whether a **panel** has the
    /// keyboard, and the text of the **cursor's row** — the row the bytes
    /// would go to.
    pub(crate) fn recorder_context(&self) -> crate::macro_recorder::InputContext {
        let modal_open = self.modal.is_some() && self.focus == Focus::Modal;
        crate::macro_recorder::InputContext::new(modal_open, self.cursor_row_text())
    }

    /// The text of the **cursor's row** of the focused pane.
    ///
    /// ## The **absolute** row, and not the row on the screen
    ///
    /// The bytes go to the cursor, and the cursor is in the **live** screen —
    /// at the bottom, where the program is writing. The row a person *sees*
    /// is a different row when the view is **scrolled back**: the viewport
    /// then shows the history, and the row under the cursor on the screen is
    /// a row of the past.
    ///
    /// The guard asks what the **program** is asking for, and the program
    /// asks at the bottom: a password prompt printed at the live bottom is
    /// the prompt the person is being asked to type into, and reading the
    /// viewport's row instead would answer for a row of the history and let
    /// the secret be recorded.
    ///
    /// So the row is read through the grid's **own** row (`Grid::row_text`),
    /// which is the live screen and not the view.
    pub(crate) fn cursor_row_text(&self) -> String {
        let Some(pane) = self.active_pane() else {
            return String::new();
        };
        let grid = pane.session.terminal().grid();
        grid.row_text(grid.cursor().row)
    }

    /// Feeds the **recorder** with the bytes the terminal would have received.
    ///
    /// ## The **terminal door**
    ///
    /// The bytes go to the shell, and the recorder sees them with the context
    /// of the place they went to. A paste arrives at the same door and the
    /// same two rules of the guard apply to it.
    ///
    /// ## Why the **modal** door is not here
    ///
    /// Because every password, passphrase and master-password field in the
    /// program is a modal, and the recorder's first rule is that a panel's
    /// bytes are **never** recorded. The modal path is not fed at all, so a
    /// typed secret cannot end up in a macro.
    pub fn record_bytes(&mut self, bytes: &[u8]) {
        if self.macro_recorder.is_none() {
            return;
        }
        let ctx = self.recorder_context();
        let now = std::time::Instant::now();
        if let Some(recorder) = self.macro_recorder.as_mut() {
            recorder.on_bytes(bytes, &ctx, now);
        }
    }

    /// Feeds the **recorder** with a gesture at a cell.
    pub fn record_gesture(&mut self, gesture: emuterra_session::macros::Gesture) {
        if self.macro_recorder.is_none() {
            return;
        }
        let ctx = self.recorder_context();
        let now = std::time::Instant::now();
        if let Some(recorder) = self.macro_recorder.as_mut() {
            recorder.on_gesture(gesture, &ctx, now);
        }
    }

    /// Performs a recorded mouse gesture in `pane` through the window's own
    /// pointer path, and says whether it could.
    ///
    /// The gesture is a cell of the pane; the pixel is that cell's centre in
    /// the pane's **current** grid, so a window resized since the recording
    /// still clicks the same cell. `false` — the pane is gone or the cell is
    /// not in its grid — stops the playback.
    pub(crate) fn perform_macro_gesture(
        &mut self,
        pane: usize,
        gesture: emuterra_session::macros::Gesture,
    ) -> bool {
        use emuterra_session::macros::GestureKind;
        let size = self.size_now();
        let Some(grid) = self.panes.get(pane).map(|p| p.session.terminal().grid()) else {
            return false;
        };
        let (cols, rows) = (grid.cols() as u32, grid.rows() as u32);
        if gesture.col >= cols || gesture.row >= rows {
            return false;
        }
        let Some((_, (ox, oy))) = self
            .pane_grid_origins(size)
            .into_iter()
            .find(|(p, _)| *p == pane)
        else {
            return false;
        };
        let (cw, ch) = self.cell_size();
        let at = (
            ox + (gesture.col as f32 + 0.5) * cw,
            oy + (gesture.row as f32 + 0.5) * ch,
        );
        // The recorded modifiers are held for the gesture and let go after.
        let held = self.mods;
        {
            use emuterra_session::macros::{MOD_ALT, MOD_CTRL, MOD_SHIFT};
            use winit::keyboard::ModifiersState as M;
            let mut m = M::empty();
            if gesture.mods & MOD_SHIFT != 0 {
                m |= M::SHIFT;
            }
            if gesture.mods & MOD_CTRL != 0 {
                m |= M::CONTROL;
            }
            if gesture.mods & MOD_ALT != 0 {
                m |= M::ALT;
            }
            self.mods = held | m;
        }
        self.on_pointer_moved(at.0, at.1);
        let button = match gesture.button {
            2 => crate::mouse::Button::Middle,
            3 => crate::mouse::Button::Right,
            _ => crate::mouse::Button::Left,
        };
        match gesture.kind {
            GestureKind::Wheel => {
                // Positive is up; the count is the notches' magnitude.
                let sign = if gesture.notches < 0 { -1.0 } else { 1.0 };
                for _ in 0..gesture.notches.unsigned_abs().clamp(1, 1000) {
                    self.on_wheel(sign);
                }
            }
            GestureKind::Drag => {
                let end = (
                    ox + (gesture.end_col.min(cols - 1) as f32 + 0.5) * cw,
                    oy + (gesture.end_row.min(rows - 1) as f32 + 0.5) * ch,
                );
                if self.pointer_route(at) == crate::mouse::Route::Program {
                    self.on_pointer_press(button, at);
                    // One move per cell on the way, so the program sees a drag.
                    let steps = gesture
                        .end_col
                        .abs_diff(gesture.col)
                        .max(gesture.end_row.abs_diff(gesture.row))
                        .max(1);
                    for i in 1..=steps {
                        let t = i as f32 / steps as f32;
                        // Each step is deliberate: the rate limit is for a
                        // person's hand, not a macro's cell-by-cell path.
                        self.motion_limiter.reset();
                        self.on_pointer_moved(at.0 + (end.0 - at.0) * t, at.1 + (end.1 - at.1) * t);
                    }
                    self.on_pointer_release(button);
                } else if button == crate::mouse::Button::Left {
                    self.press_in_terminal(at);
                    self.on_pointer_moved(end.0, end.1);
                    self.on_button_released();
                }
            }
            kind => {
                let clicks = if kind == GestureKind::DoubleClick {
                    2
                } else {
                    1
                };
                for _ in 0..clicks {
                    if self.pointer_route(at) == crate::mouse::Route::Program {
                        self.on_pointer_press(button, at);
                        self.on_pointer_release(button);
                    } else if button == crate::mouse::Button::Left {
                        self.click_at(at.0, at.1);
                    }
                }
            }
        }
        self.mods = held;
        true
    }

    /// Records the **pointer's** gesture at that point of the terminal.
    ///
    /// ## The gesture is a **cell**, not a pixel
    ///
    /// So a window that is resized does not change what the macro means.
    /// The cell comes from the window's own pointer routing, so the gesture
    /// is the cell the pointer is **over** and not a cell the recorder
    /// guessed.
    pub fn record_pointer_gesture(&mut self, at: (f32, f32), button: u8) {
        if self.macro_recorder.is_none() {
            return;
        }
        let size = self.size_now();
        let Some((_, row, col, _)) = self.pointer_target(size, at.0, at.1) else {
            return;
        };
        let gesture = emuterra_session::macros::Gesture::new(
            emuterra_session::macros::GestureKind::Click,
            button,
            u32::from(row),
            u32::from(col),
        )
        .with_mods(self.macro_mods());
        self.macro_press = Some((u32::from(row), u32::from(col)));
        self.record_gesture(gesture);
    }

    /// The modifiers held now, as a gesture's bits.
    pub(crate) fn macro_mods(&self) -> u8 {
        use emuterra_session::macros::{MOD_ALT, MOD_CTRL, MOD_SHIFT};
        use winit::keyboard::ModifiersState as M;
        let mut bits = 0;
        if self.mods.contains(M::SHIFT) {
            bits |= MOD_SHIFT;
        }
        if self.mods.contains(M::CONTROL) {
            bits |= MOD_CTRL;
        }
        if self.mods.contains(M::ALT) {
            bits |= MOD_ALT;
        }
        bits
    }

    // -- the recording --------------------------------------------------------

    /// Starts recording a macro of that name.
    ///
    /// The **name** is asked for first (the panel's *Record* button opens the
    /// question), and the recording starts when the name is given.
    ///
    /// ## A name that is **taken** is refused
    ///
    /// Because a recording under that name would **replace** the macro that is
    /// already there — and a person who meant to add a macro would not have
    /// said that. The refusal says which name is taken, and nothing is
    /// recorded.
    pub fn start_recording(&mut self, name: &str) -> bool {
        if self.macro_dir.is_none() {
            self.note = tr!("status.macros-no-directory");
            return false;
        }
        if self.macro_recorder.is_some() {
            self.note = tr!("status.recording-already-running");
            return false;
        }
        if self.macro_name_is_taken(name) {
            self.note = tr!("status.macro-name-taken", "name" => &name);
            return false;
        }
        let now = std::time::Instant::now();
        let recorder = crate::macro_recorder::Recorder::from_settings(name, &self.settings, now);
        self.macro_recorder = Some(recorder);
        self.note = tr!("status.recording", "name" => name);
        true
    }

    /// Whether a macro of that name is **there** already.
    ///
    /// The **store** is asked and not the panel's list: the list is what the
    /// window last read, and a macro that was added by the command line a
    /// moment ago is a macro that is there.
    fn macro_name_is_taken(&self, name: &str) -> bool {
        let Some(store) = self.macro_store() else {
            return false;
        };
        store
            .path_for(name)
            .map(|path| path.exists())
            .unwrap_or(false)
    }

    /// The **pane** the recording was made in — the pane's identity as a
    /// number, and `None` when the window has no active pane.
    fn active_pane_id(&self) -> Option<u64> {
        let index = self.active_pane_index()?;
        self.pane_id(index).map(|id| id.get())
    }

    /// Stops the recording and **writes the macro**.
    ///
    /// The macro is written through the **store**, so the file is atomic and
    /// `0600` and the command line reads the same file.
    ///
    /// ## A name that is **taken** is refused, and the recording is **kept**
    ///
    /// Because the write replaces the file of that name, and a recording that
    /// replaced a macro nobody asked it to destroy would lose work with no
    /// way back. The refusal says which name is taken, the old file is left
    /// **byte for byte** as it was, and the recording stays **as it is**: the
    /// steps are not lost, and the person can free the name — the macro that
    /// holds it is a row of the panel — and stop the recording again.
    ///
    /// The window's **close** takes [`Self::save_recording`] instead, because
    /// there is nobody left to free a name.
    pub fn stop_recording(&mut self) -> bool {
        self.finish_recording(false)
    }

    /// Saves the recording — under a **free** name when the name is taken.
    ///
    /// The window's **close** takes this path, and the close question
    /// promises that quitting **saves** the recording: a name that was taken
    /// in the meantime must not turn that promise into a loss. The name grows
    /// the way the *duplicate* grows it — `name-2`, `name-3` — the macro that
    /// was there is left **alone**, and the strip says which name the macro
    /// got.
    pub fn save_recording(&mut self) -> bool {
        self.finish_recording(true)
    }

    /// Stops the recording and writes the macro — the one place both doors
    /// share.
    ///
    /// `keep_the_work` is what the window's **close** asks for: a name that
    /// is taken is **not** a reason to throw the steps away there.
    fn finish_recording(&mut self, keep_the_work: bool) -> bool {
        let Some(name) = self
            .macro_recorder
            .as_ref()
            .map(|recorder| recorder.name().to_string())
        else {
            self.note = tr!("status.no-recording");
            return false;
        };
        let Some(store) = self.macro_store() else {
            self.note = tr!("status.recording-not-saved");
            return false;
        };
        // The name is checked **before** the recording is taken out of the
        // window: a refusal that threw the steps away would be a refusal
        // that lost the work.
        let mut name = name;
        if self.macro_name_is_taken(&name) {
            if !keep_the_work {
                self.note = tr!("status.macro-name-taken", "name" => &name);
                return false;
            }
            name = self.a_free_macro_name(&name);
        }
        let Some(recorder) = self.macro_recorder.take() else {
            self.note = tr!("status.no-recording");
            return false;
        };
        let mut macro_ = recorder.finish();
        macro_.name = name.clone();
        // The **pane** the recording was made in: the macro plays into that
        // pane and not into whichever pane happens to be active later.
        macro_.pane = self.active_pane_id();
        match store.save(&macro_) {
            Ok(()) => {
                match macro_.pane {
                    Some(pane) => self
                        .macro_recorded_panes
                        .insert(name.clone(), crate::pane_tree::PaneId(pane)),
                    None => self.macro_recorded_panes.remove(&name),
                };
                self.refresh_macros();
                self.note = tr!("status.recorded", "name" => &name);
                true
            }
            Err(e) => {
                self.note = tr!("status.macro-not-saved", "e" => &e.to_string());
                false
            }
        }
    }

    /// A macro name that is **free** — the name, and then the name with a
    /// counter.
    ///
    /// The way the *duplicate* grows a name that is taken: a name is never
    /// reused for a second thing.
    fn a_free_macro_name(&self, name: &str) -> String {
        if !self.macro_name_is_taken(name) {
            return name.to_string();
        }
        let mut n = 2;
        loop {
            let candidate = format!("{name}-{n}");
            if !self.macro_name_is_taken(&candidate) {
                return candidate;
            }
            n += 1;
        }
    }

    // -- the playback ---------------------------------------------------------

    /// Plays the macro of that name into the pane it was **recorded** in.
    ///
    /// The macro is **loaded** first, so a macro with a missing call, a
    /// circle of calls or a chain that is too deep is refused **before** the
    /// first byte is sent.
    ///
    /// ## Which pane the macro goes to
    ///
    /// The pane the macro was **recorded in** — and not the pane that happens
    /// to be active: a macro of the SSH pane is a macro of that pane, and a
    /// person who recorded it there means it there. A pane that is **gone**
    /// (a macro of another window, or of a pane that was closed) falls back
    /// to the active pane.
    pub fn play_macro(&mut self, name: &str) -> bool {
        self.play_macro_into(name, None).is_ok()
    }

    /// Starts the macro of that name into the pane with that index.
    ///
    /// The one function the *Play* button and `PlayMacro` over the socket
    /// both call, so the two cannot differ. The error is the sentence the
    /// strip says, and the socket's caller reads the same sentence.
    ///
    /// The `pane` is the pane the **caller** names — the socket's `--tab` is
    /// such a name — and `None` means *the macro's own pane, or the active
    /// one*.
    ///
    /// ## Why a **recording** refuses a playback
    ///
    /// Because the two are the same pane's input: a macro played while the
    /// recorder is running would type into the pane the recorder is watching,
    /// and a person who pressed *Play* would get a macro that runs and a
    /// recording that holds it. The refusal names the door that has to be
    /// opened first — *stop the recording* — and it is here and not in the
    /// button, so the **socket's** `PlayMacro` refuses the same way (QA5C).
    pub(crate) fn play_macro_into(
        &mut self,
        name: &str,
        pane: Option<usize>,
    ) -> Result<(), String> {
        if self.is_recording() {
            self.note = tr!("status.play-while-recording").to_string();
            return Err(self.note.clone());
        }
        let Some(store) = self.macro_store() else {
            self.note = tr!("status.macros-no-directory");
            return Err(self.note.to_string());
        };
        let settings = crate::macro_playback::PlaybackSettings::from_settings(&self.settings);
        match crate::macro_playback::Playback::load_with(name, &store, &settings) {
            Ok(playback) => {
                // The pane: the one the caller named, the one this window
                // recorded the macro in, or the active one.
                let pane = pane
                    .or_else(|| {
                        self.macro_recorded_panes
                            .get(name)
                            .filter(|id| playback.pane() == Some(id.0))
                            .and_then(|id| self.pane_index_of(*id))
                    })
                    .or_else(|| self.active_pane_index());
                let Some(pane) = pane else {
                    self.note = tr!("status.no-session-for-macro");
                    return Err(self.note.to_string());
                };
                let Some(id) = self.pane_id(pane) else {
                    self.note = tr!("status.no-session-for-macro");
                    return Err(self.note.to_string());
                };
                self.macro_playback = Some(MacroPlayback {
                    pane: id,
                    playback,
                    until: None,
                });
                self.note = tr!("status.playing", "name" => name);
                Ok(())
            }
            Err(crate::macro_playback::LoadError::Macro(
                emuterra_session::macros::MacroError::NotFound { .. },
            )) => {
                self.note = tr!("status.macro-play-no-macro", "name" => name);
                Err(self.note.to_string())
            }
            Err(e) => {
                self.note = tr!("status.macro-not-played", "e" => &e.to_string());
                Err(self.note.to_string())
            }
        }
    }

    /// Plays the **selected** macro into the focused pane.
    pub fn play_selected_macro(&mut self) -> bool {
        let Some(name) = self.selected_macro_name().map(str::to_string) else {
            self.note = tr!("status.no-macro-to-play");
            return false;
        };
        self.play_macro(&name)
    }

    /// **Removes** the selected macro.
    ///
    /// The file is removed through the **store**, and the panel's list is
    /// refreshed: a panel that still showed a macro that is gone would make
    /// *Play* fail on a file that is not there.
    pub fn delete_selected_macro(&mut self) -> bool {
        let Some(name) = self.selected_macro_name().map(str::to_string) else {
            self.note = tr!("status.no-macro-to-remove");
            return false;
        };
        let Some(store) = self.macro_store() else {
            self.note = tr!("status.macros-no-directory");
            return false;
        };
        let macro_ = match store.load(&name) {
            Ok(macro_) => macro_,
            Err(error) => {
                self.note = tr!("status.macro-not-removed", "e" => &error.to_string());
                return false;
            }
        };
        match store.remove(&name) {
            Ok(()) => {
                self.refresh_macros();
                self.offer_undo_delete(super::super::UndoDelete::Macro(macro_), &name);
                true
            }
            Err(e) => {
                self.note = tr!("status.macro-not-removed", "e" => &e.to_string());
                false
            }
        }
    }

    /// Drives the **macro that is playing**.
    ///
    /// The engine is a **pure state machine**: it answers what the window
    /// should do, and the window does it. The time is an argument, so the
    /// window's clock is the only clock there is.
    ///
    /// ## Why the pane is named
    ///
    /// Because a macro that plays into a pane whose session **ended** must
    /// stop with the reason, and not type into another pane: the pane's
    /// **identity** says which session the macro was meant for (CODE-A-3).
    pub(crate) fn tick_macro_playback(&mut self, now: std::time::Instant) -> bool {
        let Some(mut state) = self.macro_playback.take() else {
            return false;
        };
        // The **pane is checked first**, and that is the order on purpose: a
        // macro that waits for a text in a session that has ended must stop
        // with the reason, and not wait for a moment that will never come. The
        // pane is named by its identity, so a pane that closed above it cannot
        // hand the macro another terminal (CODE-A-3).
        let Some(index) = self.pane_index_of(state.pane) else {
            self.note = tr!("status.macro-session-gone");
            return true;
        };
        // A playback that is waiting is asked again **when it says**.
        if state.until.is_some_and(|until| now < until) {
            self.macro_playback = Some(state);
            return false;
        }
        let Some(pane) = self.panes.get(index) else {
            self.note = tr!("status.macro-session-gone");
            return true;
        };
        let screen = screen_text_of(pane);
        let effect = state.playback.next(now, &screen);
        let mut changed = false;
        match effect {
            crate::macro_playback::Effect::Send(bytes) => {
                let sent = self
                    .panes
                    .get_mut(index)
                    .map(|pane| pane.session.write_input(&bytes).is_ok())
                    .unwrap_or(false);
                if !sent {
                    self.note = tr!("status.macro-stopped-bytes");
                    return true;
                }
                // The bytes will come back as output; a frame now keeps the step
                // visible even when the shell answers nothing.
                changed = true;
            }
            crate::macro_playback::Effect::Mouse(gesture) => {
                if !self.perform_macro_gesture(index, gesture) {
                    self.note = tr!("status.macro-mouse-outside");
                    return true;
                }
                changed = true;
            }
            crate::macro_playback::Effect::Wait(until) => {
                state.until = Some(until);
            }
            crate::macro_playback::Effect::Done => {
                self.note = tr!("status.macro-over");
                return true;
            }
            crate::macro_playback::Effect::Stopped(reason) => {
                self.note = tr!("status.macro-stopped", "reason" => &reason.to_string());
                return true;
            }
        }
        self.macro_playback = Some(state);
        changed
    }

    // -- the panel ------------------------------------------------------------

    /// Does what the **macros panel**'s action says.
    ///
    /// The four actions are the panel's own and the window's — the menu's
    /// *Record a macro…* row is the **same** action as the panel's *Record*
    /// button, so a person who reaches the recorder either way is asked the
    /// same question.
    pub fn macro_action(&mut self, action: chrome::MacroAction) {
        match action {
            chrome::MacroAction::Record => self.open_macro_name_dialog(),
            chrome::MacroAction::Stop => {
                self.stop_recording();
            }
            chrome::MacroAction::Play => {
                self.play_selected_macro();
            }
            chrome::MacroAction::Delete => {
                if let Some(index) = self.macro_selected {
                    self.ask_delete_macro(index);
                } else {
                    self.note = tr!("status.no-macro-to-remove");
                }
            }
        }
    }

    /// Asks for the **name** of the macro to record.
    ///
    /// The recording starts when the name is given, and the name is checked
    /// against the **store's** rule — a name that is not a file name is
    /// refused before anything is written.
    pub fn open_macro_name_dialog(&mut self) {
        if self.macro_dir.is_none() {
            self.note = tr!("status.macros-no-directory");
            return;
        }
        if self.macro_recorder.is_some() {
            self.note = tr!("status.recording-already-running");
            return;
        }
        let modal = crate::modal::Modal::new(
            tr!("macro-dialog.title"),
            vec![
                crate::modal::ModalRow::Input {
                    key: MACRO_NAME_KEY.to_string(),
                    label: tr!("macro-dialog.name").to_string(),
                    field: crate::field::Field::with_text(""),
                },
                crate::modal::ModalRow::Help(tr!("macro-dialog.name-help")),
                crate::modal::ModalRow::Buttons {
                    buttons: vec![
                        crate::modal::ModalButton::new("cancel", tr!("button-cancel")),
                        // **Record** is the action the panel exists for.
                        crate::modal::ModalButton::new(
                            MACRO_RECORD_BUTTON,
                            tr!("macro-dialog.record"),
                        )
                        .primary(),
                    ],
                    selected: 1,
                },
            ],
        )
        .with_help_kind("modals-macros-open-macro-name-dialog");
        self.open_modal(modal, crate::icons::dialog_icon("dialog.macro-name"));
    }

    /// Whether the **macro name** panel is open.
    pub(crate) fn macro_dialog_is_open(&self) -> bool {
        self.modal
            .as_ref()
            .is_some_and(|m| m.title == tr!("macro-dialog.title"))
    }

    /// Opens the **edit panel** for the macro at `index`.
    ///
    /// ## What "edit" means for a macro today
    ///
    /// A macro is a **name** and its **steps**, and the steps are recorded and
    /// played — this product has no editor for them. So the panel asks for the
    /// **name**, and *Save* writes the macro under the new name and removes the
    /// file it had: a copy under the new name would leave two macros with the
    /// same steps and one name that means nothing.
    pub fn open_macro_edit(&mut self, index: usize) -> bool {
        let Some(name) = self.macro_names.get(index).cloned() else {
            self.note = tr!("status.no-macro-to-edit").to_string();
            return false;
        };
        let modal = crate::modal::Modal::new(
            tr!("macro-dialog.edit-title"),
            vec![
                crate::modal::ModalRow::Input {
                    key: MACRO_NAME_KEY.to_string(),
                    label: tr!("macro-dialog.name").to_string(),
                    field: crate::field::Field::with_text(&name),
                },
                crate::modal::ModalRow::Help(tr!("macro-dialog.name-help")),
                crate::modal::ModalRow::Buttons {
                    buttons: vec![
                        crate::modal::ModalButton::new("cancel", tr!("button-cancel")),
                        // **Save** is the action the panel exists for.
                        crate::modal::ModalButton::new(MACRO_SAVE_BUTTON, tr!("button-save"))
                            .primary(),
                    ],
                    selected: 1,
                },
            ],
        )
        .with_help_kind("modals-macros-open-macro-edit");
        self.macro_edit = Some(name);
        self.open_modal(modal, crate::icons::dialog_icon("dialog.macro-edit"));
        true
    }

    /// Opens the **step editor** for the macro at `index`.
    ///
    /// The macro is read through the store (`MacroStore::load`), edited in
    /// memory and written by *Save* (`MacroStore::save`) — the functions
    /// `emt macro import` and the recorder call.
    pub fn open_macro_steps(&mut self, index: usize) -> bool {
        let Some(name) = self.macro_names.get(index).cloned() else {
            self.note = tr!("status.no-macro-to-edit").to_string();
            return false;
        };
        let Some(store) = self.macro_store() else {
            self.note = tr!("status.macros-no-directory");
            return false;
        };
        let m = match store.load(&name) {
            Ok(m) => m,
            Err(e) => {
                self.note = tr!("status.macro-not-loaded", "e" => &e.to_string());
                return false;
            }
        };
        let editor = crate::macro_steps::StepEditor::new(name, m.steps);
        // The macro's **pane** goes with it: the editor writes the macro
        // whole, and a macro that forgot its pane would play into the active
        // pane instead of the one it was recorded in.
        let editor = match m.pane {
            Some(pane) => editor.in_pane(pane),
            None => editor,
        };
        let modal = editor.modal();
        self.macro_steps = Some(editor);
        // The step editor is a centred **pop-up** and not a tab. It is a
        // form — the steps, two fields and a row of buttons — and it wears the
        // pop-up's own look: the one label column, the one field width and the
        // foot on its rule.
        self.open_modal(modal, crate::icons::dialog_icon("dialog.macro-steps"));
        true
    }

    /// Whether the macro **step editor** is open.
    pub(crate) fn macro_steps_is_open(&self) -> bool {
        self.macro_steps.is_some()
            && self
                .modal
                .as_ref()
                .is_some_and(|m| m.title == tr!("macro-steps.title"))
    }

    /// Captures the next key while the step editor's *Record key* action is armed.
    pub(crate) fn macro_steps_record_press(&mut self, key: emuterra_termcore::Key) -> bool {
        if !self
            .macro_steps
            .as_ref()
            .is_some_and(|editor| editor.recording_key)
        {
            return false;
        }
        let application_cursor = self
            .active_pane()
            .is_some_and(|pane| pane.session.terminal().grid().modes().cursor_keys);
        let Some(bytes) = emuterra_termcore::encode_with_cursor_mode(key, application_cursor)
        else {
            return true;
        };
        let Some(editor) = self.macro_steps.as_mut() else {
            return false;
        };
        editor.captured_key(bytes);
        if let Some(modal) = self.modal.as_mut() {
            editor.refresh(modal, true);
        }
        true
    }

    /// The editor, **in line** with the panel.
    ///
    /// The two fields belong to the selected step. When the list's selection
    /// has moved (arrow keys or a click) the fields are written into the step
    /// that **was** selected and the new step's are loaded; with `force` the
    /// fields are written either way (a button was pressed). Returns `false`
    /// — with the reason in the note and the selection put back — when a
    /// field's value is refused.
    pub(crate) fn macro_steps_sync(&mut self, force: bool) -> bool {
        let (Some(modal), Some(editor)) = (self.modal.as_mut(), self.macro_steps.as_mut()) else {
            return true;
        };
        let listed = crate::macro_steps::list_selected(modal).unwrap_or(editor.selected);
        let moved = listed != editor.selected;
        if !moved && !force {
            return true;
        }
        let (text, ms) = crate::macro_steps::field_values(modal);
        if let Err(error) = editor.apply_fields(&text, &ms) {
            editor.refresh(modal, false);
            self.note = match error {
                crate::macro_steps::FieldError::Text(reason) => {
                    tr!("status.macro-step-bad-text", "reason" => &reason)
                }
                crate::macro_steps::FieldError::Ms(value) => {
                    tr!("status.macro-step-bad-ms", "value" => &value)
                }
            };
            return false;
        }
        if moved {
            editor.select(listed);
            editor.refresh(modal, true);
        } else {
            editor.refresh(modal, false);
        }
        true
    }

    /// The selected step's label follows what is typed: the two
    /// fields are written into the step as they change, so the list shows the edit at
    /// once and not one input later. A value that is not valid **yet** (a half-typed
    /// escape or a delay with a letter in it) is left alone without a word — it is
    /// refused, with the reason, when a button or `Enter` asks for it.
    pub(crate) fn macro_steps_live(&mut self) {
        let (Some(modal), Some(editor)) = (self.modal.as_mut(), self.macro_steps.as_mut()) else {
            return;
        };
        let (text, ms) = crate::macro_steps::field_values(modal);
        if editor.apply_fields(&text, &ms).is_ok() {
            editor.refresh(modal, false);
        }
    }

    /// A choice was made in one of the step editor's two menus: *Add step…*
    /// (adds the chosen kind) or the key picker (adds the chosen key).
    pub(crate) fn macro_steps_select_chosen(&mut self, row: usize) {
        use crate::macro_steps as steps;
        if !self.macro_steps_is_open() {
            return;
        }
        let (key, chosen) = match self.modal.as_ref().and_then(|m| m.rows.get(row)) {
            Some(crate::modal::ModalRow::Select {
                key,
                options,
                selected,
                ..
            }) => (
                key.clone(),
                options.get(*selected).map(|option| option.value.clone()),
            ),
            _ => return,
        };
        if key == steps::KEY_PICKER {
            if !self
                .macro_steps
                .as_ref()
                .is_some_and(|editor| editor.key_picker_armed)
            {
                return;
            }
            let picked = self.modal.as_ref().and_then(steps::picked_key);
            let Some(editor) = self.macro_steps.as_mut() else {
                return;
            };
            editor.key_picker_armed = false;
            if let Some(bytes) = picked {
                editor.add_key(bytes);
            }
            if let (Some(modal), Some(editor)) = (self.modal.as_mut(), self.macro_steps.as_ref()) {
                editor.refresh(modal, true);
            }
        } else if key == steps::ADD_STEP {
            if let Some(kind) = chosen {
                if kind != steps::ADD_STEP_CHOOSE {
                    self.macro_steps_choose_kind(&kind);
                }
            }
        }
    }

    /// One kind from the *Add step…* menu: the seven kinds map to the
    /// operations the loose buttons used to offer (a key arms the key picker).
    fn macro_steps_choose_kind(&mut self, kind: &str) {
        use crate::macro_steps as steps;
        if kind == steps::ADD_KEY {
            if !self.macro_steps_sync(true) {
                return;
            }
            if let Some(editor) = self.macro_steps.as_mut() {
                editor.key_picker_armed = true;
            }
            if let (Some(modal), Some(editor)) = (self.modal.as_mut(), self.macro_steps.as_ref()) {
                editor.refresh(modal, false);
            }
            if let Some(modal) = self.modal.as_mut() {
                if modal.select_popup.is_none() {
                    if let Some(row) = modal.rows.iter().position(|row| {
                        matches!(row, crate::modal::ModalRow::Select { key, .. } if key == steps::KEY_PICKER)
                    }) {
                        modal.open_select_popup(row);
                    }
                }
            }
            return;
        }
        if !self.macro_steps_sync(true) {
            return;
        }
        let Some(editor) = self.macro_steps.as_mut() else {
            return;
        };
        match kind {
            steps::ADD_TEXT => editor.add_text(),
            steps::ADD_PASTE => editor.add_key(
                [
                    emuterra_termcore::paste::PASTE_START.as_bytes(),
                    b"",
                    emuterra_termcore::paste::PASTE_END.as_bytes(),
                ]
                .concat(),
            ),
            steps::ADD_WAIT => editor.add_wait(),
            steps::ADD_WAIT_FOR => editor.add_wait_for(),
            steps::ADD_CALL => editor.add_call(),
            steps::ADD_FOLDER => editor.add_folder(),
            _ => return,
        }
        if let (Some(modal), Some(editor)) = (self.modal.as_mut(), self.macro_steps.as_ref()) {
            editor.refresh(modal, true);
        }
    }

    /// The window's half of the **step editor**: a button was pressed.
    pub(crate) fn macro_steps_button(&mut self, button: &str) {
        use crate::macro_steps as steps;
        if button == steps::CANCEL {
            self.macro_steps = None;
            self.close_modal();
            return;
        }
        if !self.macro_steps_sync(true) {
            return;
        }
        if button == steps::ADD_KEY
            && self
                .macro_steps
                .as_ref()
                .is_some_and(|editor| !editor.key_picker_armed)
        {
            if let Some(modal) = self.modal.as_mut() {
                if modal.select_popup.is_none() {
                    if let Some(row) = modal.rows.iter().position(
                        |row| matches!(row, crate::modal::ModalRow::Select { key, .. } if key == steps::KEY_PICKER),
                    ) {
                        modal.open_select_popup(row);
                    }
                }
            }
            if let Some(editor) = self.macro_steps.as_mut() {
                editor.key_picker_armed = true;
            }
            return;
        }
        let Some(editor) = self.macro_steps.as_mut() else {
            return;
        };
        match button {
            steps::UP => {
                editor.move_up();
            }
            steps::DOWN => {
                editor.move_down();
            }
            steps::DELETE => {
                editor.delete();
            }
            steps::ADD_TEXT => editor.add_text(),
            steps::ADD_PASTE => editor.add_key(
                [
                    emuterra_termcore::paste::PASTE_START.as_bytes(),
                    b"",
                    emuterra_termcore::paste::PASTE_END.as_bytes(),
                ]
                .concat(),
            ),
            steps::ADD_KEY => {
                let picked = self.modal.as_ref().and_then(steps::picked_key);
                editor.key_picker_armed = false;
                if let Some(bytes) = picked {
                    editor.add_key(bytes);
                }
            }
            steps::RECORD_KEY => editor.record_next_key(),
            steps::ADD_WAIT => editor.add_wait(),
            steps::ADD_WAIT_FOR => editor.add_wait_for(),
            steps::ADD_CALL => editor.add_call(),
            steps::ADD_FOLDER => editor.add_folder(),
            steps::SAVE => {
                let mut m = emuterra_session::macros::Macro::with_steps(
                    editor.name.clone(),
                    editor.steps.clone(),
                );
                // The macro keeps its **pane**: *Save* writes the macro
                // whole, and a macro that forgot its pane would play into
                // the active pane instead of the one it was recorded in.
                m.pane = editor.pane;
                let name = editor.name.clone();
                let Some(store) = self.macro_store() else {
                    self.note = tr!("status.macros-no-directory");
                    return;
                };
                if let Err(e) = store.save(&m) {
                    self.note = tr!("status.macro-not-saved", "e" => &e.to_string());
                    return;
                }
                self.macro_steps = None;
                self.close_modal();
                self.refresh_macros();
                self.note = tr!("status.macro-saved", "name" => &name);
                return;
            }
            _ => return,
        }
        if let (Some(modal), Some(editor)) = (self.modal.as_mut(), self.macro_steps.as_ref()) {
            editor.refresh(modal, true);
        }
    }

    /// Deletes the macro at `index` and offers Undo for eight seconds.
    ///
    /// ## There is no *delete question* any more
    ///
    /// The deletion of a macro is the **delete-then-undo** move: the macro is
    /// removed and the window offers *Undo* for eight seconds. The *Delete
    /// this macro?* modal was the older shape, and nothing opened it any more
    /// — the field, the two functions and the catalogue row were a leftover of
    /// it, and they are gone.
    ///
    /// The door is not missing by accident: **every** delete door — the
    /// panel's *Delete* button, the *Delete* key and the row's menu — is this
    /// move, and that is what the panel's own tests pin
    /// (`model::macro_row_menu`).
    pub fn ask_delete_macro(&mut self, index: usize) -> bool {
        if self.macro_names.get(index).is_none() {
            self.note = tr!("status.no-macro-to-remove");
            return false;
        }
        self.select_macro(index);
        self.delete_selected_macro()
    }

    /// Copies the macro at `index` under a new name: `<name>-copy`, then
    /// `<name>-copy-2` and so on — a name that is taken is never reused.
    pub fn duplicate_macro(&mut self, index: usize) -> bool {
        let Some(name) = self.macro_names.get(index).cloned() else {
            self.note = tr!("status.no-macro-to-edit").to_string();
            return false;
        };
        let Some(store) = self.macro_store() else {
            self.note = tr!("status.macros-no-directory");
            return false;
        };
        let mut m = match store.load(&name) {
            Ok(m) => m,
            Err(e) => {
                self.note = tr!("status.macro-not-loaded", "e" => &e.to_string());
                return false;
            }
        };
        let mut copy = format!("{name}-copy");
        let mut n = 2;
        while self.macro_names.contains(&copy) {
            copy = format!("{name}-copy-{n}");
            n += 1;
        }
        m.name = copy.clone();
        if let Err(e) = store.save(&m) {
            self.note = tr!("status.macro-not-saved", "e" => &e.to_string());
            return false;
        }
        if let Some(pane) = self.macro_recorded_panes.get(&name).copied() {
            self.macro_recorded_panes.insert(copy.clone(), pane);
        }
        self.refresh_macros();
        if let Some(i) = self.macro_names.iter().position(|n| *n == copy) {
            self.select_macro(i);
        }
        self.note = tr!("status.macro-duplicated", "name" => &copy);
        true
    }

    /// Opens the **export** panel for the macro at `index`: the file to write,
    /// prefilled with `<macro directory>/exported/<name>.toml`.
    ///
    /// The file is the macro's own format (`macro_text`), so
    /// `emt macro import FILE` reads it back — the half the command line's
    /// `emt macro export NAME FILE` writes.
    pub fn open_macro_export(&mut self, index: usize) -> bool {
        let Some(name) = self.macro_names.get(index).cloned() else {
            self.note = tr!("status.no-macro-to-edit").to_string();
            return false;
        };
        let Some(store) = self.macro_store() else {
            self.note = tr!("status.macros-no-directory");
            return false;
        };
        let default = store
            .dir
            .join("exported")
            .join(format!("{name}.toml"))
            .display()
            .to_string();
        let modal = crate::modal::Modal::new(
            tr!("macro-export.title"),
            vec![
                crate::modal::ModalRow::Input {
                    key: MACRO_EXPORT_KEY.to_string(),
                    label: tr!("macro-export.path"),
                    field: crate::field::Field::with_text(&default),
                },
                crate::modal::ModalRow::Buttons {
                    buttons: vec![
                        // **Export** is the action the panel exists for.
                        crate::modal::ModalButton::new(
                            MACRO_EXPORT_BUTTON,
                            tr!("macro-export.export"),
                        )
                        .primary(),
                        crate::modal::ModalButton::new("cancel", tr!("button-cancel")),
                    ],
                    selected: 0,
                },
            ],
        )
        .with_help_kind("modals-macros-open-macro-export");
        self.macro_export = Some(name);
        self.open_modal(modal, crate::icons::dialog_icon("dialog.macro-export"));
        true
    }

    /// Whether the macro **export panel** is open.
    pub(crate) fn macro_export_is_open(&self) -> bool {
        self.macro_export.is_some()
            && self
                .modal
                .as_ref()
                .is_some_and(|m| m.title == tr!("macro-export.title"))
    }

    /// The window's half of the export panel. The panel **stays open** when the
    /// file cannot be written, so the path can be corrected.
    pub(crate) fn macro_export_button(&mut self, button: &str, values: Vec<(String, String)>) {
        if button != MACRO_EXPORT_BUTTON {
            self.macro_export = None;
            self.close_modal();
            return;
        }
        let path = values
            .iter()
            .find(|(key, _)| key == MACRO_EXPORT_KEY)
            .map(|(_, value)| value.trim().to_string())
            .unwrap_or_default();
        let (Some(name), Some(store)) = (self.macro_export.clone(), self.macro_store()) else {
            return;
        };
        if path.is_empty() {
            self.note = tr!("status.macro-not-exported", "e" => "no file");
            return;
        }
        let result = store.load(&name).map_err(|e| e.to_string()).and_then(|m| {
            let target = std::path::Path::new(&path);
            if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(target, emuterra_session::macros::macro_text(&m))
                .map_err(|e| e.to_string())
        });
        match result {
            Ok(()) => {
                self.macro_export = None;
                self.close_modal();
                self.note = tr!("status.macro-exported", "name" => &name, "path" => &path);
            }
            Err(e) => self.note = tr!("status.macro-not-exported", "e" => &e),
        }
    }

    /// Whether the macro **edit panel** is open.
    pub(crate) fn macro_edit_is_open(&self) -> bool {
        self.modal
            .as_ref()
            .is_some_and(|m| m.title == tr!("macro-dialog.edit-title"))
    }

    /// The window's half of the macro **edit panel**: the button was pressed.
    ///
    /// The panel **stays open** when the name is refused, for the reason every
    /// other form stays open: the person can correct the name and press
    /// *Save* again.
    pub(crate) fn macro_edit_button(&mut self, button: &str, values: Vec<(String, String)>) {
        match button {
            "cancel" => {
                self.macro_edit = None;
                self.close_modal();
            }
            MACRO_SAVE_BUTTON => {
                let name = values
                    .iter()
                    .find(|(key, _)| key == MACRO_NAME_KEY)
                    .map(|(_, value)| value.trim().to_string())
                    .unwrap_or_default();
                if name.is_empty() {
                    self.note = tr!("status.macro-needs-name");
                    return;
                }
                if let Err(reason) = emuterra_session::macros::is_safe_name(&name) {
                    self.note = tr!("status.bad-file-name", "name" => &name.to_string(), "reason" => &reason.to_string());
                    return;
                }
                let Some(old) = self.macro_edit.clone() else {
                    self.close_modal();
                    return;
                };
                if name == old {
                    self.macro_edit = None;
                    self.close_modal();
                    return;
                }
                // A name that is **taken** is refused: saving over it would
                // throw away a macro the person did not mean to lose.
                if self.macro_names.contains(&name) {
                    self.note = tr!("status.macro-name-taken", "name" => &name.to_string());
                    return;
                }
                let Some(store) = self.macro_store() else {
                    self.note = tr!("status.macros-no-directory");
                    return;
                };
                let mut m = match store.load(&old) {
                    Ok(m) => m,
                    Err(e) => {
                        self.note = tr!("status.macro-not-loaded", "e" => &e.to_string());
                        return;
                    }
                };
                m.name = name.clone();
                if let Err(e) = store.save(&m) {
                    self.note = tr!("status.macro-not-saved", "e" => &e.to_string());
                    return;
                }
                let _ = store.remove(&old);
                if let Some(pane) = self.macro_recorded_panes.remove(&old) {
                    self.macro_recorded_panes.insert(name.clone(), pane);
                }
                self.macro_edit = None;
                self.close_modal();
                self.refresh_macros();
                self.note = tr!("status.macro-renamed", "name" => &name.to_string());
            }
            _ => {}
        }
    }

    /// The window's half of the macro name panel: the button was pressed.
    pub(crate) fn macro_dialog_button(&mut self, button: &str, values: Vec<(String, String)>) {
        match button {
            "cancel" => self.close_modal(),
            MACRO_RECORD_BUTTON => {
                let name = values
                    .iter()
                    .find(|(key, _)| key == MACRO_NAME_KEY)
                    .map(|(_, value)| value.trim().to_string())
                    .unwrap_or_default();
                if name.is_empty() {
                    self.note = tr!("status.macro-needs-name");
                    return;
                }
                if let Err(reason) = emuterra_session::macros::is_safe_name(&name) {
                    self.note = tr!("status.bad-file-name", "name" => &name.to_string(), "reason" => &reason.to_string());
                    return;
                }
                // A name that is **taken** is refused with the panel **open**,
                // for the reason every other form stays open: the person can
                // correct the name and press *Record* again. Nothing is
                // recorded under a name that is already there.
                if self.macro_name_is_taken(&name) {
                    self.note = tr!("status.macro-name-taken", "name" => &name);
                    return;
                }
                self.close_modal();
                self.start_recording(&name);
            }
            _ => {}
        }
    }
}
