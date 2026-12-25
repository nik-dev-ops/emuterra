use super::*;

/// The key the **tab strip** acts on while it has the keyboard.
///
/// Its own enum for the reason [`TreeKey`] is one: the strip's keys are four
/// different things and a `TreeKey` would have to grow variants it has no answer
/// for. `Left`/`Right` **move the cursor**, `Enter` **shows** the tab the cursor
/// is on, `Delete` closes it, and `Escape` leaves the strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabsKey {
    /// `Left`: the previous tab.
    Left,
    /// `Right`: the next tab.
    Right,
    /// `Enter`: show the tab the cursor is on.
    Enter,
    /// `Delete`: close the tab the cursor is on.
    Delete,
    /// `Escape`: give the keyboard back to the terminal.
    Escape,
    /// Not the strip's — a key the window's own bindings answer, or one that must
    /// be swallowed.
    Pass,
}

/// What one keypress means to the tab strip.
///
/// `Ctrl` and `Alt` are refused for the reason [`tree_key_of`] gives: `Ctrl+Left`
/// is readline's *backward word* and belongs to the program; with the strip
/// focused it is swallowed rather than sent, which is `TabsKeyEffect::None`'s job
/// in [`tabs_key`]. Shift does not count, so `Shift+Left` is the same key — the
/// strip has no range to extend and a person holding Shift is still walking the
/// tabs.
pub fn tabs_key_of(k: Key) -> TabsKey {
    if k.ctrl || k.alt {
        return TabsKey::Pass;
    }
    match k.code {
        KeyCode::Left => TabsKey::Left,
        KeyCode::Right => TabsKey::Right,
        KeyCode::Enter => TabsKey::Enter,
        KeyCode::Delete => TabsKey::Delete,
        KeyCode::Escape => TabsKey::Escape,
        _ => TabsKey::Pass,
    }
}

/// What one key does to the tab strip, given how many tabs it shows.
///
/// **Clamped** at both ends and not wrapped, for the reason [`tree_key`] clamps:
/// a strip that jumped from the last tab to the first would make `Right` look
/// broken at the end, and the tab the person lands on is one they cannot see
/// coming. `Enter` and `Delete` name the cursor's tab and answer `None` when the
/// cursor is not on one.
///
/// The **cursor** is a position in the strip; the **active** tab is the one on
/// screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabsKeyEffect {
    /// Move the cursor to this tab.
    Move(usize),
    /// Show this tab.
    Activate(usize),
    /// Close this tab.
    Close(usize),
    /// Give the keyboard back to the terminal.
    Leave,
    /// Nothing happened; the key is not the strip's.
    None,
}

/// What one key does to the tab strip.
pub fn tabs_key(cursor: Option<usize>, count: usize, key: TabsKey) -> TabsKeyEffect {
    if count == 0 {
        return match key {
            TabsKey::Escape => TabsKeyEffect::Leave,
            _ => TabsKeyEffect::None,
        };
    }
    let at = cursor.filter(|&i| i < count);
    match key {
        TabsKey::Left => TabsKeyEffect::Move(match at {
            Some(i) => i.saturating_sub(1),
            // `Left` with no cursor goes to the **last** tab: it is the key that
            // moves backwards, and "backwards from nowhere" is the end of the strip.
            None => count - 1,
        }),
        TabsKey::Right => TabsKeyEffect::Move(match at {
            Some(i) => (i + 1).min(count - 1),
            None => 0,
        }),
        TabsKey::Enter => match at {
            Some(i) => TabsKeyEffect::Activate(i),
            None => TabsKeyEffect::None,
        },
        TabsKey::Delete => match at {
            Some(i) => TabsKeyEffect::Close(i),
            None => TabsKeyEffect::None,
        },
        TabsKey::Escape => TabsKeyEffect::Leave,
        TabsKey::Pass => TabsKeyEffect::None,
    }
}

/// Opens a session by the name `~/.ssh/config` gives it.
///
/// ## Why it takes a [`crate::connect::ConnectTarget`] and not a `&str`
///
/// Because the **Connect dialog** collects a port and a user as well as a host, and
/// a connect that dropped them would be a dialog whose fields are decoration. The
/// Quick-connect row sends a target with nothing overridden, which is exactly what
/// it means by a name.
///
/// **`Fn + Sync`, not `FnMut`**, and that is not a style choice: a connection is
/// made on a **worker thread**, because an SSH handshake freezes the event loop for
/// seconds and a frozen window cannot even draw the word "connecting". A `FnMut`
/// cannot leave the main thread and come back, so a stateful connector would have
/// to be `Arc<Mutex<..>>` by hand. `Sync` gets that for free, and a connector that
/// needs state uses its own `Mutex`.
///
/// ## Why it returns `Result` and why it takes a [`crate::prompt::PromptBridge`]
///
/// A plain `Fn(&str) -> Option<Session>` is not enough: **`None` is not a
/// reason**: the caller could only write `"{name}: could not connect"`, which sends a person
/// to the wrong place for every failure there is — a missing identity file, a
/// refused port, a host key that changed. The `Err` is the human sentence
/// ([`emuterra_core::ConnectError`]'s own `Display`), and this is where the window
/// stops discarding it.
///
/// The bridge is the other half of the same change. A connect that needs a trust
/// decision **parks on a question**, and the only place that question can be
/// answered is the window's event loop, so the bridge travels into the worker with
/// the name. It is handed over per connect rather than captured once because the
/// window owns **one** inbox and every worker is given a clone of its bridge — a
/// bridge per worker would mean an inbox per worker, and a window with four
/// connects in flight would then need four panels' worth of state to know which
/// question belongs to which worker.
pub type Connector = std::sync::Arc<
    dyn Fn(
            &crate::connect::ConnectTarget,
            crate::prompt::PromptBridge,
            emuterra_core::WindowSize,
        ) -> Result<Session, String>
        + Send
        + Sync,
>;

/// One **tab**: a tree of panes and the pane that has the focus.
///
/// ## Why a tab is a tree and not a pane
///
/// The tree is [`crate::pane_tree::PaneNode`] and the focused pane is named by its
/// identity.
pub(super) struct Tab {
    /// The tab's **identity**.
    ///
    /// A number and not an index, because the IPC names a tab by it: the
    /// `ListTabs` answer carries it and the `CloseTab` request carries it,
    /// and an index would be renumbered every time a tab in front of it is
    /// closed — so the id a client was given would name another tab by the
    /// time it used it.
    ///
    /// The identity is never reused in a process — see
    /// [`crate::tabs::TabIds`].
    pub(super) id: u64,
    /// The tab's panes, as a tree.
    pub(super) tree: crate::pane_tree::PaneNode,
    /// The pane the keyboard goes to.
    pub(super) focused: crate::pane_tree::PaneId,
    /// Unread output or a completion from a pane in this background tab.
    pub(super) attention: bool,
    /// Optional display title chosen from the tab menu.
    pub(super) custom_title: Option<String>,
    /// Optional semantic palette name (`red`, `orange`, `yellow`, `green`, `blue`, `indigo`, `gray`).
    pub(super) color: Option<String>,
}
impl Tab {
    /// A tab of **one** pane — what a new session opens.
    pub(super) fn of_one(id: crate::pane_tree::PaneId, tab_id: u64) -> Self {
        Self {
            id: tab_id,
            tree: crate::pane_tree::PaneNode::leaf(id),
            focused: id,
            attention: false,
            custom_title: None,
            color: None,
        }
    }

    /// How many panes the tab holds.
    pub(super) fn pane_count(&self) -> usize {
        self.tree.leaf_count()
    }
}

/// How long a **held** tab-strip arrow waits before its next step, in milliseconds.
///
/// 120 ms is slow enough to land on the tab a person aimed at and fast enough that a
/// strip of twelve is three seconds end to end — the same number a held key uses.
pub const TAB_SCROLL_REPEAT_MS: u64 = 120;

/// Whether a pane event should mark its tab as needing attention.
pub(crate) fn should_mark_background_activity(
    enabled: bool,
    tab_is_active: bool,
    bytes_parsed: usize,
    finished: bool,
) -> bool {
    enabled && !tab_is_active && (bytes_parsed > 0 || finished)
}

/// The user-visible effects enabled by `terminal.bell`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BellMode {
    pub visual: bool,
    pub sound: bool,
}

impl BellMode {
    pub(crate) fn from_setting(value: &str) -> Self {
        match value {
            "off" => Self {
                visual: false,
                sound: false,
            },
            "sound" => Self {
                visual: false,
                sound: true,
            },
            "both" => Self {
                visual: true,
                sound: true,
            },
            _ => Self {
                visual: true,
                sound: false,
            },
        }
    }

    pub(crate) fn enabled(self) -> bool {
        self.visual || self.sound
    }

    pub(crate) fn visual_flash(self, reduced_motion: bool) -> bool {
        self.visual && !reduced_motion
    }
}

/// The most recently closed session tabs, kept only for this window's lifetime.
///
/// Closed panes cannot retain their live transport, so callers store a
/// secret-free layout description and reconnect targets here. Keeping the
/// policy in one small type makes the ten-entry bound and LIFO order explicit.
#[derive(Debug, Clone)]
pub(crate) struct ClosedTabHistory<T> {
    entries: std::collections::VecDeque<T>,
}

impl<T> Default for ClosedTabHistory<T> {
    fn default() -> Self {
        Self {
            entries: std::collections::VecDeque::new(),
        }
    }
}

impl<T> ClosedTabHistory<T> {
    pub(crate) const LIMIT: usize = 10;

    pub(crate) fn record(&mut self, item: T) {
        self.entries.push_front(item);
        self.entries.truncate(Self::LIMIT);
    }

    pub(crate) fn reopen(&mut self) -> Option<T> {
        self.entries.pop_front()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &T> {
        self.entries.iter()
    }
}

/// Secret-free layout plus process-local reconnect targets for a closed tab.
#[derive(Debug, Clone)]
pub(crate) struct ClosedTabSnapshot {
    pub layout: emuterra_session::layout::TabLayout,
    pub targets: Vec<Option<crate::connect::ConnectTarget>>,
}

#[cfg(test)]
mod closed_tab_history_tests {
    use super::ClosedTabHistory;

    #[test]
    fn history_reopens_newest_first_and_keeps_only_ten_entries() {
        let mut history = ClosedTabHistory::default();
        for value in 0..12 {
            history.record(value);
        }
        assert_eq!(ClosedTabHistory::<u8>::LIMIT, 10);
        assert_eq!(history.reopen(), Some(11));
        assert_eq!(history.reopen(), Some(10));
        for _ in 0..8 {
            history.reopen();
        }
        assert_eq!(history.reopen(), None);
        assert!(history.is_empty());
    }
}

#[cfg(test)]
mod background_activity_tests {
    use super::{should_mark_background_activity, BellMode};

    #[test]
    fn background_output_and_completion_mark_but_active_tabs_and_disabled_setting_do_not() {
        assert!(should_mark_background_activity(true, false, 1, false));
        assert!(should_mark_background_activity(true, false, 0, true));
        assert!(!should_mark_background_activity(true, true, 1, false));
        assert!(!should_mark_background_activity(false, false, 1, true));
        assert!(!should_mark_background_activity(true, false, 0, false));
    }

    #[test]
    fn bell_setting_selects_visual_and_sound_effects() {
        assert_eq!(
            BellMode::from_setting("off"),
            BellMode {
                visual: false,
                sound: false
            }
        );
        assert_eq!(
            BellMode::from_setting("visual"),
            BellMode {
                visual: true,
                sound: false
            }
        );
        assert_eq!(
            BellMode::from_setting("sound"),
            BellMode {
                visual: false,
                sound: true
            }
        );
        assert_eq!(
            BellMode::from_setting("both"),
            BellMode {
                visual: true,
                sound: true
            }
        );
        assert!(!BellMode::from_setting("off").enabled());
        assert!(BellMode::from_setting("visual").visual_flash(false));
        assert!(!BellMode::from_setting("visual").visual_flash(true));
    }
}

/// A **held** arrow: the direction and when the next step is due.
///
/// The arrows are the tab strip's two scroll buttons and the grid's two page arrows;
/// one struct holds either, because the rule is the same. The first step is the
/// press's own; this is the repeat. It is cleared by every release, wherever the
/// pointer is, because a release is not paired with a position.
pub(super) struct TabScrollHold {
    /// Which way the held arrow steps.
    ///
    /// `-1` is the **earlier** end and `1` the **later** one, in both legs of the gesture:
    /// for the tab strip's scroll buttons, `-1` moves towards the first tab and `1` towards
    /// the last, and for the grid's page arrows, `-1` is the previous page and `1` the next
    /// — the same two directions, because a page is a place along the axis a tab is too.
    /// The value is only ever read back into the leg that set it (`scroll_tabs_by` or
    /// `page_tiles_by`), and both clamp: a step that cannot move answers `false` and ends
    /// the hold, so no direction walks off its end.
    pub(super) direction: i32,
    /// When the next step is due.
    pub(super) next: std::time::Instant,
}

/// What a pane owns about the tab above it.
///
/// ## Why this is **not** a [`crate::chrome::Tab`]
///
/// `Tab` has an `active` flag, and `active` is a fact about the window's **selection**,
/// not about the pane: it changes when a different tab is clicked and nothing about the
/// pane changes. Storing it here would be a second source of truth that `tab_titles`
/// overwrites every frame — the exact defect this project's rules are about, and one
/// that was already half-there before the Home tab (`add_pane` cleared every
/// `p.tab.active`, and `tab_titles` ignored what it had cleared). The three fields below
/// are the ones a pane really knows.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PaneTab {
    /// The session's name as the window shows it: an alias, or "Local".
    pub(super) title: String,
    /// Which icon the strip draws, decided from the session when the pane was made.
    pub(super) kind: crate::chrome::SessionKind,
    /// Whether the session is **up**.
    pub(super) connected: bool,
}
impl TerminalApp {
    /// Sets or clears a session tab's display title and persists the layout.
    pub fn rename_tab(&mut self, session_tab: usize, title: Option<String>) -> bool {
        let Some(tab) = self.tabs.get_mut(session_tab) else {
            return false;
        };
        let title = title.map(|value| value.trim().to_string());
        if title
            .as_ref()
            .is_some_and(|value| value.is_empty() || value.chars().count() > 64)
        {
            return false;
        }
        tab.custom_title = title;
        self.layout_debounce.changed();
        true
    }

    /// Sets or clears one of the eight tab-strip accent colours.
    pub fn set_tab_color(&mut self, session_tab: usize, color: Option<&str>) -> bool {
        const COLORS: &[&str] = &[
            "red", "orange", "yellow", "green", "teal", "blue", "indigo", "gray",
        ];
        if color.is_some_and(|value| !COLORS.contains(&value)) {
            return false;
        }
        let Some(tab) = self.tabs.get_mut(session_tab) else {
            return false;
        };
        tab.color = color.map(str::to_string);
        self.layout_debounce.changed();
        true
    }

    /// Reopen the newest recently closed session tab, reconnecting each host
    /// pane through the ordinary retry path and restoring the original split tree.
    pub fn reopen_closed_tab(&mut self) -> bool {
        let Some(snapshot) = self.closed_tabs.reopen() else {
            self.note = tr!("status.no-closed-tab");
            return false;
        };
        let mut leaves = Vec::new();
        let tree =
            crate::layout::layout_to_node(&snapshot.layout.tree, &mut self.pane_ids, &mut leaves);
        let focused = crate::layout::focused_leaf(&tree, snapshot.layout.focused)
            .or_else(|| tree.leaves().first().copied());
        let start = self.panes.len();
        for (index, (id, facts)) in leaves.iter().enumerate() {
            let (session, retry_button) = self.session_for_restored(facts);
            let mut pane = Pane::new(
                *id,
                session,
                facts.title.clone(),
                None,
                facts.origin.clone(),
            );
            pane.retry_button = retry_button;
            pane.target = snapshot.targets.get(index).cloned().flatten();
            if facts.origin.is_host() {
                pane.tab.connected = false;
            }
            self.panes.push(pane);
        }
        let Some(focused) = focused else {
            self.panes.truncate(start);
            self.note = tr!("status.closed-tab-unavailable");
            return false;
        };
        let session_index = self.tabs.len();
        self.tabs.push(Tab {
            id: self.tab_ids.allocate(),
            tree,
            focused,
            attention: false,
            custom_title: None,
            color: None,
        });
        self.broadcast_tabs.insert(session_index);
        self.applied.clear();
        self.note_active_tab(crate::tabs::tab_of_session(self.home_tab(), session_index));
        self.scroll_active_tab_into_view();
        for index in start..self.panes.len() {
            if self.is_placeholder(index) {
                self.connect_placeholder(index);
            }
        }
        self.request_redraw();
        true
    }

    // -- the tabs' scroll window ---------------------------------

    /// How far the tab strip is scrolled.
    ///
    /// The **requested** anchor, which every path that sets it has already clamped
    /// against the strip's own maxima; the hit map clamps it once more for drawing.
    pub fn tab_scroll(&self) -> usize {
        self.tab_scroll
    }
}
impl TerminalApp {
    /// A press on one of the strip's **scroll arrows**.
    ///
    /// The first step is **now** and the hold's clock starts from it, so a click moves
    /// one tab and a held press repeats. `direction` is `-1` towards the first tab and
    /// `1` towards the last.
    pub(super) fn press_tab_scroll_arrow(&mut self, direction: i32) {
        self.scroll_tabs_by(direction);
        self.tab_scroll_hold = Some(TabScrollHold {
            direction,
            next: std::time::Instant::now()
                + std::time::Duration::from_millis(TAB_SCROLL_REPEAT_MS),
        });
    }

    /// The next step of a **held** arrow, if one is due.
    ///
    /// Called from `tick`, which is the window's only clock: the repeat is noticed on
    /// a frame, and `about_to_wait` shortens the sleep to the moment it is due so the
    /// arrow moves at 120 ms rather than at the frame cap.
    pub(super) fn tick_tab_scroll_hold(&mut self, now: std::time::Instant) -> bool {
        let Some(hold) = &self.tab_scroll_hold else {
            return false;
        };
        if now < hold.next {
            return false;
        }
        let direction = hold.direction;
        if !self.scroll_tabs_by(direction) {
            // The window is at an end: a repeat that cannot move is a timer that
            // wakes the window for nothing, so the hold ends here.
            self.tab_scroll_hold = None;
            return false;
        }
        self.tab_scroll_hold = Some(TabScrollHold {
            direction,
            next: now + std::time::Duration::from_millis(TAB_SCROLL_REPEAT_MS),
        });
        true
    }

    /// When a **held** arrow's next step is due, for the loop's deadline.
    ///
    /// Private: the only product reader is `about_to_wait`. The seam a test uses is
    /// the `_for_test` accessor below, so this one is not a promise to a caller.
    pub(super) fn tab_scroll_hold_deadline(&self) -> Option<std::time::Instant> {
        self.tab_scroll_hold.as_ref().map(|hold| hold.next)
    }

    /// The **same instant**, for a test that drives [`Self::tick_held_arrows_at`].
    ///
    /// `#[doc(hidden)]` and named `_for_test`, like [`Self::place_image_for_test`]:
    /// the instant is a seam for a test, not part of the crate's API, and the
    /// product reads the private accessor above. A test needs the app's own deadline
    /// because an instant it computed itself (from
    /// [`TAB_SCROLL_REPEAT_MS`](crate::app::TAB_SCROLL_REPEAT_MS), say) would drift
    /// from the one the repeat actually re-arms to.
    #[doc(hidden)]
    pub fn tab_scroll_hold_deadline_for_test(&self) -> Option<std::time::Instant> {
        self.tab_scroll_hold_deadline()
    }

    /// The **held arrows'** repeat, at `now`: the tab strip's arrow and the grid's
    /// page arrow.
    ///
    /// Public, and with the moment as an argument, for the reason
    /// [`Self::keybindings_expire`] is: whether the repeat is *timed* is a fact about
    /// the clock, and a test that proves it by sleeping has to sleep **past** the
    /// deadline and then hope no frame was due in between — which is exactly how
    /// `tab_scroll.rs` failed in the full suite, where a stalled scheduler is normal.
    /// With the moment in hand a test can tick one millisecond before the deadline,
    /// on it, and between two of them, and the answer is the same on an idle machine
    /// and a loaded one.
    ///
    /// The clock itself stays the window's: [`Self::tick`] is the only product caller
    /// and it passes `Instant::now()`.
    pub fn tick_held_arrows_at(&mut self, now: std::time::Instant) -> bool {
        // One instant for both arrows, and one `now()` in the caller: they are the
        // same gesture on the same clock, so a stall between two readings of the
        // clock must not land between them.
        let tabs = self.tick_tab_scroll_hold(now);
        let pages = self.tick_tile_page_hold(now);
        tabs || pages
    }
}
impl TerminalApp {
    /// The **session tab** the window is showing, and `None` on the Home tab.
    ///
    /// The strip's index and the session tab's index are two numbers whenever the
    /// Home tab is on, and this is the one door between them.
    pub(super) fn active_session_tab(&self) -> Option<usize> {
        let index = self.active_tab.checked_sub(usize::from(self.home_tab()))?;
        (index < self.tabs.len()).then_some(index)
    }

    /// The **session tab** a pane belongs to, and `None` when the window does not
    /// hold the pane.
    pub(super) fn session_tab_of_pane(&self, index: usize) -> Option<usize> {
        let id = self.panes.get(index)?.id;
        self.tabs.iter().position(|tab| tab.tree.contains(id))
    }

    /// The window's index of the pane with the identity `id`.
    ///
    /// A **scan**, and not a map: a window holds a handful of panes and a map of
    /// them would be a second list that has to be kept in step with the first.
    pub(super) fn pane_index_of(&self, id: crate::pane_tree::PaneId) -> Option<usize> {
        self.panes.iter().position(|pane| pane.id == id)
    }

    /// How many **session tabs** the strip shows — the tabs that are not
    /// Home and not a page.
    ///
    /// The pages come **after** the sessions, so a page's tab index is this
    /// number (plus Home, when it is on) and the sessions keep their own
    /// indices whatever pages are open.
    pub fn session_tab_count(&self) -> usize {
        self.tabs.len()
    }

    /// How many **tabs** the strip shows, Home included.
    ///
    /// The number of panes is a different fact — a tab may hold several — and the
    /// two are asked apart by name everywhere they are used.
    pub fn tab_count(&self) -> usize {
        crate::tabs::tab_count(self.home_tab(), self.tabs.len(), self.pages())
    }

    /// The **pages** the strip holds — the Settings page, the Files page and
    /// the Help page.
    ///
    /// One value and not three flags: the strip's arithmetic reads all of
    /// them at once, and a call site that spelled them out could swap two.
    pub fn pages(&self) -> crate::tabs::Pages {
        crate::tabs::Pages {
            settings: self.settings_tab,
            files: self.files_tab,
            help: self.help_tab,
            diagnostics: self.diagnostics.is_some(),
            commands: self.commands_page.is_some(),
            // The **form page**: its tab is in the strip while the page is
            // open as a page.
            form: self.panel_container == PanelContainer::Page && self.modal.is_some(),
            // The **Hosts page** and the **Keybindings page**: their tabs
            // are in the strip while they are open.
            hosts: self.hosts_page.is_some(),
            keybindings: self.keybindings_page.is_some(),
        }
    }

    /// Whether the tab strip carries the pinned **Home** tab — `ui.home_tab`.
    ///
    /// Read from the chrome config the caller resolved rather than stored again, so
    /// there is one answer to "is Home on" in the window and it is the one the schema
    /// gave.
    pub fn home_tab(&self) -> bool {
        self.chrome.home_tab
    }
}
impl TerminalApp {
    /// The tab the strip's **cursor** is on, while the strip has the
    /// keyboard.
    ///
    /// `None` when the strip does not have the keyboard, which is what makes
    /// `Some` a claim the painter and a test can both read.
    pub fn tab_cursor(&self) -> Option<usize> {
        self.tab_cursor
    }

    /// Moves the active tab one place along the strip, **wrapping round**.
    ///
    /// The cycle runs over the strip's tabs — the pinned **Home** tab included
    /// when [`Self::home_tab`] is on — because the strip is what the cycle moves
    /// along, and a cycle that skipped a tab the person can see would be a
    /// surprise.
    ///
    /// `forward` is `true` for the next tab and `false` for the previous one.
    pub fn cycle_tab(&mut self, forward: bool) -> bool {
        let count = self.tab_count();
        if count == 0 {
            return false;
        }
        let current = self.active_tab.min(count - 1);
        let next = if forward {
            (current + 1) % count
        } else {
            (current + count - 1) % count
        };
        self.select_tab(next)
    }
}
impl TerminalApp {
    /// Opens a **local** shell in a new tab, as the `+` button does.
    ///
    /// Returns whether one was opened: spawning a shell can fail (no `SHELL`, a full
    /// process table), and a button that silently does nothing is the defect this
    /// project keeps finding. The reason goes in the status strip, which is the one
    /// place in the window that says what just happened.
    pub fn open_local_tab(&mut self) -> bool {
        let plan = self.local_shell_plan.clone();
        self.open_local_tab_with_plan(&plan)
    }

    /// Opens the next local tab with the selector's one-tab choice.
    pub fn open_selected_local_tab(&mut self) -> bool {
        let Some(choice) = self
            .local_shell_choices
            .get(self.local_shell_choice_selected)
        else {
            return self.open_local_tab();
        };
        let Some(plan) =
            crate::session::plan_for_local_shell_choice(choice, &self.local_shell_plan)
        else {
            self.note = tr!("local-shell.choice-unavailable").to_string();
            return false;
        };
        self.open_local_tab_with_plan(&plan)
    }

    /// Opens one local tab with a one-tab shell override. The window's
    /// configured default remains the plan used by every ordinary `+` action.
    pub fn open_local_tab_with_plan(&mut self, plan: &crate::session::ShellPlan) -> bool {
        let Some((cols, rows)) = self.grid_for_new_pane() else {
            self.note = tr!("status.window-size-unknown");
            return false;
        };
        match crate::session::Session::spawn_with_plan(
            plan,
            cols,
            rows,
            self.terminal_config.clone(),
        ) {
            Ok(mut session) => {
                let spawn_note = session.take_spawn_note();
                self.add_pane(session, tr!("pane.local").to_string());
                if let Some(note) = spawn_note {
                    self.note = note;
                }
                true
            }
            Err(e) => {
                self.note = tr!("status.local-shell-failed", "e" => &e.to_string());
                false
            }
        }
    }

    // ── The serial console ───────────────────────────────

    /// Hands the window the **devices** the sidebar's *Serial* section
    /// offers.
    ///
    /// The window reads no file and no device list of its own: the caller
    /// reads `serial_profiles.toml` and the enumeration and hands the
    /// devices over. A window nobody wired up has no *Serial* section and
    /// says so when a serial row is pressed.
    pub fn with_serial_targets(
        mut self,
        targets: Vec<crate::serial_transport::SerialTarget>,
    ) -> Self {
        self.serial_targets = targets;
        self
    }

    /// Hands the window the **rules** a serial session runs with.
    ///
    /// `serial.echo`, `serial.line_mode`, `serial.auto_reconnect` and
    /// `serial.reconnect_delay_ms` — read by the caller, for the same reason
    /// the devices are.
    pub fn with_serial_setup(mut self, setup: crate::serial_transport::SerialSetup) -> Self {
        self.serial_setup = setup;
        self
    }

    /// The device a **row** names, when the row is a serial one.
    ///
    /// The row's **label** is the key: the tree says "switch-1" and the
    /// window looks the label up, so a row and a device cannot drift apart.
    pub(super) fn serial_target_of(
        &self,
        label: &str,
    ) -> Option<&crate::serial_transport::SerialTarget> {
        self.serial_targets
            .iter()
            .find(|target| target.label == label)
    }

    /// Opens a **serial device** in a new tab.
    ///
    /// The device is opened **before** the pane is made: a device that is not
    /// there must not leave a tab that shows nothing, and the reason goes on
    /// the status strip.
    ///
    /// The tab is an **ordinary tab** — a `TabKind::Session` with a different
    /// transport — and not a new kind of tab: the strip, the grid, the key
    /// handling and the scrollback are the same for a device as for a shell.
    pub fn open_serial_tab(&mut self, target: &crate::serial_transport::SerialTarget) -> bool {
        let Some((cols, rows)) = self.grid_for_new_pane() else {
            self.note = tr!("status.window-size-unknown");
            return false;
        };
        let port = match crate::serial_transport::open_platform_port(&target.port, &target.line) {
            Ok(port) => port,
            Err(error) => {
                self.note = tr!(
                    "serial.open-failed",
                    "port" => target.port.as_str(),
                    "reason" => error.to_string().as_str()
                );
                return false;
            }
        };
        // The **log** the session writes, when `serial.log_enabled` is on: the
        // bytes the device sends are recorded in the file the settings name,
        // in the crate's own format — the same log the command line writes.
        let log = self.open_the_serial_log(&target.port);
        // The **opener** is the platform's own `open`, so a port that is
        // reopened after a disconnection is opened exactly like the first one.
        let mut session = emuterra_serial::SerialSession::new(
            port,
            self.serial_setup.session,
            crate::serial_transport::open_platform_port,
        );
        if let Some(log) = log {
            session = session.with_log(log);
        }
        let transport = crate::serial_transport::SerialTransport::new(session);
        let session = crate::session::Session::from_transport_with_config(
            Box::new(transport),
            cols,
            rows,
            self.terminal_config.clone(),
        );
        self.add_pane(session, target.label.clone());
        true
    }

    /// **Opens the log a serial session on that device would write.**
    ///
    /// The file is the crate's own (`emuterra_serial::SerialLog`) and the
    /// rules are the settings' (`serial.log_enabled`, `serial.log_path`,
    /// `serial.log_format`), read by the caller and handed over — the window
    /// owns **no** settings.
    ///
    /// A log that cannot be opened is **said** on the strip and the session
    /// opens anyway: a person who asked for a log and did not get one is told
    /// so, and the device is still a device.
    pub fn open_the_serial_log(&mut self, port: &str) -> Option<emuterra_serial::SerialLog> {
        match self.serial_setup.log.open(port) {
            Ok(log) => log,
            Err(error) => {
                let reason = error.to_string();
                self.note = tr!(
                    "serial.log-failed",
                    "port" => port,
                    "reason" => reason.as_str()
                )
                .to_string();
                None
            }
        }
    }

    /// Opens the device a **sidebar row** names.
    ///
    /// The row's label is the key the devices were installed under, and a
    /// row whose device the window was not given is **said** and not opened:
    /// a row that opens nothing is a row that lies.
    pub(super) fn open_serial_row(&mut self, label: &str) -> bool {
        let Some(target) = self.serial_target_of(label).cloned() else {
            self.note = tr!("serial.unknown-device", "device" => label);
            return false;
        };
        self.open_serial_tab(&target)
    }
}
impl TerminalApp {
    /// Closes **every** tab and page of this window and leaves the window open.
    ///
    /// A live remote session anywhere asks once for all of them, under the
    /// setting that makes a single tab ask.
    pub fn close_all_tabs(&mut self) {
        if (0..self.tabs.len()).any(|session| self.tab_close_needs_confirm(session)) {
            self.ask_close_confirm(CloseScope::AllTabs);
            return;
        }
        self.close_all_tabs_now();
    }

    /// [`Self::close_all_tabs`] after the question, when there was one.
    ///
    /// The window never goes with its tabs here. The Home tab is what is left;
    /// a window without one gets a new local shell **before** the others close,
    /// and when that shell cannot start nothing is closed.
    pub(super) fn close_all_tabs_now(&mut self) {
        let home = self.home_tab();
        let sessions = self.tabs.len();
        let pages =
            crate::tabs::tab_count(home, sessions, self.pages()) - sessions - usize::from(home);
        if sessions + pages == 0 {
            self.note = tr!("status.no-tabs-to-close");
            return;
        }
        let mut keep = usize::from(home);
        if !home && sessions > 0 {
            if !self.open_local_tab() {
                return;
            }
            // The new tab may stand anywhere in the strip; it is the active one.
            let fresh = self.active_tab;
            for strip in (0..self.tabs.len()).rev().filter(|strip| *strip != fresh) {
                self.close_tab_now(strip);
            }
            keep = 1;
        } else if !home {
            // Pages only, and nothing under them to go back to.
            keep = 0;
        }
        // Highest first, so an index is still right when its turn comes.
        let count = crate::tabs::tab_count(home, self.tabs.len(), self.pages());
        for strip in (keep..count).rev() {
            self.close_tab_now(strip);
        }
        self.request_redraw();
    }

    /// [`Self::close_tab`] after the question, when there was one.
    pub(super) fn close_tab_now(&mut self, tab: usize) {
        // The page's tab is its own kind, and its cross closes the page and not a
        // session. The one door, so `Ctrl+W`, the cross and `Delete` in the strip
        // all close it the same way.
        //
        // The door is **one** function for every page, and not one copy per page —
        // the pages are five today and ten more are coming, and five copies of the
        // same rule are five places where it can rot.
        let kind = crate::tabs::tab_at(self.home_tab(), self.tabs.len(), self.pages(), tab);
        if let Some(crate::tabs::TabKind::Session(session_index)) = kind {
            if let Some(session) = self.tabs.get(session_index) {
                let leaves = session.tree.leaves();
                let tree = crate::layout::node_to_layout(&session.tree, |id| {
                    let pane = self.panes.iter().find(|pane| pane.id == id)?;
                    Some(crate::layout::LeafFacts {
                        title: pane.tab.title.clone(),
                        origin: pane.origin.clone(),
                    })
                });
                if let Some(tree) = tree {
                    let focused = leaves
                        .iter()
                        .position(|id| *id == session.focused)
                        .unwrap_or(0);
                    let targets = leaves
                        .iter()
                        .map(|id| {
                            self.panes
                                .iter()
                                .find(|pane| pane.id == *id)
                                .and_then(|pane| pane.target.clone())
                        })
                        .collect();
                    self.closed_tabs.record(ClosedTabSnapshot {
                        layout: emuterra_session::layout::TabLayout {
                            focused,
                            tree,
                            custom_title: None,
                            color: None,
                        },
                        targets,
                    });
                }
            }
        }
        if let Some(kind) = kind {
            if self.close_page_tab(kind) {
                return;
            }
        }
        let Some(session) = kind.and_then(|k| k.session()) else {
            return;
        };
        let ids = self
            .tabs
            .get(session)
            .map(|tab| tab.tree.leaves())
            .unwrap_or_default();
        // The panes of the tab, **highest index first**: closing a pane shifts the
        // ones below it down by one, and the indices collected here have to stay
        // right.
        let mut indices: Vec<usize> = ids
            .iter()
            .filter_map(|id| self.pane_index_of(*id))
            .collect();
        indices.sort_unstable();
        indices.reverse();
        for index in indices {
            self.close_pane(index);
        }
        // The flag **and** the release of any worker waiting on a question, through
        // the one writer of `closing_requested`.
        if self.panes.is_empty() && !self.home_tab() {
            self.request_close();
        }
    }

    /// Closes the **page** whose tab is `kind` — **one door for every page**.
    ///
    /// The page's tab and the page's own `✕` are the same thing: closing
    /// either closes the page, and the **terminal's tab is untouched** — a
    /// page owns no session, so there is no session to close.
    ///
    /// `false` for the kinds that are not pages, so the caller can go on to
    /// the session branch.
    pub fn close_page_tab(&mut self, kind: crate::tabs::TabKind) -> bool {
        match kind {
            crate::tabs::TabKind::Settings => self.close_settings_tab(),
            crate::tabs::TabKind::Files => self.close_files_tab(),
            crate::tabs::TabKind::Help => self.close_help_tab(),
            crate::tabs::TabKind::Diagnostics => self.close_diagnostics_tab(),
            crate::tabs::TabKind::Commands => self.close_commands_tab(),
            // The **form page**: the ten purposes that are not questions and
            // became pages. Its tab is the page, and closing it closes the
            // page — the terminal's tab is untouched.
            crate::tabs::TabKind::Form => self.close_form_page(),
            _ => false,
        }
    }

    /// Closes the **form page** — its `✕`, its tab's cross, and the button
    /// that ends the form.
    ///
    /// The **terminal's tab is untouched**: a page owns no session, so there
    /// is no session to close.
    pub fn close_form_page(&mut self) -> bool {
        if self.form_page_tab_index().is_none() {
            return false;
        }
        // `close_modal` is the **one door**: it clears the panel, the state
        // that went with it, and the page's own tab.
        self.close_modal();
        true
    }

    /// *Single terminal mode*: the **active tab** goes back to one pane.
    ///
    /// Every pane but the tab's focused one is closed through [`Self::close_pane`],
    /// highest index first so the indices stay right — the same rule [`Self::close_tab`]
    /// uses. The focused pane is the one that **survives**, and the tab is not closed:
    /// closing the tab would be *Close tab*, which is a different row.
    ///
    /// Returns whether a pane was closed, so the caller can tell "the tab was already
    /// single" from "the tab was cut down".
    pub fn single_terminal_mode(&mut self) -> bool {
        let Some(tab_index) = self.active_session_tab() else {
            self.note = tr!("status.single-mode-no-panes");
            return false;
        };
        let focused = self.tabs[tab_index].focused;
        let mut others: Vec<usize> = self.tabs[tab_index]
            .tree
            .leaves()
            .into_iter()
            .filter(|id| *id != focused)
            .filter_map(|id| self.pane_index_of(id))
            .collect();
        others.sort_unstable();
        others.reverse();
        let closed = !others.is_empty();
        for index in others {
            self.close_pane(index);
        }
        self.note = if closed {
            tr!("status.single-mode-one-pane")
        } else {
            tr!("status.single-mode-already-one")
        };
        self.request_redraw();
        closed
    }

    /// Moves the session tab at strip position `from` to position `to`
    /// (dragging a tab along the strip). Both must be session tabs: the Home
    /// tab is pinned and the pages stay after the sessions. Whether it moved.
    pub fn move_tab(&mut self, from: usize, to: usize) -> bool {
        let home = self.home_tab();
        let offset = usize::from(home);
        let count = self.tabs.len();
        let session = |i: usize| (i >= offset && i - offset < count).then(|| i - offset);
        let (Some(f), Some(t)) = (session(from), session(to)) else {
            return false;
        };
        if f == t {
            return false;
        }
        // Where an index lands after the tab at `f` is taken out and put at `t`.
        let remap = |i: usize| {
            if i == f {
                t
            } else if f < t && i > f && i <= t {
                i - 1
            } else if f > t && i >= t && i < f {
                i + 1
            } else {
                i
            }
        };
        let moved = self.tabs.remove(f);
        self.tabs.insert(t, moved);
        self.broadcast_tabs = self.broadcast_tabs.iter().map(|i| remap(*i)).collect();
        if let Some(active) = session(self.active_tab) {
            self.active_tab = remap(active) + offset;
        }
        if let Some(cursor) = self.tab_cursor.and_then(session) {
            self.tab_cursor = Some(remap(cursor) + offset);
        }
        self.request_redraw();
        true
    }
}
