use super::*;

impl TerminalApp {
    /// Puts a panel up: it takes the keyboard, the search lets it go, and the bar says
    /// how to get out.
    ///
    /// **The search closes first**, for the reason the quick-connect row and the search
    /// are first in [`Self::press`]: two things with the keyboard is a window where the
    /// next keystroke goes somewhere the person did not choose — and here the search bar
    /// would still be **drawn** under the panel.
    pub fn open_modal(&mut self, modal: crate::modal::Modal, icon: crate::icons::IconId) {
        self.open_panel(modal, icon, PanelContainer::Sheet);
    }

    /// Puts a **form page** up — a panel drawn **in the band**, over the
    /// terminal.
    ///
    /// ## No surface uses this door any more
    ///
    /// **Every confirm and every short form is a centred pop-up**, and only
    /// the **big** surfaces are tabs — Settings, Files, Help, Diagnostics,
    /// Commands, About and Home. Every surface that used to open a page opens
    /// a **pop-up** now, through [`Self::open_modal`], and this door is the
    /// window's **generic** band container: it is here for the container
    /// itself, not for a surface.
    ///
    /// ## What the page is
    ///
    /// The content is drawn **in the band**, over the terminal, and the
    /// terminal behind it keeps running — the same rule the Settings, the
    /// Files, the Help, the Diagnostics and the Commands pages follow. The
    /// page is a **tab** in the strip, like those five: it owns no session,
    /// and opening it moves no session tab.
    ///
    /// ## What the page does **not** do
    ///
    /// It does not fade up, it is not centred and it is not dragged: those are
    /// a **floating** panel's three properties, and a page is not floating. It
    /// does not take the keyboard away either — the page's focused row takes
    /// the keys it needs and every other key reaches the terminal behind it.
    pub fn open_form_page(&mut self, modal: crate::modal::Modal, icon: crate::icons::IconId) {
        // The **terminal behind** the page is the pane the person was looking
        // at **now** — the same rule the other pages keep: the shell behind
        // the page keeps running and keeps taking the keys the page does not
        // want, so "which shell" needs an answer while the page's own tab is
        // the one showing.
        self.form_behind = self
            .active_pane_index()
            .and_then(|index| self.pane_id(index));
        // Only a first opening remembers: a form opened over another form page
        // keeps the tab the first one came from.
        if self.form_page_tab_index().is_none() {
            self.form_return_tab = Some(self.active_tab);
        }
        self.open_panel(modal, icon, PanelContainer::Page);
        // The page's **tab** is the one showing: the person asked for the page,
        // and the page is where the person is.
        let Some(index) = self.form_page_tab_index() else {
            return;
        };
        self.select_tab(index);
        self.request_redraw();
    }

    /// Puts a panel up in the container it is shown in.
    ///
    /// The **one** place a panel is opened, so the two containers cannot
    /// disagree about what opening means: the content is the same model in
    /// both, and only the container differs.
    pub(crate) fn open_panel(
        &mut self,
        modal: crate::modal::Modal,
        icon: crate::icons::IconId,
        container: PanelContainer,
    ) {
        if self.focus == Focus::Search {
            self.close_search_state();
        }
        if container == PanelContainer::Sheet && self.focus != Focus::Modal {
            self.modal_return_focus = Some(self.focus);
        } else if container == PanelContainer::Page {
            self.modal_return_focus = None;
        }
        // Every panel but the Files tab's clears the flag: the Files tab's
        // panel is **its own**, and a button that was meant for another panel
        // must not answer for it.
        let mut modal = modal;
        if let Some(expanded) = self
            .popup_disclosure_overrides
            .get(modal.help_kind())
            .copied()
        {
            for row in &mut modal.rows {
                if let crate::modal::ModalRow::Disclosure {
                    expanded: value, ..
                } = row
                {
                    *value = expanded;
                }
            }
        }
        self.modal = Some(modal);
        self.panel_container = container;
        self.modal_icon = icon;
        self.modal_scroll = 0;
        // Every open **centres** the panel. The position of the instance that just
        // closed is not remembered — that is the whole rule, written once here rather
        // than in every door that opens a panel.
        //
        // A **page** is not a floating thing, so it has no place to be centred
        // at and no place to be dragged to: the band is its place.
        self.modal_origin = None;
        self.modal_drag = None;
        self.modal_resize = None;
        if let Some(modal) = self.modal.as_mut() {
            modal.column_widths.clear();
            modal.table_width = None;
        }
        self.focus = match container {
            PanelContainer::Sheet => Focus::Modal,
            PanelContainer::Page => Focus::Form,
        };
        if container == PanelContainer::Sheet {
            // The animation is started here — the one place the window has where
            // something begins to move — and the answer is deliberately ignored: a
            // window whose motion is off must draw the panel at once, and `start`
            // says `false` in exactly that case.
            self.animator.start(std::time::Instant::now());
        }
        self.dialog_panel_opened();
        self.request_redraw();
    }

    /// Puts a **new** panel in the place of the open one, keeping the focus.
    ///
    /// The **syntax editor** is a form that rebuilds itself: *Fill with
    /// samples* and *Import* change the fields, and the panel has to show the
    /// new values. A panel that was closed and opened again would lose the
    /// focus, and a person who pressed *Fill with samples* would be thrown
    /// back to the top of the form.
    pub(crate) fn replace_modal(&mut self, modal: crate::modal::Modal) {
        let focus = self.modal.as_ref().map(|m| m.focus).unwrap_or(0);
        // The **focused button** of a buttons row is kept as well as the row: a
        // rebuild that reset it would snap the keyboard's place back to the row's
        // own default, and a `Tab` that walked onto the buttons row would then
        // look like a `Tab` that does nothing.
        let button = self.modal.as_ref().and_then(|m| m.focused_button_index());
        // The **purpose** is kept: a panel that was a form is still a form after
        // its rows changed, and a panel that lost its purpose would answer its
        // buttons as if nobody were waiting for them.
        let purpose = self.modal.as_ref().map(|m| m.purpose);
        // The **close control's focus** is kept as well: the `✕` in the title
        // bar is a `Tab` stop of its own, and a rebuild that dropped it would
        // send the keyboard back to the rows — so a `Tab` that had walked onto
        // the `✕` would look like a `Tab` that does nothing.
        let close_focused = self
            .modal
            .as_ref()
            .is_some_and(crate::modal::Modal::close_focused);
        let column_widths = self
            .modal
            .as_ref()
            .map(|m| m.column_widths.clone())
            .unwrap_or_default();
        let table_width = self.modal.as_ref().and_then(|m| m.table_width);
        let mut modal = modal.with_focus(focus);
        modal.column_widths = column_widths;
        modal.table_width = table_width;
        if let Some(index) = button {
            modal.set_focused_button_index(index);
        }
        if let Some(p) = purpose {
            modal.purpose = p;
        }
        modal.set_close_focused(close_focused);
        // The **open list** of a select row is kept as well: the list belongs
        // to the panel, and a rebuild that dropped it would close the list
        // under the person who just opened it.
        let popup = self.modal.as_ref().and_then(|m| m.select_popup.clone());
        if let Some(m) = self.modal.as_mut() {
            *m = modal;
        }
        if let Some(popup) = popup {
            if let Some(m) = self.modal.as_mut() {
                m.select_popup = Some(popup);
            }
        }
        self.modal_scroll = 0;
        self.request_redraw();
    }
}
impl TerminalApp {
    /// Every answered panel, oldest first, and the queue is emptied.
    ///
    /// ## Why `take` and not a borrow
    ///
    /// Because the queue is the window's, not the caller's, and a caller that only read
    /// it would see the same result again on the next frame — a connect worker polling
    /// every frame would act on the same answer sixty times a second. Draining is what
    /// makes "each answer is handled once" a property of the type.
    pub fn take_modal_results(
        &mut self,
    ) -> Vec<(crate::modal::ModalPurpose, crate::modal::ModalResult)> {
        std::mem::take(&mut self.modal_results)
    }

    /// How many answers are waiting, without taking them.
    ///
    /// A test asserts "exactly once" against this before it drains, which is the only
    /// way to catch a result that is queued twice rather than one that is missing.
    pub fn modal_result_count(&self) -> usize {
        self.modal_results.len()
    }

    /// Record what a panel answered, then take it down.
    ///
    /// ## The values are read **before** the panel is wiped
    ///
    /// [`TerminalApp::close_modal`] calls [`crate::modal::Modal::clear_masked_fields`],
    /// and a password prompt's answer is the password. So `result` is built while the
    /// field still holds it and the wipe happens afterwards; reversing the two lines
    /// would produce a prompt that submits the empty string and is exactly the kind of
    /// defect that only a person with a saved password meets.
    ///
    /// ## Only a **prompt** is queued
    ///
    /// [`crate::modal::ModalPurpose::Info`] has nobody waiting — a help panel that
    /// answered something would be a queue growing for nobody.
    pub(crate) fn finish_modal(&mut self, result: crate::modal::ModalResult) {
        if let Some(purpose) = self.modal.as_ref().map(|m| m.purpose) {
            if matches!(purpose, crate::modal::ModalPurpose::Prompt(_)) {
                self.modal_results.push((purpose, result));
            }
        }
        self.close_modal();
    }

    /// Takes the panel down and gives the keyboard back to the shell.
    ///
    /// **The focus only moves if the panel had it.** A panel opened from the quick-connect
    /// row closes back onto the quick-connect row, so the panel does not steal the
    /// keyboard from whatever the person was doing when they asked for it.
    ///
    /// ## A masked field is wiped here, in the **one** place a panel goes away
    ///
    /// Not in [`TerminalApp::modal_press`] and not in the caller that opened it: those
    /// are two of the three ways a panel closes and the third is a click. Wiping where the
    /// panel stops existing means a caller cannot forget, and
    /// [`crate::modal::Modal::clear_masked_fields`] is careful to touch only fields that
    /// were masked — the Settings page's values are the window's state and are read
    /// again when its rows are rebuilt.
    ///
    /// **This is not a `Cancelled` answer**, and that is deliberate: the queue is written
    /// by [`TerminalApp::finish_modal`], which reads the panel's values on the way out.
    /// A close that was not an answer (the toolbar button that toggles a panel closed)
    /// must not tell a waiting worker that its question was refused.
    pub fn close_modal(&mut self) {
        // A question shown over a panel: the panel comes back as it was.
        if self.restore_parked_panel() {
            return;
        }
        // A tunnel's port or restart question goes back to the filled form.
        if self.return_to_tunnel_form() {
            return;
        }
        self.dialog_panel_closed();
        if matches!(
            self.modal_purpose(),
            Some(crate::modal::ModalPurpose::TypedSshOffer | crate::modal::ModalPurpose::Connect)
        ) {
            self.typed_ssh_pending = None;
            self.typed_ssh_password = None;
        }
        let had_it = self.focus == Focus::Modal;
        // A **page**'s tab goes with the page: the page is a **tab** in the
        // strip, and closing the page closes the tab. The terminal's tab is
        // **untouched** — a page owns no session, so there is no session to
        // close.
        //
        // The index is read **before** the panel goes, because the panel is
        // what makes the page's tab exist.
        let page_index = self.form_page_tab_index();
        let was_page = self.panel_container == PanelContainer::Page;
        let form_was_showing = page_index.is_some_and(|i| self.active_tab == i);
        // A drag cannot outlive the panel it moves. The **position** is not
        // cleared here: `open_modal` is the one place that centres a panel, and a
        // second place that forgot to would be a panel reopening where the last
        // one was.
        self.modal_drag = None;
        // The Files tab's panel is gone: the tab keeps its queue, and the
        // panel's buttons do not answer for another panel any more.
        // Where a file-operation panel would return to, and the browser's
        // *Go to…* question: both belong to the panel that is going away.
        self.file_ops_from_sftp = false;
        self.edit_panel_from_sftp = false;
        if let Some(modal) = self.modal.as_mut() {
            modal.clear_masked_fields();
        }
        // The **host panel** goes with the panel: its state is the state of a
        // panel that is no longer on the screen, and a revealed password must
        // not outlive the panel that showed it.
        self.host_panel = None;
        // The **session sheet** goes with the panel too: edits a person has
        // not committed belong to the form they typed them into, and a sheet
        // a panel left behind would answer a later OK for a host the person
        // is not looking at any more.
        self.session_sheet = None;
        // The **syntax editor's draft** goes with it for the same reason:
        // the uncommitted values of the three sections belong to the form
        // the person typed them into, and a draft left behind would answer
        // a later *Save* for a slot the person is not editing any more.
        self.syntax_editor = None;
        // The **shell-integration panel** goes with the panel: its model
        // belongs to a panel that is no longer on the screen, and a
        // dismissed panel must not leave a model behind that a later key
        // press would answer.
        self.shell_integration = None;
        // The run's form, the folder checklist and the folder key panel go
        // with their panel too. A checklist row that is running keeps
        // running on its worker — the files it changes are the facts the
        // checklist is rebuilt from when it is reopened.
        self.key_setup = None;
        self.key_batch = None;
        self.folder_key_panel = None;
        // The server keys dialog goes with its panel; its worker ends when
        // the channel's owner is dropped.
        self.remote_keys = None;
        // The **paste** that was waiting for an answer goes with the panel:
        // a paste that was asked about and then dismissed must not be sent
        // later by a key press that had nothing to do with it.
        self.pending_paste = None;
        // The **updater's** state goes with the panel too: a check that was
        // asked about and then dismissed must not report itself into a panel
        // that is not there, and a confirmation that was dismissed must not
        // install anything later.
        self.update = None;
        // 11) goes with the panel too, for the same reason: a suggestion that
        // was dismissed must not be run later by a button press meant for
        // another panel.
        //
        // The suggestion was **taken** by `ai_panel_button` before it closed
        // the panel, so an answered panel has nothing left here — one
        // decision is reported once, and never twice.
        if let Some(suggestion) = self.pending_suggestion.take() {
            self.audit_ai_decision(
                crate::ai_audit::Outcome::Dismissed,
                suggestion.command.len(),
                suggestion.origin,
            );
        }
        // The **command palette** goes with its panel.
        self.command_palette = None;
        // The **`OSC 52` request** that was waiting for an answer goes with
        // the panel too, and for the same reason: a clipboard the server
        // asked for and that the person dismissed must not be set later by
        // a button press meant for another panel.
        self.pending_osc52 = None;
        // The **copy** that was waiting for an answer goes with the panel
        // too, and for the same reason: a copy that was asked about and then
        // dismissed must not be written later by a button press meant for
        // another panel.
        self.pending_copy = None;
        // **And the rest of the panels' own states**, for the same reason and
        // with the same consequence as the ones above.
        //
        // The mouse-only sweep found the shape of it: the *Export sessions*
        // panel's **Cancel** button did nothing, and the panel could not be
        // closed with the pointer at all — because the **host manager** had
        // been opened and dismissed before it, and the manager's state was
        // still there. The window's own dispatcher asks *"is this panel's
        // state there?"* and answers with the **first** one that is, so a
        // dismissed panel's state answered for the panel that came after it:
        // the *Cancel* went to the manager's handler, the manager's handler
        // knew no *Cancel*, and the button did nothing.
        //
        // So a panel that goes away takes its state with it. The rule is
        // **one**: the state belongs to the panel, and a state without a
        // panel is nobody's.
        self.import_list = None;
        self.import_source = None;
        self.export_dialog = None;
        // The **step editor** goes with its panel: the editor is a panel's
        // own state, and a state without a panel is nobody's — the rule the
        // block above states. `Esc` closed the panel and left the editor
        // behind, and a later key press could have answered for it.
        self.macro_steps = None;
        // The **host picker** goes with its panel for the same reason: it is
        // a panel over the *Run on many hosts* form, and the form's own state
        // goes with the panel too — a picker whose form is gone has nothing
        // to go back to.
        self.host_picker = None;
        // The **sync panel**'s state goes with the panel, for the same reason
        // and with the same consequence: a state without a panel is nobody's.
        //
        // A keystroke in any other panel then **replaced** that panel with
        // the sync panel's (`refresh_sync_panel` recomputes the plan and puts
        // the sync panel back) — a person typing in a form was thrown into a
        // comparison they had closed.
        self.sync_panel = None;
        self.preset_save = None;
        self.preset_new = None;
        // A run that is going on keeps its state, to be shown again.
        if self.parallel_worker.is_some() {
            self.kept_parallel = self.parallel.take().or(self.kept_parallel.take());
        }
        self.parallel = None;
        self.tunnel_form = None;
        self.tunnel_edit = None;
        self.tunnel_question = None;
        self.tree_prompt = None;
        self.connect_editing = None;
        // A rotation that is going on keeps its state, to be shown again; a
        // finished one has been read and goes with the panel.
        if let Some(state) = self.rotation.take() {
            if self.rotation_worker.is_some() && !state.finished() {
                self.kept_rotation = Some(state);
            }
        }
        self.modal = None;
        self.modal_scroll = 0;
        // The **container** goes with the panel: the next panel opens in the
        // container its own purpose asks for, and the window's default is a
        // sheet (a question).
        self.panel_container = PanelContainer::Sheet;
        self.animator.stop();
        // The **page's tab** goes with the page, and the tab that took its
        // place is the one showing (the same rule every page's tab follows —
        // place is the one showing (the same rule every page's tab follows).
        if was_page {
            if let Some(index) = page_index {
                if self.active_tab == index {
                    self.active_tab = crate::tabs::active_after_close(
                        self.home_tab(),
                        self.tabs.len(),
                        // The pages the strip held **before** the close: the
                        // form page is closing and it is still there.
                        crate::tabs::Pages {
                            settings: self.settings_tab,
                            files: self.files_tab,
                            help: self.help_tab,
                            diagnostics: self.diagnostics.is_some(),
                            commands: self.commands_page.is_some(),
                            form: true,

                            // The **Hosts page** and the **Keybindings page**
                            // are in the strip while they are open.
                            hosts: self.hosts_page.is_some(),
                            keybindings: self.keybindings_page.is_some(),
                        },
                        self.active_tab,
                        index,
                    );
                }
            }
        }
        // The form page gives the person **back the tab they came from** when it
        // still exists (a page that closed onto its neighbour put them in
        // another page they never asked for).
        if was_page {
            if let (Some(index), Some(back)) = (page_index, self.form_return_tab.take()) {
                if form_was_showing
                    && back != index
                    && crate::tabs::tab_at(
                        self.home_tab(),
                        self.tabs.len(),
                        crate::tabs::Pages {
                            settings: self.settings_tab,
                            files: self.files_tab,
                            help: self.help_tab,
                            diagnostics: self.diagnostics.is_some(),
                            commands: self.commands_page.is_some(),
                            form: false,

                            // The **Hosts page** and the **Keybindings page**
                            // are in the strip while they are open.
                            hosts: self.hosts_page.is_some(),
                            keybindings: self.keybindings_page.is_some(),
                        },
                        back,
                    )
                    .is_some()
                {
                    self.active_tab = back;
                }
            }
        }
        if had_it || was_page {
            self.focus = self.modal_return_focus.take().unwrap_or(Focus::Terminal);
        }
        self.note = tr!("status.panel-closed");
        self.request_redraw();
    }

    /// Whether a **modal** is open — a **sheet** over the window.
    ///
    /// ## Why the page is not in this answer
    ///
    /// Because a page is **not** a modal: it is drawn in the band, the
    /// terminal behind it keeps running, and `Esc` gives the keyboard back
    /// instead of cancelling it. A window that answered "a modal is open" for
    /// a page would be claiming a keyboard trap that is not there.
    pub fn modal_is_open(&self) -> bool {
        self.modal.is_some() && self.panel_container == PanelContainer::Sheet
    }

    /// Whether a **panel** is open — a sheet **or** a page.
    ///
    /// The content is one model in both containers, so this is the question
    /// "is there a panel on the screen at all" — and the answer is the same
    /// for the two.
    pub fn panel_is_open(&self) -> bool {
        self.modal.is_some()
    }
}
impl TerminalApp {
    /// The open panel's title, or `""`.
    /// The open panel's window kind, when one is open.
    pub fn modal_kind(&self) -> Option<crate::modal::PanelKind> {
        self.modal.as_ref().map(crate::modal::Modal::kind)
    }

    /// Whether the open panel's window may be resized, when one is open.
    pub fn modal_is_resizable(&self) -> Option<bool> {
        self.modal.as_ref().map(crate::modal::Modal::is_resizable)
    }

    pub fn modal_title(&self) -> &str {
        self.modal.as_ref().map_or("", |m| m.title.as_str())
    }

    /// The open panel's footer status text, when it has one.
    pub fn modal_footer_status(&self) -> Option<&str> {
        self.modal.as_ref().and_then(|m| m.footer_status.as_deref())
    }

    /// Whether the keyboard is on the open panel's close control.
    pub fn modal_close_focused(&self) -> bool {
        self.modal.as_ref().is_some_and(|m| m.close_focused())
    }

    /// The open panel's **default button** — the one the brackets mark.
    ///
    /// `None` when no panel is open or the panel has no foot: a panel with no
    /// default button has nothing for `Enter` to press.
    pub fn modal_default_button(&self) -> Option<String> {
        self.modal
            .as_ref()
            .and_then(crate::modal::Modal::default_button_key)
    }

    /// The `Tab` stop the open panel's keyboard is on, for the tests.
    pub fn modal_stop(&self) -> Option<crate::modal::Stop> {
        self.modal.as_ref().and_then(|m| m.current_stop())
    }

    /// Every `Tab` stop of the open panel, in order, for the tests.
    pub fn modal_stops(&self) -> Vec<crate::modal::Stop> {
        self.modal.as_ref().map(|m| m.stops()).unwrap_or_default()
    }

    /// Sets a check box of the open panel, for the tests.
    pub fn modal_set_choice(&mut self, key: &str, on: bool) {
        if let Some(modal) = self.modal.as_mut() {
            for row in &mut modal.rows {
                if let crate::modal::ModalRow::Choice {
                    key: k, selected, ..
                } = row
                {
                    if k == key {
                        *selected = on;
                    }
                }
            }
        }
    }

    /// The value of one setting the window holds, as the person sees it on.
    pub fn setting_is_on(&self, key: &str) -> bool {
        self.settings.bool_or_default(key)
    }

    /// The open panel's rows, or nothing.
    pub fn modal_rows(&self) -> &[crate::modal::ModalRow] {
        self.modal.as_ref().map_or(&[], |m| m.rows.as_slice())
    }

    /// A copy of the open panel, for the tests that paint it on their own.
    pub fn modal_snapshot(&self) -> Option<crate::modal::Modal> {
        self.modal.clone()
    }

    /// The open panel's rows as text — for the tests and for anything that says the panel.
    pub fn modal_lines(&self) -> Vec<String> {
        self.modal_rows()
            .iter()
            .map(crate::modal::ModalRow::text)
            .collect()
    }

    /// The open panel's **focused row** — the row the keyboard is on.
    ///
    /// Public because the sheet's own walk is a claim about **rows**: a test
    /// that wants to say "the focus reached the foot" asks the window where
    /// the focus is, and a second copy of the walk would be a second answer to
    /// "which row is this".
    pub fn modal_focus(&self) -> usize {
        self.modal.as_ref().map(|m| m.focus).unwrap_or(0)
    }

    /// How far the panel is scrolled, in rows.
    pub fn modal_scroll(&self) -> usize {
        self.modal_scroll
    }

    /// How many of the panel's rows fit in a window of `size`.
    ///
    /// **A function of the size** for the reason [`Self::search_highlight`] is: the
    /// painter draws the panel from the same layout the scrollbar has to agree with, and
    /// two answers to "how many rows are on screen" is a scroll position that moves when
    /// the window does not.
    pub fn modal_rows_that_fit(&self, size: (u32, u32)) -> usize {
        let m = self.measurer();
        let l = self.layout_for(size);
        chrome::modal_rows_that_fit_with_help(
            &l,
            &self.chrome,
            &m,
            self.modal_title(),
            self.modal_rows(),
            self.popup_help_visible(),
        )
    }

    /// The panel's rectangle in a window of `size`, or `None` when no panel is open.
    pub fn modal_panel(&self, size: (u32, u32)) -> Option<chrome::Band> {
        self.modal.as_ref()?;
        let m = self.measurer();
        let l = self.layout_for(size);
        let (columns, table_width, table_policy, min_rows) = self.modal.as_ref().map_or_else(
            || (Vec::new(), None, Vec::new(), 0),
            |m| {
                (
                    m.column_widths.clone(),
                    m.table_width,
                    m.table_columns.clone(),
                    m.min_rows,
                )
            },
        );
        Some(chrome::with_modal_min_rows(min_rows, || {
            chrome::with_table_layout_policy(&columns, table_width, &table_policy, || {
                chrome::modal_panel_with_help(
                    &l,
                    &self.chrome,
                    &m,
                    self.modal_title(),
                    self.modal_rows(),
                    self.modal_origin,
                    self.popup_help_visible(),
                )
            })
        }))
    }

    /// Where a drag put the open panel, or `None` when it is centred.
    ///
    /// Public because a test — and the drag itself — must be able to ask whether the
    /// position is the window's own fact and not the painter's: there is no second
    /// copy of it anywhere.
    pub fn modal_origin(&self) -> Option<(f32, f32)> {
        self.modal_origin
    }

    /// Whether the panel is being dragged right now.
    pub fn is_dragging_the_panel(&self) -> bool {
        self.modal_drag.is_some()
    }

    /// Takes hold of the panel at `at`, which the caller has found to be on its title
    /// bar.
    ///
    /// The **grab offset** is the whole of the arithmetic: the panel moves by the
    /// distance the pointer moves, so the first pixel of motion does not jump it.
    /// `false` when no panel is open or it has no rectangle yet, which is the honest
    /// answer for a press that arrived before the first frame.
    pub(crate) fn start_modal_drag(&mut self, at: (f32, f32)) -> bool {
        let Some(panel) = self.modal_panel(self.last_size) else {
            return false;
        };
        self.modal_drag = Some(crate::modal_position::DragState {
            grab: (at.0 - panel.x, at.1 - panel.y),
        });
        true
    }

    /// Moves the panel with the pointer, clamped to the **whole window**, and says
    /// whether it moved.
    ///
    /// The window and not the terminal band: a modal floats over the window, so a
    /// drag that stopped at the grid's edge would be a panel that cannot be put where
    /// the person wants it. The clamp is [`crate::modal_position::clamp_origin`]'s —
    /// the same rule [`chrome::modal_geometry`] applies on every frame — so a drag
    /// cannot put the bar somewhere the next frame would not draw it.
    pub fn drag_modal_to(&mut self, x: f32, y: f32) -> bool {
        let Some(drag) = self.modal_drag else {
            return false;
        };
        let Some(panel) = self.modal_panel(self.last_size) else {
            self.modal_drag = None;
            return false;
        };
        let l = self.layout_for(self.last_size);
        let m = self.measurer();
        let title_h = chrome::modal_title_h(&m, &self.chrome);
        let next = crate::modal_position::clamp_origin(
            (x - drag.grab.0, y - drag.grab.1),
            (panel.w, panel.h),
            &l.window,
            title_h,
        );
        if self.modal_origin == Some(next) {
            return false;
        }
        self.modal_origin = Some(next);
        true
    }

    /// Takes hold of a **table dialog's** edge or a column separator of its
    /// header at `at`. `false` when the press is on neither.
    pub(crate) fn modal_resize_at(&self, at: (f32, f32)) -> Option<ModalResize> {
        let cfg = self.modal_cfg().into_owned();
        let rows = self.modal_rows();
        let is_table = rows
            .iter()
            .any(|row| matches!(row, crate::modal::ModalRow::ColumnHeader(_)));
        if !is_table {
            return None;
        }
        let grip = 5.0 * cfg.scale.max(1.0);
        let (x, y) = at;
        let l = self.modal_layout(&cfg);
        let m = self.modal_text_measurer(&cfg);
        let window_frame = self.dialog_client_band().is_some();
        let origin = if window_frame {
            None
        } else {
            self.modal_origin
        };
        let header = rows
            .iter()
            .position(|r| matches!(r, crate::modal::ModalRow::ColumnHeader(_)))?;
        self.in_modal_frame(|| {
            let geo = chrome::modal_geometry_with_help(
                &l,
                &cfg,
                &m,
                self.modal_title(),
                rows,
                self.modal_scroll,
                origin,
                self.popup_help_visible(),
            );
            // The panel's own edge grips belong to the in-window sheet only: a
            // dialog window's edges are the OS window frame's.
            if !window_frame {
                let panel = geo.band;
                if y >= panel.y && y <= panel.y + panel.h {
                    for left in [true, false] {
                        let edge = if left { panel.x } else { panel.x + panel.w };
                        if (x - edge).abs() <= grip {
                            return Some(ModalResize::Width {
                                left,
                                start_x: x,
                                start_w: panel.w,
                            });
                        }
                    }
                }
            }
            let band = chrome::modal_row_band(&geo, &cfg, &m, header)?;
            if y < band.y || y > band.y + band.h {
                return None;
            }
            for (sx, index, width) in chrome::table_separators(rows, &m, &cfg, &band) {
                if (x - sx).abs() <= grip {
                    return Some(ModalResize::Column {
                        index,
                        start_x: x,
                        start_w: width,
                    });
                }
            }
            None
        })
    }

    /// The column separators of the open table dialog's header, as the layout
    /// the panel is drawn with places them.
    pub(crate) fn table_separators_now(&self) -> Option<Vec<(f32, usize, f32)>> {
        let cfg = self.modal_cfg().into_owned();
        let rows = self.modal_rows();
        let header = rows
            .iter()
            .position(|r| matches!(r, crate::modal::ModalRow::ColumnHeader(_)))?;
        let l = self.modal_layout(&cfg);
        let m = self.modal_text_measurer(&cfg);
        let origin = if self.dialog_client_band().is_some() {
            None
        } else {
            self.modal_origin
        };
        self.in_modal_frame(|| {
            let geo = chrome::modal_geometry_with_help(
                &l,
                &cfg,
                &m,
                self.modal_title(),
                rows,
                self.modal_scroll,
                origin,
                self.popup_help_visible(),
            );
            let band = chrome::modal_row_band(&geo, &cfg, &m, header)?;
            Some(chrome::table_separators(rows, &m, &cfg, &band))
        })
    }

    /// Takes hold of the column separator `column` at `x`.
    pub(crate) fn start_column_resize(&mut self, column: usize, x: f32) -> bool {
        let width = self
            .table_separators_now()
            .and_then(|seps| seps.into_iter().find(|(_, i, _)| *i == column))
            .map(|(_, _, w)| w);
        let Some(start_w) = width else {
            return false;
        };
        self.modal_resize = Some(ModalResize::Column {
            index: column,
            start_x: x,
            start_w,
        });
        true
    }

    /// Fits the table's column `column` to its widest cell (a double click on
    /// its separator).
    pub(crate) fn fit_table_column(&mut self, column: usize) -> bool {
        let cfg = self.modal_cfg().into_owned();
        let m = self.modal_text_measurer(&cfg);
        let widths = chrome::table_natural_columns(self.modal_rows(), &m);
        let Some(width) = widths.get(column).copied() else {
            return false;
        };
        let Some(modal) = self.modal.as_mut() else {
            return false;
        };
        if modal.column_widths.len() <= column {
            modal.column_widths.resize(column + 1, 0);
        }
        modal.column_widths[column] = width.ceil().max(1.0) as u32;
        self.request_redraw();
        true
    }

    /// Takes hold of the edge or separator at `at`, if there is one.
    pub(crate) fn start_modal_resize(&mut self, at: (f32, f32)) -> bool {
        self.modal_resize = self.modal_resize_at(at);
        self.modal_resize.is_some()
    }

    /// Whether the pointer is over a table's resize handle (or dragging one).
    pub fn pointer_on_modal_resize(&self) -> bool {
        self.modal_resize.is_some()
            || self
                .cursor
                .is_some_and(|at| self.modal_resize_at(at).is_some())
    }

    /// Follows the pointer for a table drag. Whether anything changed.
    pub(crate) fn drag_modal_resize_to(&mut self, x: f32) -> bool {
        let Some(resize) = self.modal_resize else {
            return false;
        };
        match resize {
            ModalResize::Width {
                left,
                start_x,
                start_w,
            } => {
                // The panel is centred, so an edge moved by `d` changes the
                // width by `2d`.
                let d = if left { start_x - x } else { x - start_x };
                let Some(modal) = self.modal.as_mut() else {
                    return false;
                };
                modal.table_width = Some((start_w + 2.0 * d).max(200.0).round() as u32);
            }
            ModalResize::Column {
                index,
                start_x,
                start_w,
            } => {
                let width = (start_w + (x - start_x)).max(24.0).round() as u32;
                let Some(modal) = self.modal.as_mut() else {
                    return false;
                };
                if modal.column_widths.len() <= index {
                    modal.column_widths.resize(index + 1, 0);
                }
                modal.column_widths[index] = width;
            }
        }
        self.request_redraw();
        true
    }

    /// Ends the panel's drag, if one is in progress. Whether one was.
    ///
    /// The origin is **kept**: the whole point of the drag is that the panel stays
    /// where the person put it until it is closed, and the close is what throws the
    /// position away.
    pub fn end_modal_drag(&mut self) -> bool {
        let resized = self.modal_resize.take().is_some();
        self.modal_drag.take().is_some() || resized
    }

    /// Re-clamps the panel into a window of `size` after a resize.
    ///
    /// The geometry clamps on **every frame** as well, so this is not the only thing
    /// standing between a shrunk window and a stranded panel; it is what keeps the
    /// **stored** origin true, so a window that grows again does not put the panel
    /// back outside. A centred panel has no origin to re-clamp.
    pub(crate) fn reclamp_modal(&mut self, size: (u32, u32)) {
        let Some(origin) = self.modal_origin else {
            return;
        };
        let Some(panel) = self.modal_panel(size) else {
            return;
        };
        let l = self.layout_for(size);
        let m = self.measurer();
        let title_h = chrome::modal_title_h(&m, &self.chrome);
        self.modal_origin = Some(crate::modal_position::clamp_origin(
            origin,
            (panel.w, panel.h),
            &l.window,
            title_h,
        ));
    }
}
impl TerminalApp {
    /// The scroll at which the **last** row is drawn, in the window's own size — which is
    /// [`Self::last_size`], not the size a caller passed to [`Self::modal_rows_that_fit`]
    /// a moment ago.
    ///
    /// Two sizes in one question is how a panel scrolls past its own end: a test asks
    /// about a 300 px window while the clamp was taken against the 1400 px one the
    /// window last drew, and the answer is a panel whose last page is blank. The answer
    /// is [`chrome::modal_last_scroll`]'s and not `rows - rows_that_fit`, because rows
    /// are of different heights (a list, a wrapped sentence) and a subtraction stopped
    /// the scroll before the rows after a tall one.
    pub(crate) fn last_modal_row(&self) -> usize {
        let cfg = self.modal_cfg();
        let m = self.modal_text_measurer(&cfg);
        let l = self.modal_layout(&cfg);
        self.in_modal_frame(|| {
            chrome::modal_last_scroll(&l, &cfg, &m, self.modal_title(), self.modal_rows())
        })
    }

    /// The **form page**'s layout, in the window's own size.
    ///
    /// The page is the **panel's own** model in a different container, and its
    /// geometry is the **page's** own: the content's column, the one label
    /// column, the foot at the bottom of the band.
    pub(crate) fn form_page_layout_now(&self) -> Option<chrome::FormPageLayout> {
        let panel = self.modal.as_ref()?;
        if self.panel_container != PanelContainer::Page {
            return None;
        }
        let m = self.measurer();
        let l = self.layout_for(self.last_size);
        Some(chrome::form_page_layout(
            l.terminal,
            &self.chrome,
            &m,
            &panel.rows,
            self.modal_scroll,
        ))
    }
}
impl TerminalApp {
    /// Scrolls the **form page** so the focused row is on screen.
    ///
    /// A row the page scrolled off its own visible page is a row a person
    /// cannot see and cannot type into: the *Bookmark name* and *Folder* rows
    /// of the *New session* form, the *Target host* and *Target port* rows of
    /// the *Add a tunnel* form, and every colour field of the *Syntax
    /// definition* form were all below the fold and out of the hit map — and
    /// `Tab` did not reach them.
    ///
    /// The **focused row is fully visible**: a row that is half on the screen
    /// is a row whose field is half on the screen.
    pub(crate) fn reveal_form_page_focus(&mut self) -> bool {
        let Some(layout) = self.form_page_layout_now() else {
            return false;
        };
        let Some(focus) = self.modal.as_ref().map(|m| m.focus) else {
            return false;
        };
        let Some(lines) = layout.row_lines.get(focus) else {
            return false;
        };
        // The page's **own** count of the lines that fit — the layout's, and
        // not a second arithmetic here.
        let fit = layout.fit_lines;
        if fit == 0 {
            return false;
        }
        // The scroll that puts the focused row **wholly** on the screen — and
        // the **smallest** one that does, so the page moves as little as the
        // row needs.
        let target = if focus < layout.scroll {
            // The row is **above** the page: the page starts at it.
            focus
        } else {
            // The lines the rows **before** the focused one take, from the
            // page's own first row.
            let mut start = layout.scroll;
            let mut before: usize = layout.row_lines[start..focus].iter().sum();
            while before + lines > fit && start < focus {
                // The row at the top of the page leaves it, and the page moves
                // on by one row.
                before -= layout.row_lines[start];
                start += 1;
            }
            if start == layout.scroll {
                // The row is already on the screen: the page stays where it
                // is.
                return false;
            }
            start
        };
        let target = target.min(layout.max_scroll);
        if target == self.modal_scroll {
            return false;
        }
        self.modal_scroll = target;
        self.request_redraw();
        true
    }

    /// A click on the panel's `ordinal`-th button: choose it and answer with its key.
    ///
    /// Public because [`TerminalApp::click_at`] is not the only pointer path a host
    /// will build — a test and a future touch path both want to press a button without
    /// inventing coordinates — and because "which button" is a question a caller can
    /// ask from the frame's hit map.
    ///
    /// ## The values are collected **before** the wipe
    ///
    /// For the same reason [`TerminalApp::finish_modal`] collects them: a password
    /// dialog's "Connect" is a button press *and* a submission, and
    /// [`TerminalApp::close_modal`] clears every masked field on the way out.
    ///
    /// `None` when the number is not a button — which is also the honest answer for a
    /// click that arrived after the panel was rebuilt, and the panel is left untouched.
    pub fn modal_button_press(&mut self, ordinal: usize) -> Option<String> {
        let button = self.modal.as_mut()?.choose_button(ordinal)?;
        // **The one dispatcher.** The keyboard's `Enter` and a real click
        // must answer a panel's button the same way, so both call
        // `modal_chosen`; this function's job is only to turn an ordinal into
        // the button the person pressed.
        self.modal_chosen(button.clone());
        Some(button)
    }

    /// Whether the click at `hit` completes a double click, and the window's
    /// own bookkeeping.
    ///
    /// ## Why it is a function and not a block of code
    ///
    /// Because "were these two clicks fast enough" is **one** question and the
    /// panel's list items and the window's own controls both ask it — and the
    /// bookkeeping (`last_click`) has to be updated in the same place, or a
    /// click on a list item would leave the window's own double-click state
    /// behind.
    pub(crate) fn clicks_for_hit(&mut self, hit: chrome::Hit) -> Clicks {
        let clicks = clicks_for(
            self.last_click,
            hit,
            Instant::now(),
            self.double_click_window(),
        );
        // **A double click consumes the pair** — the reason the same rule is
        // written out where the chrome's own clicks are handled.
        self.last_click = if matches!(clicks, Clicks::Double) {
            None
        } else {
            Some((hit, Instant::now()))
        };
        clicks
    }

    /// A click on the panel's row at `row`: focus it, and act on it.
    ///
    /// The **caret** of an input row goes where the pointer is, and the
    /// pointer's x is measured against the **painter's** own layout — the
    /// window and the painter must not disagree about where the value is
    /// drawn, or the caret lands a character to the left of the text.
    pub(crate) fn modal_focus_row(&mut self, row: usize, x: f32) {
        // A click on the **password** row is the way to change it: the row is a
        // saved secret, so it opens the change form (or the unlock, while the
        // store is locked) — the same answer as the row's *Change* button. A
        // password field that ignored the click looked broken.
        if let Some(action) = self.secret_row_action(row) {
            self.modal_chosen(action);
            self.request_redraw();
            return;
        }
        let caret = self.modal_caret_at(row, x);
        if let Some(m) = self.modal.as_mut() {
            m.focus_row(row, caret);
        }
        // A click on the *Save as bookmark* box opens and closes the
        // Connect form's **disclosure** — the same answer the space bar
        // gives.
        self.sync_connect_disclosure();
        self.request_redraw();
    }

    /// The button a click on a **secret** row stands for: the panel's own
    /// *Change*/*Set*, or *Unlock* while the store is locked.
    fn secret_row_action(&self, row: usize) -> Option<String> {
        use crate::host_details_dialog::{CHANGE, UNLOCK};
        let modal = self.modal.as_ref()?;
        if !matches!(
            modal.rows.get(row),
            Some(crate::modal::ModalRow::Secret { .. })
        ) {
            return None;
        }
        modal.rows.iter().find_map(|r| match r {
            crate::modal::ModalRow::Buttons { buttons, .. } => buttons
                .iter()
                .find(|b| b.key == CHANGE || b.key == UNLOCK)
                .map(|b| b.key.clone()),
            _ => None,
        })
    }

    /// Begins a shared text-field pointer gesture in a modal or form page.
    pub(crate) fn modal_field_pointer_press(&mut self, row: usize, x: f32) {
        // The **one** rule ([`crate::field::Field::caret_after_click`]): a click
        // on the text puts the caret where it was clicked, and a click on the
        // row's **label** — the space left of the value — puts it at the **end**
        // of the value, the way a browser follows a label click.
        //
        // The old answer was the field's **own** caret, and that was the defect:
        // a click on the label left the caret exactly where it was, so the
        // person saw a focused field whose caret was somewhere else and had no
        // way to say where.
        let caret = self.modal_caret_after_click(row, x).unwrap_or(0);
        let window = self.double_click_window();
        if let Some(modal) = self.modal.as_mut() {
            modal.field_pointer_press(row, caret, x, Instant::now(), window);
        }
        self.request_redraw();
    }

    /// Extends a modal or form-page field selection while the left button is held.
    pub(crate) fn modal_field_pointer_drag(&mut self, x: f32) -> bool {
        let Some(row) = self
            .modal
            .as_ref()
            .and_then(|modal| modal.field_pointer_drag_row())
        else {
            return false;
        };
        let Some(caret) = self.modal_caret_at(row, x) else {
            return false;
        };
        let changed = self
            .modal
            .as_mut()
            .is_some_and(|modal| modal.field_pointer_drag(row, caret));
        if changed {
            self.request_redraw();
        }
        changed
    }

    /// Where the **value** of an input row starts, in pixels from the window's
    /// left edge.
    ///
    /// `None` when the row is not an input row, or is not drawn.
    ///
    /// Public because a test — and a future touch path — has to aim a click
    /// at the value, and the window's own measurer is not the caller's to
    /// rebuild.
    pub fn modal_input_origin(&self, row: usize) -> Option<f32> {
        self.modal_input_layout(row).map(|(_, value_x)| value_x)
    }

    /// The input row's **field band** and where its value starts.
    ///
    /// The band is what the room is measured against, and the room is what the
    /// value's **window** is cut to — the part of a long value that is on the
    /// screen ([`crate::path_field`]). The painter cuts that window from the same
    /// two numbers (the panel's own input painter, `chrome/modal_draw.rs`), so a
    /// click and the caret it moves are read against the text that is actually
    /// drawn.
    fn modal_input_layout(&self, row: usize) -> Option<(chrome::Band, f32)> {
        let (label, kind) = match self.modal_rows().get(row) {
            Some(crate::modal::ModalRow::Input { key, label, .. }) => {
                (label.clone(), chrome::popup_field_kind(key))
            }
            // A **tags row** is a row of removable chips and a **text
            // input** beside them, and the input is the part a person types
            // into — so it is an input row for the caret's sake too.
            Some(crate::modal::ModalRow::Tags { key, label, .. }) => {
                (label.clone(), crate::control_width::kind_for_key(key))
            }
            _ => return None,
        };
        let cfg = self.modal_cfg();
        let m = self.modal_text_measurer(&cfg);
        let l = self.modal_layout(&cfg);
        let dialog_framed = self.dialog_client_band().is_some();
        // A **form page** has its **own** arithmetic: the one label column,
        // the one field width and — in a page too narrow for the column — a
        // field **under** its label. The caret has to be measured against the
        // **same** layout the painter draws with, or it lands a character to
        // the left of the text.
        if self.panel_container == PanelContainer::Page {
            let layout = chrome::form_page_layout(
                l.terminal,
                &self.chrome,
                &m,
                self.modal_rows(),
                self.modal_scroll,
            );
            let band = chrome::form_page_row_band(&layout, &self.chrome, &m, row)?;
            let row_layout = chrome::input_layout_in(
                &m,
                &self.chrome,
                &band,
                kind,
                &label,
                &layout.columns,
                layout.columns.stacked,
            );
            return Some((
                row_layout.field,
                self.tags_input_origin(row, &band, row_layout.value_x, &m),
            ));
        }
        let geo = self.in_modal_frame(|| {
            chrome::modal_geometry_with_help(
                &l,
                &cfg,
                &m,
                self.modal_title(),
                self.modal_rows(),
                self.modal_scroll,
                if dialog_framed {
                    None
                } else {
                    self.modal_origin
                },
                self.popup_help_visible(),
            )
        });
        // A panel with **groups** is a **form**, and it has the form page's
        // **own** arithmetic — the one label column and the one field width —
        // so the caret is measured against the **same** layout the painter
        // draws with.
        if self
            .modal_rows()
            .iter()
            .any(|row| matches!(row, crate::modal::ModalRow::Group(_)))
        {
            let inner_w = (geo.band.w - 2.0 * chrome::modal_pad(&cfg) - geo.rail_w).max(0.0);
            let columns = crate::form_page::form_columns(
                inner_w,
                crate::form_page::form_label_column(self.modal_rows(), &m, &cfg),
                &cfg,
            );
            let band = chrome::modal_row_band(&geo, &cfg, &m, row)?;
            let row_layout = chrome::input_layout_in_popup(
                &m,
                &cfg,
                &band,
                kind,
                &label,
                &columns,
                columns.stacked,
            );
            return Some((
                row_layout.field,
                self.tags_input_origin(row, &band, row_layout.value_x, &m),
            ));
        }
        let band = chrome::modal_row_band(&geo, &cfg, &m, row)?;
        let columns = chrome::input_label_columns(
            self.modal_rows(),
            &m,
            chrome::modal_wrap_width(&l, &cfg),
            &cfg,
        );
        let column = columns.get(row).copied().unwrap_or(0.0);
        let row_layout =
            chrome::input_layout_in_width_popup(&m, &cfg, &band, kind, &label, column, None);
        Some((
            row_layout.field,
            self.tags_input_origin(row, &band, row_layout.value_x, &m),
        ))
    }

    /// Where a **tags row**'s **text input** starts: the value column, after
    /// the chips.
    ///
    /// The chips' geometry is the painter's own, so the input's left edge is
    /// the one the chips end at — and a click in the input cannot land the
    /// caret on a chip.
    fn tags_input_origin(
        &self,
        row: usize,
        band: &chrome::Band,
        value_x: f32,
        m: &chrome::Measurer,
    ) -> f32 {
        let Some(crate::modal::ModalRow::Tags { tags, .. }) = self.modal_rows().get(row) else {
            return value_x;
        };
        chrome::tags_input_origin(m, band, value_x, tags)
    }

    /// The **window** of an input row's value that is on the screen, and where the
    /// row's value begins.
    ///
    /// `None` when the row is not an input row or is not drawn. The two numbers go
    /// together: the window's own characters start at
    /// [`crate::path_field::Window::text_x`] of `value_x`, because a window cut at
    /// its front carries an ellipsis in front of them.
    ///
    /// Public for the reason [`Self::modal_input_origin`] is public: a test — and a
    /// future touch path — has to aim a click at a **character**, and on a long
    /// value the character under the pointer is found in the window and not in the
    /// value's whole length. The painter cuts the same window from the same two
    /// numbers, which is what makes the two agree.
    pub fn modal_input_window(&self, row: usize) -> Option<(f32, crate::path_field::Window)> {
        let (field, value_x) = self.modal_input_layout(row)?;
        let input = match self.modal_rows().get(row) {
            Some(crate::modal::ModalRow::Input { field, .. }) => field,
            _ => return None,
        };
        let cfg = self.modal_cfg();
        let m = self.modal_text_measurer(&cfg);
        let pad = cfg.density.pad_px(cfg.spacing_unit);
        let room = (field.x + field.w - value_x - pad).max(0.0);
        Some((
            value_x,
            crate::path_field::Window::of(&input.display(), input.caret(), room, pad * 0.5, &m),
        ))
    }

    /// The caret a click at `x` would put in the input row at `row`.
    ///
    /// `None` when the row is not an input row, is not drawn, or the click was
    /// **beside** the value rather than in it — a click on the row's *label*
    /// focuses the field and leaves the caret where it was, because moving the
    /// caret to the start of the text is not what a click on the label says.
    ///
    /// An **input** row is resolved in its **window** — the run of the value the
    /// painter drew — and a **tags** row in its whole text, because the chips
    /// before its input are not text and its input is never cut.
    pub fn modal_caret_at(&self, row: usize, x: f32) -> Option<usize> {
        let value_x = self.modal_input_origin(row)?;
        if x < value_x {
            return None;
        }
        let cfg = self.modal_cfg();
        let m = self.modal_text_measurer(&cfg);
        match self.modal_rows().get(row) {
            Some(crate::modal::ModalRow::Input { .. }) => {
                // The **same** window the painter cut, so a click lands on the
                // character **under the pointer** and not on the character that
                // number would be in a value that is not on the screen.
                let (value_x, window) = self.modal_input_window(row)?;
                Some(window.caret_at_x(x, value_x, &|s| m.width(s)))
            }
            // A **tags row**'s input is a field of its own, and it answers a
            // click exactly like every other field in the window: its chips
            // are not text, and its input is never cut.
            Some(crate::modal::ModalRow::Tags { input, .. }) => {
                Some(input.caret_at_x(x, value_x, &|s| m.width(s)))
            }
            _ => None,
        }
    }

    /// Where the caret goes when the person **clicks** at `x` in this row's
    /// field.
    ///
    /// The **one** rule, in [`crate::field::Field::caret_after_click`]: a click
    /// on the text puts the caret where it was clicked, and a click on the row's
    /// **label** — the space left of the value — puts it at the **end** of the
    /// value, the way a browser follows a label click.
    ///
    /// An **input** row answers it in its **window**, because on a value longer
    /// than the field the text under the pointer is the window's and not the
    /// value's head ([`crate::path_field::Window::caret_after_click`] is the same
    /// rule, measured in the run that is on the screen). A **tags** row answers it
    /// in its whole text: its chips are not text, and its input is never cut.
    ///
    /// [`Self::modal_caret_at`] answers the **other** question (is the pointer on
    /// the text at all), and the drag needs that one: a selection that ends
    /// outside the text keeps the boundary it had.
    pub(crate) fn modal_caret_after_click(&self, row: usize, x: f32) -> Option<usize> {
        let origin = self.modal_input_origin(row)?;
        let cfg = self.modal_cfg();
        let m = self.modal_text_measurer(&cfg);
        match self.modal_rows().get(row) {
            Some(crate::modal::ModalRow::Input { field, .. }) => {
                let (value_x, window) = self.modal_input_window(row)?;
                Some(
                    window.caret_after_click(x, value_x, field.value().chars().count(), &|s| {
                        m.width(s)
                    }),
                )
            }
            Some(crate::modal::ModalRow::Tags { input, .. }) => {
                Some(input.caret_after_click(x, origin, &|s| m.width(s)))
            }
            _ => None,
        }
    }

    /// How wide the window's own face draws `text`, in pixels.
    ///
    /// The window's **own** face, because a test that measured the text with
    /// another face would aim its click at a place the window never drew — and
    /// a caret that lands in the wrong place is a caret the panel cannot
    /// explain.
    pub fn modal_text_width(&self, text: &str) -> f32 {
        self.measurer().width(text)
    }

    /// How wide a **panel's** text is drawn: the panel's own size (body size), not
    /// the chrome's.
    pub fn modal_panel_text_width(&self, text: &str) -> f32 {
        chrome::modal_measurer(&self.measurer(), &self.chrome).width(text)
    }
}
impl TerminalApp {
    // --- the parallel dialog ------------------------------

    /// Hands the window what the parallel dialog starts with.
    ///
    /// The same reason the window is handed the **Connect dialog's**
    /// defaults: the form, the ceiling on a selection and the scheduler's
    /// options are all **settings**, and the caller that read them hands them
    /// over.
    pub fn with_parallel_setup(mut self, setup: crate::parallel_dialog::ParallelSetup) -> Self {
        self.parallel_setup = setup;
        self
    }

    /// Hands the window the **runner** a parallel run goes through.
    ///
    /// The window opens no socket and owns no credential store, so the runner
    /// is the caller's — the same arrangement as [`Self::on_open_session`].
    pub fn on_parallel_runner(
        mut self,
        runner: std::sync::Arc<dyn crate::parallel_dialog::HostRunner>,
    ) -> Self {
        self.parallel_runner = Some(runner);
        self
    }

    /// Opens the **parallel dialog**: the hosts, the command and the preview.
    ///
    /// The **same** function the *Tools → Run on many hosts…* row and the
    /// chord `ui.parallel_key` call, so the three cannot open different
    /// panels.
    pub fn open_parallel_dialog(&mut self) -> bool {
        // A run that was closed while it went on is shown again, not replaced.
        if let Some(dialog) = self.kept_parallel.take() {
            let modal = dialog.results_modal();
            self.open_modal(modal, crate::icons::dialog_icon("dialog.parallel"));
            self.parallel = Some(dialog);
            return true;
        }
        let candidates: Vec<emuterra_parallel::Candidate> = self
            .host_facts
            .iter()
            .cloned()
            .map(emuterra_parallel::Candidate::closed)
            .collect();
        let hosts = emuterra_parallel::Hosts::new(candidates, self.parallel_setup.max_hosts);
        let dialog =
            crate::parallel_dialog::ParallelDialog::new(self.parallel_setup.form.clone(), hosts);
        let modal = dialog.modal();
        self.parallel = Some(dialog);
        // The parallel run is a centred **pop-up** and not a tab. Every
        // confirm and every short form is a pop-up; only the big surfaces
        // (Settings, Files, Help, Diagnostics, Commands, About, Home) are
        // tabs.
        self.open_modal(modal, crate::icons::dialog_icon("dialog.parallel"));
        true
    }

    /// Whether the parallel dialog is open.
    pub fn parallel_dialog_is_open(&self) -> bool {
        self.parallel.is_some()
    }

    /// Opens the **host picker** — the checklist of every saved host, grouped
    /// by folder.
    ///
    /// The *Run on many hosts* form's **Hosts** field gets a *Choose…* button,
    /// and the button opens this panel: the hosts the program knows, in their
    /// folders, with a filter and a *Select all* for every group. The hosts
    /// the person ticks fill the field, and the field is still a field —
    /// typing into it still works.
    pub fn open_host_picker(&mut self) -> bool {
        let hosts: Vec<crate::host_picker::PickerHost> = self
            .host_facts
            .iter()
            .map(|facts| {
                let mut host =
                    crate::host_picker::PickerHost::new(facts.alias.clone(), facts.group.clone());
                host.tags.clone_from(&facts.tags);
                host
            })
            .collect();
        if hosts.is_empty() {
            self.note = tr!("status.host-picker-no-hosts");
            return false;
        }
        let picker = crate::host_picker::HostPicker::new(hosts);
        let modal = picker.modal();
        self.host_picker = Some(picker);
        self.open_modal(modal, crate::icons::dialog_icon("dialog.host-picker"));
        true
    }

    /// Whether the **host picker** is open.
    pub fn host_picker_is_open(&self) -> bool {
        self.host_picker.is_some()
    }

    /// The **host picker**'s buttons — the answers the window acts on.
    ///
    /// The picker's own buttons are answered here and **not** by the form
    /// underneath it: a panel's button belongs to that panel, and the form
    /// behind it is not asked.
    pub(crate) fn host_picker_button(&mut self, button: &str) {
        use crate::host_picker as picker;
        if button == picker::CANCEL {
            self.close_host_picker();
            return;
        }
        if button == picker::USE {
            self.use_the_picked_hosts();
            return;
        }
        // The **group's own button** and the hosts' **check boxes**.
        let changed = match self.host_picker.as_mut() {
            Some(picker) => {
                if picker.toggle_group_by_key(button) {
                    true
                } else {
                    picker.toggle_host_by_key(button)
                }
            }
            None => false,
        };
        if !changed {
            return;
        }
        self.rebuild_host_picker();
    }

    /// Takes the **ticked hosts** back to the form that opened the picker.
    ///
    /// The ticked aliases fill the form's **Hosts** field, separated by
    /// spaces — the field's own grammar (the hint under it says so) — and the
    /// form's **preview** answers with the hosts the run will reach.
    pub(crate) fn use_the_picked_hosts(&mut self) {
        let Some(picker) = self.host_picker.take() else {
            return;
        };
        let text = picker.checked().join(" ");
        if let Some(dialog) = self.parallel.as_mut() {
            dialog.apply(&[(
                crate::parallel_dialog::HOSTS_FIELD.to_string(),
                text.clone(),
            )]);
        }
        self.back_to_the_parallel_form();
    }

    /// Goes **back** to the form the picker was opened from.
    ///
    /// The picker's own state goes with it, and the form's state stays where
    /// it was: the picker is a panel **over** the form, not the form itself.
    pub(crate) fn back_to_the_parallel_form(&mut self) {
        let modal = self
            .parallel
            .as_ref()
            .map(crate::parallel_dialog::ParallelDialog::modal);
        match modal {
            Some(modal) => self.open_modal(modal, crate::icons::dialog_icon("dialog.parallel")),
            None => self.close_modal(),
        }
    }

    /// Closes the **host picker** — the way out of it.
    ///
    /// `Esc` and *Cancel* both come here, and both go **back to the form**:
    /// the picker is a panel over the form, and closing it must not take the
    /// form's own state with it.
    pub(crate) fn close_host_picker(&mut self) -> bool {
        if self.host_picker.take().is_none() {
            return false;
        }
        self.back_to_the_parallel_form();
        true
    }

    /// Keeps the **picker** in step with its filter.
    ///
    /// The filter is a live field: every keystroke narrows the list, and the
    /// panel is rebuilt around it — the same rule the *Host manager*'s filter
    /// follows.
    ///
    /// The **check boxes** are copied into the model **first**: they are the
    /// panel's own rows, and a rebuild that lost a tick would untick the host
    /// the person just ticked.
    pub(crate) fn refresh_host_picker(&mut self) {
        if self.host_picker.is_none() {
            return;
        }
        let Some(values) = self.modal.as_ref().map(|modal| modal.submit()) else {
            return;
        };
        let rows = self.modal_rows().to_vec();
        let Some(picker) = self.host_picker.as_mut() else {
            return;
        };
        picker.apply(&values);
        picker.sync_checked(&rows);
        self.rebuild_host_picker();
    }

    /// Rebuilds the **picker's** panel around the model.
    pub(crate) fn rebuild_host_picker(&mut self) {
        let Some(picker) = self.host_picker.as_ref() else {
            return;
        };
        let modal = picker.modal();
        self.replace_modal(modal);
    }

    /// The rows of the run, when the dialog has them.
    pub fn parallel_results(&self) -> Option<&crate::parallel_panel::ResultsView> {
        self.parallel.as_ref().and_then(|dialog| dialog.results())
    }

    /// Keeps the **preview** in step with the fields of the form.
    ///
    /// The list of the hosts the run will reach is the panel's **live** part:
    /// the person types the hosts and the list answers as they type, and the
    /// list is the **crate's own** selection — so what it says is what the run
    /// would do.
    ///
    /// Only the list is rebuilt: the fields keep their text and their caret,
    /// and a panel that rebuilt itself around the caret would put the caret at
    /// the beginning of the field on every keystroke.
    pub(crate) fn refresh_parallel_preview(&mut self) {
        if !self.parallel_dialog_is_open() {
            return;
        }
        let Some(values) = self.modal.as_ref().map(|modal| modal.submit()) else {
            return;
        };
        let Some(dialog) = self.parallel.as_mut() else {
            return;
        };
        // The **form** and the **results** are two shapes of one panel: the
        // form has fields, and the results have the three views.
        let in_results = dialog.results().is_some();
        dialog.apply(&values);
        if in_results {
            let modal = dialog.results_modal();
            self.replace_modal(modal);
            return;
        }
        // The two rows that **answer the hosts row**: the **hint** under it —
        // the field's grammar, or the comma's advice — and the **list** of the
        // hosts the run will reach, whose own empty text says why a refused
        // selection has no rows.
        //
        // The **list** is found by its key and the **hint** by its place: the
        // list carries a key and the hint — a **help line** — carries none, so
        // its place is its name (`HOSTS_HINT_ROW`).
        let row = dialog.preview_row();
        let hint = dialog.hosts_hint();
        let host_count = values
            .iter()
            .find(|(key, _)| key == crate::parallel_dialog::HOSTS_FIELD)
            .map(|(_, hosts)| {
                hosts
                    .split(',')
                    .filter(|host| !host.trim().is_empty())
                    .count()
            });
        if let Some(modal) = self.modal.as_mut() {
            // The **count** is the panel's secondary line under the title,
            // and the title itself is the panel's own name.
            if let Some(count) = host_count {
                let sentence = emuterra_session::tr_counted!(
                    crate::parallel_dialog::TITLE_FOR_KEYS,
                    count,
                    "count" => &count.to_string()
                );
                if let Some(crate::modal::ModalRow::Help(text))
                | Some(crate::modal::ModalRow::Text(text)) =
                    modal.rows.get_mut(crate::parallel_dialog::HOSTS_COUNT_ROW)
                {
                    *text = sentence;
                }
            }
            for existing in modal.rows.iter_mut() {
                if let crate::modal::ModalRow::List { key, .. } = existing {
                    if key == crate::parallel_dialog::PREVIEW_LIST {
                        *existing = row.clone();
                    }
                }
            }
            match modal.rows.get_mut(crate::parallel_dialog::HOSTS_HINT_ROW) {
                Some(crate::modal::ModalRow::Text(text))
                | Some(crate::modal::ModalRow::Help(text)) => *text = hint,
                _ => {}
            }
        }
    }

    /// The panel's buttons, answered by the window.
    ///
    /// The panel **stays open** for every answer but *Cancel* and *Close*: a
    /// refused run must not throw the form away, and a retry is another run
    /// of the same form.
    pub(crate) fn parallel_button(&mut self, button: &str, values: &[(String, String)]) {
        match button {
            crate::parallel_dialog::RUN => self.parallel_run(values),
            crate::parallel_dialog::RETRY => self.parallel_retry(),
            // The **host picker's** door: the checklist of every saved host,
            // grouped by folder.
            crate::parallel_dialog::CHOOSE => {
                self.open_host_picker();
            }
            crate::parallel_dialog::CANCEL | crate::parallel_dialog::CLOSE => {
                self.parallel = None;
                self.close_modal();
            }
            // The **run's own cancel** (QA5C): every target stops, and the
            // queued ones never start.
            crate::parallel_dialog::CANCEL_RUN => {
                self.parallel_cancel_run();
            }
            // The **detail** panel's button goes **back** to the results: the
            // run is not over and the person wants to see the other rows.
            crate::parallel_dialog::BACK => {
                let modal = self
                    .parallel
                    .as_ref()
                    .map(crate::parallel_dialog::ParallelDialog::results_modal);
                if let Some(modal) = modal {
                    self.replace_modal(modal);
                }
            }
            _ => {}
        }
    }

    /// The *Run* button: the values are applied, the preview is checked, and
    /// a run over the threshold asks for a second *Run*.
    pub(crate) fn parallel_run(&mut self, values: &[(String, String)]) {
        let Some(dialog) = self.parallel.as_mut() else {
            return;
        };
        dialog.apply(values);
        let refusal = dialog.refusal().map(str::to_string);
        let hosts = dialog.preview().map(|preview| preview.len()).unwrap_or(0);
        let hosts_text = hosts.to_string();
        let confirmed = dialog.confirm();
        if let Some(refusal) = refusal {
            // The selection names nothing: the panel stays open and the reason
            // goes to the status strip.
            self.note = refusal;
            return;
        }
        if !confirmed {
            self.note = emuterra_session::tr_counted!(
                crate::parallel_dialog::CONFIRM_KEYS,
                hosts,
                "hosts" => &hosts_text
            );
            let modal = dialog.modal();
            self.replace_modal(modal);
            return;
        }
        self.start_parallel_run();
    }

    /// Starts the run the form describes, on a **worker thread**.
    ///
    /// The worker reports through a channel the window drains — the window is
    /// never touched by the worker.
    pub(crate) fn start_parallel_run(&mut self) -> bool {
        let Some(runner) = self.parallel_runner.clone() else {
            self.note = tr!("status.parallel-run-unavailable");
            return false;
        };
        let options = self.parallel_setup.options;
        let job = self
            .parallel
            .as_ref()
            .and_then(|dialog| dialog.job(options));
        let Some(job) = job else {
            self.note = tr!("status.nothing-to-run");
            return false;
        };
        let worker = crate::parallel_dialog::start(runner, job);
        self.parallel_worker = Some(worker);
        if let Some(dialog) = self.parallel.as_mut() {
            dialog.set_results(Vec::new());
            // The run is **going on**: the panel offers *Cancel run* and
            // nothing else (QA5C).
            dialog.set_running(true);
        }
        let modal = self
            .parallel
            .as_ref()
            .map(crate::parallel_dialog::ParallelDialog::results_modal);
        if let Some(modal) = modal {
            self.open_modal(modal, crate::icons::dialog_icon("dialog.parallel"));
        }
        true
    }

    /// Runs the rows that did not succeed, again.
    pub(crate) fn parallel_retry(&mut self) {
        let targets = self
            .parallel
            .as_ref()
            .and_then(|dialog| dialog.results())
            .map(|results| results.retry_failed())
            .unwrap_or_default();
        if targets.is_empty() {
            self.note = tr!("status.nothing-to-retry");
            return;
        }
        let Some(runner) = self.parallel_runner.clone() else {
            self.note = tr!("status.parallel-run-unavailable");
            return;
        };
        let command = self
            .parallel
            .as_ref()
            .map(|dialog| dialog.form().command().to_string())
            .unwrap_or_default();
        let options = self.parallel_setup.options;
        let job = crate::parallel_dialog::ParallelJob {
            targets,
            command,
            options,
        };
        let worker = crate::parallel_dialog::start(runner, job);
        self.parallel_worker = Some(worker);
        if let Some(dialog) = self.parallel.as_mut() {
            dialog.set_results(Vec::new());
            // The **retry** is a run that is going on, like the first one.
            dialog.set_running(true);
        }
        let modal = self
            .parallel
            .as_ref()
            .map(crate::parallel_dialog::ParallelDialog::results_modal);
        if let Some(modal) = modal {
            self.open_modal(modal, crate::icons::dialog_icon("dialog.parallel"));
        }
    }

    /// **Stops the run** — every target, and the queued ones never start.
    ///
    /// The flag is set and the answer is said at once: the driver sees the
    /// flag on its next round and cancels every task, so the rows of a run
    /// that was stopped say `cancelled` (QA5C).
    pub(crate) fn parallel_cancel_run(&mut self) {
        let Some(worker) = self.parallel_worker.as_ref() else {
            self.note = tr!("status.parallel-run-unavailable");
            return;
        };
        worker.cancel();
        self.note = tr!("status.parallel-run-cancelled").to_string();
        self.request_redraw();
    }

    /// Takes what the worker has said and puts it on the screen.
    ///
    /// Called every frame: the worker's rows arrive on a channel, and the
    /// window is the only thing that reads it.
    pub fn drain_parallel(&mut self) -> bool {
        // The panel is under a question: the rows wait in the channel.
        if self.parked.is_some() {
            return false;
        }
        let Some(worker) = self.parallel_worker.as_mut() else {
            return false;
        };
        let mut rows = Vec::new();
        let mut done = false;
        let changed = worker.drain(&mut rows, &mut done);
        if done {
            self.parallel_worker = None;
        }
        // The panel is closed: the rows go to the kept run, and its end is said.
        if let Some(dialog) = self.kept_parallel.as_mut() {
            if changed {
                dialog.set_results(rows);
            }
            if done {
                dialog.set_running(false);
                self.say_parallel_outcome();
            }
            return changed;
        }
        if done {
            if let Some(dialog) = self.parallel.as_mut() {
                // The run is **over**: the panel offers *Close* and *Retry*
                // again (QA5C).
                dialog.set_running(false);
            }
        }
        if !changed {
            return false;
        }
        if let Some(dialog) = self.parallel.as_mut() {
            dialog.set_results(rows);
        }
        let modal = self
            .parallel
            .as_ref()
            .map(crate::parallel_dialog::ParallelDialog::results_modal);
        if let Some(modal) = modal {
            self.replace_modal(modal);
        }
        true
    }

    /// Says how a run that ended behind a closed panel went: a notice with the
    /// counts, and every failed host's whole reason in the status details.
    fn say_parallel_outcome(&mut self) {
        let Some(results) = self.kept_parallel.as_ref().and_then(|d| d.results()) else {
            return;
        };
        let results = results.results();
        let failed: Vec<String> = results
            .iter()
            .filter(|r| !r.state.is_ok())
            .map(|r| format!("{}: {} {}", r.target.alias(), r.state, r.stderr.trim()))
            .collect();
        let summary = tr!(
            "notice.run-finished",
            "ok" => &(results.len() - failed.len()).to_string(),
            "failed" => &failed.len().to_string()
        );
        if !failed.is_empty() {
            self.remember_event(format!("{summary}\n{}", failed.join("\n")));
        }
        self.raise_notice(crate::notice::NoticeKind::Fact, summary);
    }

    /// The panel's buttons, as `(ordinal, row, label)`, in the order the hit map numbers
    /// them.
    ///
    /// The projection a test uses to find a button's pixel without duplicating the
    /// walk — `Modal::button_at` owns the numbering and this asks it.
    pub fn modal_buttons(&self) -> Vec<(usize, usize, String)> {
        let Some(modal) = self.modal.as_ref() else {
            return Vec::new();
        };
        (0..modal.button_count())
            .filter_map(|n| modal.button_at(n).map(|(row, _, key)| (n, row, key)))
            .collect()
    }

    /// Applies one key to the panel, and reports whether the panel used it.
    ///
    /// ## `true` means the key must not reach anything else
    ///
    /// For the reason [`Self::search_press`] gives, and it is worse here: a help panel
    /// lists what a person presses, and a window that also **ran** `Ctrl+Q` while they
    /// were reading it would close on the key the panel had just told them was safe.
    pub fn modal_press(&mut self, key: Key) -> bool {
        if self.focus != Focus::Modal {
            return false;
        }
        if key.code == KeyCode::F(1) && !key.ctrl && !key.alt && !key.shift {
            self.toggle_popup_help();
            return true;
        }
        // The **sheet's tab chord**: `Ctrl`+`Tab` moves the sheet's tab and
        // **not** the window's sessions — the open panel owns the chord
        // while it is open. It is **before** the field chords and before
        // the panel's own keys, because a chord that two things answer is a
        // chord that answers differently depending on which one is asked
        // first.
        if self.sheet_is_on_screen() {
            if let Some(delta) = Self::sheet_tab_chord(key) {
                self.sheet_move_tab(delta);
                return true;
            }
        }
        // The **server keys** dialog owns Delete, Ctrl+C on a key row and the
        // Escape that goes back from its sub-forms.
        if self.remote_keys_press(key) {
            return true;
        }
        // The **field chords** are the field's, wherever it is: a modal input
        // has the same `Ctrl+A`, `Ctrl+C`, `Ctrl+V` and `Ctrl+X` as quick
        // connect, and they must not fall through to the panel's own rows (a
        // `Ctrl+A` on a select is not a select-all). When the focused row is
        // not an input the panel still owns the key and consumes it.
        // A word or text-end chord on a row that is not a field is not a field's.
        let text_focused = self
            .modal
            .as_mut()
            .is_some_and(|m| m.focused_text_field_mut().is_some());
        let chord =
            field_chord(key).filter(|chord| text_focused || !matches!(chord, FieldChord::Edit(_)));
        if let Some(chord) = chord {
            let mut note = None;
            {
                let TerminalApp {
                    modal, clipboard, ..
                } = self;
                if let Some(panel) = modal.as_mut() {
                    if let Some(field) = panel.focused_text_field_mut() {
                        note = apply_field_chord(field, chord, clipboard.as_mut()).note;
                    }
                }
            }
            if let Some(note) = note {
                self.note = note;
            }
            // A chord that changed the field changed the **value** too — and
            // the value is the model's.
            self.sync_connect_disclosure();
            self.sync_sheet_tab();
            self.syntax_editor_sync_section();
            self.sync_sheet_value(self.modal_focus(), SheetChange::Text);
            self.request_redraw();
            return true;
        }
        // The **command palette**'s arrows and `Enter` belong to its list even
        // while the search field has the keyboard.
        if self.command_palette.is_some() {
            match key.code {
                KeyCode::Up | KeyCode::Down => {
                    let delta: isize = if key.code == KeyCode::Up { -1 } else { 1 };
                    if let Some(m) = self.modal.as_mut() {
                        m.list_move(1, delta);
                    }
                    self.request_redraw();
                    return true;
                }
                KeyCode::Enter => {
                    let index = match self.modal.as_ref().and_then(|m| m.rows.get(1)) {
                        Some(crate::modal::ModalRow::List { selected, .. }) => *selected,
                        _ => 0,
                    };
                    self.command_palette_run(index);
                    return true;
                }
                _ => {}
            }
        }
        // The panel's own keys first: `Esc` closes, `Enter` submits (and a read-only
        // panel has nothing to submit, so `Modal::key` answers `Close`). `None` — a
        // chord no field owns, `Ctrl`+`C` among them — is left to the scroll keys below,
        // so `Ctrl`+wheel and `Ctrl`+arrows still work over a panel.
        //
        // **The Settings panel's own `Enter` arm is gone**: the panel is retired, and
        // the page is a tab whose keys arrive through [`Self::settings_page_press`]. No
        // purpose is left that means "write the focused row", so this is `Modal`'s own
        // submit for every panel again. An **open list** owns the keyboard while it is
        // open: the arrows move the highlight, `Enter` chooses, `Esc` closes and every
        // other key is swallowed. It is answered **before** the panel's own keys,
        // because a list that let a key through would send it to the panel behind it.
        if self.panel_select_popup_key(&key) {
            return true;
        }
        if let Some(field_key) = field_key(key) {
            // The editor's **slot** row is read **before** the key is applied
            // and **after** it is: naming another slot loads that slot, and
            // the load has to know that the value changed. It is read **only**
            // when the editor is the open panel — a password prompt has no
            // slot row, and an answer to a question is not worth an
            // allocation per keystroke.
            let slot_before = if self.syntax_editor_is_open() {
                self.syntax_editor_slot()
            } else {
                String::new()
            };
            // The outcome and the values are read **together**, before anything is
            // closed: `finish_modal` wipes the masked fields on the way out, and a
            // prompt's answer is the value in one of them. Reading the values from the
            // panel a line after the panel is gone would submit the empty string.
            let outcome = self.modal.as_mut().map(|modal| modal.key(field_key));
            self.remember_popup_disclosure();
            self.sync_install_key_fields();
            // The Connect form's **disclosure** — the bookmark's own two
            // fields follow the *Save as bookmark* box (the popup rule).
            self.sync_connect_disclosure();
            // The **sheet's** own state is copied out of the panel after a key
            // that changed it: the strip's
            // selection and the field's typed value are the **model's**, and
            // the model is what the foot writes. It is done **before** the
            // outcome is answered, so a commit writes what the person typed.
            self.sync_sheet_tab();
            self.sync_sheet_value(self.modal_focus(), sheet_change(field_key));
            // The **syntax editor's section** is copied out the same way the
            // sheet's strip is: the selector's answer is the window's
            // draft's, and the rows that come with a switch are the draft's
            // — so the switch happens **before** the outcome is answered and
            // the reveal below measures the panel that is actually on the
            // screen.
            self.syntax_editor_sync_section();
            // A **pop-up** that scrolls shows the row the keyboard is on: a
            // `Tab` into a row below the fold has to bring the row on the
            // screen, or the keyboard is on a row nobody can see. The pop-ups
            // that scroll are the ones whose content does not fit (the *Syntax
            // definition* at 800×600, the *New session* form, the *Host
            // manager*).
            self.reveal_modal_focus();
            return self.panel_outcome(outcome, &slot_before);
        }
        // `Up`/`Down`/`PageUp`/`PageDown` move the panel, and **not** the rows: these
        // two panels are read-only, so a row focus would be a caret blinking against
        // a line of text with nothing to type into.
        if self.panel_scroll_key(key) {
            self.request_redraw();
        }
        // The panel's **own** list answers `Up`/`Down` with a **selection**,
        // and the selection is the shell the panel is about — so the panel
        // is rebuilt when it changed. It comes **after** the scroll keys,
        // because those are the keys that move the selection.
        self.refresh_shell_integration();
        true
    }

    /// What the panel's **outcome** means.
    ///
    /// One function for the two containers: the outcome is the panel's, and
    /// the panel's answers do not change with the container.
    ///
    /// ## The one difference
    ///
    /// What **`Close`** means. A **sheet's** close is a dismissal — the panel
    /// is gone. A **page's** close is the keyboard going **back to the
    /// terminal**, with the page still shown: a modal's
    /// `Esc` cancels, and a page has nothing to cancel.
    pub(crate) fn panel_outcome(
        &mut self,
        outcome: Option<crate::modal::ModalOutcome>,
        slot_before: &str,
    ) -> bool {
        match outcome {
            None | Some(crate::modal::ModalOutcome::Keep) => {
                // The **checklist's** check boxes are copied into the model
                // **before** anything rebuilds the page:
                // the decision is the model's, and a rebuild that came first
                // would put the old ticks back.
                self.sync_panel_models();
                // A **list** answers `Enter` with an **activation**, and the
                // panel holds it until the window queues it — `ModalOutcome`
                // is matched exhaustively here, so a new variant would have
                // been a change in this file.
                //
                // The activation is taken **before** the filter refresh,
                // because a rebuild replaces the panel and the activation
                // would be lost with it.
                let activation = self.modal.as_mut().and_then(|m| m.take_activation());
                if self.syntax_editor_is_open() {
                    let slot_after = self.syntax_editor_slot();
                    self.syntax_editor_load_slot(slot_before, &slot_after);
                }
                // The manager's and the checklist's **filter** is a live field —
                // every keystroke narrows the list — so the panel is rebuilt
                // around it. The same refresh follows a pointer edit of a row
                // ([`Self::refresh_panel_views`]).
                self.refresh_panel_views();
                if let Some(a) = activation {
                    // The **shell-integration panel** answers an activation
                    // by choosing the shell — and the panel is rebuilt
                    // around it, because the diff and the snippet are about
                    // that shell.
                    if a.key == crate::shell_integration_dialog::SHELLS_KEY
                        && self.shell_integration_is_open()
                    {
                        self.shell_integration_activation(a.index);
                        return true;
                    }
                    // The **AI palette** answers an activation by choosing
                    // the action — and **nothing is sent**.
                    if a.key == crate::ai_palette::LIST_KEY {
                        self.ai_palette_activation(a.index);
                        return true;
                    }
                    if a.key == crate::command_palette::LIST_KEY {
                        self.command_palette_run(a.index);
                        return true;
                    }
                    // The **keybindings panel** answers an activation by
                    // **keeping the panel open** — the row is already the
                    // chosen one, and the *Record* button is what starts a
                    // recording. An activation that closed the panel would
                    // take the recording with it.
                    if self.keybindings_page_is_shown() && a.key == LIST_KEY {
                        self.note = tr!("keybindings-dialog.press-record").to_string();
                        self.request_redraw();
                        return true;
                    }
                    // The **Files tab**'s remote list — the same answer as
                    // the double click's.
                    if self.files_activation(&a.key, a.index) {
                        return true;
                    }
                    // A row of the **results** opens the host's **whole**
                    // output — the table shows the five facts, and the
                    // detail shows what the host said.
                    if self.modal_purpose() == Some(crate::modal::ModalPurpose::MoveToWindow)
                        && a.key == MOVE_WINDOWS_LIST
                    {
                        self.move_to_window_chosen(a.index);
                        return true;
                    }
                    if self.modal_purpose() == Some(crate::modal::ModalPurpose::MoveToWindow)
                        && a.key == SPLIT_BOOKMARK_LIST
                    {
                        self.split_bookmark_chosen(a.index);
                        return true;
                    }
                    if self.parallel_dialog_is_open()
                        && a.key == crate::parallel_dialog::RESULTS_LIST
                    {
                        let modal = self
                            .parallel
                            .as_ref()
                            .and_then(|dialog| dialog.detail_modal(a.index));
                        if let Some(modal) = modal {
                            self.replace_modal(modal);
                        }
                        return true;
                    }
                    if self.host_picker_is_open()
                        && a.key.starts_with(crate::host_picker::GROUP_PREFIX)
                    {
                        self.host_picker_button(&a.key);
                        return true;
                    }
                    self.finish_modal(crate::modal::ModalResult::Activated {
                        key: a.key,
                        index: a.index,
                    });
                    return true;
                }
                // The panel **kept** the key: it was applied and the panel is
                // still there. The shell-integration panel is rebuilt, because
                // its model is the panel's own — and the key is **consumed**:
                // a sheet has the keyboard.
                self.refresh_shell_integration();
                true
            }
            Some(crate::modal::ModalOutcome::Close) => {
                // The **host picker** is a panel **over** the form that
                // opened it: `Esc` goes **back to the form**, and the
                // form's own state stays where it was.
                if self.host_picker_is_open() {
                    self.close_host_picker();
                    return true;
                }
                // A **sheet's** close is a dismissal; a **page's** close is the
                // keyboard going back to the terminal, with the page still
                // shown.
                if self.panel_container == PanelContainer::Page {
                    self.page_escape();
                } else {
                    self.finish_modal(crate::modal::ModalResult::Cancelled);
                }
                true
            }
            Some(crate::modal::ModalOutcome::Submit) => {
                let values = self
                    .modal
                    .as_ref()
                    .map(crate::modal::Modal::submit)
                    .unwrap_or_default();
                // The **tree's prompt**: `Enter` is **OK** — the same as
                // the button, because a form that answers differently
                // depending on how it was submitted has two answers to one
                // question.
                if self.tree_prompt_is_open() {
                    self.tree_prompt_submit(values);
                    return true;
                }
                // The **folder** a drop asked for: the panel is **not**
                // closed and the values are **not** queued — the folder is
                // the question's own answer.
                if self.drop_prompt_is_open() {
                    self.drop_prompt_submit(values);
                    return true;
                }
                // The **sheet**: `Enter` in a field submits **nothing** —
                // no write, no closed panel, no second dialog. The **foot**
                // is the one place `Enter` answers, and a value typed into
                // a field is pending until the foot says so. A field that
                // committed on `Enter` would make the sheet's own *OK* and
                // *Apply* two of three ways to do the same thing.
                if self.sheet_is_on_screen() {
                    return true;
                }
                // The **host panel**'s form: the two typed passwords. The
                // panel is **not** closed and the values are **not** queued
                // — a `ModalResult` would carry them in a `String` that a
                // `Debug` would print.
                if self.host_panel_is_open() {
                    self.host_panel_submit(values);
                    return true;
                }
                // The **form before a run**: `Enter` in the *Key* row is
                // "this key" — the run starts.
                if self.key_setup_is_open() {
                    self.start_key_run(&values);
                    return true;
                }
                // The **folder key** panel: `Enter` in the file row is
                // *Use this file*.
                if self.folder_key_is_open() {
                    self.folder_key_button(crate::folder_key_dialog::USE_FILE, &values);
                    return true;
                }
                // The **host manager**: `Enter` is the panel's **default
                // button** — the one the brackets mark — and not "apply the
                // filter": the filter is already live, and a person who
                // presses `Enter` in it means "do what this panel's default
                // does".
                //
                // The **import checklist** keeps the old rule (`Enter` in the
                // filter is not an answer): its default is *Import…*, and a
                // stray `Enter` in a filter must not start an import.
                if self.import_list_is_open() {
                    self.refresh_list_filter();
                    return true;
                }
                // The **host picker**: `Enter` in the filter is not an answer,
                // and the panel stays open.
                //
                // It is asked **before** the form under it, for the reason the
                // picker's own buttons are answered before the form's: the
                // picker is a panel **over** the form, and a panel's answer is
                // the panel's own.
                if self.host_picker_is_open() {
                    self.refresh_host_picker();
                    return true;
                }
                // The **parallel dialog**: `Enter` is the panel's **default
                // button** — *Run* — and not "close the form": a form that
                // answered differently depending on how it was submitted
                // would have two answers to one question, and the old answer
                // (the panel closed and nothing ran) was the worse of the
                // two.
                if self.parallel_dialog_is_open() {
                    if let Some(button) = self.modal_default_button() {
                        self.modal_chosen(button);
                        return true;
                    }
                }
                // The **preset forms**: `Enter` is **Save** / **Create** —
                // the key a person presses everywhere else must not throw
                // the work away.
                if self.preset_dialog_is_open() {
                    let button = if self.preset_save_is_open() {
                        crate::preset_dialog::SAVE
                    } else {
                        crate::preset_dialog::CREATE
                    };
                    self.preset_button(button.to_string(), values);
                    return true;
                }
                // The **syntax editor** is a form, and `Enter` is its
                // **Save**. A form that threw away everything a person
                // typed when they pressed the key they press everywhere
                // else is a form that loses work — and the work is a
                // definition they wrote by hand.
                //
                // The **buttons row** is not here: a button row answers
                // `Chosen` above, and the button under the caret is the
                // one that is pressed.
                if self.syntax_editor_is_open() {
                    self.syntax_editor_button("save".to_string(), values);
                    return true;
                }
                // The **Connect dialog**: `Enter` is **Connect**, the same
                // as the button — a form that answered differently
                // depending on how it was submitted would have two answers
                // to one question. The panel stays open when a value is
                // refused.
                if self.connect_dialog_is_open() {
                    self.connect_dialog_submit(values);
                    return true;
                }
                if self.keygen_dialog_is_open() {
                    self.keygen_dialog_button(crate::keygen_dialog::GENERATE, values);
                    return true;
                }
                // The **tunnels' form**: `Enter` is **Add**, the same as
                // the button — a form that answered differently depending
                // on how it was submitted would have two answers to one
                // question. The panel **stays open** when a value is
                // refused.
                if self.tunnel_panel_is_open() {
                    self.tunnel_button(crate::tunnel_form::ADD, &values);
                    return true;
                }
                // The **macro name panel**: `Enter` is **Record**, the same
                // as the button — a form that answered differently
                // depending on how it was submitted would have two answers
                // to one question. The panel **stays open** when the name
                // is refused.
                if self.macro_dialog_is_open() {
                    self.macro_dialog_button(MACRO_RECORD_BUTTON, values);
                    return true;
                }
                // The **macro edit panel**: `Enter` is **Save**, the same as
                // the button, and the panel **stays open** when the name is
                // refused.
                if self.macro_edit_is_open() {
                    self.macro_edit_button(MACRO_SAVE_BUTTON, values);
                    return true;
                }
                // The **step editor**: `Enter` in a field **applies** the field
                // to the selected step (it does not save the macro — *Save* is
                // the button), and the panel stays open.
                if self.macro_steps_is_open() {
                    self.macro_steps_sync(true);
                    return true;
                }
                if self.macro_export_is_open() {
                    self.macro_export_button(MACRO_EXPORT_BUTTON, values);
                    return true;
                }
                // The **file-operation panels**: `Enter` is the panel's own
                // button — the same answer the button gives, because a form
                // that answered differently depending on how it was
                // submitted would have two answers to one question.
                if self.file_ops_is_open() {
                    let button = self
                        .file_ops
                        .as_ref()
                        .map(|op| op.default_button())
                        .unwrap_or(crate::file_ops_dialog::CANCEL);
                    self.file_ops_button(button, &values);
                    return true;
                }
                // The **sync panel**: `Enter` is the panel's own button —
                // the same answer the button gives.
                if self.sync_panel_is_open() {
                    self.sync_button(crate::sync_dialog::COMPARE, &values);
                    return true;
                }
                self.finish_modal(crate::modal::ModalResult::Submitted(values));
                true
            }
            Some(crate::modal::ModalOutcome::Chosen(button)) => self.modal_chosen(button),
        }
    }

    /// The **form page**'s keys — the page's own, and only its own.
    ///
    /// A page is not a keyboard trap, and the terminal behind a page is still
    /// running, so a person reading a form can still type a command.
    ///
    /// ## `Esc`
    ///
    /// It gives the keyboard **back to the terminal** and it does **not** close
    /// the page: a modal's `Esc` cancels, and a page has
    /// nothing to cancel. What the person typed **stays** — nothing was
    /// cancelled.
    pub fn form_page_press(&mut self, key: emuterra_termcore::Key) -> bool {
        if !self.form_page_is_shown() {
            return false;
        }
        // An **open list** owns the keyboard while it is open: the arrows move
        // the highlight, `Enter` chooses, `Esc` closes and every other key is
        // swallowed. It is answered **before** the page's own keys, because a
        // list that let a key through would send it to the page behind it.
        if self.panel_select_popup_key(&key) {
            return true;
        }
        // `Esc` gives the keyboard **back**. It is answered **before** the
        // panel's own keys, because the page's rule and the panel's rule are
        // two different rules.
        if key.code == emuterra_termcore::KeyCode::Escape && !key.ctrl && !key.alt {
            self.page_escape();
            return true;
        }
        // The **field's chords** (`Ctrl+A`, `Ctrl+C`, `Ctrl+V`, `Ctrl+X`) are
        // the field's — but only while a field has the keyboard. A page whose
        // focused row is a list must not swallow `Ctrl+C`.
        if let Some(chord) = field_chord(key) {
            if !self.form_page_focused_row_is_a_field() {
                return false;
            }
            let mut note = None;
            {
                let TerminalApp {
                    modal, clipboard, ..
                } = self;
                if let Some(panel) = modal.as_mut() {
                    if let Some(field) = panel.focused_text_field_mut() {
                        note = apply_field_chord(field, chord, clipboard.as_mut()).note;
                    }
                }
            }
            if let Some(note) = note {
                self.note = note;
            }
            self.sync_sheet_value(self.modal_focus(), SheetChange::Text);
            self.request_redraw();
            return true;
        }
        // The panel's own keys. The page takes a key **only** when its focused
        // row wants it — and every other key goes on to the terminal behind it.
        let Some(field_key) = field_key(key) else {
            // The **scroll** keys: `Up`/`Down` walk the page's rows and
            // `PageUp`/`PageDown` scroll them.
            if self.panel_scroll_key(key) {
                self.request_redraw();
                return true;
            }
            // A **field** owns **every** key while it has the keyboard: a key
            // the field does not understand is swallowed here and never
            // reaches the shell behind the page. The page's own rule is that
            // every other key reaches the terminal — and a field's row is not
            // "every other row".
            if self.form_page_focused_row_is_a_field() {
                return true;
            }
            return false;
        };
        if !self.form_page_wants(field_key) {
            return false;
        }
        // The **slot** the editor names before the key is applied and after it
        // is: naming another slot loads that slot, and the load has to know
        // that the value changed.
        let slot_before = if self.syntax_editor_is_open() {
            self.syntax_editor_slot()
        } else {
            String::new()
        };
        // The outcome and the values are read **together**, before anything is
        // closed: `finish_modal` wipes the masked fields on the way out, and a
        // prompt's answer is the value in one of them.
        let outcome = self.modal.as_mut().map(|modal| {
            // A page has no close control to stop on.
            modal.set_close_stop(false);
            modal.key(field_key)
        });
        self.sync_sheet_tab();
        self.sync_sheet_value(self.modal_focus(), sheet_change(field_key));
        // The page **scrolls to the focused row**: a `Tab` into a row below
        // the fold has to bring the row on the screen, or the keyboard is on
        // a row nobody can see.
        self.reveal_form_page_focus();
        self.panel_outcome(outcome, &slot_before)
    }

    /// Whether the form page's **focused row** wants this key.
    ///
    /// The page's own rule: the focused row takes the keys it needs, and
    /// **every other key reaches the terminal behind the page**.
    pub(crate) fn form_page_wants(&self, key: crate::field::FieldKey) -> bool {
        use crate::field::FieldKey;
        match key {
            // The structural keys are the page's own: `Tab` walks its rows,
            // `Enter` is the panel's answer, and `Esc` gives the keyboard
            // back.
            FieldKey::Tab | FieldKey::BackTab | FieldKey::Submit | FieldKey::Cancel => true,
            // Everything else belongs to the **focused row**, and only to it.
            _ => self.form_page_focused_row_wants(key),
        }
    }

    /// Whether the form page's **focused row** wants this key.
    ///
    /// A **field** takes the text and the caret; a **select** takes its two
    /// arrows and the space; a **choice** takes the space; a **list** takes
    /// the two ends. Everything else — a heading, a line of text, a status —
    /// takes nothing, and a key it does not want reaches the terminal behind
    /// the page.
    pub(crate) fn form_page_focused_row_wants(&self, key: crate::field::FieldKey) -> bool {
        use crate::field::FieldKey;
        use crate::modal::ModalRow;
        let Some(panel) = self.modal.as_ref() else {
            return false;
        };
        let Some(row) = panel.rows.get(panel.focus) else {
            return false;
        };
        match row {
            // A **field**: the text, the caret and the deletion are its own.
            ModalRow::Input { .. } | ModalRow::Secret { .. } => matches!(
                key,
                FieldKey::Char(_)
                    | FieldKey::Backspace
                    | FieldKey::Delete
                    | FieldKey::Left
                    | FieldKey::Right
                    | FieldKey::SelectLeft
                    | FieldKey::SelectRight
                    | FieldKey::SelectHome
                    | FieldKey::SelectEnd
                    | FieldKey::Home
                    | FieldKey::End
            ),
            // A **select**: the two arrows and the space step the value.
            ModalRow::Select { .. } => {
                matches!(key, FieldKey::Left | FieldKey::Right | FieldKey::Char(' '))
            }
            // A **choice**: the space turns it.
            ModalRow::Choice { .. } => matches!(key, FieldKey::Char(' ')),
            // A **list**: the two ends of the list.
            ModalRow::List { .. } => matches!(key, FieldKey::Home | FieldKey::End),
            // A **buttons row**: the two arrows move the **selected** button,
            // and the space moves it on — the panel's own rule
            // ([`crate::modal::Modal::key`]), and the page's rule is the
            // panel's rule.
            ModalRow::Buttons { .. } => {
                matches!(key, FieldKey::Left | FieldKey::Right | FieldKey::Char(' '))
            }
            // The rest takes nothing but the keys answered above.
            _ => false,
        }
    }

    /// Whether the form page's **focused row** is a **field** — the row that
    /// takes the text and the caret.
    pub(crate) fn form_page_focused_row_is_a_field(&self) -> bool {
        use crate::modal::ModalRow;
        let Some(panel) = self.modal.as_ref() else {
            return false;
        };
        matches!(
            panel.rows.get(panel.focus),
            Some(ModalRow::Input { .. }) | Some(ModalRow::Secret { .. })
        )
    }

    /// One **button** of the open panel, whichever door pressed it.
    ///
    /// The keyboard's `Enter` and a real click have to answer the same way:
    /// this is the one dispatcher for `ModalOutcome::Chosen`, and
    /// `modal_press` and `modal_button_press` both call it. Two copies of the
    /// chain is how the click path lost the *Keybindings…*, *Generate*,
    /// *Import* and *Close* answers while the keyboard kept them.
    pub(crate) fn modal_chosen(&mut self, button: String) -> bool {
        // The **pickers** (*Move to window…*, *Split to a bookmark…*): the
        // foot's primary answers the chosen row and *Cancel* changes nothing.
        if self.modal_purpose() == Some(crate::modal::ModalPurpose::MoveToWindow) {
            self.picker_button(&button);
            return true;
        }
        if self.modal_purpose() == Some(crate::modal::ModalPurpose::TypedSshOffer) {
            self.typed_ssh_offer_button(&button);
            return true;
        }
        // The **status details** panel: its buttons are answers the window
        // acts on — *Copy* puts the whole text on the clipboard, *Cancel*
        // closes the panel.
        if button.starts_with("status-details-") {
            self.status_details_button(&button);
            return true;
        }
        let values = self
            .modal
            .as_ref()
            .map(crate::modal::Modal::submit)
            .unwrap_or_default();
        // A **link** answers with its **destination**, and the destination
        // is followed the same way the click follows it — the keyboard and
        // the pointer are two doors to one answer.
        if self.host_picker_is_open() && button.starts_with(crate::host_picker::GROUP_PREFIX) {
            self.host_picker_button(&button);
            return true;
        }
        if self.session_sheet.is_some() && self.follow_sheet_link(&button) {
            return true;
        }
        // The **sheet's** typed values are the model's before any button is
        // answered: a click on the foot writes
        // what the person typed, and the pointer's door and the keyboard's
        // door answer alike. The values were copied when they were typed —
        // this copy is the **tab's**, which a button can have moved.
        self.sync_sheet_tab();
        // The edit-conflict panel is an edit answer, not a generic modal
        // result: closing it without routing the choice leaves the edit worker
        // waiting with its private copy open.
        if self.edit_panel_is_open() && self.edit_button(&button, &values) {
            return true;
        }
        // The **file-operation panels**: the buttons are answers the window
        // acts on.
        if self.file_ops_is_open() && self.file_ops_button(&button, &values) {
            return true;
        }
        // The **updater's panel**: the buttons are answers the window acts
        // on, and the panel stays open for all of them.
        if self.crash_panel_is_open() && self.crash_panel_button(&button) {
            return true;
        }
        if self.update_panel_is_open() && self.update_panel_button(&button) {
            return true;
        }
        // The **tree's prompt**: the panel stays open when the answer is
        // refused, and the window acts on the press.
        if self.tree_prompt_is_open() {
            self.tree_prompt_button(&button, values);
            return true;
        }
        // The **folder** a drop asked for: the buttons are answers the
        // window acts on.
        if self.drop_prompt_is_open() {
            self.drop_prompt_button(&button, values);
            return true;
        }
        // The "no AI profile" panel's button goes to Settings → AI.
        if button == crate::ai_palette::NO_PROFILE_SETTINGS {
            self.close_modal();
            self.show_settings_page_section("AI");
            return true;
        }
        // The **paste panel**: the panel asks about the paste and the
        // window acts on the answer — *Paste*, *Paste without the newlines*
        // or *Cancel*.
        if self.paste_dialog_is_open() {
            self.paste_dialog_button(&button);
            return true;
        }
        // The **AI suggestion panel**: the panel asks what to do with the
        // model's command, and the window acts on the answer — *Run here*,
        // *Copy*, *Edit…* or *Reject*. `Enter` on the buttons row is the
        // **default** button, which is *Reject*.
        if self.ai_panel_is_open() {
            self.ai_panel_button(&button, values);
            return true;
        }
        // The **`OSC 52` panel**: the panel asks about a clipboard the
        // server wants to set, and the window acts on the answer — *Accept*
        // or *Cancel*.
        if self.osc52_dialog_is_open() {
            self.osc52_button(&button);
            return true;
        }
        // The **copy panel**: the copy is over the limit, and the window
        // acts on the answer — *Copy* or *Cancel*.
        if self.copy_dialog_is_open() {
            self.copy_dialog_button(&button);
            return true;
        }
        // The **host panel**'s buttons: the panel stays open and the window
        // acts on the press.
        if self.host_panel_is_open() {
            self.host_panel_button(button);
            return true;
        }
        // The **import checklist**: the sheet stays open and the window
        // acts on the press. Its buttons carry a **prefix**, and the prefix is stripped here — the checklist's
        // own handler answers for the checklist.
        if self.import_list_is_open() {
            let key = button
                .strip_prefix(crate::import_dialog::PREFIX)
                .map(str::to_string)
                .unwrap_or(button);
            self.import_button(key, values);
            return true;
        }
        // It is the program's **own** confirm panel, and *Cancel* is its
        // default.
        if self.conflict_dialog.is_some() {
            self.conflict_dialog_answered(&button, &values);
            return true;
        }
        if self.speed_dialog_is_open() {
            self.speed_dialog_answered(&button, &values);
            return true;
        }
        if self.transfer_confirm_is_open() {
            self.transfer_confirm_answered(&button, &values);
            return true;
        }
        if self.pending_keybinding_reset.is_some() {
            self.keybindings_reset_answered(button == crate::tree_menu::OK);
            return true;
        }
        // The **Connect dialog**: the panel stays open for *Connect* — a
        // refused value must not throw the form away — and closes for
        // *Cancel*.
        if self.connect_dialog_is_open() {
            self.connect_dialog_button(button, values);
            return true;
        }
        // The step that asks **where** the hosts come from: it stays open
        // when the load failed, so the path can be corrected.
        if self.import_source_is_open() {
            self.import_source_button(button, values);
            return true;
        }
        // The **Export sessions** panel: it stays open when the export was
        // refused, so the file can be corrected.
        if self.export_dialog_is_open() {
            self.export_dialog_button(&button, &values);
            return true;
        }
        // The **preset forms**: the panel stays open and the window acts on
        // the press.
        if self.preset_dialog_is_open() {
            self.preset_button(button, values);
            return true;
        }
        // The **server keys** dialog: its buttons are answers the window acts
        // on, and the panel stays open for all of them but *Close*.
        if self.remote_keys_is_open() {
            self.remote_keys_button(&button, &values);
            return true;
        }
        // The **rotation**: the panel is closed and the worker keeps
        // running — a rotation that is half way cannot be cancelled by a
        // button. The **form before a run**.
        if self.key_setup_is_open() {
            if button == crate::rotate_dialog::BROWSE {
                self.browse_for_key();
            } else if button == crate::rotate_dialog::START {
                self.start_key_run(&values);
            } else {
                self.key_setup = None;
                self.close_modal();
            }
            return true;
        }
        // The **folder checklist**: a row's *Run* runs that row and nothing
        // else.
        if self.key_batch_is_open() {
            self.key_batch_button(&button, &values);
            return true;
        }
        // The **folder key** panel.
        if self.folder_key_is_open() {
            self.folder_key_button(&button, &values);
            return true;
        }
        if self.rotation_is_open() {
            if button == crate::rotate_dialog::COPY_DETAILS {
                if let Some(text) = self.rotation.as_ref().and_then(|s| s.failure_text()) {
                    self.copy_error_details(&text);
                }
            } else if button == crate::rotate_dialog::CLOSE {
                self.close_modal();
            }
            return true;
        }
        // The **host picker**: the picker's own buttons are answers the
        // window acts on, and the panel stays open for them. They are
        // answered **before** the form underneath it — a panel's button
        // belongs to that panel, and the form behind it is not asked.
        if self.host_picker_is_open() {
            self.host_picker_button(&button);
            return true;
        }
        // The **parallel dialog**: the panel's buttons are answers the
        // window acts on — *Run* starts a run, *Retry* runs the row that
        // failed, *Cancel* and *Close* go away — and the panel **stays
        // open** for all of them but the last two.
        if self.parallel_dialog_is_open() {
            self.parallel_button(&button, &values);
            return true;
        }
        // The **tunnels' form** and the two questions it asks: the buttons
        // are answers the window acts on — *Add* writes the tunnel, *Expose
        // it* starts a tunnel outside the loopback, *Use this port* changes
        // the port and tries again — and the panel **stays open** for all
        // of them but *Cancel*.
        if self.tunnel_panel_is_open() {
            self.tunnel_button(&button, &values);
            return true;
        }
        // The **syntax editor** is a form, not a question: its
        // buttons are answers the window acts on and the panel
        // stays open for all but *Save* and *Cancel*.
        if self.syntax_editor_is_open() {
            self.syntax_editor_button(button, values);
            return true;
        }
        // The **shell-integration panel**'s buttons — *Copy*, *Install*,
        // *Uninstall* and *Close* — are answered by the window, and the
        // panel **stays open** for all of them but the last.
        if self.shell_integration_is_open() && self.shell_integration_button(&button) {
            return true;
        }
        // The **keybindings panel**'s buttons — *Record*, *Reset* and
        // *Close* — are answered by the window, and the panel **stays
        // open** for the first two.
        if self.keybindings_page_is_shown() && self.keybindings_page_button(&button) {
            return true;
        }
        // The **Files page** is **not** here, and it must not be: the page
        // is a **tab**, and its buttons are the page's own targets
        // (`Hit::FilesQueueButton`), answered where the click happened — not
        // a **panel's** button.
        //
        // The person pressed *Cancel* on a panel and the window cancelled a
        // transfer.
        //
        // The rule is the one the rest of this dispatcher follows: **a
        // panel's button belongs to that panel**, and the page behind it is
        // not asked.
        //
        // The **file-operation panels**: the buttons are answers the window
        // acts on, and a panel that **refuses** stays open.
        if self.file_ops_is_open() && self.file_ops_button(&button, &values) {
            return true;
        }
        // The **sync panel**: the buttons are answers the window acts on,
        // and a panel that **refuses** stays open.
        if self.sync_panel_is_open() && self.sync_button(&button, &values) {
            return true;
        }
        if self.keygen_dialog_is_open() {
            self.keygen_dialog_button(&button, values);
            return true;
        }
        // The **macro name panel**: *Record* and *Cancel* are answered by
        // the window, and the panel **stays open** when the name is
        // refused.
        if self.macro_dialog_is_open() {
            self.macro_dialog_button(&button, values);
            return true;
        }
        // The **macro edit panel**: *Save* and *Cancel* are answered by the
        // window, and the panel **stays open** when the name is refused.
        if self.macro_edit_is_open() {
            self.macro_edit_button(&button, values);
            return true;
        }
        if self.macro_steps_is_open() {
            self.macro_steps_button(&button);
            return true;
        }
        if self.macro_export_is_open() {
            self.macro_export_button(&button, values);
            return true;
        }
        // The **close question** — the window goes when the answer is
        // *Close*, and stays when it is *Cancel*.
        if self.modal_purpose() == Some(crate::modal::ModalPurpose::CloseConfirm) {
            self.close_confirm_chosen(&button);
            return true;
        }
        self.finish_modal(crate::modal::ModalResult::Chosen { button, values });
        true
    }

    /// The four keys that scroll a panel, as a predicate over the key.
    ///
    /// A click on a **button** of the open panel — a sheet's or a page's.
    ///
    /// One function for the two containers: the content
    /// does not change, and only the container does.
    pub(crate) fn panel_button_click(&mut self, ordinal: usize) {
        self.modal_button_press(ordinal);
    }

    /// A click on a **select's control** of the open panel — a sheet's or a
    /// page's.
    ///
    /// It opens the **shared list** — the same list every select in the window
    /// opens — and a click on the control of the row whose list is already open
    /// closes it.
    ///
    /// One function for the two containers.
    pub(crate) fn panel_select_open_click(&mut self, row: usize) {
        if let Some(m) = self.modal.as_mut() {
            if m.select_popup.is_some() {
                m.close_select_popup();
            } else {
                m.open_select_popup(row);
            }
        }
        self.request_redraw();
    }

    /// The **open list** of the panel's select, where it is drawn.
    ///
    /// `None` when no list is open, or when the row it belongs to is not on
    /// the screen — a list that is not drawn must not answer a click.
    pub fn panel_select_popup_layout(&self) -> Option<chrome::DropdownLayout> {
        let modal = self.modal.as_ref()?;
        let popup = modal.select_popup.as_ref()?;
        if self.panel_container == PanelContainer::Page {
            let m = chrome::Measurer::new(&self.faces.ui, self.chrome.font_px);
            let layout = self.form_page_layout_now()?;
            return chrome::form_select_popup(&m, &self.chrome, &layout, &modal.rows, popup);
        }
        let cfg = self.modal_cfg().into_owned();
        let m = self.modal_text_measurer(&cfg);
        let l = self.modal_layout(&cfg);
        let origin = if self.dialog_client_band().is_some() {
            None
        } else {
            self.modal_origin
        };
        let title = modal.title.clone();
        let popup = popup.clone();
        self.in_modal_frame(|| {
            chrome::sheet_select_popup(
                &m,
                &cfg,
                &l,
                &title,
                self.modal_rows(),
                self.modal_scroll,
                origin,
                &popup,
            )
        })
    }

    /// The keys of an **open list**; `true` when the list took the key.
    ///
    /// The list owns the keyboard while it is open: the arrows move the
    /// highlight, `Enter` chooses, `Esc` closes and every other key is
    /// swallowed — a letter typed at an open list is a letter typed at nothing.
    pub(crate) fn panel_select_popup_key(&mut self, key: &emuterra_termcore::Key) -> bool {
        use chrome::DropdownAction;
        let Some(modal) = self.modal.as_ref() else {
            return false;
        };
        if modal.select_popup.is_none() {
            return false;
        }
        let Some(layout) = self.panel_select_popup_layout() else {
            // The list is not on the screen: it is gone and must not keep the
            // keyboard.
            if let Some(modal) = self.modal.as_mut() {
                modal.close_select_popup();
            }
            return false;
        };
        let selected = modal
            .select_popup
            .as_ref()
            .map(|popup| popup.list.selected)
            .unwrap_or(0);
        let action = chrome::dropdown_key(key, layout.options.len(), layout.visible, selected);
        match action {
            DropdownAction::Close => {
                if let Some(modal) = self.modal.as_mut() {
                    modal.close_select_popup();
                }
                self.request_redraw();
            }
            DropdownAction::Pick(index) => self.panel_select_choose(index),
            DropdownAction::Move(index) => {
                if let Some(modal) = self.modal.as_mut() {
                    if let Some(popup) = modal.select_popup.as_mut() {
                        popup.list.selected = index;
                    }
                }
                self.reveal_panel_select_popup();
                self.request_redraw();
            }
            // The list owns the keyboard: the key is swallowed.
            DropdownAction::Pass => {}
        }
        true
    }

    /// Chooses the option `index` of the **open** list.
    pub(crate) fn panel_select_choose(&mut self, index: usize) {
        let row = self
            .modal
            .as_ref()
            .and_then(|modal| modal.select_popup.as_ref())
            .map(|popup| popup.row);
        let Some(row) = row else { return };
        if let Some(m) = self.modal.as_mut() {
            m.choose_select_option(index);
        }
        self.sync_install_key_fields();
        // The live panels are rebuilt from the chosen values, exactly as the
        // keyboard path does after its own key.
        self.refresh_parallel_preview();
        self.refresh_tunnel_form();
        self.sync_sheet_value(row, SheetChange::Step);
        // The **syntax editor's** *Section* row answers a choice with a
        // switch: the list and the click are two doors to the same answer
        // as the keyboard's, and the draft carries the other sections'
        // values through it.
        self.syntax_editor_sync_section();
        // The **server keys** dialog's account select: a choice from the open
        // list — a click or the list's `Enter` — asks for that account's keys,
        // exactly as stepping the closed select does.
        self.remote_keys_after_key();
        // The **step editor's** *Add step…* menu and key picker answer a
        // choice by adding the chosen kind or key.
        if self.macro_steps_is_open() {
            self.macro_steps_select_chosen(row);
        }
        self.request_redraw();
    }

    /// Keeps the highlighted option of the open list on its list.
    pub(crate) fn reveal_panel_select_popup(&mut self) {
        let Some(layout) = self.panel_select_popup_layout() else {
            return;
        };
        let selected = self
            .modal
            .as_ref()
            .and_then(|modal| modal.select_popup.as_ref())
            .map(|popup| popup.list.selected)
            .unwrap_or(0);
        let scroll = layout.scroll_to_show(selected).unwrap_or(layout.scroll);
        if let Some(modal) = self.modal.as_mut() {
            if let Some(popup) = modal.select_popup.as_mut() {
                popup.list.scroll = scroll;
            }
        }
    }

    /// A click while a select's list is open: on an option it chooses it, on
    /// the list's frame it does nothing, anywhere else it closes the list.
    /// Returns `true` when the click is spent.
    pub(crate) fn panel_select_popup_click(&mut self, x: f32, y: f32) -> bool {
        if self
            .modal
            .as_ref()
            .and_then(|modal| modal.select_popup.as_ref())
            .is_none()
        {
            return false;
        }
        match self.panel_select_popup_layout() {
            Some(layout) if layout.contains(x, y) => {
                if let Some(index) = layout.option_at(x, y) {
                    self.panel_select_choose(index);
                }
            }
            _ => {
                if let Some(modal) = self.modal.as_mut() {
                    modal.close_select_popup();
                }
                self.request_redraw();
            }
        }
        true
    }

    /// A click on an **item** of a **list** row of the open panel — a sheet's
    /// or a page's.
    ///
    /// One function for the two containers.
    pub(crate) fn panel_list_item_click(&mut self, row: usize, index: usize, hit: chrome::Hit) {
        // The open sheet's navigation list: a click shows that section.
        if self.sheet_nav_click(row, index) {
            self.request_redraw();
            return;
        }
        let clicks = self.clicks_for_hit(hit);
        let activation = self
            .modal
            .as_mut()
            .and_then(|m| m.list_click(row, index, matches!(clicks, Clicks::Double)));
        // A click chose a row: a picker's foot follows in the same frame.
        self.refresh_picker_foot();
        // The **step editor**'s fields follow a click on its list exactly as they follow
        // the arrow keys: the click moved the list's selection and
        // the fields still held the previous step's text.
        if self.macro_steps_is_open() {
            self.macro_steps_sync(false);
        }
        let Some(a) = activation else {
            self.request_redraw();
            return;
        };
        // The same answer as the keyboard's.
        if a.key == crate::ai_palette::LIST_KEY {
            self.ai_palette_activation(a.index);
            return;
        }
        if a.key == crate::command_palette::LIST_KEY {
            self.command_palette_run(a.index);
            return;
        }
        // The **Files tab**'s remote list — a double click follows
        // `sftp.double_click_action`, and the panel stays open.
        if self.files_activation(&a.key, a.index) {
            return;
        }
        // The **Move to window…** panel's list, on a double click. The
        // keyboard's path had this branch and this one did not, so the
        // panel closed on the click and the pane did not move — the proof's
        // mouse-only sweep found it.
        if self.modal_purpose() == Some(crate::modal::ModalPurpose::MoveToWindow)
            && a.key == MOVE_WINDOWS_LIST
        {
            self.move_to_window_chosen(a.index);
            return;
        }
        if self.modal_purpose() == Some(crate::modal::ModalPurpose::MoveToWindow)
            && a.key == SPLIT_BOOKMARK_LIST
        {
            self.split_bookmark_chosen(a.index);
            return;
        }
        // A row of the **results** opens the host's **whole** output — the
        // table shows the five facts, and the detail shows what the host
        // said.
        //
        // The **mouse** path had no branch for it (QA5C): the click fell
        // through to `finish_modal` and the panel **closed** instead of
        // opening the output. The keyboard's path is the one above.
        if self.parallel_dialog_is_open() && a.key == crate::parallel_dialog::RESULTS_LIST {
            let modal = self
                .parallel
                .as_ref()
                .and_then(|dialog| dialog.detail_modal(a.index));
            if let Some(modal) = modal {
                self.replace_modal(modal);
            }
            return;
        }
        self.finish_modal(crate::modal::ModalResult::Activated {
            key: a.key,
            index: a.index,
        });
    }

    /// A click on a **focusable row** of the open panel — a sheet's or a
    /// page's.
    ///
    /// One function for the two containers.
    pub(crate) fn panel_row_click(&mut self, row: usize, x: f32) {
        // A **link** is followed by the click itself: a link a person can only reach
        // with the keyboard is half a link, and the pointer is a door too.
        //
        // The click goes to **the one dispatcher** `Enter` goes to, and not to
        // one panel's own door. `follow_sheet_link`
        // knows the sheet's destinations and no others — through it a link on a **question**
        // panel (the host-key disclosure, and now each fingerprint's copy) was drawn
        // as a link, was reachable with `Tab`+`Enter`, and answered nothing at all
        // under the pointer. `modal_chosen` is the arm that already answers a sheet
        // link, a host-picker group action and a prompt panel's key alike.
        let link = self.modal_rows().get(row).and_then(|row| match row {
            crate::modal::ModalRow::Link { key, .. }
            | crate::modal::ModalRow::GroupAction { key, .. } => Some(key.clone()),
            _ => None,
        });
        if let Some(destination) = link {
            // **The host picker's group actions keep their own door** — they are
            // rows of a picker the form underneath is still holding — and every
            // other link and group action goes to the one dispatcher, which is
            // what `Enter` on the same row reaches.
            if self.host_picker_is_open() {
                self.host_picker_button(&destination);
                return;
            }
            self.modal_chosen(destination);
            return;
        }
        if let Some(crate::modal::ModalRow::Disclosure { expanded, .. }) = self
            .modal
            .as_mut()
            .and_then(|modal| modal.rows.get_mut(row))
        {
            *expanded = !*expanded;
            self.remember_popup_disclosure();
            self.request_redraw();
            return;
        }
        // An **expander's** header opens or closes it, and the keyboard stays on it.
        if self.modal.as_ref().is_some_and(|modal| {
            matches!(
                modal.rows.get(row),
                Some(crate::modal::ModalRow::Expander { .. })
            )
        }) {
            if let Some(modal) = self.modal.as_mut() {
                modal.toggle_expander(row);
                modal.focus = row;
            }
            self.request_redraw();
            return;
        }
        self.modal_focus_row(row, x);
        // A **checkbox** is turned by the click itself (the
        // modal's own rule), and the turned value is the model's. The other rows keep their value: a
        // click on a text field puts the caret in it.
        self.sync_sheet_value(row, SheetChange::Toggle);
        // The import checklist's boxes are the model's too: `Space` reached
        // `sync_import_checklist` through `panel_outcome`, the mouse did not — so a box
        // ticked with the pointer was drawn checked and counted as unchecked.
        //
        // A pointer edit runs the **same** two halves as the keyboard's `panel_outcome`:
        // first the models are told (a check box, the server keys selection, the step
        // editor), then every live view is rebuilt (the import's *Import* button,
        // *Remove selected*, the host picker, the parallel preview). Without the second
        // half a button stayed grey until the next key.
        self.sync_panel_models();
        self.refresh_panel_views();
    }

    /// Copies the panel's edits into the models that depend on them.
    ///
    /// One half of "after a row was edited", shared by the keyboard's
    /// `panel_outcome` and the pointer's `panel_row_click` so the two doors
    /// cannot drift apart: the import checklist's ticks, the server keys'
    /// check boxes and the step editor's selection are the **model's**.
    pub(crate) fn sync_panel_models(&mut self) {
        self.sync_import_checklist();
        self.remote_keys_after_key();
        // The **step editor**'s fields follow its list's selection.
        if self.macro_steps_is_open() {
            self.macro_steps_sync(false);
            self.macro_steps_live();
        }
    }

    /// Rebuilds every live panel whose rows or controls follow the edits.
    ///
    /// The other half of "after a row was edited", shared by the keyboard's
    /// `panel_outcome` and the pointer's `panel_row_click`: each of these
    /// panels computes rows or a button's enabled state from a model the panel
    /// copied its values into.
    pub(crate) fn refresh_panel_views(&mut self) {
        // The manager's and the checklist's **filter** is a live field —
        // every keystroke narrows the list — so the panel is rebuilt around
        // it.
        self.refresh_list_filter();
        // The **host picker's** filter is a live field too.
        self.refresh_host_picker();
        self.refresh_command_palette();
        // The **preview** of the parallel dialog is live — the list of the
        // hosts the run will reach answers as the fields are typed into.
        self.refresh_parallel_preview();
        // The **kind** of the tunnel is live — a SOCKS5 proxy has no target,
        // and the rows that name one go away when it is chosen.
        self.refresh_tunnel_form();
        // The **permission editor**'s boxes and its octal field are one
        // value, and every keystroke says which of the two the person
        // touched.
        self.refresh_file_ops();
        // The sync panel's **box** is live — the plan is recomputed when it
        // changes, so the plan on the screen is the plan that will run.
        self.refresh_sync_panel();
        // A picker's primary follows its list in the same frame.
        self.refresh_picker_foot();
    }

    pub(crate) fn panel_scroll_key(&mut self, key: Key) -> bool {
        if key.ctrl || key.alt {
            return false;
        }
        let page = self.modal_rows_that_fit(self.last_size) as i64;
        // A panel with something to type into moves the **caret** with `Up`/`Down` and
        // scrolls the view to it; a read-only panel scrolls. The two are not a special
        // case: "there is a focused row" is the question, and
        // [`crate::modal::Modal::move_focus`] already knows how to skip a heading, so the
        // same pair of keys does the right thing in both panels.
        // A **multi-line** input owns `Up` and `Down` while it has the focus: they
        // move the caret one wrapped line, measured in the field's own column, and
        // neither move the focus nor scroll the panel.
        if matches!(key.code, KeyCode::Up | KeyCode::Down)
            && self
                .modal
                .as_ref()
                .is_some_and(crate::modal::Modal::focused_is_multiline)
        {
            let delta: isize = if key.code == KeyCode::Up { -1 } else { 1 };
            let focus = self.modal_focus();
            let cfg = self.modal_cfg().into_owned();
            let m =
                chrome::modal_measurer(&chrome::Measurer::new(&self.faces.ui, cfg.font_px), &cfg);
            // The field's text column: the room `modal_input_window` cuts a
            // single-line value to. Without a laid-out panel (nothing drawn yet)
            // the lines are the value's own.
            let column = self
                .modal_input_layout(focus)
                .map(|(field, value_x)| {
                    let pad = cfg.density.pad_px(cfg.spacing_unit);
                    (field.x + field.w - value_x - pad).max(0.0)
                })
                .unwrap_or(f32::MAX);
            if let Some(modal) = self.modal.as_mut() {
                modal.multiline_move_by(delta, key.shift, &|text| m.width(text), column);
            }
            self.request_redraw();
            return true;
        }
        match key.code {
            KeyCode::Up | KeyCode::Down
                if self
                    .modal
                    .as_ref()
                    .is_some_and(crate::modal::Modal::has_focusable) =>
            {
                let delta: isize = if key.code == KeyCode::Up { -1 } else { 1 };
                if let Some(m) = self.modal.as_mut() {
                    m.move_focus(delta);
                }
                // A picker's foot follows its list in the same frame.
                self.refresh_picker_foot();
                // A moved navigation list shows its section.
                self.sync_sheet_tab();
                // The step editor's fields follow its list's selection.
                if self.macro_steps_is_open() {
                    self.macro_steps_sync(false);
                }
                self.reveal_modal_focus();
                self.request_redraw();
                return true;
            }
            _ => {}
        }
        let delta = match key.code {
            KeyCode::Up => -1,
            KeyCode::Down => 1,
            KeyCode::PageUp => -page,
            KeyCode::PageDown => page,
            _ => return false,
        };
        // A **list** owns `PageUp`/`PageDown` while it has the focus, the same
        // way it owns the arrows: a page is **what the list shows at once**,
        // and the panel's own rule (`Modal::list_page`) is the one that knows
        // how many items that is.
        if let Some(row) = self.modal.as_ref().and_then(|m| m.focused_list_row()) {
            let pages: isize = if key.code == KeyCode::PageUp { -1 } else { 1 };
            if let Some(m) = self.modal.as_mut() {
                m.list_page(row, pages);
            }
            // A picker's foot follows its list in the same frame.
            self.refresh_picker_foot();
            self.request_redraw();
            return true;
        }
        self.scroll_modal(delta)
    }

    /// Scrolls the panel so the focused row is on screen, and says whether it moved.
    ///
    /// A caret the panel scrolled off its own visible page is a caret that blinks against
    /// nothing, and the person pressing `Down` sees the highlight move on rows that are
    /// not there. The scroll is the same clamp [`Self::scroll_modal`] applies, and it is a
    /// **function of the focus** rather than arithmetic in the painter, so the rows that
    /// are visible and the rows that are focusable cannot be two different answers.
    ///
    /// ## In **lines**, and not in rows
    ///
    /// Because a row is not a line any more: a list row is several lines tall, so a page
    /// that starts with one shows fewer **rows** than a page of one-line rows. Counting
    /// rows would scroll a focused list into a page it does not fit in — and the row would
    /// not be drawn at all.
    ///
    /// The geometry knows the answer
    /// ([`chrome::modal_scroll_to_reveal`]), and the window asks it: the
    /// question is "which scroll draws this row", and it is asked in the units
    /// the rows are drawn in.
    pub(crate) fn reveal_modal_focus(&mut self) -> bool {
        let Some(focus) = self.modal.as_ref().map(|m| m.focus) else {
            return false;
        };
        let target = {
            let cfg = self.modal_cfg();
            let m = self.modal_text_measurer(&cfg);
            let l = self.modal_layout(&cfg);
            self.in_modal_frame(|| {
                chrome::modal_scroll_to_reveal(
                    &l,
                    &cfg,
                    &m,
                    self.modal_rows(),
                    self.modal_scroll,
                    focus,
                )
            })
        };
        let Some(target) = target else {
            return false;
        };
        if target == self.modal_scroll {
            return false;
        }
        let last = self.last_modal_row();
        let to = target.min(last);
        if to == self.modal_scroll {
            return false;
        }
        self.modal_scroll = to;
        self.request_redraw();
        true
    }
}
