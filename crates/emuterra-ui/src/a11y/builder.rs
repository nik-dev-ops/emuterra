use super::*;

/// The builder: the nodes, the parent/child relations and the way back.
pub(super) struct Builder {
    /// The node bodies, by id.
    pub(super) bodies: HashMap<NodeId, Node>,
    /// The children of each node, in reading order.
    pub(super) children: HashMap<NodeId, Vec<NodeId>>,
    /// The node each target stands for.
    pub(super) hits: Vec<(Hit, NodeId)>,
}

impl Builder {
    pub(super) fn new() -> Self {
        Self {
            bodies: HashMap::new(),
            children: HashMap::new(),
            hits: Vec::new(),
        }
    }

    /// Make a node and hang it under `parent`.
    pub(super) fn node(
        &mut self,
        kind: Kind,
        index: u64,
        role: Role,
        name: &str,
        parent: Option<NodeId>,
    ) -> NodeId {
        let id = id_of(kind, index);
        let mut node = Node::new(role);
        node.set_label(name.to_string());
        self.add(id, node, parent);
        id
    }

    /// Make a node for a **target** — the one kind of node the reader can
    /// press — and record the way back to it.
    pub(super) fn target(
        &mut self,
        hit: Hit,
        kind: Kind,
        index: u64,
        role: Role,
        name: &str,
        parent: Option<NodeId>,
    ) -> NodeId {
        let id = self.node(kind, index, role, name, parent);
        self.hits.push((hit, id));
        id
    }

    pub(super) fn add(&mut self, id: NodeId, node: Node, parent: Option<NodeId>) {
        if let Some(p) = parent {
            self.children.entry(p).or_default().push(id);
        }
        self.bodies.insert(id, node);
    }

    /// Set a node's **value** — what it says, as against what it is called.
    pub(super) fn value(&mut self, id: NodeId, value: &str) {
        if let Some(node) = self.bodies.get_mut(&id) {
            node.set_value(value.to_string());
        }
    }

    /// The **character lengths** of a text run — one per character of the
    /// run's text.
    ///
    /// AccessKit cannot compute them: a character is not a byte and not a
    /// cell, and only the text's own owner knows where one ends and the next
    /// begins.
    pub(super) fn character_lengths(&mut self, id: NodeId, count: usize) {
        if let Some(node) = self.bodies.get_mut(&id) {
            node.set_character_lengths(vec![1u8; count]);
        }
    }

    /// The node's **text selection** — the caret, or the selected range.
    pub(super) fn text_selection(&mut self, id: NodeId, selection: accesskit::TextSelection) {
        if let Some(node) = self.bodies.get_mut(&id) {
            node.set_text_selection(selection);
        }
    }

    /// Mark a node as the selected one.
    ///
    /// **Only the true answer is written** for a row or a tab, because an absent
    /// `selected` is how AccessKit says "this is not a selectable thing" — and a
    /// list where every row carried `selected: false` would read as a list of
    /// selectable rows that are all unselected.
    pub(super) fn selected(&mut self, id: NodeId, yes: bool) {
        if let Some(node) = self.bodies.get_mut(&id) {
            if yes {
                node.set_selected(true);
            }
        }
    }

    /// Mark a **check box** as checked, or as unchecked.
    ///
    /// Both answers are written, unlike [`Self::selected`]: "checked: false" is
    /// a state a reader must hear for a checkbox, and an absent one is read as
    /// "this is not a checkbox at all".
    pub(super) fn checked(&mut self, id: NodeId, yes: bool) {
        if let Some(node) = self.bodies.get_mut(&id) {
            node.set_toggled(yes.into());
        }
    }

    /// Expose whether a visible disclosure or choice list is expanded.
    pub(super) fn expanded(&mut self, id: NodeId, yes: bool) {
        if let Some(node) = self.bodies.get_mut(&id) {
            node.set_expanded(yes);
        }
    }

    /// Disabled actions remain in the tree, with their unavailable state.
    pub(super) fn disabled(&mut self, id: NodeId, yes: bool) {
        if yes {
            if let Some(node) = self.bodies.get_mut(&id) {
                node.set_disabled();
            }
        }
    }

    /// The whole tree, and the focus it starts on.
    pub(super) fn finish(self, contents: &Contents<'_>) -> Tree {
        let focus = self.focus_of(contents).unwrap_or(id_of(Kind::Window, 0));
        let mut nodes: Vec<(NodeId, Node)> = Vec::with_capacity(self.bodies.len());
        for (id, mut node) in self.bodies {
            if let Some(children) = self.children.get(&id) {
                node.set_children(children.to_vec());
            }
            nodes.push((id, node));
        }
        let root = id_of(Kind::Window, 0);
        Tree {
            update: TreeUpdate {
                nodes,
                tree: Some(accesskit::TreeInfo::new(root)),
                tree_id: TreeId::ROOT,
                focus,
            },
            nodes: self.hits,
        }
    }

    /// The node the keyboard is on.
    pub(super) fn focus_of(&self, contents: &Contents<'_>) -> Option<NodeId> {
        match contents.focus {
            Focus::Terminal => Some(id_of(Kind::Terminal, 0)),
            Focus::Modal => {
                let modal = contents.modal?;
                Some(match modal.current_stop() {
                    Some(crate::modal::Stop::TagRemove(row, tag)) => {
                        id_of(Kind::DialogTagRemove, pack(row as u64, tag as u64))
                    }
                    _ => id_of(Kind::DialogRow, modal.focus as u64),
                })
            }
            // The search field is a floating row over the grid and has no
            // target of its own, so the keyboard is reported on the terminal it
            // searches.
            Focus::Search => Some(id_of(Kind::Terminal, 0)),
            // The sidebar's **filter box**: the keyboard is on the filter, so
            // the reader is told the filter.
            Focus::Filter => Some(id_of(Kind::SidebarFilter, 0)),
            // The **form page**'s focused row — the same answer the dialog
            // gives, because the row is the row.
            Focus::Form => Some(id_of(Kind::FormRow, 0)),
            // The two regions report the node the keys act on — the selected row and
            // the tab the cursor is on — and fall back to the region's own container
            // when nothing is selected. A screen reader that said "the window" while
            // `Up` moved a tree row would be saying nothing about where the keyboard
            // is.
            Focus::Tree => Some(
                contents
                    .chrome
                    .selected_row
                    .map_or_else(|| id_of(Kind::Tree, 0), |i| id_of(Kind::TreeRow, i as u64)),
            ),
            Focus::Tabs => Some(contents.chrome.focused_tab.map_or_else(
                || id_of(Kind::Tabs, 0),
                |i| {
                    // The cursor one past the last tab is the `+` button.
                    if i >= contents.chrome.tabs.len() {
                        id_of(Kind::NewTab, 0)
                    } else {
                        id_of(Kind::Tab, i as u64)
                    }
                },
            )),
            // The side tabs report the tab the cursor is on; the status strip
            // reports its one `Status` node (its cells are read-only facts, so there
            // is nothing finer to land on).
            Focus::SideTabs => Some(contents.chrome.focused_side_tab.map_or_else(
                || id_of(Kind::SideTabs, 0),
                |i| id_of(Kind::SideTab, i as u64),
            )),
            Focus::Status => Some(id_of(Kind::Status, 0)),
            // The **side panel** reports the node the keys act on — the row
            // the keyboard is on, or the panel's own button. A reader that said
            // "the window" while `Down` moved a row would be saying nothing
            // about where the keyboard is.
            Focus::Panel => {
                let panel = match contents.chrome.side_tab {
                    SideTab::Tools => contents.chrome.tunnels.and_then(|panel| panel.keyboard()),
                    SideTab::Macros => contents.chrome.macros.and_then(|view| view.keyboard),
                    _ => None,
                }?;
                Some(match contents.chrome.side_tab {
                    SideTab::Tools => match panel.region {
                        crate::chrome::PanelRegion::Rows => {
                            id_of(Kind::TunnelRow, panel.row as u64)
                        }
                        // The tunnels panel's one button is *Add a tunnel…*.
                        crate::chrome::PanelRegion::Buttons => id_of(Kind::TunnelAdd, 0),
                    },
                    _ => match panel.region {
                        crate::chrome::PanelRegion::Rows => id_of(Kind::MacroRow, panel.row as u64),
                        crate::chrome::PanelRegion::Buttons => {
                            let action = crate::chrome::MacroAction::ALL
                                .get(panel.button)
                                .copied()
                                .unwrap_or(crate::chrome::MacroAction::Record);
                            id_of(Kind::MacroAction, macro_action_index(action))
                        }
                    },
                })
            }
            // The page's focused **control**, which is what the keys will act on — the
            // category tab, the selected row, or the search field. A reader that said
            // "the window" while `Right` moved a category would be saying nothing
            // about where the keyboard is. A reader that said "the window" while `Up`
            // moved a row would be saying nothing about where the keyboard is.
            Focus::Help => {
                let page = contents.chrome.help_page.as_ref()?;
                Some(match page.page.focus {
                    crate::help_page::HelpRegion::Search => id_of(Kind::HelpSearch, 0),
                    crate::help_page::HelpRegion::Rows => page.page.selected.map_or_else(
                        || id_of(Kind::HelpSearch, 0),
                        |i| id_of(Kind::HelpRow, i as u64),
                    ),
                    crate::help_page::HelpRegion::About => id_of(Kind::HelpAbout, 0),
                })
            }
            // The Diagnostics page's focused **control** — the chosen row, or
            // the foot's button the keyboard is on. A reader that said "the
            // window" while `Up` moved a row would be saying nothing about where
            // the keyboard is.
            Focus::Diagnostics => {
                let page = contents.chrome.diagnostics_page.as_ref()?;
                Some(match page.region {
                    crate::diagnostics_page::DiagnosticsRegion::Rows => page.selected.map_or_else(
                        || id_of(Kind::DiagnosticsPage, 0),
                        |i| id_of(Kind::DiagnosticsRow, i as u64),
                    ),
                    crate::diagnostics_page::DiagnosticsRegion::Open => {
                        id_of(Kind::DiagnosticsOpen, 0)
                    }
                    crate::diagnostics_page::DiagnosticsRegion::Copy => {
                        id_of(Kind::DiagnosticsCopy, 0)
                    }
                })
            }
            // The Commands page's focused **control** — the chosen row. A
            // reader that said "the window" while `Up` moved a row would be
            // saying nothing about where the keyboard is.
            Focus::Commands => {
                let page = contents.chrome.commands_page.as_ref()?;
                Some(page.selected.map_or_else(
                    || id_of(Kind::CommandsPage, 0),
                    |i| id_of(Kind::CommandsRow, i as u64),
                ))
            }
            // The **Hosts page**'s focused **control** — the filter field
            // or the chosen row. A reader that said "the window" while `Up`
            // moved a row would be saying nothing about where the keyboard
            // is.
            Focus::Hosts => {
                let page = contents.chrome.hosts_page.as_ref()?;
                Some(match page.region {
                    crate::hosts_page::HostsRegion::Filter => id_of(Kind::HostsFilter, 0),
                    crate::hosts_page::HostsRegion::Rows => page.selected_row.map_or_else(
                        || id_of(Kind::HostsPage, 0),
                        |i| id_of(Kind::HostsRow, i as u64),
                    ),
                })
            }
            // The **Keybindings page**'s focused **control** — the search
            // field or the chosen row.
            Focus::Keybindings => {
                let page = contents.chrome.keybindings_page.as_ref()?;
                Some(match page.region {
                    crate::keybindings_page::KeybindingsRegion::Search => {
                        id_of(Kind::KeybindingsSearch, 0)
                    }
                    crate::keybindings_page::KeybindingsRegion::Rows => {
                        page.selected_row.map_or_else(
                            || id_of(Kind::KeybindingsPage, 0),
                            |i| id_of(Kind::KeybindingsRow, i as u64),
                        )
                    }
                })
            }
            Focus::Settings => {
                let page = contents.chrome.settings_page.as_ref()?;
                Some(match page.page.focus {
                    crate::settings_page::PageFocus::Categories => {
                        id_of(Kind::PageTab, page.page.category as u64)
                    }
                    crate::settings_page::PageFocus::Rows => page
                        .page
                        .selected_row
                        .and_then(|key| {
                            page.groups
                                .iter()
                                .flat_map(|group| &group.rows)
                                .position(|row| row.key == key)
                        })
                        .map_or_else(
                            || id_of(Kind::PageTab, page.page.category as u64),
                            |i| id_of(Kind::PageRow, i as u64),
                        ),
                    crate::settings_page::PageFocus::Search => id_of(Kind::PageSearch, 0),
                    crate::settings_page::PageFocus::Buttons(button) => {
                        id_of(Kind::PageButton, page_button_index(button))
                    }
                })
            }
        }
    }

    /// The whole tree, in reading order.
    pub(super) fn build(&mut self, contents: &Contents<'_>) {
        let chrome = contents.chrome;
        let root = self.node(Kind::Window, 0, Role::Window, contents.title, None);

        self.build_menu_bar(chrome, root);
        self.build_toolbar(chrome, root);
        self.build_side_tabs(chrome, root);
        self.build_tree(chrome, root);
        self.build_sftp(chrome, root);
        self.build_tunnels(chrome, root);
        self.build_macros(chrome, root);
        // The strip **or** the grid: MultiExec hides the strip, and a tab node
        // for a strip that is not drawn is a control a screen reader could reach
        // and a pointer could not.
        if chrome.tiles.is_some() {
            self.build_tiles(chrome, root);
        } else {
            self.build_tabs(chrome, contents.tab_overflow, root);
            self.build_home(chrome, root);
        }
        self.build_sidebar_empty(chrome, root);
        self.build_terminal(contents, root);
        self.build_panes(contents, root);
        // The **Settings page**'s nodes, when its tab is the one showing. The nodes
        // come with the task that draws the page, not after it: F8's sweep checks
        // that every `Hit` has a node, and a node that arrives after F8 is a hole
        // in F8's claim.
        self.build_settings_page(chrome, root);
        // The **Files page**'s nodes, when its tab is the one showing. The
        // two panes are two lists, the toolbar is a row of buttons and the
        // queue is a third list — the shape the tree and the SFTP pane have,
        // so a screen reader walks the page the way it walks the rest of the
        // window.
        self.build_files(chrome, root);
        // The **Help page**'s nodes, when its tab is the one showing: the
        // search field, the table's rows and the link to the build's facts.
        self.build_help(chrome, root);
        // The **Diagnostics page**'s nodes, when its tab is the one showing:
        // the findings and the foot's two answers.
        self.build_diagnostics(chrome, root);
        // The **Commands page**'s nodes, when its tab is the one showing:
        // the commands.
        self.build_commands(chrome, root);
        // The **Hosts page** and the **Keybindings page** — the two
        // surfaces that were modals and are tabs now.
        self.build_hosts(chrome, root);
        self.build_keybindings(chrome, root);
        // The **notices**: the facts, each one a button a reader can
        // dismiss.
        self.build_notices(chrome, root);
        // The **page's close control**: the `✕` in the header of the page that
        // is showing — a button, so a reader can leave the page the way a
        // person does.
        self.build_page_close(chrome, root);
        // The **form page**: the ten purposes that are not questions and
        // became pages. Its rows are the panel's own rows, and the tree reads
        // them the way it reads a dialog's.
        self.build_form_page(chrome, root);
        self.build_search_switches(chrome, root);
        self.build_splitter(chrome, root);
        self.build_scrollbar(chrome, root);
        self.build_context_menu(chrome, root);
        self.build_dialog(contents, root);
        self.build_status(chrome, root);
    }
}
