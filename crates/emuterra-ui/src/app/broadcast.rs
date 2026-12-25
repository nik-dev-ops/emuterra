use super::*;

/// The one byte a terminal sends for an interrupt, `ETX`.
///
/// `0x03` is not a value this project chose, it is what every terminal on earth has
/// sent for `Ctrl+C` since
/// 1970. The PTY's line discipline reads it and raises `SIGINT`; a shell that has not
/// started a foreground program reads it as "give up the line".
pub const INTERRUPT: &[u8] = b"\x03";

/// The one byte a terminal sends for `Enter`, `CR`. `0x0d` is what a terminal has sent
/// since 1970, and it is what `keyboard.broadcast_enter_only` is about.
pub const ENTER: &[u8] = b"\r";

/// Whether **these** bytes are the ones `keyboard.broadcast_enter_only` lets through.
///
/// The **whole sequence** and not "contains a `CR`", for the same reason
/// [`is_interrupt`] is: the question is about a *keystroke*, and a paste that happens to
/// contain a newline is a paste. With the key on, `ls\r` is broadcast and the letters of
/// `ls` are not — which is the whole point of the safer mode: the person runs one command
/// everywhere and does not retype it everywhere.
pub fn broadcasts(bytes: &[u8], enter_only: bool) -> bool {
    !enter_only || bytes == ENTER
}

/// Whether these bytes are **the interrupt** and nothing else.
///
/// ## Why the whole sequence and not "contains `0x03`"
///
/// Because the thing being decided is *which panes this keystroke reaches*, and a paste
/// is a different gesture from a keystroke. A paste that happens to contain a `0x03` is a
/// paste: the person chose it, it is going to the same machines as the rest of it, and
/// the flag exists so that what they type reaches everybody. [`TerminalApp::apply`]
/// sends the **same bytes** to each target either way, so the exception is about *which*
/// panes are written to and never about what the bytes are.
pub fn is_interrupt(bytes: &[u8]) -> bool {
    bytes == INTERRUPT
}

/// Which panes a write of `bytes` goes to.
///
/// ## The whole rule, as one function
///
/// * **broadcast off** — the focused pane, which is the only one the person can see.
/// * **broadcast on** — the **tile panes of the selected tabs**, in strip order, **plus
///   the focused pane when it is not one of them**. `selected` is built by the caller
///   from `broadcast_tabs` and each tab's **focused** pane, so the rule does not care
///   how many panes a tab holds.
/// * **The interrupt** — the focused pane alone, always. This is the exception the
///   whole feature needs.
///
/// ## The source is always a target — the measured rule
///
/// * typing in an **included** tile reaches the included tiles only, and the
///   excluded tile receives nothing;
/// * typing in the **excluded** tile reaches **that tile and every included one** —
///   only *other* excluded tiles are silent.
///
/// So an exclusion is about *other* tiles, never about the tile the person is
/// typing in: a tile nobody can type into would be a tile that looks live and is
/// not. The focused pane is therefore **appended** to the selection when the
/// selection does not already hold it, which keeps the selected order first and
/// puts the source last — the only list a keyboard can produce without a second
/// sort, and the one the status strip counts.
///
/// ## Why an out-of-range `focused` answers an empty list rather than panicking
///
/// Because it is a **state**, not a mistake: the Home tab owns no pane, so a caller
/// that asked "where does this keystroke go" with nothing open gets an empty answer and
/// the keystroke is dropped — which is what
/// `tests/panes.rs::keystrokes_on_the_home_tab_reach_no_shell` already requires of the
/// window. An index into an empty list is the one input a test cannot be trusted to
/// avoid, and a terminal that panicked on a keypress would be a terminal nobody trusts
/// with a `kill -9` nearby.
///
/// An index in `selected` that is not a pane of this window is dropped for the same
/// reason: the set is kept in step with the tabs, and a stale number is a session that
/// is not open rather than a reason to stop typing.
pub fn broadcast_targets(
    selected: &[usize],
    all: usize,
    focused: usize,
    broadcast: bool,
    interrupting: bool,
) -> Vec<usize> {
    if focused >= all {
        return Vec::new();
    }
    if broadcast && !interrupting {
        let mut targets: Vec<usize> = selected
            .iter()
            .copied()
            .filter(|pane| *pane < all)
            .collect();
        // The tile the person is typing in always receives, even when it is
        // excluded: only *other* excluded tiles are silent.
        if !targets.contains(&focused) {
            targets.push(focused);
        }
        targets
    } else {
        vec![focused]
    }
}

/// What the bottom bar says while broadcast is on.
///
/// The **count**, not a word: a window with four tabs where one is excluded looks
/// like three, and "broadcast is on" alone does not tell a person how many
/// machines the next keystroke is about to reach. A pure function so that the bar,
/// the note and the test cannot each spell it differently.
///
/// It counts **tabs** because the selection is a set of tabs and a tab is one
/// session: the number is the same as the panes a keystroke reaches (each selected
/// tab contributes its focused pane), and "tabs" is the word the person chose them
/// by.
pub fn broadcast_label(tabs: usize) -> String {
    tr!(
        BROADCAST_LABEL_KEYS[host_count_row(tabs)],
        "tabs" => &tabs.to_string()
    )
}
impl TerminalApp {
    /// Whether what is typed goes to every pane.
    ///
    /// Public because "is this window broadcasting" is an **answer**, and the bottom bar
    /// asks it as well as the tests do — a getter only the tests called would be the same
    /// field with a longer name, which is how `note` came to be public.
    pub fn broadcast_is_on(&self) -> bool {
        self.broadcast
    }

    /// Broadcast on, or off again; whether it is now on.
    ///
    /// The note is set **every time**, in both directions, and it is not transient: a
    /// flag with this much reach has to be visible in the bar (see
    /// [`chrome::StatusStrip::broadcast`] and [`broadcast_label`]) and in the sentence a
    /// person reads once. `Ctrl+Shift+B` again says "off, and here is what that means";
    /// the bar chip going away says the same thing quietly.
    pub fn toggle_broadcast(&mut self) -> bool {
        // **An empty selection sends nothing, and says so**: a mode over no tabs
        // is a mode that looks on and does nothing, which is the "control whose
        // effect cannot be seen" this project keeps removing.
        if !self.broadcast && self.broadcast_target_panes().is_empty() {
            self.note = tr!("status.broadcast-no-tab");
            return false;
        }
        self.broadcast = !self.broadcast;
        self.note = if self.broadcast {
            tr!("status.broadcast-on", "label" => &broadcast_label(self.broadcast_scope_tabs().len()).to_string())
        } else {
            broadcast_off_note()
        };
        if self.broadcast {
            // Turning the broadcast on **starts the synchronised scrolling** — the
            // focused pane becomes the source, every other pane joins, and a pane
            // that had left the synchronisation comes back. A broadcast that
            // scrolled nothing would be half the feature the person asked for.
            self.start_scroll_sync();
        }
        self.broadcast
    }

    // -- the broadcast's tab selection ---------------------------

    /// Whether the **session tab** `tab` is in the broadcast's selection.
    ///
    /// `tab` is a **session**-tab index (0 is the first session, whatever Home is).
    pub fn broadcast_tab_selected(&self, tab: usize) -> bool {
        self.broadcast_tabs.contains(&tab)
    }

    /// The session tabs in the selection, in order.
    pub fn broadcast_tabs(&self) -> Vec<usize> {
        self.broadcast_tabs.iter().copied().collect()
    }

    /// The session tabs a keystroke reaches **right now**, in strip order.
    ///
    /// The selection **plus the focused tab when it is excluded**. This is the list the
    /// status strip counts, so the bar's number is the number of sessions the next
    /// keystroke reaches and not merely the number of ticked checkboxes.
    pub fn broadcast_scope_tabs(&self) -> Vec<usize> {
        let mut tabs: Vec<usize> = self
            .broadcast_tabs
            .iter()
            .copied()
            .filter(|tab| *tab < self.tabs.len())
            .collect();
        if let Some(active) = self.active_session_tab() {
            if !tabs.contains(&active) {
                tabs.push(active);
                tabs.sort_unstable();
            }
        }
        tabs
    }

    /// Adds the session tab `tab` to the selection, or takes it out.
    ///
    /// Returns whether it is now selected, or `None` when there is no such tab —
    /// the Home tab and the Files tab own no session and are refused rather than
    /// silently ignored.
    pub fn toggle_broadcast_tab(&mut self, tab: usize) -> Option<bool> {
        if tab >= self.tabs.len() {
            return None;
        }
        let selected = if self.broadcast_tabs.remove(&tab) {
            false
        } else {
            self.broadcast_tabs.insert(tab);
            true
        };
        self.request_redraw();
        Some(selected)
    }
}
impl TerminalApp {
    /// Every pane of every **selected** tab, in strip order — the broadcast's
    /// reach in the ordinary window.
    ///
    /// In the **grid** the reach is [`Self::tile_target_panes`] instead, because
    /// a tile is the tab's one session.
    ///
    /// A tab that closed between the set's last update and this call cannot be
    /// read: the set is kept in step by `tab_closed`, and this skips anything
    /// stale rather than panicking on a tab index that is no longer there.
    pub fn broadcast_target_panes(&self) -> Vec<usize> {
        self.broadcast_tabs
            .iter()
            .filter_map(|tab| self.tabs.get(*tab))
            .flat_map(|tab| tab.tree.leaves())
            .filter_map(|id| self.pane_index_of(id))
            .collect()
    }
}
impl TerminalApp {
    /// `Esc` turns broadcast off, and says so.
    ///
    /// ## Why this is checked **before** the tree's `Esc`
    ///
    /// Because both are real, and only one of them has a consequence for every
    /// keystroke that follows. A person who has turned broadcast on and presses `Esc`
    /// is stopping a mode that is about to type at three machines; a row that stays
    /// selected is not what that press was for. So this consumes `Esc` **only while
    /// broadcast is on** — with the flag off, `Esc` is the tree's again, unchanged.
    ///
    /// ## Why it is a method and not an `Action`
    ///
    /// For the reason `quick_press`, `modal_press`, `search_press` and `tree_press` are
    /// methods that answer `true` for "this key was mine": a door that does one thing and
    /// consumes its own key needs no variant in the enum every other door shares.
    pub(super) fn stop_broadcast_press(&mut self, key: Key) -> bool {
        if !self.broadcast || key.code != KeyCode::Escape || key.ctrl || key.alt {
            return false;
        }
        self.broadcast = false;
        self.note = broadcast_off_note();
        true
    }
}
impl TerminalApp {
    /// Whether only `Enter` is broadcast — `keyboard.broadcast_enter_only`, resolved by
    /// the caller from the schema.
    ///
    /// A builder rather than a constructor argument because the flag itself is not one
    /// and the two are unrelated — a caller that wants broadcast on at start-up has to
    /// say so with [`Self::toggle_broadcast`], deliberately.
    pub fn with_broadcast_enter_only(mut self, enter_only: bool) -> Self {
        self.broadcast_enter_only = enter_only;
        self
    }
}
