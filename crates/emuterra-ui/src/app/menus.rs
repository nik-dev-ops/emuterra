use super::*;

/// The toolbar's buttons, left-hand group then the right-hand button.
///
/// Each one carries the button's **key** — the identity the tables key on — and
/// the **sentence** it draws, which is the catalogue's, in the person's
/// language.
pub(super) fn toolbar_buttons() -> Vec<chrome::ToolbarButton> {
    chrome::toolbar_buttons()
}

/// The row of the context menu that **opens** the "Syntax highlighting"
/// submenu.
pub fn syntax_row() -> usize {
    crate::context_menu::ITEMS
        .iter()
        .position(|i| i.action == crate::context_menu::ContextAction::SyntaxHighlighting)
        .expect("the context menu has a Syntax highlighting row")
}
impl TerminalApp {
    /// `Shift+F10` opens the **tree's menu** on the selected row.
    ///
    /// ## Why this chord
    ///
    /// It is the chord every tree and every file manager uses for "the menu of
    /// this row", and it is the **only** way the tree's menu is reachable
    /// without a mouse: the menu is over the tree, and a person who chose a
    /// row with the keyboard must be able to act on it with the keyboard.
    ///
    /// ## Where the menu opens
    ///
    /// **At the row** — the position comes from the hit map's own band, so the
    /// menu is where the row is drawn and not where the pointer happens to
    /// be. A row that is scrolled out of sight has no band, and the menu opens
    /// at the sidebar's top-left corner instead of nowhere.
    pub fn tree_menu_key(&mut self, key: Key) -> bool {
        if !(key.shift && !key.ctrl && !key.alt && key.code == KeyCode::F(10)) {
            return false;
        }
        let Some(i) = self.selected_row else {
            self.note = tr!("status.no-row-selected");
            return true;
        };
        let at = self.tree_row_position(i);
        self.open_context_menu(at);
        true
    }

    /// Where a tree row **is**, in pixels.
    pub(super) fn tree_row_position(&self, i: usize) -> (f32, f32) {
        if let Some(hits) = self.hits.as_ref() {
            if let Some(spot) = hits
                .tree_rows
                .iter()
                .find(|s| s.hit == chrome::Hit::TreeRow(i))
            {
                return (spot.band.x + 8.0, spot.band.y + spot.band.h / 2.0);
            }
        }
        let sidebar = chrome::layout(self.last_size, &self.chrome).sidebar;
        (sidebar.x + 8.0, sidebar.y + 8.0)
    }

    /// The **rows** of the open context menu, and whether one is open.
    ///
    /// It is the menu's own table and not a copy of it, so a test that asks
    /// "which rows are on the screen" gets the answer the painter draws.
    pub fn context_menu(&self) -> Option<&'static [crate::context_menu::ContextItem]> {
        self.context.as_ref().map(|c| c.rows.items())
    }

    /// The indices of the open context menu's **disabled** rows.
    pub fn context_disabled_rows(&self) -> &[usize] {
        self.context
            .as_ref()
            .map_or(&[], |c| c.disabled_rows.as_slice())
    }

    /// The **hint column** of a row of the open context menu — the words beside
    /// it: its chord, its phase, or — for a row that is disabled — the reason
    /// it cannot be pressed.
    ///
    /// The **painter's** own row and not the table's, so a test that asks
    /// "what does the column say" gets the answer the person reads.
    pub fn context_row_hint(&self, index: usize) -> Option<String> {
        use crate::context_menu::MenuRow;
        let open = self.context.as_ref()?;
        let rows = chrome::context_menu_rows(open);
        rows.get(index)?.hint().map(str::to_string)
    }
}
impl TerminalApp {
    /// Whether the open menu is the **tree's** own menu.
    ///
    /// It is a **separate** answer from [`Self::context_menu`] because the
    /// tree's menu is opened by a **right-click over the sidebar**, and a
    /// window that answered "the terminal's menu" for a right-click over the
    /// empty space of a tree would be offering *Copy* over a tree.
    pub fn tree_menu_is_open(&self) -> bool {
        self.context
            .as_ref()
            .is_some_and(|c| matches!(c.rows, crate::context_menu::Rows::TreeEmpty))
    }
}
impl TerminalApp {
    /// Runs the action for a click on a menu item or a toolbar button.
    ///
    /// The hit is taken as a **value** rather than a point because a test cannot aim:
    /// the map's bands move with the window, and a test that recomputes them is
    /// testing the arithmetic instead of the behaviour. The click handler calls this
    /// with the hit it already has, so there is one path.
    pub fn click_menu_or_toolbar(&mut self, hit: chrome::Hit) {
        match hit {
            chrome::Hit::MenuItem(i) => {
                if let Some(name) = self.menu_or_toolbar_label(chrome::ChromeSource::Menu, i) {
                    self.run_chrome_action(chrome::ChromeSource::Menu, &name);
                }
            }
            chrome::Hit::ToolbarButton(i) => {
                if let Some(key) = self.menu_or_toolbar_key(chrome::ChromeSource::Toolbar, i) {
                    self.run_chrome_action(chrome::ChromeSource::Toolbar, &key);
                }
            }
            _ => {}
        }
    }

    /// The label of the `i`-th menu item or toolbar button, as the window drew it.
    ///
    /// The lists are the same constants `hit_map` used, in the same order, so an index
    /// from the map and a label from here cannot be off by one — which is the whole
    /// reason the table is keyed by the label.
    ///
    /// ## The **English** label, and not the drawn one
    ///
    /// The sentence a person reads is the catalogue's, and it changes with the
    /// language. This is the **English** one, because the callers are **tools**:
    /// the hit dump prints it, and a script that drives the window reads it. A
    /// dump that printed *Pomoć* would be a dump no script could match by name.
    pub fn menu_or_toolbar_label(&self, source: chrome::ChromeSource, i: usize) -> Option<String> {
        match source {
            chrome::ChromeSource::Menu => chrome::MENU_ITEMS.get(i).map(|s| (*s).to_string()),
            chrome::ChromeSource::Toolbar => self
                .menu_or_toolbar_key(chrome::ChromeSource::Toolbar, i)
                .and_then(|key| emuterra_session::i18n::english_text(&key)),
        }
    }

    /// The **identity** of the `i`-th menu item or toolbar button.
    ///
    /// The menu bar's identity is its English word and the toolbar's is its
    /// **key** — the tables key on it, and the drawn sentence is the
    /// catalogue's and is not an identity at all.
    pub fn menu_or_toolbar_key(&self, source: chrome::ChromeSource, i: usize) -> Option<String> {
        // The map builds the toolbar as `TOOLBAR_ITEMS` then `TOOLBAR_RIGHT`, in that
        // order, so the index is split the same way. Written out rather than chained
        // into one slice: a concatenation would allocate on every click for no gain,
        // and the split is the one thing that has to agree with `hit_map`.
        match source {
            chrome::ChromeSource::Menu => chrome::MENU_ITEMS.get(i).map(|s| (*s).to_string()),
            chrome::ChromeSource::Toolbar => chrome::toolbar_key(i).map(str::to_string),
        }
    }

    /// Opens the menu bar's drop-down for `label`, under the label itself.
    ///
    /// ## Where it opens
    ///
    /// **Under the label that was clicked**, and not at the pointer: a menu bar's
    /// menus drop from their own labels, every application that has one agrees, and
    /// a menu that opened somewhere else would be a panel a person has to hunt for.
    ///
    /// The **context menu is closed** on the way in, because the two are different
    /// panels and a window with two panels over it has no answer to "what does the
    /// keyboard do now".
    pub fn open_menu_bar(&mut self, label: &str) -> bool {
        let at = self.menu_bar_origin(label);
        let state = crate::menu_bar::MenuBarState {
            sidebar_visible: !self.chrome.sidebar_collapsed,
            recording: self.is_recording(),
        };
        let Some(open) = crate::menu_bar::OpenMenu::open(label, at, &self.bindings, &state) else {
            self.note = tr!("status.no-such-menu", "label" => label);
            return false;
        };
        self.context = None;
        self.context_pane = None;
        self.menu_bar = Some(open);
        // Clearing it here is what makes every other opener (the keyboard's
        // `Left`/`Right`, a menu row, the click itself) mean "by a click", and
        // it is the reason no path has to remember to clear it: **opening** a
        // menu is the only thing that sets the flag.
        self.menu_bar_opened_by_hover = false;
        true
    }

    /// Opens the menu bar's **first** menu from the keyboard, with its first enabled
    /// row highlighted.
    ///
    /// The first label of [`chrome::MENU_ITEMS`] and not a name written here: the bar
    /// is one table, and a keyboard start that named `"Terminal"` would stay on the
    /// left of the bar if the bar were reordered. The row is
    /// [`crate::menu_bar::OpenMenu::select_first_enabled`]'s, so "first enabled" is
    /// one rule; a menu with no enabled row at all says so in the status strip,
    /// because a key that opens a menu nobody can use is a key that did nothing.
    pub fn open_menu_bar_from_keyboard(&mut self) -> bool {
        let Some(label) = chrome::MENU_ITEMS.first().copied() else {
            self.note = tr!("status.no-menus");
            return false;
        };
        self.open_menu_bar_from_keyboard_at(label)
    }

    /// Opens the menu `label` from the keyboard, with its first enabled row
    /// highlighted.
    ///
    /// The shared half of [`Self::open_menu_bar_from_keyboard`] (`Ctrl+F10`, the
    /// bar's first menu) and the **mnemonic** path: both land on a menu with the
    /// keyboard, so both highlight
    /// [`crate::menu_bar::OpenMenu::select_first_enabled`]'s row and both report
    /// a menu with no enabled row in the status strip. One rule, two doors.
    pub(super) fn open_menu_bar_from_keyboard_at(&mut self, label: &str) -> bool {
        if !self.open_menu_bar(label) {
            return false;
        }
        let selected = self
            .menu_bar
            .as_mut()
            .and_then(|open| open.select_first_enabled());
        if selected.is_none() {
            self.note = tr!("status.row-not-built", "label" => label);
        }
        selected.is_some()
    }

    /// The row the **open** drop-down has highlighted, if any.
    pub fn open_menu_selected(&self) -> Option<usize> {
        self.menu_bar.as_ref().and_then(|open| open.selected)
    }

    /// Moves the open drop-down to the **neighbouring** menu, if there is one.
    ///
    /// The keyboard's `Left` and `Right`, and the same rule the pointer's hover
    /// uses: the bar's order is the order the keyboard walks (see
    /// [`crate::menu_bar::neighbour`]), and a bar that wrapped round would put
    /// `Help` next to `Terminal`.
    ///
    /// `false` when there is no neighbour — at the end of the bar — and the open
    /// menu then **stays open**, because a key that has nowhere to go does not
    /// close what is showing.
    pub fn switch_open_menu(&mut self, step: isize) -> bool {
        let Some(label) = self
            .menu_bar
            .as_ref()
            .and_then(|open| crate::menu_bar::neighbour(open.label, step))
        else {
            return false;
        };
        self.open_menu_bar(label)
    }

    /// The menu-bar **label** under a point, or `None` when the point is not on one.
    ///
    /// The **hit map's** answer and not a second piece of arithmetic: the label is
    /// drawn where the map says it is, and a click is answered where the map says
    /// it is — the two cannot disagree because there is only one of them.
    pub fn menu_bar_label_at(&self, at: (f32, f32)) -> Option<&'static str> {
        let map = self.hits.as_ref()?;
        for spot in &map.menu {
            if at.0 >= spot.band.x
                && at.0 < spot.band.x + spot.band.w
                && at.1 >= spot.band.y
                && at.1 < spot.band.y + spot.band.h
            {
                if let chrome::Hit::MenuItem(i) = spot.hit {
                    return chrome::MENU_ITEMS.get(i).copied();
                }
            }
        }
        None
    }

    /// Where the drop-down for `label` opens: the label's own left edge, under the bar.
    pub(super) fn menu_bar_origin(&self, label: &str) -> (f32, f32) {
        let l = self.layout_for(self.size_now());
        let x = chrome::MENU_ITEMS
            .iter()
            .position(|l| *l == label)
            .and_then(|i| {
                self.hits
                    .as_ref()
                    .and_then(|m| m.menu.iter().find(|s| s.hit == chrome::Hit::MenuItem(i)))
            })
            .map(|s| s.band.x)
            .unwrap_or(l.menu_bar.x);
        (x, l.menu_bar.y + l.menu_bar.h)
    }

    /// Whether the menu bar's drop-down is open, and which one.
    pub fn menu_bar_is_open(&self) -> bool {
        self.menu_bar.is_some()
    }

    /// The label of the open drop-down, or `None` when none is open.
    pub fn open_menu_label(&self) -> Option<&'static str> {
        self.menu_bar.as_ref().map(|m| m.label)
    }

    /// The rows of the open drop-down, as the window drew them.
    pub fn open_menu_rows(&self) -> Vec<crate::menu_bar::MenuBarRow> {
        self.menu_bar
            .as_ref()
            .map(|m| m.rows.clone())
            .unwrap_or_default()
    }

    /// The keys of the open **menu-bar drop-down**.
    ///
    /// ## The same rule as the context menu's, plus a row's letter
    ///
    /// `Esc` closes it, `Up`/`Down` move the highlight, `Enter` chooses the
    /// highlighted row, a **bare letter reaches the row that carries it**, and
    /// **every other key closes it and is consumed**.
    pub fn menu_bar_key(&mut self, key: Key) -> bool {
        if self.menu_bar.is_none() {
            return false;
        }
        // `Alt` + a mnemonic **switches** to that menu while one is open, the
        // way it does in every desktop menu bar. Consumed even if the target
        // has no enabled row: the key belonged to the bar, and closing the
        // panel instead would make a mnemonic a way out.
        if let Some(label) = mnemonic_menu_for(&key) {
            self.open_menu_bar_from_keyboard_at(label);
            return true;
        }
        // A **row's** own letter: the classic gesture is `Alt`+a letter to
        // **open** a menu and then a **bare** letter to reach a row, so the
        // row's letter is taken with or without `Alt`. The bar was asked first
        // and only answers an `Alt` press, so the two never compete: a row may
        // carry a letter the bar uses too. The letter **reaches** the row — it
        // takes the highlight, and `Enter` chooses it — which is the same thing
        // `Down` does, so the two cannot disagree about where the keyboard is. A
        // letter no row answers falls through to the key table and closes the
        // panel, the rule every other key has.
        if let Some(letter) = mnemonic_letter(&key) {
            if let Some(index) = self
                .menu_bar
                .as_ref()
                .and_then(|open| open.row_for_mnemonic(letter))
            {
                if let Some(open) = self.menu_bar.as_mut() {
                    open.selected = Some(index);
                }
                return true;
            }
        }
        // A **bare modifier** is not a key this menu owns: `key_from` gives a
        // named key it has no code for `KeyCode::F(0)` — `Alt` and `Shift` among
        // them — and the `_` arm below would close the panel on the press a
        // person makes to read the underlines. It is consumed, and the panel
        // stays open.
        if key.code == emuterra_termcore::KeyCode::F(0) {
            return true;
        }
        let chosen = match key.code {
            emuterra_termcore::KeyCode::Escape => None,
            emuterra_termcore::KeyCode::Up => {
                if let Some(open) = self.menu_bar.as_mut() {
                    open.move_up();
                }
                return true;
            }
            emuterra_termcore::KeyCode::Down => {
                if let Some(open) = self.menu_bar.as_mut() {
                    open.move_down();
                }
                return true;
            }
            // `Left` and `Right` move along the **bar**, the way they do in every
            // program with a menu bar. The menu stays open and the neighbour opens
            // in its place.
            //
            // The key is **consumed** even at the end of the bar, where there is no
            // neighbour: a key the open menu does not own must not reach the shell
            // underneath it.
            emuterra_termcore::KeyCode::Left => {
                self.switch_open_menu(-1);
                return true;
            }
            emuterra_termcore::KeyCode::Right => {
                self.switch_open_menu(1);
                return true;
            }
            emuterra_termcore::KeyCode::Enter => self.menu_bar.as_ref().and_then(|o| o.selected),
            // A key the menu does not own: the menu **closes** and the key is
            // **consumed** — the context menu's rule, for the same reason.
            _ => None,
        };
        // The row is read **before** the menu is closed, because the open menu is
        // where the rows are.
        //
        // `self.menu_bar = None` ran first, so `choose_menu_bar_row` — which
        // reads the open menu's rows — found nothing to choose, and `Enter`
        // closed the menu and did nothing else. The function's own doc has always
        // said that `Enter` chooses the highlighted row.
        let row = chosen.and_then(|i| {
            self.menu_bar
                .as_ref()
                .and_then(|open| open.rows.get(i))
                .cloned()
        });
        self.menu_bar = None;
        match row {
            Some(row) => {
                self.run_menu_bar_row(&row);
            }
            None => {
                self.note = tr!("status.menu-closed");
            }
        }
        true
    }

    /// Runs the row `i` of the open drop-down.
    ///
    /// A row that is **not built** says why and does nothing else — the honest form
    /// of "not yet", and the same answer the toolbar's `NotBuilt` buttons give.
    pub fn choose_menu_bar_row(&mut self, i: usize) -> bool {
        let Some(row) = self
            .menu_bar
            .as_ref()
            .and_then(|open| open.rows.get(i))
            .cloned()
        else {
            return false;
        };
        self.run_menu_bar_row(&row)
    }

    /// Runs **a row** of the drop-down — the open menu's own, or a copy of it.
    ///
    /// The row and not the index, because the keyboard's `Enter` reads the row
    /// **before** the menu is closed (see [`Self::menu_bar_key`]) and the click's
    /// path reads it while the menu is still open. One rule and two doors.
    pub(super) fn run_menu_bar_row(&mut self, row: &crate::menu_bar::MenuBarRow) -> bool {
        let action = row.action;
        let label = &row.label;
        if let Some(why) = row.disabled_reason() {
            self.note = tr!("status.named-with-reason", "name" => label, "reason" => why);
            return false;
        }
        self.run_chrome_action_value(label, action)
    }

    /// A click on a row of the open drop-down, and what it did.
    ///
    /// A **disabled** row is consumed and does nothing else: a click on "Manage
    /// hosts…" must not fall through to the terminal underneath, because the person
    /// aimed at a menu.
    ///
    /// ## A click on another **label** switches to that menu
    ///
    /// Before this, any click outside the rows closed the menu and did nothing else
    /// — so a person who aimed at `Tools` and got nothing had to click `Tools`
    /// twice, and the second click was the one that opened it.
    ///
    /// A click anywhere **else** still closes the menu and does nothing else: the
    /// person aimed at a menu, and the menu is what the click was for.
    pub fn click_menu_bar_row(&mut self, at: (f32, f32)) -> bool {
        if self.menu_bar.is_none() {
            return false;
        }
        let Some(hit) = self.menu_row_at(at) else {
            // A click on a **label** of the bar: another one switches, the same one
            // closes.
            if let Some(label) = self.menu_bar_label_at(at) {
                if self.open_menu_label() == Some(label) {
                    // A menu the pointer's arrival opened **stays open** on the
                    // first click and is "opened by a click" from then on — with
                    // a real mouse the pointer always arrives first, so the old
                    // rule made "click another label" unreachable: the arrival
                    // opened the menu and the press that followed closed it.
                    // A menu a **click** opened closes on the next click, which
                    // is the rule as it was.
                    if self.menu_bar_opened_by_hover {
                        self.menu_bar_opened_by_hover = false;
                        return true;
                    }
                    self.menu_bar = None;
                    self.note = tr!("status.menu-closed");
                } else {
                    self.open_menu_bar(label);
                }
                return true;
            }
            // A click **anywhere else** closes the menu and does nothing else — the
            // context menu's rule, for the same reason.
            self.menu_bar = None;
            self.note = tr!("status.menu-closed");
            return true;
        };
        let chrome::Hit::MenuRow(i) = hit else {
            return false;
        };
        // The row is read **before** the menu is closed, for the same reason the
        // keyboard's `Enter` reads it before (see [`Self::menu_bar_key`]): the rows
        // live in the open menu, so a row read after the menu is closed is no row
        // at all.
        //
        // *"Clicks on menu items don't work — they don't select the item"*. The
        // click closed the menu and did nothing else, because `choose_menu_bar_row`
        // looked for the row in a menu that had just been thrown away — and the
        // note stayed empty, which is what a person sees as "the menu did nothing".
        let Some(row) = self
            .menu_bar
            .as_ref()
            .and_then(|open| open.rows.get(i))
            .cloned()
        else {
            return false;
        };
        self.menu_bar = None;
        self.run_menu_bar_row(&row);
        true
    }

    /// Which row of the open drop-down is at `at`, if any.
    ///
    /// Through the **hit map** and not through a second `menu_layout`, for the reason
    /// the context menu's own `context_row_at` gives: one answer to "where is row 7".
    pub fn menu_row_at(&mut self, at: (f32, f32)) -> Option<chrome::Hit> {
        let hit = self.hits.as_ref()?.hit_test(at.0, at.1);
        match hit {
            chrome::Hit::MenuRow(i) => Some(chrome::Hit::MenuRow(i)),
            _ => None,
        }
    }

    /// Runs the action for a button called `name`, or says why there is none.
    ///
    /// The **source** is an argument and not a guess, for the reason
    /// [`chrome::MENU_ACTIONS`] gives: the same label means two different things on
    /// the two bars.
    ///
    /// Returns whether the action **did** something, so a test can ask without reading
    /// the note — and so a caller that has its own way of showing the result does not
    /// have to parse a string.
    pub fn run_chrome_action(&mut self, source: chrome::ChromeSource, name: &str) -> bool {
        let Some(action) = chrome::chrome_action(source, name) else {
            self.note = tr!("status.no-action-for-button", "name" => name);
            return false;
        };
        self.run_chrome_action_value(name, action)
    }

    /// Runs an action that is already known, under the name it is drawn with.
    ///
    /// **A function and not the whole of [`Self::run_chrome_action`]**, because a
    /// menu bar's drop-down rows carry their action **with them** — the row is the
    /// action, not a label that has to be looked up — and the lookup would be a
    /// second way of saying what a row does.
    pub fn run_chrome_action_value(&mut self, name: &str, action: chrome::ChromeAction) -> bool {
        match action {
            // The toolbar's *Split* opens the four-mode menu, anchored under the
            // button that was pressed. The menu's rows carry the actions; this arm
            // only opens the panel.
            chrome::ChromeAction::OpenSplitMenu => {
                self.open_split_menu();
                true
            }
            chrome::ChromeAction::CloseTab => {
                // **A tab, not a pane**: the menu item and the toolbar's `Terminal`
                // act on whatever is active, and that is a tab index now. Home is
                // refused with a reason rather than closing the window — it is pinned
                // and there is no session behind it to have closed.
                match self.active_index() {
                    Some(pane) => {
                        if self.pane_close_needs_confirm(pane) {
                            let id = self.panes[pane].id;
                            self.ask_close_confirm(CloseScope::Pane(id));
                        } else if !self.close_pane(pane) {
                            self.request_close();
                        }
                    }
                    None => self.note = tr!("status.home-cannot-close"),
                }
                true
            }
            chrome::ChromeAction::CloseAllTabs => {
                self.close_all_tabs();
                true
            }
            chrome::ChromeAction::NewLocalSession => self.open_local_tab(),
            chrome::ChromeAction::NewWindow => {
                self.request_new_window();
                true
            }
            chrome::ChromeAction::ClearScrollback => {
                // A search of the history goes with the history: its matches are indices
                // into rows that no longer exist, and leaving the marker on a row that is
                // now some other line is worse than losing the search. **Before** the
                // clear, so the note the button sets below is the one the person reads.
                self.drop_search_results();
                let n = self
                    .active_pane_mut()
                    .map(|p| p.session.terminal_mut().clear_scrollback())
                    .unwrap_or(0);
                // The count, so the effect is **visible**. A "clear" whose result
                // cannot be seen is the button whose effect nobody can verify.
                self.note = if n == 0 {
                    tr!("status.no-scrollback")
                } else {
                    tr!("status.scrollback-cleared", "n" => &n.to_string())
                };
                true
            }
            chrome::ChromeAction::ShowMcpActivity => {
                self.open_mcp_activity();
                true
            }
            chrome::ChromeAction::Quit => {
                // The menu's *Quit* and the *Exit* button: the same question
                // `Ctrl+Q` asks.
                if self.close_needs_confirm() {
                    self.ask_close_confirm(CloseScope::Quit);
                } else {
                    self.request_close();
                }
                true
            }
            chrome::ChromeAction::ToggleFilter => {
                self.show_side_tab(chrome::SideTab::Sessions);
                self.toggle_filter();
                true
            }
            // The toolbar's *MultiExec* button, through the **same**
            // `toggle_broadcast` the chord `terminal.broadcast_key` and `Esc` use
            // — so the button and the chord are one mode with two doors.
            chrome::ChromeAction::ToggleBroadcast => {
                self.toggle_broadcast();
                true
            }
            // The toolbar's *MultiExec* opens the **grid**.
            chrome::ChromeAction::ToggleMultiExec => self.toggle_multi_exec(),
            // The *View* menu's five presets and the one way back.
            chrome::ChromeAction::OpenTiles(layout) => self.open_tiles(layout),
            chrome::ChromeAction::ExitTiles => self.close_tiles(),
            // Nothing in [`chrome::CHROME_ACTIONS`] maps here. The arm exists so the window's own
            // gestures name what they do instead of reaching past the table.
            chrome::ChromeAction::ToggleSidebar => {
                self.toggle_sidebar();
                true
            }
            // Each arm calls the **one** `zoom_by` those gestures call too.
            chrome::ChromeAction::ZoomIn => {
                self.zoom_by(crate::mouse::Zoom::In);
                true
            }
            chrome::ChromeAction::ZoomOut => {
                self.zoom_by(crate::mouse::Zoom::Out);
                true
            }
            chrome::ChromeAction::ZoomReset => {
                self.zoom_by(crate::mouse::Zoom::Reset);
                true
            }
            // It calls the **same** `return_view_home` a keystroke calls (F5) — "go to the
            // live bottom" is one operation with two doors onto it, not two operations
            // that could drift.
            chrome::ChromeAction::JumpToBottom => {
                self.return_view_home();
                true
            }
            // The arm calls the **one** `toggle_search` the chord calls.
            chrome::ChromeAction::FindInScrollback => {
                self.toggle_search();
                true
            }
            // The two panels, through the **same** two functions `F1` and the panel's
            // own toggle call, so the menu button, the toolbar button, the Packages
            // button and the key cannot become four ways of opening a thing.
            chrome::ChromeAction::ShowHelp => self.show_help(),
            chrome::ChromeAction::ShowOnboarding => {
                self.show_onboarding();
                true
            }
            chrome::ChromeAction::ShowAbout => self.show_about(),
            // The updater's panel and the licences panel.
            chrome::ChromeAction::CheckForUpdates => self.show_update_check(),
            chrome::ChromeAction::ShowLicences => self.show_licences(),
            // The menu's *Settings › Preferences* opens the **page**, through the
            // one door the toolbar's *Settings* button and the capture state also
            // use — one page and not two answers to "where are the settings".
            chrome::ChromeAction::ShowSettings => self.show_settings_page(),
            // The page has no click of its own for them.
            chrome::ChromeAction::ToggleTechnicalNames => self.toggle_technical_names(),
            chrome::ChromeAction::CopySettingsKey => self.copy_page_key(),
            chrome::ChromeAction::SplitPane(axis) => self.split_pane(axis),
            // The *View → Split into four* row, through the **same** `Action`
            // the key path would use — there is **no key** for the quad, so
            // the row and the action are **one** operation and not two.
            chrome::ChromeAction::SplitIntoFour => {
                self.apply(Action::Quad);
                true
            }
            // A menu-bar label opens its drop-down, and the drop-down's **rows** carry
            // the real actions (see `crate::menu_bar::MENUS`). The **menu bar's** labels
            // are the menus' own names, and the toolbar's button is named by its **key**
            // — so the name is resolved to the menu's name before the menu is opened.
            // The catalogue's English row of the key is the menu's name, and a name that
            // is not a key is already the menu's name.
            chrome::ChromeAction::OpenMenu => {
                let label =
                    emuterra_session::i18n::english_text(name).unwrap_or_else(|| name.to_string());
                self.open_menu_bar(&label)
            }
            // The **host manager** and the **import checklist**. They are the two
            // windows the `Sessions` menu brings.
            chrome::ChromeAction::ManageHosts => self.open_hosts_page(),
            chrome::ChromeAction::ImportHosts => self.open_import_checklist(),
            // The **Connect dialog**, the Quick-connect field's long form.
            chrome::ChromeAction::NewSession => self.open_connect_dialog(),
            chrome::ChromeAction::ImportFromOther => self.open_import_source(),
            chrome::ChromeAction::ExportSessions => self.open_export_dialog(),
            chrome::ChromeAction::GenerateKey => self.open_keygen_dialog(),
            // The **SSH config diagnostics** panel — the window's half of
            // `emt validate`, over the same collection.
            chrome::ChromeAction::ShowDiagnostics => self.open_diagnostics_page(),
            // The **keybindings panel** — the table of the rebindable
            // actions, with *Record* and *Reset*.
            chrome::ChromeAction::ShowKeybindings => self.open_keybindings_page(),
            // The **command list** — the active pane's own commands, newest
            // first, and `Enter` jumps to the prompt.
            chrome::ChromeAction::ShowCommands => self.open_commands_page(),
            // The **shell-integration** panel — the window's half of
            // `emt shell-integration`, over the same functions.
            chrome::ChromeAction::ShowShellIntegration => self.open_shell_integration_dialog(),
            // The **Files tab**: the window's own browser — the local pane,
            // the remote pane and the transfer queue.
            chrome::ChromeAction::OpenFilesTab => {
                self.open_files_tab();
                true
            }
            // The **parallel dialog**, through the **same**
            // `open_parallel_dialog` the chord `ui.parallel_key` calls — so the
            // menu row and the key cannot open different panels.
            chrome::ChromeAction::OpenParallel => {
                self.open_parallel_dialog();
                true
            }
            // The **tunnels panel**, through the **same**
            // `open_tunnels_panel` the chord `ui.tunnels_key` calls — so the
            // menu row and the key cannot open different panels.
            chrome::ChromeAction::OpenTunnels => {
                self.open_tunnels_panel();
                true
            }
            chrome::ChromeAction::ShowCommandPalette => self.open_command_palette(),
            chrome::ChromeAction::ReopenClosedTab => self.reopen_closed_tab(),
            chrome::ChromeAction::OpenMacrosPanel => {
                self.show_side_tab(chrome::SideTab::Macros);
                self.request_redraw();
                true
            }
            // The **macro recorder** — the window's *Macros → Record a
            // macro…* row, through the **same** question the panel's own
            // *Record* button asks, so a person who reaches the recorder
            // either way is asked the same thing.
            chrome::ChromeAction::RecordMacro => {
                self.open_macro_name_dialog();
                true
            }
            // The Macros menu's *Stop recording* row.
            chrome::ChromeAction::StopMacro => self.stop_recording(),
            chrome::ChromeAction::NotBuilt(why) => {
                self.note = tr!("status.named-with-reason", "name" => &name, "reason" => &why);
                false
            }
        }
    }
}
impl TerminalApp {
    /// One key press while the context menu is open. Whether the menu wanted it.
    ///
    /// ## The keys
    ///
    /// `Up`, `Down`, `Enter` and `Esc` are the menu's, and so is **the letter a row
    /// underlines**: a bare letter reaches that row's highlight, the same place `Down` moves
    /// to, and `Enter` chooses it. Every other key **closes the menu and is consumed** — it
    /// reaches neither the window's bindings nor the shell.
    ///
    /// That is the **opposite** of what this function did, and the change is the second half
    /// of one defect. A printed key that does something else is the same class of fault as
    /// the prompt keys `ci/mouse-demo.sh` refused, and the two ways out are the two halves of
    /// this change: the chord moves **and** the menu stops leaking.
    ///
    /// It is not a *trapped* menu, which is the worry a "swallows every keystroke" rule
    /// raises. One key always gets out — `Esc` — and now **any** key gets out. What a person
    /// cannot do is press a chord the menu prints and have it do something else, which is
    /// precisely what the rule forbids.
    ///
    /// `Esc` is checked **first** and unconditionally, because a person who opened a menu by
    /// accident needs one key to get out of it — and `Esc` is the only key every terminal
    /// agrees on for that.
    ///
    /// ## A bare modifier does **not** close it
    ///
    /// A modifier on its own is not a key this table names, so `key_from` gives it
    /// `KeyCode::F(0)` and the `_` arm would take it. It is consumed **before** that arm:
    /// the rows underline their letters while the menu is open, and pressing `Alt` to see
    /// what they answer to must not dismiss the panel it is explaining. Any other named key
    /// with no code (`F13` and above, a dead key) is treated the same way — it is not a key
    /// the menu owns, and it does nothing rather than closing.
    pub fn menu_key(&mut self, key: Key) -> bool {
        use emuterra_termcore::KeyCode;
        let Some(open) = self.context.as_mut() else {
            return false;
        };
        // **The open menu's own rows**: the terminal's table or the
        // **host**'s, and a menu that counted the wrong rows would move the
        // highlight onto a row that is not on the screen.
        let n = open.rows.items().len();
        // The **submenu** has the keyboard while it is open: it is a panel of
        // its own, and `Up`/`Down` in it must move among the names rather than
        // among the main menu's rows.
        if open.submenu.is_some() {
            return self.submenu_key(key);
        }
        // A **row's** own letter: the classic gesture is a **bare** letter inside
        // an open menu, and `Alt`+letter opens a menu instead, so the context
        // menu takes the letter with or without `Alt` (it owns the keyboard
        // before `press`, so the bar is not consulted). The highlight is the same
        // `selected` `Up`/`Down` move. It is checked **before** the key table
        // because that table's `_` arm closes the menu on every key it does not
        // own.
        if let Some(letter) = mnemonic_letter(&key) {
            if let Some(index) = open.row_for_mnemonic(letter) {
                open.selected = Some(index);
                return true;
            }
        }
        // A **bare modifier** is not a key this menu owns: `key_from` gives a
        // named key it has no code for `KeyCode::F(0)` — `Alt` and `Shift` among
        // them — and the `_` arm below would close the panel on the press a
        // person makes to read the underlines. It is consumed, and the panel
        // stays open.
        if key.code == KeyCode::F(0) {
            return true;
        }
        match key.code {
            KeyCode::Escape => {
                self.context = None;
                self.context_pane = None;
                self.note = tr!("status.menu-closed");
            }
            KeyCode::Up => {
                open.move_up(n);
            }
            KeyCode::Down => {
                open.move_down(n);
            }
            // `Right` opens the **submenu**, and only on the row that has one.
            // On any other row it is a key the menu does not own, and an open
            // menu takes every key it does not own.
            KeyCode::Right => {
                let action = open
                    .selected
                    .and_then(|i| open.rows.items().get(i))
                    .filter(|item| item.opens_submenu)
                    .map(|item| item.action);
                if let Some(action) = action {
                    self.open_context_submenu(action);
                } else {
                    self.context = None;
                    self.context_pane = None;
                    self.note = tr!("status.menu-closed");
                }
            }
            // `Left` is not the menu's key: it closes the menu, for the same
            // reason every other key it does not own does.
            KeyCode::Left => {
                self.context = None;
                self.context_pane = None;
                self.note = tr!("status.menu-closed");
            }
            KeyCode::Enter => {
                // Nothing highlighted and `Enter`: the menu closes, because the person
                // pressed the key that dismisses a menu and got nothing. Leaving it open
                // would need a second `Esc`, which is a worse answer than closing.
                let Some(chosen) = open.selected else {
                    self.context = None;
                    self.context_pane = None;
                    self.note = tr!("status.menu-closed-nothing-highlighted");
                    return true;
                };
                if open.is_disabled(chosen) {
                    let item = &open.rows.items()[chosen];
                    let label = emuterra_session::i18n::split_marker(&emuterra_session::tr!(
                        item.label_key
                    ))
                    .text;
                    // A row that says **why** it is disabled says it here
                    // too.
                    self.note = match item.disabled_hint_key {
                        Some(key) => {
                            tr!("status.named-with-reason", "name" => &label.to_string(), "reason" => &tr!(key))
                        }
                        None => tr!("status.label-nothing-selected", "label" => &label.to_string()),
                    };
                    return true;
                }
                let item = &open.rows.items()[chosen];
                let action = item.action;
                // The submenu's row **opens** something, so the menu stays open.
                if item.opens_submenu {
                    self.open_context_submenu(action);
                    return true;
                }
                self.context = None;
                self.context_pane = None;
                self.run_context_action(action);
            }
            // A key the menu does not own: the menu **closes** and the key is **consumed**.
            // Returning `true` is what stops `press` from ever seeing it — the same answer
            // the four keys above give, and the reason is the same one the four keys above
            // give: the menu had it.
            _ => {
                self.context = None;
                self.context_pane = None;
                self.note = tr!("status.menu-closed");
            }
        }
        true
    }

    /// The keys of the open **submenu**.
    ///
    /// A separate function and not four more arms of [`Self::menu_key`], because
    /// the two panels have different rules: the submenu has a **choice** to
    /// make, so `Enter` picks a name rather than dismissing a panel.
    pub(super) fn submenu_key(&mut self, key: Key) -> bool {
        use emuterra_termcore::KeyCode;
        let n = self
            .context
            .as_ref()
            .and_then(|c| c.submenu.as_ref())
            .map_or(0, |s| s.items.len());
        if let Some(letter) = mnemonic_letter(&key) {
            if let Some(index) = self
                .context
                .as_ref()
                .and_then(|c| c.submenu.as_ref())
                .and_then(|sub| {
                    sub.items.iter().position(|item| {
                        item.mnemonic
                            .is_some_and(|mark| mark.eq_ignore_ascii_case(&letter))
                    })
                })
            {
                if let Some(sub) = self.context.as_mut().and_then(|c| c.submenu.as_mut()) {
                    sub.selected = Some(index);
                }
                return true;
            }
        }
        match key.code {
            KeyCode::Escape => {
                // `Esc` closes the **submenu** and leaves the main menu open: the
                // person is one level deep and asked to come back one level.
                self.close_syntax_submenu();
                self.note = tr!("status.submenu-closed");
            }
            KeyCode::Up => {
                if let Some(sub) = self.context.as_mut().and_then(|c| c.submenu.as_mut()) {
                    sub.move_up(n);
                }
            }
            KeyCode::Down => {
                if let Some(sub) = self.context.as_mut().and_then(|c| c.submenu.as_mut()) {
                    sub.move_down(n);
                }
            }
            // `Left` goes **back** to the main menu, for the same reason `Esc`
            // does — one level up, not out of the menu altogether.
            KeyCode::Left => {
                self.close_syntax_submenu();
            }
            KeyCode::Enter => {
                let chosen = self
                    .context
                    .as_ref()
                    .and_then(|c| c.submenu.as_ref())
                    .and_then(|s| s.selected);
                match chosen {
                    Some(i) => {
                        self.choose_submenu_item(i);
                    }
                    None => {
                        self.close_syntax_submenu();
                        self.note = tr!("status.submenu-closed-empty");
                    }
                }
            }
            _ => {
                // A key the submenu does not own takes the **whole menu** down, for
                // the reason the main menu takes every key it does not own.
                self.context = None;
                self.context_pane = None;
                self.note = tr!("status.menu-closed");
            }
        }
        true
    }

    /// The modifiers, as [`crate::mouse`] needs them.
    ///
    /// The window's remembered modifier state and **not** the event's: winit's
    /// `ModifiersChanged` is the authoritative one and it can arrive after the click that
    /// used it, so a handler that read the click's own modifiers is a handler that
    /// occasionally sees Ctrl+right as a plain right click — which, with
    /// `right_click_action = "menu"`, opens the menu instead of pasting.
    pub(super) fn mouse_mods(&self) -> crate::mouse::Mods {
        crate::mouse::Mods::new(
            self.mods.contains(winit::keyboard::ModifiersState::CONTROL),
            self.mods.contains(winit::keyboard::ModifiersState::SHIFT),
            self.mods.contains(winit::keyboard::ModifiersState::ALT),
        )
    }

    /// One click, with the open context menu given first refusal. Whether it was consumed.
    ///
    /// [] is the **builder** that installs a click reporter, and this
    /// is the click itself. Two different things with confusable names; the split is here
    /// because the builder was there first and renaming it would reach every example.
    ///
    /// ## Why this is a method and not four lines in `window_event`
    ///
    /// Because the rule it encodes is the one that is easy to get wrong and hard to see: **a
    /// click while a menu is open belongs to the menu.** Written inline, it would be four
    /// lines in a `match` arm beside a dozen other arms, and the mutation "the menu is not
    /// consulted" would fail nothing.
    ///
    /// The rules, in order:
    ///
    /// * `Ctrl`+right **moves** the menu rather than closing it, because that is the gesture
    ///   every terminal has and it is the only way to move a menu that opened in the wrong
    ///   place.
    /// * any other click on a **row** does the row's thing and closes the menu.
    /// * any other click anywhere **closes the menu and does nothing else** — it must not fall
    ///   through to the session tree underneath, because the person aimed at a menu.
    pub fn menu_click(&mut self, at: (f32, f32)) -> bool {
        // A click the open menu takes is an interface click: the menu is the part of the
        // application that was clicked last, whatever band it is drawn over.
        if self.menu_bar.is_some() || self.context.is_some() {
            self.zoom_focus = crate::mouse::ZoomTarget::Chrome;
        }
        // The menu bar's drop-down, **before** the context menu.
        //
        // The two are never open at the same time — opening one closes the other —
        // and the bar's is the one a click on the bar opened, so it is asked first.
        //
        // A click **on a row** does the row's thing and closes the menu; a click
        // **anywhere else** closes the menu and does nothing else, for the reason
        // the context menu's rule gives: the person aimed at a menu.
        if self.menu_bar.is_some() {
            return self.click_menu_bar_row(at);
        }
        if self.context.is_none() {
            return false;
        }
        let keeps_open = self.mouse_mods().ctrl;
        if keeps_open {
            self.open_context_menu(at);
            return true;
        }
        if !self.click_context_item(at) {
            self.context = None;
        }
        true
    }

    /// How far the active session's viewport is scrolled back. `0` is the live bottom.
    ///
    /// Read by the status strip and by the tests: a terminal that is showing history and does
    /// not say so looks like a terminal that has stopped.
    pub fn viewport_top(&self) -> usize {
        self.active_pane()
            .map(|p| p.session.terminal().viewport_top())
            .unwrap_or(0)
    }

    /// Lines that arrived while the active pane's view was away from the bottom.
    pub fn unseen_lines(&self) -> usize {
        self.active_pane()
            .map(|p| p.session.terminal().unseen_lines())
            .unwrap_or(0)
    }
}
impl TerminalApp {
    /// Everything a zoom changes **inside this application**, and nothing that needs a GPU.
    ///
    /// Split out of [`TerminalApp::apply_pending_zoom`] because that half is unprovable
    /// without a display server — `set_font_size` needs a surface — and the half below is
    /// could otherwise hide a defect. A zoom and the chrome's font size are
    /// now two unrelated numbers in two unrelated structs, and `a_zoom_never_changes_the_
    /// chrome_font` asks about it with no window at all.
    ///
    /// ## The grid
    ///
    /// `applied` is cleared so [`TerminalApp::sync_size`] does not take its early return —
    /// which it would, because the **grid size** may well be the same for a 4 % zoom and that
    /// early return compares cells, not metrics.
    ///
    /// ## The note
    ///
    /// The size that was reached, and the key that returns to `terminal.font_size`, for
    /// `ui.note_ms`. It names the **configured** key, so the message and the binding cannot
    /// disagree.
    ///
    /// ## The hit map
    ///
    /// It needs **no** invalidation: [`TerminalApp::draw`] rebuilds it from `frame_parts` on
    /// every frame, and `frame_parts` reads the chrome. Do not add an
    /// `invalidate_hits` call: a method invented only to make the
    /// code look complete does nothing.
    ///
    /// ## It does not check that `pt` is a size
    ///
    /// [`Self::apply_pending_zoom`] is what refuses a size that is not one, and says why in the
    /// note. A second gate here would either duplicate that or refuse a size a caller had
    /// already decided, and `with_font_pt` holds a non-positive or non-finite value at 1 pt
    /// rather than letting it into the cell arithmetic — so nothing reaches the frame either
    /// way.
    pub fn zoomed_state(&mut self, pt: f32) -> bool {
        let metrics = self.metrics.with_font_pt(pt);
        // The layout's `min_terminal_w` is one **cell**, and a zoom changes the cell. A
        // window that kept the old width would keep the old rule about when the sidebar
        // gives way, and the sidebar would collapse at a size where four more columns of
        // terminal would have fitted.
        self.chrome.min_terminal_w = metrics.cell_width.max(0.0);
        self.metrics = metrics;
        self.applied = Vec::new();
        self.sync_size();
        self.say_for(zoom_note(pt, &self.bindings.zoom_reset.spec()));
        true
    }
}
impl TerminalApp {
    /// Opens the context menu at `at`, with nothing highlighted.
    ///
    /// Re-opening on a second right click **moves** the menu rather than closing it, because
    /// that is the gesture every terminal has and it is the only way to move a menu that is
    /// in the wrong place.
    /// The band of a **toolbar** button, from the last frame's map.
    ///
    /// The index is the one `TOOLBAR_ITEMS` and then `TOOLBAR_RIGHT` give, which is
    /// the order [`Self::menu_or_toolbar_label`] and the hit map both use — so the
    /// band a menu is anchored under is the band the button was clicked in.
    /// The band of the toolbar button with this **key**.
    ///
    /// The **key** and not the drawn label: the label is the catalogue's and it
    /// changes with the language, while the key is the button's identity.
    pub(super) fn toolbar_button_band(&self, key: &str) -> Option<chrome::Band> {
        let index = chrome::TOOLBAR_ITEMS
            .iter()
            .position(|l| *l == key)
            .or_else(|| {
                chrome::TOOLBAR_RIGHT
                    .iter()
                    .position(|l| *l == key)
                    .map(|i| chrome::TOOLBAR_ITEMS.len() + i)
            })?;
        self.hits
            .as_ref()?
            .toolbar
            .iter()
            .find(|s| s.hit == chrome::Hit::ToolbarButton(index))
            .map(|s| s.band)
    }

    /// Opens the toolbar *Split* button's menu, under the button.
    ///
    /// The **context menu's own surface** and not a second panel: the rows, the
    /// keyboard, the marker column and the hit map are the ones every menu uses, and
    /// a split menu with a second implementation would be a second set of bugs.
    pub fn open_split_menu(&mut self) {
        let at = match self.toolbar_button_band("toolbar.split") {
            Some(band) => (band.x, band.y + band.h),
            // Before the first frame there is no band; the toolbar's own left edge
            // is the honest fallback rather than an off-screen point.
            None => {
                let l = self.layout_for(self.size_now());
                (l.toolbar.x, l.toolbar.y + l.toolbar.h)
            }
        };
        self.menu_bar = None;
        self.context_tab = None;
        self.context_pane = self.active_pane_index();
        self.context_point = Some(at);
        let rows = crate::context_menu::Rows::Split;
        let checked_rows: Vec<usize> = rows
            .items()
            .iter()
            .enumerate()
            .filter(|(_, item)| match item.action {
                crate::context_menu::ContextAction::SplitUseLocal => self.split_local,
                crate::context_menu::ContextAction::SplitUseSameHost => !self.split_local,
                _ => false,
            })
            .map(|(i, _)| i)
            .collect();
        self.context = Some(chrome::ContextMenuState {
            checked_rows,
            ..chrome::ContextMenuState::with_rows(at, rows)
        });
    }

    /// Opens a **session tab**'s menu, for a right click on the tab.
    ///
    /// Public so a test can open the menu without inventing a pointer position: the
    /// tab's own band is the map's, and the menu opens at its centre — the place a
    /// right click on it would be.
    pub fn open_tab_menu(&mut self, tab: usize) -> bool {
        let Some(session) =
            crate::tabs::tab_at(self.home_tab(), self.tabs.len(), self.pages(), tab)
                .and_then(|kind| kind.session())
        else {
            return false;
        };
        let at = self
            .hits
            .as_ref()
            .and_then(|map| {
                map.tabs
                    .iter()
                    .find(|s| s.hit == chrome::Hit::Tab(tab))
                    .map(|s| (s.band.x + s.band.w * 0.5, s.band.y + s.band.h * 0.5))
            })
            .unwrap_or((0.0, 0.0));
        self.menu_bar = None;
        self.context_tab = Some(session);
        self.context_pane = self.active_pane_index();
        self.context_point = Some(at);
        let selected = self.broadcast_tab_selected(session);
        let checked_rows: Vec<usize> = crate::context_menu::TAB_ITEMS
            .iter()
            .position(|item| {
                item.action == crate::context_menu::ContextAction::TabBroadcast && selected
            })
            .into_iter()
            .collect();
        self.context = Some(chrome::ContextMenuState {
            checked_rows,
            ..chrome::ContextMenuState::with_rows(at, crate::context_menu::Rows::Tab)
        });
        true
    }

    /// Opens the context menu at `at`, with nothing highlighted.
    pub fn open_context_menu(&mut self, at: (f32, f32)) {
        // The menu bar's drop-down is closed on the way in: the two are different
        // panels, and a window with two panels over it has no answer to "what does
        // the keyboard do now".
        self.menu_bar = None;
        // The tab menu's own answer, cleared on every opening: the menu the person
        // is about to see is not the last one's.
        self.context_tab = None;
        self.context_tunnel = None;
        self.context_macro = None;
        let pointer_hit = self.hit_at(at.0, at.1);
        // A right click on the sidebar browser's column header: the columns.
        if matches!(pointer_hit, chrome::Hit::SftpHeader(_)) {
            self.sftp_open_columns_menu();
            return;
        }
        // …and on the Files page's: that pane's columns.
        if let chrome::Hit::FilesHeader(side, _) | chrome::Hit::FilesColumnEdge(side, _) =
            pointer_hit
        {
            self.files_open_columns_menu(side);
            return;
        }
        // The rows that need a selection, counted **now** — because whether there is one can
        // change between opening the menu and pressing a key (a click selects), and a count
        // captured at open time would be stale.
        let has_selection = self.selection().is_some();
        // The two are about different things, and a menu that offered "Copy"
        // over a host would offer an action that has nothing to do with what was
        // clicked.
        let rows = if let chrome::Hit::Tab(i) | chrome::Hit::TabClose(i) = pointer_hit {
            // A **session tab**: the broadcast's selection and *Close tab*. The
            // Home tab owns no session, so it keeps the old menu rather than
            // offering a row that cannot mean anything.
            match crate::tabs::tab_at(self.home_tab(), self.tabs.len(), self.pages(), i)
                .and_then(|kind| kind.session())
            {
                Some(session) => {
                    self.context_tab = Some(session);
                    crate::context_menu::Rows::Tab
                }
                None => crate::context_menu::Rows::Terminal,
            }
        } else if let chrome::Hit::FilesRow(side, index) = pointer_hit {
            // A **Files page**'s row: its own menu — the **rename** and the
            // **removal** — and never the terminal's, whose default right
            // click is *paste*: a paste behind a file list is a paste nobody
            // asked for.
            //
            // The row is **selected** first, so the menu and the page's own
            // buttons act on the same entry.
            self.files_click_row(side, index, false);
            crate::context_menu::Rows::FilesRow
        } else if let chrome::Hit::MacroRow(i) = pointer_hit {
            // A **macro row**: its own menu. The row is selected, so the
            // panel's buttons and the menu act on the same macro.
            self.context_macro = Some(i);
            self.select_macro(i);
            crate::context_menu::Rows::Macro
        } else if let chrome::Hit::TunnelRow(i) | chrome::Hit::TunnelAction(i, _) = pointer_hit {
            // A **tunnel row**: its own menu, not the tree's.
            self.context_tunnel = Some(i);
            self.tunnel_panel.select(i);
            crate::context_menu::Rows::Tunnel
        } else if self.over_sftp_pane(at) {
            // The **SFTP browser**: the first branch, because the sidebar is
            // showing the browser and not the tree. A right click on a row
            // selects it — the menu acts on what was clicked — and a right
            // click on the empty space offers only the rows that need no row.
            let hit = self
                .hits
                .as_ref()
                .map_or(chrome::Hit::Nothing, |map| map.hit_test(at.0, at.1));
            if let chrome::Hit::SftpRow(i) = hit {
                // Explorer's rule: a right click on a row that is **already
                // selected** keeps the whole selection (the menu then acts on
                // all of it); on an unselected row it selects that row alone.
                if let Some(pane) = self.sftp.as_mut() {
                    let already = pane
                        .row_at(i)
                        .is_some_and(|row| pane.selected_rows().iter().any(|s| s.id == row.id));
                    if !already {
                        pane.select_at(i, crate::file_pane::SelectMode::Plain);
                    }
                }
                self.sftp_focus = true;
                self.sftp_path_focus = false;
                if self.sftp_selection_is_one_file() {
                    crate::context_menu::Rows::SftpFileRow
                } else {
                    crate::context_menu::Rows::SftpRow
                }
            } else {
                self.sftp_focus = true;
                self.sftp_path_focus = false;
                crate::context_menu::Rows::SftpEmpty
            }
        } else if let Some(alias) = self.host_row_at(at) {
            // A right-click over a row **selects** it, the way a left click
            // does: the menu acts on the row it was opened over, and the
            // panel opens that host.
            if let chrome::Hit::TreeRow(i) = self
                .hits
                .as_ref()
                .map_or(chrome::Hit::Nothing, |map| map.hit_test(at.0, at.1))
            {
                self.select_row(i);
            }
            // **Install or rotate, never both**: the row the menu offers is
            // decided by whether the host has a private key — the same fact
            // the host panel and the CLI read.
            let has_key = self.rotation_source.as_ref().is_none_or(|source| {
                crate::rotate_dialog::host_facts(&alias, source)
                    .is_none_or(|f| f.operation == crate::rotate_dialog::Operation::Rotate)
            });
            if has_key {
                crate::context_menu::Rows::Host
            } else {
                crate::context_menu::Rows::HostNoKey
            }
        } else if let Some((i, path)) = self.folder_row_at(at) {
            // A **folder** row: its checklist and its key. *Rotate keys in
            // group…* when a host of the folder has a key, *Install key in
            // group…* when none has.
            self.select_row(i);
            let any_key = self.rotation_source.as_ref().is_some_and(|source| {
                emuterra_core::key_scope::folder_status(
                    &path,
                    &source.ssh_config,
                    &source.store(),
                    source.scope(),
                    source.key_kind(),
                )
                .is_ok_and(|status| {
                    status
                        .members
                        .iter()
                        .any(|m| m.operation == emuterra_core::key_scope::Operation::Rotate)
                })
            });
            if any_key {
                crate::context_menu::Rows::FolderRotate
            } else {
                crate::context_menu::Rows::FolderInstall
            }
        } else if self.over_sidebar(at) {
            // The **empty space** of the sidebar: the three ways in — a new
            // session, a new folder and the hosts of the ssh config. It is
            // the place a person looks for when the tree has nothing to
            // right-click, and without one of its own it would have **no** menu:
            // a right-click there opened the **terminal's** menu, which
            // offers *Copy* over a tree.
            crate::context_menu::Rows::TreeEmpty
        } else {
            crate::context_menu::Rows::Terminal
        };
        // The rows that are **disabled**: the ones that need a selection and
        // there is none.
        //
        // The **rows** and not a count of them: a count was read as "the
        // first `n` rows are disabled", and the rows that need a selection
        // are not the first ones — so *Paste* and *Select All* were refused
        // as well.
        let several = matches!(rows, crate::context_menu::Rows::SftpRow)
            && self
                .sftp
                .as_ref()
                .is_some_and(|pane| pane.selected_rows().len() > 1);
        if several {
            self.note = tr!("sftp-pane.one-item-only").to_string();
        }
        let mut disabled_rows: Vec<usize> = if several {
            // Rename, Properties and Permissions are about **one** entry.
            rows.items()
                .iter()
                .enumerate()
                .filter(|(_, item)| {
                    matches!(
                        item.action,
                        crate::context_menu::ContextAction::SftpRename
                            | crate::context_menu::ContextAction::SftpProperties
                            | crate::context_menu::ContextAction::SftpPermissions
                    )
                })
                .map(|(i, _)| i)
                .collect()
        } else if has_selection {
            Vec::new()
        } else {
            rows.items()
                .iter()
                .enumerate()
                .filter(|(_, item)| item.action.needs_selection())
                .map(|(i, _)| i)
                .collect()
        };
        // The rows that would **do nothing**: *Start* on a tunnel that is
        // starting or running, *Stop* on one that is not up, *Play* while a recording or
        // another playback runs. They are greyed, like *Copy* with nothing selected.
        {
            use crate::context_menu::ContextAction as A;
            let tunnel_state = self
                .context_tunnel
                .and_then(|row| self.tunnel_panel.ordered().get(row).map(|v| v.state));
            let macro_busy = self.macro_recorder.is_some() || self.macro_playback.is_some();
            for (i, item) in rows.items().iter().enumerate() {
                let dead = match (item.action, tunnel_state) {
                    (A::TunnelStart, Some(state)) => matches!(
                        state,
                        emuterra_tunnels::TunnelState::Starting
                            | emuterra_tunnels::TunnelState::Running
                    ),
                    (A::TunnelStop, Some(state)) => matches!(
                        state,
                        emuterra_tunnels::TunnelState::Pending
                            | emuterra_tunnels::TunnelState::Stopped
                            | emuterra_tunnels::TunnelState::Failed
                    ),
                    (A::MacroPlay, _) => macro_busy || self.active_pane_index().is_none(),
                    _ => false,
                };
                if dead && !disabled_rows.contains(&i) {
                    disabled_rows.push(i);
                }
            }
        }
        // The **Move to window…** row: this process has **one** window, so
        // there is no other window to move the pane into — and the panel it
        // opens would list nothing but *New window*. The row is greyed and says
        // why in its own column, so the menu never offers a door that leads
        // nowhere.
        if self.other_windows().is_empty() {
            for (i, item) in rows.items().iter().enumerate() {
                if item.action == crate::context_menu::ContextAction::MoveToWindow
                    && !disabled_rows.contains(&i)
                {
                    disabled_rows.push(i);
                }
            }
        }
        // The rows are **sorted**, because "is row `i` disabled" is a binary
        // search over them (and the rows above are added in their own order,
        // not in the menu's). A list that was not sorted would answer "no" for
        // a row that is greyed.
        disabled_rows.sort_unstable();
        // The **pane** the menu belongs to: the one under the pointer, or the
        // active one when the pointer was not over a pane. It is what the
        // right-click submenu changes, and it is read **now** because the menu
        // has the keyboard from here on and the pane cannot change under it.
        self.context_pane = self
            .pane_at(self.size_now(), at.0, at.1)
            .or_else(|| self.active_pane_index());
        // The same pane, kept for the *Split Here* row: the row runs **after**
        // the menu is closed, and `context_pane` is emptied before that
        // happens.
        self.context_split_pane = self.context_pane;
        // The **point** the menu was opened at: the *Select Word* and
        // *Select Line* rows select **there** — the same place a double
        // click and a triple click would select at — and the menu is closed
        // before the row is carried out, so the point cannot be asked for
        // afterwards.
        self.context_point = Some(at);
        // The **marker**: the tab menu's *Broadcast to this tab* is a toggle, and
        // whether it is on is a fact about this window and not about the table — so
        // the column is reserved by the row and the dot comes from here.
        let mut checked_rows: Vec<usize> = self.context_tab.map_or_else(Vec::new, |tab| {
            rows.items()
                .iter()
                .enumerate()
                .filter(|(_, item)| {
                    item.action == crate::context_menu::ContextAction::TabBroadcast
                        && self.broadcast_tab_selected(tab)
                })
                .map(|(i, _)| i)
                .collect()
        });
        // The tree's order: the one in force is ticked.
        {
            use crate::context_menu::ContextAction as A;
            use emuterra_session::tree_order::TreeSort as S;
            let ticked = match self.tree_sort {
                S::Manual => A::SortManual,
                S::Name => A::SortName,
                S::NameDesc => A::SortNameDesc,
                S::Host => A::SortHost,
            };
            if let Some(i) = rows.items().iter().position(|item| item.action == ticked) {
                checked_rows.push(i);
                checked_rows.sort_unstable();
            }
        }
        self.context = Some(chrome::ContextMenuState {
            disabled_rows,
            checked_rows,
            ..chrome::ContextMenuState::with_rows(at, rows)
        });
    }

    /// The **folder** row under the pointer: its index and its full path.
    pub(super) fn folder_row_at(&self, at: (f32, f32)) -> Option<(usize, String)> {
        let hit = self
            .hits
            .as_ref()
            .map_or(chrome::Hit::Nothing, |map| map.hit_test(at.0, at.1));
        let chrome::Hit::TreeRow(i) = hit else {
            return None;
        };
        self.folder_path_of_row(i).map(|path| (i, path))
    }

    /// The **host** row under the pointer, and its alias.
    ///
    /// The alias is the tree row's **label**: `the_tree` in `main.rs` builds
    /// the label from the host's alias, so the row a person clicks and the host
    /// the panel opens are the same name by construction — and not by a second
    /// table that could disagree.
    pub(super) fn host_row_at(&self, at: (f32, f32)) -> Option<String> {
        let hit = self
            .hits
            .as_ref()
            .map_or(chrome::Hit::Nothing, |map| map.hit_test(at.0, at.1));
        let chrome::Hit::TreeRow(i) = hit else {
            return None;
        };
        let row = self.tree.get(i)?;
        if !matches!(row.kind, chrome::RowKind::Session) {
            return None;
        }
        Some(row.label.clone())
    }

    /// Whether a click at `at` landed on a row of the open menu, and what it did.
    ///
    /// A **disabled** row is consumed and does nothing: a click on "Copy" with nothing
    /// selected must not fall through to the terminal, because the person aimed at a menu.
    pub(super) fn click_context_item(&mut self, at: (f32, f32)) -> bool {
        let Some(hit) = self.context_row_at(at) else {
            return false;
        };
        match hit {
            chrome::Hit::ContextItem(i) => {
                let items = self
                    .context
                    .as_ref()
                    .map(|open| open.rows.items())
                    .unwrap_or(&crate::context_menu::ITEMS);
                let Some(item) = items.get(i) else {
                    return false;
                };
                let disabled = self
                    .context
                    .as_ref()
                    .is_some_and(|open| open.is_disabled(i));
                if disabled {
                    // A row that says **why** it is disabled says it here too:
                    // "nothing is selected" is the wrong sentence for a row
                    // that needs another window.
                    self.note = match item.disabled_hint_key {
                        Some(key) => {
                            tr!("status.named-with-reason", "name" => &emuterra_session::i18n::split_marker(&emuterra_session::tr!(
                                item.label_key
                            ))
                            .text.to_string(), "reason" => &tr!(key))
                        }
                        None => {
                            tr!("status.item-nothing-selected", "label" => &emuterra_session::i18n::split_marker(&emuterra_session::tr!(
                                item.label_key
                            ))
                            .text.to_string())
                        }
                    };
                    return true;
                }
                // The submenu's row **opens** something, so the menu stays open.
                if item.opens_submenu {
                    self.open_context_submenu(item.action);
                    return true;
                }
                self.context = None;
                self.context_pane = None;
                let action = item.action;
                self.run_context_action(action);
                true
            }
            // A row of the **submenu**: choosing a name is the same as
            // pressing `Enter` on it.
            chrome::Hit::ContextSubItem(i) => {
                self.choose_submenu_item(i);
                true
            }
            _ => false,
        }
    }

    /// Which row of the open menu is at `at`, if any.
    ///
    /// Through the **hit map** and not through a second `menu_layout`, for the reason the map
    /// exists: one answer to "where is row 7", or a menu whose drawn rows and clickable rows
    /// can disagree.
    pub fn context_row_at(&mut self, at: (f32, f32)) -> Option<chrome::Hit> {
        // **No map yet** means no frame has been drawn, so the menu is on screen in nobody's
        // eyes yet. A click cannot land on a row that was never drawn, and answering with
        // row 0 would paste to the wrong thing.
        let hit = self.hits.as_ref()?.hit_test(at.0, at.1);
        match hit {
            chrome::Hit::ContextItem(i) => Some(chrome::Hit::ContextItem(i)),
            chrome::Hit::ContextSubItem(i) => Some(chrome::Hit::ContextSubItem(i)),
            _ => None,
        }
    }
}
impl TerminalApp {
    /// Carries out a the design item, from the menu **or** from its key.
    ///
    /// A menu with a row that reports "not implemented yet" is honest; a row that reports
    /// nothing is a control that looks broken, and this project has removed several of
    /// those already.
    pub fn run_context_action(&mut self, action: crate::context_menu::ContextAction) {
        use crate::context_menu::ContextAction as A;
        match action {
            // The three copy rows are **three different answers**. They
            // shared one arm, and all three copied plain text.
            A::Copy | A::CopyWithoutColour => self.copy_to_clipboard(),
            A::CopyWithColour => self.copy_with_colours(),
            A::CopyAsHtml => self.copy_as_html(),
            A::Paste | A::PasteImported => self.paste_from_clipboard(),
            // The rows that **select**.
            //
            // Each of them is the **same call** the chord makes (see the
            // `Action::SelectAll` arm and its neighbours), so the row and the
            // key select the same text.
            A::SelectAll => self.select_all(),
            A::SelectWord => self.select_word_at_the_menu_point(),
            A::SelectLine => self.select_line_at_the_menu_point(),
            A::SelectToLineStart => self.select_to_line_start(),
            A::SelectToLineEnd => self.select_to_line_end(),
            // The clear, through the **same** path the toolbar's *View* button
            // takes — so the count of the lines that went is counted in one
            // place.
            A::ClearScrollback => {
                self.run_chrome_action_value(
                    chrome::VIEW_MENU,
                    chrome::ChromeAction::ClearScrollback,
                );
            }
            // The find bar, through the **same** toggle the `Ctrl+Shift+F`
            // chord uses — so a search opened from the menu and one opened
            // from the keyboard are the same search.
            A::Find => {
                self.toggle_search();
            }
            // The two splits, through the **same** `split_pane` the chords
            // use — so a cut from the menu and a cut from the keyboard cannot
            // differ in the pane that opens, in the refusal or in the note.
            A::SplitVertical => {
                self.split_pane(crate::split::SplitAxis::Vertical);
            }
            A::SplitHorizontal => {
                self.split_pane(crate::split::SplitAxis::Horizontal);
            }
            // *Single* is the one new behaviour — every pane but the focused one is
            // closed through `close_pane`, so the tab's own "a tab goes with its last
            // pane" rule is untouched — and *four* is the **same** `Action::Quad` the
            // *View* row and the keyless quad already run.
            A::SplitSingle => {
                self.single_terminal_mode();
            }
            A::SplitFour => {
                self.apply(Action::Quad);
            }
            A::SplitUseLocal => {
                self.split_local = true;
                self.note = tr!("status.split-with-local");
            }
            A::SplitUseSameHost => {
                self.split_local = false;
                self.note = tr!("status.split-with-same-host");
            }
            A::SplitBookmark => {
                self.open_split_bookmark_picker();
            }
            // The **tab's** menu: the broadcast's selection and the close. Both act
            // on the tab the menu was opened on, and the menu is closed before the
            // row runs — so `context_tab` is read here and must not be cleared
            // before.
            A::TabBroadcast => {
                if let Some(tab) = self.context_tab {
                    let selected = self.toggle_broadcast_tab(tab);
                    self.note = match selected {
                        Some(true) => tr!("status.broadcast-tab-on"),
                        Some(false) => {
                            tr!("status.broadcast-tab-off")
                        }
                        None => tr!("status.no-such-tab"),
                    };
                }
            }
            A::TabRename => {
                if let Some(tab) = self.context_tab {
                    let strip_index = crate::tabs::tab_of_session(self.home_tab(), tab);
                    let title = self
                        .tab_titles()
                        .get(strip_index)
                        .map(|entry| entry.title.clone())
                        .unwrap_or_default();
                    self.open_tree_prompt(crate::tree_menu::rename_tab_prompt(tab, &title));
                }
            }
            A::TabSetColor(color) => {
                if let Some(tab) = self.context_tab {
                    self.set_tab_color(tab, color);
                }
            }
            A::TunnelStart => {
                if let Some(row) = self.context_tunnel {
                    self.tunnel_action(row, chrome::TunnelAction::Start);
                }
            }
            A::TunnelStop => {
                if let Some(row) = self.context_tunnel {
                    self.tunnel_action(row, chrome::TunnelAction::Stop);
                }
            }
            A::TunnelDuplicate => {
                if let Some(spec) = self
                    .context_tunnel
                    .and_then(|row| self.tunnel_panel.ordered().get(row).map(|v| v.id))
                    .and_then(|id| self.tunnel_panel.duplicate(id))
                {
                    self.add_tunnel(spec);
                }
            }
            A::TunnelEdit => {
                if let Some(row) = self.context_tunnel {
                    self.open_tunnel_edit(row);
                }
            }
            A::TunnelDelete => {
                if let Some(row) = self.context_tunnel {
                    self.ask_delete_tunnel(row);
                }
            }
            A::MacroPlay => {
                if let Some(row) = self.context_macro {
                    self.select_macro(row);
                    self.play_selected_macro();
                }
            }
            A::MacroEdit => {
                if let Some(row) = self.context_macro {
                    self.open_macro_steps(row);
                }
            }
            A::MacroRename => {
                if let Some(row) = self.context_macro {
                    self.open_macro_edit(row);
                }
            }
            A::MacroDuplicate => {
                if let Some(row) = self.context_macro {
                    self.duplicate_macro(row);
                }
            }
            A::MacroExport => {
                if let Some(row) = self.context_macro {
                    self.open_macro_export(row);
                }
            }
            A::MacroDelete => {
                if let Some(row) = self.context_macro {
                    self.ask_delete_macro(row);
                }
            }
            A::TabMoveToNewWindow => {
                if let Some(tab) = self.context_tab {
                    self.move_tab_to_new_window(tab);
                }
            }
            A::TabClose => {
                if let Some(tab) = self.context_tab {
                    let strip = crate::tabs::tab_of_session(self.home_tab(), tab);
                    self.close_tab(strip);
                }
            }
            A::TabCloseAll => {
                self.close_all_tabs();
            }
            A::TabReopenClosed => {
                self.reopen_closed_tab();
            }
            // *Split Here* is **built** — it cuts the pane under the pointer
            // along its longer side, through the **same** `split_here` the
            // row and the key would call.
            A::SplitHere => {
                self.split_here();
            }
            // *Move to window…* opens the panel with the **other windows** of
            // the process.
            A::MoveToWindow => {
                self.open_move_to_window();
            }
            // The two rows of the prompts, through the **same** calls the
            // chords make — so the row and the key mark the same line and put
            // back the same text.
            A::MarkPrompt => {
                self.mark_the_prompt();
            }
            A::ReRunLast => {
                self.rerun_last_command();
            }
            // *Ask AI…* is **built** — it opens the AI palette with the
            // **selection** as its context, through the same door the
            // `Ctrl+Shift+I` chord uses. With nothing selected the row says so
            // instead of opening a palette over an empty context.
            A::AskAi => {
                self.open_ai_palette_for_selection();
            }
            // The submenu's row: the menu **stays open** and the submenu opens
            // beside it.
            A::SyntaxHighlighting => {
                self.open_syntax_submenu();
            }
            A::TabColorMenu => {
                self.open_context_submenu(A::TabColorMenu);
            }
            // The **editor** for a user's own definition.
            A::SyntaxDefinitions => {
                self.open_syntax_editor();
            }
            // The **host's panel**. The alias is the row's label, which is
            // the host's alias (`the_tree` in `main.rs`).
            A::EditHost => {
                if let Some(alias) = self.selected_host_alias() {
                    self.open_host_details(&alias);
                } else {
                    self.note = tr!("status.no-host-selected");
                }
            }
            // The **rotation**, from the host menu.
            A::RotateKey => {
                if let Some(alias) = self.selected_host_alias() {
                    self.open_rotation(&alias);
                } else {
                    self.note = tr!("status.no-host-selected");
                }
            }
            A::InstallKey => {
                if let Some(alias) = self.selected_host_alias() {
                    self.open_rotation(&alias);
                } else {
                    self.note = tr!("status.no-host-selected");
                }
            }
            A::RotateFolder | A::InstallFolder => {
                if let Some(path) = self.selected_folder_path() {
                    self.open_key_batch(&path);
                } else {
                    self.note = tr!("status.no-folder-selected");
                }
            }
            // Remote authorized keys: the keys a host's account accepts.
            A::ServerKeys => {
                if let Some(alias) = self.selected_host_alias() {
                    self.open_remote_keys(&alias);
                } else {
                    self.note = tr!("status.no-host-selected");
                }
            }
            A::ServerKeysFolder => {
                if let Some(path) = self.selected_folder_path() {
                    self.open_remote_keys_folder(&path);
                } else {
                    self.note = tr!("status.no-folder-selected");
                }
            }
            A::FolderKey => {
                if let Some(path) = self.selected_folder_path() {
                    self.open_folder_key(&path);
                } else {
                    self.note = tr!("status.no-folder-selected");
                }
            }
            // **Forget the saved password**, from the host menu. It is the
            // same rule the host panel's *Forget* button applies, and it
            // goes through the same code — two ways of doing one thing is
            // one way too many.
            A::ForgetPassword => {
                if let Some(alias) = self.selected_host_alias() {
                    self.forget_password_of(&alias);
                } else {
                    self.note = tr!("status.no-host-selected");
                }
            }
            // --- the tree's own rows --------------
            //
            // Every one of them goes through the **store**, and the tree is
            // re-read after every write: the sidebar is the visible proof
            // that the change happened.
            A::NewSession => {
                self.open_connect_dialog_for(None);
            }
            A::NewFolder => {
                self.open_tree_prompt(crate::tree_menu::new_folder_prompt(None));
            }
            A::ImportFromConfig => {
                self.open_import_checklist();
            }
            A::SortManual => {
                self.set_tree_sort(emuterra_session::tree_order::TreeSort::Manual);
            }
            A::SortName => {
                self.set_tree_sort(emuterra_session::tree_order::TreeSort::Name);
            }
            A::SortNameDesc => {
                self.set_tree_sort(emuterra_session::tree_order::TreeSort::NameDesc);
            }
            A::SortHost => {
                self.set_tree_sort(emuterra_session::tree_order::TreeSort::Host);
            }
            A::NewSessionInFolder => {
                if let Some(path) = self.selected_folder_path() {
                    self.open_connect_dialog_for(Some(path));
                } else {
                    self.note = tr!("status.no-folder-selected");
                }
            }
            A::NewSubfolder => {
                if let Some(path) = self.selected_folder_path() {
                    self.open_tree_prompt(crate::tree_menu::new_folder_prompt(Some(&path)));
                } else {
                    self.note = tr!("status.no-folder-selected");
                }
            }
            A::RenameFolder => {
                if let Some(path) = self.selected_folder_path() {
                    self.open_tree_prompt(crate::tree_menu::rename_folder_prompt(&path));
                } else {
                    self.note = tr!("status.no-folder-selected");
                }
            }
            A::DeleteFolder => {
                if let Some(path) = self.selected_folder_path() {
                    self.delete_folder(&path);
                } else {
                    self.note = tr!("status.no-folder-selected");
                }
            }
            A::ConnectHost => {
                if let Some(alias) = self.selected_host_alias() {
                    let _ = self.start_connecting(&alias);
                } else {
                    self.note = tr!("status.no-host-selected");
                }
            }
            A::OpenFiles => {
                // The host's **files**: the Files tab opens, and the host starts
                // connecting so the files arrive with the session instead of
                // after a second click.
                if let Some(alias) = self.selected_host_alias() {
                    self.open_host_files(&alias);
                } else {
                    self.note = tr!("status.no-host-selected");
                }
            }
            A::DuplicateHost => {
                self.duplicate_selected_host();
            }
            A::RenameHost => {
                if let Some(alias) = self.selected_host_alias() {
                    self.open_tree_prompt(crate::tree_menu::rename_host_prompt(&alias));
                } else {
                    self.note = tr!("status.no-host-selected");
                }
            }
            A::MoveToFolder => {
                if let Some(alias) = self.selected_host_alias() {
                    self.open_tree_prompt(crate::tree_menu::move_to_folder_prompt(&alias));
                } else {
                    self.note = tr!("status.no-host-selected");
                }
            }
            A::DeleteHost => {
                if let Some(alias) = self.selected_host_alias() {
                    self.delete_bookmark_with_undo(&alias);
                } else {
                    self.note = tr!("status.no-host-selected");
                }
            }
            // --- the SFTP browser's rows ------------------------
            A::SftpOpen => {
                if let Some(index) = self.sftp.as_ref().and_then(|pane| pane.cursor_index()) {
                    self.sftp_activate(index);
                } else {
                    self.note = tr!("file-ops.no-entry");
                }
            }
            A::SftpDownload => self.download_with_picker(),
            A::SftpUpload => self.upload_with_picker(),
            A::SftpUploadFolder => self.upload_folder_with_picker(),
            A::SftpNewFolder => self.sftp_new_folder(),
            A::SftpRename => self.sftp_rename(),
            A::SftpDuplicate => self.sftp_duplicate(),
            A::SftpDelete => self.sftp_delete(),
            A::SftpPermissions => self.sftp_permissions(),
            A::SftpProperties => self.sftp_properties(),
            A::SftpCopyPath => self.sftp_copy_path(),
            A::SftpRefresh => self.sftp_refresh(),
            // The **Files page**'s own two actions.
            A::FilesRename => self.files_rename(),
            A::FilesDelete => self.files_delete(),
            // The Files page's **More** menu: its rows are the page's own
            // commands, and the answer is the answer the toolbar's button
            // gives.
            A::FilesTool(tool) => self.files_page_tool_run(tool),
            A::SftpUp => self.sftp_go_up(),
            A::SftpGoTo => self.open_sftp_path(),
        }
    }
}
impl TerminalApp {
    /// Whether the program in the active pane asked for bracketed paste.
    ///
    /// The pane's **own** mode, read at the moment of the paste: a program
    /// that turns the bracket on while the window is open must get the
    /// bracket, and a mode read once at start-up would be a mode that never
    /// changes.
    pub(super) fn pane_asked_for_bracket(&self) -> bool {
        self.active_pane()
            .map(|p| p.session.terminal().grid().modes().bracketed_paste)
            .unwrap_or(false)
    }

    /// Whether a paste into `targets` reaches every one of them bracketed: each
    /// program asked for it and the setting allows it.
    pub(super) fn paste_is_bracketed_for(&self, targets: &[crate::pane_tree::PaneId]) -> bool {
        self.paste_config.bracketed
            && targets.iter().all(|id| {
                self.pane_index_of(*id)
                    .and_then(|index| self.panes.get(index))
                    .is_some_and(|p| p.session.terminal().grid().modes().bracketed_paste)
            })
    }

    /// Opens the paste panel for the paste that is waiting.
    pub(super) fn open_paste_dialog(&mut self) {
        let Some(pending) = self.pending_paste.clone() else {
            return;
        };
        let panel = crate::paste_dialog::modal_with_default(
            &pending.findings,
            pending.text.len(),
            self.paste_config.warning_kb,
            self.paste_config.default_paste,
        );
        // The **clipboard** mark, and the mark the panel that asks about a
        // clipboard the **server** wanted uses as well: the two panels are the
        // two questions about one clipboard.
        self.open_modal(panel, crate::icons::dialog_icon("dialog.paste"));
    }
}

#[cfg(test)]
mod shortcut_tests {
    use super::*;
    use crate::chrome::ChromeAction as C;

    /// The row action that does what a key's action does, if a row can.
    /// No wildcard: a new key action has to be placed here.
    fn row_action(action: Action) -> Option<C> {
        use crate::mouse::Zoom;
        Some(match action {
            Action::Quit => C::Quit,
            Action::CloseTab => C::CloseTab,
            Action::ToggleFilter => C::ToggleFilter,
            Action::Zoom(Zoom::In) => C::ZoomIn,
            Action::Zoom(Zoom::Out) => C::ZoomOut,
            Action::Zoom(Zoom::Reset) => C::ZoomReset,
            Action::JumpToBottom => C::JumpToBottom,
            Action::FindInScrollback => C::FindInScrollback,
            Action::ShowHelp => C::ShowHelp,
            Action::SplitPane(axis) => C::SplitPane(axis),
            Action::Quad => C::SplitIntoFour,
            Action::ToggleSidebar => C::ToggleSidebar,
            Action::OpenParallel => C::OpenParallel,
            Action::OpenTunnels => C::OpenTunnels,
            Action::CommandPalette => C::ShowCommandPalette,
            Action::ToggleBroadcast => C::ToggleBroadcast,
            Action::NewTab => C::NewLocalSession,
            Action::NewWindow => C::NewWindow,
            Action::ClearScrollback => C::ClearScrollback,
            Action::Write(_)
            | Action::None
            | Action::ToggleOverlay
            | Action::ImageActions
            | Action::OpenMenuBar
            | Action::FocusRegion(_)
            | Action::ScrollHistory(_)
            | Action::NextPane
            | Action::PrevPane
            | Action::Detach
            | Action::CloseWindow
            | Action::SwapPane(_)
            | Action::ReloadSshConfig
            | Action::ExitMultiExec
            | Action::NextTab
            | Action::PrevTab
            | Action::Paste
            | Action::Copy
            | Action::CopyMode
            | Action::SelectAll
            | Action::SelectToLineStart
            | Action::SelectToLineEnd
            | Action::FocusQuickConnect
            | Action::AiPalette
            | Action::PrevPrompt
            | Action::NextPrompt
            | Action::Rerun
            | Action::MarkPrompt => return None,
        })
    }

    #[test]
    fn every_listed_action_shows_its_key() {
        let bindings = crate::app::Bindings::schema_defaults();
        let palette = crate::command_palette::action_entries(&bindings);
        let mut wrong = Vec::new();
        for (key, binding) in bindings.clone().named_mut() {
            if binding.is_never() || binding.is_chord() {
                continue;
            }
            let Some(wanted) = row_action(action_for(binding.as_key(), &bindings)) else {
                continue;
            };
            let shown = binding.display();
            for row in crate::menu_bar::MENUS.iter().flat_map(|m| m.entries) {
                if row.action == wanted
                    && row.chord.map(|c| c.text(&bindings)).as_ref() != Some(&shown)
                {
                    wrong.push(format!("menu {} lacks {key}", row.label_key));
                }
            }
            for entry in &palette {
                if entry.target == crate::command_palette::Target::Action(wanted)
                    && entry.chord.as_ref() != Some(&shown)
                {
                    wrong.push(format!("palette {} lacks {key}", entry.label));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
