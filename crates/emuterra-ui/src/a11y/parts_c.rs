use super::*;

impl Builder {
    /// The search bar's two switches, while the bar is open.
    ///
    /// They are **controls**: a click changes the mode the running search is in,
    /// so a screen reader has to reach them like every other control. The
    /// checked state is the switch's own value.
    pub(super) fn build_search_switches(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        let Some(search) = chrome.search.as_ref() else {
            return;
        };
        // The **needle**: the field the pattern is typed into, and the bar's
        // one **text control**. It is a node of its own because a click on it
        // is now a click on a control — before this the bar had a pattern in
        // it and no way for a reader to reach it.
        let needle = self.target(
            Hit::SearchNeedle,
            Kind::SearchNeedle,
            0,
            Role::SearchInput,
            &emuterra_session::tr!("a11y.search-pattern"),
            Some(root),
        );
        self.value(needle, search.needle);
        let regex = self.target(
            Hit::SearchRegex,
            Kind::SearchSwitch,
            0,
            Role::CheckBox,
            &emuterra_session::tr!("a11y.regular-expression"),
            Some(root),
        );
        self.checked(regex, search.regex);
        let case = self.target(
            Hit::SearchCase,
            Kind::SearchSwitch,
            1,
            Role::CheckBox,
            &emuterra_session::tr!("a11y.case-sensitive"),
            Some(root),
        );
        self.checked(case, search.case_sensitive);
        // The strip's **three buttons**. They are nodes because they are controls:
        // a reader that cannot reach them can only reach them by knowing the three
        // keys, which is the finding the report filed as "users must discover
        // keyboard commands to traverse/dismiss results". Each name says **which
        // match** it goes to.
        for (index, (hit, name)) in [
            (
                0,
                (Hit::SearchPrev, emuterra_session::tr!("a11y.search-prev")),
            ),
            (
                1,
                (Hit::SearchNext, emuterra_session::tr!("a11y.search-next")),
            ),
            (
                2,
                (Hit::SearchClose, emuterra_session::tr!("a11y.search-close")),
            ),
        ] {
            self.target(hit, Kind::SearchNav, index, Role::Button, &name, Some(root));
        }
    }

    /// The sidebar's right edge and the dividers between the panes.
    pub(super) fn build_splitter(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        self.target(
            Hit::Splitter,
            Kind::Splitter,
            0,
            Role::Splitter,
            &emuterra_session::tr!("a11y.sidebar-width"),
            Some(root),
        );
        for i in 0..chrome.dividers.len() {
            self.target(
                Hit::PaneDivider(i),
                Kind::PaneDivider,
                i as u64,
                Role::Splitter,
                &emuterra_session::tr!("a11y.pane-divider"),
                Some(root),
            );
        }
    }

    /// The terminal's scrollbar and the *↓ N new lines* pill.
    pub(super) fn build_scrollbar(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        if chrome.scrollbar.visible {
            self.target(
                Hit::Scrollbar,
                Kind::Scrollbar,
                0,
                Role::ScrollBar,
                &emuterra_session::tr!("a11y.scrollback"),
                Some(root),
            );
        }
        if chrome.scrollbar.unseen > 0 {
            self.target(
                Hit::JumpToBottom,
                Kind::JumpToBottom,
                0,
                Role::Button,
                &emuterra_session::tr!("a11y.jump-to-the-bottom"),
                Some(root),
            );
        }
    }

    /// The open context menu and its submenu.
    pub(super) fn build_context_menu(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        let Some(context) = chrome.context else {
            return;
        };
        let menu = self.node(
            Kind::ContextMenu,
            0,
            Role::Menu,
            &emuterra_session::tr!("a11y.menu"),
            Some(root),
        );
        for (i, item) in context.rows.items().iter().enumerate() {
            let name =
                emuterra_session::i18n::split_marker(&emuterra_session::tr!(item.label_key)).text;
            self.target(
                Hit::ContextItem(i),
                Kind::ContextItem,
                i as u64,
                Role::MenuItem,
                &name,
                Some(menu),
            );
        }
        let Some(sub) = context.submenu.as_ref() else {
            return;
        };
        let sub_menu = self.node(
            Kind::ContextSubMenu,
            0,
            Role::Menu,
            &emuterra_session::tr!("a11y.syntax-highlighting"),
            Some(menu),
        );
        for (i, item) in sub.items.iter().enumerate() {
            self.target(
                Hit::ContextSubItem(i),
                Kind::ContextSubItem,
                i as u64,
                Role::MenuItem,
                &item.label,
                Some(sub_menu),
            );
        }
    }

    /// The **form page** and its nodes.
    ///
    /// The page is **not** a dialog: it is the window's own content, drawn in
    /// the band, and the terminal behind it keeps running. So it has its own
    /// kinds — the tree never calls a page a dialog.
    ///
    /// Its rows are the panel's own rows, and the tree reads them through
    /// [`ModalRow::text`], the projection every other reader of a panel uses.
    pub(super) fn build_form_page(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        let Some(page) = chrome.form_page.as_ref() else {
            return;
        };
        let list = self.node(Kind::FormPage, 0, Role::List, page.title, Some(root));
        let mut button_ordinal = 0usize;
        for (i, row) in page.rows.iter().enumerate() {
            let id = self.target(
                Hit::FormRow(i),
                Kind::FormRow,
                i as u64,
                row_role(row),
                &row_name(row),
                Some(list),
            );
            self.row_value(id, row);
            match row {
                ModalRow::Disclosure { expanded, .. } => self.expanded(id, *expanded),
                ModalRow::Choice { selected, .. } | ModalRow::ChoiceColumn { selected, .. } => {
                    self.checked(id, *selected)
                }
                _ => {}
            }
            if let ModalRow::Tags { tags, .. } = row {
                for (j, tag) in tags.iter().enumerate() {
                    self.target(
                        Hit::ModalTagFilter(i, j),
                        Kind::DialogTagFilter,
                        pack(i as u64, j as u64),
                        Role::Button,
                        &emuterra_session::tr!("a11y.tag-filter", "tag" => tag.as_str()),
                        Some(id),
                    );
                    self.target(
                        Hit::ModalTagRemove(i, j),
                        Kind::DialogTagRemove,
                        pack(i as u64, j as u64),
                        Role::Button,
                        &emuterra_session::tr!("a11y.tag-remove", "tag" => tag.as_str()),
                        Some(id),
                    );
                }
            }
            match row {
                ModalRow::Buttons { buttons, .. } => {
                    for button in buttons {
                        let button_id = self.target(
                            Hit::FormButton(button_ordinal),
                            Kind::FormButton,
                            button_ordinal as u64,
                            Role::Button,
                            &button.label,
                            Some(id),
                        );
                        self.disabled(button_id, !button.enabled);
                        button_ordinal += 1;
                    }
                }
                ModalRow::Select { .. } => {
                    // One node: the **control** that opens the shared list.
                    // The stepper's two arrows are gone.
                    let name = emuterra_session::tr!("a11y.choose-value");
                    let select_id = self.target(
                        Hit::FormSelect { row: i },
                        Kind::FormSelect,
                        i as u64,
                        Role::Button,
                        &name,
                        Some(id),
                    );
                    let expanded = chrome
                        .modal
                        .as_ref()
                        .and_then(|panel| panel.select_popup.as_ref())
                        .is_some_and(|popup| popup.row == i);
                    self.expanded(select_id, expanded);
                }
                ModalRow::List { items, .. } => {
                    for (j, item) in items.iter().enumerate() {
                        self.target(
                            Hit::FormListItem { row: i, index: j },
                            Kind::FormListItem,
                            pack(i as u64, j as u64),
                            Role::ListItem,
                            &item.label,
                            Some(id),
                        );
                    }
                }
                _ => {}
            }
        }
        // The page's **scrollbar**: the thumb is a node of its own, because
        // the thumb is a control a person drags — and a reader that could not
        // reach it would not know that the page has more rows than it shows.
        if page.layout.scroll_thumb.is_some() {
            self.target(
                Hit::FormScrollThumb,
                Kind::FormScrollThumb,
                0,
                Role::ScrollBar,
                &emuterra_session::tr!("a11y.scroll"),
                Some(list),
            );
        }
    }

    /// The open dialog: its title and every row.
    pub(super) fn build_dialog(&mut self, contents: &Contents<'_>, root: NodeId) {
        let Some(modal) = contents.modal else { return };
        let dialog = self.node(Kind::Dialog, 0, Role::Dialog, &modal.title, Some(root));
        if let Some(node) = self.bodies.get_mut(&dialog) {
            node.set_modal();
        }
        // The **title bar** and its **close control**: the bar is the panel's handle
        // and the close is a button, and a screen reader has to be able to find both
        // — a modal with a drag handle a reader cannot name is a dialog whose only
        // way out it cannot describe.
        self.target(
            Hit::ModalTitleBar,
            Kind::DialogTitleBar,
            0,
            Role::TitleBar,
            &modal.title,
            Some(dialog),
        );
        self.target(
            Hit::ModalClose,
            Kind::DialogClose,
            0,
            Role::Button,
            &emuterra_session::tr!("button-close"),
            Some(dialog),
        );
        let help_id = self.target(
            Hit::ModalHelpToggle,
            Kind::DialogHelpToggle,
            0,
            Role::Button,
            &emuterra_session::tr!("popup-help-toggle"),
            Some(dialog),
        );
        if let Some(node) = self.bodies.get_mut(&help_id) {
            node.set_toggled(
                contents
                    .chrome
                    .modal
                    .as_ref()
                    .is_some_and(|panel| panel.help_visible)
                    .into(),
            );
        }
        // The panel's rows are the panel's own; the tree reads them through
        // [`ModalRow::text`], which is the projection every other reader of a
        // panel uses.
        let mut button_ordinal = 0usize;
        for (i, row) in modal.rows.iter().enumerate() {
            let id = self.target(
                Hit::ModalRow(i),
                Kind::DialogRow,
                i as u64,
                row_role(row),
                &row_name(row),
                Some(dialog),
            );
            self.row_value(id, row);
            match row {
                ModalRow::Disclosure { expanded, .. } => self.expanded(id, *expanded),
                ModalRow::Choice { selected, .. } | ModalRow::ChoiceColumn { selected, .. } => {
                    self.checked(id, *selected)
                }
                _ => {}
            }
            if let ModalRow::Tags { tags, .. } = row {
                for (j, tag) in tags.iter().enumerate() {
                    self.target(
                        Hit::ModalTagFilter(i, j),
                        Kind::DialogTagFilter,
                        pack(i as u64, j as u64),
                        Role::Button,
                        &emuterra_session::tr!("a11y.tag-filter", "tag" => tag.as_str()),
                        Some(id),
                    );
                    self.target(
                        Hit::ModalTagRemove(i, j),
                        Kind::DialogTagRemove,
                        pack(i as u64, j as u64),
                        Role::Button,
                        &emuterra_session::tr!("a11y.tag-remove", "tag" => tag.as_str()),
                        Some(id),
                    );
                }
            }
            match row {
                ModalRow::Buttons { buttons, .. } => {
                    for button in buttons {
                        let button_id = self.target(
                            Hit::ModalButton(button_ordinal),
                            Kind::DialogButton,
                            button_ordinal as u64,
                            Role::Button,
                            &button.label,
                            Some(id),
                        );
                        self.disabled(button_id, !button.enabled);
                        button_ordinal += 1;
                    }
                }
                ModalRow::Select { .. } => {
                    // One node: the **control** that opens the shared list.
                    // The stepper's two arrows are gone.
                    let name = emuterra_session::tr!("a11y.choose-value");
                    let select_id = self.target(
                        Hit::ModalSelect { row: i },
                        Kind::DialogSelect,
                        i as u64,
                        Role::Button,
                        &name,
                        Some(id),
                    );
                    let expanded = contents
                        .chrome
                        .modal
                        .as_ref()
                        .and_then(|panel| panel.select_popup.as_ref())
                        .is_some_and(|popup| popup.row == i);
                    self.expanded(select_id, expanded);
                }
                // The sheet's strip: the row is the tab list, and **every** tab is
                // a `Tab` node under it — named as the painter names it, indexing
                // [`crate::chrome:: Hit::SheetTab`] by its place in `Tab::ALL`,
                // with the tab the sheet shows marked selected. A tab a reader
                // cannot hear about is a tab whose fields it cannot announce
                // either; a tab list that forgot its own rows is a strip's picture
                // without the strip.
                ModalRow::Tabs {
                    labels, selected, ..
                } => {
                    // The strip's two arrows: buttons of their own,
                    // published only while the frame's hit map holds them —
                    // the same rule as the window's own strip arrows
                    // (`contents.tab_overflow`). A reader that cannot hear
                    // them cannot reach a part the plate cannot show.
                    if contents.sheet_arrows {
                        self.target(
                            Hit::SheetPrev,
                            Kind::SheetPrev,
                            0,
                            Role::Button,
                            &emuterra_session::tr!("a11y.sheet-prev"),
                            Some(id),
                        );
                        self.target(
                            Hit::SheetNext,
                            Kind::SheetNext,
                            0,
                            Role::Button,
                            &emuterra_session::tr!("a11y.sheet-next"),
                            Some(id),
                        );
                    }
                    for (tab_index, label) in labels.iter().enumerate() {
                        let tab = self.target(
                            Hit::SheetTab(tab_index),
                            Kind::SheetTab,
                            tab_index as u64,
                            Role::Tab,
                            label,
                            Some(id),
                        );
                        self.selected(tab, tab_index == *selected);
                    }
                }
                ModalRow::List { items, visible, .. } => {
                    for (j, item) in items.iter().enumerate() {
                        self.target(
                            Hit::ModalListItem { row: i, index: j },
                            Kind::DialogListItem,
                            pack(i as u64, j as u64),
                            Role::ListItem,
                            &item.label,
                            Some(id),
                        );
                    }
                    // The list's **scrollbar**: drawn when the list is longer
                    // than its page, and a node of its own for the reason the
                    // form page's thumb is one.
                    if items.len() > (*visible).max(1) {
                        self.target(
                            Hit::ModalListScroll { row: i },
                            Kind::DialogListScroll,
                            i as u64,
                            Role::ScrollBar,
                            &emuterra_session::tr!("a11y.scroll"),
                            Some(id),
                        );
                    }
                }
                _ => {}
            }
        }
    }

    /// A dialog row's **value** — what it says, as against what it is called.
    pub(super) fn row_value(&mut self, id: NodeId, row: &ModalRow) {
        let value = match row {
            ModalRow::Input { field, .. } => Some(field.display()),
            ModalRow::Tags { tags, input, .. } => {
                Some(format!("{}{}", tags.join(", "), input.display()))
            }
            ModalRow::Select {
                options, selected, ..
            } => options.get(*selected).map(|o| o.display().to_string()),
            ModalRow::Choice { selected, .. } | ModalRow::ChoiceColumn { selected, .. } => {
                Some(selected.to_string())
            }
            // A **labelled** row says its value. The name carries the label
            // column and the value carries the control column: the pair the
            // glued `Text` sentence used to hand over as one name arrives
            // whole as the pair the painter draws. The value is the read-only
            // fact the row was built to show — the masked field stays a
            // `Secret` row, whose value this never asks.
            ModalRow::Labelled { value, .. } => Some(value.clone()),
            _ => None,
        };
        if let Some(value) = value {
            self.value(id, &value);
        }
    }

    /// The status strip.
    pub(super) fn build_status(&mut self, chrome: &ChromeState<'_>, root: NodeId) {
        let (left, right) = crate::chrome::bottom_bar_texts(&chrome.status);
        let mut text = left;
        for part in right {
            if !text.is_empty() {
                text.push_str(" \u{b7} ");
            }
            text.push_str(&part);
        }
        self.node(Kind::Status, 0, Role::Status, &text, Some(root));
        if let Some(connected) = chrome.status.connected {
            let label = if connected {
                emuterra_session::tr!("a11y.connection-connected", "endpoint" => &chrome.status.endpoint)
            } else {
                emuterra_session::tr!("a11y.connection-failed", "endpoint" => &chrome.status.endpoint)
            };
            let id = self.node(Kind::StatusConnection, 0, Role::Status, &label, Some(root));
            if let Some(node) = self.bodies.get_mut(&id) {
                node.set_live(accesskit::Live::Polite);
                node.set_live_atomic();
            }
        }
        // The cells that are targets get a node of their own, named by the
        // **sentence** (which algorithm), not by the short word the cell draws.
        if let Some(name) =
            crate::chrome::status_cell_name(&chrome.status, crate::chrome::StatusCellKind::Legacy)
        {
            self.node(Kind::StatusLegacy, 0, Role::Label, &name, Some(root));
        }
        // The tunnel count is a **control**: pressing it opens the panel it counts.
        if let Some(name) =
            crate::chrome::status_cell_name(&chrome.status, crate::chrome::StatusCellKind::Tunnels)
        {
            self.target(
                Hit::StatusTunnels,
                Kind::StatusTunnels,
                0,
                Role::Button,
                &name,
                Some(root),
            );
        }
        // The recording cell is a **control** too: pressing it stops the recording.
        if let Some(name) = crate::chrome::status_cell_name(
            &chrome.status,
            crate::chrome::StatusCellKind::Recording,
        ) {
            self.target(
                Hit::StatusRecording,
                Kind::StatusRecording,
                0,
                Role::Button,
                &name,
                Some(root),
            );
        }
        // The **details** cell is a **control**: pressing it opens the whole
        // text of the notes the strip has said.
        if let Some(name) =
            crate::chrome::status_cell_name(&chrome.status, crate::chrome::StatusCellKind::Details)
        {
            self.target(
                Hit::StatusDetails,
                Kind::StatusDetails,
                0,
                Role::Button,
                &name,
                Some(root),
            );
        }
    }
}
