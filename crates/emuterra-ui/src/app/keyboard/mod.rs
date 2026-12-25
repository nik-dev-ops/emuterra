use super::*;

/// What an owner did with a key press.
///
/// The press is a chain of owners, and each one answers with the same two
/// answers: the key was **taken** (and the window has nothing to do), or the
/// key was taken **and** the window has an action for it.
enum KeyOutcome {
    /// The owner took the key; nothing goes to the program.
    Taken,
    /// The owner took the key, and the window has an action for it.
    Action(Action),
}

impl KeyOutcome {
    /// An outcome that carries an action, and **nothing** when there is none.
    ///
    /// A `Write` is the program's, and a region that owns the keyboard does
    /// not let a byte through: the action is dropped and the key is taken.
    fn from_action(action: Action) -> Self {
        match action {
            Action::None | Action::Write(_) => KeyOutcome::Taken,
            action => KeyOutcome::Action(action),
        }
    }

    /// The action the window has for this press, if it has one.
    fn action(self) -> Option<Action> {
        match self {
            KeyOutcome::Taken => None,
            KeyOutcome::Action(action) => Some(action),
        }
    }
}

impl TerminalApp {
    /// One key press while the **tab strip** has the keyboard. Whether the strip
    /// wanted it.
    ///
    /// The four keys are [`tabs_key`]'s; `Delete` goes through
    /// [`Self::close_tab`] — the same door the cross and the middle click use — so a
    /// tab closed from the keyboard is closed exactly as one closed with the pointer,
    /// and Home is refused by the same rule.
    pub fn tabs_press(&mut self, key: Key) -> bool {
        // `Shift+F10` opens the **tab's menu** on the cursor's tab — the same chord the
        // tree uses for its row's menu, and the only way the broadcast's per-tab
        // selection is reachable without a pointer.
        if key.shift && !key.ctrl && !key.alt && key.code == KeyCode::F(10) {
            let tab = self.tab_cursor.unwrap_or(self.active_tab);
            if !self.open_tab_menu(tab) {
                self.note = tr!("status.home-no-menu");
            }
            self.request_redraw();
            return true;
        }
        // The shell selector and `+` are the two stops after the last tab.
        let count = self.tab_count();
        let plain = !key.ctrl && !key.alt;
        if plain && count > 0 {
            if self.tab_cursor == Some(count) {
                match key.code {
                    KeyCode::Enter | KeyCode::Char(' ') => {
                        self.local_shell_choice_open = true;
                        self.request_redraw();
                        return true;
                    }
                    KeyCode::Left => {
                        self.tab_cursor = Some(count - 1);
                        self.scroll_tab_into_view(count - 1);
                        self.request_redraw();
                        return true;
                    }
                    KeyCode::Right => {
                        self.tab_cursor = Some(count + 1);
                        self.request_redraw();
                        return true;
                    }
                    KeyCode::Delete => {
                        self.request_redraw();
                        return true;
                    }
                    _ => {}
                }
            } else if self.tab_cursor == Some(count + 1) {
                match key.code {
                    KeyCode::Enter | KeyCode::Char(' ') => {
                        self.open_selected_local_tab();
                        self.tab_cursor = Some(self.tab_count() + 1);
                        self.request_redraw();
                        return true;
                    }
                    KeyCode::Left => {
                        self.tab_cursor = Some(count);
                        self.request_redraw();
                        return true;
                    }
                    KeyCode::Right | KeyCode::Delete => {
                        self.request_redraw();
                        return true;
                    }
                    _ => {}
                }
            } else if key.code == KeyCode::Right && self.tab_cursor == Some(count - 1) {
                self.tab_cursor = Some(count);
                self.request_redraw();
                return true;
            }
        }
        let effect = tabs_key(self.tab_cursor, count, tabs_key_of(key));
        match effect {
            TabsKeyEffect::None => return false,
            TabsKeyEffect::Leave => {
                self.tab_cursor = None;
                self.focus = Focus::Terminal;
                self.note = tr!("status.keyboard-terminal");
            }
            TabsKeyEffect::Move(i) => {
                self.tab_cursor = Some(i);
                // The cursor is scrolled into view like the active tab, so `Right`
                // can walk onto a tab the strip had left past its edge.
                self.scroll_tab_into_view(i);
            }
            TabsKeyEffect::Activate(i) => {
                if !self.select_tab(i) {
                    // The map can only produce an index that names a tab; an index
                    // that does not is a window whose list and map disagree, and the
                    // honest answer is to stay where it is.
                    self.tab_cursor = Some(self.active_tab);
                }
            }
            TabsKeyEffect::Close(i) => {
                self.close_tab(i);
                // The cursor goes to the tab that took the closed one's place —
                // `close_tab` has already moved the active tab by that rule, so the
                // cursor reads the same answer rather than inventing a second one.
                let count = self.tab_count();
                self.tab_cursor = (count > 0).then(|| self.active_tab.min(count - 1));
            }
        }
        self.request_redraw();
        true
    }

    /// One key press while the **side tabs** or the **status strip** have the
    /// keyboard. Whether the region wanted it.
    ///
    /// Side tabs: `Up`/`Left` and `Down`/`Right` move the cursor (clamped), `Enter`
    /// selects the tab through [`Self::activate_side_tab`] — the door a click uses.
    /// `Tab` — and `Down` on a tab that shows a panel — go **into** the panel under
    /// the cursor. Status strip: read-only, so only `Escape` does anything.
    pub fn region_press(&mut self, key: Key) -> bool {
        if key.ctrl || key.alt {
            return false;
        }
        if key.code == KeyCode::Escape {
            self.focus = Focus::Terminal;
            self.note = tr!("status.keyboard-terminal").to_string();
            self.request_redraw();
            return true;
        }
        if self.focus == Focus::SideTabs {
            let last = chrome::SIDE_TABS.len() - 1;
            let cursor = chrome::SIDE_TABS[self.side_tab_cursor.min(last)];
            match key.code {
                KeyCode::Up | KeyCode::Left => {
                    self.side_tab_cursor = self.side_tab_cursor.saturating_sub(1);
                }
                KeyCode::Down => {
                    // `Down` goes **deeper**: a tab that shows a panel has one
                    // to go into, and the panel is where the person is going.
                    // A tab with no panel of its own moves the cursor, as it
                    // always did.
                    if !self.enter_side_panel(cursor) {
                        self.side_tab_cursor = (self.side_tab_cursor + 1).min(last);
                    }
                }
                KeyCode::Right => {
                    self.side_tab_cursor = (self.side_tab_cursor + 1).min(last);
                }
                KeyCode::Tab => {
                    // `Tab` enters the panel under the cursor — the same door
                    // `Down` is, for a person whose hands are on the tab key.
                    if !self.enter_side_panel(cursor) {
                        self.note = tr!("status.no-panel-here").to_string();
                    }
                }
                KeyCode::Enter | KeyCode::Char(' ') => {
                    self.activate_side_tab(cursor);
                }
                _ => {}
            }
        }
        // The **status strip** has the keyboard: `Enter` opens the **details**
        // — the whole text of the notes the strip has said. It is the one key
        // the strip takes, and it takes it only when there is something to
        // read.
        if self.focus == Focus::Status
            && matches!(key.code, KeyCode::Enter | KeyCode::Char(' '))
            && self.has_status_details()
        {
            self.open_status_details();
        }
        self.request_redraw();
        true
    }
}
impl TerminalApp {
    /// A key **press from the window**: what it means, and the frame its result
    /// needs.
    ///
    /// ## Why the frame is asked for here, in the same function as the press
    ///
    /// The redraw is **damage-gated** (`about_to_wait` asks for a frame only
    /// when something has to be drawn), and a key that edits the **window's**
    /// state — the quick-connect row, a panel's input — changes no terminal
    /// grid, so nothing else would ask for a frame. Before that gate every tick
    /// drew, which is why the defect was invisible; after it, the field showed
    /// nothing until the status clock's second or a program's output damaged
    /// the window, and the terminal — whose output damages the grid — kept
    /// working. *"every text field freezes while typing (the terminal is
    /// fine)"*.
    ///
    /// The two are one function so a test can drive exactly what a
    /// `KeyboardInput` event drives: an event handler line is not reachable
    /// without a display server and an `ActiveEventLoop`, and the mutation
    /// "the request is never made" has to be a mutation a test can see.
    ///
    /// A keypress is **input**: the gate exists to stop drawing with no input
    /// at all, not to make a field wait for a clock.
    pub fn window_press(&mut self, key: Key) -> Option<Action> {
        let action = self.press(key);
        self.request_redraw();
        action
    }

    /// A **left press from the window**: the click's own answer, and the frame
    /// its result needs.
    ///
    /// The mouse half of [`Self::window_press`], and for the same reason: a
    /// click that **focuses a field** changes the window's own state (the
    /// caret, the field's plate), and the damage-gated tick would not draw it.
    /// The click that opens a panel happened to ask through the panel's own
    /// damage, so the gap was not visible there — the keyboard's was, because
    /// a field edit damages nothing else.
    ///
    /// One door for both, so the mouse's ask is counted by
    /// [`Self::redraw_requests`] too and a test can see it.
    pub fn window_click(&mut self, at: (f32, f32)) -> chrome::Hit {
        let hit = self.press_in_terminal(at);
        self.request_redraw();
        hit
    }

    /// The chord state machine for one press. `Some` means the press is **consumed** (a
    /// chord ran, or a prefix is now pending: `Some(Action::None)`); `None` means handle it
    /// as an ordinary key.
    pub(crate) fn chord_step(&mut self, key: Key, now: std::time::Instant) -> Option<Action> {
        self.expire_chord(now);
        if let Some((first, _)) = self.chord_pending.take() {
            if let Some(action) = self.bindings.resolve_chord(&first, &key) {
                return Some(action);
            }
        }
        if self.bindings.is_chord_prefix(&key) {
            let wait = self
                .settings
                .int_or_default("keyboard.chord_timeout_ms")
                .max(0) as u64;
            self.chord_pending = Some((key, now + std::time::Duration::from_millis(wait)));
            return Some(Action::None);
        }
        None
    }

    /// Drops a pending chord prefix whose time is up. The tick calls this, and so does every
    /// press; `now` is passed in so a test needs no sleep.
    pub fn expire_chord(&mut self, now: std::time::Instant) {
        if self
            .chord_pending
            .is_some_and(|(_, deadline)| now >= deadline)
        {
            self.chord_pending = None;
        }
    }

    /// Whether a chord's first press is waiting for its second.
    pub fn chord_is_pending(&self) -> bool {
        self.chord_pending.is_some()
    }

    /// The **window-global allowlist** for a focused field or browser.
    ///
    /// Those two are the whole list — a person must be able to quit from any
    /// state — and everything else (Select All, Copy, Search, prompt jumps,
    /// `Write`) belongs to whatever the field covers and must not fire behind
    /// it.
    pub(crate) fn field_global_action(&self, key: &Key) -> Option<Action> {
        if self.bindings.quit.matches(key) {
            return Some(Action::Quit);
        }
        if self.bindings.help.matches(key) {
            return Some(Action::ShowHelp);
        }
        None
    }

    /// A key **press**: what it means, or `None` when it went to the quick-connect row.
    ///
    /// ## Why the event handler is not allowed to do this itself
    ///
    /// Because the input→pixel mark has to be taken **here**, before anything decides what
    /// the key means, and a line inside `window_event` is not reachable by a test without a
    /// display server and an `ActiveEventLoop`.
    ///
    /// So the whole of a keypress is this function: it takes the mark, it asks the
    /// quick-connect row first, it asks `action_for`, and it returns the answer. The event
    /// handler does the window bookkeeping and nothing else.
    pub fn press(&mut self, key: Key) -> Option<Action> {
        self.press_at(key, std::time::Instant::now())
    }

    /// [`Self::press`] with the instant the press happened at, so the chord's timeout is
    /// testable without sleeping.
    pub fn press_at(&mut self, key: Key, now: std::time::Instant) -> Option<Action> {
        // A keystroke restarts the caret's blink, so it is lit for a whole period
        // and a person typing never watches it go dark. **Before** anything
        // decides what the key means, so a key the quick-connect row swallows
        // counts too — it is still input, and the shell did not see it.
        self.note_input_at(now);
        self.perf.mark_input(now);
        // `Esc` ends a **drag of a tree row** and writes nothing.
        if key.code == KeyCode::Escape && self.cancel_tree_drag() {
            return None;
        }
        if self.local_shell_choice_open {
            self.local_shell_choice_press(key);
            return None;
        }
        // A **field** owns every key while it has the keyboard.
        if let Some(outcome) = self.field_press(key) {
            return outcome.action();
        }
        // The **Files tab**'s own keys: `sftp.copy_key` and `sftp.move_key`.
        // Before the panel's own keys, for the reason the quick-connect row
        // is first: while the browser has the keyboard, nothing else may have
        // it.
        if self.files_press(key) {
            return None;
        }
        // The settings-input plan **T6**: the **Settings page's** armed shortcut
        // capture owns the keyboard while it listens — asked beside the panel's
        // capture and for the same reason: **before** the window-global
        // allowlist, before the field's own keys and its chords, before the
        // Settings page's handler, `action_for` and the shell. A press that is
        // being recorded must not quit the window (`Ctrl+Q`), open Help (`F1`),
        // paste (`Ctrl+V`) or type a `Q` into the draft (`Ctrl+Shift+Q`) — and
        // it is consumed, so it never reaches the shell behind the page.
        if self.settings_capture_press(key) {
            return None;
        }
        // The **keybindings panel's** recording owns the keyboard while it
        // waits — **before** the panel's own keys, and for the reason the
        // quick-connect row is first: a press that is being recorded must
        // not be answered by the panel (nor reach the shell behind it), and
        // a recording that let `Ctrl+Q` through would quit the window while
        // the person was binding a key.
        if self.keybindings_record_press(key) {
            return None;
        }
        // The **panel** that owns the keyboard, and the form page's allowlist.
        if let Some(outcome) = self.modal_press_outcome(key) {
            return outcome.action();
        }
        // **Copy mode owns every key** while it is on.
        //
        // **After** the search field and **before** everything else, for the
        // reason the quick-connect row is first: a field that has the
        // keyboard owns every key — and the copy mode's own search (`/`) is
        // that field, so the needle is typed there and not in the mode.
        //
        // The key is **consumed** and nothing is sent to the program: the
        // mode is the **window's** own, so the program's keyboard mode was
        // never changed and there is nothing to give back.
        if self.copy_mode.is_some() {
            self.copy_mode_press(key);
            return None;
        }
        // The **pages** that own the keyboard while their tab is shown.
        if let Some(outcome) = self.page_press(key) {
            return outcome.action();
        }
        // The **notices**: the notice's own **dismissal key**.
        if self.notice_press(key) {
            return None;
        }
        // `Alt` + the menu's letter opens that menu, and the press is the
        // **window's** — it never becomes a `Write`, so the shell does not also
        // receive `ESC` + the letter. It is checked **after** the fields and the
        // modal above, because a focused field owns every key (the rule `press`'s
        // own docs give), and **before** the tab strip and `action_for`: the
        // strip owns four keys and not a letter, and `Alt+letter` is otherwise a
        // program's key with the menu bar unreachable from a plain terminal
        // focus.
        if let Some(label) = mnemonic_menu_for(&key) {
            self.open_menu_bar_from_keyboard_at(label);
            return None;
        }
        // The **regions** that own the keyboard: the side tabs, the status
        // strip, the side panel and the tab strip.
        if let Some(outcome) = self.region_press_outcome(key) {
            return outcome.action();
        }
        // `Esc` gives the **selection** up.
        //
        // The key still reaches the program: `Esc` is a program's key too
        // (`vi` leaves its insert mode with it), and a window that swallowed
        // it to clear a selection would break every full-screen program.
        // So the selection goes and the key goes.
        if key.code == emuterra_termcore::KeyCode::Escape {
            self.selection = None;
            self.selection_pane = None;
        }
        // The tree's own menu, from the keyboard: `Shift+F10` on the selected
        // row.
        if self.tree_menu_key(key) {
            return None;
        }
        // `Esc` stops broadcast, and **before** the tree's keys for the reason
        // `stop_broadcast_press` gives — a mode that changes where every keystroke
        // goes must not have its way out behind another consumer of the same key. It
        // is **after** the three fields above, because a field that has the keyboard
        // owns every key, `Esc` included: a person closing the scrollback search must
        // not turn broadcast off instead.
        if self.stop_broadcast_press(key) {
            return None;
        }
        // MultiExec treats the terminal as the keyboard's owner.
        if let Some(outcome) = self.multi_exec_press(key) {
            return outcome.action();
        }
        // The tree's four keys, and only while a row is selected.
        if self.tree_press(key) {
            return None;
        }
        // A **placeholder** pane — a restored host that is not connected — takes
        // `Enter` for itself. The key that would have been a shell's `Enter` asks
        // for the connect instead, and it is **before** the bindings for the
        // reason the tree's keys are: `Enter` is a shell key everywhere else, and
        // a check placed after them would never be reached.
        if self.placeholder_press(key) {
            return None;
        }
        // A **serial device** that went away: `R`, `Enter` or `Space` opens
        // the port again (QA5C). It is **before** the bindings for the reason
        // the placeholder's own check is: `Enter` is a shell key everywhere
        // else.
        if self.serial_reconnect_press(key) {
            return None;
        }
        // `Enter` is a shell key by default, so a check placed after
        // `action_for` would never be reached. The check before **that** is the
        // focus, because `Enter` with no image focused must still be `CR`.
        if crate::image_actions::enter_opens(self.focused_image, &self.image_config)
            && image_actions_key(&key)
        {
            return Some(Action::ImageActions);
        }
        // `Shift+End`, **before** the bindings and for the reason the check above
        // gives. `End` is a shell key; this one is not — it is the window saying "there
        // is output below, take me to it", which is the same act as clicking the pill
        // the scrollbar draws when it has output to announce.
        //
        // It is `&key` twice on purpose: `key` is `Copy`, so nothing is lost by the
        // borrow, and re-constructing a `Key` here would be a second place that decides
        // what a `Key` is.
        if jump_to_bottom_key(&key) {
            return Some(Action::JumpToBottom);
        }
        if let Some(step) = scroll_history_key(&key) {
            return Some(Action::ScrollHistory(step));
        }
        // The **copy-mode chord**, and **before** the shell gets the key.
        //
        // It is **not** in [`action_for`], because the mode is honoured only
        // when `terminal.copy_mode_keys` is `true` and that switch is a
        // **flag** and not a chord: with it off, the chord belongs to the
        // program again and it reaches the shell as it always did.
        if self.copy_mode_enabled && self.bindings.copy_mode.matches(&key) {
            return Some(Action::CopyMode);
        }
        // The **four** keys of the prompts, and the rule that is the whole of them — **the
        // key is taken only when it has something to do**.
        //
        // It is **here** and not in [`action_for`] because the decision needs
        // the **grid**: how many prompts there are, where the view is, and
        // whether the program is on the alternate screen. `action_for` knows
        // the key and nothing else, and a key it cannot answer for has to
        // **fall through** to the program's own bytes — which is what happens
        // when one of the checks below says "not mine".
        //
        // The four are checked **after** the window's own bindings, for the
        // reason those are checked first: `Ctrl+Q` is the way out of the
        // window, and a person who moved *Mark Prompt* onto it must not lose
        // the way out. The window's own bindings are the **stronger** promise.
        //
        // The four are checked **in the menu's order**, and the two jumps are checked
        // together because they are one rule. Two-step chords. A pending prefix is resolved
        // by this press: a chord it completes runs its action; anything else clears the
        // prefix and the press is handled **as itself**, below. A press that is the first
        // step of a chord is swallowed and shown on the status strip.
        if let Some(action) = self.chord_step(key, now) {
            return match action {
                Action::None => None,
                action => Some(action),
            };
        }
        // The window's own bindings, and the **prompt keys** that only fire
        // when they have something to do.
        self.binding_action(key)
    }

    /// The local shell choice's own keys, while the list is open.
    ///
    /// The list is a popup of the tab strip's new-tab action, and while it is
    /// open it owns the arrow keys and `Enter` — and nothing else is asked.
    fn local_shell_choice_press(&mut self, key: Key) {
        match key.code {
            KeyCode::Escape => self.local_shell_choice_open = false,
            KeyCode::Up | KeyCode::Left => {
                self.local_shell_choice_selected =
                    self.local_shell_choice_selected.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Right => {
                self.local_shell_choice_selected = (self.local_shell_choice_selected + 1)
                    .min(self.local_shell_choices.len().saturating_sub(1));
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                self.local_shell_choice_open = false;
            }
            _ => {}
        }
        self.request_redraw();
    }

    /// The **fields** that own every key while they have the keyboard.
    ///
    /// ## A field or the browser owns **every** key
    ///
    /// The rule: while a text field has the keyboard the
    /// field gets every key, and the terminal gets a key only when the
    /// terminal has been clicked. `Ctrl+A` in quick connect used to be
    /// classified as "not the row's" and encoded into the shell as `^A`,
    /// which is the defect this order closes.
    ///
    /// The **only** exceptions are the window-global allowlist — the way out
    /// and the help panel — because a person must be able to close the window
    /// from any state. Nothing that belongs to the pane (Select All, Copy,
    /// Search, prompt jumps, `Write`) may fire while a field is focused.
    fn field_press(&mut self, key: Key) -> Option<KeyOutcome> {
        if matches!(self.focus, Focus::Search | Focus::Filter) || self.sftp_pane_has_keyboard() {
            if let Some(action) = self.field_global_action(&key) {
                return Some(KeyOutcome::Action(action));
            }
        }
        // The **sidebar's filter**: it is a field, and it owns **every**
        // key while it has the keyboard — a letter typed into the filter
        // must not reach the shell behind it.
        if self.focus == Focus::Filter {
            self.filter_press(key);
            return Some(KeyOutcome::Taken);
        }
        // The **SFTP pane**'s own keys. While it has the keyboard **no**
        // key reaches the program: a `Backspace` meant for the browser must
        // not delete a character in the shell behind it.
        if self.sftp_pane_has_keyboard() {
            self.sftp_pane_press(key);
            return Some(KeyOutcome::Taken);
        }
        // A field that has the keyboard owns every key; the search that also
        // selected a tree row would make `Enter` open a session instead of
        // finding the next match.
        if self.focus == Focus::Search {
            self.search_press(key);
            return Some(KeyOutcome::Taken);
        }
        None
    }

    /// The **panel** that owns the keyboard, and the form page's allowlist.
    ///
    /// A panel with an input is a field too — but the panel is more than its
    /// field (lists, selects and buttons live in the same panel), so it keeps
    /// its own handler; the allowlist is checked here, before the panel's
    /// handler, so `Ctrl+Q` still closes the window from a dialog.
    ///
    /// The **form page** has the same allowlist — the way out and the help
    /// panel — because a page's field is a field, and a window that swallowed
    /// `Ctrl+Q` while a person typed a host name would be a window they could
    /// not leave.
    fn modal_press_outcome(&mut self, key: Key) -> Option<KeyOutcome> {
        if self.focus == Focus::Modal {
            if self.macro_steps_record_press(key) {
                return Some(KeyOutcome::Taken);
            }
            if key.code == KeyCode::F(1) && !key.ctrl && !key.alt && !key.shift {
                self.modal_press(key);
                return Some(KeyOutcome::Taken);
            }
            if let Some(action) = self.field_global_action(&key) {
                return Some(KeyOutcome::Action(action));
            }
        }
        if self.focus == Focus::Form {
            if let Some(action) = self.field_global_action(&key) {
                return Some(KeyOutcome::Action(action));
            }
        }
        if self.modal_press(key) {
            // The close question's *Close* — **this** window goes, and the
            // program's other windows stay.
            if self.close_confirmed {
                self.close_confirmed = false;
                if self.close_scope == CloseScope::Quit {
                    self.quit_confirmed = true;
                    return Some(KeyOutcome::Action(Action::Quit));
                }
                return Some(KeyOutcome::Action(Action::CloseWindow));
            }
            return Some(KeyOutcome::Taken);
        }
        None
    }

    /// The **pages** that own the keyboard while their tab is shown.
    ///
    /// The **Settings page** has the keyboard while its tab is shown, and it takes
    /// only the keys its focused control needs. Everything the page does not take
    /// goes on: to the window's bindings and to the shell behind the page, so a
    /// person reading the page can still type a command and `Ctrl+Tab` still
    /// leaves.
    ///
    /// A **field** — the search's caret or a row's open edit — owns every key, the
    /// rule the quick-connect row and the scrollback search have had since L9, so
    /// the two window-global keys are checked **before** it: a person must be able
    /// to quit or open Help from any state.
    fn page_press(&mut self, key: Key) -> Option<KeyOutcome> {
        if self.focus == Focus::Settings {
            // The **colour sheet** (settings-input plan **T4**) is the page's
            // topmost popup and it owns the keyboard while it is open: `Esc`
            // closes it, `Enter` presses **OK**, the arrows drive the hue band
            // and the square, and the hex field takes every printable key.
            // Asked **before** the page's own keys, for the reason the shortcut
            // capture is asked first: a key that is being spent on the sheet
            // must not reach the page behind it — nor the window's own chords.
            if self.settings_page.colour.is_some() {
                if let Some(action) = self.field_global_action(&key) {
                    return Some(KeyOutcome::Action(action));
                }
                if self.settings_colour_press(key) {
                    return Some(KeyOutcome::Taken);
                }
            }
            let editing = self.settings_page.edit.is_some();
            if editing || self.settings_page.focus == crate::settings_page::PageFocus::Search {
                if let Some(action) = self.field_global_action(&key) {
                    return Some(KeyOutcome::Action(action));
                }
            }
            // `Ctrl+A` (and copy, cut, paste) belong to a text field that
            // has the caret — the page's row edit and its search. `page_key` passes
            // every modified key on, so the chord is answered here, before it.
            if editing || self.settings_page.focus == crate::settings_page::PageFocus::Search {
                if let Some(chord) = field_chord(key) {
                    let clipboard = &mut self.clipboard;
                    let page = &mut self.settings_page;
                    let field = match page.edit.as_mut() {
                        Some(edit) => &mut edit.field,
                        None => &mut page.search,
                    };
                    let note = apply_field_chord(field, chord, clipboard.as_mut());
                    if let Some(note) = note.note {
                        self.note = note;
                    }
                    self.request_redraw();
                    return Some(KeyOutcome::Taken);
                }
            }
            if self.settings_page_press(key) {
                return Some(KeyOutcome::Taken);
            }
        }
        // The **Help page** has the keyboard while its tab is shown, and it
        // takes only the keys its focused region needs — the same rule as the
        // Settings page's. Every other key goes on to the shell behind the
        // page, which is still running.
        if self.focus == Focus::Help {
            if self.help_page.focus() == crate::help_page::HelpRegion::Search {
                // A **field** owns every key, so the two window-global keys are
                // checked **before** the page's own: a person must be able to
                // quit or open the Help page from any state.
                if let Some(action) = self.field_global_action(&key) {
                    return Some(KeyOutcome::Action(action));
                }
            }
            if self.help_page_press(key) {
                return Some(KeyOutcome::Taken);
            }
        }
        // The **Diagnostics page** has the keyboard while its tab is shown, and
        // it takes only the keys its focused region needs — the same rule as
        // the Settings page's and the Help page's. Every other key goes on to
        // the shell behind the page, which is still running.
        if self.focus == Focus::Diagnostics && self.diagnostics_page_press(key) {
            return Some(KeyOutcome::Taken);
        }
        // The **Commands page** has the keyboard while its tab is shown, and
        // it takes only the keys its focused region needs — the same rule as
        // the Settings page's, the Help page's and the Diagnostics page's.
        // Every other key goes on to the shell behind the page, which is
        // still running.
        if self.focus == Focus::Commands && self.commands_page_press(key) {
            return Some(KeyOutcome::Taken);
        }
        // The **form page** has the keyboard while its tab is shown, and it
        // takes only the keys its focused row needs. Every other key goes on
        // to the shell behind the page, which is still running.
        //
        // And `Esc` gives the keyboard **back** instead of closing the page.
        if self.focus == Focus::Form && self.form_page_press(key) {
            return Some(KeyOutcome::Taken);
        }
        // The **Hosts page** has the keyboard while its tab is shown, and
        // it takes only the keys its focused region needs. Every other key
        // goes on to the shell behind the page, which is still running.
        if self.focus == Focus::Hosts && self.hosts_page_press(key) {
            return Some(KeyOutcome::Taken);
        }
        // The **Keybindings page** has the keyboard while its tab is shown,
        // and it takes only the keys its focused region needs.
        if self.focus == Focus::Keybindings && self.keybindings_page_press(key) {
            return Some(KeyOutcome::Taken);
        }
        None
    }

    /// The **notices**: the notice's own **dismissal key**.
    ///
    /// The dismissal key is the only key a fact takes, and every other key
    /// goes on to the shell behind it.
    ///
    /// **After the pages**, because a focused field owns every key — the
    /// search field's `Esc` leaves the field, and it is not the notice's to
    /// take.
    fn notice_press(&mut self, key: Key) -> bool {
        if self.notices.is_empty() {
            return false;
        }
        if key.ctrl
            && matches!(key.code, emuterra_termcore::KeyCode::Char('z' | 'Z'))
            && self
                .notices()
                .first()
                .is_some_and(|notice| notice.kind == crate::notice::NoticeKind::UndoDelete)
        {
            self.undo_last_delete();
            return true;
        }
        if let crate::notice::NoticeKey::Dismiss = crate::notice::notice_key(true, &key) {
            self.dismiss_notice(0);
            return true;
        }
        false
    }

    /// The **regions** that own the keyboard: the side tabs, the status strip,
    /// the side panel and the tab strip.
    ///
    /// While the **tab strip** has the keyboard, its four keys act and **nothing
    /// reaches the program** — the strip is not a field a byte may fall through.
    /// The window's own bindings still fire (a person must be able to quit from
    /// any state), and are checked through `action_for`; a `Write` is swallowed
    /// here rather than encoded.
    ///
    /// The **side tabs** and the **status strip** are regions too.
    /// Neither lets a byte through to the program.
    ///
    /// The **side panel** under a side tab is a region too. Its own keys act
    /// and **nothing reaches the program** — the panel is not a field a byte may
    /// fall through, and an `e` typed while a person was looking at the tunnels
    /// would start a tunnel nobody asked for. The window's own bindings still
    /// fire (a person must be able to quit from any state).
    fn region_press_outcome(&mut self, key: Key) -> Option<KeyOutcome> {
        if matches!(self.focus, Focus::SideTabs | Focus::Status) {
            if self.region_press(key) {
                return Some(KeyOutcome::Taken);
            }
            return Some(KeyOutcome::from_action(action_for(key, &self.bindings)));
        }
        if self.focus == Focus::Panel {
            if self.panel_press(key) {
                return Some(KeyOutcome::Taken);
            }
            return Some(KeyOutcome::from_action(action_for(key, &self.bindings)));
        }
        if self.focus == Focus::Tabs {
            if self.tabs_press(key) {
                return Some(KeyOutcome::Taken);
            }
            // The bindings' own actions are the window's, and they are answered.
            // A `Write` is the program's, and the program is **not** behind this
            // keyboard: the strip is.
            return Some(KeyOutcome::from_action(action_for(key, &self.bindings)));
        }
        None
    }

    /// MultiExec's own keys, while the grid owns the keyboard.
    ///
    /// MultiExec treats the terminal as the keyboard's owner. Window bindings
    /// such as F1 or the prompt keys must not steal terminal input here: only
    /// MultiExec's own broadcast/exit controls and the documented clipboard
    /// shortcuts stay local.
    fn multi_exec_press(&mut self, key: Key) -> Option<KeyOutcome> {
        if !self.multi_exec() {
            return None;
        }
        // Two keys stay the window's whatever the grid is doing — the menu
        // bar's key (`Ctrl+F10`), so the *View → Multi-execution mode* row is
        // reachable without the mouse, and `Esc`, which leaves the mode.
        //
        // `Esc` only reaches here once the broadcast is already off:
        // `stop_broadcast_press` consumes the first `Esc` to stop the sending,
        // so the sequence is the terminal idiom — `Esc` stops broadcasting,
        // `Esc` again leaves the grid. It was already not the shell's key here
        // (the arm swallowed it), so this gives the swallow a meaning instead
        // of taking one away.
        if key.code == KeyCode::Escape && !key.ctrl && !key.alt && !key.shift {
            return Some(KeyOutcome::Action(Action::ExitMultiExec));
        }
        if self.bindings.menu_bar.matches(&key) {
            return Some(KeyOutcome::Action(Action::OpenMenuBar));
        }
        if self.bindings.broadcast.matches(&key) {
            return Some(KeyOutcome::Action(Action::ToggleBroadcast));
        }
        if self.bindings.paste.matches(&key)
            || (key.code == KeyCode::Insert && key.shift && !key.ctrl && !key.alt)
        {
            return Some(KeyOutcome::Action(Action::Paste));
        }
        if self.bindings.copy.matches(&key) {
            return Some(KeyOutcome::Action(Action::Copy));
        }
        let application_cursor = self
            .active_pane()
            .is_some_and(|pane| pane.session.terminal().grid().modes().cursor_keys);
        match emuterra_termcore::encode_with_cursor_mode(key, application_cursor) {
            Some(bytes) => Some(KeyOutcome::Action(Action::Write(bytes))),
            None => Some(KeyOutcome::Taken),
        }
    }

    /// The window's own bindings, and the **prompt keys** that only fire when
    /// they have something to do.
    ///
    /// The **four** keys of the prompts, and the rule that is the whole of them
    /// — **the key is taken only when it has something to do**.
    ///
    /// It is **here** and not in [`action_for`] because the decision needs the
    /// **grid**: how many prompts there are, where the view is, and whether the
    /// program is on the alternate screen. `action_for` knows the key and
    /// nothing else, and a key it cannot answer for has to **fall through** to
    /// the program's own bytes — which is what happens when one of the checks
    /// below says "not mine".
    ///
    /// The four are checked **after** the window's own bindings, for the reason
    /// those are checked first: `Ctrl+Q` is the way out of the window, and a
    /// person who moved *Mark Prompt* onto it must not lose the way out. The
    /// window's own bindings are the **stronger** promise.
    ///
    /// The four are checked **in the menu's order**, and the two jumps are
    /// checked together because they are one rule.
    fn binding_action(&mut self, key: Key) -> Option<Action> {
        let mut action = action_for(key, &self.bindings);
        if let Action::Write(_) = action {
            if let Some(pane) = self.active_pane() {
                if let Some(bytes) = emuterra_termcore::encode_with_cursor_mode(
                    key,
                    pane.session.terminal().grid().modes().cursor_keys,
                ) {
                    action = Action::Write(bytes);
                }
            }
        }
        match action {
            // The window's own binding answered: it wins, and the prompt keys
            // are not even asked.
            Action::None => None,
            Action::Write(_) => {
                if self.bindings.mark_prompt.matches(&key) {
                    // The mark is **always** the window's: it writes nothing
                    // into the program's output, so there is nothing for the
                    // program to be robbed of.
                    return Some(Action::MarkPrompt);
                }
                if self.bindings.prev_prompt.matches(&key) && self.prompt_key_is_taken(true) {
                    return Some(Action::PrevPrompt);
                }
                if self.bindings.next_prompt.matches(&key) && self.prompt_key_is_taken(false) {
                    return Some(Action::NextPrompt);
                }
                if self.bindings.rerun.matches(&key) && self.rerun_key_is_taken() {
                    return Some(Action::Rerun);
                }
                Some(action)
            }
            action => Some(action),
        }
    }

    /// Carries out an action that `press` produced.
    ///
    /// Separate from [`TerminalApp::press`] so that the **decision** and the **window
    /// bookkeeping** are two functions, and a test can exercise the first without a window.
    ///
    /// Everything but the **ending** is [`Self::apply`], and that is what makes "a
    /// keystroke on the Home tab reaches no shell" a test at all: an
    /// `ActiveEventLoop` cannot be built without a display server, so before this split
    /// the one property in the window that only the Home tab could have was the one
    /// property no test could reach.
    ///
    /// ## Why the answer is returned and not acted upon
    ///
    /// Because the window is **not** the handler any more: `windows.rs` is, and it is the
    /// router that owns the loop. So the window says *what happened* — the action ended the
    /// window, or the program — and the router decides what that means for the loop.
    pub fn act(&mut self, action: Action) -> bool {
        self.apply(action)
    }

    /// Everything an action does **except** ending the event loop, and whether it did.
    ///
    /// `bool` rather than nothing, so a caller — [`Self::act`] or a test — can ask
    /// whether the window is finished without reading any field. `Quit` and a
    /// `CloseTab` that took the last pane are the two answers, and both also drop the
    /// window and the panes, which is what the old inline body did.
    pub fn apply(&mut self, action: Action) -> bool {
        // **Here and not in `press`**, which is where the plan put it. `press` is the
        // *decision* (it is what takes the input→pixel mark, before anything decides what a
        // key means) and `apply` is the *effect*, and the view belongs with the effect: a
        // caller that calls `apply` directly — a paste from the context menu, a test — gets
        // the same rule as the keyboard. `key_returns_home` is what decides, and it is a free
        // function, so the rule is still a thing a test can ask without a window.
        if key_returns_home(&action, self.scroll_on_keystroke) {
            self.return_view_home();
        }
        match action {
            Action::Quit => self.apply_quit(),
            // The menu is **not** painted yet — `image_actions.rs` is the
            // decisions and the painting is the next slice, and saying so in
            // the status strip is better than a key that appears to do nothing.
            Action::ImageActions => {
                self.note = self.image_actions_note();
                false
            }
            Action::Write(bytes) => self.apply_write(&bytes),
            Action::CloseTab => self.apply_close_tab(),
            Action::ToggleOverlay => {
                self.toggle_overlay();
                false
            }
            // `Ctrl+plus` / `Ctrl+minus` / `Ctrl+0`, through the same two `zoom_by` / `zoom_ui_by`
            // paths `Ctrl+wheel` uses. The **target** is the band the pointer is over: the
            // terminal's font size, or the whole interface's scale. The size is **recorded** here
            // and applied in `tick`, because the atlas needs the GPU — so the frame after the
            // keystroke is already at the new size, and a keystroke does not have to wait for a
            // redraw request to arrive before it takes effect.
            //
            // `apply`'s answer is "the window is finished", and this arm used to return `zoom_by`'s
            // own answer — `true` meaning *redraw me*. The router read it as *close this window*,
            // so `Ctrl+plus` closed the program on the spot, with no message and exit code 0. A
            // zoom never ends a window; the answer here is always `false`.
            //
            // **The chords always zoom the terminal's font**, whatever was clicked last: Help says
            // `Ctrl+=` / `Ctrl+-` / `Ctrl+0` change the terminal font, and a chord that scaled the
            // whole interface after a click on the toolbar turned its icons into letters. The
            // interface's scale is `ui.ui_scale` (Settings → Appearance); `Ctrl`+wheel keeps
            // following the last click.
            Action::Zoom(zoom) => {
                self.zoom_by(zoom);
                false
            }
            Action::ToggleFilter => {
                // It does **not** collapse: one key with two opposite meanings depending
                // on state is a key a person presses twice to find out which one they got.
                //
                // The search is closed **first**, for the reason the quick-connect row
                // and the search row are first in `press`: two open fields with one
                // keyboard is a window where the next keystroke goes somewhere the person
                // did not choose. Its note is replaced by the filter's own below, which
                // is the one the key is about.
                if self.sidebar_is_collapsed() {
                    self.toggle_sidebar();
                    // The expand's own note is about the sidebar; the filter is what this
                    // key means, so it gets the last word.
                    self.toggle_filter();
                } else {
                    self.toggle_filter();
                }
                false
            }
            // **The same call a keystroke that reaches the shell makes**
            // (`return_view_home` above), so the pill and `Shift+End` cannot
            // disagree about what "go home" is — and `false` because going home is
            // never the end of the window.
            Action::JumpToBottom => {
                self.return_view_home();
                false
            }
            Action::ScrollHistory(step) => {
                let page = self.page_rows() as i64;
                match step {
                    s if s < 0 => self.scroll_scrollback(page),
                    0 => self.scroll_scrollback(i64::MAX / 2),
                    _ => self.scroll_scrollback(-page),
                };
                self.request_redraw();
                false
            }
            // The copy mode. `false`, because entering a mode is never the
            // end of the window — and the mode is left with `q` or `Esc`,
            // which are **its** keys and not the window's.
            Action::CopyMode => {
                self.enter_copy_mode();
                false
            }
            // The four keys of the prompts. `false` for all four, because
            // none of them ends the window.
            Action::PrevPrompt => {
                self.jump_to_prompt(true);
                false
            }
            Action::NextPrompt => {
                self.jump_to_prompt(false);
                false
            }
            Action::Rerun => {
                self.rerun_last_command();
                false
            }
            Action::MarkPrompt => {
                self.mark_the_prompt();
                false
            }
            // `false`, because opening a search is never the end of the window — and
            // the toggle means the **same chord** closes it, so a second press does not
            // leave the window in a state the first one left it in.
            Action::FindInScrollback => {
                self.toggle_search();
                false
            }
            // `false`, because opening a panel is never the end of the window — and the
            // toggle means the same key closes it, so a second press does not leave the
            // window in a state the first one left it in.
            Action::ShowHelp => {
                self.show_help();
                false
            }
            // The menu bar's keyboard door. `false` because opening a menu is not
            // the end of the window, and a menu with no enabled row has already
            // said so in the status strip.
            Action::OpenMenuBar => {
                self.open_menu_bar_from_keyboard();
                false
            }
            // The region cycle. `false` for the reason the menu bar's arm gives; a
            // panel that keeps the keyboard has already said so.
            Action::FocusRegion(step) => {
                self.focus_region(step);
                false
            }
            // `false` because a refused cut is an outcome, not the end of the window,
            // and `split_pane` has already said why in the status strip.
            Action::SplitPane(axis) => {
                self.split_pane(axis);
                false
            }
            // The **panes'** focus cycle and the panes' swap — through the
            // **same** functions the menu and the tree answer, so the key and
            // the tree cannot disagree about which pane is next.
            //
            // `false` because moving the focus is never the end of the window.
            Action::NextPane => {
                self.next_pane();
                false
            }
            Action::PrevPane => {
                self.prev_pane();
                false
            }
            Action::SwapPane(forward) => {
                self.swap_pane(forward);
                false
            }
            // The **detach**. The window asks for it and the router carries
            // it out, so the arm says "asked" and not "done": the pane is
            // still here until the router has moved it.
            //
            // `false` because a detach is never the end of the window — the
            // pane that was left behind is still there.
            Action::Detach => {
                self.detach_focused_pane();
                false
            }
            // The **confirm panel's** *Close*: this window goes and the
            // program's other windows stay.
            Action::CloseWindow => self.apply_close_window(),
            // The **quad** has **no chord**, so this arm is reached by the
            // *View* menu's row and by the CLI's `--layout quad` — never by a
            // key.
            Action::Quad => {
                self.split_into_four();
                false
            }
            // One chord, both directions, and `false` because a mode is not the end
            // of the window.
            Action::ToggleBroadcast => {
                self.toggle_broadcast();
                false
            }
            // Through the **same** `close_tiles` the tile's mouse exit and the *View*
            // row call, so leaving by `Esc` and leaving by the button cannot differ —
            // `false` because closing the grid is never the end of the window.
            Action::ExitMultiExec => {
                self.close_tiles();
                false
            }
            // The sidebar's toggle, through the **same** `toggle_sidebar` the double
            // click on the edge and *View → Show sidebar* call — so "collapsed" is
            // one rule in one place (`crate::splitter::toggle_collapse`).
            Action::ToggleSidebar => {
                self.toggle_sidebar();
                false
            }
            // The **parallel dialog**, through the **same**
            // `open_parallel_dialog` the *Tools → Run on many hosts…* row
            // calls — so the key and the row cannot open different panels.
            Action::OpenParallel => {
                self.open_parallel_dialog();
                false
            }
            // The **tunnels panel**, through the **same**
            // `open_tunnels_panel` the *Tools → Port forwarding…* row calls —
            // so the key and the row cannot open different panels.
            Action::CommandPalette => {
                self.open_command_palette();
                false
            }
            Action::ReloadSshConfig => {
                self.reload_ssh_config();
                false
            }
            Action::OpenTunnels => {
                self.open_tunnels_panel();
                false
            }
            // The new tab, through the **same** `open_local_tab` the `+` button
            // and the toolbar's *Session* button call — so the key and the button
            // cannot open different things.
            Action::NewWindow => {
                self.request_new_window();
                false
            }
            Action::NewTab => {
                if self.closed_tabs.is_empty() {
                    self.open_selected_local_tab();
                } else {
                    self.reopen_closed_tab();
                }
                false
            }
            // The tab cycle, through the **same** `select_tab` a click on the
            // strip's tab calls — so the key and the click cannot show different
            // tabs.
            Action::NextTab => {
                self.cycle_tab(true);
                false
            }
            Action::PrevTab => {
                self.cycle_tab(false);
                false
            }
            // The paste chord, through the **same** `paste_from_clipboard` the
            // context menu's *Paste* row calls — so the key and the row paste the
            // same bytes, with the same analysis and the same confirmation panel.
            Action::Paste => {
                self.paste_from_clipboard();
                false
            }
            // The copy chord, through the **same** `copy_to_clipboard` the
            // context menu's *Copy* row calls — so the key and the row copy
            // the same text, with the same limit and the same confirmation.
            Action::Copy => {
                self.copy_to_clipboard();
                false
            }
            // The three selection chords, through the **same** calls the
            // context menu's own rows call — so the key and the row select the
            // same text.
            Action::SelectAll => {
                self.select_all();
                false
            }
            Action::SelectToLineStart => {
                self.select_to_line_start();
                false
            }
            Action::SelectToLineEnd => {
                self.select_to_line_end();
                false
            }
            // The clear chord, through the **same** path the toolbar's
            // *View* button takes — so the count of the lines that went is
            // counted in one place.
            Action::ClearScrollback => {
                self.run_chrome_action_value(
                    chrome::VIEW_MENU,
                    chrome::ChromeAction::ClearScrollback,
                );
                false
            }
            // The search box, through the **same** `focus_sidebar_search` a
            // click on it calls — so the key and the click give the
            // keyboard to the same place.
            Action::FocusQuickConnect => {
                // A **closed** sidebar has no field to put the keyboard in, so
                // the key opens the sidebar and finds the hosts — the very
                // action the Home page's "Show hosts" button does.
                if self.chrome.sidebar_collapsed {
                    self.show_hosts();
                } else {
                    self.focus_sidebar_search();
                }
                false
            }
            // The **AI palette**.
            //
            // `false` because a panel that opened is not the end of the window.
            Action::AiPalette => {
                self.open_ai_palette();
                false
            }
            // `press` never returns this one, so reaching it is a bug in `press` rather
            // than a case to handle.
            Action::None => false,
        }
    }

    /// The **quit** action: the one path every door takes.
    ///
    /// **One quit path for every door**: `Ctrl+Q` asks when
    /// `general.confirm_close_with_sessions` says so, like the window's cross
    /// and the menu's *Quit* do.
    fn apply_quit(&mut self) -> bool {
        if std::mem::take(&mut self.quit_confirmed) {
            // The person answered *Close*: go.
        } else if self.close_needs_confirm() {
            self.ask_close_confirm(CloseScope::Quit);
            return false;
        }
        self.close_window();
        self.panes.clear();
        self.tabs.clear();
        // `Ctrl+Q` is a close like any other, so a connect worker parked on a
        // trust decision is answered before the process goes — otherwise its
        // runtime thread (detached, `connect.rs`) outlives the window that was
        // going to answer it.
        self.cancel_pending_prompts();
        true
    }

    /// The bytes the **terminal** receives.
    ///
    /// The **terminal door** of the recorder. The bytes the terminal would have
    /// received are what the macro stores, so the recorder is fed **here** —
    /// before the bytes leave, and **once**, whatever the broadcast does with
    /// them afterwards.
    ///
    /// The **modal** door is not fed, and that is the rule that keeps a
    /// password out of a macro: every password field in the program is a modal,
    /// and a modal's press never becomes an `Action::Write`. **The capture is
    /// armed against the grid as it is NOW**, and not against the grid as the
    /// last frame's tick left it.
    ///
    /// A person (or a paste) types the moment the prompt is on the screen; the
    /// window's tick is what used to notice the prompt, and the notice came a
    /// frame late. Bytes written in that gap went to the PTY and to the macro
    /// recorder and the capture never saw them: the answer arrived whole at
    /// `ssh.exe` and in **nothing** the window kept, so the offer said no
    /// password had been captured for a login that had just typed one. The
    /// ConPTY proof hid this by ticking once before it answered — a test-only
    /// wait is not a fix.
    ///
    /// Asking the observer here is the rule the **recorder** already follows,
    /// and it puts the two guards in the same order: the observer says whether
    /// this write **is** the answer, and the answer is the one thing a macro
    /// must never record.
    fn apply_write(&mut self, bytes: &[u8]) -> bool {
        let ssh_password_prompt = self.active_pane().is_some_and(|pane| {
            let grid = pane.session.terminal().grid();
            let line = grid.viewport_row_text(grid.cursor().row);
            crate::typed_ssh_offer::ssh_password_prompt(&line)
        });
        let at_the_password_prompt = self.observe_typed_ssh_password();
        self.typed_ssh_capture.input(bytes);
        if !at_the_password_prompt && !self.typed_ssh_capture.is_capturing() {
            self.record_bytes(bytes);
        }
        // The list of panes this goes to is [`Self::write_targets_for`] and not
        // a second opinion about it — `broadcast_targets` is the one rule, and
        // the bottom bar's count and the test's expectation are both read out of
        // the same call.
        //
        // **Empty on the Home tab**, which owns no session — so a keystroke
        // there is **dropped**, not queued and not sent to the session behind
        // it.
        //
        // The `let _ =` is the pre-existing one, and it stays: one pane refusing
        // the write is not a reason to stop the other two from receiving it,
        // which is the whole difference between a broadcast and a loop that
        // gives up at the first error.
        for pane in self.write_targets_for(bytes) {
            if let Some(pane) = self.panes.get_mut(pane) {
                let _ = pane.session.write_input(bytes);
            }
        }
        if bytes.iter().any(|byte| matches!(byte, b'\r' | b'\n')) {
            // Enter at a password prompt submits the answer for the already
            // detected SSH attempt; keep its target cached until the
            // authenticated prompt can present the save offer.
            if !ssh_password_prompt {
                self.typed_ssh_command_line = None;
            }
            self.typed_ssh_scan_pending = true;
            self.typed_ssh_last_output_at = Some(std::time::Instant::now());
        }
        false
    }

    /// The **close tab** action: the page's close, then the session's.
    ///
    /// While the page's tab is showing, *close tab* is the page's close — the
    /// same door its cross uses, so `Ctrl+W` on the page closes the page and
    /// not a session behind it.
    ///
    /// **Every** page, not only the Settings: with the Help page showing,
    /// `Ctrl+Shift+W` closed the session behind it, which is the pane the page
    /// leaves running.
    fn apply_close_tab(&mut self) -> bool {
        if let Some(kind) = crate::tabs::tab_at(
            self.home_tab(),
            self.tabs.len(),
            self.pages(),
            self.active_tab,
        ) {
            if !matches!(
                kind,
                crate::tabs::TabKind::Home | crate::tabs::TabKind::Session(_)
            ) && self.close_page_tab(kind)
            {
                return false;
            }
        }
        // A live remote session asks first, as the quit does.
        if let Some(pane) = self.active_index() {
            if self.pane_close_needs_confirm(pane) {
                let id = self.panes[pane].id;
                self.ask_close_confirm(CloseScope::Pane(id));
                return false;
            }
        }
        // The same rule as the cross: closing the last tab closes the window, and
        // with the Home tab on there is something left to show instead. One
        // implementation, two entrances.
        match self.active_index() {
            Some(pane) => {
                if self.close_pane(pane) {
                    return false;
                }
                self.close_window();
                self.panes.clear();
                self.tabs.clear();
                true
            }
            // Home is pinned: `Ctrl+Shift+W` on it says so rather than closing
            // a window that is showing a start page.
            None => {
                self.note = tr!("status.home-cannot-close");
                false
            }
        }
    }

    /// The **confirm panel's** *Close*.
    ///
    /// This window goes and the program's other windows stay.
    fn apply_close_window(&mut self) -> bool {
        self.close_window();
        self.panes.clear();
        self.tabs.clear();
        self.cancel_pending_prompts();
        true
    }
}
impl TerminalApp {
    /// The zoom proof's **second** measurement: the window has settled at the new size, so
    /// read the surface back, print every number and exit with the verdict.
    ///
    /// The printed lines are **verdicts**, not only measurements: `ci/mouse-demo.sh` and
    /// `ci/win-gui-demo.sh` grep for `-> re-rasterised`, `the grid shrank` and
    /// `the chrome did not move` by their exact text, because a run that cannot say them
    /// says nothing.
    pub(crate) fn report_the_zoom(&mut self) {
        // Read **before** `read_the_zoom_back`, which borrows the window mutably and draws
        // nothing: the grid is the same at both moments, and the point is to print the subject
        // of the number rather than to measure it twice.
        let after_text = self.grid_subject_text();
        let before_text = self.zoom_text_before.clone();
        let Some(proof) = self.read_the_zoom_back() else {
            println!("the surface could not be read back, so nothing is proven about the zoom");
            std::process::exit(1);
        };
        println!("a zoom from {} to {} pt", proof.before_pt, proof.after_pt);
        println!(
            "grid ink {} -> {} pixels (information, not the verdict)",
            proof.ink_before, proof.ink_after
        );
        // **What** was measured, beside the number: an ink count without its subject cannot be
        // compared with another run's, and five settled runs gave five different `ink_before`
        // values with the same first and last row. The subject says whether the two halves
        // are the same screen, and when they are not it says so in a line.
        println!("  before: {}", before_text.line());
        println!("  after:  {}", after_text.line());
        if !before_text.same_text(&after_text) {
            println!(
                "  **the two readings are not of the same text**, so the two ink counts are not \
                 comparable: `{}` and `{}`",
                before_text.line(),
                after_text.line()
            );
        }
        // **The atlas question**, which is the verdict: which glyph, what the cache held for
        // it before and after, and the size it is being drawn at now.
        let zoom_step = proof.after_pt / proof.before_pt;
        println!(
            "the atlas holds `{}` in face {} at {} entry/entries: {:?}",
            proof.probe.ch,
            proof.probe.face.0,
            proof.atlas_after.len(),
            proof
                .atlas_after
                .iter()
                .map(|e| (e.size_q, e.height_px))
                .collect::<Vec<_>>()
        );
        println!(
            "  `{}` was {} px tall at {} quarter px, and the cell is now {} quarter px (a zoom \
             of {zoom_step:.2}x)",
            proof.probe.ch, proof.atlas_before.height_px, proof.atlas_before.size_q, proof.size_q,
        );
        println!(
            "grid {}x{} -> {}x{} cells",
            proof.cells_before.0, proof.cells_before.1, proof.cells_after.0, proof.cells_after.1
        );
        println!(
            "the ink grew {:.2}x and the cell area grew {:.2}x (information)",
            proof.ink_ratio(),
            proof.area_ratio(),
        );
        println!(
            "the glyphs {}",
            if proof.glyphs_were_rasterised() {
                "were re-rasterised"
            } else {
                "were NOT re-rasterised"
            }
        );
        println!(
            "the grid {}",
            if proof.grid_shrank() {
                "shrank"
            } else {
                "DID NOT shrink"
            }
        );
        // The chrome must not have moved, and both CI scripts grep this exact line.
        println!(
            "the menu bar's band: {} of {} pixels moved",
            proof.chrome_band.0, proof.chrome_band.1
        );
        println!(
            "the chrome {}",
            if proof.chrome_stayed() {
                "did not move"
            } else {
                "MOVED"
            }
        );
        std::process::exit(if proof.is_complete() { 0 } else { 1 });
    }

    /// The zoom proof's **first** measurement: the window has settled, so read the ink at the
    /// size it is at now and apply the zoom.
    ///
    /// ## Why the "before" ink has to be measured here and not reconstructed
    ///
    /// Reproducing the "before" rendering in phase two by swapping
    /// the old metrics back gives **0 pixels**, because the glyphs come from the
    /// renderer's **atlas**, which by then held the *new* size's bitmaps. A rendering at the
    /// old cell size drawn from a new atlas is not the old rendering, and no amount of
    /// swapping the metrics brings it back.
    pub(crate) fn apply_the_zoom_for_the_proof(&mut self) {
        let before_pt = self.metrics.font_pt;
        let after_pt = self.mouse.zoomed(before_pt, crate::mouse::Zoom::In);
        let (cols_before, rows_before) = self.grid_cells();

        // **Which glyph the atlas question is about**, chosen from what is actually on screen
        // and not from a literal: the probe walks the rows that have text and takes the first
        // character the renderer already holds an entry for, in whichever face that is.
        //
        // It has to be **on screen**, because the question is about the glyphs this window is
        // drawing, and it has to be one the cache **already has**, because an entry that does
        // not exist yet is rasterised by the very drawing that follows and would prove nothing.
        let Some(probe) = self.atlas_probe() else {
            println!(
                "the window has no glyph on screen that its atlas already holds, so there is \
                 nothing to ask the atlas about"
            );
            std::process::exit(1);
        };
        let before = self.window.as_ref().and_then(|w| {
            w.renderer_opt()
                .and_then(|r| r.atlas_entry_at(probe.face, probe.ch, self.metrics.glyph_px()))
        });
        let Some(atlas_before) = before else {
            println!(
                "the chosen glyph `{}` is not in the atlas, so nothing is proven about the zoom",
                probe.ch
            );
            std::process::exit(1);
        };
        self.zoom_probe = Some(probe);
        self.zoom_atlas_before = Some(atlas_before);

        let chrome_before = self.frame_parts(self.last_size).chrome;
        let Some(screen_before) = self.active_pane().map(|p| p.session.terminal().snapshot())
        else {
            println!("the window has no session, so nothing is proven about the zoom");
            std::process::exit(1);
        };
        let ink_before = self
            .window
            .as_mut()
            .and_then(|w| w.count_ink(&screen_before, &chrome_before))
            .map(|(ink, _)| ink)
            .unwrap_or(0);
        if ink_before == 0 {
            println!(
                "the screen had no text on it before the zoom, so there is nothing to compare"
            );
            std::process::exit(1);
        }
        self.zoom_text_before = self.grid_subject_text();

        self.zoom_chrome_before = Some(chrome_before);
        self.zoom_pending = Some(after_pt);
        if !self.apply_pending_zoom() {
            println!("the zoom could not be applied, so nothing is proven about it");
            std::process::exit(1);
        }
        self.zoom_before_pt = before_pt;
        self.zoom_after_pt = after_pt;
        self.zoom_ink_before = ink_before;
        self.zoom_cells_before = (cols_before, rows_before);
        // The resize may have left the text byte-for-byte identical, and a carried-over count
        // would settle on the very next frame — which is the transition, not the state.
        self.settle.forget();
        self.zoom_readback_frames = Some(u32::from(self.max_fps).max(1));
    }

    /// Reads the surface back at the size the zoom left, and compares the ink with the one
    /// measured before it.
    ///
    /// Called **after** the zoom has been applied and the shell has repainted, never
    /// immediately — see the note on the two phases in `about_to_wait`.
    ///
    /// ## What is compared, and why only this
    ///
    /// The **ink**: the number of pixels the grid's glyphs cover. It was measured in phase one
    /// by a renderer that was genuinely at the old size, and it is measured here by one that is
    /// genuinely at the new one. Nothing is reconstructed, so nothing is faked.
    ///
    /// The **cell count** is the second half, and it is what proves the grid was resized:
    /// a bigger cell in the same window holds fewer of them, and that is arithmetic.
    ///
    /// The **pixels that changed** is deliberately *not* claimed: reproducing the old rendering
    /// after the atlas has been replaced is impossible, so no
    /// number is printed for it.
    ///
    /// Returns `(before_pt, after_pt, ink before, ink after, cells before, cells after)`.
    pub fn read_the_zoom_back(&mut self) -> Option<ZoomProof> {
        let size = self.last_size;
        if size == (0, 0) {
            return None;
        }
        let (before_pt, after_pt) = (self.zoom_before_pt, self.zoom_after_pt);
        if before_pt <= 0.0 || after_pt <= before_pt {
            return None;
        }
        let chrome_after = self.frame_parts(size).chrome;
        let screen_after = self.active_pane()?.session.terminal().snapshot();
        let ink_after = self
            .window
            .as_mut()?
            .count_ink(&screen_after, &chrome_after)?
            .0;
        let (cols_after, rows_after) = self.grid_cells();
        let (cols_before, rows_before) = self.zoom_cells_before;
        // The chrome must be **the same** after the zoom. The menu bar is the band that
        // answers it — static labels on a static surface, so any difference is the chrome's
        // text size and nothing else; the clock in the status bar would differ because a
        // second passed, and the grid differs because that is the zoom.
        //
        // `(0, 0)` when there is nothing to compare with, which
        // [`ZoomProof::chrome_stayed`] refuses rather than reading as "it did not move".
        let menu = self.layout_for(size).menu_bar;
        let chrome_band = match self.zoom_chrome_before.take() {
            Some(before) => self
                .window
                .as_mut()?
                .prove_band_delta(
                    &screen_after,
                    &before,
                    &chrome_after,
                    (
                        menu.x.max(0.0) as u32,
                        menu.y.max(0.0) as u32,
                        menu.w.max(0.0) as u32,
                        menu.h.max(0.0) as u32,
                    ),
                )
                .unwrap_or((0, 0)),
            None => (0, 0),
        };
        Some(ZoomProof {
            before_pt,
            after_pt,
            ink_before: self.zoom_ink_before,
            ink_after,
            cells_before: (cols_before, rows_before),
            cells_after: (cols_after, rows_after),
            chrome_band,
            probe: self.zoom_probe?,
            atlas_before: self.zoom_atlas_before?,
            // **As stored**, which is the whole point: a lookup at the new size would hit an
            // old entry under a key that cannot tell the two apart.
            atlas_after: self
                .window
                .as_ref()?
                .renderer_opt()?
                .atlas_entries_for(self.zoom_probe?.face, self.zoom_probe?.ch),
            size_q: quarter_pixels(self.metrics.glyph_px()),
        })
    }
}

/// F1..F12 as the encoder's number, and `None` for every other key.
///
/// Winit spells them as 35 individual variants (`F1`, `F2`, …) rather than one
/// parameterised variant, so the mapping is written out.
pub(crate) fn function_key(n: winit::keyboard::NamedKey) -> Option<u8> {
    use winit::keyboard::NamedKey as N;
    Some(match n {
        N::F1 => 1,
        N::F2 => 2,
        N::F3 => 3,
        N::F4 => 4,
        N::F5 => 5,
        N::F6 => 6,
        N::F7 => 7,
        N::F8 => 8,
        N::F9 => 9,
        N::F10 => 10,
        N::F11 => 11,
        N::F12 => 12,
        _ => return None,
    })
}

/// Whether the held modifiers include the window's **`Alt`/meta** key.
///
/// **The one spelling of "Alt is held"**: the keyboard's [`Key::alt`] is filled by
/// [`key_from`] from this, and the painter's `ChromeState::alt_held` is
/// [`TerminalApp::alt_is_held`], which calls it too. `SUPER` is included because
/// the platform's meta key is the terminal's Alt — `Command` on macOS, and on a
/// Unix session the `Win` key arrives as `Super`; a menu that opened on that press
/// without the underline would be two answers to one gesture.
pub(crate) fn alt_held_by(mods: winit::keyboard::ModifiersState) -> bool {
    // On macOS `Option` types characters and `Command` holds the window's own
    // shortcuts, so neither of them opens a menu by its letter.
    !cfg!(target_os = "macos")
        && (mods.contains(winit::keyboard::ModifiersState::ALT)
            || mods.contains(winit::keyboard::ModifiersState::SUPER))
}

/// What a press means on a **Mac**, where `Command` and `Option` are not
/// `Super` and `Alt`.
///
/// * `Command` with a letter or a zoom key is the window's own shortcut: it
///   becomes the `Ctrl+Shift` (or `Ctrl`) chord the default bindings use, so
///   `Cmd+C` copies and `Cmd+T` opens a tab. Every other `Command` press is
///   dropped: sent on, `Cmd+Z` would suspend the program in the shell.
/// * `Option` with a character **is** that character (`@`, `[`, `{` on many
///   layouts), so it carries no `Alt`. With a named key it stays `Alt`.
pub fn mac_key(key: Key, command: bool, option: bool) -> Key {
    let character = match key.code {
        KeyCode::Char(c) => Some(c),
        _ => None,
    };
    if !command {
        return Key {
            alt: option && character.is_none(),
            ..key
        };
    }
    let dropped = Key {
        code: KeyCode::F(0),
        shift: false,
        ctrl: false,
        alt: false,
    };
    let Some(c) = character.filter(|_| !option && !key.ctrl) else {
        return dropped;
    };
    match c.to_ascii_lowercase() {
        'a' | 'c' | 'f' | 'n' | 't' | 'v' | 'w' => Key {
            code: key.code,
            shift: true,
            ctrl: true,
            alt: false,
        },
        '0' | '-' | '=' | '+' => Key {
            code: key.code,
            shift: key.shift,
            ctrl: true,
            alt: false,
        },
        _ => dropped,
    }
}

/// The menu an `Alt`+letter press opens, or `None` when the press is not one.
///
/// ## The rule, and why it is here
///
/// The **menu bar's own** letter — `Alt+T` for *Terminal*, `Alt+o` for *Tools* —
/// and **not** a bare letter: a letter with no `Alt` is the shell's text, and a
/// window that took it would make the terminal untypable. `Ctrl` is refused as
/// well, because on layouts that put `AltGr` on `Ctrl+Alt` the pair produces a
/// **character** (`@`, `{`, `€`) and a terminal must receive it rather than a
/// menu.
///
/// The look-up is [`crate::menu_bar::menu_for_mnemonic`], so the table is the one
/// place that says which letter belongs to which menu; [`mnemonic_letter`] is
/// what turns a press into a letter.
pub(crate) fn mnemonic_menu_for(key: &Key) -> Option<&'static str> {
    if !key.alt {
        return None;
    }
    crate::menu_bar::menu_for_mnemonic(mnemonic_letter(key)?).map(|m| m.label)
}

/// The letter a **letter press** carries, or `None` when the press is not one.
///
/// The bar's seven answer to `Alt`+letter and every open menu's rows answer to
/// a **bare** letter, but it is one press and one character: what differs is the
/// context the caller is in, not how the key becomes a letter. So `Alt` is **not**
/// asked here — [`mnemonic_menu_for`] asks it for the bar, and the two open-menu
/// handlers take the letter whether `Alt` is held or not. `Ctrl` is refused for
/// the reason [`mnemonic_menu_for`] gives: `AltGr` produces a character, and a
/// terminal must receive it.
pub(crate) fn mnemonic_letter(key: &Key) -> Option<char> {
    if key.ctrl {
        return None;
    }
    match key.code {
        emuterra_termcore::KeyCode::Char(c) => Some(c),
        _ => None,
    }
}

/// Translate a winit key into the encoder's vocabulary.
///
///
/// The modifiers are **not** on the winit key event — they arrive separately as
/// [`winit::event::WindowEvent::ModifiersChanged`] — so the caller passes the
/// state it has been tracking. That is winit's shape, not a choice.
///
/// `logical_key` is used rather than `physical_key` because the plan is a
/// terminal, and a terminal is defined in *characters*: with a Dvorak or a
/// Cyrillic layout `q` is wherever the user put it, and a physical key would send
/// `z`.
pub fn key_from(key: winit::keyboard::Key, mods: winit::keyboard::ModifiersState) -> Key {
    use winit::keyboard::{Key as K, ModifiersState as M, NamedKey as N};

    let ctrl = mods.contains(M::CONTROL);
    // The meta key is Alt, the way a terminal always has it (ESC prefix). A Mac
    // has its own rule: `mac_key`, below.
    let alt = alt_held_by(mods);
    let shift = mods.contains(M::SHIFT);

    let code = match key {
        K::Character(s) => {
            // The layout already resolved the character, so Ctrl+Shift+1 on a
            // US layout arrives as `!` and must stay `!` — folding the modifiers
            // back into a character is what makes a keyboard produce the wrong
            // letter on the wrong layout.
            KeyCode::Char(s.chars().next().unwrap_or(' '))
        }
        K::Named(n) => match n {
            N::Enter => KeyCode::Enter,
            N::Tab => KeyCode::Tab,
            // Space is the one **character** key winit reports as a `NamedKey`
            // rather than a `Character`. Dropping it here is what made
            // `echo hello there` arrive as one 21-character command name and the
            // shell answer `not found`: without a space the line is a single
            // word, so the failure looked like a pty or parser fault and was
            // neither. Digits and punctuation are not affected — winit has no
            // `NamedKey` for them (they are `PhysicalKey`s, or arrive as
            // `Character` once the layout has resolved them).
            N::Space => KeyCode::Char(' '),
            N::Backspace => KeyCode::Backspace,
            N::Escape => KeyCode::Escape,
            N::ArrowUp => KeyCode::Up,
            N::ArrowDown => KeyCode::Down,
            N::ArrowLeft => KeyCode::Left,
            N::ArrowRight => KeyCode::Right,
            N::Home => KeyCode::Home,
            N::End => KeyCode::End,
            N::PageUp => KeyCode::PageUp,
            N::PageDown => KeyCode::PageDown,
            N::Insert => KeyCode::Insert,
            N::Delete => KeyCode::Delete,
            // winit knows F1..F35; the encoder defines F1..F12 and returns
            // `None` above that, so F13..F24 must not borrow another key's
            // sequence. Mapping F13 onto F3 to "use" it would send the wrong
            // bytes to a remote shell.
            other => match function_key(other) {
                Some(n) => KeyCode::F(n),
                None => KeyCode::F(0),
            },
        },
        // A dead key (an accent waiting for its letter) has no bytes of its own,
        // and an unidentified key has no name we could encode.
        K::Dead(_) | K::Unidentified(_) => KeyCode::F(0),
    };

    // Shift+Tab is its own code: the encoder writes `CSI Z` for it, and it is
    // what `readline` binds "previous completion" to.
    let code = if code == KeyCode::Tab && shift {
        KeyCode::BackTab
    } else {
        code
    };
    // `shift` is passed through even for a character key. `keys::encode` drops
    // it there on purpose (the layout already folded it into the character), so
    // passing it changes no encoded byte.
    let key = Key {
        code,
        shift,
        ctrl,
        alt,
    };
    if cfg!(target_os = "macos") {
        return mac_key(key, mods.contains(M::SUPER), mods.contains(M::ALT));
    }
    key
}
