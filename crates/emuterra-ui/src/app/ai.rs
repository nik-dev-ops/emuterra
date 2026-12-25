use super::*;

impl TerminalApp {
    /// Opens the read-only **AI agent activity** panel: the last 200 MCP
    /// tool calls of this window, newest first.
    pub fn open_mcp_activity(&mut self) -> bool {
        let modal = self.mcp_activity.modal();
        self.open_modal(modal, crate::icons::IconId("ai"));
        true
    }

    /// Opens the **AI palette** — the panel with the design's seven actions.
    ///
    /// ## With `ai.enabled = false` the palette is **not built**
    ///
    /// The window says why and opens nothing — the same rule the context
    /// menu's *Ask AI…* row follows. A row that is drawn and does nothing is
    /// a row that lies.
    ///
    /// ## Nothing is sent
    ///
    /// Opening the palette writes **zero** bytes into any session, and the
    /// palette is a **choice**: the model call is the AI crate's, and this
    /// crate does not depend on it (see [`crate::ai_panel`]'s module
    /// comment).
    ///
    /// This is the **chord's** door (`ai.palette_key`): it opens the palette
    /// with no context. The context menu's row opens the same panel through
    /// [`Self::open_ai_palette_for_selection`], which hands it the selection.
    pub fn open_ai_palette(&mut self) -> bool {
        if !self.ai_is_enabled() {
            self.note = crate::ai_palette::disabled_note();
            return false;
        }
        self.open_ai_palette_over(None)
    }

    /// Opens the **AI palette over the selection** — the context menu's *Ask
    /// AI…* row.
    ///
    /// ## The context is the selection's own text
    ///
    /// [`emuterra_termcore::selection::Selection::text`] is the one builder of
    /// a selection's text in the window, so the assistant's context is exactly
    /// what a *Copy* would put on the clipboard: a wrapped line comes out as
    /// one line, trailing blanks are dropped and a wide character appears
    /// once. The second string builder this row could have had is the defect
    /// the selection model exists to prevent.
    ///
    /// ## With no selection the row **says so** and opens nothing
    ///
    /// An empty or invalid selection is a palette with an empty context, and a
    /// palette that draws seven actions over nothing looks like a feature that
    /// works and does not. The three cases have three sentences: nothing is
    /// selected, the selection is no longer valid (its rows were re-laid or
    /// trimmed), and the selection carries no text.
    ///
    /// ## Nothing is sent
    ///
    /// As the chord's door: opening the palette writes **zero** bytes into a
    /// session, and the selection is held by the window.
    pub fn open_ai_palette_for_selection(&mut self) -> bool {
        if !self.ai_is_enabled() {
            self.note = crate::ai_palette::disabled_note();
            return false;
        }
        if self.selection.is_none() {
            self.note = crate::ai_palette::no_selection_note();
            return false;
        }
        let Some(selection) = self.selection() else {
            self.note = crate::ai_palette::invalid_selection_note();
            return false;
        };
        let Some(pane) = self.selection_pane_index() else {
            self.note = crate::ai_palette::no_selection_note();
            return false;
        };
        // The text is built in its own scope: the panes are borrowed while it
        // is built, and the palette is opened after the borrow is over.
        let text = match self.panes.get(pane) {
            Some(p) => selection.text(p.session.terminal().grid()),
            None => {
                self.note = crate::ai_palette::no_selection_note();
                return false;
            }
        };
        if text.is_empty() {
            self.note = crate::ai_palette::empty_selection_note();
            return false;
        }
        self.open_ai_palette_over(Some(text))
    }

    /// The one door that opens the palette: the context and the panel itself.
    ///
    /// The **enabled** check is each public door's own, so the reason a row
    /// says is the reason that came first: a turned-off assistant is turned
    /// off before a selection is looked for.
    pub(super) fn open_ai_palette_over(&mut self, context: Option<String>) -> bool {
        self.pending_ai_context = context;
        self.open_modal(
            crate::ai_palette::modal(),
            crate::icons::dialog_icon("dialog.ai-palette"),
        );
        true
    }

    /// Opens the **command palette**: a search field over actions and destinations.
    pub fn open_command_palette(&mut self) -> bool {
        let state = crate::command_palette::State::new(self.command_palette_entries());
        let modal = state.modal();
        self.open_modal(modal, crate::icons::dialog_icon("dialog.command-palette"));
        self.command_palette = Some(state);
        true
    }

    /// Whether the command palette is the open panel.
    pub fn command_palette_is_open(&self) -> bool {
        self.command_palette.is_some() && self.modal.is_some()
    }

    /// Re-filters the palette's list after a key changed the search field.
    pub(super) fn refresh_command_palette(&mut self) {
        let Some(state) = self.command_palette.as_mut() else {
            return;
        };
        let Some(modal) = self.modal.as_mut() else {
            return;
        };
        let query = match modal.rows.first() {
            Some(crate::modal::ModalRow::Input { field, .. }) => field.value().to_string(),
            _ => return,
        };
        if query == state.query {
            return;
        }
        state.shown = crate::command_palette::filter(&state.all, &query);
        state.query = query;
        let fresh = state.items();
        if let Some(crate::modal::ModalRow::List {
            items,
            selected,
            scroll,
            ..
        }) = modal.rows.get_mut(1)
        {
            *items = fresh;
            *selected = 0;
            *scroll = 0;
        }
        self.request_redraw();
    }

    /// Runs the palette's entry at list index `index` and closes the palette.
    pub(super) fn command_palette_run(&mut self, index: usize) {
        let Some(entry) = self
            .command_palette
            .as_ref()
            .and_then(|s| s.entry_at(index))
            .cloned()
        else {
            return;
        };
        self.close_modal();
        match entry.target {
            crate::command_palette::Target::Action(action) => {
                self.run_chrome_action_value(&entry.label, action);
            }
            crate::command_palette::Target::Host(alias)
            | crate::command_palette::Target::Recent(alias) => {
                if let Err(why) = self.open_host_by_name(&alias) {
                    self.note = why;
                }
            }
            crate::command_palette::Target::Tab(index) => {
                self.select_tab(index);
            }
            crate::command_palette::Target::Pane(index) => {
                self.focus_pane(index);
            }
            crate::command_palette::Target::Setting(key) => {
                if self.show_settings_page() && self.open_settings_hit(key) {
                    self.settings_page.focus = crate::settings_page::PageFocus::Rows;
                    self.settings_page.nav_focused = false;
                }
            }
        }
    }

    fn command_palette_entries(&self) -> Vec<crate::command_palette::Entry> {
        use crate::command_palette::{Entry, Target};
        let mut entries = crate::command_palette::action_entries(&self.bindings);
        let mut add =
            |label: String, english: String, kind_label: String, detail: String, target| {
                entries.push(Entry {
                    label,
                    english,
                    chord: None,
                    kind_label,
                    detail,
                    target,
                });
            };

        for host in &self.host_facts {
            add(
                host.alias.clone(),
                host.alias.clone(),
                tr!("command-palette.kind-host"),
                format!("{} · {} · {}", host.group, host.hostname, host.user),
                Target::Host(host.alias.clone()),
            );
        }

        for (session_index, tab) in self.tabs.iter().enumerate() {
            let title = self
                .panes
                .iter()
                .find(|pane| pane.id == tab.focused)
                .map(|pane| pane.tab.title.clone())
                .unwrap_or_else(|| tr!("pane.local"));
            let index = crate::tabs::tab_of_session(self.home_tab(), session_index);
            add(
                title.clone(),
                title.clone(),
                tr!("command-palette.kind-tab"),
                tr!("command-palette.tab-number", "n" => &(session_index + 1).to_string()),
                Target::Tab(index),
            );
            for pane_id in tab.tree.leaves_in_reading_order(self.terminal_band()) {
                let Some(pane_index) = self.panes.iter().position(|pane| pane.id == pane_id) else {
                    continue;
                };
                let Some(pane) = self.panes.get(pane_index) else {
                    continue;
                };
                add(
                    pane.tab.title.clone(),
                    pane.tab.title.clone(),
                    tr!("command-palette.kind-pane"),
                    title.clone(),
                    Target::Pane(pane_index),
                );
            }
        }

        for section in emuterra_session::sections::SECTIONS {
            for group in self.settings_page.rows(section, &self.settings) {
                for row in group.rows {
                    let english_label = emuterra_session::i18n::english_text(
                        &crate::setting_labels::catalogue_key(row.key),
                    )
                    .unwrap_or_else(|| row.label.clone());
                    add(
                        row.label.clone(),
                        format!("{} {} {}", english_label, row.key, row.doc.unwrap_or("")),
                        tr!("command-palette.kind-setting"),
                        format!(
                            "{} · {}",
                            crate::settings_page::category_title(section),
                            row.value()
                        ),
                        Target::Setting(row.key),
                    );
                }
            }
        }

        let mut recent = std::collections::BTreeSet::new();
        for closed in self.closed_tabs.iter() {
            for target in closed.targets.iter().flatten() {
                if recent.insert(target.name.clone()) {
                    add(
                        target.name.clone(),
                        target.name.clone(),
                        tr!("command-palette.kind-recent"),
                        String::new(),
                        Target::Recent(target.name.clone()),
                    );
                }
            }
        }
        entries
    }

    /// The **context** the palette was opened over, if any.
    ///
    /// `None` when the palette was opened by the chord, and the selection's
    /// text when it was opened by the context menu's row. It is the fact the
    /// model call will be given; this build holds it and sends nothing.
    pub fn ai_palette_context(&self) -> Option<&str> {
        self.pending_ai_context.as_deref()
    }

    /// Whether the **AI** is turned on in the settings.
    ///
    /// The one reader of `ai.enabled` in the window, and the settings are
    /// the window's own copy.
    pub fn ai_is_enabled(&self) -> bool {
        self.settings.get_bool("ai.enabled").unwrap_or(true)
    }

    /// The **action** the person chose in the palette, if one was chosen.
    ///
    /// The choice is a fact the window holds; the panel is a drawing of it.
    pub fn ai_palette_choice(&self) -> Option<crate::ai_palette::Action> {
        self.pending_ai_action
    }

    /// Installs the **provider** that answers the palette's action.
    ///
    /// The window makes no network call of its own: the client, the profile,
    /// the key and the provider are the caller's, and this is where a caller
    /// — the product's binary, or a test's fake — hands them over. The call
    /// itself runs on a worker, so a slow endpoint never stops the frame.
    pub fn set_ai_provider(&mut self, provider: crate::ai_request::Provider) {
        self.ai_provider = Some(provider);
    }

    /// [`Self::set_ai_provider`], as a builder — the shape every other handover
    /// in `main.rs` uses.
    pub fn with_ai_provider(mut self, provider: crate::ai_request::Provider) -> Self {
        self.set_ai_provider(provider);
        self
    }

    /// Installs the **auditor** that hears about the suggestion panel's
    /// decisions.
    ///
    /// Beside the provider seam and for the same reason: the window
    /// **reports** the decision and the AI side **writes the line**. The
    /// window never writes the log itself — it does not know the path, and
    /// it does not depend on the crate that does.
    pub fn set_ai_auditor(&mut self, auditor: crate::ai_audit::Auditor) {
        self.ai_auditor = Some(auditor);
    }

    /// [`Self::set_ai_auditor`], as a builder — the shape every other handover
    /// in `main.rs` uses.
    pub fn with_ai_auditor(mut self, auditor: crate::ai_audit::Auditor) -> Self {
        self.set_ai_auditor(auditor);
        self
    }

    /// Whether an **auditor** is installed.
    pub fn has_ai_auditor(&self) -> bool {
        self.ai_auditor.is_some()
    }

    /// **Reports** the suggestion panel's decision to the auditor.
    ///
    /// ## Why this is the one place the decision leaves the window
    ///
    /// Because there are **three** decisions and they happen in three
    /// places — *Run here* and *Reject* in [`Self::ai_panel_button`], and the
    /// panel that is **closed without an answer** in [`Self::close_modal`] —
    /// and a decision that is reported from two places is a decision that is
    /// written twice. The report carries **facts and no content**: the
    /// palette's action, the decision, the **byte count** of the suggestion
    /// and the **session** it was opened over. The command itself never
    /// leaves the window (see [`crate::ai_audit`]).
    ///
    /// ## The session is the **origin's**, not the focused pane's
    ///
    /// Because the line says which session the decision was about, and the
    /// decision is about the session the **request** was made for. A focus that
    /// changed while the model was answering must not move the line to
    /// another session.
    pub(super) fn audit_ai_decision(
        &mut self,
        outcome: crate::ai_audit::Outcome,
        bytes: usize,
        origin: Option<crate::ai_panel::Origin>,
    ) {
        let Some(auditor) = self.ai_auditor.clone() else {
            return;
        };
        let Some(action) = self.pending_ai_action else {
            return;
        };
        let session = origin
            .map(|origin| origin.session)
            .or_else(|| self.active_pane().map(|pane| pane.id.0));
        auditor(crate::ai_audit::Facts {
            action: action.slug().to_string(),
            outcome,
            bytes,
            session,
        });
    }

    /// Whether a **provider** is installed — the palette's own question.
    pub fn has_ai_provider(&self) -> bool {
        self.ai_provider.is_some()
    }

    /// What an **activation** of the palette's list does: the action is
    /// chosen, and the model is asked.
    ///
    /// ## Nothing is typed, and nothing is sent by the window itself
    ///
    /// The window writes **zero** bytes into the session: the request is text
    /// and the answer opens the suggestion panel, where *Run here* is the only
    /// door to the session. A provider that is not installed is a
    /// **sentence**, not a silence: an action that answers nothing and says
    /// nothing looks broken.
    pub(super) fn ai_palette_activation(&mut self, index: usize) {
        let Some(action) = crate::ai_palette::Action::from_index(index) else {
            self.close_modal();
            self.note = crate::ai_palette::no_action_note();
            return;
        };
        self.pending_ai_action = Some(action);
        let Some(provider) = self.ai_provider.clone() else {
            // The palette is **replaced** by the reason and a button to
            // the page that fixes it — a palette that just closed looked broken.
            self.note = crate::ai_palette::no_provider_note();
            self.replace_modal(crate::ai_palette::no_profile_modal());
            self.request_redraw();
            return;
        };
        self.close_modal();
        // The **host** the request is about, kept for the answer: the
        // provider's failure is said with the session it was asked about.
        self.ai_subject = self
            .active_pane_index()
            .map(|pane| self.queue_identity(pane).0)
            .filter(|alias| !alias.is_empty());
        // The **origin** of the request — the session and the pane it is made
        // for — recorded **now**, while the pane it was made for is still the
        // one the person asked in. The answer reads it back when it arrives,
        // so a focus that changed in between cannot redirect the command.
        let id = self.next_ai_request_id;
        self.next_ai_request_id += 1;
        if let Some(pane) = self.active_pane() {
            self.ai_requests.insert(
                id,
                crate::ai_panel::Origin {
                    session: pane.id.0,
                    pane: pane.id,
                },
            );
        }
        let request = self.ai_request_for(action);
        // The worker owns a clone of the provider: the window is not `Send`
        // and must not be touched from another thread (the shape
        // [`crate::ai_panel::ask_on_a_worker`] documents).
        let answers = crate::ai_panel::ask_on_a_worker(move || provider(request));
        self.ai_answer = Some((id, answers));
        self.note = crate::ai_palette::asking_note(action);
        self.request_redraw();
    }

    /// The request the window gathers for one action.
    ///
    /// ## What it carries, and what it does not
    ///
    /// The **selection** the context menu opened the palette over, the **last
    /// command** the shell marks recorded, and the last
    /// `ai.context_lines_default` rows of the pane — the three inputs of
    /// `emuterra_ai::Context::build`. The window does not build the context,
    /// redact it or send it: those are the provider's, so «what leaves the
    /// machine» stays one function with one test.
    ///
    /// ## Why the lines are bounded here as well
    ///
    /// Because a million-line scrollback must not be copied into a worker's
    /// closure to be cut afterwards. The bound is the schema's own key (the
    /// window reads no new default), and the provider applies the same bound
    /// again when it builds the context — the two reads are of **one** key.
    pub(super) fn ai_request_for(
        &mut self,
        action: crate::ai_palette::Action,
    ) -> crate::ai_request::Request {
        let wanted = self
            .settings
            .int_or_default("ai.context_lines_default")
            .max(0) as usize;
        let Some(pane) = self.active_pane() else {
            return crate::ai_request::Request {
                action,
                selection: self.pending_ai_context.clone(),
                last_command: None,
                lines: Vec::new(),
            };
        };
        let grid = pane.session.terminal().grid();
        let total = grid.scrollback_len() + grid.rows() as usize;
        let mut lines = Vec::with_capacity(wanted.min(total));
        if wanted > 0 && total > 0 {
            let first = total.saturating_sub(wanted);
            let cols = grid.cols() as usize;
            grid.for_each_row_rev(first, total - 1, |_, line| {
                lines.push(line.text(cols));
            });
        }
        // The walk is newest first, and `Context::build` reads the **last** of
        // the slice — so the newest lines must be last here.
        lines.reverse();
        crate::ai_request::Request {
            action,
            selection: self.pending_ai_context.clone(),
            last_command: last_command_text(grid),
            lines,
        }
    }

    /// Reads the **worker's answer**, once a frame.
    ///
    /// This is the only place the channel is read, and it never waits: the
    /// window draws while the endpoint answers. A suggestion opens the panel
    /// (**nothing** is typed); a failure is a sentence on the status strip —
    /// never an empty command (the panel's own rule).
    pub fn poll_ai_answer(&mut self) -> bool {
        // The channel is **taken** for the poll and put back when it is empty:
        // the answer is read on the window's thread and the window's own
        // state is written in the same breath, so the two cannot be borrowed
        // at once.
        let Some((id, answers)) = self.ai_answer.take() else {
            return false;
        };
        match answers.try_recv() {
            None => {
                self.ai_answer = Some((id, answers));
                false
            }
            Some(crate::ai_panel::Answer::Suggestion(mut suggestion)) => {
                // The **origin** is given back to the answer: the window
                // recorded it when the request went out, and the panel's
                // *Run here* and the audit line read it from here — never the
                // focused pane.
                if let Some(origin) = self.ai_requests.remove(&id) {
                    suggestion = suggestion.with_origin(origin);
                }
                self.open_ai_suggestion(suggestion);
                true
            }
            Some(crate::ai_panel::Answer::Failed(reason)) => {
                self.ai_requests.remove(&id);
                // The **details** keep the provider's reason: the strip is one line, and the next message
                // takes it away. The **host** the request was about rides
                // with it, because the request was gathered from that
                // session's own context.
                let subject = self.ai_subject.clone();
                if reason == crate::ai_request::NO_PROFILE {
                    self.say_failure(crate::status_details::StatusEvent::new(
                        crate::status_details::StatusEventKind::Assistant,
                        subject,
                        tr!("ai-palette.no-profile"),
                    ));
                    self.open_modal(
                        crate::ai_palette::no_profile_modal(),
                        crate::icons::dialog_icon("dialog.ai-no-profile"),
                    );
                } else {
                    self.say_failure(crate::status_details::StatusEvent::new(
                        crate::status_details::StatusEventKind::Assistant,
                        subject,
                        reason,
                    ));
                }
                true
            }
        }
    }

    /// Opens the **AI suggestion panel** for a model's answer.
    ///
    /// The suggestion is kept by the window and the panel is a drawing of it —
    /// the same division [`Self::open_paste_dialog`] makes, and for the same
    /// reason: the panel's rows can be read, copied or shown, and the text that
    /// will be **typed** is one fact with one owner.
    ///
    /// Opening the panel sends the session **nothing**: the bytes are written
    /// only by [`Self::ai_panel_button`] and only for *Run here*.
    pub fn open_ai_suggestion(&mut self, suggestion: crate::ai_panel::Suggestion) {
        let panel = crate::ai_panel::modal(&suggestion);
        self.pending_suggestion = Some(suggestion);
        self.open_modal(panel, crate::icons::dialog_icon("dialog.ai-suggestion"));
    }

    /// Whether the **AI suggestion panel** is open.
    ///
    /// The answer is the window's own field and not the panel's title: the
    /// panel is rebuilt as a form by *Edit…*, and a title is text a translator
    /// may change.
    pub fn ai_panel_is_open(&self) -> bool {
        self.pending_suggestion.is_some()
    }

    /// The window's half of the suggestion panel: a button was pressed.
    ///
    /// * **Run here** types the text into the current session as keyboard
    ///   input — the command and **nothing else**, byte for byte. The person's
    ///   own `Enter` is what runs it, which is why the note says so.
    /// * **Copy** puts the same bytes on the clipboard.
    /// * **Edit…** rebuilds the panel as a form with the command in a field;
    ///   the panel stays open, and *Run here* from there types what the person
    ///   typed.
    /// * **Reject** closes the panel and sends nothing. It is the panel's
    ///   default button, so this is also what a stray `Enter` answers.
    ///
    /// The suggestion is **taken** before the panel closes, because
    /// [`Self::close_modal`] drops it — a value read after the close would be
    /// the empty string, the defect the paste panel's own note describes.
    pub fn ai_panel_button(&mut self, button: &str, values: Vec<(String, String)>) {
        use crate::ai_panel::{Suggestion, COMMAND_KEY, COPY, EDIT, REJECT, RUN_HERE};
        let Some(suggestion) = self.pending_suggestion.take() else {
            return;
        };
        // The edit panel's field is the command the person changed; the panel
        // itself has no field, so the model's own bytes are the fallback.
        let command = values
            .iter()
            .find(|(key, _)| key == COMMAND_KEY)
            .map(|(_, value)| value.clone())
            .unwrap_or_else(|| suggestion.command.clone());
        match button {
            RUN_HERE => {
                // The command goes to the **origin's** pane — the session the
                // request was made for — and to the focused pane only when
                // there is no origin at all (a suggestion the window opened
                // itself). A focus that changed while the model was answering
                // must not move the command to another session.
                let target = match suggestion.origin {
                    Some(origin) => match self.pane_index_of(origin.pane) {
                        Some(index) => Some(index),
                        None => {
                            // The session the request was made for is **gone**:
                            // there is nowhere the command may be typed, so it
                            // is refused and the window says why.
                            self.audit_ai_decision(
                                crate::ai_audit::Outcome::Refused,
                                command.len(),
                                suggestion.origin,
                            );
                            self.close_modal();
                            self.note = tr!(crate::ai_panel::ORIGIN_GONE_KEY);
                            return;
                        }
                    },
                    None => None,
                };
                // The decision is reported **before** the command is typed:
                // the record says what was decided, and the typing is the
                // action the decision allows.
                self.audit_ai_decision(
                    crate::ai_audit::Outcome::Allowed,
                    command.len(),
                    suggestion.origin,
                );
                self.close_modal();
                self.run_ai_command(&command, target);
            }
            COPY => {
                // *Copy* does not run the command, and the panel is gone when
                // it is done — so the decision is **not to run**, and the log
                // says so (a panel that closed without running anything is a
                // dismissal).
                self.audit_ai_decision(
                    crate::ai_audit::Outcome::Dismissed,
                    command.len(),
                    suggestion.origin,
                );
                self.close_modal();
                self.note = match self.clipboard.set_text(&command) {
                    Ok(()) => tr!("status.ai-command-on-clipboard"),
                    Err(e) => tr!("status.ai-clipboard-refused", "e" => &e.to_string()),
                };
            }
            EDIT => {
                // The panel is **rebuilt**, not replaced by a second one: the
                // person goes on with the same suggestion, and the text they
                // already changed is what the form opens with. **No decision
                // is reported**: the panel is still open, and a decision that
                // is reported before it is made is a decision that was not
                // made.
                let edited = Suggestion {
                    command: command.clone(),
                    ..suggestion
                };
                let panel = crate::ai_panel::edit_modal(&edited);
                self.pending_suggestion = Some(edited);
                self.replace_modal(panel);
                self.note = tr!("status.ai-edit-command");
            }
            REJECT => {
                self.audit_ai_decision(
                    crate::ai_audit::Outcome::Refused,
                    command.len(),
                    suggestion.origin,
                );
                self.close_modal();
                self.note = tr!("status.ai-rejected");
            }
            other => {
                // An answer this window does not know: nothing is typed, and
                // the panel is closed — a decision not to run, and the log
                // says so.
                self.audit_ai_decision(
                    crate::ai_audit::Outcome::Dismissed,
                    command.len(),
                    suggestion.origin,
                );
                self.close_modal();
                self.note = tr!("status.ai-unknown-answer", "other" => other);
            }
        }
    }

    /// Types an AI command into the session it was asked about, and says what
    /// happened.
    ///
    /// ## The target is the **origin's** pane
    ///
    /// `target` is the pane the request was made for — the origin — and
    /// `None` means "the focused pane", which is the case of a suggestion the
    /// window opened without a request behind it. The command follows the
    /// **request**, never the focus: a focus that changed while the model was
    /// answering must not move the command to another session.
    ///
    /// ## Why it is `write_input` and not an `exec` channel
    ///
    /// *Run here* sends the text **as keyboard input**, so the shell sees it
    /// on its own line — its history records it and a `sudo` prompt reads the
    /// password the person types, neither of which an out-of-band exec channel
    /// would do. The call is the same [`crate::session::Session::write_input`]
    /// a paste uses.
    ///
    /// ## Why no newline is appended
    ///
    /// Because the text that is typed is the text the panel showed, byte for
    /// byte: an appended `\r` would be a byte neither the model nor the panel
    /// wrote. The command is on the shell's line, and the person's `Enter`
    /// runs it.
    pub(super) fn run_ai_command(&mut self, command: &str, target: Option<usize>) {
        if command.is_empty() {
            self.note = tr!("status.ai-no-command");
            return;
        }
        let index = match target {
            Some(index) => index,
            None => match self.active_pane_index() {
                Some(index) => index,
                None => {
                    self.note = tr!("status.ai-no-session");
                    return;
                }
            },
        };
        let Some(pane) = self.panes.get_mut(index) else {
            self.note = tr!("status.ai-no-session");
            return;
        };
        match pane.session.write_input(command.as_bytes()) {
            Ok(()) => self.note = tr!("status.ai-typed", "bytes" => &command.len().to_string()),
            Err(e) => self.note = tr!("status.ai-session-refused", "e" => &e.to_string()),
        }
    }

    /// The sessions a paste of these bytes **now** would go to, as their
    /// identities.
    ///
    /// The one answer behind both doors: what the panel captures when it opens
    /// and what [`Self::send_paste`] writes into for a paste that is not asked
    /// about. It is the window's own routing rule — the focused pane, and
    /// every pane of the MultiExec selection — so the panel and a keystroke
    /// cannot disagree about which sessions a paste is about.
    pub(super) fn paste_target_ids(&self, bytes: &[u8]) -> Vec<crate::pane_tree::PaneId> {
        self.write_targets_for(bytes)
            .into_iter()
            .filter_map(|index| self.panes.get(index).map(|pane| pane.id))
            .collect()
    }

    /// Sends a paste to the active pane, and says what happened.
    ///
    /// ## Why the bracket is decided **here**
    ///
    /// Because the bytes are decided by the **program's** mode at the moment
    /// of the paste, and by the person's setting
    /// (`terminal.bracketed_paste`) on top of it: a program that asked for the
    /// bracket gets it, and a person who turned it off gets raw bytes even
    /// then.
    ///
    /// ## Why the count is of the text pasted
    ///
    /// Because the count is what the person can compare with the size the
    /// panel named: the bytes of the text, not the twelve bytes of the
    /// bracket a program that asked for it gets around them.
    pub(super) fn send_paste(&mut self, text: &str, without_newlines: bool) {
        // Nor into the session hidden behind a page.
        if self.active_pane().is_none() || self.grid_hidden_by_page() {
            self.note = tr!("status.paste-no-session");
            return;
        }
        let targets = self.paste_target_ids(&self.paste_payload(text, without_newlines));
        self.paste_into(&targets, text, without_newlines);
    }

    /// The bytes a paste of `text` carries, after the panel's *without the
    /// newlines* answer has flattened them.
    fn paste_payload(&self, text: &str, without_newlines: bool) -> Vec<u8> {
        if without_newlines {
            emuterra_termcore::paste::PasteDecision::flatten_newlines(text).into_bytes()
        } else {
            text.as_bytes().to_vec()
        }
    }

    /// Writes an **approved** paste into the sessions the panel was opened
    /// for, and says what happened.
    ///
    /// ## Why the targets are an argument
    ///
    /// Because the answer arrives later than the question: the panel was
    /// opened for a session, and "the pane showing now" is not that fact — a
    /// connect that finished in the background, a tab that closed, a reordered
    /// strip or an IPC open would otherwise move the person's command line to
    /// another host. The identities are resolved here; a session that has
    /// closed is left out, and when **none** of them is open any more nothing
    /// is sent and the strip says so.
    ///
    /// ## Why the bracket is decided **here**
    ///
    /// Because the bytes are decided by the **program's** mode at the moment
    /// of the paste, and by the person's setting
    /// (`terminal.bracketed_paste`) on top of it: a program that asked for the
    /// bracket gets it, and a person who turned it off gets raw bytes even
    /// then.
    ///
    /// ## Why the count is of the text pasted
    ///
    /// Because the count is what the person can compare with the size the
    /// panel named: the bytes of the text, not the twelve bytes of the
    /// bracket a program that asked for it gets around them.
    pub(super) fn paste_into(
        &mut self,
        targets: &[crate::pane_tree::PaneId],
        text: &str,
        without_newlines: bool,
    ) {
        let payload = if without_newlines {
            emuterra_termcore::paste::PasteDecision::flatten_newlines(text)
        } else {
            text.to_string()
        };
        let allowed = self.paste_config.bracketed;
        let mut indices: Vec<usize> = Vec::new();
        for id in targets {
            if let Some(index) = self.pane_index_of(*id) {
                indices.push(index);
            }
        }
        let [first, ..] = indices.as_slice() else {
            // Every session the person approved has closed: the paste has
            // nowhere it was promised to, and a silent no-op would read as a
            // paste that worked.
            self.note = tr!("paste-dialog.session-gone");
            return;
        };
        let count = payload.len();
        // The **paste door** of the recorder. A paste arrives at the same door
        // as a keystroke — as **bytes** — so the two rules of the guard apply
        // to it as well: the bytes of a panel are never recorded, and a paste
        // typed at a row that looks like a password prompt pauses the
        // recording. The recorded form is the one the **approved** session
        // asked for — the first of them, which is the focused one for a paste
        // that was not asked about.
        let source_asked = self.panes[*first]
            .session
            .terminal()
            .grid()
            .modes()
            .bracketed_paste;
        let recorded = emuterra_termcore::paste::bracket_with(&payload, source_asked && allowed);
        self.record_bytes(&recorded);
        let mut failure = None;
        for index in indices {
            let Some(pane) = self.panes.get_mut(index) else {
                continue;
            };
            let asked = pane.session.terminal().grid().modes().bracketed_paste;
            let bytes = emuterra_termcore::paste::bracket_with(&payload, asked && allowed);
            if let Err(error) = pane.session.write_input(&bytes) {
                failure.get_or_insert(error);
            }
        }
        match failure {
            Some(error) => {
                self.note = tr!("status.paste-session-refused", "e" => &error.to_string())
            }
            None => self.note = tr!("status.pasted-bytes", "count" => &count.to_string()),
        }
    }
}
impl TerminalApp {
    /// Puts the selected text on the **primary selection**, when the clipboard has one.
    ///
    /// Nothing is copied to the clipboard proper, no status is written and a
    /// selection over `terminal.copy_max_bytes` is left alone.
    pub(super) fn publish_primary_selection(&mut self) {
        let (Some(selection), Some(pane)) = (self.selection(), self.selection_pane_index()) else {
            return;
        };
        let limit = self.copy_config.max_bytes;
        let text = match self.panes.get(pane) {
            Some(p) => {
                let terminal = p.session.terminal();
                match build_copy(
                    crate::clipboard::CopyFlavour::Plain,
                    &selection,
                    terminal.grid(),
                    terminal.palette(),
                    limit,
                ) {
                    CopyOutcome::Ready(content) => content.text,
                    _ => return,
                }
            }
            None => return,
        };
        if !text.is_empty() {
            let _ = self.clipboard.set_primary(&text);
        }
    }
}
impl TerminalApp {
    /// Puts the copy on the clipboard, and says what happened.
    ///
    /// The **sentence** comes from [`crate::clipboard::copy_selection`], so
    /// the window does not have to know what was copied in order to say it.
    ///
    /// The **content** is handed over: the seam builds nothing, so the text
    /// of a copy is built **once**.
    pub(super) fn write_the_copy(
        &mut self,
        flavour: crate::clipboard::CopyFlavour,
        pane: usize,
        selection: &emuterra_termcore::selection::Selection,
        content: &crate::clipboard::CopyContent,
    ) {
        let copied = {
            let Some(p) = self.panes.get(pane) else {
                self.note = tr!("status.copy-no-session");
                return;
            };
            let terminal = p.session.terminal();
            crate::clipboard::copy_selection(
                flavour,
                terminal.grid(),
                selection,
                content,
                self.clipboard.as_mut(),
            )
        };
        match copied {
            Ok(note) => self.note = note,
            Err(e) => self.note = tr!("status.copy-failed", "e" => &e.to_string()),
        }
    }

    /// Opens the panel that asks about a copy that is over the limit.
    pub(super) fn open_copy_dialog(&mut self) {
        let Some(pending) = self.pending_copy.clone() else {
            return;
        };
        let panel = copy_limit_panel(pending.bytes, self.copy_config.max_bytes, pending.over);
        // The **clipboard** mark: the panel asks about a clipboard, and the
        // panel that asks about a clipboard the **server** wanted uses the same
        // one — so the two clipboard panels look like the two questions they ask.
        self.open_modal(panel, crate::icons::dialog_icon("dialog.copy-limit"));
        self.note = tr!("status.copy-over-limit", "name" => &pending.over.name().to_string(), "limit" => &self.copy_config.max_bytes.to_string());
    }
}
