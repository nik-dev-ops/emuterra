use super::*;

impl TerminalApp {
    // --- the host manager and the import checklist ---------
    //
    // The **rules** live in `crate::hosts_page` and `crate::import_dialog`
    // where a test can reach them, and the window asks: it opens the panels,
    // hands them the presses, and rebuilds them when their state changed. The
    // same arrangement as the host panel above.

    /// The **candidates** — the config's concrete hosts — and the bookmarks.
    ///
    /// `None` when the window was not told where the files are: the window
    /// owns no files of its own, and a manager that listed nothing would
    /// look like a machine with no hosts.
    pub(crate) fn host_candidates(&self) -> Option<Vec<emuterra_session::import::Candidate>> {
        Some(self.host_candidates_and_problems()?.0)
    }

    /// The **candidates** and the **problems** the parser found in the config.
    ///
    /// The problems come with the candidates because they are found in the
    /// **same reading**: a line of the config the parser could not read is a
    /// host that is **not** in the list, and the manager has to say so.
    pub(crate) fn host_candidates_and_problems(
        &self,
    ) -> Option<(Vec<emuterra_session::import::Candidate>, usize)> {
        let source = self.host_source.as_ref()?;
        let (candidates, findings) = emuterra_session::import::import_candidates_with_diagnostics(
            &source.ssh_config,
            &source.bookmarks,
        );
        Some((candidates, findings.len()))
    }

    /// Opens the **Hosts page**: every configured host and every bookmark.
    ///
    /// The page is a **tab** in the strip: it is drawn in the band over the
    /// terminal, and the terminal behind it keeps running.
    pub fn open_host_manager(&mut self) -> bool {
        self.open_hosts_page()
    }

    /// Opens the **import checklist**: the config's hosts that are not
    /// imported yet.
    pub fn open_import_checklist(&mut self) -> bool {
        let Some(candidates) = self.host_candidates() else {
            self.note = tr!("status.import-checklist-unavailable");
            return false;
        };
        // The checklist is a **pop-up**: the list of questions **about** the
        // hosts of the config that are not imported yet. It is a pop-up like
        // every other short form, and the **Hosts page** — the list of hosts
        // the questions are about — stays behind it while it is open.
        let mut dialog = crate::import_dialog::ImportDialog::new(&candidates);
        let modal = dialog.modal();
        self.import_list = Some(dialog);
        self.open_modal(modal, crate::icons::dialog_icon("dialog.host-manager"));
        true
    }

    /// Whether the **import checklist** is open.
    pub fn import_list_is_open(&self) -> bool {
        self.import_list.is_some()
    }

    /// The **import checklist** with `alias` **ticked**.
    ///
    /// The sheet's *Import* opens it: the host that lives
    /// only in the ssh config has no bookmark, and the checklist is the door
    /// that writes one. The host is ticked because the sheet's own sentence
    /// names **this** host — a checklist that opened with it unticked would
    /// ask the person to find it again.
    pub fn open_import_checklist_for(&mut self, alias: &str) -> bool {
        let Some(candidates) = self.host_candidates() else {
            self.note = tr!("status.import-checklist-unavailable");
            return false;
        };
        let mut dialog = crate::import_dialog::ImportDialog::new(&candidates);
        if let Some(index) = candidates
            .iter()
            .position(|candidate| candidate.alias == alias)
        {
            dialog.set_checked(index, true);
        }
        let modal = dialog.modal();
        self.import_list = Some(dialog);
        // The **pop-up** over the Hosts page, like the checklist above.
        self.open_modal(modal, crate::icons::dialog_icon("dialog.host-manager"));
        true
    }

    /// Opens the step that asks **where** the hosts come from.
    ///
    /// The window has no file picker — there is no dialog crate in this
    /// closure — so the person **types** the path, and the program is one of
    /// the four names the importers know. A path that is typed is a path that
    /// is wrong sometimes, and the message says which file could not be read.
    pub fn open_import_source(&mut self) -> bool {
        let dialog = crate::import_dialog::SourceDialog::default();
        let modal = dialog.modal();
        self.import_source = Some(dialog);
        // The step that asks **where** the hosts come from is a centred
        // **pop-up** and not a tab.
        self.open_modal(modal, crate::icons::dialog_icon("dialog.import-source"));
        true
    }

    /// Whether the step that asks where the hosts come from is open.
    pub fn import_source_is_open(&self) -> bool {
        self.import_source.is_some()
    }
}
impl TerminalApp {
    /// Opens the **import checklist** over the hosts of **another
    /// program**.
    ///
    /// The **same** panel the ssh config's hosts come to: an import from
    /// another program is a choice of hosts and never a silent bulk import.
    pub fn open_import_checklist_from(&mut self, loaded: &crate::import_dialog::Loaded) -> bool {
        let mut dialog = loaded.checklist();
        let modal = dialog.modal();
        self.import_list = Some(dialog);
        // The **pop-up** over the Hosts page, like the checklist above.
        self.open_modal(modal, crate::icons::dialog_icon("dialog.host-manager"));
        true
    }

    /// A **button** of the step that asks where the hosts come from was
    /// pressed.
    pub(crate) fn import_source_button(&mut self, button: String, values: Vec<(String, String)>) {
        use crate::import_dialog as panel;
        match button.as_str() {
            panel::LOAD => {
                let program = value_of(&values, panel::PROGRAM);
                let path = value_of(&values, panel::PATH);
                match crate::import_dialog::load_source(program, path) {
                    Ok(loaded) => {
                        self.import_source = None;
                        self.close_modal();
                        self.open_import_checklist_from(&loaded);
                    }
                    Err(e) => self.note = tr!("status.import-failed", "e" => &e.to_string()),
                }
            }
            panel::CLOSE => {
                self.import_source = None;
                self.close_modal();
            }
            _ => {}
        }
    }

    /// The import checklist's state, if it is open.
    pub fn import_list(&self) -> Option<&crate::import_dialog::ImportDialog> {
        self.import_list.as_ref()
    }

    /// A **button** of the import checklist was pressed.
    ///
    /// The button's key is the **unprefixed** one: the prefix is the
    /// checklist's own, and the manager's handler strips it before it gets
    /// here.
    pub(crate) fn import_button(&mut self, button: String, _values: Vec<(String, String)>) {
        use crate::import_dialog as panel;
        match button.as_str() {
            panel::IMPORT => {
                let Some(source) = self.host_source.clone() else {
                    return;
                };
                let Some(dialog) = self.import_list.as_ref() else {
                    return;
                };
                let aliases = dialog.checked_aliases();
                if aliases.is_empty() {
                    self.note = tr!("status.no-host-checked");
                    return;
                }
                let store = emuterra_session::bookmarks::BookmarkStore::with_settings(
                    source.bookmarks.clone(),
                    source
                        .settings_path
                        .clone()
                        .unwrap_or_else(|| source.ssh_config.join(SETTINGS_FILE)),
                );
                match dialog.import(&store, &source.ssh_config) {
                    Ok(created) => {
                        let n = created.len();
                        self.import_list = None;
                        self.close_modal();
                        self.note = tr!(
                            IMPORTED_HOSTS_KEYS[host_count_row(n)],
                            "n" => &n.to_string()
                        );
                        self.refresh_tree();
                    }
                    Err(e) => self.note = tr!("status.import-failed", "e" => &e.to_string()),
                }
            }
            panel::SELECT_GROUP => {
                // The sheet's own focus — the checklist is a pop-up of its own
                // now, so its rows begin at the sheet's first row.
                let offset = 0;
                let group = self.modal.as_ref().and_then(|m| {
                    self.import_list
                        .as_ref()
                        .and_then(|d| d.focused_group(m, offset))
                });
                match group {
                    Some(group) => {
                        let n = self
                            .import_list
                            .as_mut()
                            .map(|d| d.select_group(&group))
                            .unwrap_or(0);
                        self.note = tr!(
                            CHECKED_HOSTS_KEYS[host_count_row(n)],
                            "n" => &n.to_string(),
                            "group" => &group.to_string()
                        );
                        self.rebuild_import_list();
                    }
                    None => self.note = tr!("status.no-host-selected"),
                }
            }
            panel::APPLY_MAPPING => {
                // The **mapping step** of the CSV wizard: the panel says
                // which column is the host, the port and the rest, and the
                // file is re-read under the new mapping.
                let values = self
                    .modal
                    .as_ref()
                    .map(crate::modal::Modal::submit)
                    .unwrap_or_default();
                let Some(dialog) = self.import_list.as_mut() else {
                    return;
                };
                match dialog.apply_csv_mapping(&values) {
                    Ok(()) => {
                        self.note = tr!("status.mapping-applied");
                        self.rebuild_import_list();
                    }
                    Err(e) => self.note = tr!("status.mapping-not-applied", "e" => &e.to_string()),
                }
            }
            panel::CLOSE => {
                // The checklist is a **pop-up** over the **Hosts page**, so
                // its *Close* closes the **checklist** and not the page: the
                // Hosts page comes back with its own foot. Closing the whole
                // page sent the person back to the terminal and said nothing
                // about why the list of hosts had disappeared.
                self.import_list = None;
                self.close_modal();
            }
            _ => {}
        }
    }

    /// Puts the import checklist's current state back on the screen — the
    /// **pop-up** it is drawn in.
    pub(crate) fn rebuild_import_list(&mut self) {
        let Some(dialog) = self.import_list.as_mut() else {
            return;
        };
        let modal = dialog.modal();
        self.replace_modal(modal);
    }

    /// The filter's value changed: the list is rebuilt around it.
    ///
    /// The manager's filter and the **checklist's** filter are two fields
    /// with two keys, and each is read into **its own**
    /// model — a filter that narrowed the wrong list would hide hosts the
    /// person wanted to see.
    pub(crate) fn refresh_list_filter(&mut self) {
        let Some(values) = self.modal.as_ref().map(crate::modal::Modal::submit) else {
            return;
        };
        let value = |key: &str| {
            values
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.clone())
        };
        if let Some(dialog) = self.import_list.as_mut() {
            let key = format!(
                "{}{}",
                crate::import_dialog::PREFIX,
                crate::import_dialog::FILTER
            );
            if let Some(filter) = value(&key) {
                dialog.set_filter(&filter);
            }
        }
        if self.import_list.is_some() {
            self.rebuild_import_list();
        }
    }

    /// Copies the **checklist's** check boxes from the panel into the model.
    ///
    /// The check box is a **decision**, and the decision is the model's — the
    /// panel's row is the drawing of it. Without this copy the `Space` a
    /// person pressed would tick a row and the *Import* button would find
    /// nothing checked: a checklist whose boxes do nothing.
    pub(crate) fn sync_import_checklist(&mut self) {
        let Some(list) = self.import_list.as_mut() else {
            return;
        };
        // The checklist is a **pop-up** of its own now, so its rows begin
        // at the sheet's first row.
        let offset = 0;
        let Some(modal) = self.modal.as_ref() else {
            return;
        };
        for row in modal.rows.iter().skip(offset) {
            let crate::modal::ModalRow::Choice { key, selected, .. } = row else {
                continue;
            };
            let Some(alias) = key.strip_prefix(crate::import_dialog::PREFIX) else {
                continue;
            };
            list.set_checked_by_alias(alias, *selected);
        }
    }

    /// Re-reads the tree, so a host that was imported shows up in the sidebar.
    ///
    /// The tree is built by the **caller** (`main.rs`), because the window
    /// owns no file — so the window asks the caller to do it, through the hook
    /// the caller handed over. *Reload ssh config*: re-reads the config and
    /// the bookmarks through the tree hook and says how many hosts the sidebar
    /// holds now.
    pub fn reload_ssh_config(&mut self) {
        if self.tree_reload.is_none() {
            self.note = tr!("status.ssh-config-reload-unavailable");
            return;
        }
        self.refresh_tree();
        let hosts = self
            .all_rows
            .iter()
            .filter(|r| matches!(r.kind, chrome::RowKind::Session))
            .count();
        // The reload says what it found — hosts and problems — as a
        // notice too, and an open Diagnostics page is rebuilt from the file.
        let problems = match self.host_source.as_ref() {
            Some(source) => {
                let report = emuterra_session::config_report::collect(&source.ssh_config);
                if self.diagnostics.is_some() {
                    self.diagnostics = Some(
                        crate::diagnostics_page::DiagnosticsPage::from_path(&source.ssh_config)
                            .with_renderer(crate::software::renderer_row_sentence(
                                self.renderer_fallback.as_deref(),
                                crate::software::gpu_adapter(),
                            )),
                    );
                }
                report.problem_count()
            }
            None => 0,
        };
        self.note = format!(
            "{} {}",
            emuterra_session::tr_counted!(
                crate::app::status::SSH_CONFIG_RELOADED_HOSTS_KEYS,
                hosts,
                "count" => &hosts.to_string()
            ),
            emuterra_session::tr_counted!(
                crate::app::status::SSH_CONFIG_RELOADED_PROBLEMS_KEYS,
                problems,
                "count" => &problems.to_string()
            )
        );
        self.raise_notice(crate::notice::NoticeKind::Fact, self.note.clone());
        self.request_redraw();
    }

    pub(crate) fn refresh_tree(&mut self) {
        let Some(reload) = &self.tree_reload else {
            return;
        };
        let (rows, facts, serial) = reload();
        // The window holds the tree **three** ways — `all_rows` (the store's, before the
        // filter and the collapse), `filtered_rows` and `tree` (what is on screen) — and
        // a folder's count and the empty state are read from the first two. Re-reading
        // only `tree` left `Bookmarks (0)` over two hosts and `No hosts yet` after an
        // import: all three are rebuilt from the store here.
        let was_selected = self
            .selected_row
            .and_then(|i| self.tree.get(i))
            .map(|r| r.label.clone());
        self.all_rows = rows;
        self.host_facts = facts;
        self.rebuild_filtered_rows();
        self.refresh_bookmarks_damage();
        self.tree = self.visible_tree();
        self.selected_row =
            was_selected.and_then(|label| self.tree.iter().position(|r| r.label == label));
        self.mark_open_rows();
        self.clamp_scroll();
        // The **devices** with the tree that names them: a section that lists
        // a device the window cannot open is a row that lies.
        self.serial_targets = serial;
        // A folder that was moved or renamed keeps its name, and with it its
        // open/closed state; the file follows the new path.
        self.persist_tree_state();
        if let Ok(mut cache) = self.host_summary_cache.lock() {
            *cache = None;
        }
        self.request_redraw();
    }
}
