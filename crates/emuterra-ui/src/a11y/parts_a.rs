use super::*;

impl Builder {
    /// The menu bar, its labels, and the drop-down that is open.
    pub(super) fn build_menu_bar(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        let bar = self.node(
            Kind::MenuBar,
            0,
            Role::MenuBar,
            &emuterra_session::tr!("a11y.menu-bar"),
            Some(root),
        );
        for (i, label) in chrome.menu.iter().enumerate() {
            self.target(
                Hit::MenuItem(i),
                Kind::MenuItem,
                i as u64,
                Role::MenuItem,
                label,
                Some(bar),
            );
        }
        let Some(open) = chrome.menu_bar else { return };
        // The drop-down's accessible name is the **drawn** title, not the
        // menu's English identity: a screen reader in Serbian must hear *Prikaz*
        // next to the Serbian rows it is reading.
        let title = crate::menu_bar::title_of(open.label).unwrap_or_else(|| open.label.to_string());
        let menu = self.node(Kind::MenuDropDown, 0, Role::Menu, &title, Some(bar));
        for (i, row) in open.rows.iter().enumerate() {
            self.target(
                Hit::MenuRow(i),
                Kind::MenuRow,
                i as u64,
                Role::MenuItem,
                &row.label,
                Some(menu),
            );
        }
    }

    /// The toolbar and its buttons.
    pub(super) fn build_toolbar(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        let bar = self.node(
            Kind::Toolbar,
            0,
            Role::Toolbar,
            &emuterra_session::tr!("a11y.toolbar"),
            Some(root),
        );
        for (i, button) in chrome.toolbar.iter().enumerate() {
            self.target(
                Hit::ToolbarButton(i),
                Kind::ToolbarButton,
                i as u64,
                Role::Button,
                &button.label,
                Some(bar),
            );
        }
    }

    /// The strip of the four side tabs.
    pub(super) fn build_side_tabs(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        let list = self.node(
            Kind::SideTabs,
            0,
            Role::TabList,
            &emuterra_session::tr!("a11y.sidebar"),
            Some(root),
        );
        for (i, tab) in crate::chrome::SIDE_TABS.iter().enumerate() {
            let id = self.target(
                Hit::SideTab(*tab),
                Kind::SideTab,
                i as u64,
                Role::Tab,
                &tab.label(),
                Some(list),
            );
            self.selected(id, *tab == chrome.side_tab);
        }
    }

    /// The session tree, its rows, their live dots and their badges.
    pub(super) fn build_tree(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        // The sidebar's **filter box**: the field the host filter is typed
        // into. It is drawn at the top of the sidebar, so it is a node of its
        // own — a reader that could not reach the filter could not correct it
        // either.
        if let Some(filter) = chrome.sidebar_filter.as_ref() {
            let id = self.target(
                Hit::SidebarFilter,
                Kind::SidebarFilter,
                0,
                Role::SearchInput,
                &emuterra_session::tr!("a11y.host-filter"),
                Some(root),
            );
            self.value(id, filter.text);
        }
        let tree = self.node(
            Kind::Tree,
            0,
            Role::Tree,
            &emuterra_session::tr!("a11y.sessions"),
            Some(root),
        );
        for (i, row) in chrome.tree.iter().enumerate() {
            let id = self.target(
                Hit::TreeRow(i),
                Kind::TreeRow,
                i as u64,
                Role::TreeItem,
                &crate::chrome::tree_display_name(&row.label),
                Some(tree),
            );
            self.selected(id, chrome.selected_row == Some(i));
            if let crate::chrome::RowKind::Folder { expanded } = row.kind {
                self.expanded(id, expanded);
            }
            if row.connected {
                // The live dot is **inside** the row, and it is not a control of
                // its own: it says that the session is open. It is still a
                // **target** — clicking it jumps to the session's tab — so it
                // has a node of its own, and the node is inside the row's.
                self.target(
                    Hit::TreeDot(i),
                    Kind::TreeDot,
                    i as u64,
                    Role::Label,
                    &emuterra_session::tr!("a11y.connected"),
                    Some(id),
                );
            }
            for (j, badge) in row.badges.iter().enumerate() {
                self.target(
                    Hit::TreeBadge(i, j),
                    Kind::TreeBadge,
                    pack(i as u64, j as u64),
                    Role::Label,
                    badge.key(),
                    Some(id),
                );
            }
            for (j, tag) in row.tags.iter().take(2).enumerate() {
                self.target(
                    Hit::TreeTag(i, j),
                    Kind::TreeTag,
                    pack(i as u64, j as u64),
                    Role::Button,
                    &emuterra_session::tr!("a11y.tag-filter", "tag" => tag.as_str()),
                    Some(id),
                );
            }
        }
    }

    /// The buttons of a failed listing's **state block** and of the
    /// slow-listing row, as nodes a reader can press.
    pub(super) fn build_state_buttons(
        &mut self,
        surface: crate::file_state::StateSurface,
        has_block: bool,
        details_open: bool,
        slow: bool,
        parent: NodeId,
    ) {
        use crate::file_state::StateButton;
        let mut buttons = Vec::new();
        if has_block {
            buttons.push((
                StateButton::Retry,
                emuterra_session::tr!("state-block.retry"),
            ));
            buttons.push((
                StateButton::Details,
                crate::chrome::details_label(details_open),
            ));
            if details_open {
                buttons.push((StateButton::Copy, emuterra_session::tr!("state-block.copy")));
            }
        }
        if slow {
            buttons.push((
                StateButton::Cancel,
                emuterra_session::tr!("state-block.cancel"),
            ));
        }
        for (button, name) in buttons {
            self.target(
                Hit::StateButton(surface, button),
                Kind::StateButton,
                state_button_index(surface, button),
                Role::Button,
                &name,
                Some(parent),
            );
        }
    }

    /// The SFTP pane and its rows.
    pub(super) fn build_sftp(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        let Some(pane) = chrome.sftp else { return };
        let list = self.node(Kind::Sftp, 0, Role::List, &pane.location, Some(root));
        // The **path** is a text input: a screen reader lands on it, reads
        // the folder and can type another one. Its own name says what it is;
        // its value is where the browser is.
        //
        // The name is the pane's **location** — `demo:/srv/log` — and not the
        // bare folder: a person who hears a path wants to know **which host**
        // it is on.
        let name = format!(
            "{}: {}",
            emuterra_session::tr!("a11y.remote-path"),
            pane.location
        );
        let path = self.target(
            Hit::SftpPath,
            Kind::SftpPath,
            0,
            Role::TextInput,
            &name,
            Some(list),
        );
        self.value(path, &pane.location);
        for tool in crate::chrome::SFTP_TOOLS {
            self.target(
                Hit::SftpTool(tool),
                Kind::SftpTool,
                sftp_tool_index(tool) as u64,
                Role::Button,
                &tool.name(),
                Some(list),
            );
        }
        self.build_state_buttons(
            crate::file_state::StateSurface::Sidebar,
            pane.state.is_some(),
            pane.details_open,
            pane.load.is_slow(),
            list,
        );
        for (i, row) in pane.rows.iter().enumerate() {
            let id = self.target(
                Hit::SftpRow(i),
                Kind::SftpRow,
                i as u64,
                Role::ListItem,
                &row.name,
                Some(list),
            );
            self.selected(id, row.selected);
        }
    }

    /// The **Help page** and its nodes.
    ///
    /// The search field, the rows the page shows and the link to the build's
    /// facts — the page's own targets, so a screen reader walks them the way
    /// it walks the Files page.
    pub(super) fn build_help(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        let Some(page) = chrome.help_page.as_ref() else {
            return;
        };
        let list = self.node(
            Kind::HelpPage,
            0,
            Role::List,
            &emuterra_session::tr!("help.title"),
            Some(root),
        );
        self.target(
            Hit::HelpSearch,
            Kind::HelpSearch,
            0,
            Role::SearchInput,
            &if page.page.about_open {
                crate::chrome::help_page_about_header()
            } else {
                crate::chrome::help_page_search_placeholder()
            },
            Some(list),
        );
        // The **visible** lines: a row that is scrolled out of the band is
        // not on the screen, and a node for it would name a control nobody
        // can reach.
        for entry in &page.page.lines {
            let crate::help_page::HelpLine::Row(index) = *entry else {
                continue;
            };
            let Some(row) = page.page.rows.get(index) else {
                continue;
            };
            let id = self.target(
                Hit::HelpRow(index),
                Kind::HelpRow,
                index as u64,
                Role::ListItem,
                &row.action,
                Some(list),
            );
            self.selected(id, page.page.selected == Some(index));
        }
        self.target(
            Hit::HelpAbout,
            Kind::HelpAbout,
            0,
            Role::Link,
            &crate::chrome::help_page_about_label(),
            Some(list),
        );
    }

    /// The **Diagnostics page** and its nodes.
    ///
    /// The findings and the foot's two answers — the page's own targets, so a
    /// screen reader walks them the way it walks the Help page.
    pub(super) fn build_diagnostics(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        let Some(page) = chrome.diagnostics_page.as_ref() else {
            return;
        };
        let list = self.node(
            Kind::DiagnosticsPage,
            0,
            Role::List,
            &emuterra_session::tr!("diagnostics-dialog.title"),
            Some(root),
        );
        // The **visible** rows: a finding that is scrolled out of the band is
        // not on the screen, and a node for it would name a row nobody can
        // reach.
        for (index, band) in page.layout.lines.iter().enumerate() {
            let _ = band;
            let Some(row) = page.rows.get(index) else {
                continue;
            };
            let id = self.target(
                Hit::DiagnosticsRow(index),
                Kind::DiagnosticsRow,
                index as u64,
                Role::ListItem,
                row.columns.first().map(String::as_str).unwrap_or_default(),
                Some(list),
            );
            self.selected(id, page.selected == Some(index));
        }
        for (hit, kind, label) in [
            (
                Hit::DiagnosticsOpen,
                Kind::DiagnosticsOpen,
                emuterra_session::tr!("button-open"),
            ),
            (
                Hit::DiagnosticsCopy,
                Kind::DiagnosticsCopy,
                emuterra_session::tr!("diagnostics-dialog.copy-location"),
            ),
        ] {
            self.target(hit, kind, 0, Role::Button, &label, Some(list));
        }
    }

    /// The **notices** and their nodes.
    ///
    /// Each notice is a **button** named by its own text: a screen reader
    /// reads the fact and can dismiss it.
    pub(super) fn build_notices(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        for (index, notice) in chrome.notices.iter().enumerate() {
            let id = self.target(
                Hit::Notice(index),
                Kind::Notice,
                index as u64,
                Role::Button,
                &notice.text,
                Some(root),
            );
            if let Some(node) = self.bodies.get_mut(&id) {
                node.set_live(accesskit::Live::Polite);
                node.set_live_atomic();
            }
        }
    }

    /// The **page's close control**.
    ///
    /// The `✕` in the header of the page that is showing — a **button**, named
    /// by the catalogue's word for *Close*, so a screen reader reads the same
    /// thing the cross means.
    ///
    /// **One** node for the whole window: only one page shows at a time, and
    /// the rule is the same for all of them.
    pub(super) fn build_page_close(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        let showing = chrome.settings_page.is_some()
            || chrome.files_page.is_some()
            || chrome.help_page.is_some()
            || chrome.diagnostics_page.is_some()
            || chrome.commands_page.is_some()
            || chrome.form_page.is_some();
        if !showing {
            return;
        }
        self.target(
            Hit::PageClose,
            Kind::PageClose,
            0,
            Role::Button,
            &crate::chrome::page_close_label(),
            Some(root),
        );
    }

    /// The **Commands page** and its nodes.
    ///
    /// The commands are the page's own targets, so a screen reader walks them
    /// the way it walks the Help page.
    pub(super) fn build_commands(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        let Some(page) = chrome.commands_page.as_ref() else {
            return;
        };
        let list = self.node(
            Kind::CommandsPage,
            0,
            Role::List,
            &emuterra_session::tr!(crate::commands_page::TITLE),
            Some(root),
        );
        // The **visible** rows: a command that is scrolled out of the band is
        // not on the screen, and a node for it would name a row nobody can
        // reach.
        for (index, band) in page.layout.lines.iter().enumerate() {
            let _ = band;
            let Some(row) = page.rows.get(index) else {
                continue;
            };
            let id = self.target(
                Hit::CommandsRow(index),
                Kind::CommandsRow,
                index as u64,
                Role::ListItem,
                row.columns.first().map(String::as_str).unwrap_or_default(),
                Some(list),
            );
            self.selected(id, page.selected == Some(index));
        }
    }

    /// The **Hosts page**'s nodes.
    ///
    /// The page's own targets, so a screen reader walks them the way it walks
    /// the Commands page.
    pub(super) fn build_hosts(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        let Some(page) = chrome.hosts_page.as_ref() else {
            return;
        };
        let list = self.node(
            Kind::HostsPage,
            0,
            Role::List,
            &emuterra_session::tr!(crate::hosts_page::TITLE),
            Some(root),
        );
        // The **filter field**: the page's answer to "which host?".
        let filter = self.target(
            Hit::HostsFilter,
            Kind::HostsFilter,
            0,
            Role::SearchInput,
            &emuterra_session::tr!("host-manager.filter"),
            Some(list),
        );
        self.selected(
            filter,
            page.region == crate::hosts_page::HostsRegion::Filter,
        );
        // The **visible** rows: a host that is scrolled out of the band is not
        // on the screen, and a node for it would name a row nobody can reach.
        for line in page.lines.iter() {
            let crate::chrome::TableLine::Row { cells, hit } = line else {
                continue;
            };
            let crate::chrome::Hit::HostsRow(row) = *hit else {
                continue;
            };
            let id = self.target(
                *hit,
                Kind::HostsRow,
                row as u64,
                Role::ListItem,
                cells.first().map(String::as_str).unwrap_or_default(),
                Some(list),
            );
            self.selected(id, page.selected_row == Some(row));
        }
        // The **doors** in the body: the Diagnostics page's, and the empty
        // list's own action.
        for line in page.lines.iter() {
            let crate::chrome::TableLine::Button { label, hit } = line else {
                continue;
            };
            let kind = match hit {
                crate::chrome::Hit::HostsDiagnostics => Kind::HostsDiagnostics,
                crate::chrome::Hit::HostsEmptyAction => Kind::HostsEmptyAction,
                _ => continue,
            };
            self.target(*hit, kind, 0, Role::Button, label, Some(list));
        }
        // The **foot**'s four answers.
        for (index, button) in page.foot.iter().enumerate() {
            let id = self.target(
                crate::chrome::Hit::HostsFootButton(index),
                Kind::HostsFootButton,
                index as u64,
                Role::Button,
                &button.button.label,
                Some(list),
            );
            self.selected(id, false);
        }
    }

    /// The **Keybindings page**'s nodes.
    pub(super) fn build_keybindings(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        let Some(page) = chrome.keybindings_page.as_ref() else {
            return;
        };
        let list = self.node(
            Kind::KeybindingsPage,
            0,
            Role::List,
            &emuterra_session::tr!(crate::keybindings_page::TITLE),
            Some(root),
        );
        // The **search field**: the page's answer to "which action?".
        let search = self.target(
            Hit::KeybindingsSearch,
            Kind::KeybindingsSearch,
            0,
            Role::SearchInput,
            &emuterra_session::tr!("keybindings-page.search-placeholder"),
            Some(list),
        );
        self.selected(
            search,
            page.region == crate::keybindings_page::KeybindingsRegion::Search,
        );
        // The **visible** rows.
        for line in page.lines.iter() {
            let crate::chrome::TableLine::Row { cells, hit } = line else {
                continue;
            };
            let crate::chrome::Hit::KeybindingsRow(row) = *hit else {
                continue;
            };
            let id = self.target(
                *hit,
                Kind::KeybindingsRow,
                row as u64,
                Role::ListItem,
                cells.first().map(String::as_str).unwrap_or_default(),
                Some(list),
            );
            self.selected(id, page.selected_row == Some(row));
        }
        // The **foot**'s two answers.
        for (index, button) in page.foot.iter().enumerate() {
            let id = self.target(
                crate::chrome::Hit::KeybindingsFootButton(index),
                Kind::KeybindingsFootButton,
                index as u64,
                Role::Button,
                &button.button.label,
                Some(list),
            );
            self.selected(id, false);
        }
    }
}
