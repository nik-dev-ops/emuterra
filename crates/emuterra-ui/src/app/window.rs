use super::*;

/// The key of the **macro name panel**'s input row. The **Move to window…**
/// panel's list.
pub(super) const MOVE_WINDOWS_LIST: &str = "move-windows";
/// The key of the **split → Bookmark…** picker's list.
pub(super) const SPLIT_BOOKMARK_LIST: &str = "split-bookmarks";
/// The foot's action of the **Move to window…** panel.
pub(super) const MOVE_WINDOWS_MOVE: &str = "move";
/// The foot's action of the **Split to a bookmark…** picker.
pub(super) const SPLIT_BOOKMARK_SPLIT: &str = "split";
/// The way out of both pickers (the answer that changes nothing is last).
pub(super) const PICKER_CANCEL: &str = "cancel";

/// The standard foot of a **picker** — the panel whose answer is *which row*.
///
/// The action the panel exists for is the primary and stands **first**;
/// it is **disabled** until a row is chosen and the footer's status says why;
/// *Cancel* stands last. [`TerminalApp::refresh_picker_foot`] enables it in the
/// frame the row is chosen.
pub(super) fn picker_foot(primary: &str, label: &str) -> crate::modal::ModalRow {
    crate::modal::ModalRow::Buttons {
        buttons: vec![
            crate::modal::ModalButton::new(primary, label)
                .primary()
                .disabled(),
            crate::modal::ModalButton::new(PICKER_CANCEL, tr!("button-cancel")),
        ],
        selected: 0,
    }
}

/// The close question's *Close* button.
pub(super) const CLOSE_CONFIRM_CLOSE: &str = "close";

/// The counted rows of the sentence that says how many transfers a close
/// cancels.
const CLOSE_TRANSFERS_KEYS: [&str; 3] = [
    "close.transfers-one",
    "close.transfers-few",
    "close.transfers-many",
];

/// The close question's *Cancel* button.
pub(super) const CLOSE_CONFIRM_CANCEL: &str = "cancel";

/// What a close question is about.
///
/// **One question, three scopes**: the window's own close (the cross), the
/// program's quit (`Ctrl+Q`, the menu, the *Exit* button) and one tab with a
/// live session in it. All three are answered by the same panel and are
/// switched on by the same setting, `general.confirm_close_with_sessions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CloseScope {
    /// This window only.
    Window,
    /// The whole program.
    Quit,
    /// One tab, by its identity.
    Tab(u64),
    /// Every tab of this window; the window stays.
    AllTabs,
    /// One pane (the focused one of a tab), by its identity.
    Pane(crate::pane_tree::PaneId),
}
impl TerminalApp {
    /// Saves the window's own geometry.
    ///
    /// ## Why the router asks the app and not for the window
    ///
    /// Because the router (`windows.rs`) may only reach the window through
    /// [`TerminalApp`]'s public surface, and a public accessor for the window
    /// itself is a wider door than the one thing the router needs: it saves
    /// the geometry. So the door is the saving, and the window stays private.
    ///
    /// The **path belongs to the window**: it was resolved when the window was
    /// created, and this method passes no path — a path here would be a second
    /// answer to where the geometry lives, and the Quit arm has no router to
    /// ask for one.
    pub fn save_window_geometry(&self) -> Result<(), crate::geometry::GeometryError> {
        match self.window.as_ref() {
            Some(window) => window.save_geometry(),
            // No window means nothing to save: a close that arrives twice, or a
            // window that never opened, is not a fault.
            None => Ok(()),
        }
    }

    /// Closes the window: **saves its geometry first**, then drops it.
    ///
    /// ## Why the save is here and not in the router
    ///
    /// Because the app is what drops the window: `self.window = None` is the
    /// app's own line, in seven places, and the router never sees the window
    /// again afterwards. A save in the router is a save of a window that is
    /// already gone — the geometry is a fact about a **live** window.
    ///
    /// So the app closes its window through **this** method, and every one of
    /// the seven sites calls it. The rule is then true by construction rather
    /// than by remembering: a new path that drops the window cannot forget to
    /// save it, because there is no other way to drop it.
    pub(super) fn close_window(&mut self) {
        // A recording that is still running is **saved**: the close
        // question said so, and the macro is what the person was making. Every
        // path that ends the window comes through here, so none of them can
        // discard it.
        //
        // The save is the one that **keeps the work**: a name that was taken in
        // the meantime is not a reason to throw the steps away when the window
        // is closing and there is nobody left to free the name.
        if self.macro_recorder.is_some() {
            self.save_recording();
        }
        // The layout file, **while the tabs are still there**: every site that
        // calls this clears the panes and the tabs right after, and the router
        // writes the layout once more when the loop ends — a write that found no
        // tabs wrote `tabs = []` over the person's layout.
        self.write_layout_final();
        if let Err(error) = self.save_window_geometry() {
            tracing::warn!("the window geometry could not be saved: {error}");
        }
        self.window = None;
        self.shutdown();
    }

    /// Stops everything this window started, **without waiting** for any of it
    /// (CODE-A-6): the transfer workers of every pane, the bookmark and config
    /// tunnels and the tunnel runtime behind them, the edit and sync workers, and
    /// the questions that are still waiting for an answer.
    ///
    /// Every close path goes through [`Self::close_window`], so every close path
    /// comes here — after the layout write, which needs the panes. The workers'
    /// `Drop` joins their threads, and a stalled network call must not stop the
    /// event loop of the **other** windows, so each is dropped on a thread of its
    /// own; the signal to stop is sent at once, by the drop.
    pub(super) fn shutdown(&mut self) {
        let owners: Vec<crate::pane_tree::PaneId> = self.panes.iter().map(|p| p.id).collect();
        for owner in owners {
            self.stop_bookmark_tunnels(owner);
            self.stop_config_forwards(owner);
        }
        for entry in std::mem::take(&mut self.queue_workers) {
            drop_off_thread(entry);
        }
        if let Some(mut tunnels) = self.tunnels.take() {
            tunnels.release();
        }
        self.end_sync_worker();
        // Dropping it does not wait; the last saves run on its own thread.
        self.edit_workers.clear();
        self.cancel_pending_prompts();
    }

    /// The display backend this window's **effective** settings ask for.
    ///
    /// ## Why the app answers and the router asks
    ///
    /// Because the app is what holds the settings the window is actually
    /// running with: `main.rs` reads the file, applies the **profile** in
    /// memory and hands the result here with `with_settings`. Reading the file
    /// again would lose the profile — a second answer to "what settings is this
    /// window running with". So the door reads the app's own settings and the
    /// router asks it before it builds the loop.
    ///
    /// The file's **path** stays separate (`settings_path`): that is where the
    /// settings **dialog** writes, a different question from which values this
    /// window runs with, and the app holds both.
    ///
    /// A settings file that was missing or unreadable is already `main.rs`'s
    /// fallback to the schema's defaults, whose `ui.display_backend` is
    /// `auto` — the first run's behaviour.
    pub fn display_backend(&self) -> crate::window::DisplayBackend {
        crate::window::DisplayBackend::from_settings(&self.settings)
    }
}
impl TerminalApp {
    /// The request about a pane, **taken**.
    ///
    /// Taken and not read, because a request that is read twice would move
    /// the same pane twice.
    pub fn pane_request(&mut self) -> Option<crate::windows::PaneRequest<winit::window::WindowId>> {
        self.pending_pane_request.take()
    }

    /// Move the focused pane into a **new window** of this process.
    ///
    /// ## The refusal
    ///
    /// A window with **one** pane has nothing to detach: the pane would go
    /// into a new window and the old one would be left with nothing to show.
    /// That is refused, and the refusal is a **sentence** in the status strip
    /// — the place this project says things in.
    ///
    /// ## What it does **not** do
    ///
    /// It does not move the pane: the window **asks** the router to, and the
    /// router is the only thing that may create a window.
    pub fn detach_focused_pane(&mut self) -> bool {
        let Some(id) = self.focused_pane_id() else {
            self.note = tr!("detach.no-pane").to_string();
            return false;
        };
        if self.panes.len() <= 1 {
            self.note = tr!("detach.only-pane").to_string();
            return false;
        }
        self.pending_pane_request = Some(crate::windows::PaneRequest::Detach(id));
        true
    }

    /// Ask for a **new window** of this process with a fresh local shell (*Terminal → New
    /// window*, `Ctrl+Shift+N`, `emt open --new-window`).
    ///
    /// The window only **asks**: the router is the one thing that may create a window, and it
    /// makes the new application from this window's configuration, so the shell is the same.
    /// An application with no pane opens its own local shell when its window is created
    /// (`TerminalApp::open`), which is what makes the new window usable.
    pub fn request_new_window(&mut self) {
        self.pending_pane_request = Some(crate::windows::PaneRequest::NewWindow);
    }

    /// Moves the **focused pane of the session tab `tab`** into a new window (the tab menu's
    /// *Move to new window*). A window with one pane has nothing to give away.
    pub fn move_tab_to_new_window(&mut self, tab: usize) -> bool {
        let Some(id) = self.tabs.get(tab).map(|t| t.focused) else {
            self.note = tr!("detach.no-pane").to_string();
            return false;
        };
        if self.panes.len() <= 1 {
            self.note = tr!("detach.only-pane").to_string();
            return false;
        }
        self.pending_pane_request = Some(crate::windows::PaneRequest::Detach(id));
        true
    }

    /// Move the focused pane into **another** window of this process.
    ///
    /// The pane goes there as a **new tab**.
    pub fn move_focused_pane_to(&mut self, target: winit::window::WindowId) -> bool {
        let Some(id) = self.focused_pane_id() else {
            self.note = tr!("detach.no-pane").to_string();
            return false;
        };
        if self.panes.len() <= 1 {
            self.note = tr!("detach.only-pane").to_string();
            return false;
        }
        self.pending_pane_request = Some(crate::windows::PaneRequest::MoveTo(id, target));
        true
    }

    /// The windows the **Move to window…** panel offers, by their id.
    ///
    /// `None` is *New window* — the window the person gets when they do not
    /// want one of the others.
    pub fn move_targets(&self) -> Vec<Option<winit::window::WindowId>> {
        self.move_targets.clone()
    }

    /// The **other** windows of this process, by their title.
    ///
    /// Empty when the window was not told about the process's windows — a
    /// window built by a test or by an example has no registry, and says so
    /// rather than guessing.
    pub fn other_windows(&self) -> Vec<(winit::window::WindowId, String)> {
        let (Some(registry), Some(me)) = (self.window_registry.as_ref(), self.window_id) else {
            return Vec::new();
        };
        registry.others(me)
    }

    /// The window's own name in the registry — its **first tab's** title, or
    /// the window's own title when it has no tab.
    pub fn registry_title(&self) -> String {
        let titles = self.tab_titles();
        titles
            .iter()
            .find(|tab| !tab.home)
            .map(|tab| tab.title.clone())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| self.title.clone())
    }

    /// A **new** application for a new window of this process.
    ///
    /// ## Why the new window is **this** window's configuration
    ///
    /// Because the pane that arrives in it was made with these settings: the
    /// same shell, the same terminal bounds, the same faces, the same
    /// palette. A window that drew it with other settings would show it
    /// differently from the window it came from, and a person would say the
    /// pane changed when it moved.
    ///
    /// ## What the new window does **not** have
    ///
    /// The **layout sink**: the layout file holds one window's shape, and a
    /// second writer would overwrite the first one's. The windows' own
    /// shapes in one file are a later task.
    pub fn new_application(&mut self) -> Option<TerminalApp> {
        // The new window's first pane is a **placeholder**: the pane that
        // arrives in it is the one the person moved.
        let session = crate::session::Session::placeholder(RESTORED_PANE_COLS, RESTORED_PANE_ROWS);
        let mut app = TerminalApp::with_session(
            self.title.clone(),
            session,
            self.metrics,
            self.faces.clone(),
            self.bindings.clone(),
            self.max_fps,
            self.chrome.clone(),
        );
        // The placeholder goes: a window that shows a pane nobody opened is a
        // window that lies about what is in it.
        if let Some(id) = app.focused_pane_id() {
            let _ = app.take_pane(id);
        }
        // The configuration the arriving pane needs.
        //
        // The **whole** plan, not the program alone: a pane that runs the
        // program without the integration's arguments and environment is a pane
        // whose prompt the terminal does not know.
        app.local_shell_plan = self.local_shell_plan.clone();
        app.terminal_config = self.terminal_config.clone();
        app.connector = self.connector.clone();
        // **Its own** connect channel and prompt channel. The connector is
        // shared, the channels are not: a connect started in this window
        // reports its session to this window, and its password, host-key and
        // passphrase questions are answered here — a window without them has a
        // connector it can never use ("no session bridge") and, if it shared
        // the owner's, would put its questions into another window. Closing
        // the window cancels exactly the questions of its own channel.
        if app.connector.is_some() {
            let (opening, opened) = std::sync::mpsc::channel();
            app.opening = Some(opening);
            app.opened = Some(opened);
            app.prompts = Some(crate::prompt::prompt_channel());
        }
        app.scroll_on_output = self.scroll_on_output;
        app.scroll_on_keystroke = self.scroll_on_keystroke;
        app.broadcast_enter_only = self.broadcast_enter_only;
        app.host_facts = self.host_facts.clone();
        app.filter_mode = self.filter_mode;
        app.note_ms = self.note_ms;
        app.tooltip_delay_ms = self.tooltip_delay_ms;
        app.tree = self.tree.clone();
        app.all_rows = self.all_rows.clone();
        app.collapsed = self.collapsed.clone();
        app.syntax = self.syntax.clone();
        app.syntax_options = self.syntax_options;
        app.bookmark_syntax = self.bookmark_syntax.clone();
        app.settings = self.settings.clone();
        app.help_page.set_about(self.help_page.about().to_vec());
        app.mouse = self.mouse;
        app.motion_limiter = self.motion_limiter.clone();
        app.paste_config = self.paste_config.clone();
        app.osc52_policy = self.osc52_policy;
        app.copy_config = self.copy_config;
        app.cursor = self.cursor;
        app.layout_config = self.layout_config.clone();
        app.window_registry = self.window_registry.clone();
        app.confirm_close_with_sessions = self.confirm_close_with_sessions;
        // **Where the window's facts come from**.
        //
        // The paths, the credential store and the defaults every connect and every
        // panel is resolved with. A window made without them is a window whose Quick
        // connect reads a bookmark's name as a **host name** ("No such host is known"),
        // whose panels have no hosts to list, and whose connects ignore the bookmark's
        // port and user. They are the same files and the same store as the window's
        // they come from: the window owns no file of its own, so there is no second
        // copy to keep in step.
        app.host_source = self.host_source.clone();
        app.rotation_source = self.rotation_source.clone();
        app.ssh_config_path = self.ssh_config_path.clone();
        app.settings_path = self.settings_path.clone();
        app.popup_help_overrides = self.popup_help_overrides.clone();
        app.popup_disclosure_overrides = self.popup_disclosure_overrides.clone();
        app.recent_connections = self.recent_connections.clone();
        app.connect_defaults = self.connect_defaults.clone();
        app.keygen_defaults = self.keygen_defaults.clone();
        app.state_paths = self.state_paths.clone();
        app.edit_cache = self.edit_cache.clone();
        app.parallel_setup = self.parallel_setup.clone();
        app.parallel_runner = self.parallel_runner.clone();
        app.credential_cache = self.credential_cache.clone();
        app.host_summary_source = self.host_summary_source.clone();
        app.file_picker = self.file_picker.clone();
        app.tree_sort = self.tree_sort;
        app.tree_state_path = self.tree_state_path.clone();
        app.macro_dir = self.macro_dir.clone();
        app.serial_targets = self.serial_targets.clone();
        app.serial_setup = self.serial_setup.clone();
        app.double_click_ms = self.double_click_ms;
        app.selection_word_chars = self.selection_word_chars.clone();
        app.copy_mode_enabled = self.copy_mode_enabled;
        app.url_modifier = self.url_modifier;
        app.url_underline = self.url_underline;
        app.url_opener = self.url_opener.clone();
        app.file_opener = self.file_opener.clone();
        app.system_bell = self.system_bell;
        Some(app)
    }

    /// The window is gone: the registry forgets it.
    pub(super) fn forget_in_registry(&mut self) {
        let (Some(registry), Some(id)) = (self.window_registry.as_ref(), self.window_id) else {
            return;
        };
        registry.remove(id);
    }

    /// The window's own name in the registry, written down.
    ///
    /// The **first tab's** title, or the window's own title when it has no
    /// tab — a window with nothing in it is named after itself.
    pub(super) fn publish_registry_title(&mut self) {
        let (Some(registry), Some(id)) = (self.window_registry.as_ref(), self.window_id) else {
            return;
        };
        let title = self.registry_title();
        registry.set_title(id, title);
    }

    /// The **Move to window…** panel.
    ///
    /// The panel lists the **other** windows of the process by their first
    /// tab's title, and *New window* first — the window the person gets when
    /// they do not want one of the others.
    pub fn open_move_to_window(&mut self) -> bool {
        self.move_targets = Vec::new();
        let mut items = vec![crate::modal::ListItem::plain(tr!("detach.new-window"))];
        self.move_targets.push(None);
        for (id, title) in self.other_windows() {
            items.push(crate::modal::ListItem::plain(title));
            self.move_targets.push(Some(id));
        }
        let mut modal = crate::modal::Modal::new(
            tr!("detach.choose-title"),
            vec![
                // The **schema's** own number of rows (`ui.dialog_list_rows`) — the
                // same number every other list shows.
                crate::modal::ModalRow::list(MOVE_WINDOWS_LIST, items),
                picker_foot(MOVE_WINDOWS_MOVE, &tr!("button-move")),
            ],
        )
        .with_purpose(crate::modal::ModalPurpose::MoveToWindow);
        // A disabled button says why: the reason stands in the footer's
        // status until a row is chosen.
        modal.footer_status = Some(tr!("detach.choose-first").to_string());
        // The **move to window** list is a **page**. The plan called it an
        // **inline row** of "the page it belongs to" — and the window has no
        // such page: the list is about the **windows of the process**, and the
        // pages the window has are the Settings, the Files, the Help, the
        // Diagnostics and the Commands, and none of them is about the panes.
        // So it is a centred **pop-up** of its own.
        self.open_modal(modal, crate::icons::dialog_icon("dialog.move-to-window"));
        true
    }

    /// The **close** question: a window with sessions asks before it goes.
    ///
    /// The panel's **default** is *Cancel*: a stray `Enter` must not close a
    /// window with a running session in it.
    ///
    /// ## The body sentences are never help rows
    ///
    /// The catalogue's site here is these rows, and at the code they are not
    /// an explanation of a control — they are **what the *Close* button
    /// answers**: that the window leaves sessions behind, and that a running
    /// recording is **saved** by the close. A panel whose
    /// question the help toggle can hide is a bare button pair about
    /// nothing, so every arm keeps `ModalRow::Text` — the file-ops delete
    /// count's rule (dcda28f2), for a confirmation that costs something.
    ///
    /// ## The kind is **stated**
    ///
    /// These sentences sit at row 0, and the constructor used to promote a
    /// row-0 `Text` past its character threshold to a help line (the
    /// intro-line rule) — so whether the toggle could hide a confirmation was a
    /// character count: the tab arm's English sentence passed the threshold
    /// and its Serbian one did not, and a recording name of eight characters
    /// led the panel past it when no session sentence was drawn first. The
    /// panel now **states** that its first line is a question
    /// ([`crate::modal::FirstRowKind::Question`]), and the promotion does not
    /// touch it in either language.
    pub(super) fn ask_close_confirm(&mut self, scope: CloseScope) {
        // Asked again while the question is open (a second `Ctrl+Q`, a second
        // cross): the question is already there, and a second panel over it
        // would be a question nobody can answer.
        if self.modal_purpose() == Some(crate::modal::ModalPurpose::CloseConfirm) {
            return;
        }
        // A question shown over a panel is answered "cancel" first, so its
        // worker is not left waiting behind the close question.
        if self.parked.is_some() {
            self.finish_modal(crate::modal::ModalResult::Cancelled);
            self.answer_prompts();
        }
        self.close_scope = scope;
        let (title, text) = match scope {
            CloseScope::Window => (tr!("close.confirm-title"), tr!("close.confirm-text")),
            CloseScope::Quit => (tr!("quit.confirm-title"), tr!("quit.confirm-text")),
            CloseScope::AllTabs => (
                tr!("close-all-tabs.confirm-title"),
                tr!("close-all-tabs.confirm-text"),
            ),
            CloseScope::Tab(_) | CloseScope::Pane(_) => (
                tr!("close-tab.confirm-title"),
                tr!("close-tab.confirm-text"),
            ),
        };
        // The quit question's button says "Quit", not "Close".
        // The close kills the live sessions: the filled danger style is the
        // primary of a destructive confirm (UDS section 4). With nothing running
        // the question costs nothing and keeps the accent.
        let yes = if scope == CloseScope::Quit {
            crate::modal::ModalButton::new(CLOSE_CONFIRM_CLOSE, tr!("button-quit"))
        } else {
            crate::modal::ModalButton::new(CLOSE_CONFIRM_CLOSE, tr!("button-close"))
        };
        let yes = if self.panes.is_empty() {
            yes.primary()
        } else {
            yes.destructive_primary()
        };
        let mut rows = Vec::new();
        // A running recording is named, and the sentence says what closing does
        // to it: the macro is **saved** (the safer of the two answers, and the one
        // that loses nothing).
        let recording = self.macro_recorder.as_ref().map(|r| r.name().to_string());
        let ends_window = matches!(scope, CloseScope::Window | CloseScope::Quit);
        match recording {
            // Both sentences of this arm are `Text` rows and **not** `Help`
            // ones: the first is the confirmation the *Close* button
            // answers, the second names the recording and says the close
            // **saves** it — either one hidden with the help off would leave
            // the buttons deciding without a question.
            Some(name) if ends_window => {
                if self.confirm_close_with_sessions && !self.panes.is_empty() {
                    rows.push(crate::modal::ModalRow::Text(text.to_string()));
                }
                let sentence = if scope == CloseScope::Quit {
                    tr!("quit.recording-text", "name" => &name)
                } else {
                    tr!("close.recording-text", "name" => &name)
                };
                rows.push(crate::modal::ModalRow::Text(sentence));
            }
            _ => rows.push(crate::modal::ModalRow::Text(text.to_string())),
        }
        let transfers = self.unfinished_transfers(scope);
        if transfers > 0 {
            rows.push(crate::modal::ModalRow::Text(emuterra_session::tr_counted!(
                CLOSE_TRANSFERS_KEYS,
                transfers,
                "count" => &transfers.to_string()
            )));
        }
        rows.push(crate::modal::ModalRow::Buttons {
            buttons: vec![
                yes,
                crate::modal::ModalButton::new(CLOSE_CONFIRM_CANCEL, tr!("button-cancel")),
            ],
            selected: 1,
        });
        let modal = crate::modal::Modal::new_with_first_row(
            title,
            rows,
            crate::modal::FirstRowKind::Question,
        )
        .with_purpose(crate::modal::ModalPurpose::CloseConfirm);
        self.open_modal(modal, crate::icons::dialog_icon("dialog.close-confirm"));
    }

    /// The **split → Bookmark…** picker: the bookmarks and the ssh
    /// config's aliases, in one list; the one that is chosen gets the new pane.
    ///
    /// It is the *Move to window…* panel's shape — a list on a page — because it
    /// is the same question: *which of these?* Nothing is split until a name is
    /// chosen.
    pub fn open_split_bookmark_picker(&mut self) -> bool {
        let mut names: Vec<String> = Vec::new();
        if let Some(source) = self.host_source.as_ref() {
            if let Ok(bookmarks) =
                emuterra_session::bookmarks::BookmarkStore::new(source.bookmarks.clone()).load()
            {
                names.extend(bookmarks.into_iter().map(|b| b.name));
            }
        }
        if let Some(candidates) = self.host_candidates() {
            names.extend(candidates.into_iter().map(|c| c.alias));
        }
        names.sort();
        names.dedup();
        if names.is_empty() {
            self.note = tr!("status.split-no-bookmarks");
            return false;
        }
        let items = names
            .iter()
            .map(|n| crate::modal::ListItem::plain(n.clone()))
            .collect();
        self.split_bookmarks = names;
        let mut modal = crate::modal::Modal::new(
            tr!("split-bookmark.title"),
            vec![
                crate::modal::ModalRow::list(SPLIT_BOOKMARK_LIST, items),
                picker_foot(SPLIT_BOOKMARK_SPLIT, &tr!("button-split")),
            ],
        )
        .with_purpose(crate::modal::ModalPurpose::MoveToWindow);
        modal.footer_status = Some(tr!("split-bookmark.choose-first").to_string());
        self.open_modal(modal, crate::icons::dialog_icon("dialog.split-bookmark"));
        true
    }

    /// The names the split picker lists, in list order.
    pub fn split_bookmark_names(&self) -> &[String] {
        &self.split_bookmarks
    }

    /// The picker's answer: split the focused pane vertically and connect the new
    /// pane to the chosen name. The tab keeps its title.
    pub fn split_bookmark_chosen(&mut self, index: usize) -> bool {
        let Some(name) = self.split_bookmarks.get(index).cloned() else {
            return false;
        };
        self.close_modal();
        self.split_bookmark = Some(name);
        self.split_pane(crate::split::SplitAxis::Vertical)
    }

    /// The **Move to window…** panel's answer: the window that was chosen.
    ///
    /// `None` is *New window* — the pane goes into a window of its own.
    pub(super) fn move_to_window_chosen(&mut self, index: usize) -> bool {
        let Some(target) = self.move_targets.get(index).copied() else {
            return false;
        };
        self.close_modal();
        match target {
            Some(id) => self.move_focused_pane_to(id),
            None => self.detach_focused_pane(),
        }
    }

    /// Brings a **picker's** foot up to date with its list: the
    /// primary is enabled in the frame a row is chosen, and the reason it was
    /// disabled leaves the footer's status with it.
    ///
    /// Called from every path that can change the list's selection — the
    /// keyboard's, the pointer's, the wheel's and the dialog window's — because
    /// "the condition is met" and "the button says so" are one frame.
    pub(super) fn refresh_picker_foot(&mut self) {
        let Some(modal) = self.modal.as_mut() else {
            return;
        };
        if modal.purpose != crate::modal::ModalPurpose::MoveToWindow {
            return;
        }
        let chosen = modal.list_touched;
        let list = modal
            .rows
            .iter()
            .position(|row| matches!(row, crate::modal::ModalRow::List { .. }));
        let mut key = None;
        for row in modal.rows.iter_mut() {
            if let crate::modal::ModalRow::Buttons { buttons, .. } = row {
                for button in buttons.iter_mut() {
                    if button.role == crate::modal::ButtonRole::Primary {
                        button.enabled = chosen;
                        key = Some(button.key.clone());
                    }
                }
            }
        }
        let status = match (chosen, list, key.as_deref()) {
            (false, Some(_), Some(MOVE_WINDOWS_MOVE)) => {
                Some(tr!("detach.choose-first").to_string())
            }
            (false, Some(_), Some(SPLIT_BOOKMARK_SPLIT)) => {
                Some(tr!("split-bookmark.choose-first").to_string())
            }
            _ => None,
        };
        modal.footer_status = status;
    }

    /// The **picker's** foot button: *Move* / *Split* answers the row
    /// the list has chosen, *Cancel* changes nothing and closes the panel.
    pub(super) fn picker_button(&mut self, button: &str) -> bool {
        // A **disabled** primary answers nothing: the row was never
        // chosen, so there is nothing to move or split.
        let chosen = self.modal.as_ref().is_some_and(|m| m.list_touched);
        let list = self.modal.as_ref().and_then(|modal| {
            modal.rows.iter().find_map(|row| match row {
                crate::modal::ModalRow::List { key, selected, .. }
                    if key == MOVE_WINDOWS_LIST || key == SPLIT_BOOKMARK_LIST =>
                {
                    Some((key.clone(), *selected))
                }
                _ => None,
            })
        });
        match (button, list) {
            (PICKER_CANCEL, _) => {
                self.close_modal();
                true
            }
            (MOVE_WINDOWS_MOVE, Some((key, index))) if key == MOVE_WINDOWS_LIST && chosen => {
                self.move_to_window_chosen(index)
            }
            (SPLIT_BOOKMARK_SPLIT, Some((key, index))) if key == SPLIT_BOOKMARK_LIST && chosen => {
                self.split_bookmark_chosen(index)
            }
            (MOVE_WINDOWS_MOVE | SPLIT_BOOKMARK_SPLIT, _) => {
                // Nothing chosen yet: the button says so and the panel stays.
                true
            }
            _ => {
                self.close_modal();
                true
            }
        }
    }

    /// Whether a close of the window or of the program asks first: the
    /// setting says so and a session is there to end.
    ///
    /// A **recording that is running** always asks: the question
    /// names the macro and says what closing does to it, and it is asked even
    /// when `general.confirm_close_with_sessions` is off, because the setting is
    /// about sessions and a recording is not one.
    pub(super) fn close_needs_confirm(&self) -> bool {
        self.chrome.confirm_quit
            && ((self.confirm_close_with_sessions && !self.panes.is_empty())
                || self.macro_recorder.is_some()
                || self.unfinished_transfers(CloseScope::Window) > 0)
    }

    /// How many transfers a close of `scope` would cancel: the queue's
    /// unfinished rows of the panes it closes.
    fn unfinished_transfers(&self, scope: CloseScope) -> usize {
        let Some(files) = self.files.as_ref() else {
            return 0;
        };
        let owners = match scope {
            CloseScope::Window | CloseScope::Quit | CloseScope::AllTabs => None,
            CloseScope::Pane(id) => Some(vec![id]),
            CloseScope::Tab(id) => Some(
                self.tabs
                    .iter()
                    .find(|tab| tab.id == id)
                    .map(|tab| tab.tree.leaves())
                    .unwrap_or_default(),
            ),
        };
        files
            .queue
            .rows()
            .iter()
            .filter(|row| !row.state.is_finished())
            .filter(|row| {
                owners.as_ref().is_none_or(|owners| {
                    self.queue_workers.iter().any(|entry| {
                        let span =
                            entry.id_base..entry.id_base + crate::queue_worker::WORKER_ID_SPAN;
                        owners.contains(&entry.owner)
                            && (span.contains(&row.id) || entry.planned.contains(&row.id))
                    })
                })
            })
            .count()
    }

    /// Whether closing **this pane** asks first: the setting says so and the
    /// pane is a live remote session.
    pub(super) fn pane_close_needs_confirm(&self, pane: usize) -> bool {
        let Some(pane) = self.panes.get(pane) else {
            return false;
        };
        (self.confirm_close_with_sessions && pane.origin.is_host() && pane.tab.connected)
            || self.unfinished_transfers(CloseScope::Pane(pane.id)) > 0
    }

    /// Whether closing **this tab** asks first: the setting says so and the
    /// tab holds a **live remote** session.
    pub(super) fn tab_close_needs_confirm(&self, session_tab: usize) -> bool {
        let Some(tab) = self.tabs.get(session_tab) else {
            return false;
        };
        if self.unfinished_transfers(CloseScope::Tab(tab.id)) > 0 {
            return true;
        }
        if !self.confirm_close_with_sessions {
            return false;
        }
        tab.tree.leaves().iter().any(|id| {
            self.pane_index_of(*id)
                .and_then(|index| self.panes.get(index))
                .is_some_and(|pane| pane.origin.is_host() && pane.tab.connected)
        })
    }

    /// The close question's answer, when the person gave *Close*: this window
    /// goes (the router closes it) or the whole program does (`Quit`).
    pub(super) fn take_close_answer(&mut self) -> Option<crate::windows::RoutedOutcome> {
        if !std::mem::take(&mut self.close_confirmed) {
            return None;
        }
        let quit = self.close_scope == CloseScope::Quit;
        self.close_window();
        self.panes.clear();
        self.tabs.clear();
        self.cancel_pending_prompts();
        Some(if quit {
            crate::windows::RoutedOutcome::Quit
        } else {
            crate::windows::RoutedOutcome::Close
        })
    }

    /// The close question's answer: *Close* closes this window — or the
    /// program, or the tab, by what the question was about.
    pub(super) fn close_confirm_chosen(&mut self, button: &str) -> bool {
        if button == CLOSE_CONFIRM_CLOSE {
            self.close_modal();
            if let CloseScope::Pane(id) = self.close_scope {
                // The focused pane of a tab (`Ctrl+Shift+W`): the pane goes,
                // and the tab with it when it was the last one.
                if let Some(index) = self.pane_index_of(id) {
                    if !self.close_pane(index) {
                        self.request_close();
                    }
                }
                return true;
            }
            if self.close_scope == CloseScope::AllTabs {
                self.close_all_tabs_now();
                return true;
            }
            if let CloseScope::Tab(id) = self.close_scope {
                // One tab: no router is involved, the tab simply goes.
                let strip = self
                    .tabs
                    .iter()
                    .position(|tab| tab.id == id)
                    .map(|session| crate::tabs::tab_of_session(self.home_tab(), session));
                if let Some(strip) = strip {
                    self.close_tab_now(strip);
                }
                return true;
            }
            self.close_confirmed = true;
            return true;
        }
        // *Cancel* — and anything else the panel does not own.
        self.close_modal();
        true
    }

    /// The **registry** the process's windows share — handed over by the
    /// caller (`main.rs`), because the window owns no state of its own here
    /// either.
    pub fn with_window_registry(mut self, registry: crate::windows::WindowRegistry) -> Self {
        self.window_registry = Some(registry);
        self
    }

    /// Whether a window with **sessions** asks before it closes
    /// (`general.confirm_close_with_sessions`).
    pub fn with_confirm_close_with_sessions(mut self, confirm: bool) -> Self {
        self.confirm_close_with_sessions = confirm;
        self
    }
}
impl TerminalApp {
    /// Whether the window has asked to **close**.
    ///
    /// The router asks this every turn of the loop, and it is what carries
    /// out the request — the window may ask, but only the router may take a
    /// window out of the process.
    ///
    /// A **read** and not a take: the flag is also read by the mouse path,
    /// which closes the window itself, and a flag that was taken here would be
    /// gone by the time the mouse looked for it.
    pub fn wants_to_close(&mut self) -> bool {
        self.closing_requested
    }

    /// Whether the last click closed the **last** tab and the window should follow.
    ///
    /// Reads and clears the flag, because the handler acts on it once and a flag left
    /// set would close the window on the *next* click as well.
    pub fn window_should_close(&mut self) -> bool {
        std::mem::take(&mut self.closing_requested)
    }
}

/// Drops a worker on a thread of its own: its `Drop` joins the worker's thread,
/// and the window that is closing must not wait for it.
pub(super) fn drop_off_thread<T: Send + 'static>(value: T) {
    let _ = std::thread::Builder::new()
        .name("emuterra-shutdown".to_string())
        .spawn(move || drop(value));
}
