use super::*;

impl TerminalApp {
    // ── The SFTP side tab ─────────────────────────────────

    /// The settings the **SFTP pane** reads.
    ///
    /// The window owns **no** settings, so the binary reads them out of the
    /// schema and hands them over; the defaults are the schema's own.
    pub fn set_sftp_settings(mut self, settings: crate::sftp_pane::SftpSettings) -> Self {
        self.sftp_parent_key = parse_binding(&settings.parent_key);
        self.sftp_refresh_key = parse_binding(&settings.refresh_key);
        // The **remembered state** of the browser: the file is read **once**,
        // when the settings that name it arrive, and a file that cannot be
        // read is **no state** — not a fault, and not an empty state that
        // overwrites what was there.
        if let Some(path) = settings.state_path.clone() {
            match emuterra_session::sftp_state::load(&path) {
                Ok(Some(state)) => self.sftp_state = state,
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(path = %path.display(), error = %error, "the SFTP state file could not be read");
                }
            }
        }
        self.sftp_settings = settings;
        // The two keys the **browser** reads now that it is a browser and not a
        // listing: select every row and ask for a path. They are the schema's
        // own (`sftp.select_all_key`, `sftp.path_key`) and not a second copy of
        // `ctrl+a`/`ctrl+l` in the window.
        self.sftp_select_all_key =
            parse_binding(self.settings.str_or_default("sftp.select_all_key"));
        self.sftp_path_key = parse_binding(self.settings.str_or_default("sftp.path_key"));
        // The Explorer keys of the sidebar: the Commander copy key refreshes
        // here (there is no other pane), and rename and delete are the
        // settings' own.
        self.sftp_copy_key = parse_binding(self.settings.str_or_default("sftp.copy_key"));
        self.sftp_rename_key = parse_binding(self.settings.str_or_default("sftp.rename_key"));
        self.sftp_delete_key = parse_binding(self.settings.str_or_default("sftp.delete_key"));
        self
    }

    /// Whether the **SFTP pane** has the keyboard.
    ///
    /// ## The **click** decides, not the pointer
    ///
    /// Asking whether the pointer happened to be over the
    /// sidebar would let a resting pointer steal `Backspace` (`sftp.parent_key`
    /// is `backspace` by default) from a shell the person was typing in. A left
    /// click on a row gives the pane the keyboard, and a click anywhere outside
    /// the browser takes it back.
    pub(crate) fn sftp_pane_has_keyboard(&self) -> bool {
        self.side_tab == chrome::SideTab::Sftp
            && self.sftp.is_some()
            && self.sftp_focus
            && self.focus == Focus::Terminal
    }

    /// The pane's own keys — selection, navigation, the parent and the refresh.
    ///
    /// They are handled **only while the pane has the keyboard**, and **every**
    /// key is consumed: while the browser has the keyboard the terminal behind
    /// it receives nothing.
    pub(crate) fn sftp_pane_press(&mut self, key: Key) -> bool {
        if !self.sftp_pane_has_keyboard() {
            return false;
        }
        // The **path field** owns every key while it has the caret. It is asked
        // before the browser's own keys, because `Enter` there is *open the
        // typed path* and not *open the row under the cursor*, and `Esc` is *put
        // the path back* and not *give the keyboard to the shell*.
        if self.sftp_float.is_some() {
            return self.sftp_float_key(&key);
        }
        if self.sftp_path_focus {
            return self.sftp_path_press(key);
        }
        // The transfer panel, when `Tab` gave it the keyboard.
        if self.sidebar_queue_focus {
            return self.sidebar_queue_press(key);
        }
        if key.code == KeyCode::Tab
            && !key.ctrl
            && !key.alt
            && !key.shift
            && self.sidebar_queue_enter()
        {
            return true;
        }
        // The keys of the second pass, all from the keymap.
        if self.sidebar_key_is("sftp.path_menu_key", &key) {
            self.sftp_open_path_menu();
            return true;
        }
        if self.sidebar_key_is("sftp.download_key", &key) {
            self.sftp_tool_action(chrome::SftpTool::Download);
            return true;
        }
        if self.sidebar_key_is("sftp.upload_key", &key) {
            self.sftp_tool_action(chrome::SftpTool::Upload);
            return true;
        }
        if self.sidebar_key_is("sftp.new_file_key", &key) {
            self.sftp_new_file();
            return true;
        }
        if self.sidebar_key_is("sftp.new_folder_key", &key) {
            self.sftp_new_folder();
            return true;
        }
        if self.sidebar_key_is("sftp.hidden_key", &key) {
            self.sftp_toggle_hidden();
            return true;
        }
        if self.sidebar_key_is("sftp.copy_path_key", &key) {
            self.sftp_copy_path();
            return true;
        }
        if self.sidebar_key_is("sftp.path_to_terminal_key", &key) {
            self.sftp_path_to_terminal();
            return true;
        }
        if self
            .sftp_select_all_key
            .as_ref()
            .is_some_and(|b| b.matches(&key))
        {
            self.sftp_select_all();
            return true;
        }
        if self.sftp_path_key.as_ref().is_some_and(|b| b.matches(&key)) {
            self.open_sftp_path();
            return true;
        }
        if self
            .sftp_parent_key
            .as_ref()
            .is_some_and(|b| b.matches(&key))
            || (key.alt && key.code == KeyCode::Up)
        {
            self.sftp_go_up();
            return true;
        }
        if self
            .sftp_refresh_key
            .as_ref()
            .is_some_and(|b| b.matches(&key))
        {
            self.sftp_refresh();
            return true;
        }
        // The **Explorer** keys of the sidebar (Files redesign, part 7), all
        // from the keymap: the copy key (`F5`) refreshes here, and rename and
        // delete are their settings. Letters jump to the entry they begin.
        let bound = |binding: &Option<Binding>| binding.as_ref().is_some_and(|b| b.matches(&key));
        if bound(&self.sftp_copy_key) {
            self.sftp_refresh();
            return true;
        }
        if bound(&self.sftp_rename_key) {
            self.sftp_rename();
            return true;
        }
        if bound(&self.sftp_delete_key) {
            self.sftp_delete();
            return true;
        }
        if !key.ctrl && !key.alt {
            if let KeyCode::Char(c) = key.code {
                if !c.is_control() {
                    let prefix = self
                        .type_ahead
                        .push(c, std::time::Instant::now())
                        .to_string();
                    if let Some(pane) = self.sftp.as_mut() {
                        pane.model().jump_to_prefix(&prefix);
                    }
                    self.request_redraw();
                    return true;
                }
            }
        }
        match key.code {
            KeyCode::Up if !key.ctrl && !key.alt => self.sftp_move_cursor(-1),
            KeyCode::Down if !key.ctrl && !key.alt => self.sftp_move_cursor(1),
            KeyCode::Home if !key.ctrl && !key.alt => self.sftp_cursor_edge(true),
            KeyCode::End if !key.ctrl && !key.alt => self.sftp_cursor_edge(false),
            KeyCode::Enter if !key.ctrl && !key.alt => self.sftp_activate_cursor(),
            // `Esc` gives the keyboard back to the terminal, the same way the
            // session tree's `Esc` does. It is consumed: the program behind
            // the browser does not get an `Esc` it never asked for.
            KeyCode::Escape if !key.ctrl && !key.alt => {
                self.sftp_focus = false;
                self.note = tr!("status.sftp-keyboard-back");
            }
            // Everything else is the browser's too, and does nothing: a key
            // that fell through here would be a byte in the shell behind it.
            _ => {}
        }
        true
    }

    /// Moves the pane's cursor by `delta` rows.
    pub(crate) fn sftp_move_cursor(&mut self, delta: i64) {
        if let Some(pane) = self.sftp.as_mut() {
            pane.model().move_cursor(delta);
        }
        self.request_redraw();
    }

    /// Puts the cursor on the first or last row.
    pub(crate) fn sftp_cursor_edge(&mut self, first: bool) {
        if let Some(pane) = self.sftp.as_mut() {
            let len = pane.model().rows().len();
            if len == 0 {
                return;
            }
            let target = if first { 0 } else { len - 1 };
            let current = pane.cursor_index().unwrap_or(0);
            pane.model().move_cursor(target as i64 - current as i64);
        }
        self.request_redraw();
    }

    /// Opens the row under the cursor: a folder is entered and a file goes
    /// through the **one** opener a double click uses.
    pub(crate) fn sftp_activate_cursor(&mut self) {
        let Some(index) = self.sftp.as_ref().and_then(|pane| pane.cursor_index()) else {
            return;
        };
        self.sftp_activate(index);
    }

    /// The pane's **middle click** copies the full path of the row.
    ///
    /// The **path** and not the name: a person who copies a file out of the
    /// browser wants to paste it into a shell, and a name alone is not a path
    /// anybody can use.
    pub(crate) fn sftp_middle_click(&mut self, at: (f32, f32)) -> bool {
        if self.side_tab != chrome::SideTab::Sftp {
            return false;
        }
        let Some(hits) = self.hits.as_ref() else {
            return false;
        };
        let chrome::Hit::SftpRow(row) = hits.hit_test(at.0, at.1) else {
            return false;
        };
        let Some(pane) = self.sftp.as_mut() else {
            return false;
        };
        let Some(entry) = pane
            .rows(crate::sftp_pane::SFTP_VIEW_ROWS)
            .get(row)
            .cloned()
        else {
            return false;
        };
        let path = pane.full_path(&entry.name);
        match self.clipboard.set_text(&path) {
            Ok(()) => {
                self.note = tr!("status.path-copied", "path" => &path.to_string());
                true
            }
            Err(error) => {
                self.note = tr!("status.path-copy-failed", "error" => &error.to_string());
                true
            }
        }
    }

    /// The pane's **view** for the painter, or `None` when there is no pane.
    ///
    /// `pub` because the **hit-map dump** reads it too: the capture driver
    /// names a pane row by the row's own name, and the dump and the painter
    /// must read the one list the map was built from.
    pub fn sftp_pane_view(&self) -> Option<chrome::SftpPaneView> {
        let pane = self.sftp.as_ref()?;
        let path_edit = if self.sftp_path_focus {
            Some(chrome::SftpPathView {
                text: self.sftp_path_field.value().to_string(),
                caret: self.sftp_path_field.caret(),
                selection: self.sftp_path_field.selection(),
            })
        } else {
            None
        };
        let now = std::time::Instant::now();
        // A failed listing is a **block** in the rows' place, and the rows of
        // the listing before it are not shown beside it.
        let state = pane.state_block();
        let rows = if state.is_some() {
            Vec::new()
        } else {
            pane.rows(crate::sftp_pane::SFTP_VIEW_ROWS)
        };
        Some(chrome::SftpPaneView {
            path: self.sftp_folder(),
            // The **alias** in front of the folder: the pane says which
            // host it is looking at.
            alias: self
                .sftp
                .as_ref()
                .and_then(|pane| pane.alias())
                .map(str::trim)
                .filter(|alias| !alias.is_empty())
                .map(|alias| alias.to_string()),
            location: self.sftp_location(),
            path_edit,
            note: pane.note_at(now),
            queue: self.sftp_queue_view(),
            rows,
            details_open: self.sftp_details_open,
            load: pane.load_phase(now),
            skeleton: pane.skeleton_at(now),
            // The **scrollbar's** two facts: where the listing is scrolled to and
            // how long it is. The view carried only the visible slice, so the
            // painter could not draw a thumb that said anything.
            first: pane.scroll(),
            total: if state.is_some() { 0 } else { pane.total() },
            state,
            focused: self.sftp_focus,
            scp: pane.is_scp(),
            sudo: pane.is_sudo(),
            tools: self.sftp_tool_states(),
            path_error: pane.path_error().map(str::to_string),
            path_menu_open: self.sftp_float.as_ref().is_some_and(|float| {
                matches!(
                    float.owner,
                    crate::path_box::FloatOwner::Path(crate::path_box::PathPlacement::Sidebar)
                )
            }),
            columns: self.sftp_column_views(),
            status: self.sftp_status_line(),
            float: self
                .sftp_float
                .clone()
                .filter(|float| !float.owner.is_page()),
        })
    }

    /// The **queue's** aggregate line for the panel — the very sentence the
    /// Files page's footer shows, and the empty string when there is nothing
    /// in the queue.
    ///
    /// The panel and the page share **one** queue: the panel's *Download*
    /// ends in `enqueue_plan`, which puts the rows in the same tab the page
    /// draws. So the sentence is the queue's own and not a second wording — a
    /// person who pressed *Download* here and watched nothing move has to be
    /// told that the bytes are moving.
    ///
    /// The empty string when the queue is empty: a line of zeros under the
    /// path is a line that says nothing, and the panel says nothing when
    /// there is nothing to say.
    pub fn sftp_transfers_line(&self) -> String {
        let Some(tab) = self.files.as_ref() else {
            return String::new();
        };
        if tab.queue.rows().is_empty() {
            return String::new();
        }
        tab.queue.aggregate_line(self.files_elapsed())
    }

    /// The **remote side** the SFTP panel and the Files page talk about.
    ///
    /// ## The three states
    ///
    /// * **Local** — the session is a local shell: it has no remote side;
    /// * **Connecting** — a connect is **running**: the files appear when it
    ///   is connected;
    /// * **Not connected** — the session is a remote one whose connect failed
    ///   or whose channel ended.
    ///
    /// ## Why the **window** answers and not the pane
    ///
    /// Because the pane is opened **before** the session is: a connect runs on
    /// a worker thread, and the panel can be opened while it runs. There is
    /// no pane for a session that has not arrived yet, so "a connect is
    /// running" is the **window's** fact — the window knows which connects it
    /// has started and has not heard from — and the window hands the pane the
    /// state its sentence is chosen from.
    ///
    /// ## Why a local session can be **connecting**
    ///
    /// Because the connect is what the person is waiting for, and the panel is
    /// where that session's files will appear. A pane opened from a host is
    /// never local — and saying *"there is no remote side — this session is
    /// local"* about a session that is on its way is the one thing the person
    /// must not be told.
    pub(crate) fn remote_side(&self) -> crate::file_pane::RemoteSide {
        use crate::file_pane::RemoteSide;
        // A **host** pane is the only one whose remote side is a question: a
        // local shell has no remote side at all.
        let Some(pane) = self.active_pane().filter(|pane| pane.origin.is_host()) else {
            // A local session — and a connect is running: the panel waits
            // for the session that is on its way.
            return if self.a_connect_is_running() {
                RemoteSide::Connecting
            } else {
                RemoteSide::Local
            };
        };
        if pane.tab.connected {
            // The session is open: the browser rides its own connection.
            return RemoteSide::Local;
        }
        // A remote pane that is **not** connected: the connect is running (a
        // retry) or it failed and the pane says so.
        if self.the_connect_of_is_running(pane) {
            return RemoteSide::Connecting;
        }
        RemoteSide::NotConnected
    }

    /// Whether a connect is **running** — the window has started one and has
    /// not heard from it yet.
    ///
    /// The window's own list of them: a connect runs on a worker thread, and
    /// its answer arrives later.
    pub(crate) fn a_connect_is_running(&self) -> bool {
        !self.pending_targets.is_empty()
    }

    /// Whether the connect of **this** pane is running.
    ///
    /// The pane names its host twice — the alias the layout carries and the
    /// title the tab shows — and the connect is recorded under the name the
    /// target carried: either of the two names is the connect's.
    pub(crate) fn the_connect_of_is_running(&self, pane: &Pane) -> bool {
        let host = pane.origin.host_name().unwrap_or_default();
        self.pending_targets
            .iter()
            .any(|(name, _)| name == host || name == &pane.tab.title)
    }

    /// Opens the **SFTP pane** — when the side tab is opened.
    ///
    /// ## The three cases
    ///
    /// * the active session has a **remote side** — the pane gets a worker and
    ///   lists the folder it starts in;
    /// * the active session is **local** — the pane says *"there is no remote
    ///   side"* and lists nothing;
    /// * there is **no session at all** — the same sentence, because there is
    ///   nothing to browse either.
    ///
    /// And the two states a **remote** session can be in before it has a
    /// channel: still connecting, and not connected — each with its own
    /// sentence.
    pub fn open_sftp_pane(&mut self) {
        let alias = self.sftp_session_alias();
        // **SCP mode** (`sftp.mode`): no SFTP channel was attached, the
        // browser lists and operates through exec commands on the session's
        // own connection, and the strip says so once.
        let scp = self
            .active_session()
            .is_some_and(|session| session.is_scp());
        if scp {
            let channels = self
                .active_session()
                .and_then(|session| session.sync_channels());
            if let Some(channels) = channels {
                let lister: emuterra_core::sftp::BoxedLister =
                    Box::new(emuterra_core::scp::ScpFiles::over((*channels).clone()));
                self.open_sftp_pane_with(lister, alias);
                if let Some(pane) = self.sftp.as_mut() {
                    pane.set_scp(true);
                }
                let said = self
                    .active_session_mut()
                    .and_then(|session| session.take_scp_note());
                match said {
                    Some(true) => self.note = tr!("status.scp-fell-back"),
                    Some(false) => self.note = tr!("status.scp-in-use"),
                    None => {}
                }
                return;
            }
        }
        let stream = self.active_session_mut().and_then(|s| s.take_sftp_stream());
        let Some(stream) = stream else {
            // No remote side: the pane says so in words and lists nothing. A remote pane whose
            // connect failed (or ended) says that it is **not connected**, and a session that is
            // still connecting says that it is **connecting** — a pane opened from a host is
            // never local.
            let mut pane = crate::sftp_pane::SftpPane::new(self.sftp_settings.clone());
            pane.set_remote_side(self.remote_side());
            self.set_sftp_pane(pane);
            return;
        };
        match emuterra_core::sftp::lister_from_stream(stream, self.sftp_settings.client) {
            Ok(lister) => {
                self.open_sftp_pane_with(lister, alias);
                // A host whose switch is on opens through sudo as soon as the
                // plain channel is up.
                self.sftp_sudo_resume();
            }
            Err(error) => {
                // A server that answered with **text** instead of SFTP has a
                // sentence of its own (a `ForceCommand`, a login script that
                // prints something): the strip says it and the **details**
                // keep the whole of it, so a person can read what the server
                // sent after the strip has moved on.
                let sentence = match error.row() {
                    Some((key, args)) => {
                        let borrowed: Vec<(&str, &str)> = args
                            .iter()
                            .map(|(name, value)| (*name, value.as_str()))
                            .collect();
                        emuterra_session::i18n::translate_with(key, &borrowed)
                    }
                    None => tr!("status.sftp-open-failed", "error" => &error.to_string()),
                };
                self.say_event(sentence);
                self.set_sftp_pane(crate::sftp_pane::SftpPane::new(self.sftp_settings.clone()));
            }
        }
    }

    /// Makes the SFTP browser the **active session's**.
    ///
    /// The browser was opened once, for whichever session was active when the
    /// side tab was opened — so on any other tab it said "there is no remote
    /// side", and the session's channel (handed over once) was spent on a
    /// browser nobody could get back to. Now the browser of a session that is
    /// not showing is **kept** with its channel, and the browser of the one that
    /// shows is put back.
    ///
    /// `true` when the browser in place belongs to the active session (or there
    /// is no active session); `false` when the caller has to open one.
    pub(crate) fn sftp_follow_active(&mut self) -> bool {
        let active = self.active_pane().map(|pane| pane.id);
        let alive: Vec<crate::pane_tree::PaneId> = self.panes.iter().map(|p| p.id).collect();
        self.sftp_stash.retain(|id, _| alive.contains(id));
        if self.sftp_owner == active && (self.sftp.is_some() || active.is_none()) {
            return true;
        }
        if let (Some(owner), Some(pane)) = (self.sftp_owner.take(), self.sftp.take()) {
            if alive.contains(&owner) {
                self.sftp_stash.insert(owner, pane);
            }
        }
        self.sftp_focus = false;
        let Some(id) = active else {
            return true;
        };
        match self.sftp_stash.remove(&id) {
            Some(mut pane) => {
                // The folder the pane holds may be **old**: a transfer that
                // finished while this browser was in the stash wrote into it
                // and nobody looked. Coming back is the person looking, and
                // the answer is read again before it is shown.
                if pane.take_stale() {
                    pane.refresh();
                }
                self.sftp = Some(pane);
                self.sftp_owner = Some(id);
                self.sync_sftp_path_field();
                true
            }
            None => false,
        }
    }

    /// Says that the browser of `id` holds a folder that is no longer what the
    /// server has.
    ///
    /// **The browser of the session that finished, and not the one showing**:
    /// a transfer's destination is a folder on the host that moved the bytes,
    /// and an inactive browser lives in the stash. Nothing is listed here —
    /// the pane's own worker answers only the browser that is showing, so the
    /// mark waits for the frame the person comes back on.
    ///
    /// `false` when that host has no browser to mark: one opened later reads
    /// the folder fresh anyway.
    pub(crate) fn sftp_mark_stale(&mut self, id: crate::pane_tree::PaneId) -> bool {
        if let Some(pane) = self.sftp_stash.get_mut(&id) {
            pane.mark_stale();
            return true;
        }
        if self.sftp_owner == Some(id) {
            if let Some(pane) = self.sftp.as_mut() {
                pane.mark_stale();
                return true;
            }
        }
        false
    }

    /// The browser of `id` is stale — its session was replaced (a reconnect).
    pub(crate) fn sftp_forget(&mut self, id: crate::pane_tree::PaneId) {
        self.sftp_stash.remove(&id);
        if self.sftp_owner == Some(id) {
            self.sftp_owner = None;
            self.sftp = None;
        }
    }

    /// Opens the SFTP pane over a **lister** the caller has.
    ///
    /// ## Why there are two doors
    ///
    /// Because the pane's rules are about a **lister** and not about SSH: the
    /// window's door is the session's own connection, and this one is for a
    /// caller that has a remote side of its own — and for a test, which must
    /// be able to produce a slow server, a server that stops answering and a
    /// listing that was cut without a server.
    pub fn open_sftp_pane_with(
        &mut self,
        lister: emuterra_core::sftp::BoxedLister,
        alias: Option<String>,
    ) {
        let worker = crate::sftp_worker::SftpWorker::start(lister);
        // The **alias** the pane carries is the session's **identity** when the
        // caller does not name one: a title is a thing a person may change, and
        // the pane's location follows the identity.
        let alias = alias
            .map(|alias| alias.trim().to_string())
            .filter(|alias| !alias.is_empty())
            .or_else(|| self.sftp_session_alias());
        let pane =
            crate::sftp_pane::SftpPane::with_worker(self.sftp_settings.clone(), worker, alias);
        self.set_sftp_pane(pane);
    }

    /// The **alias** of the active session — the host it was opened for.
    ///
    /// The session's **identity** and not the tab's title: the tree's live
    /// dot is matched the same way, and a renamed tab keeps its host's row.
    fn sftp_session_alias(&self) -> Option<String> {
        self.active_pane()
            .and_then(|pane| pane.session_identity())
            .map(str::trim)
            .filter(|alias| !alias.is_empty())
            .map(|alias| alias.to_string())
    }

    /// Puts the pane in place and opens its first directory.
    pub(crate) fn set_sftp_pane(&mut self, mut pane: crate::sftp_pane::SftpPane) {
        // The **remembered** folder of this alias, and the start directory when
        // there is none.
        let start = pane.start_path(&self.sftp_state, self.active_cwd().as_deref());
        pane.open(&start);
        self.sftp = Some(pane);
        self.sftp_owner = self.active_pane().map(|pane| pane.id);
        // The path row shows the folder the pane opened, and a pane that was
        // opened afresh does not keep an old edit.
        self.sftp_path_focus = false;
        self.sync_sftp_path_field();
    }

    /// The active session's working directory, when the terminal reported one.
    ///
    /// ## Why the host has to match
    ///
    /// A directory that names **another** machine is not this session's
    /// directory (the terminal's own rule, `cwd.rs::is_local_to`), and a pane
    /// that followed it would list another machine's folder.
    pub fn active_cwd(&self) -> Option<String> {
        let session = self.active_session()?;
        let cwd = session.terminal().cwd()?;
        if !self.is_own_cwd(cwd) {
            return None;
        }
        Some(cwd.path.clone())
    }

    /// Takes what the **SFTP worker** answered, and remembers the folder.
    ///
    /// ## Why it is drained and not waited for
    ///
    /// Because a frame must never block on the network: the answers that have
    /// arrived are applied, and the ones that have not are waited for on the
    /// **next** frame.
    pub fn collect_sftp_events(&mut self) -> bool {
        let mut changed = false;
        // The events are taken out of the worker first, because applying one
        // borrows the pane and the worker's events are behind the pane.
        // What a move's originals left behind, from whichever host answered.
        let moved: Vec<_> = self
            .sftp
            .iter_mut()
            .chain(self.sftp_stash.values_mut())
            .filter_map(|pane| pane.worker_mut())
            .flat_map(|worker| worker.drain_moves())
            .collect();
        for left in moved {
            self.say_originals(&left);
            self.after_file_operation();
            changed = true;
        }
        let mut events = Vec::new();
        if let Some(pane) = self.sftp.as_mut() {
            if let Some(worker) = pane.worker_mut() {
                events = worker.drain();
            }
        }
        for event in events {
            // The folders a `Tab` asked the worker for: they complete a typed
            // path and are never the pane's listing.
            if let crate::sftp_worker::SftpEvent::Completed { parent, folders } = event {
                self.path_completion_arrived(&parent, folders);
                changed = true;
                continue;
            }
            // The **operations** are the window's business and the pane does
            // not draw them — the answer belongs to the panel that asked.
            if matches!(
                event,
                crate::sftp_worker::SftpEvent::Done { .. }
                    | crate::sftp_worker::SftpEvent::Copied { .. }
                    | crate::sftp_worker::SftpEvent::Refused { .. }
                    | crate::sftp_worker::SftpEvent::RemoveIncomplete { .. }
                    | crate::sftp_worker::SftpEvent::Stat { .. }
                    | crate::sftp_worker::SftpEvent::StatFailed { .. }
            ) {
                self.file_ops_event(event);
                changed = true;
                continue;
            }
            if self.sftp.as_mut().is_some_and(|pane| pane.apply(event)) {
                changed = true;
            }
        }
        if changed {
            // The browser's path row follows the listing that arrived — the
            // pane's folder is the one the pane is now in, whether it got
            // there by an `Up`, a click or its own `cd`.
            self.sftp_path_settle();
            self.files_path_settle();
            self.sync_sftp_path_field();
            // The folder is remembered and the state file is written — the
            // file is the program's own record and **not** the bookmarks
            // file.
            self.remember_sftp_state();
            // The **Files tab**'s remote pane is the **same listing** read
            // twice, and a listing that arrived is a listing the pane must
            // show.
            self.files_fill_remote();
            self.refresh_files_panel();
        }
        changed
    }

    /// Remembers the pane's folder and writes the state file.
    pub(crate) fn remember_sftp_state(&mut self) {
        let Some(path) = self.sftp_settings.state_path.clone() else {
            return;
        };
        if let Some(pane) = self.sftp.as_mut() {
            pane.remember(&mut self.sftp_state);
        }
        // The visited folders of this host, for the path box's drop-down.
        let limit = self.sftp_state_history_limit();
        if let Some(pane) = self.sftp.as_ref() {
            if let (Some(alias), crate::file_pane::ListingState::Ready) =
                (pane.alias(), pane.listing_state())
            {
                let (alias, path) = (alias.to_string(), pane.path().to_string());
                self.sftp_state.push_history(&alias, &path, limit);
            }
        }
        // The local pane's visited folders, under the key `local`.
        if let Some(tab) = self.files.as_ref() {
            if tab.local_state == crate::file_pane::ListingState::Ready {
                let local = tab.local_path.to_string_lossy().into_owned();
                self.sftp_state.push_history("local", &local, limit);
            }
        }
        // The **arrangement** of the panes: the sort and the column widths,
        // per pane kind.
        self.remember_pane_arrangement();
        if let Err(error) = emuterra_session::sftp_state::save(&path, &self.sftp_state) {
            tracing::warn!(path = %path.display(), error = %error, "the SFTP state file could not be written");
        }
    }

    /// The **arrangement** of the Files page's panes, in the state.
    ///
    /// The sort is the model's own — the column and the direction — and the
    /// widths are the columns that have a width of their own: the **Name**
    /// column takes what the other two leave of the pane, and a remembered
    /// width for it would be a width that does not fit.
    fn remember_pane_arrangement(&mut self) {
        let Some(tab) = self.files.as_ref() else {
            return;
        };
        let queue_widths = tab.queue_widths.clone();
        // The Commander layout: the splitter and the queue's height.
        self.sftp_state.page_split = Some(tab.split_permille);
        self.sftp_state.page_queue_lines = Some(tab.queue_lines);
        for (kind, side) in [
            ("local", crate::transfer_queue::PaneSide::Local),
            ("remote", crate::transfer_queue::PaneSide::Remote),
        ] {
            let pane = tab.pane(side);
            let sort = pane
                .is_sorted()
                .then(|| pane.sort_column().as_str().to_string());
            let descending = pane.is_descending();
            let widths = match side {
                crate::transfer_queue::PaneSide::Local => &tab.local_widths,
                crate::transfer_queue::PaneSide::Remote => &tab.remote_widths,
            };
            let state = self.sftp_state.pane_mut(kind);
            state.sort = sort;
            state.descending = descending;
            state.widths.clear();
            let cols = match side {
                crate::transfer_queue::PaneSide::Local => &tab.local_cols,
                crate::transfer_queue::PaneSide::Remote => &tab.remote_cols,
            };
            for (index, column) in cols.iter().enumerate() {
                if index == 0 {
                    continue;
                }
                if let Some(width) = widths.get(index).copied().filter(|width| *width > 0) {
                    state.widths.insert(column.key().to_string(), width);
                }
            }
        }
        // The queue table's column widths, under the pane kind `queue`.
        let queue = self.sftp_state.pane_mut("queue");
        queue.widths = crate::chrome::queue_widths_to_map(&queue_widths);
    }

    /// The pane goes **up** — the parent of the folder it is in.
    pub fn sftp_go_up(&mut self) {
        if let Some(pane) = self.sftp.as_mut() {
            pane.up();
        }
        self.sync_sftp_path_field();
        self.request_redraw();
    }

    /// One button of the browser's **compact toolbar**.
    ///
    /// The same five actions as the menu's rows of the same names, and not a
    /// second implementation: a button whose action cannot run (an *Upload*
    /// with no local rows, a *Download* with nothing selected) still runs and
    /// says why in the note, exactly as the menu does.
    pub fn sftp_tool_action(&mut self, tool: chrome::SftpTool) {
        match tool {
            chrome::SftpTool::Up => self.sftp_go_up(),
            chrome::SftpTool::Refresh => self.sftp_refresh(),
            chrome::SftpTool::Download => self.download_with_picker(),
            chrome::SftpTool::Upload => self.upload_with_picker(),
            chrome::SftpTool::UploadFolder => self.upload_folder_with_picker(),
            chrome::SftpTool::NewFolder => self.sftp_new_folder(),
            chrome::SftpTool::NewFile => self.sftp_new_file(),
            chrome::SftpTool::Delete => self.sftp_delete(),
            chrome::SftpTool::Hidden => self.sftp_toggle_hidden(),
            chrome::SftpTool::Sudo => self.sftp_toggle_sudo(),
            chrome::SftpTool::CopyPath => self.sftp_copy_path(),
            chrome::SftpTool::PathToTerminal => self.sftp_path_to_terminal(),
            chrome::SftpTool::FollowCwd => self.sftp_toggle_follow(),
            // The menu is opened by the click handler, which knows which
            // groups are folded.
            chrome::SftpTool::More => {}
        }
    }

    /// A button of a state block (or the slow listing's Cancel), from either
    /// surface: both read the one listing, so Retry and Cancel act on it and
    /// only the *Details* flag belongs to the surface.
    pub fn state_button_action(
        &mut self,
        surface: crate::file_state::StateSurface,
        button: crate::file_state::StateButton,
    ) {
        use crate::file_state::{StateButton, StateSurface};
        match button {
            StateButton::Retry => {
                match surface {
                    StateSurface::Sidebar => self.sftp_details_open = false,
                    StateSurface::PageRemote => {
                        if let Some(tab) = self.files.as_mut() {
                            tab.remote_details_open = false;
                        }
                    }
                }
                self.sftp_refresh();
            }
            StateButton::Details => {
                match surface {
                    StateSurface::Sidebar => self.sftp_details_open = !self.sftp_details_open,
                    StateSurface::PageRemote => {
                        if let Some(tab) = self.files.as_mut() {
                            tab.remote_details_open = !tab.remote_details_open;
                        }
                    }
                }
                self.request_redraw();
            }
            StateButton::Copy => {
                let text = self
                    .sftp
                    .as_ref()
                    .and_then(|pane| pane.state_block())
                    .map(|block| block.details);
                if let Some(text) = text {
                    self.note = match self.clipboard.set_text(&text) {
                        Ok(()) => emuterra_session::tr!("state-block.copied"),
                        Err(e) => e.to_string(),
                    };
                }
                self.request_redraw();
            }
            StateButton::Cancel => {
                if let Some(pane) = self.sftp.as_mut() {
                    pane.cancel_listing();
                }
                self.files_fill_remote();
                self.request_redraw();
            }
        }
    }

    /// The pane lists its folder **again**.
    pub fn sftp_refresh(&mut self) {
        if let Some(pane) = self.sftp.as_mut() {
            pane.refresh();
        }
        // The page's remote pane mirrors the listing: it must show the wait
        // now, not at the next tick.
        self.files_fill_remote();
        self.sync_sftp_path_field();
        self.request_redraw();
    }

    /// The pane follows the working directory the **terminal** reported.
    ///
    /// The rule is `sftp.follow_terminal_cwd`, and it is the pane's own: the
    /// window asks and the pane decides.
    pub fn sftp_follow_cwd(&mut self) -> bool {
        let cwd = self.active_cwd();
        let Some(pane) = self.sftp.as_mut() else {
            return false;
        };
        let changed = pane.follow_cwd(cwd.as_deref());
        if changed {
            self.sync_sftp_path_field();
        }
        changed
    }
}
impl TerminalApp {
    /// The SFTP pane's rows, as the painter sees them.
    pub fn sftp_rows(&self) -> Vec<crate::sftp_pane::PaneRow> {
        self.sftp
            .as_ref()
            .map(|pane| pane.rows(crate::sftp_pane::SFTP_VIEW_ROWS))
            .unwrap_or_default()
    }

    /// The directory the SFTP pane is in.
    pub fn sftp_path(&self) -> String {
        self.sftp
            .as_ref()
            .map(|pane| pane.path().to_string())
            .unwrap_or_default()
    }

    /// The folder the SFTP pane would start in, for the given state.
    pub fn sftp_start_path(&self, state: &emuterra_session::sftp_state::SftpState) -> String {
        self.sftp
            .as_ref()
            .map(|pane| pane.start_path(state, self.active_cwd().as_deref()))
            .unwrap_or_default()
    }

    /// The SFTP pane, mutably — for the caller that drives it.
    pub fn sftp_pane_mut(&mut self) -> Option<&mut crate::sftp_pane::SftpPane> {
        self.sftp.as_mut()
    }

    /// The **full path** of the pane's cursor — what the middle click copies.
    pub fn sftp_cursor_path(&self) -> Option<String> {
        self.sftp.as_ref()?.cursor_path()
    }

    /// The SFTP pane goes to the **directory the person named**, by double
    /// click.
    pub fn sftp_enter(&mut self, row: usize) {
        self.sftp_activate(row);
    }

    /// Creates the Files tab without showing its page, so a test can put rows in
    /// the queue the sidebar's panel draws.
    #[doc(hidden)]
    pub fn ensure_files_tab_for_test(&mut self) {
        self.ensure_files_tab();
    }

    /// Whether the **browser has the keyboard** (a click gave it).
    pub fn sftp_focused(&self) -> bool {
        self.sftp_pane_has_keyboard()
    }

    /// The rows the browser's menu and its operations act on: the selection,
    /// or the row under the cursor when nothing is selected.
    pub fn sftp_target_names(&self) -> Vec<String> {
        self.sftp
            .as_ref()
            .map(|pane| {
                pane.target_rows()
                    .into_iter()
                    .map(|row| row.entry.name)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The **full paths** the browser's menu acts on.
    pub fn sftp_target_paths(&self) -> Vec<String> {
        let Some(pane) = self.sftp.as_ref() else {
            return Vec::new();
        };
        pane.target_rows()
            .into_iter()
            .map(|row| pane.full_path(&row.entry.name))
            .collect()
    }

    /// A **left click** on the row at `index`: select it, give the browser the
    /// keyboard, and on a double click **open** it.
    ///
    /// The **one** door a row click takes, so the single click that selects and
    /// the double click that opens cannot disagree about which row they are
    /// about. The modifier is the same one the Files tab's pane implements:
    /// `Ctrl` toggles a row and `Shift` extends from the anchor.
    pub fn sftp_click(&mut self, index: usize, double: bool, mode: crate::file_pane::SelectMode) {
        let Some(pane) = self.sftp.as_mut() else {
            return;
        };
        if !pane.select_at(index, mode) {
            return;
        }
        self.sidebar_queue_focus = false;
        self.sftp_focus = true;
        if self.focus != Focus::Terminal {
            self.focus_terminal();
        }
        self.request_redraw();
        if double {
            self.sftp_activate(index);
        }
    }

    /// Selects every row of the browser (`Ctrl+A`).
    pub fn sftp_select_all(&mut self) {
        let Some(count) = self.sftp.as_mut().map(|pane| pane.select_all()) else {
            return;
        };
        self.sftp_focus = true;
        self.note = tr!(counted_key(SELECTED_ROWS_KEYS, count), "count" => &count.to_string());
        self.request_redraw();
    }

    /// Opens the row at **visible index** `index`.
    ///
    /// A folder is entered; a file goes through [`Self::sftp_open_file`], which
    /// is the same outcome a double click in the Files tab uses — the editor
    /// for a text file, a download for anything else, and the question when the
    /// setting asks.
    pub fn sftp_activate(&mut self, index: usize) {
        let Some(row) = self.sftp.as_ref().and_then(|pane| pane.row_at(index)) else {
            return;
        };
        let Some(pane) = self.sftp.as_ref() else {
            return;
        };
        let path = pane.full_path(&row.entry.name);
        if row.entry.kind.is_dir() {
            if let Some(pane) = self.sftp.as_mut() {
                pane.open(&path);
            }
            self.sync_sftp_path_field();
            self.request_redraw();
            return;
        }
        self.sftp_open_file(path, &row.entry.name);
    }

    /// What a double click (or `Enter`) on a remote **file** would do, for the
    /// settings this window was given. The seam a test can ask without a
    /// server: the answer comes from the same `open_choice` the opener uses.
    pub fn sftp_open_choice(&self, name: &str) -> crate::sftp_pane::OpenChoice {
        let action = emuterra_core::edit::DoubleClickAction::from_settings(&self.settings);
        crate::sftp_pane::open_choice(action, name)
    }

    /// Opens a remote **file** through the existing edit worker, the download
    /// or the question.
    ///
    /// * `sftp.double_click_action = "download"` downloads it;
    /// * `"ask"` asks;
    /// * `"preview"` — the default — **edits a text file** and downloads
    ///   anything else (see [`crate::sftp_pane::open_choice`]).
    pub(crate) fn sftp_open_file(&mut self, path: String, name: &str) {
        match self.sftp_open_choice(name) {
            crate::sftp_pane::OpenChoice::Edit => self.files_edit_start(path),
            // The **download asks where it goes**: the dialog is the same one
            // *Download…* opens, and the file is opened with the window's own
            // opener when the fetch lands.
            crate::sftp_pane::OpenChoice::Download => {
                self.open_sftp_open_download(path, name.to_string())
            }
            crate::sftp_pane::OpenChoice::Ask => {
                self.edit_panel_from_sftp = true;
                self.files_ask(path);
            }
        }
    }
}
impl TerminalApp {
    /// `Rename…` on the browser's selection.
    pub fn sftp_rename(&mut self) {
        let Some(pane) = self.sftp.as_ref() else {
            return;
        };
        let Some(row) = pane.target_rows().into_iter().next() else {
            self.note = tr!("file-ops.no-entry");
            return;
        };
        let directory = pane.path().to_string();
        let existing = pane.names();
        self.file_ops_from_sftp = true;
        self.open_file_ops(crate::file_ops_dialog::FileOp::Rename {
            local: false,
            directory,
            current: row.entry.name,
            existing,
        });
    }

    /// `Duplicate…` on the browser's selection — one **file**, copied on the
    /// server under a name the person confirms.
    pub fn sftp_duplicate(&mut self) {
        let Some(pane) = self.sftp.as_ref() else {
            return;
        };
        let rows = pane.target_rows();
        let [row] = rows.as_slice() else {
            self.note = tr!("file-ops.duplicate.not-a-file");
            return;
        };
        if row.entry.kind != crate::file_pane::EntryKind::File {
            self.note = tr!("file-ops.duplicate.not-a-file");
            return;
        }
        let directory = pane.path().to_string();
        let existing = pane.names();
        self.file_ops_from_sftp = true;
        self.open_file_ops(crate::file_ops_dialog::FileOp::Duplicate {
            directory,
            current: row.entry.name.clone(),
            existing,
        });
    }

    /// Whether the browser's selection is exactly one **file** — the
    /// condition of the menu's *Duplicate…* row.
    pub(crate) fn sftp_selection_is_one_file(&self) -> bool {
        self.sftp.as_ref().is_some_and(|pane| {
            let rows = pane.target_rows();
            matches!(rows.as_slice(), [row] if row.entry.kind == crate::file_pane::EntryKind::File)
        })
    }

    /// `New folder…` in the browser's current directory.
    pub fn sftp_new_folder(&mut self) {
        let Some(directory) = self.sftp.as_ref().map(|pane| pane.path().to_string()) else {
            self.note = tr!("file-ops.no-remote");
            return;
        };
        self.file_ops_from_sftp = true;
        self.open_file_ops(crate::file_ops_dialog::FileOp::NewFolder {
            local: false,
            directory,
        });
    }

    /// `Delete…` on the browser's selection.
    pub fn sftp_delete(&mut self) {
        let Some(pane) = self.sftp.as_ref() else {
            self.note = tr!("file-ops.no-remote");
            return;
        };
        let directory = pane.path().to_string();
        let targets: Vec<crate::file_ops_dialog::DeleteTarget> = pane
            .target_rows()
            .into_iter()
            .map(|row| crate::file_ops_dialog::DeleteTarget {
                path: crate::file_ops_dialog::join_remote(&directory, &row.entry.name),
                directory: row.entry.kind.is_dir(),
            })
            .collect();
        if targets.is_empty() {
            self.note = tr!("file-ops.no-entry");
            return;
        }
        self.file_ops_from_sftp = true;
        self.open_file_ops(crate::file_ops_dialog::FileOp::Delete {
            local: false,
            directory,
            targets,
        });
    }

    /// `Properties` of the row under the cursor.
    pub fn sftp_properties(&mut self) {
        self.sftp_stat_request(crate::file_ops_dialog::StatPurpose::Properties);
    }

    /// `Permissions…` of the row under the cursor.
    pub fn sftp_permissions(&mut self) {
        self.sftp_stat_request(crate::file_ops_dialog::StatPurpose::Permissions);
    }

    /// Asks **this pane's worker** for the attributes of the cursor's row.
    pub(crate) fn sftp_stat_request(&mut self, purpose: crate::file_ops_dialog::StatPurpose) {
        let Some(path) = self.sftp_cursor_path() else {
            self.note = tr!("file-ops.no-entry");
            return;
        };
        let asked = self
            .sftp
            .as_mut()
            .and_then(|pane| pane.worker_mut())
            .map(|worker| worker.stat(&path))
            .unwrap_or(false);
        if !asked {
            self.note = tr!("file-ops.no-remote");
            return;
        }
        self.file_ops_stat = Some(purpose);
        self.file_ops_from_sftp = true;
    }

    /// `Copy path` — the selection's full paths, one per line.
    pub fn sftp_copy_path(&mut self) {
        // The selection's paths, else the folder itself.
        let paths = self.sftp_paths_or_folder();
        if paths.is_empty() {
            self.note = tr!("file-ops.no-entry");
            return;
        }
        let text = emuterra_core::copy::clipboard_text(&paths);
        match self.clipboard.set_text(&text) {
            Ok(()) => {
                let count = paths.len();
                self.note =
                    tr!(counted_key(PATHS_COPIED_KEYS, count), "count" => &count.to_string())
            }
            Err(error) => {
                self.note = tr!("status.paths-copy-failed", "error" => &error.to_string())
            }
        }
    }

    /// `Go to…` / `Ctrl+L` — gives the **path row** the keyboard with the whole
    /// path selected.
    ///
    /// The panel this replaced asked the same question in a dialog; the row
    /// itself is the field now, so a typed `/home/user` is one line and one
    /// `Enter` away and the listing stays on the screen while it is typed.
    pub fn open_sftp_path(&mut self) {
        self.focus_sftp_path();
    }

    /// Gives the **path row** the keyboard, with the whole path selected.
    ///
    /// This is the browser's address-bar rule: `Ctrl+L` and *Go to…* ask for a
    /// folder, and the whole path is the text to replace.
    ///
    /// A **click** on the row is not this: it puts the caret where the pointer
    /// is, and it keeps the person's edit — see [`Self::focus_sftp_path_at`].
    pub fn focus_sftp_path(&mut self) {
        if self.sftp.is_none() {
            self.note = tr!("sftp-picker.no-browser").to_string();
            return;
        }
        self.sftp_focus = true;
        self.sftp_path_focus = true;
        let path = self.sftp_folder();
        if self.sftp_path_field.value() != path {
            self.sftp_path_field.set_text(&path);
        }
        self.sftp_path_field.select_all();
        if self.focus != Focus::Terminal {
            self.focus_terminal();
        }
        self.request_redraw();
    }

    /// Gives the **path row** the keyboard, with the caret **where the pointer
    /// is**.
    ///
    /// ## The **first** focus seeds the field; every other click only moves the
    /// caret
    ///
    /// A click on a field that is already being edited must **not** re-seed it:
    /// a half-finished edit and its selection are the person's work. The field
    /// is seeded from the pane's path on the **first** focus.
    ///
    /// ## The caret is resolved in the field's **window**
    ///
    /// The window is the painter's own (see [`crate::path_field::Window`]), so
    /// the character under the pointer is the character the caret edits — the
    /// defect this closes.
    pub(crate) fn focus_sftp_path_at(&mut self, x: f32) {
        if self.sftp.is_none() {
            self.note = tr!("sftp-picker.no-browser").to_string();
            return;
        }
        self.sftp_focus = true;
        let first = !self.sftp_path_focus;
        if first {
            let path = self.sftp_folder();
            if self.sftp_path_field.value() != path {
                self.sftp_path_field.set_text(&path);
            }
        }
        // The caret is resolved in the window that is **on the screen** — the
        // **middle** window while the row was only shown, and the tail window
        // while it is being edited. The click is answered by the text the
        // person pointed at.
        let Some((window, origin)) = self.sftp_path_window() else {
            return;
        };
        let m = self.measurer();
        let caret = window.caret_at_x(x, origin, &|text| m.width(text));
        self.sftp_path_focus = true;
        let count = self.sftp_path_click.count(
            (),
            x,
            std::time::Instant::now(),
            self.double_click_window(),
        );
        let press = crate::field::press(&mut self.sftp_path_field, caret, count);
        self.sftp_path_anchor = match press {
            crate::field::Press::Caret(at) => Some(at),
            _ => None,
        };
        if self.focus != Focus::Terminal {
            self.focus_terminal();
        }
        self.request_redraw();
    }

    /// The window the SFTP browser's path row shows, and where its text
    /// starts.
    ///
    /// The **one** answer to "where is the text" for this field: the painter
    /// draws the same window.
    fn sftp_path_window(&self) -> Option<(crate::path_field::Display, f32)> {
        let view = self.sftp_pane_view()?;
        let m = self.measurer();
        let layout = self.layout_for(self.size_now());
        let place =
            chrome::sftp_pane_layout_for(&layout, &self.chrome, &m, chrome::SftpRows::of(&view));
        let field = chrome::sftp_path_field(place.path, &self.chrome);
        let border_px = if view.path_edit.is_some() && self.chrome.focus_ring.enabled {
            self.chrome.focus_ring.width_px
        } else {
            chrome::QUICK_FIELD_BORDER_PX
        };
        let _ = border_px;
        let inner = chrome::path_box_text(field, &self.chrome);
        // The **alias** in front of the folder: the pane shows
        // `demo:/srv/log`, and the alias is drawn in front of the folder — the
        // value itself is the folder.
        let alias = self.sftp_alias_prefix();
        let alias_w = m.width(&alias);
        let room =
            crate::path_field::sftp_path_room_badged(inner, view.scp, view.sudo, &m, &self.chrome)
                - alias_w;
        // The window of what is **on screen**: the field's own value while it
        // is being edited, and the pane's own path before that.
        let (value, caret, editing) = if self.sftp_path_focus {
            (
                self.sftp_path_field.value().to_string(),
                self.sftp_path_field.caret(),
                true,
            )
        } else {
            let path = self.sftp_folder();
            let caret = path.chars().count();
            (path, caret, false)
        };
        let display = crate::path_field::Display::of(
            &value,
            caret,
            room.max(0.0),
            self.chrome.units(1.0),
            &m,
            editing,
        );
        Some((display, inner.x + alias_w))
    }

    /// The **alias** in front of the pane's folder — the host the folder is
    /// on.
    ///
    /// It is the session's **identity**, and not the tab's title: a title is a
    /// thing a person may change, and a folder that followed a rename would
    /// name a host that is not there.
    fn sftp_alias_prefix(&self) -> String {
        self.sftp
            .as_ref()
            .and_then(|pane| pane.alias())
            .map(str::trim)
            .filter(|alias| !alias.is_empty())
            .map(|alias| format!("{alias}:"))
            .unwrap_or_default()
    }

    /// The **folder** the pane is in, as a person reads it.
    ///
    /// The working directory the terminal reported when the pane's own path is
    /// the protocol's `.`, and never a bare `.`.
    pub fn sftp_folder(&self) -> String {
        let Some(pane) = self.sftp.as_ref() else {
            return String::new();
        };
        crate::sftp_pane::remote_folder(pane.path(), self.active_cwd().as_deref())
    }

    /// The pane's **location** — `demo:/srv/log`.
    ///
    /// The alias and the folder, and it is the name the pane's own row carries
    /// in the tree of the window's host list.
    pub fn sftp_location(&self) -> String {
        let Some(pane) = self.sftp.as_ref() else {
            return String::new();
        };
        crate::sftp_pane::remote_location(pane.alias(), pane.path(), self.active_cwd().as_deref())
    }

    /// Where the path row's **value** starts on the screen.
    ///
    /// The window's own answer: the x a click is measured from, so a test —
    /// and a future touch path — can aim at the value where the window draws
    /// it.
    pub fn sftp_path_text_origin(&self) -> Option<f32> {
        let (window, origin) = self.sftp_path_window()?;
        let m = self.measurer();
        Some(window.text_x(origin, &|text| m.width(text)))
    }

    /// The path row's **caret**, in characters.
    pub fn sftp_path_caret(&self) -> usize {
        self.sftp_path_field.caret()
    }

    /// The path row's **selected text**.
    pub fn sftp_path_selected_text(&self) -> Option<String> {
        self.sftp_path_field.selected_text()
    }

    /// Extends the path row's selection while the left button is held.
    pub(crate) fn sftp_path_pointer_drag(&mut self, x: f32) -> bool {
        let Some(anchor) = self.sftp_path_anchor else {
            return false;
        };
        let Some((window, origin)) = self.sftp_path_window() else {
            return false;
        };
        let m = self.measurer();
        let caret = window.caret_at_x(x, origin, &|text| m.width(text));
        self.sftp_path_field.select_range(anchor, caret);
        true
    }

    /// Whether the browser's **path row** has the keyboard.
    pub fn sftp_path_editing(&self) -> bool {
        self.sftp_path_focus
    }

    /// What the path row holds — the field's text, while it is the field's.
    pub fn sftp_path_field_text(&self) -> &str {
        self.sftp_path_field.value()
    }

    /// Keeps the path field in step with the pane while the **pane** is
    /// navigating (a listing arrived, `Up`, a folder was opened, the terminal's
    /// `cd` was followed).
    ///
    /// It does **nothing** while the field has the caret: overwriting a line a
    /// person is typing would be the window editing under their hands.
    pub(crate) fn sync_sftp_path_field(&mut self) {
        if self.sftp_path_focus {
            return;
        }
        let path = self.sftp_folder();
        if self.sftp_path_field.value() != path {
            self.sftp_path_field.set_text(&path);
        }
    }

    /// A key while the **path row** has the keyboard.
    ///
    /// Every key is consumed: the four field chords, the caret and the editing
    /// keys, `Enter` to open the typed path and `Esc` to put the pane's own path
    /// back. Nothing falls through to the shell behind the sidebar — the rule
    /// the browser's rows already keep.
    pub(crate) fn sftp_path_press(&mut self, key: Key) -> bool {
        if let Some(chord) = field_chord(key) {
            let note = apply_field_chord(&mut self.sftp_path_field, chord, self.clipboard.as_mut());
            if let Some(note) = note.note {
                self.note = note;
            }
            self.request_redraw();
            return true;
        }
        if key.code == KeyCode::Tab && !key.ctrl && !key.alt {
            self.sftp_path_complete();
            return true;
        }
        if self.sidebar_key_is("sftp.path_menu_key", &key) {
            self.sftp_open_path_menu();
            return true;
        }
        match field_key(key) {
            Some(crate::field::FieldKey::Submit) => self.sftp_path_submit(),
            Some(crate::field::FieldKey::Cancel) => self.sftp_path_cancel(),
            Some(key) => {
                crate::modal::apply_to_field(&mut self.sftp_path_field, key);
                self.request_redraw();
            }
            // A key the field has no use for is **still the field's**.
            None => {}
        }
        true
    }

    /// `Enter` in the path row: open the typed path.
    pub(crate) fn sftp_path_submit(&mut self) {
        let path = self.sftp_path_field.value().trim().to_string();
        if path.is_empty() {
            self.note = tr!("status.path-empty");
            return;
        }
        // The folder a person reads is the **server's** own path: `~` is the
        // home the server names `.`.
        let path = crate::sftp_pane::remote_path_of(&path);
        // The text is kept until the server has answered: a path that is
        // refused comes back to be fixed, with the wrong part selected (see
        // `sftp_path_settle`).
        self.sftp_path_pending_typed = Some(self.sftp_path_field.value().to_string());
        if let Some(pane) = self.sftp.as_mut() {
            pane.open_typed(&path);
        }
        self.sftp_path_focus = false;
        self.sync_sftp_path_field();
        self.request_redraw();
    }

    /// After a listing arrived: a typed path that the server refused comes
    /// back into the box with its text kept and the wrong part selected; the
    /// reason is in the row under the box.
    pub(crate) fn sftp_path_settle(&mut self) {
        let Some(pane) = self.sftp.as_ref() else {
            return;
        };
        if pane.is_listing() {
            return;
        }
        let Some(typed) = self.sftp_path_pending_typed.take() else {
            return;
        };
        if pane.path_error().is_some() {
            self.sftp_path_focus = true;
            self.sftp_path_field.set_text(&typed);
            let (start, end) = crate::path_box::wrong_part(&typed);
            self.sftp_path_field.select_range(start, end);
        }
    }

    /// `Tab` in the path box: completes the folder name (see
    /// [`Self::path_complete`]).
    pub(crate) fn sftp_path_complete(&mut self) {
        self.path_complete(crate::path_box::PathPlacement::Sidebar);
    }

    /// `Esc` in the path row: put the pane's folder back and give the row's
    /// keyboard back to the browser.
    pub(crate) fn sftp_path_cancel(&mut self) {
        self.sftp_path_focus = false;
        let path = self.sftp_folder();
        self.sftp_path_field.set_text(&path);
        self.note = tr!("status.path-restored", "path" => &path.to_string());
        self.request_redraw();
    }

    // ── The tunnels side tab ───────────────────────────────
    //
    // The panel, the runtime and the two commands the panel's rows can give:
    // **start** a tunnel and **stop** one. The runtime is the product's own
    // (`emuterra_core::TunnelRuntime`) and the panel's model is the model's
    // own (`crate::tunnel_panel`) — the window owns only the wiring between
    // them.

    /// The side tab the sidebar is showing.
    ///
    /// `pub` and not read through the painter's state, because a test asks
    /// "which tab is open" and a getter whose only caller is a test is a
    /// getter with a longer name.
    pub fn side_tab(&self) -> chrome::SideTab {
        self.side_tab
    }
}
