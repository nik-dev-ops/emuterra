use super::*;

impl Builder {
    /// The **Files page** and its nodes.
    pub(super) fn build_files(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        let Some(page) = chrome.files_page.as_ref() else {
            return;
        };
        let list = self.node(
            Kind::FilesPage,
            0,
            Role::List,
            &emuterra_session::tr!("transfer-queue.files"),
            Some(root),
        );
        for (side, offset, rows) in [
            (
                crate::transfer_queue::PaneSide::Local,
                page.page.local_offset,
                &page.page.local,
            ),
            (
                crate::transfer_queue::PaneSide::Remote,
                page.page.remote_offset,
                &page.page.remote,
            ),
        ] {
            for (i, row) in (offset..).zip(rows.iter()) {
                let id = self.target(
                    Hit::FilesRow(side, i),
                    Kind::FilesRow,
                    pack(pane_side_index(side) as u64, i as u64),
                    Role::ListItem,
                    &row.name,
                    Some(list),
                );
                self.selected(id, row.selected);
            }
        }
        for side in [
            crate::transfer_queue::PaneSide::Local,
            crate::transfer_queue::PaneSide::Remote,
        ] {
            let word = match side {
                crate::transfer_queue::PaneSide::Local => {
                    emuterra_session::tr!("transfer-queue.local-label")
                }
                crate::transfer_queue::PaneSide::Remote => {
                    emuterra_session::tr!("transfer-queue.remote-label")
                }
            };
            // The **remote** path is named by its **location** — `demo:/srv/log`
            // — and not by the bare folder: a person who hears a path wants to
            // know **which host** it is on.
            let name = match side {
                crate::transfer_queue::PaneSide::Local => word.to_string(),
                crate::transfer_queue::PaneSide::Remote => {
                    format!("{}: {}", word, page.page.remote_location)
                }
            };
            let id = self.target(
                Hit::FilesPath(side),
                Kind::FilesPath,
                pane_side_index(side) as u64,
                Role::TextInput,
                &name,
                Some(list),
            );
            let value = match side {
                crate::transfer_queue::PaneSide::Local => page.page.local_path.clone(),
                crate::transfer_queue::PaneSide::Remote => page.page.remote_location.clone(),
            };
            self.value(id, &value);
        }
        for side in [
            crate::transfer_queue::PaneSide::Local,
            crate::transfer_queue::PaneSide::Remote,
        ] {
            let pane = match side {
                crate::transfer_queue::PaneSide::Local => {
                    emuterra_session::tr!("transfer-queue.local-label")
                }
                crate::transfer_queue::PaneSide::Remote => {
                    emuterra_session::tr!("transfer-queue.remote-label")
                }
            };
            // The **remote** pane's toolbar is **disabled** when the session
            // has no remote side: the tree says so, and the reader does not
            // offer a button that the window does not have.
            if side == crate::transfer_queue::PaneSide::Remote && !page.page.remote_available {
                continue;
            }
            for tool in crate::chrome::FILES_PAGE_TOOLS {
                self.target(
                    Hit::FilesTool(side, tool),
                    Kind::FilesTool,
                    pack(
                        pane_side_index(side) as u64,
                        files_page_tool_index(tool) as u64,
                    ),
                    Role::Button,
                    &format!("{pane}: {}", tool.label()),
                    Some(list),
                );
            }
        }
        // The panes' empty states' **action** — a button the reader can
        // press.
        for side in [
            crate::transfer_queue::PaneSide::Local,
            crate::transfer_queue::PaneSide::Remote,
        ] {
            let empty = match side {
                crate::transfer_queue::PaneSide::Local => page.page.local_empty.as_ref(),
                crate::transfer_queue::PaneSide::Remote => page.page.remote_empty.as_ref(),
            };
            let Some(action) = empty.and_then(|state| state.action.as_ref()) else {
                continue;
            };
            if side == crate::transfer_queue::PaneSide::Remote && !page.page.remote_available {
                continue;
            }
            self.target(
                Hit::FilesEmptyAction(side),
                Kind::FilesEmptyAction,
                pane_side_index(side) as u64,
                Role::Button,
                action,
                Some(list),
            );
        }
        self.build_state_buttons(
            crate::file_state::StateSurface::PageRemote,
            page.page.remote_fault.is_some(),
            page.page.remote_details_open,
            page.page.remote_load.is_slow(),
            list,
        );
        for (i, row) in page.page.queue.iter().enumerate() {
            self.target(
                Hit::FilesQueueRow(i),
                Kind::FilesQueueRow,
                i as u64,
                Role::ListItem,
                &row.text(),
                Some(list),
            );
        }
        for (i, task) in page.page.offer_tasks.iter().take(4).enumerate() {
            let destination = match task.direction {
                emuterra_transfer::journal::TransferDirection::ToLocal => &task.local,
                emuterra_transfer::journal::TransferDirection::ToServer => &task.remote,
            };
            let name = std::path::Path::new(destination)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            let label = format!("{} — {}", task.alias, name);
            self.target(
                Hit::FilesOfferRow(i),
                Kind::FilesOfferRow,
                i as u64,
                Role::ListItem,
                &label,
                Some(list),
            );
        }
        for key in crate::chrome::FILES_QUEUE_BUTTONS {
            self.target(
                Hit::FilesQueueButton(key),
                Kind::FilesQueueButton,
                files_queue_button_index(key) as u64,
                Role::Button,
                &crate::chrome::files_queue_button_label(key),
                Some(list),
            );
        }
        for row in page.page.queue.iter() {
            if page.page.questions.iter().any(|q| q.id == row.id) {
                continue;
            }
            for action in crate::chrome::row_action_set(row.state) {
                self.target(
                    Hit::FilesRowAction(row.id, *action),
                    Kind::FilesRowAction,
                    row.id * 8 + action.index(),
                    Role::Button,
                    &action.label(),
                    Some(list),
                );
            }
        }
        if page
            .page
            .queue
            .iter()
            .any(|row| row.state == crate::transfer_queue::QueueState::Done)
        {
            self.target(
                Hit::FilesRowAction(0, crate::chrome::RowAction::ClearDone),
                Kind::FilesRowAction,
                crate::chrome::RowAction::ClearDone.index(),
                Role::Button,
                &crate::chrome::RowAction::ClearDone.label(),
                Some(list),
            );
        }
        // The **answers** of the questions: a button in the row that asks,
        // and the screen reader reaches it like any other button.
        for question in &page.page.questions {
            self.target(
                Hit::FilesQueueApplyToAll(question.id),
                Kind::FilesQueueApplyToAll,
                question.id,
                Role::Button,
                &emuterra_session::tr!("transfer-queue.apply-all"),
                Some(list),
            );
            for answer in &question.answers {
                self.target(
                    Hit::FilesQueueAnswer(question.id, *answer),
                    Kind::FilesQueueAnswer,
                    question.id,
                    Role::Button,
                    &crate::chrome::conflict_answer_label(*answer),
                    Some(list),
                );
            }
        }
    }

    /// The **tunnels panel** and its rows.
    ///
    /// The rows are the panel's own, and the action is a **button inside** the
    /// row — the same shape the tree's badges have: the row says what the
    /// tunnel is, and the button says what can be done with it.
    pub(super) fn build_tunnels(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        let Some(panel) = chrome.tunnels else { return };
        // An **empty** panel says what fills it, and the action is a button:
        // the same shape the sidebar's own empty state has.
        if panel.is_empty() {
            let empty = crate::chrome::tools_empty_state();
            if let Some(action) = empty.action.as_deref() {
                self.target(
                    Hit::TunnelAdd,
                    Kind::TunnelAdd,
                    0,
                    Role::Button,
                    action,
                    Some(root),
                );
            }
            return;
        }
        self.target(
            Hit::TunnelAdd,
            Kind::TunnelAdd,
            0,
            Role::Button,
            &emuterra_session::tr!("empty-states.action.add-a-tunnel"),
            Some(root),
        );
        let list = self.node(
            Kind::Tunnels,
            0,
            Role::List,
            &emuterra_session::tr!("a11y.tunnels"),
            Some(root),
        );
        for (i, row) in panel.ordered().iter().enumerate() {
            let id = self.target(
                Hit::TunnelRow(i),
                Kind::TunnelRow,
                i as u64,
                Role::ListItem,
                &crate::tunnel_panel::row_text(row),
                Some(list),
            );
            let action = TunnelAction::for_state(row.state);
            self.target(
                Hit::TunnelAction(i, action),
                Kind::TunnelAction,
                pack(i as u64, tunnel_action_index(action)),
                Role::Button,
                action.label(),
                Some(id),
            );
        }
    }

    /// The **macros panel** and its rows.
    ///
    /// The rows are the macros, and the four **actions** are buttons beside
    /// them — the same shape the tunnels panel's rows have: the row says what
    /// the macro is, and the button says what can be done with it.
    pub(super) fn build_macros(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        let Some(view) = chrome.macros else { return };
        // An **empty** panel says what fills it, and the action is a button:
        // the same shape the sidebar's own empty state has.
        if view.rows.is_empty() {
            let empty = crate::chrome::macros_empty_state();
            if let Some(action) = empty.action.as_deref() {
                self.target(
                    Hit::MacroAction(crate::chrome::MacroAction::Record),
                    Kind::MacroAction,
                    macro_action_index(crate::chrome::MacroAction::Record),
                    Role::Button,
                    action,
                    Some(root),
                );
            }
            return;
        }
        let list = self.node(
            Kind::Macros,
            0,
            Role::List,
            &emuterra_session::tr!("a11y.macros"),
            Some(root),
        );
        for (i, name) in view.rows.iter().enumerate() {
            let id = self.target(
                Hit::MacroRow(i),
                Kind::MacroRow,
                i as u64,
                Role::ListItem,
                name,
                Some(list),
            );
            self.selected(id, view.selected == Some(i));
        }
        // The four **actions**, and each is a button of its own: *Record*,
        // *Stop*, *Play* and *Delete* are four different things.
        for action in crate::chrome::MacroAction::ALL {
            self.target(
                Hit::MacroAction(action),
                Kind::MacroAction,
                macro_action_index(action),
                Role::Button,
                &action.label(),
                Some(list),
            );
        }
    }

    /// The strip of the open tabs, their crosses and the new-tab button.
    pub(super) fn build_tabs(&mut self, chrome: &ChromeState<'_>, overflow: bool, root: NodeId) {
        let list = self.node(
            Kind::Tabs,
            0,
            Role::TabList,
            &emuterra_session::tr!("a11y.tabs"),
            Some(root),
        );
        // The **scroll arrows** exist only while the strip overflows, which is the
        // same condition the hit map draws them under. They are the first two
        // children so a reader hears "scroll left" before the tabs.
        if overflow {
            self.target(
                Hit::TabScrollLeft,
                Kind::TabScrollLeft,
                0,
                Role::Button,
                &emuterra_session::tr!("a11y.scroll-tabs-left"),
                Some(list),
            );
            self.target(
                Hit::TabScrollRight,
                Kind::TabScrollRight,
                0,
                Role::Button,
                &emuterra_session::tr!("a11y.scroll-tabs-right"),
                Some(list),
            );
        }
        for (i, tab) in chrome.tabs.iter().enumerate() {
            let name = if tab.title.is_empty() {
                emuterra_session::tr!("tab-home")
            } else {
                tab.title.clone()
            };
            let id = self.target(
                Hit::Tab(i),
                Kind::Tab,
                i as u64,
                Role::Tab,
                &name,
                Some(list),
            );
            self.selected(id, tab.active);
            // The Home tab has no close cross, so it has no node for one.
            if !tab.home {
                self.target(
                    Hit::TabClose(i),
                    Kind::TabClose,
                    i as u64,
                    Role::Button,
                    &emuterra_session::tr!("a11y.close", "name" => name.as_str()),
                    Some(id),
                );
            }
        }
        self.target(
            Hit::NewTab,
            Kind::NewTab,
            0,
            Role::Button,
            &emuterra_session::tr!("local-shell.new"),
            Some(list),
        );
        let selected = chrome
            .shell_choice_labels
            .get(chrome.shell_choice_selected)
            .cloned()
            .unwrap_or_else(|| emuterra_session::tr!("local-shell.default"));
        let shell_choice = self.target(
            Hit::ShellChoice,
            Kind::ShellChoice,
            0,
            Role::Button,
            &emuterra_session::tr!("local-shell.choice"),
            Some(list),
        );
        self.value(shell_choice, &selected);
        for (index, label) in chrome.shell_choice_labels.iter().enumerate() {
            self.target(
                Hit::ShellOption(index),
                Kind::ShellOption,
                index as u64,
                Role::MenuItem,
                label,
                Some(list),
            );
        }
    }

    /// The **grid of tiles** and its bar.
    ///
    /// Every tile is a `Tab` node (the tab it shows), with its exclusion
    /// checkbox and its cross inside it — the same nesting the strip's tab and
    /// its cross have. The **checkbox is a check box**, so a reader hears
    /// *checked* or *not checked* rather than a button with no state, and the
    /// page arrows and *Exit* are buttons of the grid.
    pub(super) fn build_tiles(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        let Some(view) = chrome.tiles else { return };
        let list = self.node(
            Kind::Tiles,
            0,
            Role::TabList,
            &emuterra_session::tr!("a11y.tiles"),
            Some(root),
        );
        if view.pages > 1 {
            self.target(
                Hit::TilePageLeft,
                Kind::TilePageLeft,
                0,
                Role::Button,
                &emuterra_session::tr!("a11y.previous-page-of-tiles"),
                Some(list),
            );
            self.target(
                Hit::TilePageRight,
                Kind::TilePageRight,
                0,
                Role::Button,
                &emuterra_session::tr!("a11y.next-page-of-tiles"),
                Some(list),
            );
        }
        for tile in &view.tabs {
            let name = if tile.title.is_empty() {
                emuterra_session::tr!("a11y.session")
            } else {
                tile.title.clone()
            };
            let id = self.target(
                Hit::TileBody(tile.tab),
                Kind::TileBody,
                tile.tab as u64,
                Role::Tab,
                &name,
                Some(list),
            );
            self.selected(id, tile.active);
            let check = self.target(
                Hit::TileCheck(tile.tab),
                Kind::TileCheck,
                tile.tab as u64,
                Role::CheckBox,
                &emuterra_session::tr!("tile-view.check-label", "title" => name.as_str()),
                Some(id),
            );
            self.checked(check, tile.selected);
            self.target(
                Hit::TileClose(tile.tab),
                Kind::TileClose,
                tile.tab as u64,
                Role::Button,
                &emuterra_session::tr!("a11y.close", "name" => name.as_str()),
                Some(id),
            );
        }
        self.target(
            Hit::TileExit,
            Kind::TileExit,
            0,
            Role::Button,
            &emuterra_session::tr!("tile-view.exit"),
            Some(list),
        );
    }

    /// The Home page's content: the start button, the first-run steps and the
    /// line that dismisses them.
    pub(super) fn build_home(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        let Some(home) = chrome.home else { return };
        let group = self.node(
            Kind::Home,
            0,
            Role::Group,
            &emuterra_session::tr!("a11y.home"),
            Some(root),
        );
        self.target(
            Hit::HomeStart,
            Kind::HomeStart,
            0,
            Role::Button,
            &emuterra_session::tr!("a11y.start-local-terminal"),
            Some(group),
        );
        self.target(
            Hit::HomeNewSession,
            Kind::HomeNewSession,
            0,
            Role::Button,
            &emuterra_session::tr!("home.new-session"),
            Some(group),
        );
        self.target(
            Hit::HomeQuickConnect,
            Kind::HomeQuickConnect,
            0,
            Role::TextInput,
            &emuterra_session::tr!("home.quick-connect"),
            Some(group),
        );
        // The **Show hosts** action, while the sidebar is closed.
        self.target(
            Hit::HomeShowHosts,
            Kind::HomeShowHosts,
            0,
            Role::Button,
            &emuterra_session::tr!("home.show-hosts"),
            Some(group),
        );
        for (i, connection) in home
            .recent_connections
            .iter()
            .enumerate()
            .filter(|_| home.recent_enabled)
        {
            self.target(
                Hit::HomeRecent(i),
                Kind::HomeRecent,
                i as u64,
                Role::Button,
                &connection.label,
                Some(group),
            );
        }
        if home.recent_enabled && !home.recent_connections.is_empty() {
            self.target(
                Hit::HomeRecentClear,
                Kind::HomeRecentClear,
                0,
                Role::Button,
                &emuterra_session::tr!("home.clear"),
                Some(group),
            );
        }
        for (i, step) in home.onboarding.iter().enumerate() {
            let label = format!("{}. {} — {}", i + 1, step.title(), step.detail());
            self.target(
                Hit::HomeStep(i),
                Kind::HomeStep,
                i as u64,
                Role::Button,
                &label,
                Some(group),
            );
            self.target(
                Hit::HomeStepDone(i),
                Kind::HomeStepDone,
                i as u64,
                Role::Button,
                &step.done_label(),
                Some(group),
            );
            self.target(
                Hit::HomeStepSkip(i),
                Kind::HomeStepSkip,
                i as u64,
                Role::Button,
                &step.skip_label(),
                Some(group),
            );
        }
        if !home.onboarding.is_empty() {
            self.target(
                Hit::HomeSkip,
                Kind::HomeSkip,
                0,
                Role::Button,
                &crate::onboarding::do_not_show_label(),
                Some(group),
            );
        }
    }

    /// The sidebar's empty state — the two ways in, when there is nothing to
    /// show.
    pub(super) fn build_sidebar_empty(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        // The **window's own rows**, and not the band's drawn list: the frame hands
        // a closed column no rows to draw, and that is not the sentence *there are
        // no hosts* — it is the sentence *the column is shut*. `uncollapsed` is the
        // list the folder counts are taken from, so it is the one that knows
        // whether there is anything to show at all.
        if !chrome.uncollapsed.is_empty() {
            return;
        }
        let empty = crate::chrome::sessions_empty_state();
        if let Some(action) = empty.action.as_deref() {
            self.target(
                Hit::SidebarEmpty,
                Kind::SidebarEmpty,
                0,
                Role::Button,
                action,
                Some(root),
            );
        }
        if let Some(action) = empty.action2.as_deref() {
            self.target(
                Hit::SidebarEmptyNew,
                Kind::SidebarEmptyNew,
                0,
                Role::Button,
                action,
                Some(root),
            );
        }
    }

    /// The **split panes**, one node each, named with their identity headers.
    ///
    /// The name is the header's own string — the same one the painter draws — so
    /// what a screen reader reads and what the screen shows cannot disagree. A
    /// single-pane tab has no headers and therefore no nodes here: its terminal
    /// is the window's one session, and [`Self::build_terminal`] already names it.
    pub(super) fn build_panes(&mut self, contents: &Contents<'_>, root: NodeId) {
        for band in contents.chrome.pane_bands {
            let Some(header) = band.header.as_ref() else {
                continue;
            };
            self.node(
                Kind::Pane,
                header.pane as u64,
                Role::Pane,
                &header.text,
                Some(root),
            );
        }
    }

    /// The terminal, as a text region of the **visible** rows.
    ///
    /// ## The rows are **text runs**
    ///
    /// The tree used to publish the terminal's rows as one **string** and
    /// nothing else: the model collected the caret and threw it away, so the
    /// published node could not describe the editing location or the selected
    /// range at all.
    ///
    /// Now every visible row is a **text run** under the terminal, with its
    /// **character lengths** — and a caret or a selection is a **position** in
    /// one of those runs, which is what AccessKit's text semantics ask for.
    pub(super) fn build_terminal(&mut self, contents: &Contents<'_>, root: NodeId) {
        let Some(terminal) = contents.terminal.as_ref() else {
            return;
        };
        let id = self.target(
            Hit::Terminal,
            Kind::Terminal,
            0,
            Role::Terminal,
            &emuterra_session::tr!("a11y.terminal"),
            Some(root),
        );
        // One run per visible row, in the rows' order.
        let runs: Vec<NodeId> = terminal
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let run = self.node(Kind::TerminalRow, index as u64, Role::TextRun, "", Some(id));
                self.value(run, row);
                // The **character lengths**: one per character of the row, so
                // a position in the run is a position in the **text** and not
                // a byte offset.
                self.character_lengths(run, row.chars().count());
                run
            })
            .collect();
        self.value(id, &terminal.rows.join("\n"));
        // The **caret** and the **selection** are positions in those runs.
        //
        // A selection wins over a bare caret: it says more, and the caret is
        // inside it. Without a selection the caret is published as a
        // **degenerate** selection — the anchor and the focus on the same
        // point — which is how AccessKit says "the caret is here".
        let position = |row: u16, col: u16| -> Option<accesskit::TextPosition> {
            let run = *runs.get(row as usize)?;
            let length = terminal.rows.get(row as usize)?.chars().count();
            Some(accesskit::TextPosition {
                node: run,
                character_index: (col as usize).min(length),
            })
        };
        let selection = match terminal.selection {
            Some(selection) => {
                match (
                    position(selection.start_row, selection.start_col),
                    position(selection.end_row, selection.end_col),
                ) {
                    (Some(start), Some(end)) => Some(accesskit::TextSelection {
                        anchor: start,
                        focus: end,
                    }),
                    _ => None,
                }
            }
            None => match terminal.caret {
                Some(caret) => position(caret.row, caret.col).map(|at| accesskit::TextSelection {
                    anchor: at,
                    focus: at,
                }),
                None => None,
            },
        };
        if let Some(selection) = selection {
            self.text_selection(id, selection);
        }
    }

    /// The **Settings page**, when its tab is the one showing.
    ///
    /// The nodes are the page's **kinds**: the category tabs as a tab list, each row
    /// as a labelled row (its value the value it shows), each control as the widget
    /// it is — a checkbox, a combo or a field — the per-row Reset as a button, the
    /// search field as a search input, the hits as options, the scrollbar and its
    /// arrows, and the three foot buttons. The names come from the model the painter
    /// reads, so the tree and the picture cannot disagree about a row.
    pub(super) fn build_settings_page(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        use crate::settings_page::{category_title, PageWidget};
        use emuterra_session::sections::SECTIONS;

        let Some(view) = chrome.settings_page.as_ref() else {
            return;
        };
        let page = view.page;
        let layout = view.layout;

        let tabs = self.node(
            Kind::PageTabs,
            0,
            Role::TabList,
            &emuterra_session::tr!("a11y.categories"),
            Some(root),
        );
        for item in &layout.nav.items {
            if item.band.is_empty() {
                continue;
            }
            let title = SECTIONS
                .get(item.index)
                .map(|category| category_title(category))
                .unwrap_or_default();
            let id = self.target(
                Hit::PageCategory(item.index),
                Kind::PageTab,
                item.index as u64,
                Role::Tab,
                &title,
                Some(tabs),
            );
            self.selected(id, item.active);
        }

        let search = self.target(
            Hit::PageSearch,
            Kind::PageSearch,
            0,
            Role::SearchInput,
            &emuterra_session::tr!("a11y.search-settings"),
            Some(root),
        );
        self.value(search, page.search.value());
        if !layout.keybindings_link.is_empty() {
            self.target(
                Hit::PageKeybindings,
                Kind::PageKeybindings,
                0,
                Role::Button,
                &crate::settings_page::keybindings_link_label(),
                Some(root),
            );
        }
        if !layout.help_disclosure.is_empty() {
            self.target(
                Hit::PageHelpDisclosure,
                Kind::PageHelpDisclosure,
                0,
                Role::Button,
                &crate::settings_page::help_disclosure_label(page.help_expanded),
                Some(root),
            );
        }
        if !layout.search_clear.is_empty() {
            self.target(
                Hit::PageSearchClear,
                Kind::PageSearchClear,
                0,
                Role::Button,
                &emuterra_session::tr!("settings-page.search-clear"),
                Some(root),
            );
        }
        // The drawn window of the hits, each named by its place in the **whole**
        // list — the index the selection and `Hit::PageHit` use.
        for (hit, row) in layout.hits.iter().zip(&layout.hit_rows) {
            let id = self.target(
                Hit::PageHit(row.index),
                Kind::PageHit,
                row.index as u64,
                Role::ListBoxOption,
                &crate::setting_labels::label_for(hit.key),
                Some(root),
            );
            self.value(id, &hit.path);
        }

        let foot = layout.property.y + layout.property.h;
        let mut row_index = 0usize;
        for (group_layout, group) in layout.groups.iter().zip(view.groups) {
            for (row_layout, row) in group_layout.rows.iter().zip(&group.rows) {
                let index = row_index;
                row_index += 1;
                // A row the property page does not draw is not a row a reader can
                // land on: the tree names what is on the screen, the same rule the
                // tree's own rows keep.
                if row_layout.upper.y < layout.property.y
                    || row_layout.upper.y + row_layout.upper.h > foot + 0.01
                {
                    continue;
                }
                let id = self.target(
                    Hit::PageRow(index),
                    Kind::PageRow,
                    index as u64,
                    Role::ListItem,
                    &row.label,
                    Some(root),
                );
                self.value(id, row.value());
                self.selected(id, page.selected_row == Some(row.key));
                // The **control** — a checkbox hears its tick, a combo and a field
                // hear their value — under the row that names it.
                let role = match row.widget {
                    PageWidget::CheckBox => Role::CheckBox,
                    PageWidget::Combo | PageWidget::FontSelect => Role::ComboBox,
                    PageWidget::Field => Role::TextInput,
                };
                let control = self.target(
                    Hit::PageControl(index),
                    Kind::PageControl,
                    index as u64,
                    role,
                    &row.label,
                    Some(id),
                );
                self.value(control, &row.shown_value());
                if row.widget == PageWidget::CheckBox {
                    self.checked(control, row.value() == "true");
                }
                // The row's **Reset**, drawn and clickable only while the row differs
                // from its default — so a reader does not hear a button
                // that is not there.
                if row.is_modified() && !row_layout.reset.is_empty() {
                    self.target(
                        Hit::PageReset(index),
                        Kind::PageReset,
                        index as u64,
                        Role::Button,
                        &emuterra_session::tr!("settings-page.reset"),
                        Some(id),
                    );
                }
                // The **swatch** of a colour row: a button of its own under the
                // row it belongs to, named by the row's label **and** the
                // effective colour, its value the same hex — "button" and nothing
                // else is the defect this pairing exists against, and a chip that
                // showed the file's string while the window drew the theme's role
                // would be the chip that lies.
                if crate::settings_page::is_colour_key(row.key) {
                    if let Some(hex) = layout
                        .row_colour_hex
                        .get(index)
                        .and_then(|slot| slot.as_deref())
                    {
                        let chip = self.target(
                            Hit::PageColourChip(index),
                            Kind::PageColourChip,
                            index as u64,
                            Role::Button,
                            &emuterra_session::tr!(
                                "a11y.colour-chip",
                                "label" => &row.label,
                                "hex" => hex
                            ),
                            Some(id),
                        );
                        self.value(chip, hex);
                    }
                }
            }
        }

        // The scrollbar: a bar with its two arrows, when the category is taller than
        // the page (the same condition the painter draws it under).
        if !layout.scroll_up.is_empty() {
            self.target(
                Hit::PageScroll,
                Kind::PageScroll,
                0,
                Role::ScrollBar,
                &emuterra_session::tr!("a11y.settings"),
                Some(root),
            );
            self.target(
                Hit::PageScrollUp,
                Kind::PageScrollUp,
                0,
                Role::Button,
                &emuterra_session::tr!("a11y.scroll-up"),
                Some(root),
            );
            self.target(
                Hit::PageScrollDown,
                Kind::PageScrollDown,
                0,
                Role::Button,
                &emuterra_session::tr!("a11y.scroll-down"),
                Some(root),
            );
        }

        // And the three buttons the page is answered with.
        for button in crate::settings_page::SETTINGS_BUTTONS {
            self.target(
                Hit::SettingsButton(button),
                Kind::PageButton,
                page_button_index(button),
                Role::Button,
                &button.label(),
                Some(root),
            );
        }

        // The open **colour sheet**, when the page has one: the band and the
        // square are sliders — the 2-D targets a keyboard can land on and drive
        // with the arrows — the hex field is a text input, and the foot's three
        // buttons say what they write, *Reset* named by its inherit sentence.
        // Every one stands for a target the painter draws in the sheet's own
        // bands, and every one is a node a reader can reach.
        if let Some(sheet) = page.colour.as_ref().filter(|_| layout.colour.is_some()) {
            let hue = self.target(
                Hit::PageColourHue,
                Kind::PageColourHue,
                0,
                Role::Slider,
                &emuterra_session::tr!("a11y.colour-hue"),
                Some(root),
            );
            self.value(hue, &format!("{:.0}°", sheet.hsv[0]));
            let square = self.target(
                Hit::PageColourSquare,
                Kind::PageColourSquare,
                0,
                Role::Slider,
                &emuterra_session::tr!("a11y.colour-square"),
                Some(root),
            );
            self.value(
                square,
                &format!(
                    "{:.0}% / {:.0}%",
                    sheet.hsv[1] * 100.0,
                    sheet.hsv[2] * 100.0
                ),
            );
            let hex_field = self.target(
                Hit::PageColourHex,
                Kind::PageColourHex,
                0,
                Role::TextInput,
                &emuterra_session::tr!("a11y.colour-hex"),
                Some(root),
            );
            self.value(hex_field, sheet.hex.value());
            for button in crate::settings_page::COLOUR_FOOT {
                self.target(
                    Hit::PageColourButton(button),
                    Kind::PageColourButton,
                    colour_foot_index(button),
                    Role::Button,
                    &button.label(sheet.key),
                    Some(root),
                );
            }
        }
    }
}
