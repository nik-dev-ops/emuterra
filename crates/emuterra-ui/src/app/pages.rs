use super::*;

impl TerminalApp {
    /// Hands the window the **build's facts** the Settings page's About category
    /// draws.
    ///
    /// **The caller resolves them, exactly like every other setting.** The window
    /// owns no `Settings` — the schema belongs to `emuterra-session` and
    /// re-reading the file per page opening would be a second source of truth —
    /// so `main.rs` passes the settings it already loaded and the paths it
    /// already resolved, and this turns them into a **structured** list once
    /// ([`crate::help::about_facts`]): a label, a value and a section. The page
    /// draws that list and [`crate::help::about_lines`] reads the same one.
    ///
    /// The cost of resolving once is that a setting changed by the page is not in
    /// its *as configured* facts until the window restarts; `with_about` is a
    /// builder for the reason `with_cursor` and `with_scrolling` are, and a
    /// second call re-resolves.
    pub fn with_about(
        mut self,
        settings: &emuterra_session::Settings,
        paths: &emuterra_session::paths::Paths,
    ) -> Self {
        self.help_page
            .set_about(crate::help::about_facts(settings, paths));
        self
    }

    /// Opens the help panel, or closes it if it is open. Whether it is open afterwards.
    ///
    /// **A toggle and not "open"**, for the reason [`Self::toggle_search`] is: the key
    /// that opened a thing must close it too, or a person has to find `Esc`.
    pub fn show_help(&mut self) -> bool {
        // The Help **panel** is a **page** now. A panel floats over the
        // terminal, takes the keyboard and is thrown away when it closes; a
        // page is a **tab**, and the terminal behind it keeps running.
        self.show_help_page()
    }

    /// The **Help page**'s tab index — where the page's tab is in the strip.
    ///
    /// The page is **after** the Settings page and the Files page, so opening it moves no session tab and moves neither of
    /// the other pages.
    pub fn help_tab_index(&self) -> Option<usize> {
        self.help_tab.then(|| {
            usize::from(self.home_tab())
                + self.tabs.len()
                + usize::from(self.settings_tab)
                + usize::from(self.files_tab)
        })
    }

    /// Whether the Help page's tab is the one showing — the question the
    /// painter, the hit map and the a11y tree all ask before they draw or name
    /// it.
    pub fn help_page_is_shown(&self) -> bool {
        self.help_tab && Some(self.active_tab) == self.help_tab_index()
    }

    /// Opens the **Help page** as a **tab**.
    ///
    /// The page is a **tab** and not a sheet: it is drawn in the band, and the
    /// terminal behind it keeps running (the same rule as the Settings page
    /// and the Files page).
    ///
    /// ## A toggle and not "open"
    ///
    /// For the reason [`Self::toggle_search`] is: the key that opened a thing
    /// must close it too, or a person has to find `Esc`.
    pub fn show_help_page(&mut self) -> bool {
        if self.help_page_is_shown() {
            self.close_help_tab();
            return false;
        }
        // The **pane behind** the page: the page's tab owns no session, and
        // the terminal behind it does — the pane the person was looking at
        // when the page opened.
        self.help_behind = self
            .active_pane_index()
            .and_then(|index| self.pane_id(index));
        self.help_tab = true;
        let Some(index) = self.help_tab_index() else {
            return false;
        };
        self.focus = Focus::Help;
        self.select_tab(index);
        self.request_redraw();
        true
    }

    /// Closes the Help page's **tab**.
    ///
    /// The page's model survives the trip — the search is still there when it
    /// opens again — because the model lives with the window and the tab is
    /// only where it is shown.
    pub fn close_help_tab(&mut self) -> bool {
        let Some(index) = self.help_tab_index() else {
            return false;
        };
        self.help_tab = false;
        if self.active_tab == index {
            self.active_tab = crate::tabs::active_after_close(
                self.home_tab(),
                self.tabs.len(),
                // The pages the strip held **before** the close: the Help page
                // is closing and it is still there.
                crate::tabs::Pages {
                    settings: self.settings_tab,
                    files: self.files_tab,
                    help: true,
                    diagnostics: self.diagnostics.is_some(),
                    commands: self.commands_page.is_some(),
                    // The **form page** is in the strip while it is open —
                    // and it is not the page being closed here, so it keeps
                    // its own place.
                    form: self.pages().form,

                    // The **Hosts page** and the **Keybindings page** are
                    // in the strip while they are open.
                    hosts: self.hosts_page.is_some(),
                    keybindings: self.keybindings_page.is_some(),
                },
                self.active_tab,
                index,
            );
        }
        if self.focus == Focus::Help {
            self.focus = Focus::Terminal;
        }
        self.request_redraw();
        true
    }

    /// The **Help page**'s own state — the state line's `help=`.
    ///
    /// *shown* when the page's tab is what is showing, and empty otherwise —
    /// the same shape the Settings page's `page=settings` has.
    pub fn help_page_state(&self) -> &'static str {
        if self.help_page_is_shown() {
            "shown"
        } else {
            ""
        }
    }

    /// The **Help page**'s content — the rows, the search and the selection.
    ///
    /// `None` when the page is not showing: a page that is not on screen has
    /// no content to draw, and the painter asks for it every frame.
    pub fn help_page_model(&self) -> Option<crate::help_page::HelpPageView> {
        if !self.help_page_is_shown() {
            return None;
        }
        let rows = crate::help_page::binding_rows(&self.bindings);
        Some(self.help_page.view(rows))
    }

    /// The **Help page**'s keys — the page's own, and only its own.
    ///
    /// A page is not a keyboard trap — and the terminal behind a page is still
    /// running, so a person reading the bindings can type a command.
    ///
    /// The three regions are the **search**, the **rows** and the **About
    /// link**, and `Tab` walks them in that order.
    pub fn help_page_press(&mut self, key: emuterra_termcore::Key) -> bool {
        use crate::help_page::PageKey;
        if !self.help_page_is_shown() {
            return false;
        }
        let rows = crate::help_page::binding_rows(&self.bindings);
        if self.help_page.focus() == crate::help_page::HelpRegion::Search {
            let field = self.help_page.query_field_mut();
            if let Some(outcome) =
                super::fields::apply_page_field_key(field, key, self.clipboard.as_mut())
            {
                if outcome.changed {
                    self.help_page.query_changed(&rows);
                }
                if let Some(note) = outcome.note {
                    self.note = note;
                }
                self.request_redraw();
                return true;
            }
        }
        let effect = crate::help_page::page_key(self.help_page.focus(), &key);
        match effect {
            // The key is **not** the page's: it goes on to the shell behind it.
            PageKey::Pass => false,
            // The key is the page's and the page has nothing to do with it.
            PageKey::Take => true,
            PageKey::Text(c) => {
                // The character goes in **at the caret**: the query is a
                // field, and a field that only appends is a field whose
                // caret cannot be moved.
                self.help_page.query_field_mut().insert(c);
                self.help_page.query_changed(&rows);
                self.request_redraw();
                true
            }
            PageKey::Backspace => {
                // The character **before** the caret goes.
                self.help_page.query_field_mut().backspace();
                self.help_page.query_changed(&rows);
                self.request_redraw();
                true
            }
            PageKey::Delete => {
                // The character **at** the caret goes.
                self.help_page.query_field_mut().delete();
                self.help_page.query_changed(&rows);
                self.request_redraw();
                true
            }
            // The caret moves. The query does not change, so the rows do not:
            // the selection and the scroll stay where they are.
            PageKey::MoveLeft => {
                self.help_page.query_field_mut().left();
                self.request_redraw();
                true
            }
            PageKey::MoveRight => {
                self.help_page.query_field_mut().right();
                self.request_redraw();
                true
            }
            PageKey::Home => {
                self.help_page.query_field_mut().home();
                self.request_redraw();
                true
            }
            PageKey::End => {
                self.help_page.query_field_mut().end();
                self.request_redraw();
                true
            }
            PageKey::Up | PageKey::Down => {
                let step: isize = if effect == PageKey::Up { -1 } else { 1 };
                if self.help_page.move_selection(&rows, step) {
                    self.reveal_help_row(&rows);
                }
                self.request_redraw();
                true
            }
            PageKey::PageUp | PageKey::PageDown => {
                let lines = self.help_page.lines(&rows);
                let visible = self.help_page_visible_lines();
                let step: isize = if effect == PageKey::PageUp { -1 } else { 1 };
                self.help_page
                    .scroll_by(lines.len(), step * visible.max(1) as isize);
                self.request_redraw();
                true
            }
            PageKey::Next => {
                self.help_page.set_focus(self.help_page.focus().next());
                self.request_redraw();
                true
            }
            PageKey::Previous => {
                self.help_page.set_focus(self.help_page.focus().previous());
                self.request_redraw();
                true
            }
            PageKey::Activate => {
                match self.help_page.focus() {
                    // The **search**'s `Enter` jumps to the first hit: a search
                    // that finds the row but does not take the person there is
                    // half a feature.
                    crate::help_page::HelpRegion::Search => {
                        if self.help_page.jump_to_hit(&rows) {
                            self.reveal_help_row(&rows);
                        }
                    }
                    // The **About link**'s `Enter` opens the build's facts — the
                    // Settings page's About category, the one home for them.
                    crate::help_page::HelpRegion::About => {
                        self.toggle_help_about();
                    }
                    // A **row** has nothing to activate: it is a fact about a
                    // key, and the key is the row's own text.
                    crate::help_page::HelpRegion::Rows => {}
                }
                self.request_redraw();
                true
            }
            PageKey::Leave => {
                // `Esc` **leaves the field**, and the page keeps the keyboard
                // — the Settings page's rule, and the same rule for the same
                // reason (one rule for two searches).
                //
                // In the **search** it also clears the query: the search is a
                // filter, and `Esc` says "stop filtering". The focus then
                // goes to the **rows**, where the letters are the shell's
                // again and `Tab` walks back to the search.
                if self.help_page.focus() == crate::help_page::HelpRegion::Search {
                    self.help_page.set_query("", &rows);
                    self.help_page.set_focus(crate::help_page::HelpRegion::Rows);
                } else {
                    // The rows and the link give the keyboard back to the
                    // terminal, and the page **stays shown**: a page is a tab,
                    // and the tab behind it is still running. The **rule** is
                    // the window's own, so every page
                    // answers `Esc` the same way.
                    self.page_escape();
                }
                self.request_redraw();
                true
            }
        }
    }

    /// How many lines the Help page's rows band holds — the window's own
    /// measure of the page, for the same size the painter draws.
    pub(super) fn help_page_visible_lines(&self) -> usize {
        self.help_page_layout()
            .map(|layout| layout.visible)
            .unwrap_or(1)
    }

    /// The Help page's layout for the window's current size, measured once per
    /// caller.
    pub(super) fn help_page_layout(&self) -> Option<chrome::HelpPageLayout> {
        if !self.help_page_is_shown() {
            return None;
        }
        let l = chrome::layout(self.last_size, &self.chrome);
        let m = chrome::Measurer::new(&self.faces.ui, self.chrome.font_px);
        let rows = crate::help_page::binding_rows(&self.bindings);
        let view = self.help_page.view(rows);
        Some(chrome::help_page_layout(
            l.terminal,
            &self.chrome,
            &m,
            &view,
        ))
    }

    /// Brings the Help page's **selected** row on screen.
    ///
    /// A selection that is not on screen is a selection nobody can see, and
    /// the band is the only place that knows how many lines fit in it.
    pub(super) fn reveal_help_row(&mut self, rows: &[crate::help_page::BindingRow]) {
        let lines = self.help_page.lines(rows);
        let Some(layout) = self.help_page_layout() else {
            return;
        };
        self.help_page.reveal(&lines, layout.visible);
    }

    /// Opens the **About** category of the Settings page — the one home for the build's
    /// facts. Whether the page is open afterwards.
    ///
    /// ## Why the panel this used to open is gone
    ///
    /// The About panel and the Settings page's About category held **the same
    /// facts**, and two places for one fact are two homes. The page's category is
    /// the home; the panel's rows are removed, and every door that used to open
    /// it — the Help menu's *About* row, the toolbar's `Packages` button and the
    /// first-run step — now opens the page's category through
    /// [`Self::show_settings_page_section`].
    pub fn show_about(&mut self) -> bool {
        if !self.help_page_is_shown() {
            self.show_help_page();
        }
        self.help_page.set_about_open(true);
        self.help_page
            .set_focus(crate::help_page::HelpRegion::About);
        self.request_redraw();
        self.help_page_is_shown()
    }

    /// Whether the Help page shows the build's facts (**Help → About**) instead of
    /// the shortcuts.
    pub fn help_about_open(&self) -> bool {
        self.help_page.about_open()
    }

    /// The build's facts the About view of the Help page lists.
    pub fn about_facts(&self) -> &[crate::help::AboutFact] {
        self.help_page.about()
    }

    /// Switches the Help page between the shortcuts and the build's facts —
    /// what the page's foot link does.
    pub(super) fn toggle_help_about(&mut self) {
        let open = !self.help_page.about_open();
        self.help_page.set_about_open(open);
        self.request_redraw();
    }

    /// The Settings page's **transient** *Show technical names* toggle.
    ///
    /// The raw schema key is drawn beside a row's label while this is on, and it
    /// is **not** a setting: nothing is written to `settings.toml`, and
    /// [`Self::show_settings_page`] puts the view back to off the next time the
    /// page is opened. The note says what the view is, because a menu row that
    /// changed a view with no visible words of its own would be a press whose
    /// effect is only in the page's labels.
    pub fn toggle_technical_names(&mut self) -> bool {
        if !self.settings_page_is_shown() && !self.show_settings_page() {
            return false;
        }
        let on = self.settings_page.toggle_technical();
        self.note = if on {
            tr!("status.technical-names-shown")
        } else {
            tr!("status.technical-names-hidden")
        };
        self.request_redraw();
        true
    }
}
impl TerminalApp {
    /// Opens the **updater's panel** — the window's *Help → Check for updates…*
    /// row.
    ///
    /// ## The check runs on a **worker thread**
    ///
    /// The window's thread draws; it does not wait for a server. So the check
    /// runs on a thread of its own and reaches the window through a channel,
    /// and the window's tick drains it ([`Self::tick_update`]).
    ///
    /// ## The install **asks**
    ///
    /// The panel that shows the offer is the panel that asks the question, and
    /// the question is its own panel with its own *Install* button — a build
    /// that replaced itself without being asked would be a build nobody
    /// consented to.
    pub fn show_update_check(&mut self) -> bool {
        if self.modal.is_some() {
            self.close_modal();
            return false;
        }
        self.crash = None;
        let facts = self.update_facts();
        let mut state = crate::update_panel::UpdateState {
            facts: facts.clone(),
            ..Default::default()
        };
        state.checking = crate::update_panel::spawn_check(&facts, self.update_record());
        let modal = state.modal();
        self.update = Some(state);
        // The updater is a centred **pop-up** and not a tab. Every confirm
        // and every short form is a pop-up; only the big surfaces (Settings,
        // Files, Help, Diagnostics, Commands, About, Home) are tabs.
        self.open_modal(modal, crate::icons::dialog_icon("dialog.update"));
        true
    }

    /// Opens the **licences panel** — the window's *Help → Licences* row.
    ///
    /// The panel says where the third-party notices are on this machine and
    /// what is in them. The file's place and its counts are
    /// [`emuterra_session::paths::find_notices`]'s answer — the **same** finder
    /// `emt licenses` and the Settings page's About category call, so this window cannot name a different file than the shell.
    pub fn show_licences(&mut self) -> bool {
        if self.modal.is_some() {
            self.close_modal();
            return false;
        }
        let (path, crates, assets) = match emuterra_session::paths::find_notices_for_window() {
            Ok(found) => (
                Some(found.path.display().to_string()),
                found.crates,
                found.assets,
            ),
            Err(_) => (None, 0, 0),
        };
        self.open_modal(
            // The notices path is a fact, not an intro sentence: the
            // question kind keeps it in the body role.
            crate::modal::Modal::new_with_first_row(
                tr!("licences.title"),
                crate::update_panel::licences_rows(path.as_deref(), crates, assets),
                crate::modal::FirstRowKind::Question,
            )
            .with_help_kind("pages-show-licences"),
            crate::icons::dialog_icon("dialog.licences"),
        );
        true
    }

    /// The updater's facts, as the panel shows them.
    ///
    /// The four settings are read out of the **settings the caller handed
    /// over** and not out of a file: the window owns no settings, and a panel
    /// that re-read `settings.toml` on every opening would be a second source
    /// of truth.
    fn update_record(&self) -> Option<std::path::PathBuf> {
        self.state_paths
            .as_ref()
            .map(emuterra_session::Paths::update_check_file)
    }

    pub fn update_facts(&self) -> crate::update_panel::UpdateFacts {
        let settings = &self.settings;
        let mut facts = crate::update_panel::UpdateFacts::unconfigured();
        facts.server = settings
            .get_str("update.url")
            .map(str::to_string)
            .filter(|url| !url.trim().is_empty());
        facts.channel = settings
            .get_str("update.channel")
            .unwrap_or("stable")
            .to_string();
        facts.automatic = settings.get_bool("update.check").unwrap_or(true);
        facts.test_key = emuterra_update::key::is_test_key();
        // What the window's **own** schedule last found,
        // if it found anything in this run: a person who opens the page after the
        // check that happened by itself reads that check's answer and not a page
        // that says "checking" about a question the window already asked.
        if let Some(last) = self
            .update_schedule
            .as_ref()
            .and_then(crate::update_schedule::Scheduler::last)
        {
            last.apply(&mut facts);
        }
        facts
    }

    /// The updater's panel answered.
    ///
    /// The buttons are **answers the window acts on** — *Install…* asks the
    /// question, *Install* is the answer and *Cancel* takes it back — and the
    /// panel **stays open** for all of them, because a panel that closed on
    /// every press could not show what the press did.
    pub(super) fn update_panel_button(&mut self, button: &str) -> bool {
        use crate::update_panel::InstallStep;
        let Some(state) = self.update.as_ref() else {
            return false;
        };
        let confirmed = button == crate::update_panel::CONFIRM;
        let step = crate::update_panel::install_step(&state.facts, confirmed);
        match button {
            crate::update_panel::INSTALL => {
                // The **interlock** comes before the question: a build that
                // cannot be installed must not be offered with a question
                // behind it.
                if state.facts.test_key {
                    self.note = tr!("update.refused-test-key");
                    return true;
                }
                match step {
                    // **The install always asks.** The question is its own
                    // panel, and its own button is the only way past it.
                    InstallStep::Ask { version } => {
                        if let Some(state) = self.update.as_mut() {
                            state.confirming = Some(version);
                        }
                    }
                    InstallStep::Nothing => {
                        self.note = tr!("update.nothing-new");
                    }
                    InstallStep::Refused { reason } => {
                        self.note = reason;
                    }
                    InstallStep::Install { .. } => {}
                }
            }
            crate::update_panel::CONFIRM => {
                match step {
                    InstallStep::Install { .. } => {
                        // The **interlock**: while the compiled-in key is the
                        // published test key, nothing may be installed.
                        self.note = if emuterra_update::key::is_test_key() {
                            tr!("update.refused-test-key")
                        } else {
                            tr!("update.refused-in-the-window")
                        };
                    }
                    InstallStep::Nothing => {
                        self.note = tr!("update.nothing-new");
                    }
                    InstallStep::Ask { .. } => {}
                    InstallStep::Refused { reason } => {
                        self.note = reason;
                    }
                }
                if let Some(state) = self.update.as_mut() {
                    state.confirming = None;
                }
            }
            crate::update_panel::CANCEL => {
                if let Some(state) = self.update.as_mut() {
                    state.confirming = None;
                }
            }
            crate::update_panel::CLOSE => {
                self.close_modal();
                return true;
            }
            _ => return false,
        }
        self.refresh_update_panel();
        true
    }

    /// Puts the updater's panel back on the screen — the **confirmation** when
    /// one is asked for, and the offer otherwise.
    pub(super) fn refresh_update_panel(&mut self) {
        let Some(state) = self.update.as_ref() else {
            return;
        };
        let modal = match state.confirmation() {
            Some(modal) => modal,
            None => state.modal(),
        };
        self.replace_modal(modal);
    }

    /// Shows the oldest crash report that was not shown yet, when
    /// `telemetry.crash_reports` is `ask`.
    ///
    /// `dir` is the crashes directory. With `off` nothing is shown and
    /// nothing is read. The report is marked seen when the panel is built,
    /// so it is shown once. Nothing is sent.
    pub fn offer_crash_report(&mut self, dir: &std::path::Path) -> bool {
        if self.settings.get_str("telemetry.crash_reports") != Some("ask") {
            return false;
        }
        let Some(panel) = crate::crash_panel::CrashPanel::next_unseen(dir) else {
            return false;
        };
        let modal = panel.modal();
        self.update = None;
        self.crash = Some(panel);
        self.open_modal(modal, crate::icons::dialog_icon("dialog.crash-report"));
        true
    }

    /// Whether the open panel is the **crash report's**.
    pub fn crash_panel_is_open(&self) -> bool {
        self.crash.is_some()
            && self.modal.as_ref().is_some_and(|m| {
                m.purpose == crate::modal::ModalPurpose::Updates
                    && m.title_and_rows().0 == tr!("crash.title")
            })
    }

    /// The text the open crash panel shows (a test reads it).
    pub fn crash_panel_text(&self) -> Option<String> {
        self.crash_panel_is_open()
            .then(|| {
                self.modal
                    .as_ref()
                    .map(crate::crash_panel::CrashPanel::shown_text)
            })
            .flatten()
    }

    /// Presses a button of the crash panel; `false` when it is not open.
    pub fn press_crash_button(&mut self, button: &str) -> bool {
        self.crash_panel_is_open() && self.crash_panel_button(button)
    }

    pub(super) fn crash_panel_button(&mut self, button: &str) -> bool {
        use crate::crash_panel as cp;
        let Some(panel) = self.crash.clone() else {
            return false;
        };
        match button {
            cp::COPY => {
                self.note = match self.clipboard.set_text(&panel.text) {
                    Ok(()) => tr!("crash.copied"),
                    Err(e) => e.to_string(),
                };
            }
            cp::FOLDER => {
                let dir = panel
                    .path
                    .parent()
                    .map(std::path::Path::to_path_buf)
                    .unwrap_or_default();
                self.note = match self.file_opener.open_file(&dir) {
                    Ok(()) => String::new(),
                    Err(reason) => reason.to_string(),
                };
            }
            cp::DRAFT => {
                let build = crate::build_info::crash_build();
                self.note = match panel.save_draft(&build) {
                    Ok(path) => tr!("crash.draft-saved", "path" => &path.display().to_string()),
                    Err(e) => tr!("crash.draft-failed", "why" => &e.to_string()),
                };
            }
            cp::DISMISS => {
                self.crash = None;
                self.close_modal();
            }
            _ => return false,
        }
        true
    }

    /// Whether the open panel is the **updater's** — the panel the window
    /// answers for itself.
    pub fn update_panel_is_open(&self) -> bool {
        self.modal
            .as_ref()
            .is_some_and(|m| m.purpose == crate::modal::ModalPurpose::Updates)
            && !self.crash_panel_is_open()
    }

    /// What the **checking worker** has said.
    ///
    /// The window's tick drains the channel, and the panel is rebuilt when
    /// something arrived — the same shape as the rotation's worker.
    pub(super) fn tick_update(&mut self) -> bool {
        let Some(state) = self.update.as_mut() else {
            return false;
        };
        let Some(receiver) = state.checking.as_ref() else {
            return false;
        };
        let Ok(result) = receiver.try_recv() else {
            return false;
        };
        // The worker is done: the channel is dropped, and the panel is not
        // asked for a second answer.
        state.checking = None;
        match result {
            Ok(outcome) => {
                state.facts.available = outcome.version;
                state.facts.error = None;
                state.facts.checked = true;
            }
            Err(reason) => {
                state.facts.available = None;
                state.facts.error = Some(reason.to_string());
                state.facts.checked = true;
            }
        }
        let modal = state.modal();
        self.replace_modal(modal);
        true
    }

    /// The updater's four settings, as the **schedule** reads them.
    ///
    /// They are read out of the settings the window holds and through the
    /// schema's own defaults (`str_or_default`, `bool_or_default`,
    /// `int_or_default`). The command line reads the same four keys the same
    /// way (`crates/emuterra-cli/src/cmd_update.rs`), which is what makes a
    /// check from the shell and a check from the window the same product
    /// operation.
    pub(super) fn update_settings(&self) -> emuterra_update::UpdateSettings {
        let settings = &self.settings;
        let channel = emuterra_update::Channel::parse(settings.str_or_default("update.channel"))
            .unwrap_or(emuterra_update::Channel::Stable);
        emuterra_update::UpdateSettings::new(
            settings.str_or_default("update.url"),
            channel,
            settings.bool_or_default("update.check"),
            settings
                .int_or_default("update.check_interval_h")
                .max(0)
                .try_into()
                .unwrap_or(0u32),
        )
    }

    /// The window's **scheduled check**, on the tick.
    ///
    /// Three things happen here and none of them waits:
    ///
    /// 1. what the check that was running has said — a `try_recv`, so a server
    ///    that answers in a minute costs the window nothing for that minute;
    /// 2. whether the interval has passed, which is the crate's rule over the
    ///    moment kept in the record file — the same rule the next start reads,
    ///    which is why "on startup if elapsed, then every interval" is one rule
    ///    and not two;
    /// 3. the attempt, whose moment is written **before** the request goes out:
    ///    a check that failed is a check that happened, and the retry is at the
    ///    next interval and not on the next frame.
    ///
    /// What the check found is **not** shown by itself: the answer waits in the
    /// facts the update page reads ([`Self::update_facts`]) and the reason a
    /// check failed goes to the log, where a person looking for it will find it.
    /// Installing always asks, and a timer that opened a panel would be a timer
    /// that answered for the person.
    pub fn tick_update_schedule(&mut self) -> bool {
        let now = crate::update_schedule::now_seconds();
        self.tick_update_schedule_at(now)
    }

    /// The same, at a moment the caller names.
    ///
    /// [`Self::tick_update_schedule`] is the window's own call, made with the
    /// machine's clock; this is the half a proof drives. An interval is hours, so
    /// a test that waited for one would be a test that timed out, and the moment
    /// is an argument here for exactly the reason it is one in
    /// [`emuterra_update::UpdateSettings::check_due`] — the same facts answer the
    /// same way, and the answer can be checked at a fixed moment.
    pub fn tick_update_schedule_at(&mut self, now: u64) -> bool {
        let settings = self.update_settings();
        let mut changed = false;

        // 0. the attempt the record does **not** hold, written again on its
        //    own clock. Persistence is not a request: nothing here reaches the
        //    network, and a directory the person has just fixed is noticed
        //    without asking the server a second time.
        if let Some(schedule) = self.update_schedule.as_mut() {
            schedule.retry_record(now);
        }

        // 1. the answer, if the worker gave one.
        let answer = self
            .update_schedule
            .as_mut()
            .and_then(crate::update_schedule::Scheduler::drain);
        if let Some(answer) = answer {
            if let Some(state) = self.update.as_mut() {
                answer.apply(&mut state.facts);
                let modal = state.modal();
                self.replace_modal(modal);
            }
            changed = true;
        }

        // 2. and 3. the next check, when the schedule says it is due.
        let due = self
            .update_schedule
            .as_ref()
            .is_some_and(|schedule| schedule.due(&settings, now));
        if due {
            let facts = self.update_facts();
            let worker = match self.update_starter.as_ref() {
                Some(starter) => starter(&facts),
                // The product's own door: the real fetch, on a thread of its own.
                None => crate::update_panel::spawn_check(&facts, self.update_record()),
            };
            let mut worker = Some(worker);
            if let Some(schedule) = self.update_schedule.as_mut() {
                if schedule.start(&settings, now, || worker.take().flatten()) {
                    changed = true;
                }
            }
        }
        changed
    }

    /// What the window's own schedule last found, for a proof and for the page.
    pub fn update_check_last(&self) -> Option<&crate::update_schedule::LastCheck> {
        self.update_schedule
            .as_ref()
            .and_then(crate::update_schedule::Scheduler::last)
    }

    /// Whether a scheduled check is on its way right now.
    pub fn update_check_running(&self) -> bool {
        self.update_schedule
            .as_ref()
            .is_some_and(crate::update_schedule::Scheduler::is_running)
    }

    /// The moment the **scheduled check** wants the loop awake for.
    ///
    /// `None` is the answer twice over: a window with no scheduler, and a window
    /// whose schedule never asks on its own. An idle window with no deadline
    /// sleeps until a person or a session wakes it, and a week-long interval must
    /// not be a week of wake-ups.
    pub fn update_check_deadline(&self) -> Option<std::time::Instant> {
        let schedule = self.update_schedule.as_ref()?;
        let settings = self.update_settings();
        let now = crate::update_schedule::now_seconds();
        let at = schedule.next_check_at(&settings, now)?;
        // The wait is measured **now** and in the wall clock's own seconds; the
        // deadline is the loop's monotonic one, and the two meet here.
        Some(std::time::Instant::now() + std::time::Duration::from_secs(at.saturating_sub(now)))
    }
}
impl TerminalApp {
    /// The **form page**'s tab index — the tab the page owns in the strip.
    ///
    /// The pages are **last** and
    /// the form page is the last of them: opening it moves no session tab.
    ///
    /// `None` when no form page is open — the page's tab exists **only** while
    /// the page is on the screen, and the page is on the screen only while
    /// the panel is open as a page.
    pub fn form_page_tab_index(&self) -> Option<usize> {
        (self.panel_container == PanelContainer::Page && self.modal.is_some()).then(|| {
            usize::from(self.home_tab())
                + self.tabs.len()
                + usize::from(self.settings_tab)
                + usize::from(self.files_tab)
                + usize::from(self.help_tab)
                + usize::from(self.diagnostics.is_some())
                + usize::from(self.commands_page.is_some())
        })
    }

    /// Whether the **form page** is showing — the question the painter, the
    /// hit map and the a11y tree all ask before they draw or name it.
    pub fn form_page_is_shown(&self) -> bool {
        self.form_page_tab_index() == Some(self.active_tab)
    }

    /// The **form page**'s content — the open panel's own title, rows and
    /// focus.
    ///
    /// `None` when no form page is showing. The content is the **panel's**:
    /// a migration is a change of **container**, never of **behaviour**, so the page carries the panel's own model and
    /// not a copy of it.
    pub fn form_page_panel(&self) -> Option<&crate::modal::Modal> {
        if !self.form_page_is_shown() {
            return None;
        }
        self.modal.as_ref()
    }
}
impl TerminalApp {
    /// Opens the **command list** as a **page**.
    ///
    /// The commands are the **active pane's** own, and the page **refuses** a
    /// history bigger than [`crate::commands_page::MAX_HISTORY_ROWS`]: the
    /// walk is linear today but a person who waits a second for a menu is a
    /// person who thinks the program has hung.
    ///
    /// The page is a **tab** and not a sheet: it is drawn in the band, and the
    /// terminal behind it keeps running (the same rule as the Settings page
    /// and the Files page).
    ///
    /// ## A toggle and not "open"
    ///
    /// For the reason [`Self::toggle_search`] is: the row that opened a thing
    /// must close it too, or a person has to find `Esc`.
    pub fn open_commands_page(&mut self) -> bool {
        if self.commands_page_is_shown() {
            self.close_commands_tab();
            return false;
        }
        let prepared = self.active_session_mut().map(|session| {
            let terminal = session.terminal_mut();
            let grid = terminal.grid();
            let total_rows = grid.scrollback_len() + grid.rows() as usize;
            if total_rows > crate::commands_page::MAX_HISTORY_ROWS {
                return Err(total_rows);
            }
            let commands = grid.commands();
            let first_id = grid.first_line_id();
            // The line the pane's **cursor** is on: the newest line the program
            // wrote, and the one the ages are measured against.
            let last_row = grid.scrollback_len() + grid.cursor().row as usize;
            Ok((commands, first_id, last_row))
        });
        match prepared {
            None => {
                self.note = emuterra_session::tr!("commands-page.no-pane").to_string();
                false
            }
            Some(Err(total_rows)) => {
                self.note = crate::commands_page::refusal(total_rows);
                false
            }
            Some(Ok((commands, first_id, last_row))) => {
                let rows = crate::commands_page::command_rows(&commands, first_id, last_row);
                // The **pane behind** the page: the commands are that pane's,
                // and the jump goes to that pane's prompt.
                self.commands_behind = self
                    .active_pane_index()
                    .and_then(|index| self.pane_id(index));
                self.commands_page = Some(crate::commands_page::CommandsPage::new(rows));
                let Some(index) = self.commands_tab_index() else {
                    return false;
                };
                self.focus = Focus::Commands;
                self.select_tab(index);
                self.request_redraw();
                true
            }
        }
    }

    /// The **Commands page**'s tab index — where the page's tab is in the
    /// strip.
    ///
    /// The page is **after** the other pages, so opening it
    /// moves no session tab and no other page.
    pub fn commands_tab_index(&self) -> Option<usize> {
        self.commands_page.as_ref().map(|_| {
            usize::from(self.home_tab())
                + self.tabs.len()
                + usize::from(self.settings_tab)
                + usize::from(self.files_tab)
                + usize::from(self.help_tab)
                + usize::from(self.diagnostics.is_some())
        })
    }

    /// Whether the Commands page's tab is the one showing — the question the
    /// painter, the hit map and the a11y tree all ask before they draw or name
    /// it.
    pub fn commands_page_is_shown(&self) -> bool {
        self.commands_page.is_some() && Some(self.active_tab) == self.commands_tab_index()
    }

    /// Closes the Commands page's **tab**.
    ///
    /// The commands go with the tab: they are a snapshot of the history, and a
    /// history that changed while the page was closed would be shown stale.
    pub fn close_commands_tab(&mut self) -> bool {
        let Some(index) = self.commands_tab_index() else {
            return false;
        };
        self.commands_page = None;
        if self.active_tab == index {
            self.active_tab = crate::tabs::active_after_close(
                self.home_tab(),
                self.tabs.len(),
                crate::tabs::Pages {
                    settings: self.settings_tab,
                    files: self.files_tab,
                    help: self.help_tab,
                    diagnostics: self.diagnostics.is_some(),
                    commands: true,
                    // The **form page**: it is in the strip while it is
                    // open.
                    form: self.pages().form,

                    // The **Hosts page** and the **Keybindings page** are
                    // in the strip while they are open.
                    hosts: self.hosts_page.is_some(),
                    keybindings: self.keybindings_page.is_some(),
                },
                self.active_tab,
                index,
            );
        }
        if self.focus == Focus::Commands {
            self.focus = Focus::Terminal;
        }
        self.request_redraw();
        true
    }

    /// The **Commands page**'s own state — the state line's `commands=`.
    ///
    /// *shown* when the page's tab is what is showing, and empty otherwise —
    /// the same shape the Settings page's `page=settings` has.
    pub fn commands_page_state(&self) -> &'static str {
        if self.commands_page_is_shown() {
            "shown"
        } else {
            ""
        }
    }

    /// The **Commands page**'s content — the rows, the summary and the
    /// selection.
    ///
    /// `None` when the page is not showing: a page that is not on screen has
    /// no content to draw, and the painter asks for it every frame.
    pub fn commands_page_model(&self) -> Option<CommandsPageModel> {
        if !self.commands_page_is_shown() {
            return None;
        }
        let page = self.commands_page.as_ref()?;
        let rows = page
            .rows()
            .iter()
            .map(|row| chrome::ListRow::new(vec![row.label(), row.detail()]))
            .collect();
        Some(CommandsPageModel {
            rows,
            summary: page.summary(),
            selected: page.selected_index(),
            region: page.region(),
            scroll: page.scroll(),
            empty: Some(crate::empty_states::empty_state(
                crate::empty_states::ListId::Commands,
            )),
        })
    }

    /// How many rows the Commands page's band holds.
    pub(super) fn commands_visible_lines(&self) -> usize {
        let Some(model) = self.commands_page_model() else {
            return 1;
        };
        self.commands_page_layout(&model).visible
    }

    /// The Commands page's layout for the window's current size, measured
    /// **once** per caller.
    ///
    /// The painter and the hit map read the **same** layout: a row drawn at one
    /// place and clicked at another is a row that does nothing.
    pub(super) fn commands_page_layout(&self, model: &CommandsPageModel) -> chrome::ListPageLayout {
        let l = chrome::layout(self.last_size, &self.chrome);
        let m = chrome::Measurer::new(&self.faces.ui, self.chrome.font_px);
        chrome::list_page_layout(
            l.terminal,
            &m,
            &self.chrome,
            !model.rows.is_empty(),
            // The page has **no foot**: its only answer is `Enter` on a row.
            &[],
            model.rows.len(),
            model.scroll,
        )
    }

    /// Brings the Commands page's **chosen** command on screen.
    pub(super) fn reveal_commands_row(&mut self) {
        let visible = self.commands_visible_lines();
        if let Some(page) = self.commands_page.as_mut() {
            page.reveal(visible);
        }
    }

    /// The **Commands page**'s keys — the page's own, and only its own.
    ///
    /// A page is not a keyboard trap — and the terminal behind a page is still
    /// running, so a person reading the history can type a command.
    pub fn commands_page_press(&mut self, key: emuterra_termcore::Key) -> bool {
        use crate::commands_page::CommandsKey;
        if !self.commands_page_is_shown() {
            return false;
        }
        let Some(region) = self.commands_page.as_ref().map(|page| page.region()) else {
            return false;
        };
        let effect = crate::commands_page::page_key(region, &key);
        match effect {
            // The key is **not** the page's: it goes on to the shell behind it.
            CommandsKey::Pass => false,
            CommandsKey::Up | CommandsKey::Down => {
                let step: isize = if effect == CommandsKey::Up { -1 } else { 1 };
                let moved = self
                    .commands_page
                    .as_mut()
                    .map(|page| page.move_selection(step))
                    .unwrap_or(false);
                if moved {
                    self.reveal_commands_row();
                }
                self.request_redraw();
                true
            }
            CommandsKey::First | CommandsKey::Last => {
                if let Some(page) = self.commands_page.as_mut() {
                    page.select_end(effect == CommandsKey::Last);
                }
                self.reveal_commands_row();
                self.request_redraw();
                true
            }
            CommandsKey::PageUp | CommandsKey::PageDown => {
                let visible = self.commands_visible_lines();
                let step: isize = if effect == CommandsKey::PageUp { -1 } else { 1 };
                if let Some(page) = self.commands_page.as_mut() {
                    page.scroll_by(step * visible.max(1) as isize);
                    page.clamp_scroll(visible);
                }
                self.request_redraw();
                true
            }
            CommandsKey::Activate => {
                self.commands_activate(region);
                true
            }
            CommandsKey::Leave => {
                // `Esc` gives the keyboard back to the terminal, and the page
                // **stays shown**: a page is a tab, and the tab behind it is
                // still running. The **rule** is the window's own, so every page answers `Esc` the same way.
                self.page_escape();
                true
            }
        }
    }

    // --- the shell-integration panel -----------------------

    /// Opens the **shell-integration** panel.
    ///
    /// The panel is the window's half of `emt shell-integration`: the
    /// status of every shell, the snippet for a **remote** host, and the diff
    /// of the change that *Install* or *Uninstall* would make. It writes the
    /// rc file through the **same** functions in `emuterra-session` the
    /// command does.
    ///
    /// The **home** and the **settings file** come from the caller when it
    /// handed them over, and from the operating system otherwise — the window
    /// owns no paths of its own.
    pub fn open_shell_integration_dialog(&mut self) -> bool {
        let env = match self.shell_env.clone() {
            Some(env) => env,
            None => {
                let home = self
                    .state_paths
                    .as_ref()
                    .and_then(|_| emuterra_sshconf::home_dir());
                let Some(home) = home else {
                    self.note = tr!("status.no-home-directory");
                    return false;
                };
                crate::shell_integration_dialog::ShellIntegrationEnv {
                    home,
                    settings_path: self
                        .host_source
                        .as_ref()
                        .and_then(|source| source.settings_path.clone()),
                }
            }
        };
        let panel = crate::shell_integration_dialog::ShellIntegrationPanel::new(env);
        let modal = panel.modal();
        self.shell_integration = Some(panel);
        self.open_modal(modal, crate::icons::dialog_icon("dialog.shell-integration"));
        true
    }

    /// Whether the **shell-integration** panel is the open one.
    pub(super) fn shell_integration_is_open(&self) -> bool {
        self.shell_integration.is_some()
    }

    /// The shell the panel is about — the **selected** row of its list.
    ///
    /// The list's own selection and not a copy of it: the panel is rebuilt
    /// around the shell that is chosen, and two copies of "which shell" would
    /// be two answers.
    pub(super) fn shell_integration_index(&self) -> Option<usize> {
        let modal = self.modal.as_ref()?;
        for row in modal.title_and_rows().1 {
            if let crate::modal::ModalRow::List {
                key,
                selected,
                items,
                ..
            } = row
            {
                if key == crate::shell_integration_dialog::SHELLS_KEY && !items.is_empty() {
                    return Some(*selected);
                }
            }
        }
        None
    }

    /// Rebuilds the panel when the **chosen shell** changed.
    ///
    /// The panel is rebuilt and not patched, because the diff and the snippet
    /// are **about** the shell: a panel whose diff was the previous shell's
    /// would be a panel that shows a change it is not going to make.
    pub(super) fn refresh_shell_integration(&mut self) {
        let Some(index) = self.shell_integration_index() else {
            return;
        };
        let changed = self
            .shell_integration
            .as_mut()
            .is_some_and(|panel| panel.select(index));
        if !changed {
            return;
        }
        let modal = self.shell_integration.as_ref().map(|panel| panel.modal());
        if let Some(modal) = modal {
            self.replace_modal(modal);
        }
    }

    /// What a **button** of the shell-integration panel does.
    ///
    /// *Copy* puts the **remote** snippet on the clipboard, *Install* writes
    /// the block and *Uninstall* removes it — and the panel **stays open** for
    /// all of them, because a person who installed the block wants to see the
    /// status change. *Close* goes away.
    pub(super) fn shell_integration_button(&mut self, button: &str) -> bool {
        match button {
            crate::shell_integration_dialog::COPY => {
                let Some(panel) = self.shell_integration.as_ref() else {
                    return false;
                };
                let snippet = panel.snippet();
                self.note = match self.clipboard.set_text(&snippet) {
                    Ok(()) => tr!("status.snippet-copied"),
                    Err(e) => tr!("status.clipboard-write-failed", "e" => &e.to_string()),
                };
                true
            }
            crate::shell_integration_dialog::INSTALL => {
                let outcome = self.shell_integration.as_mut().map(|panel| panel.install());
                self.shell_integration_outcome(outcome);
                true
            }
            crate::shell_integration_dialog::UNINSTALL => {
                let outcome = self
                    .shell_integration
                    .as_mut()
                    .map(|panel| panel.uninstall());
                self.shell_integration_outcome(outcome);
                true
            }
            crate::shell_integration_dialog::CLOSE => {
                self.close_modal();
                true
            }
            _ => false,
        }
    }

    /// What an **install** or an **uninstall** did — and the panel is rebuilt
    /// around the new state.
    pub(super) fn shell_integration_outcome(
        &mut self,
        outcome: Option<Result<String, crate::shell_integration_dialog::ShellIntegrationError>>,
    ) {
        match outcome {
            Some(Ok(message)) => {
                self.note = message;
                let modal = self.shell_integration.as_ref().map(|panel| panel.modal());
                if let Some(modal) = modal {
                    self.replace_modal(modal);
                }
            }
            Some(Err(why)) => {
                self.note = why.to_string();
            }
            None => {}
        }
    }

    /// What an **activation** of the panel's shell list does: the shell is
    /// chosen, and the panel is rebuilt around it.
    pub(super) fn shell_integration_activation(&mut self, index: usize) {
        let changed = self
            .shell_integration
            .as_mut()
            .is_some_and(|panel| panel.select(index));
        if !changed {
            return;
        }
        let modal = self.shell_integration.as_ref().map(|panel| panel.modal());
        if let Some(modal) = modal {
            self.replace_modal(modal);
        }
    }

    /// What an **activation** of the command list does: the view scrolls to
    /// that command's prompt.
    ///
    /// The **distance** is the number of rows below the prompt — the grid's own
    /// arithmetic, and not the panel's age: the age is measured against the
    /// pane's cursor (the newest line), and the view has to travel to the
    /// **bottom** of the pane's content to show the prompt at the bottom of the
    /// screen. The grid's clamp keeps the answer inside the history that
    /// exists, so a command that has been trimmed away moves the view as far
    /// back as the terminal can go.
    ///
    /// The **page stays shown**: the page is a tab, and the terminal behind it
    /// keeps running — the point of the jump is to see the command, and a page
    /// that hid the terminal would hide it just as well as a panel did. The
    /// page's own tab is still the one showing, and the strip says so.
    pub fn commands_activate(&mut self, _region: crate::commands_page::CommandsRegion) {
        let Some(index) = self
            .commands_page
            .as_ref()
            .and_then(|page| page.chosen_index())
        else {
            self.note = tr!("status.no-command-to-jump");
            self.request_redraw();
            return;
        };
        let Some(prompt) = self
            .commands_page
            .as_ref()
            .and_then(|page| page.rows().get(index))
            .map(|row| row.prompt)
        else {
            self.note = tr!("status.no-such-command");
            self.request_redraw();
            return;
        };
        if let Some(session) = self.active_session_mut() {
            let terminal = session.terminal_mut();
            let grid = terminal.grid();
            let total = grid.scrollback_len() + grid.rows() as usize;
            let row = prompt.0.saturating_sub(grid.first_line_id().0) as usize;
            let target = total.saturating_sub(row + 1).min(grid.scrollback_len());
            let delta = target as i64 - grid.viewport_top() as i64;
            terminal.scroll_by(delta);
        }
        self.note = tr!("status.jumped-to-command");
        self.request_redraw();
    }

    /// What an **activation** of the Commands page's row does: it jumps the
    /// view to that command's prompt.
    ///
    /// The **page** says what the row means and the **window** does it — the
    /// same division the Diagnostics page keeps.
    pub fn commands_activate_row(&mut self, index: usize) {
        if let Some(page) = self.commands_page.as_mut() {
            page.set_region(crate::commands_page::CommandsRegion::Rows);
            page.select(index);
        }
        self.commands_activate(crate::commands_page::CommandsRegion::Rows);
    }
}
impl TerminalApp {
    /// Opens the **SSH config diagnostics** as a **page**.
    ///
    /// The list is the **shared collection** — the one `emt validate`
    /// prints — so the window and the command cannot disagree about what is
    /// wrong with the config.
    ///
    /// The page is a **tab** and not a sheet: it is drawn in the band, and the
    /// terminal behind it keeps running (the same rule as the Settings page
    /// and the Files page).
    ///
    /// ## A toggle and not "open"
    ///
    /// For the reason [`Self::toggle_search`] is: the row that opened a thing
    /// must close it too, or a person has to find `Esc`.
    pub fn open_diagnostics_page(&mut self) -> bool {
        if self.diagnostics_page_is_shown() {
            self.close_diagnostics_tab();
            return false;
        }
        let Some(source) = self.host_source.as_ref() else {
            self.note = emuterra_session::tr!("diagnostics-page.no-config").to_string();
            return false;
        };
        let page = crate::diagnostics_page::DiagnosticsPage::from_path(&source.ssh_config)
            // The **renderer's** own sentence: the window's GPU surface
            // could not present, and the full sentence — with the driver's
            // detail — is kept here and not on the status strip.
            .with_renderer(crate::software::renderer_row_sentence(
                self.renderer_fallback.as_deref(),
                crate::software::gpu_adapter(),
            ));
        // The **pane behind** the page: the page's tab owns no session, and
        // the terminal behind it does — the pane the person was looking at
        // when the page opened.
        self.diagnostics_behind = self
            .active_pane_index()
            .and_then(|index| self.pane_id(index));
        self.diagnostics = Some(page);
        let Some(index) = self.diagnostics_tab_index() else {
            return false;
        };
        self.focus = Focus::Diagnostics;
        self.select_tab(index);
        self.request_redraw();
        true
    }

    /// The **Diagnostics page**'s tab index — where the page's tab is in the
    /// strip.
    ///
    /// The page is **after** the other pages, so opening
    /// it moves no session tab and no other page.
    pub fn diagnostics_tab_index(&self) -> Option<usize> {
        self.diagnostics.as_ref().map(|_| {
            usize::from(self.home_tab())
                + self.tabs.len()
                + usize::from(self.settings_tab)
                + usize::from(self.files_tab)
                + usize::from(self.help_tab)
        })
    }

    /// Whether the Diagnostics page's tab is the one showing — the question
    /// the painter, the hit map and the a11y tree all ask before they draw or
    /// name it.
    pub fn diagnostics_page_is_shown(&self) -> bool {
        self.diagnostics.is_some() && Some(self.active_tab) == self.diagnostics_tab_index()
    }

    /// Closes the Diagnostics page's **tab**.
    ///
    /// The findings go with the tab: they are a snapshot of the config, and a
    /// config that changed while the page was closed would be shown stale.
    pub fn close_diagnostics_tab(&mut self) -> bool {
        let Some(index) = self.diagnostics_tab_index() else {
            return false;
        };
        self.diagnostics = None;
        if self.active_tab == index {
            self.active_tab = crate::tabs::active_after_close(
                self.home_tab(),
                self.tabs.len(),
                crate::tabs::Pages {
                    settings: self.settings_tab,
                    files: self.files_tab,
                    help: self.help_tab,
                    diagnostics: true,
                    commands: false,
                    // The **form page**: it is in the strip while it is
                    // open.
                    form: self.pages().form,

                    // The **Hosts page** and the **Keybindings page** are
                    // in the strip while they are open.
                    hosts: self.hosts_page.is_some(),
                    keybindings: self.keybindings_page.is_some(),
                },
                self.active_tab,
                index,
            );
        }
        if self.focus == Focus::Diagnostics {
            self.focus = Focus::Terminal;
        }
        self.request_redraw();
        true
    }

    /// The **Diagnostics page**'s own state — the state line's
    /// `diagnostics=`.
    ///
    /// *shown* when the page's tab is what is showing, and empty otherwise —
    /// the same shape the Settings page's `page=settings` has.
    pub fn diagnostics_page_state(&self) -> &'static str {
        if self.diagnostics_page_is_shown() {
            "shown"
        } else {
            ""
        }
    }

    /// The **Diagnostics page** itself — the findings and the renderer's own
    /// sentence.
    ///
    /// The page's **content** is [`Self::diagnostics_page_model`] (what the
    /// painter draws); this is the page **as a value**, so a caller can read
    /// its rows and its own state without the window's drawing.
    pub fn diagnostics_page(&self) -> Option<&crate::diagnostics_page::DiagnosticsPage> {
        self.diagnostics.as_ref()
    }

    /// The **Diagnostics page**'s content — the rows, the summary and the
    /// selection.
    ///
    /// `None` when the page is not showing: a page that is not on screen has
    /// no content to draw, and the painter asks for it every frame.
    pub fn diagnostics_page_model(&self) -> Option<DiagnosticsPageModel> {
        if !self.diagnostics_page_is_shown() {
            return None;
        }
        let page = self.diagnostics.as_ref()?;
        let rows = page
            .rows()
            .into_iter()
            .map(|row| chrome::ListRow::new(vec![row.location, row.message]))
            .collect();
        Some(DiagnosticsPageModel {
            rows,
            findings: page.findings().len(),
            summary: page.summary(),
            selected: page.selected_index(),
            region: page.region(),
            scroll: page.scroll(),
            empty: Some(crate::empty_states::empty_state(
                crate::empty_states::ListId::Diagnostics,
            )),
        })
    }

    /// How many rows the Diagnostics page's band holds.
    pub(super) fn diagnostics_visible_lines(&self) -> usize {
        let Some(model) = self.diagnostics_page_model() else {
            return 1;
        };
        self.diagnostics_page_layout(&model).visible
    }

    /// The Diagnostics page's layout for the window's current size, measured
    /// **once** per caller.
    ///
    /// The painter and the hit map read the **same** layout: a row drawn at one
    /// place and clicked at another is a row that does nothing.
    pub(super) fn diagnostics_page_layout(
        &self,
        model: &DiagnosticsPageModel,
    ) -> chrome::ListPageLayout {
        let l = chrome::layout(self.last_size, &self.chrome);
        let m = chrome::Measurer::new(&self.faces.ui, self.chrome.font_px);
        chrome::list_page_layout_titled(
            l.terminal,
            &m,
            &self.chrome,
            true,
            !model.rows.is_empty(),
            &chrome::diagnostics_foot_labels(),
            model.rows.len(),
            model.scroll,
        )
    }

    /// Brings the Diagnostics page's **chosen** finding on screen.
    pub(super) fn reveal_diagnostics_row(&mut self) {
        let visible = self.diagnostics_visible_lines();
        if let Some(page) = self.diagnostics.as_mut() {
            page.reveal(visible);
        }
    }

    /// The **Diagnostics page**'s keys — the page's own, and only its own.
    ///
    /// A page is not a keyboard trap — and the terminal behind a page is still
    /// running, so a person reading the findings can type a command.
    pub fn diagnostics_page_press(&mut self, key: emuterra_termcore::Key) -> bool {
        use crate::diagnostics_page::DiagnosticsKey;
        if !self.diagnostics_page_is_shown() {
            return false;
        }
        let Some(region) = self.diagnostics.as_ref().map(|page| page.region()) else {
            return false;
        };
        let effect = crate::diagnostics_page::page_key(region, &key);
        match effect {
            // The key is **not** the page's: it goes on to the shell behind it.
            DiagnosticsKey::Pass => false,
            DiagnosticsKey::Up | DiagnosticsKey::Down => {
                let step: isize = if effect == DiagnosticsKey::Up { -1 } else { 1 };
                let moved = self
                    .diagnostics
                    .as_mut()
                    .map(|page| page.move_selection(step))
                    .unwrap_or(false);
                if moved {
                    self.reveal_diagnostics_row();
                }
                self.request_redraw();
                true
            }
            DiagnosticsKey::PageUp | DiagnosticsKey::PageDown => {
                let visible = self.diagnostics_visible_lines();
                let step: isize = if effect == DiagnosticsKey::PageUp {
                    -1
                } else {
                    1
                };
                if let Some(page) = self.diagnostics.as_mut() {
                    page.scroll_by(step * visible.max(1) as isize);
                    page.clamp_scroll(visible);
                }
                self.request_redraw();
                true
            }
            DiagnosticsKey::Next => {
                if let Some(page) = self.diagnostics.as_mut() {
                    // With no finding the foot is not drawn, so the keyboard
                    // stays on the rows instead of walking onto buttons
                    // nobody can see.
                    if !page.findings().is_empty() {
                        let next = page.region().next();
                        page.set_region(next);
                    }
                }
                self.request_redraw();
                true
            }
            DiagnosticsKey::Previous => {
                if let Some(page) = self.diagnostics.as_mut() {
                    // With no finding the foot is not drawn, so the keyboard
                    // stays on the rows instead of walking onto buttons
                    // nobody can see.
                    if !page.findings().is_empty() {
                        let previous = page.region().previous();
                        page.set_region(previous);
                    }
                }
                self.request_redraw();
                true
            }
            DiagnosticsKey::Activate => {
                match region {
                    // The **rows**: `Enter` opens the chosen finding's file.
                    crate::diagnostics_page::DiagnosticsRegion::Rows => {
                        self.diagnostics_open();
                    }
                    // The **foot's** buttons: *Open* and *Copy location*.
                    crate::diagnostics_page::DiagnosticsRegion::Open => {
                        self.diagnostics_open();
                    }
                    crate::diagnostics_page::DiagnosticsRegion::Copy => {
                        self.diagnostics_copy();
                    }
                }
                self.request_redraw();
                true
            }
            DiagnosticsKey::Leave => {
                // `Esc` gives the keyboard back to the terminal, and the page
                // **stays shown**: a page is a tab, and the tab behind it is
                // still running. The **rule** is the window's own, so every page answers `Esc` the same way.
                self.page_escape();
                true
            }
        }
    }

    /// What an **activation** of the Diagnostics page's row does: it opens the
    /// file.
    ///
    /// The **file** and not the line: the platform's opener takes a path, and
    /// an editor-specific `+line` argument is not guessed. *Copy location* is
    /// how the line is carried to an editor that takes one.
    ///
    /// The page **stays shown**: a person who opened a file usually wants to
    /// look at the next problem as well.
    pub fn diagnostics_activate(&mut self, index: usize) {
        let sentence = match self.diagnostics.as_ref() {
            Some(page) => match page.open_at(index, self.file_opener.as_ref()) {
                Ok(()) => crate::diagnostics_page::outcome_sentence(
                    &crate::diagnostics_page::DiagnosticsOutcome::Open(index),
                    page.findings(),
                ),
                Err(reason) => reason.to_string(),
            },
            None => return,
        };
        self.note = sentence;
        self.request_redraw();
    }

    /// Opens the **chosen** finding's file — the *Open* button, and `Enter` on
    /// a row.
    ///
    /// The page stays shown: opening a file is something a person does
    /// **before** they look at the next problem.
    pub fn diagnostics_open(&mut self) -> bool {
        let Some(index) = self.diagnostics.as_ref().and_then(|p| p.chosen_index()) else {
            self.note = emuterra_session::tr!("diagnostics-page.nothing-to-open").to_string();
            self.request_redraw();
            return true;
        };
        self.diagnostics_activate(index);
        true
    }

    /// Puts the **chosen** finding's `file:line` on the clipboard — the
    /// *Copy location* button.
    ///
    /// The **location** and not the sentence: the sentence is for a person and
    /// the location is for an editor.
    pub fn diagnostics_copy(&mut self) -> bool {
        let location = self
            .diagnostics
            .as_ref()
            .and_then(|page| page.chosen_location());
        let message = match location {
            Some(location) => match self.clipboard.set_text(&location) {
                Ok(()) => emuterra_session::tr!("diagnostics-page.copied", "location" => &location),
                Err(e) => emuterra_session::tr!(
                    "status.clipboard-write-failed",
                    "e" => &e.to_string()
                ),
            },
            None => emuterra_session::tr!("diagnostics-page.nothing-to-copy").to_string(),
        };
        self.note = message;
        self.request_redraw();
        true
    }
}
impl TerminalApp {
    /// Whether a page covers the terminal band, so that **nothing** of the terminal grid is
    /// painted (the shell behind it keeps running).
    pub fn grid_hidden_by_page(&self) -> bool {
        self.page_behind().is_some() || self.settings_page_is_shown()
    }

    /// The **pane behind** the page that is showing.
    ///
    /// ## Why one answer and not one per page
    ///
    /// Every page that owns **no session** leaves the terminal behind it
    /// running, and the shell behind it takes the keys the page does not want.
    /// The page's tab is in the strip **after** the session tabs, so the
    /// ordinary path — *the focused pane of the active session tab* — cannot
    /// answer while a page is showing: the active tab is the page's, and a
    /// page has no pane.
    ///
    /// So each page remembers **the pane it was opened over**, and this
    /// function answers for the page that is **showing**. One question, one
    /// place — and a page that is added to this list is a page that does not
    /// trap the keyboard.
    ///
    /// The pages are asked in the strip's **order**, so the answer is the same
    /// whichever of two open pages is showing: only the showing one answers.
    pub(super) fn page_behind(&self) -> Option<crate::pane_tree::PaneId> {
        if self.settings_page_is_shown() {
            return self.settings_behind;
        }
        if self.files_page_is_shown() {
            return self.files_behind;
        }
        if self.help_page_is_shown() {
            return self.help_behind;
        }
        if self.diagnostics_page_is_shown() {
            return self.diagnostics_behind;
        }
        if self.commands_page_is_shown() {
            return self.commands_behind;
        }
        // The **form page**: the sixth page, and the same rule — the pane
        // behind it keeps running.
        if self.form_page_is_shown() {
            return self.form_behind;
        }
        // The **Hosts page**: the same rule — the pane behind it keeps
        // running.
        if self.hosts_page_is_shown() {
            return self.hosts_behind;
        }
        // The **Keybindings page**: the same rule.
        if self.keybindings_page_is_shown() {
            return self.keybindings_behind;
        }
        None
    }

    /// The **pane behind** the page that is showing, as the window's **index**
    /// into its panes.
    ///
    /// `None` when no page is showing, or when the pane the page was opened
    /// over has gone (a tab closed while the page was open) — and then the
    /// ordinary path answers again.
    pub fn page_behind_pane(&self) -> Option<usize> {
        let id = self.page_behind()?;
        self.pane_index_of(id)
    }

    /// The page's **`Esc`** rule — **one rule for every page**.
    ///
    /// A modal's `Esc` cancels; a page has nothing to cancel. So `Esc` gives the
    /// keyboard **back to the terminal**, and the page **stays shown**: the page
    /// is a tab, and the tab behind it is still running.
    ///
    /// ## Why one function and not one line per page
    ///
    /// Because the rule is the rule. A page that grew its own way of answering
    /// `Esc` would be a page where `Esc` closes the page out from under the
    /// person — the one thing this rule exists to prevent. Every page's **last**
    /// `Esc` step is this line.
    ///
    /// The pages that have a **focused control** leave it first — the search's
    /// caret, the row being edited — and that step is the page's own.
    pub fn page_escape(&mut self) -> bool {
        self.focus = Focus::Terminal;
        self.request_redraw();
        true
    }

    /// Closes the **page** that is showing — **one rule for every page**.
    ///
    /// The page's own `✕` and the page's own **tab** are the same thing: closing either closes the page, and the
    /// terminal's tab is **untouched** — a page owns no session, so there is no
    /// session to close.
    ///
    /// ## Why one door and not one per page
    ///
    /// Because the answer is the same for every page, and five copies of it
    /// are five places where the rule can rot. The pages are asked in the
    /// strip's **order**, so the answer does not depend on which of two open
    /// pages is showing: only the showing one answers.
    pub fn close_shown_page(&mut self) -> bool {
        if self.settings_page_is_shown() {
            return self.close_settings_tab();
        }
        if self.files_page_is_shown() {
            return self.close_files_tab();
        }
        if self.help_page_is_shown() {
            return self.close_help_tab();
        }
        if self.diagnostics_page_is_shown() {
            return self.close_diagnostics_tab();
        }
        if self.commands_page_is_shown() {
            return self.close_commands_tab();
        }
        // The **form page**: the ten purposes that are not questions and
        // became pages.
        if self.form_page_is_shown() {
            return self.close_form_page();
        }
        false
    }
}
impl TerminalApp {
    /// Hands the Home tab the steps resolved by the caller.
    pub fn with_onboarding(mut self, steps: Vec<crate::onboarding::OnboardingStep>) -> Self {
        self.onboarding = crate::onboarding::Onboarding::from_steps(steps);
        self
    }

    /// The first-run steps the Home tab is showing.
    pub fn onboarding_steps(&self) -> &[crate::onboarding::OnboardingStep] {
        self.onboarding.steps()
    }

    /// Opens the panel a first-run step names.
    ///
    /// ## One function for the three steps
    ///
    /// Because "which panel does this step open" is **one** question with three
    /// answers, and a table is where a question with three answers belongs. A
    /// step that named a panel the window does not have would say so rather than
    /// do nothing — the same rule [`crate::chrome::ChromeAction::NotBuilt`] holds
    /// for the toolbar.
    pub fn open_onboarding_step(&mut self, index: usize) -> bool {
        let Some(action) = crate::onboarding::ONBOARDING_STEPS
            .get(index)
            .map(|step| step.action)
        else {
            self.note = tr!("status.no-first-run-step", "index" => &index.to_string());
            return false;
        };
        let Some(step) = self
            .onboarding
            .steps()
            .iter()
            .find(|step| step.action == action)
            .copied()
        else {
            self.note = tr!("status.no-first-run-step", "index" => &index.to_string());
            return false;
        };
        match step.action {
            crate::onboarding::OnboardingAction::ImportHosts => self.open_hosts_page(),
            crate::onboarding::OnboardingAction::Connect => self.open_connect_dialog(),
            crate::onboarding::OnboardingAction::FindFiles => {
                self.show_side_tab(crate::chrome::SideTab::Sftp);
                if !self.sftp_follow_active() {
                    self.open_sftp_pane();
                }
                self.request_redraw();
                true
            }
        }
    }

    /// Marks one step done or skipped and persists that choice.
    pub fn finish_onboarding_step(&mut self, index: usize) -> bool {
        let Some(action) = crate::onboarding::ONBOARDING_STEPS
            .get(index)
            .map(|step| step.action)
        else {
            return false;
        };
        let Some((pending_index, step)) = self
            .onboarding
            .steps()
            .iter()
            .copied()
            .enumerate()
            .find(|(_, step)| step.action == action)
        else {
            return false;
        };
        let started = self.persist(crate::onboarding::STARTED_KEY, "true");
        let written = started && self.persist(step.state_key, "true");
        self.onboarding.complete(pending_index);
        self.note = if written {
            tr!("status.first-run-step-saved")
        } else {
            tr!("status.first-run-step-not-saved")
        };
        self.request_redraw();
        written
    }

    /// Hides the first-run strip on future launches.
    pub fn finish_onboarding(&mut self) -> bool {
        let started = self.persist(crate::onboarding::STARTED_KEY, "true");
        let written = started && self.persist(crate::onboarding::DO_NOT_SHOW_KEY, "true");
        self.onboarding.hide();
        self.note = if written {
            tr!("status.first-run-hidden")
        } else {
            tr!("status.first-run-hide-not-saved")
        };
        self.request_redraw();
        written
    }

    /// Reopens the remaining guidance from Help without changing saved choices.
    pub fn show_onboarding(&mut self) {
        self.onboarding
            .replace(crate::onboarding::ONBOARDING_STEPS.to_vec());
        if self.home_tab() {
            self.select_tab(0);
        }
        self.request_redraw();
    }
}
impl TerminalApp {
    /// Whether the **page** that has the keyboard is the tab showing.
    ///
    /// The one answer for every page: the Settings page, the Help page, the
    /// Diagnostics page, the Commands page and the form page each say
    /// whether their own tab is the one showing, and this is the one place
    /// that asks.
    pub(super) fn the_focused_page_is_showing(&self) -> bool {
        match self.focus {
            Focus::Settings => self.settings_page_is_shown(),
            Focus::Help => self.help_page_is_shown(),
            Focus::Diagnostics => self.diagnostics_page_is_shown(),
            Focus::Commands => self.commands_page_is_shown(),
            Focus::Form => self.form_page_is_shown(),
            Focus::Hosts => self.hosts_page_is_shown(),
            Focus::Keybindings => self.keybindings_page_is_shown(),
            _ => true,
        }
    }
}
