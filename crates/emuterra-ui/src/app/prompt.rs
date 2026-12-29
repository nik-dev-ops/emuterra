use super::*;

/// The prompt a **jump** goes to — and `None` when there is none to go to.
///
/// `Alt+Up` and `Alt+Down` move the view from one prompt to the next, and they
/// are **taken only when they have something to do** — otherwise the key
/// belongs to the program.
///
/// ## Why the jump is relative to the **top** of the view
///
/// Because the top is what the person is looking at: the view is where the
/// reading happened, and a jump that measured from the cursor would ignore
/// everything the person scrolled back to read. The **cursor** stays where the
/// program put it, and the view is the reader's.
///
/// ## Why the row the view's top is on is counted from the **oldest** row
///
/// Because that is the order the rows have: the history's rows come first and
/// the screen's after them, and the prompts are named by the ids that count
/// the same way.
///
/// ## Why a jump that has no target is `None` and not "the nearest one"
///
/// Because the key has to be **given back** to the program when there is
/// nothing to jump to: `Alt+Up` is readline's *previous history*, and a window
/// that swallowed it at the top of the history would break every shell that
/// uses it.
pub fn prompt_jump_target(
    grid: &emuterra_termcore::Grid,
    previous: bool,
) -> Option<emuterra_termcore::LineId> {
    let prompts = grid.prompt_lines();
    if prompts.is_empty() {
        return None;
    }
    let oldest = grid.first_line_id().0;
    let index_of = |id: &emuterra_termcore::LineId| id.0.saturating_sub(oldest) as usize;
    let total = grid.scrollback_len() + grid.rows() as usize;
    // The row the view's **top** is on, counted from the oldest row there is.
    // The screen's rows are the last ones, and the view is `viewport_top` rows
    // further back than the live bottom.
    let top = total.saturating_sub(grid.rows() as usize + grid.viewport_top());
    if previous {
        // The **nearest** prompt above the view: the list is oldest first, so
        // it is walked backwards.
        prompts.iter().rev().find(|id| index_of(id) < top).copied()
    } else {
        // The **nearest** prompt below the view.
        prompts.iter().find(|id| index_of(id) > top).copied()
    }
}

/// The text of the **last command** — and `None` when there is none.
///
/// `F3` puts the command's text back on the line, and the text is read **off
/// the screen** between the `B` and the `C` marks, because the person edited
/// the command while typing it and the screen is the only place that is true.
///
/// ## Why the **newest** command with text and not simply the newest command
///
/// Because a prompt on its own is a command with **no text**: the `A` mark
/// opens one, and the `B` that follows it is what says what was typed. A
/// shell that is waiting at a fresh prompt has therefore opened a command with
/// no text, and the last command the person **ran** is the one before it.
///
/// ## Why the text is never analysed
///
/// Because it is not a paste: the paste analyser exists to catch a person
/// pasting something dangerous, and a command the person ran a moment ago is
/// not that. Analysing it would open a panel about `curl … | sh` for a command
/// the window read off the screen.
pub fn last_command_text(grid: &emuterra_termcore::Grid) -> Option<String> {
    grid.commands()
        .into_iter()
        .find(|command| !command.text.is_empty())
        .map(|command| command.text)
}

/// Whether the **key** may be taken by the window.
///
/// ## Why the alternate screen refuses
///
/// Because a full-screen program is not a shell: `mc` uses `F3` to view a
/// file and `htop` uses it to search, and both run on the alternate screen.
/// The **marks** of the shell are still in the history behind it, and a
/// window that used them would steal the key from the program that is on the
/// screen.
pub fn prompt_jump_available(grid: &emuterra_termcore::Grid, previous: bool) -> bool {
    if grid.modes().alt_screen {
        return false;
    }
    prompt_jump_target(grid, previous).is_some()
}

/// Whether the **rerun** key may be taken by the window — the same rule, for
/// the same reason ([`prompt_jump_available`]).
pub fn rerun_available(grid: &emuterra_termcore::Grid) -> bool {
    if grid.modes().alt_screen {
        return false;
    }
    last_command_text(grid).is_some()
}
impl TerminalApp {
    /// Opens a **prompt panel** for a capture or a sweep.
    ///
    /// The panel is built by [`crate::prompt::prompt_modal`], the same function the
    /// event loop calls when a connect worker asks a question, so the keyboard-
    /// interactive panel a capture shows is the one a person answers. Nothing is
    /// waiting for the answer in a capture, and an answer is a value in
    /// [`TerminalApp::take_modal_results`] rather than a send to a gone worker.
    pub fn show_prompt_for_capture(&mut self, request: crate::prompt::PromptRequest) -> bool {
        let Some(modal) = crate::prompt::prompt_modal(1, &request) else {
            return false;
        };
        self.open_prompt_modal(1, modal);
        true
    }
}
impl TerminalApp {
    /// Opens a panel **someone is waiting for an answer from**.
    ///
    /// ## Public
    ///
    /// The host-key dialog and the password prompt are opened by a **worker thread** that
    /// has parked and asked a question, not by a key binding. `open_modal` is private
    /// because every panel it opened was opened by the window's own chrome; this one is
    /// not, and it has to carry an id so the answer can be matched to the question.
    ///
    /// The panel may be passed with any purpose; the id in the argument is the one that
    /// counts, and it is written onto the panel here so the **one** field
    /// ([`crate::modal::Modal::purpose`]) is what [`TerminalApp::modal_purpose`] reads.
    /// A caller that could set the purpose twice would have to remember which one wins.
    pub fn open_prompt_modal(&mut self, id: u64, modal: crate::modal::Modal) {
        let panel = modal.with_purpose(crate::modal::ModalPurpose::Prompt(id));
        self.open_modal(panel, crate::icons::dialog_icon("dialog.prompt"));
    }

    /// [`Self::open_prompt_modal`] for a known question: a **changed host key**
    /// is drawn with the warning icon and the danger border, not the blue help
    /// icon of an ordinary question.
    pub(super) fn open_prompt_modal_for(
        &mut self,
        id: u64,
        request: &crate::prompt::PromptRequest,
        modal: crate::modal::Modal,
    ) {
        let panel = modal.with_purpose(crate::modal::ModalPurpose::Prompt(id));
        let icon = match request {
            crate::prompt::PromptRequest::HostKeyChanged { .. } => "warning",
            _ => "help",
        };
        self.open_modal(panel, crate::icons::IconId(icon));
    }
}
impl TerminalApp {
    /// Opens the **tree's prompt** — the name or the confirmation.
    pub fn open_tree_prompt(&mut self, prompt: crate::tree_menu::Prompt) -> bool {
        let mut modal = match &prompt {
            crate::tree_menu::Prompt::Name(p) => {
                // Moving a host offers the folders that exist (typing is still allowed).
                let folders: Vec<String> =
                    if matches!(p.kind, crate::tree_menu::NameKind::MoveToFolder { .. }) {
                        self.bookmark_store()
                            .and_then(|store| store.folders().ok())
                            .map(|all| all.into_iter().map(|f| f.path).collect())
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                if matches!(p.kind, crate::tree_menu::NameKind::RenameTab { .. }) {
                    crate::tree_menu::rename_tab_modal(&p.title, &p.initial)
                } else {
                    crate::tree_menu::name_modal_with_verb(
                        &p.title,
                        &p.label,
                        &p.initial,
                        &folders,
                        p.kind.verb_button(),
                    )
                }
            }
            crate::tree_menu::Prompt::Confirm(p) => {
                crate::tree_menu::confirm_modal(&p.title, &p.message, &p.ok_label)
            }
        };
        if matches!(
            &prompt,
            crate::tree_menu::Prompt::Name(crate::tree_menu::NamePrompt {
                kind: crate::tree_menu::NameKind::RenameTab { .. },
                ..
            })
        ) {
            if let Some(crate::modal::ModalRow::Input { field, .. }) = modal
                .rows
                .iter_mut()
                .find(|row| matches!(row, crate::modal::ModalRow::Input { .. }))
            {
                field.select_all();
            }
        }
        self.tree_prompt = Some(prompt);
        self.open_modal(modal, crate::icons::dialog_icon("dialog.tree-prompt"));
        true
    }

    /// Whether the **tree's prompt** is open.
    pub fn tree_prompt_is_open(&self) -> bool {
        self.tree_prompt.is_some()
    }

    /// A **button** of the tree's prompt was pressed.
    pub(super) fn tree_prompt_button(&mut self, button: &str, values: Vec<(String, String)>) {
        match button {
            crate::tree_menu::CANCEL => {
                self.tree_prompt = None;
                self.close_modal();
            }
            crate::tree_menu::OK => self.tree_prompt_submit(values),
            _ => {}
        }
    }

    /// The tree's prompt was **submitted** — the same path the button takes,
    /// because a form that answers differently depending on how it was
    /// submitted has two answers to one question.
    pub(super) fn tree_prompt_submit(&mut self, values: Vec<(String, String)>) {
        let Some(prompt) = self.tree_prompt.clone() else {
            return;
        };
        match prompt {
            crate::tree_menu::Prompt::Name(p) => self.tree_prompt_name(&p, &values),
            crate::tree_menu::Prompt::Confirm(p) => self.tree_prompt_confirm(&p),
        }
    }

    /// The **name** the person gave, and what it is for.
    pub(super) fn tree_prompt_name(
        &mut self,
        prompt: &crate::tree_menu::NamePrompt,
        values: &[(String, String)],
    ) {
        use crate::tree_menu::NameKind;
        // A move: the typed folder wins, then the picked one, then "no folder".
        let move_target = matches!(prompt.kind, NameKind::MoveToFolder { .. }).then(|| {
            crate::tree_menu::read_name(values).unwrap_or_else(|| {
                values
                    .iter()
                    .find(|(k, _)| k == crate::tree_menu::FOLDER_PICK)
                    .map(|(_, v)| v.trim().to_string())
                    .unwrap_or_default()
            })
        });
        let tab_title = if matches!(prompt.kind, NameKind::RenameTab { .. }) {
            crate::tree_menu::read_name(values)
        } else {
            None
        };
        if let NameKind::RenameTab { tab } = &prompt.kind {
            let title = tab_title.unwrap_or_default();
            if self.rename_tab(*tab, (!title.trim().is_empty()).then_some(title)) {
                self.tree_prompt = None;
                self.close_modal();
            }
            return;
        }
        let Some(name) = move_target
            .clone()
            .or_else(|| crate::tree_menu::read_name(values))
        else {
            self.note = tr!("status.bookmark-empty-name");
            return;
        };
        // A **folder** and a **host** have different rules about their names,
        // and the rule is asked of the name itself — not of the panel that
        // asked for it.
        let is_folder = !matches!(
            prompt.kind,
            NameKind::RenameHost { .. } | NameKind::RenameTab { .. }
        );
        if move_target.as_deref() != Some("") {
            if let Some(why) = crate::tree_menu::name_problem(&name, is_folder) {
                self.note = why;
                return;
            }
        }
        let Some(store) = self.bookmark_store() else {
            self.note = tr!("status.bookmarks-not-writable");
            return;
        };
        // The Ok value is the **whole** status sentence of the action.
        let outcome: Result<String, String> = match &prompt.kind {
            NameKind::NewFolder { parent } => {
                let path = crate::tree_menu::child_path(parent.as_deref(), &name);
                store
                    .ensure_folder(&path)
                    .map_err(|e| e.to_string())
                    .map(|_| tr!("status.folder-created", "name" => &path))
            }
            NameKind::NewSubfolder { parent } => {
                let path = crate::tree_menu::child_path(Some(parent.as_str()), &name);
                store
                    .ensure_folder(&path)
                    .map_err(|e| e.to_string())
                    .map(|_| tr!("status.folder-created", "name" => &path))
            }
            NameKind::RenameFolder { path } => store
                .rename_folder(path, &name)
                .map_err(|e| e.to_string())
                .map(|_| tr!("status.folder-renamed", "name" => &name)),
            NameKind::RenameHost { alias } => store
                .rename_bookmark(alias, &name)
                .map_err(|e| e.to_string())
                .map(|(_, changed)| {
                    // The store's own answer: a rename to the name the
                    // bookmark already holds writes **nothing**, and a note
                    // that says "renamed" claims a write that did not happen.
                    if changed {
                        tr!("status.host-renamed", "what" => &name)
                    } else {
                        tr!("status.rename-unchanged", "name" => &name)
                    }
                }),
            NameKind::RenameTab { .. } => {
                unreachable!("tab renames are handled before the bookmark store")
            }
            NameKind::MoveToFolder { alias } => {
                let folder = name.trim();
                store
                    .move_bookmark(alias, (!folder.is_empty()).then_some(folder))
                    .map_err(|e| e.to_string())
                    .map(|_| {
                        if folder.is_empty() {
                            tr!("status.host-moved-top", "name" => alias.as_str())
                        } else {
                            tr!("status.host-moved", "name" => alias.as_str(), "folder" => folder)
                        }
                    })
            }
        };
        match outcome {
            Ok(what) => {
                self.tree_prompt = None;
                self.close_modal();
                // The tree is the **visible** proof that the change happened,
                // so it is re-read.
                // A **renamed host's open tabs** carry the new name: the
                // title and the origin a reconnect or a restored layout dials, which
                // would otherwise name an alias that no longer exists.
                if let NameKind::RenameHost { alias } = &prompt.kind {
                    if *alias != name {
                        self.rename_open_panes(alias, &name);
                    }
                }
                self.refresh_tree();
                self.note = what;
            }
            Err(why) => {
                // The panel **stays open**: what the person typed is still
                // there, and a form that closed on a refusal loses it.
                self.note = why;
            }
        }
    }
}
impl TerminalApp {
    /// The **confirmation** the person gave.
    pub(super) fn tree_prompt_confirm(&mut self, prompt: &crate::tree_menu::ConfirmPrompt) {
        use crate::tree_menu::ConfirmKind;
        let Some(store) = self.bookmark_store() else {
            self.note = tr!("status.bookmarks-not-writable");
            return;
        };
        let outcome: Result<String, String> = match &prompt.kind {
            ConfirmKind::DeleteFolder { path } => store
                .remove_folder(path)
                .map_err(|e| e.to_string())
                .map(|_| path.clone()),
            ConfirmKind::DeleteHost { alias } => store
                .remove(alias)
                .map_err(|e| e.to_string())
                .map(|_| alias.clone()),
        };
        match outcome {
            Ok(what) => {
                self.tree_prompt = None;
                self.close_modal();
                self.refresh_tree();
                self.note = tr!("status.host-deleted", "what" => &what.to_string());
            }
            Err(why) => {
                self.note = why;
            }
        }
    }
}
impl TerminalApp {
    // ---------------------------------------------------------------- the bridge

    /// Delivers every answered prompt panel to the worker that asked.
    ///
    /// ## Why the queue and not a return value out of `modal_press`
    ///
    /// Because a panel is closed by a key **or a click** handled deep in the event
    /// loop, and the worker is several frames away on another thread. The queue is
    /// [`TerminalApp::modal_results`]'s, and this is the only reader of the
    /// [`crate::modal::ModalPurpose::Prompt`] half of it.
    ///
    /// ## What a panel that is not a prompt contributes
    ///
    /// Nothing. A help panel and the Settings page produce no `Prompt` result —
    /// `finish_modal` only queues those — and a result whose purpose is not the open
    /// prompt's id is left alone rather than guessed at, because delivering one
    /// worker's answer to another's question is the one mistake this whole module
    /// exists to make impossible.
    pub(super) fn answer_prompts(&mut self) -> bool {
        let answered = std::mem::take(&mut self.modal_results);
        if answered.is_empty() {
            return false;
        }
        let mut still_open = self.prompt_open.take();
        let mut inbox = self.prompts.take();
        let mut reopen: Option<(u64, crate::prompt::PromptRequest)> = None;
        // What the strip says when the panel is drawn again. An empty string is
        // "the panel is not a closed panel, so it says nothing" — the disclosure's
        // own rule — and the copy links put their sentence here.
        let mut reopen_note = String::new();
        for (purpose, result) in answered {
            match purpose {
                crate::modal::ModalPurpose::Prompt(id) => {
                    let Some((open_id, request)) = still_open.as_ref() else {
                        continue;
                    };
                    if *open_id != id {
                        continue;
                    }
                    // **Copy the saved fingerprint** / **Copy the new fingerprint**
                    // are not answers either: the exact bytes the panel drew go on
                    // the clipboard, the strip says which one went, and the same
                    // question is drawn again with its disclosure exactly as the
                    // person left it. The bytes come from
                    // [`copied_fingerprint`](crate::host_key_dialog::copied_fingerprint)
                    // — the row and its value are built in one place, so a copy can
                    // never be aimed at the other key's value, and nothing here
                    // recomputes a fingerprint (`host_key_dialog`'s rule 1).
                    if let crate::modal::ModalResult::Chosen { button, .. } = &result {
                        if let Some(value) =
                            crate::host_key_dialog::copied_fingerprint(request, button)
                        {
                            let value = value.to_string();
                            reopen_note = match self.clipboard.set_text(&value) {
                                Ok(()) => emuterra_session::tr!(if button
                                    == crate::host_key_dialog::COPY_SAVED
                                {
                                    "host-key.copied-saved"
                                } else {
                                    "host-key.copied-new"
                                }),
                                Err(e) => emuterra_session::tr!(
                                    "status.clipboard-write-failed",
                                    "e" => &e.to_string()
                                ),
                            };
                            reopen = Some((id, request.clone()));
                            continue;
                        }
                    }
                    let reply = crate::prompt::prompt_reply(request, result);
                    // The **fact**: the host key was pinned. The answer is
                    // the one that **saves** it — the other two (connect
                    // once, cancel) change nothing on the disk, and a notice
                    // that said "pinned" for them would be a fact that is not
                    // true.
                    if let (
                        crate::prompt::PromptRequest::HostKeyUnknown { host, .. },
                        crate::prompt::PromptReply::HostKeyUnknown(
                            emuterra_core::host_key::UnknownDecision::TrustAndSave,
                        ),
                    ) = (request, &reply)
                    {
                        let text = emuterra_session::tr!("notice.host-key-pinned", "host" => host);
                        self.raise_notice(crate::notice::NoticeKind::HostKeyPinned, text);
                    }
                    // The vault panel's *Remember on this computer* box turns
                    // `secrets.vault.remember` on; the store seals once the
                    // answer has opened the vault. An unticked box changes
                    // nothing.
                    if matches!(
                        &reply,
                        crate::prompt::PromptReply::VaultUnlock { remember: true, .. }
                    ) {
                        self.remember_vault_master();
                    }
                    if let Some((_, inbox)) = inbox.as_mut() {
                        inbox.answer(id, reply);
                    }
                    // The panel is gone (`finish_modal` closed it), so the window's
                    // copy of the question is gone with it: leaving it would make the
                    // next question overwrite it silently and the next answer go to a
                    // stale id.
                    still_open = None;
                }
                // **Not a prompt: put the pair back exactly as it was.** It cannot
                // happen today — `finish_modal` queues only `Prompt` results, and
                // this window drains every frame — and it is here so that adding a
                // second purpose does not cost somebody a result silently. Pushing a
                // fresh `Cancelled` instead would be the worse bug: it would look
                // right and answer nothing.
                other => self.modal_results.push((other, result)),
            }
        }
        self.prompts = inbox;
        self.prompt_open = still_open;
        if let Some((id, request)) = reopen {
            if let Some(modal) = crate::prompt::prompt_modal_with(id, &request, self.prompt_details)
            {
                self.park_panel();
                self.open_prompt_modal_for(id, &request, modal);
                // Neither the disclosure nor a copy is a closed panel: the strip
                // says only what the copy did, and nothing at all for the link
                // that only changed what the panel shows.
                self.note = reopen_note;
            }
        }
        // Something was answered: a panel closed, or a worker was released.
        true
    }

    /// Opens the next waiting question as a panel, if the window has nothing open.
    ///
    /// **One panel at a time.** A second connect that needs a trust decision while
    /// the first is on screen waits in the inbox: two panels over one keyboard is the
    /// defect `open_modal` already records for the search bar, and a worker waiting
    /// in a queue it cannot see is better than a worker whose question was answered
    /// by somebody typing in the other dialog.
    pub(super) fn open_next_prompt(&mut self) -> bool {
        self.keep_the_refusal_selected_off_the_foot();
        if self.prompt_open.is_some() {
            return false;
        }
        // Over an open panel only the questions of its own work are shown.
        let panel = match self.modal.as_ref() {
            Some(_) => match self.panel_that_asks() {
                Some(panel) => Some(panel),
                None => return false,
            },
            None => None,
        };
        let Some((_, inbox)) = self.prompts.as_mut() else {
            return false;
        };
        let next = match panel {
            Some((origin, running)) => inbox.poll_over(origin, running),
            None => inbox.poll(),
        };
        let Some((id, request)) = next else {
            return false;
        };
        let Some(modal) = crate::prompt::prompt_modal(id, &request) else {
            return false;
        };
        self.prompt_details = false;
        self.park_panel();
        self.open_prompt_modal_for(id, &request, modal);
        self.prompt_open = Some((id, request));
        true
    }

    /// Whether the open panel has work that may ask a question over it: which
    /// bridge it asks through, and whether the work is running.
    fn panel_that_asks(&self) -> Option<(Option<crate::prompt::PanelOrigin>, bool)> {
        use crate::prompt::PanelOrigin;
        if let Some(state) = self.rotation.as_ref() {
            let running = self.rotation_worker.is_some() && !state.finished();
            return Some((Some(PanelOrigin::KeyRun), running));
        }
        if self.remote_keys.is_some() {
            return Some((Some(PanelOrigin::ServerKeys), true));
        }
        if let Some(batch) = self.key_batch.as_ref() {
            return Some((Some(PanelOrigin::Checklist), batch.is_running()));
        }
        if self.parallel.is_some() && self.parallel_worker.is_some() {
            return Some((None, true));
        }
        None
    }

    /// Sets the open panel aside, with its state, while a question is shown in
    /// its place; [`Self::restore_parked_panel`] puts it back.
    fn park_panel(&mut self) {
        if self.panel_that_asks().is_none() {
            return;
        }
        let Some(modal) = self.modal.take() else {
            return;
        };
        self.parked = Some(Box::new(ParkedPanel {
            modal,
            icon: self.modal_icon,
            scroll: self.modal_scroll,
            origin: self.modal_origin,
            parallel: self.parallel.take(),
            rotation: self.rotation.take(),
            remote_keys: self.remote_keys.take(),
            key_batch: self.key_batch.take(),
        }));
    }

    /// Puts the parked panel back in place of the question that was over it.
    /// `false` when there is none, or the open panel is not a question.
    pub(super) fn restore_parked_panel(&mut self) -> bool {
        if !matches!(
            self.modal_purpose(),
            Some(crate::modal::ModalPurpose::Prompt(_))
        ) {
            return false;
        }
        let Some(parked) = self.parked.take() else {
            return false;
        };
        if let Some(question) = self.modal.as_mut() {
            question.clear_masked_fields();
        }
        let parked = *parked;
        self.modal = Some(parked.modal);
        self.modal_icon = parked.icon;
        self.modal_scroll = parked.scroll;
        self.modal_origin = parked.origin;
        self.modal_drag = None;
        self.modal_resize = None;
        self.parallel = parked.parallel;
        self.rotation = parked.rotation;
        self.remote_keys = parked.remote_keys;
        self.key_batch = parked.key_batch;
        self.focus = Focus::Modal;
        self.dialog_panel_opened();
        self.request_redraw();
        true
    }

    /// A host-key panel's foot **selects Cancel whenever the keyboard is not in
    /// it**.
    ///
    /// The Details expander opens in place, so the foot is no longer rebuilt
    /// (which used to reset it): a `Tab` walk through the buttons to the expander
    /// would otherwise leave *Replace the key* selected, one `Enter` from the
    /// expander's neighbour. The selection returns to the refusal as soon as the
    /// focus has left the foot.
    fn keep_the_refusal_selected_off_the_foot(&mut self) {
        let is_host_key = matches!(
            self.prompt_open.as_ref().map(|(_, r)| r),
            Some(
                crate::prompt::PromptRequest::HostKeyUnknown { .. }
                    | crate::prompt::PromptRequest::HostKeyChanged { .. }
            )
        );
        if !is_host_key {
            return;
        }
        let Some(modal) = self.modal.as_mut() else {
            return;
        };
        let on_foot = matches!(
            modal.rows.get(modal.focus),
            Some(crate::modal::ModalRow::Buttons { .. })
        );
        if on_foot {
            return;
        }
        for row in &mut modal.rows {
            if let crate::modal::ModalRow::Buttons { buttons, selected } = row {
                if let Some(cancel) = buttons.iter().position(|b| b.key == crate::prompt::CANCEL) {
                    *selected = cancel;
                }
            }
        }
    }

    /// Answers every waiting question with `Cancelled` and closes the bridge.
    ///
    /// The window closing is the case that matters: a connect worker parked in
    /// [`crate::prompt::PromptBridge::ask`] with nobody left to answer it would keep
    /// a thread — and the runtime behind it — for as long as the process lived, and
    /// `connect.rs` records that the runtime is **detached**, so nothing else would
    /// ever reclaim it.
    ///
    /// Public so an event loop other than winit's can say the same thing.
    pub fn cancel_pending_prompts(&mut self) {
        if let Some((_, inbox)) = self.prompts.as_mut() {
            inbox.cancel_all();
        }
        // The panel goes with the workers: a dialog for a question nobody can answer
        // is a window that cannot be used.
        self.prompt_open = None;
        if matches!(
            self.modal.as_ref().map(|m| m.purpose),
            Some(crate::modal::ModalPurpose::Prompt(_))
        ) {
            self.close_modal();
        }
    }
}
impl TerminalApp {
    /// How many questions are on screen or waiting for one — every worker that has
    /// asked and not been answered.
    ///
    /// [`PromptInbox::waiting_len`] and not `pending_len`: a question still sitting
    /// in the channel has been asked too, and a count that stopped at the channel
    /// would answer "1" while two workers were parked.
    ///
    /// Public so a test can assert "the second connect's question **waited**",
    /// which "a panel is open" cannot tell from "two panels are open one over the
    /// other".
    pub fn pending_prompt_count(&mut self) -> usize {
        self.prompts
            .as_mut()
            .map_or(0, |(_, inbox)| inbox.waiting_len())
    }

    /// The id of the question the open panel is asking, or `None` when no prompt
    /// panel is open.
    ///
    /// Read from the panel's **own** [`crate::modal::ModalPurpose`] rather than from
    /// `prompt_open`, because the panel is what the window is drawing and the two
    /// can only disagree in one direction — a panel closed by something other than
    /// the bridge leaves `prompt_open` set until the next `tick`.
    pub fn open_prompt_id(&self) -> Option<crate::prompt::PromptId> {
        match self.modal.as_ref().map(|m| m.purpose) {
            Some(crate::modal::ModalPurpose::Prompt(id)) => Some(id),
            _ => None,
        }
    }
}
impl TerminalApp {
    /// Hands the window a prompt channel that was made **elsewhere**.
    ///
    /// ## Why the channel is not always made here
    ///
    /// The credential store may be the **vault file**, and the vault is
    /// encrypted with a master password: unlocking it means asking a question
    /// through the bridge. The store is built **before** the window exists —
    /// the window owns no files and no store — so it cannot be handed a bridge
    /// that the window makes.
    ///
    /// The channel is therefore made by the **caller** and given to both: the
    /// store gets the bridge, the window gets the inbox. One channel, two ends,
    /// and the window still answers every question on its own thread.
    pub fn with_prompt_channel(
        mut self,
        channel: (crate::prompt::PromptBridge, crate::prompt::PromptInbox),
    ) -> Self {
        self.prompts = Some(channel);
        self
    }

    /// The bridge a connect worker gets, cloned out of the window's own channel.
    ///
    /// `None` when the window has no connector, and the caller's problem then: there
    /// is nobody to answer a question.
    pub fn prompt_bridge(&self) -> Option<crate::prompt::PromptBridge> {
        self.prompts.as_ref().map(|(bridge, _)| bridge.clone())
    }
}
impl TerminalApp {
    /// Asks **where** the dropped files should go — the pane did not say.
    ///
    /// The whole drag comes through this one door: one drag has one destination,
    /// so a set of files is asked for **once** and the one answer carries every
    /// file of it. Asking file by file is how a two-file drop lost one of them —
    /// the window has one panel, and the second question overwrote the first.
    ///
    /// The field offers the session's **own** directory and never the root: the
    /// shell's reported directory when it has said one, and otherwise the
    /// session's **home** — the SFTP protocol's `.`. The panel used to hold a
    /// literal `/`, so a person who pressed *OK* without reading it sent the
    /// file to the root of the server instead of to the directory they were
    /// working in.
    pub(super) fn open_drop_prompt(&mut self, questions: Vec<crate::drop_upload::FolderQuestion>) {
        let Some(first) = questions.first() else {
            return;
        };
        let count = questions.len();
        let facts = self.terminal_facts();
        let default_folder = crate::drop_upload::folder_default(facts.cwd.as_deref());
        let modal = crate::drop_upload::folder_modal(&first.name, count, &default_folder);
        self.drop_prompt = Some(questions);
        self.open_modal(modal, crate::icons::dialog_icon("dialog.drop-prompt"));
        self.note = tr!("drop.ask-folder");
    }

    /// Whether the **folder** question is open.
    pub fn drop_prompt_is_open(&self) -> bool {
        self.drop_prompt.is_some()
    }

    /// How many files the open folder question carries — the size of the drag it
    /// belongs to.
    ///
    /// A read door for the same reason [`Self::drop_prompt_default`] is one: the
    /// number is what the panel says out loud, and a test or a driver that could
    /// not ask it could not tell *one file asked for* from *a set asked for once*.
    pub fn drop_prompt_count(&self) -> usize {
        self.drop_prompt.as_ref().map_or(0, Vec::len)
    }

    /// The folder the question **offers** — what the field holds before the
    /// person types anything.
    ///
    /// A read door and not a guess: the answer is taken out of the panel's own
    /// rows, so a test of "where does a drop go by default" reads the same
    /// value *OK* would submit, and the acceptance driver can read it back.
    pub fn drop_prompt_default(&self) -> Option<String> {
        let values = self.modal.as_ref().map(|modal| modal.submit())?;
        values
            .into_iter()
            .find(|(key, _)| key == crate::drop_upload::FOLDER)
            .map(|(_, value)| value)
    }

    /// A **button** of the folder question was pressed.
    pub(super) fn drop_prompt_button(&mut self, button: &str, values: Vec<(String, String)>) {
        match button {
            "cancel" => {
                // *Cancel* declines the drag the panel named — the whole set, not
                // one file of it.
                self.drop_prompt = None;
                self.close_modal();
            }
            "ok" => self.drop_prompt_submit(values),
            _ => {}
        }
    }

    /// The folder question was **submitted** — the same path the button
    /// takes, because a form that answers differently depending on how it was
    /// submitted has two answers to one question.
    ///
    /// The folder is the destination of **every** file the question carries, and
    /// the set is planned together: an answer that placed one file of a drag and
    /// forgot the rest was the defect itself.
    pub(super) fn drop_prompt_submit(&mut self, values: Vec<(String, String)>) {
        let Some(questions) = self.drop_prompt.clone() else {
            return;
        };
        let Some(folder) = crate::drop_upload::read_folder(&values) else {
            self.note = tr!("drop.bad-directory");
            return;
        };
        let plans = crate::drop_upload::plan_set_into(&questions, &folder);
        self.drop_prompt = None;
        self.close_modal();
        self.apply_drop_plans(plans);
    }
}
impl TerminalApp {
    /// Puts the "prompt visible" watch on the pane that has just opened.
    pub(super) fn start_prompt_watch(&mut self, name: &str) {
        let Some(at) = self.prompt_pending.iter().position(|(n, _)| n == name) else {
            return;
        };
        let (_, opened) = self.prompt_pending.remove(at);
        let Some(pane) = self.panes.last_mut() else {
            return;
        };
        let mut watch = crate::prompt_watch::PromptWatch::new(opened);
        watch.connected(std::time::Instant::now());
        pane.session.set_prompt_watch(watch);
    }

    /// Collects the watches that completed, and writes the report when one did.
    pub(super) fn poll_prompt_watches(&mut self) {
        let now = std::time::Instant::now();
        let mut done = false;
        for pane in self.panes.iter_mut() {
            let title = pane.tab.title.clone();
            if let Some(times) = pane
                .session
                .prompt_watch_mut()
                .and_then(|watch| watch.poll(now))
            {
                self.prompt_events.push((title, times));
                done = true;
            }
        }
        if done {
            self.write_metrics_report();
        }
    }
}
impl TerminalApp {
    // --- the prompts ---------

    /// Whether the **prompt jump** key may be taken by the window.
    ///
    /// The window's half of the "only when there is something to do" rule:
    /// the answer needs the **grid**, and the grid is the pane's.
    pub(super) fn prompt_key_is_taken(&self, previous: bool) -> bool {
        let Some(pane) = self.active_pane() else {
            return false;
        };
        prompt_jump_available(pane.session.terminal().grid(), previous)
    }

    /// Whether the **rerun** key may be taken by the window — the same rule,
    /// for the same reason ([`Self::prompt_key_is_taken`]).
    pub(super) fn rerun_key_is_taken(&self) -> bool {
        let Some(pane) = self.active_pane() else {
            return false;
        };
        rerun_available(pane.session.terminal().grid())
    }

    /// Moves the view to the previous or the next **prompt**.
    ///
    /// The **same operation** the `Alt+Up` and `Alt+Down` chords perform, and
    /// the same one the *Terminal → Commands…* panel's *Enter* performs (the
    /// panel's jump and the key's jump are one jump), so the two cannot
    /// disagree about where a prompt is.
    ///
    /// ## Why the prompt lands at the **top** of the view
    ///
    /// Because that is where the person is going to read from: the prompt is
    /// the first line of the command, and the output is below it. A prompt at
    /// the bottom of the view would hide the output behind the next screen.
    ///
    /// ## Why a prompt that is **on the screen** takes the view home
    ///
    /// Because the screen cannot scroll any further: the view's bottom is the
    /// last row, and a prompt that is on the screen is already visible.
    pub fn jump_to_prompt(&mut self, previous: bool) -> bool {
        let target = self
            .active_pane()
            .and_then(|pane| prompt_jump_target(pane.session.terminal().grid(), previous));
        let Some(target) = target else {
            self.note = if previous {
                tr!("status.no-earlier-prompt")
            } else {
                tr!("status.no-later-prompt")
            };
            return false;
        };
        let Some(session) = self.active_session_mut() else {
            self.note = tr!("status.no-session-to-jump");
            return false;
        };
        let terminal = session.terminal_mut();
        let grid = terminal.grid();
        let total = grid.scrollback_len() + grid.rows() as usize;
        let row = target.0.saturating_sub(grid.first_line_id().0) as usize;
        // The number of rows **above** the prompt that are hidden: the view
        // shows `rows` rows, and the prompt is its top.
        let hidden = total.saturating_sub(grid.rows() as usize + row);
        let delta = hidden as i64 - grid.viewport_top() as i64;
        terminal.scroll_by(delta);
        self.note = if previous {
            tr!("status.jumped-previous-prompt")
        } else {
            tr!("status.jumped-next-prompt")
        };
        self.request_redraw();
        true
    }

    /// Marks the **cursor's line** as a prompt — and sends nothing.
    ///
    /// ## Why it sends nothing
    ///
    /// Because the mark is the **window's** own: it is written on the row in
    /// the grid, and not into the program's output. A shell without the
    /// integration therefore gets prompt jumps, and a program cannot forge a
    /// mark by printing an escape sequence — the `OSC 133` marks and this one
    /// are the same kind of mark on the same row, but only the `OSC 133` ones
    /// come from the program.
    ///
    /// ## Why the mark goes on the **first** row of the cursor's line
    ///
    /// Because that is where the grid puts every other mark: a prompt that
    /// wrapped over three rows has one place to keep its mark, and a width
    /// change re-lays the rows.
    pub fn mark_the_prompt(&mut self) {
        let Some(session) = self.active_session_mut() else {
            self.note = tr!("status.no-session-to-mark");
            return;
        };
        let terminal = session.terminal_mut();
        if terminal.grid().modes().alt_screen {
            self.note = tr!("status.no-prompt-to-mark");
            return;
        }
        terminal
            .grid_mut()
            .apply_shell_mark(emuterra_termcore::ShellMark::Prompt);
        self.note = tr!("status.marked-prompt");
        self.request_redraw();
    }

    /// Puts the **last command**'s text back on the line — and never runs it.
    ///
    /// ## Why the bytes go out **without** a line ending
    ///
    /// Because the command's text is read off the screen, and a stranger's
    /// command can be planted there: `cat` of a file that holds `OSC 133`
    /// sequences prints marks the grid believes. A key that typed that text
    /// **and `Enter`** would run a stranger's command with one keystroke, so
    /// the text goes out on its own and the person presses `Enter`.
    ///
    /// The rule is not a hope about the text: a cell cannot hold a control
    /// character (`Grid::print` drops them), so the text read off the screen
    /// holds no carriage return and no line feed at all.
    ///
    /// ## Why the **analyser** is not run over the bytes
    ///
    /// Because it is not a paste: the analyser exists to catch a person
    /// pasting something dangerous, and running it over a command the person
    /// themselves ran a moment ago would open a panel about `curl … | sh` for
    /// their own history.
    ///
    /// ## Why the bytes are **bracketed** when the program asked for it
    ///
    /// Because the program asked for it, and the bracket is the program's own
    /// mode: a shell that reads a bracketed paste gets one, exactly as it
    /// would get one from a paste.
    pub fn rerun_last_command(&mut self) {
        let text = self
            .active_pane()
            .and_then(|pane| last_command_text(pane.session.terminal().grid()));
        let Some(text) = text else {
            self.note = tr!("status.no-command-to-restore");
            return;
        };
        let bracketed = self.pane_asked_for_bracket() && self.paste_config.bracketed;
        let mut bytes: Vec<u8> = Vec::with_capacity(text.len() + 16);
        if bracketed {
            bytes.extend_from_slice(emuterra_termcore::paste::PASTE_START.as_bytes());
        }
        bytes.extend_from_slice(text.as_bytes());
        if bracketed {
            bytes.extend_from_slice(emuterra_termcore::paste::PASTE_END.as_bytes());
        }
        let count = bytes.len();
        // The **terminal door** of the recorder, like a paste's: the bytes
        // that reach the program are the bytes a macro would replay.
        self.record_bytes(&bytes);
        let Some(pane) = self.active_pane_mut() else {
            self.note = tr!("status.no-session-to-restore");
            return;
        };
        match pane.session.write_input(&bytes) {
            Ok(()) => self.note = tr!("status.command-restored", "count" => &count.to_string()),
            Err(e) => self.note = tr!("status.session-refused-command", "e" => &e.to_string()),
        }
    }
}

/// A panel set aside while a question of its own work is shown over it. Its
/// state leaves the window with it, so no key, button or tick meant for the
/// question reaches it.
pub(super) struct ParkedPanel {
    modal: crate::modal::Modal,
    icon: crate::icons::IconId,
    scroll: usize,
    origin: Option<(f32, f32)>,
    parallel: Option<crate::parallel_dialog::ParallelDialog>,
    rotation: Option<crate::rotate_dialog::RotationState>,
    remote_keys: Option<crate::remote_keys_dialog::Dialog>,
    key_batch: Option<crate::key_batch_dialog::KeyBatch>,
}
