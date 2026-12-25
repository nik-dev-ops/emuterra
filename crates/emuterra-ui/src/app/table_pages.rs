//! The **Hosts page** and the **Keybindings page** in the window.
//!
//! ## What these two are
//!
//! The host **manager** and the keybindings **panel** were modal sheets: a
//! floating panel over the terminal that took the keyboard and was thrown away
//! when it closed. The two **pages** are tabs in the strip: they are drawn in
//! the band over the terminal, the terminal behind them keeps running, and the
//! keys a page does not want go on to the shell — the same rule the Settings,
//! the Files, the Help, the Diagnostics and the Commands pages keep.
//!
//! ## What the window owns
//!
//! The **model** is the page's own (in [`crate::hosts_page`] and
//! [`crate::keybindings_page`]), and the window holds it, opens it, closes it
//! and answers the keys. The **drawing** is the chrome's (in
//! [`crate::chrome`]), so the painter and the hit map read the same layout.

use emuterra_session::tr;

use super::{refused_binding_fault, Bindings, Focus, TerminalApp};
use crate::chrome;
use crate::hosts_page::{self, HostsKey, HostsPage, HostsRegion};
use crate::keybindings_page::{self, KeybindingsKey, KeybindingsPage, KeybindingsRegion};

impl TerminalApp {
    // -- the Hosts page -----------------------------------------------------

    /// Opens the **Keybindings page** — the answer the old name gave.
    ///
    /// The name is the **panel's** (the keybindings were a sheet), and it is
    /// kept so the callers that ask for the keybindings keep asking for them.
    pub fn open_keybindings_dialog(&mut self) -> bool {
        self.open_keybindings_page()
    }

    /// The **Hosts page**'s own model, when it is open.
    ///
    /// The page's state is the window's, and a test that wants to read it
    /// asks here — the same door every other page's model has.
    pub fn hosts_page_model(&self) -> Option<&HostsPage> {
        self.hosts_page.as_ref()
    }

    /// The **Hosts page**'s own model, **mutable** — for the tests that
    /// drive the page's filter and its choice.
    pub fn hosts_page_model_mut(&mut self) -> Option<&mut HostsPage> {
        self.hosts_page.as_mut()
    }

    /// The **Keybindings page**'s own model, when it is open.
    pub fn keybindings_page_model(&self) -> Option<&KeybindingsPage> {
        self.keybindings_page.as_ref()
    }

    /// The **Keybindings page**'s own model, **mutable** — for the tests
    /// that drive the page's search and its choice.
    pub fn keybindings_page_model_mut(&mut self) -> Option<&mut KeybindingsPage> {
        self.keybindings_page.as_mut()
    }

    /// Whether the **Hosts page** is open — the answer the old name gave.
    ///
    /// The name is the **modal's** (the manager was a sheet), and it is kept
    /// so the tests and the callers that ask "is the list of hosts on screen?"
    /// keep asking it — the answer is the same one, in the page's own words.
    pub fn manager_is_open(&self) -> bool {
        self.hosts_page.is_some()
    }

    /// Whether the **Keybindings page** is open — the answer the old name
    /// gave.
    ///
    /// The name is the **panel's** (the keybindings were a sheet), and it is
    /// kept so the callers that ask "is the table of bindings on screen?" keep
    /// asking it — the answer is the same one, in the page's own words.
    pub fn keybindings_is_open(&self) -> bool {
        self.keybindings_page.is_some()
    }

    /// Opens the **Hosts page** — every configured host and every bookmark.
    ///
    /// The page is a **tab** in the strip: it is drawn in the band over the
    /// terminal, and the terminal behind it keeps running.
    ///
    /// ## Opening it twice **focuses** the page
    ///
    /// Not a toggle: the page is where the hosts are, and a person who
    /// pressed *Manage hosts…* twice means *show me the hosts again* — not
    /// *hide them*.
    pub fn open_hosts_page(&mut self) -> bool {
        if self.hosts_page_is_shown() {
            let Some(index) = self.hosts_tab_index() else {
                return false;
            };
            self.select_tab(index);
            self.request_redraw();
            return true;
        }
        if !self.build_hosts_page() {
            return false;
        }
        // The **pane behind** the page: the page's tab owns no session, and
        // the terminal behind it does — the pane the person was looking at
        // when the page opened.
        self.hosts_behind = self
            .active_pane_index()
            .and_then(|index| self.pane_id(index));
        let Some(index) = self.hosts_tab_index() else {
            return false;
        };
        self.focus = Focus::Hosts;
        self.select_tab(index);
        self.request_redraw();
        true
    }

    /// Builds the page's **model** — the rows and the note about the ssh
    /// config's problems.
    fn build_hosts_page(&mut self) -> bool {
        let Some((candidates, problems)) = self.host_candidates_and_problems() else {
            self.note = emuterra_session::tr!("status.host-manager-unavailable").to_string();
            return false;
        };
        let Some(source) = self.host_source.clone() else {
            return false;
        };
        let bookmarks =
            emuterra_session::bookmarks::BookmarkStore::new(source.bookmarks.clone()).load();
        // A file that could not be read is a sentence that names the **path**
        // and the action, not an empty list. The page is still opened — the
        // ssh config's hosts are there to show — and the error is drawn above
        // them.
        let (bookmarks, error) = match bookmarks {
            Ok(bookmarks) => (bookmarks, None),
            Err(_) => (
                Vec::new(),
                Some(crate::empty_states::error_state(
                    crate::empty_states::ListId::HostManager,
                    &source.bookmarks.to_string_lossy(),
                )),
            ),
        };
        let rows = hosts_page::rows(&candidates, &bookmarks, &source.bookmarks);
        let mut page = hosts_page::HostsPage::new(rows).with_problems(problems);
        if let Some(error) = error {
            page = page.with_error(error);
        }
        self.hosts_page = Some(page);
        true
    }

    /// The **Hosts page**'s tab index — where the page's tab is in the strip.
    ///
    /// The page is **after** the other pages (the pages are last in the
    /// strip, so opening it moves no session tab).
    pub fn hosts_tab_index(&self) -> Option<usize> {
        self.hosts_page.as_ref().map(|_| {
            usize::from(self.home_tab())
                + self.tabs.len()
                + usize::from(self.settings_tab)
                + usize::from(self.files_tab)
                + usize::from(self.help_tab)
                + usize::from(self.diagnostics.is_some())
                + usize::from(self.commands_page.is_some())
                + usize::from(self.pages().form)
                + usize::from(self.keybindings_page.is_some())
        })
    }

    /// Whether the **Hosts page** is the one showing.
    pub fn hosts_page_is_shown(&self) -> bool {
        self.hosts_page.is_some() && Some(self.active_tab) == self.hosts_tab_index()
    }

    /// Closes the **Hosts page**'s **tab**.
    ///
    /// The page's own `✕` and the page's own **tab** are the same thing: closing either closes the page, and the
    /// terminal's tab is **untouched** — a page owns no session.
    pub fn close_hosts_tab(&mut self) -> bool {
        let Some(index) = self.hosts_tab_index() else {
            return false;
        };
        self.hosts_page = None;
        if self.active_tab == index {
            self.active_tab = crate::tabs::active_after_close(
                self.home_tab(),
                self.tabs.len(),
                crate::tabs::Pages {
                    settings: self.settings_tab,
                    files: self.files_tab,
                    help: self.help_tab,
                    diagnostics: self.diagnostics.is_some(),
                    commands: self.commands_page.is_some(),
                    form: self.pages().form,
                    hosts: false,
                    keybindings: self.keybindings_page.is_some(),
                },
                self.active_tab,
                index,
            );
        }
        if self.focus == Focus::Hosts {
            self.focus = Focus::Terminal;
        }
        self.request_redraw();
        true
    }

    /// The **Hosts page**'s content, as the painter reads it.
    pub fn hosts_page_view(&self) -> Option<chrome::HostsPageView> {
        if !self.hosts_page_is_shown() {
            return None;
        }
        let page = self.hosts_page.as_ref()?;
        let lines = hosts_page_lines(page);
        let selected = hosts_page_selected(page, &lines);
        let field = chrome::TableField {
            value: page.filter().to_string(),
            placeholder: emuterra_session::tr!("host-manager.filter").to_string(),
            caret: page.filter_field().display_caret(),
            selection: page.filter_field().display_selection(),
            focused: page.region() == HostsRegion::Filter,
        };
        let header = hosts_page::HostRow::header().to_vec();
        let foot: Vec<chrome::TableFootButton> = hosts_page::foot_buttons()
            .into_iter()
            .enumerate()
            .map(|(index, button)| chrome::TableFootButton {
                hit: chrome::Hit::HostsFootButton(index),
                button,
            })
            .collect();
        let layout = self.hosts_page_layout(&lines, &header, &foot);
        Some(chrome::HostsPageView {
            title: emuterra_session::tr!(hosts_page::TITLE).to_string(),
            field,
            header,
            lines,
            selected,
            selected_row: page.selected(),
            rows_have_the_keyboard: page.region() == HostsRegion::Rows,
            region: page.region(),
            foot,
            layout,
            empty: Some(page.empty_state()),
        })
    }

    /// The **Hosts page**'s layout, measured **once** per caller.
    ///
    /// The painter and the hit map read the **same** layout: a row that is
    /// drawn and a row that is clicked are the same row.
    fn hosts_page_layout(
        &self,
        lines: &[chrome::TableLine],
        _header: &[String],
        foot: &[chrome::TableFootButton],
    ) -> chrome::TablePageLayout {
        let l = chrome::layout(self.last_size, &self.chrome);
        let m = chrome::Measurer::new(&self.faces.ui, self.chrome.font_px);
        chrome::table_page_layout(
            l.terminal,
            &self.chrome,
            &m,
            &chrome::TablePageSpec {
                has_field: true,
                has_header: true,
                foot: foot.iter().map(|b| b.button.clone()).collect(),
                total: lines.len(),
                scroll: self.hosts_page.as_ref().map(|p| p.scroll()).unwrap_or(0),
            },
        )
    }

    /// The **Hosts page**'s keys — the page's own, and only its own.
    ///
    /// A page is not a keyboard trap.
    pub fn hosts_page_press(&mut self, key: emuterra_termcore::Key) -> bool {
        if !self.hosts_page_is_shown() {
            return false;
        }
        let Some(page) = self.hosts_page.as_ref() else {
            return false;
        };
        let region = page.region();
        if region == HostsRegion::Filter {
            if let Some(page) = self.hosts_page.as_mut() {
                let field = page.filter_field_mut();
                if let Some(outcome) =
                    super::fields::apply_page_field_key(field, key, self.clipboard.as_mut())
                {
                    if outcome.changed {
                        page.refilter_now();
                    }
                    if let Some(note) = outcome.note {
                        self.note = note;
                    }
                    self.request_redraw();
                    return true;
                }
            }
        }
        let effect = hosts_page::page_key(region, &key);
        match effect {
            HostsKey::Pass => false,
            HostsKey::Take => true,
            HostsKey::Text(c) => {
                self.hosts_filter_edit(|page| {
                    page.filter_field_mut().insert(c);
                    page.refilter_now();
                });
                self.request_redraw();
                true
            }
            HostsKey::Backspace => {
                self.hosts_filter_edit(|page| {
                    page.filter_field_mut().backspace();
                    page.refilter_now();
                });
                self.request_redraw();
                true
            }
            HostsKey::Delete => {
                self.hosts_filter_edit(|page| {
                    page.filter_field_mut().delete();
                    page.refilter_now();
                });
                self.request_redraw();
                true
            }
            HostsKey::MoveLeft => {
                self.hosts_filter_edit(|page| page.filter_field_mut().left());
                self.request_redraw();
                true
            }
            HostsKey::MoveRight => {
                self.hosts_filter_edit(|page| page.filter_field_mut().right());
                self.request_redraw();
                true
            }
            HostsKey::Home => {
                self.hosts_filter_edit(|page| page.filter_field_mut().home());
                self.request_redraw();
                true
            }
            HostsKey::End => {
                self.hosts_filter_edit(|page| page.filter_field_mut().end());
                self.request_redraw();
                true
            }
            HostsKey::Up => {
                let moved = self
                    .hosts_page
                    .as_mut()
                    .is_some_and(|page| page.move_selection(-1));
                if moved {
                    self.reveal_hosts_row();
                }
                self.request_redraw();
                true
            }
            HostsKey::Down => {
                let moved = self
                    .hosts_page
                    .as_mut()
                    .is_some_and(|page| page.move_selection(1));
                if moved {
                    self.reveal_hosts_row();
                }
                self.request_redraw();
                true
            }
            HostsKey::PageUp => {
                let visible = self.hosts_visible_lines();
                if let Some(page) = self.hosts_page.as_mut() {
                    page.scroll_by(-(visible.max(1) as isize));
                }
                self.request_redraw();
                true
            }
            HostsKey::PageDown => {
                let visible = self.hosts_visible_lines();
                if let Some(page) = self.hosts_page.as_mut() {
                    page.scroll_by(visible.max(1) as isize);
                }
                self.request_redraw();
                true
            }
            HostsKey::Activate => {
                // The **row** the keyboard is on: its details open, the same
                // answer the *Details…* button gives.
                if region == HostsRegion::Rows {
                    self.hosts_open_details();
                }
                self.request_redraw();
                true
            }
            HostsKey::Leave => {
                // `Esc` gives the keyboard **back** and the page **stays
                // shown**: a page is a tab, and the tab behind it is still
                // running.
                self.page_escape();
                true
            }
            HostsKey::Next => {
                if let Some(page) = self.hosts_page.as_mut() {
                    page.set_region(page.region().next());
                }
                self.request_redraw();
                true
            }
            HostsKey::Previous => {
                if let Some(page) = self.hosts_page.as_mut() {
                    page.set_region(page.region().previous());
                }
                self.request_redraw();
                true
            }
        }
    }

    /// Edits the **filter field** of the Hosts page, and re-filters the
    /// list around it.
    fn hosts_filter_edit(&mut self, edit: impl FnOnce(&mut HostsPage)) {
        if let Some(page) = self.hosts_page.as_mut() {
            edit(page);
        }
    }

    /// Brings the **chosen** host on screen.
    fn reveal_hosts_row(&mut self) {
        let visible = self.hosts_visible_lines();
        if let Some(page) = self.hosts_page.as_mut() {
            page.reveal(visible);
        }
    }

    /// How many rows the **Hosts page**'s band holds.
    fn hosts_visible_lines(&self) -> usize {
        let Some(page) = self.hosts_page.as_ref() else {
            return 1;
        };
        let lines = hosts_page_lines(page);
        let header = hosts_page::HostRow::header().to_vec();
        let foot: Vec<chrome::TableFootButton> = hosts_page::foot_buttons()
            .into_iter()
            .enumerate()
            .map(|(index, button)| chrome::TableFootButton {
                hit: chrome::Hit::HostsFootButton(index),
                button,
            })
            .collect();
        self.hosts_page_layout(&lines, &header, &foot).visible
    }

    /// A **button** of the **Hosts page**'s foot was pressed — by its place
    /// in the foot, which is the order the buttons are drawn in.
    ///
    /// The click and the keyboard reach the same answer this way: the
    /// **ordinal** is the button's own place, and the button's own key is
    /// what the answer is about.
    pub fn hosts_page_button_by_ordinal(&mut self, ordinal: usize) -> bool {
        let buttons = hosts_page::foot_buttons();
        let Some(button) = buttons.get(ordinal) else {
            return false;
        };
        self.hosts_page_button(&button.key)
    }

    /// **Activates** the **row** the pointer chose — the host's details open,
    /// the same answer the keyboard's `Enter` gives.
    pub(crate) fn hosts_activate_row(&mut self) {
        self.hosts_open_details();
    }

    /// A **button** of the **Keybindings page**'s foot was pressed — by its
    /// place in the foot, which is the order the buttons are drawn in.
    pub fn keybindings_page_button_by_ordinal(&mut self, ordinal: usize) -> bool {
        let buttons = keybindings_page::foot_buttons();
        let Some(button) = buttons.get(ordinal) else {
            return false;
        };
        self.keybindings_page_button(&button.key)
    }

    /// The **Hosts page**'s lines — the note, the door, the group headings
    /// and the rows — as the painter reads them.
    ///
    /// The **projection** a test uses to read what is on the page, and the
    /// same list the painter and the hit map read.
    pub fn hosts_page_lines(&self) -> Option<Vec<chrome::TableLine>> {
        if !self.hosts_page_is_shown() {
            return None;
        }
        Some(hosts_page_lines(self.hosts_page.as_ref()?))
    }

    /// The **Keybindings page**'s lines — the rows — as the painter reads
    /// them.
    pub fn keybindings_page_lines(&self) -> Option<Vec<chrome::TableLine>> {
        if !self.keybindings_page_is_shown() {
            return None;
        }
        Some(keybindings_page_lines(self.keybindings_page.as_ref()?))
    }

    /// The **Hosts page**'s foot buttons, as their **keys**, in the order they
    /// are drawn.
    ///
    /// The projection a test uses to find a button without knowing how many
    /// stand before it — the page's own foot, and not the panel's.
    pub fn hosts_page_buttons(&self) -> Vec<String> {
        hosts_page::foot_buttons()
            .into_iter()
            .map(|button| button.key.to_string())
            .collect()
    }

    /// The **Keybindings page**'s foot buttons, as their **keys**, in the
    /// order they are drawn.
    pub fn keybindings_page_buttons(&self) -> Vec<String> {
        keybindings_page::foot_buttons()
            .into_iter()
            .map(|button| button.key.to_string())
            .collect()
    }

    /// Presses the **Hosts page**'s foot button at `ordinal`, and reports the
    /// button's **key**.
    ///
    /// The **ordinal** is the button's own place in the foot — the order
    /// the foot is drawn in — so a test reaches the button the way a
    /// person reaches it and does not have to know how many stand before it.
    pub fn hosts_page_button_press(&mut self, ordinal: usize) -> Option<String> {
        let buttons = hosts_page::foot_buttons();
        let button = buttons.get(ordinal)?;
        let key = button.key.to_string();
        self.hosts_page_button(&key);
        Some(key)
    }

    /// Presses the **Keybindings page**'s foot button at `ordinal`, and
    /// reports the button's **key**.
    pub fn keybindings_page_button_press(&mut self, ordinal: usize) -> Option<String> {
        let buttons = keybindings_page::foot_buttons();
        let button = buttons.get(ordinal)?;
        let key = button.key.to_string();
        self.keybindings_page_button(&key);
        Some(key)
    }

    /// A **button** of the **Hosts page**'s foot was pressed.
    pub fn hosts_page_button(&mut self, key: &str) -> bool {
        match key {
            hosts_page::IMPORT => {
                self.open_import_checklist();
                true
            }
            hosts_page::DETAILS => {
                self.hosts_open_details();
                true
            }
            hosts_page::KEYS => {
                self.hosts_open_group_keys();
                true
            }
            hosts_page::NEW => {
                self.open_new_host();
                true
            }
            hosts_page::DIAGNOSTICS => {
                self.open_diagnostics_page();
                true
            }
            hosts_page::IMPORT_FROM_CONFIG => {
                self.open_import_checklist();
                true
            }
            hosts_page::IMPORT_FROM_OTHER => {
                self.open_import_source();
                true
            }
            _ => false,
        }
    }

    /// Opens the **details** of the host the keyboard is on.
    fn hosts_open_details(&mut self) {
        let Some(alias) = self
            .hosts_page
            .as_ref()
            .and_then(|page| page.selected_host())
            .map(|row| row.alias.clone())
        else {
            self.note = emuterra_session::tr!("status.no-host-selected").to_string();
            return;
        };
        self.open_host_details(&alias);
    }

    /// Opens the **folder checklist** of the host the keyboard is on.
    fn hosts_open_group_keys(&mut self) {
        let Some(group) = self
            .hosts_page
            .as_ref()
            .and_then(|page| page.selected_host())
            .and_then(|row| row.group.clone())
        else {
            self.note = emuterra_session::tr!("status.host-in-no-folder").to_string();
            return;
        };
        self.open_key_batch(&group);
    }

    // -- the Keybindings page ------------------------------------------------

    /// Opens the **Keybindings page** — the table of rebindable actions.
    ///
    /// The name is the **panel's** (the keybindings were a sheet), and it is
    /// kept so the callers that ask for the keybindings keep asking for them —
    /// the answer is the same one, in the page's own words.
    ///
    /// The page is a **tab** in the strip: it is drawn in the band over the
    /// terminal, and the terminal behind it keeps running.
    ///
    /// ## Opening it twice **focuses** the page
    ///
    /// Not a toggle: the page is where the bindings are, and a person who
    /// pressed *Keyboard shortcuts* twice means *show me the bindings again* —
    /// not *hide them*.
    pub fn open_keybindings_page(&mut self) -> bool {
        if self.keybindings_page_is_shown() {
            let Some(index) = self.keybindings_tab_index() else {
                return false;
            };
            self.select_tab(index);
            self.request_redraw();
            return true;
        }
        let path = self.settings_path.clone();
        let timeout = self.chord_timeout();
        let page = keybindings_page::KeybindingsPage::from_settings(
            &self.settings,
            path.as_deref(),
            timeout,
        );
        self.keybindings_page = Some(page);
        // The **pane behind** the page: the page's tab owns no session, and
        // the terminal behind it does.
        self.keybindings_behind = self
            .active_pane_index()
            .and_then(|index| self.pane_id(index));
        let Some(index) = self.keybindings_tab_index() else {
            return false;
        };
        self.focus = Focus::Keybindings;
        self.select_tab(index);
        self.request_redraw();
        true
    }

    /// The **Keybindings page**'s tab index — where the page's tab is in the
    /// strip.
    pub fn keybindings_tab_index(&self) -> Option<usize> {
        self.keybindings_page.as_ref().map(|_| {
            usize::from(self.home_tab())
                + self.tabs.len()
                + usize::from(self.settings_tab)
                + usize::from(self.files_tab)
                + usize::from(self.help_tab)
                + usize::from(self.diagnostics.is_some())
                + usize::from(self.commands_page.is_some())
                + usize::from(self.pages().form)
                + usize::from(self.hosts_page.is_some())
        })
    }

    /// Whether the **Keybindings page** is the one showing.
    pub fn keybindings_page_is_shown(&self) -> bool {
        self.keybindings_page.is_some() && Some(self.active_tab) == self.keybindings_tab_index()
    }

    /// Closes the **Keybindings page**'s **tab**.
    pub fn close_keybindings_tab(&mut self) -> bool {
        let Some(index) = self.keybindings_tab_index() else {
            return false;
        };
        self.keybindings_page = None;
        if self.active_tab == index {
            self.active_tab = crate::tabs::active_after_close(
                self.home_tab(),
                self.tabs.len(),
                crate::tabs::Pages {
                    settings: self.settings_tab,
                    files: self.files_tab,
                    help: self.help_tab,
                    diagnostics: self.diagnostics.is_some(),
                    commands: self.commands_page.is_some(),
                    form: self.pages().form,
                    hosts: self.hosts_page.is_some(),
                    keybindings: false,
                },
                self.active_tab,
                index,
            );
        }
        if self.focus == Focus::Keybindings {
            self.focus = Focus::Terminal;
        }
        self.request_redraw();
        true
    }

    /// The **Keybindings page**'s content, as the painter reads it.
    pub fn keybindings_page_view(&self) -> Option<chrome::KeybindingsPageView> {
        if !self.keybindings_page_is_shown() {
            return None;
        }
        let page = self.keybindings_page.as_ref()?;
        let lines = keybindings_page_lines(page);
        let selected = keybindings_page_selected(page, &lines);
        let field = chrome::TableField {
            value: page.search().to_string(),
            placeholder: emuterra_session::tr!("keybindings-page.search-placeholder").to_string(),
            caret: page.search_field().display_caret(),
            selection: page.search_field().display_selection(),
            focused: page.region() == KeybindingsRegion::Search,
        };
        let foot: Vec<chrome::TableFootButton> = keybindings_page::foot_buttons()
            .into_iter()
            .enumerate()
            .map(|(index, button)| chrome::TableFootButton {
                hit: chrome::Hit::KeybindingsFootButton(index),
                button,
            })
            .collect();
        let layout = self.keybindings_page_layout(&lines, &foot);
        Some(chrome::KeybindingsPageView {
            title: emuterra_session::tr!(keybindings_page::TITLE).to_string(),
            field,
            header: keybindings_page::header(),
            lines,
            selected,
            selected_row: page.selected(),
            rows_have_the_keyboard: page.region() == KeybindingsRegion::Rows,
            region: page.region(),
            foot,
            layout,
        })
    }

    /// The **Keybindings page**'s layout, measured **once** per caller.
    fn keybindings_page_layout(
        &self,
        lines: &[chrome::TableLine],
        foot: &[chrome::TableFootButton],
    ) -> chrome::TablePageLayout {
        let l = chrome::layout(self.last_size, &self.chrome);
        let m = chrome::Measurer::new(&self.faces.ui, self.chrome.font_px);
        chrome::table_page_layout(
            l.terminal,
            &self.chrome,
            &m,
            &chrome::TablePageSpec {
                has_field: true,
                has_header: true,
                foot: foot.iter().map(|b| b.button.clone()).collect(),
                total: lines.len(),
                scroll: self
                    .keybindings_page
                    .as_ref()
                    .map(|p| p.scroll())
                    .unwrap_or(0),
            },
        )
    }

    /// The **Keybindings page**'s keys — the page's own, and only its own.
    pub fn keybindings_page_press(&mut self, key: emuterra_termcore::Key) -> bool {
        if !self.keybindings_page_is_shown() {
            return false;
        }
        let Some(page) = self.keybindings_page.as_ref() else {
            return false;
        };
        let region = page.region();
        if region == KeybindingsRegion::Search {
            if let Some(page) = self.keybindings_page.as_mut() {
                let field = page.search_field_mut();
                if let Some(outcome) =
                    super::fields::apply_page_field_key(field, key, self.clipboard.as_mut())
                {
                    if outcome.changed {
                        page.refilter_now();
                    }
                    if let Some(note) = outcome.note {
                        self.note = note;
                    }
                    self.request_redraw();
                    return true;
                }
            }
        }
        let effect = keybindings_page::page_key(region, &key);
        match effect {
            KeybindingsKey::Pass => false,
            KeybindingsKey::Take => true,
            KeybindingsKey::Text(c) => {
                self.keybindings_search_edit(|page| {
                    page.search_field_mut().insert(c);
                    page.refilter_now();
                });
                self.request_redraw();
                true
            }
            KeybindingsKey::Backspace => {
                self.keybindings_search_edit(|page| {
                    page.search_field_mut().backspace();
                    page.refilter_now();
                });
                self.request_redraw();
                true
            }
            KeybindingsKey::Delete => {
                self.keybindings_search_edit(|page| {
                    page.search_field_mut().delete();
                    page.refilter_now();
                });
                self.request_redraw();
                true
            }
            KeybindingsKey::MoveLeft => {
                self.keybindings_search_edit(|page| page.search_field_mut().left());
                self.request_redraw();
                true
            }
            KeybindingsKey::MoveRight => {
                self.keybindings_search_edit(|page| page.search_field_mut().right());
                self.request_redraw();
                true
            }
            KeybindingsKey::Home => {
                self.keybindings_search_edit(|page| page.search_field_mut().home());
                self.request_redraw();
                true
            }
            KeybindingsKey::End => {
                self.keybindings_search_edit(|page| page.search_field_mut().end());
                self.request_redraw();
                true
            }
            KeybindingsKey::Up => {
                let moved = self
                    .keybindings_page
                    .as_mut()
                    .is_some_and(|page| page.move_selection(-1));
                if moved {
                    self.reveal_keybindings_row();
                }
                self.request_redraw();
                true
            }
            KeybindingsKey::Down => {
                let moved = self
                    .keybindings_page
                    .as_mut()
                    .is_some_and(|page| page.move_selection(1));
                if moved {
                    self.reveal_keybindings_row();
                }
                self.request_redraw();
                true
            }
            KeybindingsKey::PageUp => {
                let visible = self.keybindings_visible_lines();
                if let Some(page) = self.keybindings_page.as_mut() {
                    page.scroll_by(-(visible.max(1) as isize));
                }
                self.request_redraw();
                true
            }
            KeybindingsKey::PageDown => {
                let visible = self.keybindings_visible_lines();
                if let Some(page) = self.keybindings_page.as_mut() {
                    page.scroll_by(visible.max(1) as isize);
                }
                self.request_redraw();
                true
            }
            KeybindingsKey::Activate => {
                if region == KeybindingsRegion::Rows {
                    self.keybindings_start_recording();
                }
                self.request_redraw();
                true
            }
            KeybindingsKey::Leave => {
                self.page_escape();
                true
            }
            KeybindingsKey::Next => {
                if let Some(page) = self.keybindings_page.as_mut() {
                    page.set_region(page.region().next());
                }
                self.request_redraw();
                true
            }
            KeybindingsKey::Previous => {
                if let Some(page) = self.keybindings_page.as_mut() {
                    page.set_region(page.region().previous());
                }
                self.request_redraw();
                true
            }
        }
    }

    /// Edits the **search field** of the Keybindings page, and re-filters the
    /// table around it.
    fn keybindings_search_edit(&mut self, edit: impl FnOnce(&mut KeybindingsPage)) {
        if let Some(page) = self.keybindings_page.as_mut() {
            edit(page);
        }
    }

    /// Brings the **chosen** action on screen.
    fn reveal_keybindings_row(&mut self) {
        let visible = self.keybindings_visible_lines();
        if let Some(page) = self.keybindings_page.as_mut() {
            page.reveal(visible);
        }
    }

    /// How many rows the **Keybindings page**'s band holds.
    fn keybindings_visible_lines(&self) -> usize {
        let Some(page) = self.keybindings_page.as_ref() else {
            return 1;
        };
        let lines = keybindings_page_lines(page);
        let foot: Vec<chrome::TableFootButton> = keybindings_page::foot_buttons()
            .into_iter()
            .enumerate()
            .map(|(index, button)| chrome::TableFootButton {
                hit: chrome::Hit::KeybindingsFootButton(index),
                button,
            })
            .collect();
        self.keybindings_page_layout(&lines, &foot).visible
    }

    /// A **button** of the **Keybindings page**'s foot was pressed.
    pub fn keybindings_page_button(&mut self, key: &str) -> bool {
        match key {
            keybindings_page::RECORD_KEY => {
                self.keybindings_start_recording();
                true
            }
            keybindings_page::RESET_KEY => {
                self.keybindings_reset();
                true
            }
            _ => false,
        }
    }

    /// Opens the **Keybindings page** and starts **recording** the first row.
    ///
    /// The button the *Record* row carries is the one a click presses, so the
    /// picture is of the state that button produces and not of a flag beside
    /// it. The recording owns the keyboard until a press or `Esc`, exactly as
    /// it does when a person starts it.
    pub fn start_keybindings_recording(&mut self) -> bool {
        if !self.keybindings_page_is_shown() && !self.open_keybindings_page() {
            return false;
        }
        self.keybindings_page_button(keybindings_page::RECORD_KEY)
    }

    /// Starts **recording** the chosen action.
    ///
    /// The recording owns the keyboard until a press or `Esc`, exactly as it
    /// does when a person starts it.
    pub fn keybindings_start_recording(&mut self) {
        let Some(page) = self.keybindings_page.as_mut() else {
            return;
        };
        let Some(index) = page.selected() else {
            self.note = emuterra_session::tr!("keybindings-dialog.nothing-chosen").to_string();
            self.request_redraw();
            return;
        };
        if !page.start_recording(index) {
            self.note = emuterra_session::tr!("keybindings-dialog.nothing-chosen").to_string();
            self.request_redraw();
            return;
        }
        let action = page
            .recording_row()
            .and_then(|row| page.bindings().get(row))
            .map(|b| b.action)
            .unwrap_or_default();
        self.note = keybindings_page::recording_sentence(action);
        self.request_redraw();
    }

    /// **Resets** the chosen action to the schema's default.
    ///
    /// The question is the program's **own** confirm panel, the one a
    /// destructive action asks through — and *Cancel* is its default, so a
    /// stray `Enter` cannot throw a binding away.
    fn keybindings_reset(&mut self) {
        let Some(action) = self
            .keybindings_page
            .as_ref()
            .and_then(|page| page.selected_binding())
            .map(|b| b.action.to_string())
        else {
            self.note = emuterra_session::tr!("keybindings-dialog.nothing-chosen").to_string();
            self.request_redraw();
            return;
        };
        // The **question**: what is reset, and the way back.
        let title = emuterra_session::tr!("keybindings-dialog.reset-confirm-title").to_string();
        let message = emuterra_session::tr!(
            "keybindings-dialog.reset-confirm-message",
            "action" => &keybindings_page::action_label(&action),
        )
        .to_string();
        let ok = emuterra_session::tr!("keybindings-dialog.reset").to_string();
        self.pending_keybinding_reset = Some(action);
        self.open_modal(
            crate::tree_menu::confirm_modal(&title, &message, &ok),
            crate::icons::dialog_icon("dialog.keybindings"),
        );
        self.request_redraw();
    }

    /// The **confirm** of the *Reset* was answered.
    ///
    /// The write is the **same** write the button made before the question
    /// existed, and the question goes away with its answer.
    pub(crate) fn keybindings_reset_answered(&mut self, confirmed: bool) {
        let Some(action) = self.pending_keybinding_reset.take() else {
            return;
        };
        self.close_modal();
        if !confirmed {
            self.request_redraw();
            return;
        }
        let path = self.settings_path.clone();
        let bindings = self
            .keybindings_page
            .as_ref()
            .map(|page| page.bindings().to_vec())
            .unwrap_or_default();
        let outcome =
            keybindings_page::reset(&mut self.settings, path.as_deref(), &bindings, &action);
        match outcome {
            Ok(sequence) => {
                self.after_keybindings_write(&action, &sequence);
                self.note = keybindings_page::reset_sentence(&action, &sequence);
            }
            Err(why) => self.note = why.to_string(),
        }
        self.request_redraw();
    }

    /// A press, while the **Keybindings page** is **recording**.
    ///
    /// The recording **never reaches the shell**: the window asks this before
    /// the page's own keys and before `action_for`, so a press that is being
    /// recorded is not a press that quits the window or reaches the shell
    /// behind it.
    pub fn keybindings_record_press(&mut self, key: emuterra_termcore::Key) -> bool {
        let Some(page) = self.keybindings_page.as_mut() else {
            return false;
        };
        if !page.is_recording() {
            return false;
        }
        let now = std::time::Instant::now();
        let outcome = page.press_key(key, now);
        match outcome {
            keybindings_page::Recorded::Ignored => {}
            keybindings_page::Recorded::Cancelled => {
                self.note = emuterra_session::tr!("keybindings-dialog.cancelled").to_string();
            }
            keybindings_page::Recorded::Pending => {
                let step = page.pending_step().unwrap_or_default();
                self.note = keybindings_page::pending_sentence(&step);
            }
            keybindings_page::Recorded::Sequence { action, sequence } => {
                self.write_keybinding(action, &sequence);
            }
        }
        self.request_redraw();
        true
    }

    /// The pending chord prefix **expires**, and the step it held becomes the
    /// sequence.
    pub fn keybindings_expire(&mut self, now: std::time::Instant) {
        let Some(page) = self.keybindings_page.as_mut() else {
            return;
        };
        let Some((action, sequence)) = page.expire(now) else {
            return;
        };
        self.write_keybinding(action, &sequence);
        self.request_redraw();
    }

    /// Writes `sequence` for `action`, and says what happened.
    ///
    /// The write goes through `Settings::update` — the same locked, atomic
    /// write `emt config set` makes — so the file the page writes is byte
    /// for byte the file the shell writes. A **refused** write (a conflict, or
    /// a value the schema does not hold) writes **nothing** and the reason
    /// goes to the status strip.
    pub fn write_keybinding(&mut self, action: &str, sequence: &str) {
        let path = self.settings_path.clone();
        let bindings = self
            .keybindings_page
            .as_ref()
            .map(|page| page.bindings().to_vec())
            .unwrap_or_default();
        let outcome = keybindings_page::write(
            &mut self.settings,
            path.as_deref(),
            &bindings,
            action,
            sequence,
        );
        match outcome {
            Ok(()) => {
                self.after_keybindings_write(action, sequence);
                self.note = keybindings_page::recorded_sentence(action, sequence);
            }
            Err(why) => self.note = why.to_string(),
        }
    }

    /// What the window does **after** a binding was written.
    ///
    /// The bindings are read again, so the key that was just recorded fires
    /// **without a restart** — and the page is rebuilt, so the list shows the
    /// sequence that is now in force.
    pub fn after_keybindings_write(&mut self, action: &str, _sequence: &str) {
        self.bindings = Bindings::from_settings_lenient(&self.settings);
        let path = self.settings_path.clone();
        let timeout = self.chord_timeout();
        let chosen = self
            .keybindings_page
            .as_ref()
            .and_then(|page| page.selected());
        if let Some(page) = self.keybindings_page.as_mut() {
            page.rebuild(&self.settings, path.as_deref(), timeout);
            // The row the person chose **stays chosen**: a rebuild that moved
            // the choice would make the next *Record* bind another action.
            if let Some(index) = chosen {
                page.select(index);
            }
        }
        // The **fault** of a key the window cannot read is on the status strip
        // beside the write: a two-step chord is a sequence the schema holds and
        // this window's one-step binding cannot, and a person who cannot see
        // that would think the key they just recorded works.
        let key = emuterra_session::keybinds::spec_of_action(action).map(|row| row.key);
        if let Some(key) = key {
            if self.bindings.refused.contains(&key) {
                if let Some(why) = refused_binding_fault(&self.bindings) {
                    let said = self.note.clone();
                    self.note = tr!("status.note-with-reason", "note" => &said, "why" => &why);
                }
            }
        }
    }
}

/// The **Hosts page**'s lines — the notes, the group headings and the rows.
/// The **Hosts page**'s lines for a **model** the caller holds — the note,
/// the door, the group headings and the rows, as the painter reads them.
///
/// The projection the window reads and the one a test reads: the same list,
/// so a test and the painter cannot disagree about what is on the page.
pub fn hosts_page_lines_for(page: &HostsPage) -> Vec<chrome::TableLine> {
    hosts_page_lines(page)
}

fn hosts_page_lines(page: &HostsPage) -> Vec<chrome::TableLine> {
    let mut lines: Vec<chrome::TableLine> = Vec::new();
    // The **note** about the ssh config's problems, and the **door** to the
    // Diagnostics page that answers it.
    if page.problems() > 0 {
        lines.push(chrome::TableLine::Note(hosts_page::problems_note(
            page.problems(),
        )));
        lines.push(chrome::TableLine::Button {
            label: emuterra_session::tr!("menu-tools.ssh-config-diagnostics").to_string(),
            hit: chrome::Hit::HostsDiagnostics,
        });
    }
    // The **error** about the bookmarks file, and the **door** it offers.
    //
    // The action is a **button** and not a line of text: a line of text that
    // says what to do is a word, and a person cannot tell it apart from the
    // sentence above it.
    if let Some(error) = page.error() {
        lines.push(chrome::TableLine::Note(error.sentence.clone()));
        if let Some(action) = error.action.clone() {
            lines.push(chrome::TableLine::Button {
                label: action,
                hit: chrome::Hit::HostsDiagnostics,
            });
        }
    }
    // The **empty** list says its own sentence, and its **action** is a
    // **button**: a line of text that says what to do is a word, and a person
    // cannot tell it apart from the sentence above it.
    if page.rows().is_empty() {
        let state = page.empty_state();
        lines.push(chrome::TableLine::Note(state.sentence));
        if let Some(action) = state.action {
            lines.push(chrome::TableLine::Button {
                label: action,
                hit: chrome::Hit::HostsEmptyAction,
            });
        }
    } else if page.visible().is_empty() {
        // A filter that hides **every** host says so: a blank table under a
        // filter reads as a list that failed to load.
        lines.push(chrome::TableLine::Note(
            emuterra_session::tr!("host-manager.no-host-matches-filter").to_string(),
        ));
    }
    // The **groups** and the hosts under them.
    for (folder, hosts) in page.groups() {
        lines.push(chrome::TableLine::Heading(crate::chrome::folder_label(
            &crate::host_groups::folder_name(&folder),
            hosts.len(),
        )));
        for visible in hosts {
            let Some(row) = page.row_at(visible) else {
                continue;
            };
            lines.push(chrome::TableLine::Row {
                cells: row.cells().to_vec(),
                hit: chrome::Hit::HostsRow(visible),
            });
        }
    }
    lines
}

/// The line the **Hosts page** has chosen, by its index in the lines.
fn hosts_page_selected(page: &HostsPage, lines: &[chrome::TableLine]) -> Option<usize> {
    let selected = page.selected()?;
    lines
        .iter()
        .position(|line| matches!(line, chrome::TableLine::Row { hit, .. } if *hit == chrome::Hit::HostsRow(selected)))
}

/// The **Keybindings page**'s lines — the rows.
fn keybindings_page_lines(page: &KeybindingsPage) -> Vec<chrome::TableLine> {
    let mut lines: Vec<chrome::TableLine> = Vec::new();
    for visible in page.visible_indices() {
        let Some(row) = page.binding_at(visible) else {
            continue;
        };
        // The **recording state** is shown in the row: the row that is being
        // recorded says so, so a person can see which action the next press
        // belongs to.
        let recording = page.is_recording() && page.recording_row() == Some(visible);
        let cells = if recording {
            vec![
                keybindings_page::action_label(row.action),
                emuterra_session::tr!("keybindings-dialog.recording", "action" =>
                    &keybindings_page::action_label(row.action))
                .to_string(),
                keybindings_page::scope_label(row.context),
            ]
        } else {
            vec![
                keybindings_page::action_label(row.action),
                keybindings_page::shortcut_text(row),
                keybindings_page::scope_label(row.context),
            ]
        };
        lines.push(chrome::TableLine::Row {
            cells,
            hit: chrome::Hit::KeybindingsRow(visible),
        });
    }
    lines
}

/// The line the **Keybindings page** has chosen, by its index in the lines.
fn keybindings_page_selected(page: &KeybindingsPage, lines: &[chrome::TableLine]) -> Option<usize> {
    let selected = page.selected()?;
    lines.iter().position(|line| {
        matches!(line, chrome::TableLine::Row { hit, .. } if *hit == chrome::Hit::KeybindingsRow(selected))
    })
}
