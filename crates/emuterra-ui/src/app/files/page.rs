use super::*;

/// The **sort states** the sort key walks through.
///
/// The three columns of the page's heading — the **rising** ones first, and
/// then the **falling** ones. The click on a heading sorts by the column
/// under the pointer; the key has no pointer, so it walks the columns in the
/// order they are drawn, and it comes back to the name in the falling order.
const SORT_STATES: [(crate::file_pane::SortColumn, bool); 6] = [
    (crate::file_pane::SortColumn::Name, false),
    (crate::file_pane::SortColumn::Size, false),
    (crate::file_pane::SortColumn::Date, false),
    (crate::file_pane::SortColumn::Name, true),
    (crate::file_pane::SortColumn::Size, true),
    (crate::file_pane::SortColumn::Date, true),
];

/// The **word** of a sort column — the heading's own name.
fn sort_column_word(column: crate::file_pane::SortColumn) -> String {
    match column {
        crate::file_pane::SortColumn::Name => emuterra_session::tr!("transfer-queue.column-name"),
        crate::file_pane::SortColumn::Size => emuterra_session::tr!("transfer-queue.column-size"),
        crate::file_pane::SortColumn::Date => {
            emuterra_session::tr!("transfer-queue.column-modified")
        }
        crate::file_pane::SortColumn::Type => emuterra_session::tr!("transfer-queue.column-type"),
    }
}

impl TerminalApp {
    // ── The Files tab ──────────────────────────────────
    //
    // The window's own browser: a local pane, a remote pane and the transfer
    // queue between them. The **model** is [`crate::transfer_queue`] — pure
    // functions, no I/O and no drawing — and the window owns only the wiring:
    // which door opens it, which key copies, and what the buttons do.

    /// Whether the **Files page** is open — its tab is in the strip.
    ///
    /// The tab and the page's **showing** are two things: the tab keeps its
    /// queue when another tab is in front, and [`Self::files_page_is_shown`]
    /// asks about that.
    pub fn files_is_open(&self) -> bool {
        self.files_tab
    }

    /// The Files tab's own state — the two panes and the queue.
    pub fn files_tab(&self) -> Option<&crate::transfer_queue::FilesTab> {
        self.files.as_ref()
    }

    /// The Files tab's own state, to change.
    pub fn files_tab_mut(&mut self) -> Option<&mut crate::transfer_queue::FilesTab> {
        self.files.as_mut()
    }

    /// Opens the **Files tab**.
    ///
    /// The tab is built from the **person's own settings** — the panes' hidden
    /// entries, the sort, the owner column and the view mode are the schema's
    /// and not a second copy of them — and the local pane starts in the folder
    /// `sftp.local_start_dir` names.
    ///
    /// A tab that is **already there** is not built again: the queue keeps
    /// its rows when the panel is closed, and a queue that empties every time
    /// the panel is opened is a queue nobody can watch.
    pub fn open_files_tab(&mut self) {
        self.open_files_tab_over(None);
    }

    /// [`Self::open_files_tab`] over a **chosen** session: the page's remote
    /// pane follows `over` and not the terminal that happened to be active.
    ///
    /// A page has no pane of its own, so its remote side is the pane it was
    /// opened over. *Open in Files* on a host names that pane: the session that
    /// is already connected, or the one that has just arrived.
    pub fn open_files_tab_over(&mut self, over: Option<crate::pane_tree::PaneId>) {
        if !self.files_tab {
            self.files_behind = over.or_else(|| {
                self.active_pane_index()
                    .and_then(|index| self.pane_id(index))
            });
            // The page is in the strip from here on, so `show_files_page` does
            // not choose the pane behind it again.
            self.files_tab = true;
        } else if over.is_some() {
            self.files_behind = over;
        }
        self.ensure_files_tab();
        // A folder that went **stale** while the page was closed is read again
        // now that somebody is looking at it — the transfer that landed there
        // finished on a host the person was not watching, and the disk was not
        // walked for a page nobody could see.
        if self.files.as_ref().is_some_and(|tab| tab.local_stale) {
            self.files_refresh_local();
        }
        // The remote pane is the **active session's** browser. It used to read
        // whichever browser was in place — none when the SFTP side tab had never
        // been shown (the page said "no remote side — this session is local" over
        // an ssh session), or another session's after a tab change. Found in the
        // The page brings the right browser itself, as the side tab does.
        if !self.panes.is_empty() && !self.sftp_follow_active() {
            self.open_sftp_pane();
        }
        self.files_fill_remote();
        // The page is a **tab**: it is drawn in the band and the terminal
        // behind it keeps running.
        self.show_files_page();
    }

    /// *Open in Files* on a host: the Files page opens, the host starts
    /// connecting, and the page **stays** in front when the session arrives.
    ///
    /// The session's own tab is added and selected when the connect ends, and
    /// that used to take the page's place a moment after it opened: the page
    /// looked as if it had closed itself. The host is remembered here and the
    /// page is brought back to the front when its session has arrived.
    pub fn open_host_files(&mut self, alias: &str) {
        let name = self
            .target_for(alias)
            .map(|target| target.name)
            .unwrap_or_else(|_| alias.to_string());
        // A host that is **already connected** is used as it is: a second
        // connection would be a second tab and a second login for the same
        // files.
        let connected = self
            .panes
            .iter()
            .find(|pane| {
                pane.origin.host_name() == Some(name.as_str())
                    && pane.tab.connected
                    && !pane.session.is_eof()
            })
            .map(|pane| pane.id);
        if connected.is_some() {
            self.open_files_tab_over(connected);
            return;
        }
        // Not connected, but a connect for it is already on its way: wait for
        // that one and do not dial again. Whoever started it: the page itself,
        // the tree, the quick-connect row or the socket. Two dials of one host
        // race, and one tab ends as `! host`.
        let asked = self.files_after_connect.contains(&name);
        let dialled = self
            .pending_targets
            .iter()
            .any(|(pending, _)| *pending == name);
        // A connect on its way is **waited for**, not dialled again; the page
        // is brought back when it arrives either way.
        let waiting = asked || dialled || self.start_connecting(alias).is_ok();
        if waiting && !asked {
            self.files_after_connect.push(name);
        }
        self.open_files_tab();
    }

    /// Builds the **Files tab**, if it is not there.
    ///
    /// The tab outlives its panel: the queue keeps its rows when the panel
    /// is closed, and a queue that emptied every time the panel was opened
    /// would be a queue nobody can watch. The drop's own upload therefore
    /// builds the tab **without** opening the panel.
    pub(crate) fn ensure_files_tab(&mut self) {
        if self.files.is_some() {
            return;
        }
        let start = self.local_start_dir();
        {
            let settings = crate::transfer_queue::FilesSettings::from_settings(&self.settings);
            let mut tab = crate::transfer_queue::FilesTab::from_settings(&settings);
            tab.local_path = start.clone();
            self.files = Some(tab);
            self.files_since = Some(std::time::Instant::now());
            // The **keys** are the person's own (`sftp.copy_key`,
            // `sftp.move_key`), parsed once — the sequence is read per
            // keystroke otherwise.
            self.files_copy_key = parse_binding(self.settings.str_or_default("sftp.copy_key"));
            self.files_move_key = parse_binding(self.settings.str_or_default("sftp.move_key"));
            // The **file operations**: the rename, the new folder and the
            // delete.
            self.files_rename_key = parse_binding(self.settings.str_or_default("sftp.rename_key"));
            // The **refresh**: the page's own reading of `sftp.refresh_key`,
            // so the documented `Ctrl+R` re-reads **both** panes here as the
            // toolbar's *Refresh* button does.
            self.files_refresh_key =
                parse_binding(self.settings.str_or_default("sftp.refresh_key"));
            self.files_new_folder_key =
                parse_binding(self.settings.str_or_default("sftp.new_folder_key"));
            self.files_delete_key = parse_binding(self.settings.str_or_default("sftp.delete_key"));
            self.files_page_new_folder_key =
                parse_binding(self.settings.str_or_default("sftp.page_new_folder_key"));
            self.files_page_delete_key =
                parse_binding(self.settings.str_or_default("sftp.page_delete_key"));
            self.files_select_next_key =
                parse_binding(self.settings.str_or_default("sftp.select_next_key"));
            // The **sync panel**: `sftp.sync_key` — the plan is shown
            // before anything is written.
            self.files_sync_key = parse_binding(self.settings.str_or_default("sftp.sync_key"));
            self.files_hidden_key = parse_binding(self.settings.str_or_default("sftp.hidden_key"));
            self.files_filter_key = parse_binding(self.settings.str_or_default("sftp.filter_key"));
            // The **selection's** two keys: `ctrl+a` selects every row and
            // `ctrl+i` inverts the selection.
            self.files_select_all_key =
                parse_binding(self.settings.str_or_default("sftp.select_all_key"));
            self.files_invert_key = parse_binding(self.settings.str_or_default("sftp.invert_key"));
            self.files_copy_selection_key =
                parse_binding(self.settings.str_or_default("sftp.copy_selection_key"));
            self.files_paste_key = parse_binding(self.settings.str_or_default("sftp.paste_key"));
            // The **sorting**: the column headings had no keyboard door —
            // the click sorted the pane and the sort was remembered, and the
            // headings were reachable with the mouse only. The key is the
            // **page's own**, and it is read with the page's other keys.
            if let Some(tab) = self.files.as_mut() {
                tab.sort_key = parse_binding(self.settings.str_or_default("sftp.sort_key"));
            }
        }
        // The **resume offer** is read **once**, when the
        // page is opened: the tasks the **journal** holds from a previous
        // run are offered on the page's own bar. They are **not** queue
        // rows, and the program does not resume them for the person.
        self.files_read_offer();
        // The **remembered arrangement** of the panes: the sort and the
        // column widths the person left behind are read back into the panes,
        // and a pane that starts in the order and the widths it had last
        // time is the pane the promise names.
        self.files_apply_remembered_arrangement();
        // The starting folder is read by the **local-files worker** too
        // (CODE-A-9): opening the page must not wait for a slow or unreachable
        // folder before the first frame.
        self.files_read_local(start);
    }

    /// The **remembered arrangement** of the panes: the sort and the column
    /// widths, **per pane kind**.
    ///
    /// The sort is the model's own — the column and the direction are read
    /// back together, and the direction is taken as it is and not turned
    /// around. The widths are the **minimum** a column is drawn with.
    pub(crate) fn files_apply_remembered_arrangement(&mut self) {
        self.files_sync_columns();
        let local = self.sftp_state.pane("local").cloned();
        let remote = self.sftp_state.pane("remote").cloned();
        let queue_state = self.sftp_state.pane("queue").cloned();
        let (split, lines) = (self.sftp_state.page_split, self.sftp_state.page_queue_lines);
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        if let Some(split) = split {
            tab.split_permille = split.clamp(200, 800);
        }
        if let Some(lines) = lines {
            tab.queue_lines = lines.clamp(2, 30);
        }
        if let Some(state) = queue_state {
            tab.queue_widths = chrome::queue_widths_from_map(&state.widths);
        }
        for (state, side) in [
            (local, crate::transfer_queue::PaneSide::Local),
            (remote, crate::transfer_queue::PaneSide::Remote),
        ] {
            let Some(state) = state else {
                continue;
            };
            if let Some(sort) = state.sort.as_deref() {
                let column = crate::file_pane::SortColumn::parse(sort);
                tab.pane_mut(side).set_sort_state(column, state.descending);
            }
            let cols = match side {
                crate::transfer_queue::PaneSide::Local => &tab.local_cols,
                crate::transfer_queue::PaneSide::Remote => &tab.remote_cols,
            };
            let widths = cols
                .iter()
                .map(|column| {
                    // `date` is the name an older state file gave Modified.
                    state
                        .widths
                        .get(column.key())
                        .or_else(|| {
                            (*column == crate::sidebar_columns::Column::Modified)
                                .then(|| state.widths.get("date"))
                                .flatten()
                        })
                        .copied()
                        .unwrap_or(0)
                })
                .collect();
            match side {
                crate::transfer_queue::PaneSide::Local => tab.local_widths = widths,
                crate::transfer_queue::PaneSide::Remote => tab.remote_widths = widths,
            }
        }
    }

    /// Puts the **listing of the open session** into the Files tab's remote
    /// pane.
    ///
    /// The **same** listing the SFTP side tab shows — one listing, read twice
    /// — and not a second connection to the server: the browser rides the
    /// terminal's own connection, and a second one would ask for the password
    /// again.
    pub(crate) fn files_fill_remote(&mut self) {
        // A capture's fixed remote listing is not refilled from a session.
        if self.demo_fixed_remote {
            return;
        }
        let side = self.remote_side();
        let Some(pane) = self.sftp.as_ref() else {
            // No browser: the remote pane keeps its rows and stops saying
            // *"listing…"* — the state belongs to a listing that is not
            // there. The **session's** state is still the window's answer: a
            // session that is still connecting says so.
            if let Some(tab) = self.files.as_mut() {
                tab.remote_state = crate::file_pane::ListingState::Ready;
                tab.remote_available = false;
                tab.remote_side = side;
            }
            return;
        };
        let path = pane.path().to_string();
        let state = pane.listing_state();
        let fault = pane.state_block();
        let since = pane.listing_since();
        let entries: Vec<crate::file_pane::Entry> = pane
            .rows(crate::sftp_pane::SFTP_VIEW_ROWS)
            .into_iter()
            .map(|row| crate::file_pane::Entry {
                name: row.name,
                kind: row.kind,
                size: row.size,
                modified: row.modified,
                // The **owner** is the pane's column and the panel's rows are
                // names — the owner is not drawn here, so it is not guessed.
                owner: None,
                permissions: None,
                hidden: row.faded,
            })
            .collect();
        // The **alias** in front of the folder: the page says which host
        // the folder is on, and the alias is the session's identity — not
        // the tab's title.
        let alias = self
            .sftp
            .as_ref()
            .and_then(|pane| pane.alias())
            .map(str::trim)
            .filter(|alias| !alias.is_empty())
            .map(|alias| alias.to_string());
        // The working directory the **terminal** reported: it is the folder
        // the pane's `.` stands for.
        let cwd = self.active_cwd();
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        // The **same folder read again** keeps the rows that are still in it
        // chosen; a **different folder** is a new listing.
        let same_folder = tab.remote_path == path;
        // A **failed** listing shows its block and no rows: the rows of the
        // folder before it say nothing about this one.
        let entries = if fault.is_some() { Vec::new() } else { entries };
        tab.remote_path = path;
        tab.remote_alias = alias;
        tab.remote_cwd = cwd;
        if same_folder {
            tab.remote.relist(entries);
        } else {
            tab.remote.set_entries(entries);
        }
        // The remote listing's own state — the same fact the SFTP side tab
        // shows: a listing in flight and a fault are two of the three states
        // the Files tab owes the person.
        tab.remote_state = state;
        tab.remote_fault = fault;
        tab.remote_listing_since = since;
        tab.remote_available = pane.has_remote();
        tab.remote_side = pane.remote_side();
    }

    /// The folder the **local** pane starts in — `sftp.local_start_dir`.
    ///
    /// `~` is the home folder, and `~/name` is a folder **in** it. The home
    /// folder is the one the program asks the operating system for and never
    /// guesses.
    pub(crate) fn local_start_dir(&self) -> std::path::PathBuf {
        let start = self
            .settings
            .str_or_default("sftp.local_start_dir")
            .trim()
            .to_string();
        // Without the person's directories there is no home folder to list.
        let home = self
            .state_paths
            .as_ref()
            .map(|_| emuterra_sshconf::home_dir().unwrap_or_else(|| std::path::PathBuf::from(".")));
        if start.is_empty() || start == "~" {
            return home.unwrap_or_default();
        }
        if let Some(rest) = start.strip_prefix("~/") {
            return home.map(|home| home.join(rest)).unwrap_or_default();
        }
        std::path::PathBuf::from(start)
    }

    /// The **resume offer** — the sentences the journal offers.
    ///
    /// The journal is a **fact of the last run**: a task that was running when
    /// the window was killed is in it, and the person decides what happens to
    /// it. The window **offers** and does not decide.
    pub(crate) fn files_read_offer(&mut self) {
        let path = self.journal_path();
        let journal = match emuterra_transfer::journal::load(&path, std::time::SystemTime::now()) {
            Ok(journal) => journal,
            // A journal that cannot be read is **no offer**: the page shows
            // nothing, and the person is not told about a file the window
            // could not open.
            Err(_) => return,
        };
        let offer = crate::transfer_queue::resume_offer_tasks(&journal);
        let sentences = crate::transfer_queue::resume_offer(&journal);
        if let Some(tab) = self.files.as_mut() {
            tab.offer = sentences;
            tab.offer_tasks = offer;
        }
    }

    /// The **Files page**'s model — what the painter draws.
    ///
    /// `None` when the page is not the one showing: a page that is not on
    /// screen is not drawn, and the painter must not be able to show one the
    /// window does not believe in.
    pub fn files_page_model(&self) -> Option<crate::transfer_queue::FilesPage> {
        let mut page = self.files_page_chrome()?;
        let zone = self.page_zone();
        self.files
            .as_ref()?
            .fill_page_rows(&mut page, zone, 0..usize::MAX, 0..usize::MAX);
        Some(page)
    }

    /// The page's model without the folders' rows.
    pub(crate) fn files_page_chrome(&self) -> Option<crate::transfer_queue::FilesPage> {
        if !self.files_page_is_shown() {
            return None;
        }
        let tab = self.files.as_ref()?;
        let mut page = tab.page_without_rows(self.files_elapsed());
        page.speed_kib = self.queue_speed_kib();
        page.when_done = self
            .settings
            .str_or_default("transfer.when_done")
            .to_string();
        // The path field that has the keyboard shows the field's own text.
        if let Some(side) = self.files_path_edit {
            let edit = (
                self.files_path_field.value().to_string(),
                self.files_path_field.caret(),
                self.files_path_field.selection(),
            );
            match side {
                crate::transfer_queue::PaneSide::Local => page.local_path_edit = Some(edit),
                crate::transfer_queue::PaneSide::Remote => page.remote_path_edit = Some(edit),
            }
        }
        page.path_menu = self
            .sftp_float
            .as_ref()
            .and_then(|float| match float.owner {
                crate::path_box::FloatOwner::Path(crate::path_box::PathPlacement::Page(side)) => {
                    Some(side)
                }
                _ => None,
            });
        page.path_error = self.files_path_error();
        Some(page)
    }

    /// Scrolls each list so the **cursor row** is inside the pane's band and
    /// keeps the queue's own scroll inside its rows — the page's one place
    /// for it, asked before every frame and after every wheel notch.
    pub fn files_keep_in_view(&mut self) {
        self.files_sync_columns();
        let Some(layout) = self.files_page_layout() else {
            return;
        };
        // The **remembered widths**: the columns the page drew are the
        // widths the next start has.
        self.files_remember_column_widths(&layout);
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        let cursors = (tab.local.cursor_pos(), tab.remote.cursor_pos());
        if cursors != self.files_seen_cursors {
            if layout.local_shown > 0 {
                tab.local.ensure_cursor_visible(layout.local_shown);
            }
            if layout.remote_shown > 0 {
                tab.remote.ensure_cursor_visible(layout.remote_shown);
            }
            self.files_seen_cursors = cursors;
        }
        tab.queue_scroll = layout.queue_first;
    }

    /// The **Files page**'s own state — the state line's `files=`.
    ///
    /// *shown* when the page's tab is what is showing, and empty otherwise —
    /// the same shape the Settings page's `page=settings` has, so a driver
    /// can ask "which page is this" with one line.
    pub fn files_page_state(&self) -> &'static str {
        if self.files_page_is_shown() {
            "shown"
        } else {
            ""
        }
    }

    /// The **Files page**'s geometry — what the painter draws it with.
    ///
    /// The layout is measured **once** per frame and both the painter and the
    /// click map read it, so a row cannot be drawn at one place and clicked at
    /// another.
    pub fn files_page_layout(&self) -> Option<chrome::FilesPageLayout> {
        let page = self.files_page_chrome()?;
        let l = chrome::layout(self.last_size, &self.chrome);
        Some(self.files_layout_of(&page, l.terminal))
    }

    fn files_layout_of(
        &self,
        page: &crate::transfer_queue::FilesPage,
        band: chrome::Band,
    ) -> chrome::FilesPageLayout {
        let m = chrome::Measurer::new(&self.faces.ui, self.chrome.font_px);
        chrome::files_page_layout(band, &self.chrome, &m, page)
    }

    /// The model and the layout of one frame over `band`: only the listing
    /// rows the layout shows are formatted.
    pub(crate) fn files_page_frame(
        &self,
        band: chrome::Band,
    ) -> Option<(crate::transfer_queue::FilesPage, chrome::FilesPageLayout)> {
        let mut page = self.files_page_chrome()?;
        let layout = self.files_layout_of(&page, band);
        let zone = self.page_zone();
        self.files.as_ref()?.fill_page_rows(
            &mut page,
            zone,
            layout.local_first..layout.local_first + layout.local_shown,
            layout.remote_first..layout.remote_first + layout.remote_shown,
        );
        Some((page, layout))
    }

    /// The **zone** the page's dates are in.
    ///
    /// Read **once** per frame: the zone is a file, and a page with fifty rows
    /// would read it fifty times.
    pub(crate) fn page_zone(&self) -> crate::clock::ZoneOffset {
        let unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|since| since.as_secs() as i64)
            .unwrap_or_default();
        crate::clock::offset_at(unix)
    }

    /// The **tab index** of the Files page, when its tab is in the strip.
    ///
    /// The page's tab is **after** the sessions and **after** the Settings
    /// page, so opening it moves no session tab.
    pub fn files_tab_index(&self) -> Option<usize> {
        self.files_tab.then(|| {
            usize::from(self.home_tab()) + self.tabs.len() + usize::from(self.settings_tab)
        })
    }

    /// Whether the page's tab is the one showing — the question the painter,
    /// the hit map and the a11y tree all ask before they draw or name it.
    pub fn files_page_is_shown(&self) -> bool {
        self.files_tab && Some(self.active_tab) == self.files_tab_index()
    }

    /// Opens the **Files page** as a **tab**.
    ///
    /// The page is a **tab** and not a sheet: it is drawn in the band, and the
    /// terminal behind it keeps running.
    pub fn show_files_page(&mut self) -> bool {
        if !self.files_tab {
            // The terminal **behind** the page is the pane the person was
            // looking at: a page that owns no session still leaves the shell
            // behind it running **and** taking the keys the page does not
            // want.
            self.files_behind = self
                .active_pane_index()
                .and_then(|index| self.pane_id(index));
        }
        self.files_tab = true;
        let Some(index) = self.files_tab_index() else {
            return false;
        };
        self.select_tab(index);
        self.request_redraw();
        true
    }

    /// Closes the page's **tab**.
    ///
    /// The **queue stays**: the rows a person queued are the engine's, and a
    /// queue that emptied every time the page was closed would be a queue
    /// nobody can watch.
    pub fn close_files_tab(&mut self) -> bool {
        let Some(index) = self.files_tab_index() else {
            return false;
        };
        self.files_tab = false;
        // A drag does not outlive the page it was started on: a release
        // after the page is gone would plan a transfer the person cannot
        // see.
        self.files_drag = None;
        if self.active_tab == index {
            self.active_tab = crate::tabs::active_after_close(
                self.home_tab(),
                self.tabs.len(),
                // The pages the strip held **before** the close: the Files page
                // is closing and it is still there.
                crate::tabs::Pages {
                    settings: self.settings_tab,
                    files: true,
                    help: self.help_tab,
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
        self.request_redraw();
        true
    }

    /// How long the queue has been running — the aggregate's own measure.
    pub(crate) fn files_elapsed(&self) -> std::time::Duration {
        self.files_since
            .map(|since| since.elapsed())
            .unwrap_or_default()
    }

    /// Asks the window to draw again — the page is drawn from the model on
    /// every frame, so a changed row needs nothing else.
    pub(crate) fn refresh_files_panel(&mut self) {
        self.request_redraw();
    }

    /// `Ctrl+A` in the Files tab: every row of the pane the keyboard is in is
    /// selected.
    ///
    /// The **pane's** selection and not the panel's single cursor: a copy is
    /// `plan_copy`, which reads `is_selected` for every row, so a selection of
    /// three rows is what `F5` turns into three transfers.
    pub fn files_select_all(&mut self) {
        let side = self.files_focus_side();
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        tab.pane_mut(side).select_all();
        let count = tab.pane(side).selection_len();
        self.note = tr!(counted_key(SELECTED_ROWS_KEYS, count), "count" => &count.to_string());
        self.refresh_files_panel();
    }

    /// `Ctrl+I` in the Files tab: everything that is **not** selected becomes
    /// selected.
    pub fn files_invert_selection(&mut self) {
        let side = self.files_focus_side();
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        tab.pane_mut(side).invert();
        let count = tab.pane(side).selection_len();
        self.note = tr!(counted_key(SELECTED_ROWS_KEYS, count), "count" => &count.to_string());
        self.refresh_files_panel();
    }

    /// `F5` in the Files tab: the selection of the focused pane, copied to the
    /// other one.
    ///
    /// The **direction** is the pane the selection is in: the local pane's
    /// selection is an **upload** and the remote pane's is a **download**.
    pub fn files_copy(&mut self) {
        let side = self.files_focus_side();
        self.files_sync_pane_selection(side);
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        let plan = tab.plan_copy(side);
        let refusals = tab.plan_copy_refusals(side);
        if plan.is_empty() {
            self.note = match refusals.first() {
                Some(reason) => reason.clone(),
                None => tr!("status.nothing-selected-pick-row"),
            };
            return;
        }
        let count = plan.len();
        // The **direction** is the pane the selection is in: the local
        // pane's selection is an upload, the remote pane's a download.
        let direction = match side {
            crate::transfer_queue::PaneSide::Local => emuterra_core::transfer::Direction::Upload,
            crate::transfer_queue::PaneSide::Remote => emuterra_core::transfer::Direction::Download,
        };
        if refusals.is_empty() {
            let folder = self.files_other_folder(side);
            self.confirm_or_run(plan, direction, false, folder, None);
            return;
        }
        let started = self.enqueue_plan(plan, direction);
        self.note = match (refusals.first(), started) {
            (Some(reason), _) => {
                tr!(counted_key(QUEUED_TRANSFERS_KEYS, count), "count" => &count.to_string(), "reason" => &reason.to_string())
            }
            (None, true) => {
                tr!(counted_key(QUEUED_TRANSFERS_ONLY_KEYS, count), "count" => &count.to_string())
            }
            (None, false) => {
                tr!(counted_key(TRANSFERS_WAITING_NO_REMOTE_KEYS, count), "count" => &count.to_string())
            }
        };
    }

    /// The folder the other pane shows: where `F5` and `F6` send the selection.
    pub(crate) fn files_other_folder(&self, side: crate::transfer_queue::PaneSide) -> String {
        let Some(tab) = self.files.as_ref() else {
            return String::new();
        };
        match side {
            crate::transfer_queue::PaneSide::Local => tab.remote_path.clone(),
            crate::transfer_queue::PaneSide::Remote => {
                tab.local_path.to_string_lossy().into_owned()
            }
        }
    }

    /// `F6` with a **selection** and a remote pane: the selection copied to
    /// the other pane and its originals deleted after the copy. Returns
    /// whether it took the key.
    fn files_move_across(&mut self) -> bool {
        let side = self.files_focus_side();
        self.files_sync_pane_selection(side);
        let Some(tab) = self.files.as_ref() else {
            return false;
        };
        if !tab.remote_available {
            return false;
        }
        let plan = tab.plan_copy(side);
        if plan.is_empty() {
            return false;
        }
        let direction = match side {
            crate::transfer_queue::PaneSide::Local => emuterra_core::transfer::Direction::Upload,
            crate::transfer_queue::PaneSide::Remote => emuterra_core::transfer::Direction::Download,
        };
        let folder = self.files_other_folder(side);
        self.confirm_or_run(plan, direction, true, folder, None);
        true
    }

    /// `Ctrl+C` in the Files tab: the selection's **paths** go on the
    /// clipboard.
    ///
    /// The **paths** and not the names: a path is what another pane — or
    /// another program — needs, and a name is a name in one folder only.
    ///
    /// The names are the pane's own and they came from a **server**, so the
    /// ones that may not become a path component are **refused with a
    /// reason** and the rest are copied. A name is **data**: it is never a
    /// command and never a fragment of one.
    pub fn files_copy_selection(&mut self) {
        let side = self.files_focus_side();
        self.files_sync_pane_selection(side);
        let Some(tab) = self.files.as_ref() else {
            return;
        };
        let directory = match side {
            crate::transfer_queue::PaneSide::Local => tab.local_path.to_string_lossy().into_owned(),
            crate::transfer_queue::PaneSide::Remote => tab.remote_path.clone(),
        };
        let plan = tab.pane(side).copy_paths(&directory);
        if plan.is_empty() {
            self.note = match plan.refusal_note() {
                Some(reason) => reason,
                None => tr!("status.nothing-selected-pick-row"),
            };
            return;
        }
        let text = emuterra_core::copy::clipboard_text(&plan.paths());
        match self.clipboard.set_text(&text) {
            Ok(()) => {
                let count = plan.len();
                self.note = match plan.refusal_note() {
                    Some(reason) => tr!(
                        counted_key(PATHS_COPIED_WITH_REASON_KEYS, count),
                        "count" => &count.to_string(),
                        "reason" => &reason.to_string()
                    ),
                    None => {
                        tr!(counted_key(PATHS_COPIED_KEYS, count), "count" => &count.to_string())
                    }
                };
            }
            Err(error) => {
                self.note = tr!("status.paths-copy-failed", "error" => &error.to_string());
            }
        }
    }

    /// `Ctrl+V` in the Files tab: the clipboard's **paths** go into the pane
    /// the keyboard is in.
    ///
    /// The **direction** is the pane the keyboard is in: the paths are
    /// **remote** ones and the paste is a **download** when the local pane
    /// has the keyboard, and they are **local** ones and the paste is an
    /// **upload** when the remote pane has it. The paste is the **same
    /// enqueue** `F5` makes — a row per file, waiting.
    ///
    /// A path that has no name that could be a file is **refused with a
    /// reason**, and the rest are pasted.
    pub fn files_paste(&mut self) {
        let side = self.files_focus_side();
        let text = match self.clipboard.get_text() {
            Ok(text) => text,
            Err(error) => {
                self.note = tr!("status.clipboard-read-failed", "error" => &error.to_string());
                return;
            }
        };
        let sources = emuterra_core::copy::parse_clipboard(&text);
        if sources.is_empty() {
            self.note = tr!("status.clipboard-no-path");
            return;
        }
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        let plan = tab.plan_paste(&sources, side);
        if plan.transfers.is_empty() {
            self.note = match plan.refusals.first() {
                Some(reason) => reason.clone(),
                None => tr!("status.nothing-pasted"),
            };
            return;
        }
        let count = plan.transfers.len();
        // The paste's direction is the pane the **keyboard** is in: the paths
        // are remote ones and the copy is a download when it is the local
        // pane, and they are local ones and an upload when it is the remote
        // one.
        let direction = match side {
            crate::transfer_queue::PaneSide::Local => emuterra_core::transfer::Direction::Download,
            crate::transfer_queue::PaneSide::Remote => emuterra_core::transfer::Direction::Upload,
        };
        let started = self.enqueue_plan(plan.transfers, direction);
        self.note = match (plan.refusals.first(), started) {
            (Some(reason), _) => {
                tr!(counted_key(QUEUED_TRANSFERS_KEYS, count), "count" => &count.to_string(), "reason" => &reason.to_string())
            }
            (None, true) => {
                tr!(counted_key(QUEUED_TRANSFERS_ONLY_KEYS, count), "count" => &count.to_string())
            }
            (None, false) => {
                tr!(counted_key(TRANSFERS_WAITING_NO_REMOTE_KEYS, count), "count" => &count.to_string())
            }
        };
    }

    /// The **highlighted** row of a pane's list in the panel — the index into
    /// the pane's rows.
    /// Brings the pane's cursor to the row the page has highlighted.
    ///
    /// The page's highlight **is** the pane's cursor: the page draws the pane's
    /// own cursor, and a page that highlighted one row and copied another
    /// would be a lie.
    ///
    /// ## The pane with **no** cursor
    ///
    /// It has selected nothing, and the **first row** is the one the copy
    /// takes: the panel always highlighted its first row, and the sweep found
    /// the difference — a click on the first row and then *Copy* said
    /// *"nothing is selected"*. A row the page highlights and the copy does
    /// not take is the lie this function exists to prevent.
    pub(crate) fn files_sync_pane_selection(&mut self, side: crate::transfer_queue::PaneSide) {
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        let pane = tab.pane_mut(side);
        if pane.cursor().is_some() {
            // The page's highlight **is** the pane's cursor: there is nothing
            // to sync.
            return;
        }
        if let Some(row) = pane.rows().first() {
            if pane.is_selected(row.id) {
                return;
            }
        }
        pane.move_cursor(0);
    }

    /// The pane the **keyboard** is in — the list under the panel's focus.
    ///
    /// The panel's focus is the truth about where the person is: the list the
    /// cursor is on is the pane they are looking at. When the focus is on the
    /// queue or on the buttons, the **last** pane keeps the answer — the copy
    /// button does not have to ask a second question.
    pub(crate) fn files_focus_side(&mut self) -> crate::transfer_queue::PaneSide {
        // The page's **own** fact: the panel is gone, so there is no modal
        // to ask, and the page's two panes have one focus between them.
        self.files
            .as_ref()
            .map(|tab| tab.focus)
            .unwrap_or(crate::transfer_queue::PaneSide::Local)
    }

    /// Whether a plain press on this row keeps the pane's selection: the row
    /// is part of a selection of more than one row, so the press may be the
    /// start of a drag of all of them. The pane still takes the keyboard.
    pub(crate) fn files_press_keeps_selection(
        &mut self,
        side: crate::transfer_queue::PaneSide,
        index: usize,
    ) -> bool {
        let mods = self.mouse_mods();
        if mods.shift || mods.ctrl {
            return false;
        }
        let Some(tab) = self.files.as_mut() else {
            return false;
        };
        let pane = tab.pane(side);
        let keep = pane.selection_len() > 1
            && pane
                .rows()
                .get(index)
                .is_some_and(|row| pane.is_selected(row.id));
        if keep {
            tab.region = match side {
                crate::transfer_queue::PaneSide::Local => crate::transfer_queue::FilesRegion::Local,
                crate::transfer_queue::PaneSide::Remote => {
                    crate::transfer_queue::FilesRegion::Remote
                }
            };
            tab.focus = side;
        }
        keep
    }

    /// Starts the **drag** of a row.
    ///
    /// The press **starts** the drag and does not decide anything: the
    /// release over the other pane is the transfer, and a release anywhere
    /// else is nothing at all. The drag carries the pane's **selection** when
    /// the pressed row is in it, and the pressed row alone when it is not.
    pub(crate) fn files_drag_start(
        &mut self,
        side: crate::transfer_queue::PaneSide,
        index: usize,
        kept_selection: bool,
        at: (f32, f32),
    ) {
        let Some(tab) = self.files.as_ref() else {
            return;
        };
        let pane = tab.pane(side);
        let Some(pressed) = pane.rows().get(index) else {
            return;
        };
        let rows: Vec<(String, bool)> = if pane.is_selected(pressed.id) {
            pane.rows()
                .iter()
                .filter(|row| pane.is_selected(row.id))
                .map(|row| (row.entry.name.clone(), row.entry.kind.is_dir()))
                .collect()
        } else {
            vec![(pressed.entry.name.clone(), pressed.entry.kind.is_dir())]
        };
        // `..` is the way up, not a thing that can be copied.
        let rows: Vec<(String, bool)> = rows.into_iter().filter(|(name, _)| name != "..").collect();
        if rows.is_empty() {
            return;
        }
        self.files_drag = Some(FilesDrag {
            from: side,
            rows,
            over: None,
            over_folder: None,
            narrow_to: kept_selection.then_some(index),
            moved: false,
            at,
        });
    }

    /// The drag follows the pointer — and the **drop target** is the pane the
    /// pointer is over, and the **folder row** of that pane when the pointer
    /// is on one.
    pub(crate) fn files_drag_move(&mut self, at: (f32, f32)) {
        let Some(from) = self.files_drag.as_ref().map(|drag| drag.from) else {
            return;
        };
        let over = self.files_pane_at(at);
        let over_folder = match (over, self.hit_at(at.0, at.1)) {
            (Some(target), chrome::Hit::FilesRow(side, index))
                if target != from && side == target =>
            {
                self.files.as_ref().and_then(|tab| {
                    tab.pane(side)
                        .rows()
                        .get(index)
                        .filter(|row| row.entry.kind.is_dir() && row.entry.name != "..")
                        .map(|row| row.entry.name.clone())
                })
            }
            _ => None,
        };
        if let Some(drag) = self.files_drag.as_mut() {
            // A few pixels of tremble on a click are not a drag.
            if (at.0 - drag.at.0).abs() + (at.1 - drag.at.1).abs() > 4.0 {
                drag.moved = true;
            }
            drag.over = over;
            drag.over_folder = over_folder;
        }
    }

    /// Whether a row drag of the Files page is under way and has moved — the
    /// pointer then wears the hand.
    pub fn files_drag_is_moving(&self) -> bool {
        self.files_drag.as_ref().is_some_and(|drag| drag.moved)
    }

    /// The pane of the **Files page** the pointer is over.
    pub(crate) fn files_pane_at(&self, at: (f32, f32)) -> Option<crate::transfer_queue::PaneSide> {
        let layout = self.files_page_layout()?;
        for (side, band) in [
            (crate::transfer_queue::PaneSide::Local, layout.local),
            (crate::transfer_queue::PaneSide::Remote, layout.remote),
        ] {
            if band.contains(at) {
                return Some(side);
            }
        }
        None
    }

    /// The **release** of a row's drag — the transfer, or nothing.
    ///
    /// A release that is not over the other pane plans nothing, and the drag
    /// is forgotten either way.
    pub fn files_drag_release(&mut self) -> bool {
        let plan = self.files_drag_plan();
        let Some(drag) = self.files_drag.take() else {
            return false;
        };
        let Some(plan) = plan else {
            // No transfer: a press on a row of a multi-selection that did not
            // become a drag is a plain click on that row after all.
            if let (Some(index), false) = (drag.narrow_to, drag.moved) {
                self.files_click_row(drag.from, index, false);
            }
            return false;
        };
        if plan.transfers.is_empty() {
            if let Some(reason) = plan.refusals.first() {
                self.note = reason.clone();
            }
            return true;
        }
        let count = plan.transfers.len();
        let first = plan.transfers[0].name();
        // The window's own record of **where each file goes** — the queue's
        // rows carry the file's **name** and not its destination.
        self.sftp_planned = plan.transfers.clone();
        self.enqueue_plan_into(None, plan.transfers, plan.direction, plan.into);
        self.note = match (count, plan.refusals.first()) {
            (_, Some(reason)) => tr!(
                counted_key(QUEUED_TRANSFERS_KEYS, count),
                "count" => &count.to_string(),
                "reason" => &reason.to_string()
            ),
            (1, None) => tr!("files.dragged", "name" => &first),
            (_, None) => tr!(
                counted_key(QUEUED_TRANSFERS_ONLY_KEYS, count),
                "count" => &count.to_string()
            ),
        };
        true
    }

    /// The **plan** of the row's drag — the one the release carries out **and**
    /// the one the preview is read from.
    ///
    /// One answer for the two: a label that says one thing and an action that
    /// does another would be worse than no label at all.
    ///
    /// `None` when there is no drag, or when the pointer is over the pane the
    /// drag came from: a release there is not a transfer.
    fn files_drag_plan(&self) -> Option<FilesDragPlan> {
        let drag = self.files_drag.as_ref()?;
        let over = drag.over?;
        if over == drag.from {
            return None;
        }
        let tab = self.files.as_ref()?;
        let local = tab.local_path.to_string_lossy().into_owned();
        let (source_dir, pane_dir, direction) = match over {
            crate::transfer_queue::PaneSide::Remote => (
                local,
                tab.remote_path.clone(),
                emuterra_core::transfer::Direction::Upload,
            ),
            crate::transfer_queue::PaneSide::Local => (
                tab.remote_path.clone(),
                local,
                emuterra_core::transfer::Direction::Download,
            ),
        };
        let mut refusals = Vec::new();
        let (folder, into) = match &drag.over_folder {
            Some(name) => match emuterra_core::copy::destination_path(&pane_dir, name) {
                Ok(folder) => (
                    folder.clone(),
                    Some(crate::transfer_queue::Destination {
                        folder,
                        // The folder is not listed: nothing is known to be in
                        // the way, and the engine's own rule decides.
                        names: Vec::new(),
                    }),
                ),
                Err(reason) => {
                    refusals.push(reason.to_string());
                    (pane_dir.clone(), None)
                }
            },
            None => (pane_dir.clone(), None),
        };
        if !refusals.is_empty() {
            return Some(FilesDragPlan {
                direction,
                folder,
                into,
                transfers: Vec::new(),
                refusals,
            });
        }
        let mut transfers = Vec::new();
        for (name, is_folder) in &drag.rows {
            let source = match emuterra_core::copy::destination_path(&source_dir, name) {
                Ok(path) => path,
                Err(reason) => {
                    refusals.push(reason.to_string());
                    continue;
                }
            };
            let destination = match emuterra_core::copy::destination_path(&folder, name) {
                Ok(path) => path,
                Err(reason) => {
                    refusals.push(reason.to_string());
                    continue;
                }
            };
            transfers.push(crate::transfer_queue::PlannedTransfer {
                source,
                destination,
                is_folder: *is_folder,
                files: None,
            });
        }
        Some(FilesDragPlan {
            direction,
            folder,
            into,
            transfers,
            refusals,
        })
    }

    /// The **destination** of the row's drag — the pane the files would land
    /// in.
    ///
    /// `None` when there is no drag, or when the pointer is over the pane the
    /// drag came from: a release there is not a transfer.
    pub fn files_drag_target(&self) -> Option<crate::transfer_queue::PaneSide> {
        let drag = self.files_drag.as_ref()?;
        let over = drag.over?;
        (over != drag.from).then_some(over)
    }

    /// The **folder row** the drag would land in, when it is over one: the
    /// row the painter rings instead of the whole pane.
    pub fn files_drag_target_folder(&self) -> Option<String> {
        self.files_drag_target()?;
        self.files_drag.as_ref()?.over_folder.clone()
    }

    /// The **preview** of the row's drag — the sentence the pointer shows.
    ///
    /// The sentence is planned by the **same** plan the release carries out,
    /// so the label and the action cannot disagree. The **upload** wears the
    /// label the drop from the desktop shows (*Upload 1 file to
    /// `host:/folder`*) — it is the same function that writes it — and the
    /// **download** names the local folder the files come into.
    pub fn files_drag_preview(&self) -> Option<String> {
        let plan = self.files_drag_plan()?;
        if plan.transfers.is_empty() {
            return plan.refusals.first().cloned();
        }
        match plan.direction {
            emuterra_core::transfer::Direction::Upload => {
                let plans: Vec<crate::drop_upload::DropPlan> = plan
                    .transfers
                    .iter()
                    .map(|transfer| crate::drop_upload::DropPlan::Upload {
                        local: std::path::PathBuf::from(&transfer.source),
                        remote: transfer.destination.clone(),
                        name: transfer.name(),
                        is_folder: transfer.is_folder,
                    })
                    .collect();
                let alias = self.files.as_ref().and_then(|tab| tab.remote_alias.clone());
                crate::drop_upload::preview_of(&plans, alias.as_deref()).map(|p| p.text)
            }
            emuterra_core::transfer::Direction::Download => {
                let count = plan.transfers.len();
                Some(tr!(
                    crate::app::counted_key(crate::app::SFTP_DOWNLOAD_QUEUED_KEYS, count),
                    "count" => &count.to_string(),
                    "folder" => &plan.folder
                ))
            }
        }
    }

    /// The **preview plate** of the row's drag — the label beside the pointer.
    ///
    /// The same plate the tooltips and the Explorer drop's own preview use, so
    /// a drag between the panes says what it will do in the place the person
    /// is looking at.
    pub fn files_drag_preview_tooltip(&self) -> Option<crate::chrome::Tooltip> {
        let text = self.files_drag_preview()?;
        let at = self.cursor?;
        Some(crate::chrome::Tooltip {
            text,
            at,
            anchor: None,
        })
    }

    /// A click on a row of one of the page's panes.
    ///
    /// The click **selects** the row and gives the pane the keyboard, and the
    /// modifier is the pane's own rule — `Ctrl` toggles, `Shift` extends.
    pub(crate) fn files_click_row(
        &mut self,
        side: crate::transfer_queue::PaneSide,
        index: usize,
        double: bool,
    ) {
        let mods = self.mouse_mods();
        let mode = if mods.shift {
            crate::file_pane::SelectMode::Extend
        } else if mods.ctrl {
            crate::file_pane::SelectMode::Toggle
        } else {
            crate::file_pane::SelectMode::Plain
        };
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        // The **region** the keyboard is in follows the click: a person who
        // clicked the remote pane's row and then pressed `Down` expects the
        // **remote** pane's cursor to move.
        tab.region = match side {
            crate::transfer_queue::PaneSide::Local => crate::transfer_queue::FilesRegion::Local,
            crate::transfer_queue::PaneSide::Remote => crate::transfer_queue::FilesRegion::Remote,
        };
        tab.focus = side;
        tab.pane_mut(side).select_at(index, mode);
        // A **double click** opens the row.
        //
        // Which gesture means what is the **schema's own key**
        // (`sftp.double_click_action`), and the two sides
        // answer it in their own way: the remote row is downloaded or edited,
        // and the local one is opened with the operating system's opener.
        if double {
            match side {
                crate::transfer_queue::PaneSide::Remote => self.files_double_click(index),
                crate::transfer_queue::PaneSide::Local => self.files_double_click_local(index),
            }
        }
    }

    /// Gives one pane's **path field** the keyboard (a click on it), and puts
    /// the caret where the pointer is.
    ///
    /// ## The **first** focus seeds the field; every other click only moves the
    /// caret
    ///
    /// A click on a field that is already being edited must **not** re-seed it:
    /// a half-finished edit and its selection are the person's work, and a
    /// click that threw them away would make the field unusable for anything
    /// longer than a path. The field is seeded from the pane's path on the
    /// **first** focus of a side, and when the other side takes the keyboard.
    pub(crate) fn files_focus_path(&mut self, side: crate::transfer_queue::PaneSide, x: f32) {
        // A click on the field edits the path (the drop-down's arrow is its
        // own target, and the parents are in its list).
        self.sftp_close_float();
        // The value the field holds: the pane's own folder, as a person
        // reads it.
        let value = self.files_path_value(side);
        if let Some(tab) = self.files.as_mut() {
            tab.focus = side;
        }
        let first = self.files_path_edit != Some(side);
        if first {
            self.files_path_field.set_text(&value);
        }
        // The caret is resolved in the window that is **on the screen** — the
        // **middle** window while the field was only shown, and the tail
        // window while it is being edited. The click is answered by the text
        // the person pointed at.
        let Some((window, origin)) = self.files_path_window(side) else {
            return;
        };
        let m = self.measurer();
        let caret = window.caret_at_x(x, origin, &|text| m.width(text));
        self.files_path_edit = Some(side);
        let count = self.files_path_click.count(
            side,
            x,
            std::time::Instant::now(),
            self.double_click_window(),
        );
        let press = crate::field::press(&mut self.files_path_field, caret, count);
        self.files_path_anchor = match press {
            crate::field::Press::Caret(at) => Some(at),
            _ => None,
        };
        self.request_redraw();
    }

    /// *Copy path*: puts the folder a path control shows on the clipboard.
    pub(crate) fn copy_path_under(&mut self, hit: chrome::Hit) {
        let path = match hit {
            chrome::Hit::SftpPath => self.sftp_folder(),
            chrome::Hit::FilesPath(side) => self.files_path_value(side),
            _ => return,
        };
        if path.is_empty() {
            return;
        }
        self.note = match self.clipboard.set_text(&path) {
            Ok(()) => tr!("status.path-copied", "path" => &path),
            Err(error) => tr!("status.path-copy-failed", "error" => &error.to_string()),
        };
        self.request_redraw();
    }

    /// Opens `path` in a pane: a folder chosen from the drop-down or typed.
    pub(crate) fn files_go_to(&mut self, side: crate::transfer_queue::PaneSide, path: &str) {
        match side {
            crate::transfer_queue::PaneSide::Local => {
                // The worker reads the folder (CODE-A-9); a path that is not
                // a folder fails there and the pane says why.
                self.files_read_local(std::path::PathBuf::from(path));
            }
            crate::transfer_queue::PaneSide::Remote => {
                let path = crate::sftp_pane::remote_path_of(path);
                if let Some(pane) = self.sftp.as_mut() {
                    pane.open(&path);
                }
                self.files_fill_remote();
            }
        }
        self.request_redraw();
    }

    /// The window the Files page's path field shows, and where its text
    /// starts.
    ///
    /// The **one** answer to "where is the text" for this field: the painter
    /// draws the same window, so a caret cannot be drawn in one place and
    /// edited in another.
    fn files_path_window(
        &self,
        side: crate::transfer_queue::PaneSide,
    ) -> Option<(crate::path_field::Display, f32)> {
        let layout = self.files_page_layout()?;
        let field = match side {
            crate::transfer_queue::PaneSide::Local => layout.local_field,
            crate::transfer_queue::PaneSide::Remote => layout.remote_field,
        };
        let inner = crate::path_field::files_text_band(field, &self.chrome);
        let m = self.measurer();
        // The **alias** in front of the remote folder: the field shows
        // `demo:/srv/log`, and the alias is drawn in front of the folder —
        // the value itself is the folder.
        let alias = self.files_path_alias(side);
        let alias_w = m.width(&alias);
        let room = (inner.w - alias_w).max(0.0);
        // The window of what is **on screen**: the field's own value while it
        // is being edited, and the pane's own path before that.
        let (value, caret, editing) = if self.files_path_edit == Some(side) {
            (
                self.files_path_field.value().to_string(),
                self.files_path_field.caret(),
                true,
            )
        } else {
            let path = self.files_path_value(side);
            let caret = path.chars().count();
            // Shown as the tail window too: the painter draws the folder cut at
            // its start, so a click is measured against what is on the screen.
            (path, caret, true)
        };
        let display = crate::path_field::Display::of(
            &value,
            caret,
            room,
            self.chrome.units(1.0),
            &m,
            editing,
        );
        Some((display, inner.x + alias_w))
    }

    /// The **alias** in front of a pane's folder — the host the remote folder
    /// is on.
    ///
    /// It is the session's **identity**, and not the tab's title: a title is
    /// a thing a person may change, and a folder that followed a rename would
    /// name a host that is not there.
    fn files_path_alias(&self, side: crate::transfer_queue::PaneSide) -> String {
        match side {
            crate::transfer_queue::PaneSide::Local => String::new(),
            crate::transfer_queue::PaneSide::Remote => self
                .files
                .as_ref()
                .and_then(|tab| tab.remote_alias.clone())
                .map(|alias| alias.trim().to_string())
                .filter(|alias| !alias.is_empty())
                .map(|alias| format!("{alias}:"))
                .unwrap_or_default(),
        }
    }

    /// The path the pane is in — the value the bar shows before it is edited.
    ///
    /// The **remote** one is the folder a person reads: the working directory
    /// the terminal reported when the pane's own path is the protocol's `.`,
    /// and never a bare `.`.
    pub(crate) fn files_path_value(&self, side: crate::transfer_queue::PaneSide) -> String {
        let Some(tab) = self.files.as_ref() else {
            return String::new();
        };
        match side {
            crate::transfer_queue::PaneSide::Local => tab.local_path.to_string_lossy().into_owned(),
            crate::transfer_queue::PaneSide::Remote => {
                crate::sftp_pane::remote_folder(&tab.remote_path, tab.remote_cwd.as_deref())
            }
        }
    }

    /// Where the path field's **value** starts on the screen.
    ///
    /// The window's own answer: the x a click is measured from, so a test —
    /// and a future touch path — can aim at the value where the window draws
    /// it.
    pub fn files_path_text_origin(&self, side: crate::transfer_queue::PaneSide) -> Option<f32> {
        let (window, origin) = self.files_path_window(side)?;
        let m = self.measurer();
        Some(window.text_x(origin, &|text| m.width(text)))
    }

    /// The path field's **caret**, in characters.
    pub fn files_path_caret(&self) -> usize {
        self.files_path_field.caret()
    }

    /// The path field's **selection**, as two character indices in order.
    pub fn files_path_selection(&self) -> Option<(usize, usize)> {
        self.files_path_field.selection()
    }

    /// The path field's **selected text**.
    pub fn files_path_selected_text(&self) -> Option<String> {
        self.files_path_field.selected_text()
    }

    /// Extends the path field's selection while the left button is held.
    pub(crate) fn files_path_pointer_drag(&mut self, x: f32) -> bool {
        let Some(anchor) = self.files_path_anchor else {
            return false;
        };
        let Some(side) = self.files_path_edit else {
            return false;
        };
        let Some((window, origin)) = self.files_path_window(side) else {
            return false;
        };
        let m = self.measurer();
        let caret = window.caret_at_x(x, origin, &|text| m.width(text));
        self.files_path_field.select_range(anchor, caret);
        true
    }

    /// Whether a path field of the Files page has the keyboard.
    pub fn files_path_editing(&self) -> Option<crate::transfer_queue::PaneSide> {
        self.files_path_edit
    }

    /// What the focused path field holds.
    pub fn files_path_field_text(&self) -> &str {
        self.files_path_field.value()
    }

    /// A key while a path field has the keyboard: the field's own editing
    /// keys, `Enter` to go there and `Esc` to give the keyboard back.
    pub(crate) fn files_path_press(
        &mut self,
        side: crate::transfer_queue::PaneSide,
        key: Key,
    ) -> bool {
        if let Some(chord) = field_chord(key) {
            let note =
                apply_field_chord(&mut self.files_path_field, chord, self.clipboard.as_mut());
            if let Some(note) = note.note {
                self.note = note;
            }
            self.request_redraw();
            return true;
        }
        if key.code == KeyCode::Tab && !key.ctrl && !key.alt {
            self.path_complete(crate::path_box::PathPlacement::Page(side));
            return true;
        }
        if self.sidebar_key_is("sftp.path_menu_key", &key) {
            self.files_open_path_menu(side);
            return true;
        }
        match field_key(key) {
            Some(crate::field::FieldKey::Submit) => {
                let path = self.files_path_field.value().trim().to_string();
                if path.is_empty() {
                    self.note = tr!("status.path-empty");
                    return true;
                }
                self.files_path_edit = None;
                match side {
                    crate::transfer_queue::PaneSide::Local => {
                        // The path is read by the worker (CODE-A-9): the check
                        // for a folder is the worker's own `read_dir`, never a
                        // `is_dir` on the event loop.
                        self.files_read_local(std::path::PathBuf::from(&path));
                    }
                    crate::transfer_queue::PaneSide::Remote => {
                        // The folder a person reads is the **server's** own path:
                        // `~` is the home the server names `.`.
                        let typed = self.files_path_field.value().to_string();
                        let path = crate::sftp_pane::remote_path_of(&path);
                        // The text is kept until the server has answered: a
                        // refused path comes back with the wrong part
                        // selected (see `files_path_settle`).
                        self.files_path_pending_typed = Some(typed);
                        if let Some(pane) = self.sftp.as_mut() {
                            pane.open_typed(&path);
                        }
                    }
                }
            }
            Some(crate::field::FieldKey::Cancel) => {
                self.files_path_edit = None;
                if let Some(pane) = self.sftp.as_mut() {
                    pane.clear_path_error();
                }
            }
            Some(key) => {
                // Typing again forgets the refusal.
                if let Some(pane) = self.sftp.as_mut() {
                    pane.clear_path_error();
                }
                crate::modal::apply_to_field(&mut self.files_path_field, key);
            }
            None => {}
        }
        self.request_redraw();
        true
    }

    /// A button of the **Files page**'s toolbar.
    ///
    /// The buttons answer by the **same** keys the panel's buttons answered
    /// by, so an action is one action and not two.
    pub(crate) fn files_page_tool(
        &mut self,
        side: crate::transfer_queue::PaneSide,
        tool: chrome::FilesPageTool,
    ) {
        if let Some(tab) = self.files.as_mut() {
            tab.focus = side;
            tab.region = crate::transfer_queue::FilesRegion::Toolbar;
            // The **focused** button is the one in the pane's **row** — and the
            // row is the toolbar's own list, not the whole command set.
            tab.button = chrome::files_pane_toolbar(side)
                .iter()
                .position(|candidate| *candidate == tool)
                .unwrap_or(0);
        }
        // The **More** button opens the menu and does nothing else.
        if tool == chrome::FilesPageTool::More {
            self.files_open_more_menu(side);
            return;
        }
        self.files_page_tool_run(tool);
        // Every operation re-reads the listings, so the panes
        // show what is there and not what was there.
        if matches!(
            tool,
            chrome::FilesPageTool::NewFolder
                | chrome::FilesPageTool::Move
                | chrome::FilesPageTool::Sync
                | chrome::FilesPageTool::Copy
        ) {
            self.files_refresh_after_transfer();
        }
    }

    /// Opens the pane's **More** menu — the commands of the pane that do not
    /// fit in its row of icons.
    ///
    /// The menu opens **under the button** that opened it, and its rows are
    /// the pane's own commands ✓ — so a command that moved out of the row is
    /// still the same command with the same answer.
    pub(crate) fn files_open_more_menu(&mut self, side: crate::transfer_queue::PaneSide) {
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        tab.focus = side;
        tab.region = crate::transfer_queue::FilesRegion::Toolbar;
        let rows = match side {
            crate::transfer_queue::PaneSide::Local => crate::context_menu::Rows::FilesMoreLocal,
            crate::transfer_queue::PaneSide::Remote => crate::context_menu::Rows::FilesMoreRemote,
        };
        // The menu opens at the **button's** own place — the button's band, so
        // the menu hangs under the control that opened it whether the pointer
        // or the keyboard opened it.
        let at = self
            .hits
            .as_ref()
            .and_then(|map| {
                map.files_hits.iter().find(|spot| {
                    matches!(
                        spot.hit,
                        chrome::Hit::FilesTool(_, chrome::FilesPageTool::More)
                    )
                })
            })
            .map(|spot| (spot.band.x, spot.band.y + spot.band.h))
            .unwrap_or((0.0, 0.0));
        self.menu_bar = None;
        self.context = Some(chrome::ContextMenuState::with_rows(at, rows));
        self.request_redraw();
    }

    pub(crate) fn files_page_tool_run(&mut self, tool: chrome::FilesPageTool) {
        match tool {
            chrome::FilesPageTool::Up => self.files_go_up(),
            chrome::FilesPageTool::Refresh => self.files_refresh(),
            // The page's **own** download and upload: the page's remote
            // pane's selection and the page's remote folder, and not the
            // SFTP **side tab**'s browser's.
            chrome::FilesPageTool::Download => self.files_download_with_picker(),
            chrome::FilesPageTool::Upload => self.files_upload_with_picker(),
            chrome::FilesPageTool::UploadFolder => self.files_upload_folder_with_picker(),
            chrome::FilesPageTool::NewFolder => self.files_new_folder(),
            chrome::FilesPageTool::Rename => self.files_rename(),
            chrome::FilesPageTool::Copy => self.files_copy(),
            chrome::FilesPageTool::Move => self.files_move(),
            chrome::FilesPageTool::Sync => self.files_sync(),
            chrome::FilesPageTool::Compare => self.files_compare(),
            chrome::FilesPageTool::Properties => {
                self.files_button(crate::transfer_queue::PROPERTIES);
            }
            chrome::FilesPageTool::Permissions => {
                self.files_button(crate::transfer_queue::PERMISSIONS);
            }
            chrome::FilesPageTool::Edit => {
                self.files_button(crate::transfer_queue::EDIT);
            }
            // **Delete** is the entry's own action: the Files page had **no**
            // delete at all, so a file could not be removed from it — the
            // *Delete* key only reached the **remote** side, and the
            // **local** pane had no door at all.
            chrome::FilesPageTool::Delete => self.files_delete(),
            // The **More** button opens the menu that holds the pane's
            // commands that do not fit in the row. The window opens it — the
            // button's own path — so the menu is not a command of its own.
            chrome::FilesPageTool::More => {}
        }
    }

    /// The **parent** of the pane the keyboard is in.
    pub(crate) fn files_go_up(&mut self) {
        let side = self.files_focus_side();
        if side == crate::transfer_queue::PaneSide::Remote {
            self.sftp_go_up();
            return;
        }
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        let Some(parent) = tab.local_path.parent().map(|parent| parent.to_path_buf()) else {
            self.note = tr!("status.top-of-tree");
            return;
        };
        self.files_read_local(parent);
    }

    /// Shows or hides the **hidden entries** of the pane the keyboard is in.
    ///
    /// The model's own `toggle_hidden`: the entries whose
    /// name starts with a dot are drawn **faded** when they are shown, and
    /// they are not shown at all when they are not.
    pub fn files_toggle_hidden(&mut self) {
        let side = self.files_focus_side();
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        tab.pane_mut(side).toggle_hidden();
        self.request_redraw();
    }

    /// Asks for the **filter** of the pane the keyboard is in.
    ///
    /// The panel is the window's own question (the new folder's panel is the
    /// same shape): the text the listing is narrowed by, and *Cancel* is
    /// always there.
    pub fn files_filter(&mut self) {
        let side = self.files_focus_side();
        let current = self
            .files
            .as_ref()
            .map(|tab| tab.pane(side).filter().to_string())
            .unwrap_or_default();
        self.open_file_ops(crate::file_ops_dialog::FileOp::Filter {
            local: side == crate::transfer_queue::PaneSide::Local,
            current,
        });
    }

    /// **Sorts** the listing of the pane the keyboard is in.
    ///
    /// The **key** cycles the **column and the direction**: the three columns
    /// of the page's heading, each of them rising and then falling, and then
    /// the name again. The click on a heading sorts by the column under the
    /// pointer; the key has no pointer, so it walks the columns in the order
    /// they are drawn.
    ///
    /// The **arrangement** is remembered: the order the person chose is the
    /// order the next start has. And the new order is **said** — the notice
    /// is a node of the a11y tree, so a screen reader reads what the listing
    /// is sorted by.
    pub fn files_sort(&mut self) {
        let side = self.files_focus_side();
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        let pane = tab.pane_mut(side);
        let current = (pane.sort_column(), pane.is_descending());
        let next = if pane.is_sorted() {
            let at = SORT_STATES
                .iter()
                .position(|state| *state == current)
                .map_or(0, |at| (at + 1) % SORT_STATES.len());
            SORT_STATES[at]
        } else {
            // Nobody has chosen a sort yet: the first press chooses the
            // **rising** name, and a listing that comes out backwards the
            // first time it is touched is a listing nobody trusts.
            SORT_STATES[0]
        };
        pane.set_sort_state(next.0, next.1);
        let column = sort_column_word(next.0);
        let direction = if next.1 {
            emuterra_session::tr!("transfer-queue.sort-descending")
        } else {
            emuterra_session::tr!("transfer-queue.sort-ascending")
        };
        let text = emuterra_session::tr!(
            "transfer-queue.sorted-by",
            "column" => &column,
            "direction" => &direction
        );
        // The **arrangement** is remembered.
        self.remember_sftp_state();
        self.raise_notice(crate::notice::NoticeKind::Fact, text);
    }

    /// A click on a **column header** sorts that pane.
    ///
    /// The click is answered by the **layout**: the header row is a band and
    /// every column is a band inside it, so the column under the pointer is
    /// the one that is sorted. The same column again **reverses** the order
    /// — the model's own rule, and not a second one here.
    ///
    /// The answer is `true` when the click was on a header: a click that was
    /// not is somebody else's, and the page must not swallow it.
    pub fn files_click_column_header(&mut self, x: f32, y: f32) -> bool {
        let Some(layout) = self.files_page_layout() else {
            return false;
        };
        let mut hit: Option<(crate::transfer_queue::PaneSide, usize)> = None;
        for (side, area, columns) in [
            (
                crate::transfer_queue::PaneSide::Local,
                layout.local,
                &layout.local_columns,
            ),
            (
                crate::transfer_queue::PaneSide::Remote,
                layout.remote,
                &layout.remote_columns,
            ),
        ] {
            let header = chrome::Band::at(area.x, area.y, area.w, columns.header.h);
            if x < header.x || x >= header.x + header.w || y < header.y || y >= header.y + header.h
            {
                continue;
            }
            let count = columns.columns.len();
            let edge = 3.0 * self.chrome.scale;
            for (index, column) in columns.columns.iter().enumerate() {
                let band = chrome::Band::at(area.x + column.x, header.y, column.w, header.h);
                if x >= band.x && x < band.x + band.w {
                    // Near a separator the press is the drag's.
                    if (index + 1 < count && x >= band.x + band.w - edge)
                        || (index > 0 && x < band.x + edge)
                    {
                        return false;
                    }
                    hit = Some((side, index));
                    break;
                }
            }
            if hit.is_some() {
                break;
            }
        }
        let Some((side, index)) = hit else {
            return false;
        };
        let Some(tab) = self.files.as_mut() else {
            return false;
        };
        let cols = match side {
            crate::transfer_queue::PaneSide::Local => &tab.local_cols,
            crate::transfer_queue::PaneSide::Remote => &tab.remote_cols,
        };
        let column = crate::transfer_queue::files_sort_column(cols, index);
        tab.pane_mut(side).sort_by(column);
        // The **arrangement** is remembered: the order the person chose is
        // the order the next start has.
        self.remember_sftp_state();
        self.request_redraw();
        true
    }

    /// The widths the page **drew**, remembered for the next start.
    ///
    /// Only the columns that have a width of their own are remembered: the
    /// **Name** column takes what the other two leave of the pane, and a
    /// remembered width for it would be a width that does not fit.
    fn files_remember_column_widths(&mut self, layout: &chrome::FilesPageLayout) {
        let widths = |columns: &crate::widgets::ListView| -> Vec<u32> {
            let mut widths = vec![0u32];
            widths.extend(
                columns
                    .columns
                    .iter()
                    .skip(1)
                    .map(|band| band.w.round().max(0.0) as u32),
            );
            widths
        };
        let local = widths(&layout.local_columns);
        let remote = widths(&layout.remote_columns);
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        if tab.local_widths == local && tab.remote_widths == remote {
            return;
        }
        tab.local_widths = local;
        tab.remote_widths = remote;
        // The file is written when the arrangement **changes** and not on
        // every frame: a file written per frame is a file written for ever.
        self.remember_sftp_state();
    }

    /// Reads the focused pane's folder **again**.
    pub(crate) fn files_refresh(&mut self) {
        // **Both** panes: the toolbar's refresh is the page's, and it
        // used to re-read only the pane the keyboard was in — so a file removed on
        // the server by another connection stayed in the remote listing after a
        // refresh made with the local pane focused.
        if let Some(path) = self.files.as_ref().map(|tab| tab.local_path.clone()) {
            self.files_read_local(path);
        }
        if self.files.as_ref().is_some_and(|tab| tab.remote_available) {
            self.sftp_refresh();
        }
    }

    /// Reads the local pane's folder and shows what is in it.
    ///
    /// The **same folder read again** keeps the rows that are still in it
    /// chosen — a transfer landed a file in it, and the person was choosing a
    /// row when it happened. A **different folder** is a new listing.
    ///
    /// The folder is read on the **local-files worker** (CODE-A-9): the pane
    /// says it is loading and the answer arrives in `drain_local_files`. Each
    /// ask gets a request id, and an answer whose id is not the current one is
    /// for a folder the person already left and is dropped.
    pub fn files_read_local(&mut self, path: std::path::PathBuf) {
        match self.files.as_mut() {
            Some(tab) => {
                let same_folder = tab.local_path == path;
                tab.local_path = path.clone();
                tab.local_state = crate::file_pane::ListingState::Loading;
                tab.local_listing_since = Some(std::time::Instant::now());
                tab.local_listing_same = same_folder;
                tab.local_stale = false;
            }
            None => return,
        };
        match self.local_files.list(path.clone()) {
            Some(request) => {
                if let Some(tab) = self.files.as_mut() {
                    tab.local_request = request;
                }
            }
            None => {
                if let Some(tab) = self.files.as_mut() {
                    tab.local_state = crate::file_pane::ListingState::Failed;
                    tab.local_listing_since = None;
                }
                self.note = tr!("status.folder-read-failed-why", "path" => &path.display().to_string(), "why" => "the file worker is gone");
            }
        }
    }

    /// Moves the **cursor** of the pane the keyboard is in.
    ///
    /// The **focused region** and not the pane's own focus: the keyboard walks
    /// between the two panes with `Tab`, and the cursor follows the region it
    /// is in.
    pub(crate) fn files_move_cursor(&mut self, delta: i64) {
        let side = match self.files_region() {
            crate::transfer_queue::FilesRegion::Local => crate::transfer_queue::PaneSide::Local,
            crate::transfer_queue::FilesRegion::Remote => crate::transfer_queue::PaneSide::Remote,
            crate::transfer_queue::FilesRegion::Queue => {
                // The **queue's** cursor is the **chosen** row: the row the
                // queue's own buttons act on.
                self.files_move_chosen(delta);
                return;
            }
            crate::transfer_queue::FilesRegion::Toolbar
            | crate::transfer_queue::FilesRegion::QueueButtons => return,
        };
        if let Some(tab) = self.files.as_mut() {
            tab.focus = side;
            tab.pane_mut(side).move_cursor(delta);
        }
    }

    /// Puts the **chosen** row of the queue at its first or last row.
    pub(crate) fn files_chosen_edge(&mut self, first: bool) {
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        let rows = tab.queue.rows();
        if rows.is_empty() {
            return;
        }
        let index = if first { 0 } else { rows.len() - 1 };
        tab.chosen = Some(rows[index].id);
    }

    /// Moves the **chosen** row of the queue.
    pub(crate) fn files_move_chosen(&mut self, delta: i64) {
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        let rows = tab.queue.rows();
        if rows.is_empty() {
            return;
        }
        let index = tab
            .chosen
            .and_then(|id| rows.iter().position(|row| row.id == id))
            .unwrap_or(0);
        let next = (index as i64 + delta).rem_euclid(rows.len() as i64) as usize;
        tab.chosen = Some(rows[next].id);
    }

    /// Puts the cursor of the pane the keyboard is in at its **first** or
    /// **last** row.
    pub(crate) fn files_cursor_edge(&mut self, first: bool) {
        let side = match self.files_region() {
            crate::transfer_queue::FilesRegion::Local => crate::transfer_queue::PaneSide::Local,
            crate::transfer_queue::FilesRegion::Remote => crate::transfer_queue::PaneSide::Remote,
            crate::transfer_queue::FilesRegion::Queue => {
                self.files_chosen_edge(first);
                return;
            }
            crate::transfer_queue::FilesRegion::Toolbar
            | crate::transfer_queue::FilesRegion::QueueButtons => return,
        };
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        let count = tab.pane(side).rows().len() as i64;
        if count == 0 {
            return;
        }
        let delta = if first { -(count - 1) } else { count - 1 };
        tab.pane_mut(side).move_cursor(delta);
    }

    /// `F6` in the Files tab: the selection **moved** to the other pane.
    ///
    /// A move is a copy and a delete, and the delete is a decision the
    /// program's own file-operation panels make — so the button says that
    /// instead of moving a file behind the person's back.
    pub fn files_move(&mut self) {
        if self.files_move_across() {
            return;
        }
        // A move on the side the keyboard is in: the entry under the cursor goes
        // to another folder or another name — local with `std::fs` (a copy and a
        // delete across devices), remote with SFTP's `rename`. (Moving a
        // selection to the *other* pane is a transfer's job: *Upload* and
        // *Download* copy, and the delete is a decision of the delete panel.)
        let side = self.files_focus_side();
        let (local, directory, current) = if side == crate::transfer_queue::PaneSide::Remote {
            let Some((current, _)) = self.files_remote_cursor() else {
                self.note = tr!("file-ops.no-entry");
                return;
            };
            let Some(directory) = self.files_remote_directory() else {
                self.note = tr!("file-ops.no-remote");
                return;
            };
            (false, directory, current)
        } else {
            let Some(tab) = self.files.as_ref() else {
                return;
            };
            let Some(row) = tab.local.cursor() else {
                self.note = tr!("file-ops.no-entry");
                return;
            };
            (
                true,
                tab.local_path.to_string_lossy().into_owned(),
                row.entry.name.clone(),
            )
        };
        self.file_ops_from_sftp = false;
        self.open_file_ops(crate::file_ops_dialog::FileOp::Move {
            local,
            directory,
            current,
        });
    }

    /// Carries a **move** out: local on the spot, remote through the worker.
    pub(crate) fn files_do_move(
        &mut self,
        local: bool,
        directory: &str,
        current: &str,
        answer: &str,
    ) {
        let target = match crate::file_ops_dialog::move_target(local, directory, current, answer) {
            Ok(target) => target,
            Err(reason) => {
                self.note = reason.to_string();
                return;
            }
        };
        if local {
            // The move runs on the **local-files worker** (CODE-A-9): across
            // devices it copies the whole folder, and the window must keep
            // drawing meanwhile. The answer arrives in `drain_local_files`.
            let from = std::path::Path::new(directory).join(current);
            self.close_file_ops();
            if !self
                .local_files
                .move_path(from, std::path::PathBuf::from(&target))
            {
                self.note = tr!("status.move-failed", "why" => "the file worker is gone");
            }
        } else {
            let old_path = crate::file_ops_dialog::join_remote(directory, current);
            let owner = self.file_ops_owner.clone();
            self.close_file_ops();
            self.ask_worker(owner.as_ref(), |worker| worker.rename(&old_path, &target));
        }
    }

    /// Uses another file system for the local moves (a test's slow one).
    pub fn with_local_fs(mut self, fs: std::sync::Arc<dyn crate::local_files::LocalFs>) -> Self {
        self.local_files.set_fs(fs);
        self
    }

    /// Takes the answers of the local-files worker and puts them on the
    /// screen: the note, the listing read again after a move, and the pane's
    /// rows or failure after a listing.
    pub fn drain_local_files(&mut self) -> bool {
        let mut changed = false;
        while let Some(event) = self.local_files.drain() {
            match event {
                crate::local_files::LocalEvent::Moved { to, result } => {
                    changed = true;
                    match result {
                        Ok(()) => {
                            self.note = tr!("status.moved", "to" => &to);
                            if let Some(path) =
                                self.files.as_ref().map(|tab| tab.local_path.clone())
                            {
                                self.files_read_local(path);
                            }
                        }
                        Err(why) => {
                            self.note = tr!("status.move-failed", "why" => &why);
                        }
                    }
                }
                crate::local_files::LocalEvent::Removed { failures } => {
                    changed = true;
                    let why = failures
                        .iter()
                        .map(|(path, why)| format!("{}: {why}", path.display()))
                        .collect::<Vec<_>>()
                        .join("; ");
                    if !failures.is_empty() {
                        self.note = tr!("file-ops.local-delete-failed", "why" => &why);
                    }
                    // Read again whatever happened: part of a folder may be gone.
                    if let Some(path) = self.files.as_ref().map(|tab| tab.local_path.clone()) {
                        self.files_read_local(path);
                    }
                }
                crate::local_files::LocalEvent::OriginalsRemoved { left } => {
                    changed = true;
                    self.say_originals(&left);
                    if let Some(path) = self.files.as_ref().map(|tab| tab.local_path.clone()) {
                        self.files_read_local(path);
                    }
                }
                crate::local_files::LocalEvent::Renamed {
                    directory,
                    current,
                    to,
                    name,
                    result,
                } => {
                    changed = true;
                    match result {
                        Ok(()) => {
                            self.note = tr!("status.renamed", "to" => &to);
                            if let Some(path) =
                                self.files.as_ref().map(|tab| tab.local_path.clone())
                            {
                                self.files_read_local(path);
                            }
                        }
                        Err(crate::local_files::RenameFault::AlreadyExists) => {
                            self.note = tr!("file-ops.rename.exists", "name" => &name);
                            self.reopen_local_rename(&directory, &current);
                        }
                        Err(crate::local_files::RenameFault::Failed(why)) => {
                            self.note = tr!("status.rename-failed", "why" => &why);
                            self.reopen_local_rename(&directory, &current);
                        }
                    }
                }
                crate::local_files::LocalEvent::Listed {
                    request,
                    path,
                    result,
                } => {
                    // An answer for a folder the person already left is
                    // dropped: its request id is no longer the pane's.
                    let current = self
                        .files
                        .as_ref()
                        .is_some_and(|tab| tab.local_request == request);
                    if !current {
                        continue;
                    }
                    let same_folder = self
                        .files
                        .as_ref()
                        .is_some_and(|tab| tab.local_listing_same);
                    changed = true;
                    match result {
                        Ok(entries) => {
                            if let Some(tab) = self.files.as_mut() {
                                if same_folder {
                                    tab.local.relist(entries);
                                } else {
                                    tab.local.set_entries(entries);
                                }
                                tab.local_state = crate::file_pane::ListingState::Ready;
                                tab.local_listing_since = None;
                                tab.local_stale = false;
                            }
                        }
                        Err(why) => {
                            if let Some(tab) = self.files.as_mut() {
                                tab.local.set_entries(Vec::new());
                                tab.local_state = crate::file_pane::ListingState::Failed;
                                tab.local_listing_since = None;
                            }
                            self.note = tr!("status.folder-read-failed-why", "path" => &path.display().to_string(), "why" => &why);
                        }
                    }
                }
            }
        }
        if changed {
            self.request_redraw();
        }
        changed
    }

    /// Reopens the **local rename panel** after a refusal the worker found —
    /// the name was taken since the listing — unless another panel is up.
    fn reopen_local_rename(&mut self, directory: &str, current: &str) {
        if self.file_ops_is_open() || self.modal.is_some() {
            return;
        }
        let existing = self
            .files
            .as_ref()
            .filter(|tab| tab.local_path.to_string_lossy() == directory)
            .map(|tab| {
                tab.local
                    .rows()
                    .iter()
                    .map(|row| row.entry.name.clone())
                    .collect()
            })
            .unwrap_or_default();
        self.file_ops_from_sftp = false;
        self.open_file_ops(crate::file_ops_dialog::FileOp::Rename {
            local: true,
            directory: directory.to_string(),
            current: current.to_string(),
            existing,
        });
    }

    /// Carries a **local** rename out on the **local-files worker** (CODE-A-9):
    /// the existence check and this machine's `rename` both run there, and the
    /// answer arrives in `drain_local_files`.
    ///
    /// The **name** is already judged by the caller — the panel's own rules
    /// and the catalogue's sentences — so this is the operation and not the
    /// judgement. The remote side is the server's `RENAME` and this side is
    /// `std::fs::rename`: two operations, one set of rules. The panel closes
    /// while the rename runs and is reopened with the refusal when the worker
    /// says the name is taken.
    pub(crate) fn files_do_rename(&mut self, directory: &str, current: &str, name: &str) {
        let from = std::path::Path::new(directory).join(current);
        let to = std::path::Path::new(directory).join(name);
        self.close_file_ops();
        if !self.local_files.rename(from, to, name.to_string()) {
            self.note = tr!("status.rename-failed", "why" => "the file worker is gone");
        }
    }

    /// The **engine's id** of the queue's chosen row.
    ///
    /// `None` when nothing is chosen, and when the row is still the window's
    /// own plan (`PLANNED_ID_BASE` and up): the engine has no task to pause
    /// yet, and a request for an id it never issued would be a request into
    /// the void.
    pub(crate) fn files_chosen_id(&self, selected: Option<usize>) -> Option<u64> {
        let id = self.files.as_ref()?.chosen_transfer(selected)?.id;
        (id < crate::transfer_queue::PLANNED_ID_BASE).then_some(id)
    }
}
impl TerminalApp {
    /// The index of the queue's **chosen** row — the one the buttons act on.
    ///
    /// The page's **own** row: the panel is gone, and the
    /// queue's chosen row is the page's.
    pub(crate) fn files_selected(&self) -> Option<usize> {
        let tab = self.files.as_ref()?;
        match tab.chosen {
            Some(id) => tab.queue.rows().iter().position(|row| row.id == id),
            // Nothing is chosen yet: the **first** row is the one the buttons
            // act on — the panel's list always had a row under its cursor, and
            // a queue whose buttons did nothing until a row was picked was a
            // queue a person could not use.
            None => (!tab.queue.rows().is_empty()).then_some(0),
        }
    }

    /// The Files tab's own **keys** — the copy and the move.
    ///
    /// Before the panel's own keys, for the reason the quick-connect row is
    /// first: while the tab has the keyboard, nothing else may have it — and a
    /// `F5` that reached the shell would be a `F5` the person pressed in a
    /// file browser and the shell answered.
    pub(crate) fn files_press(&mut self, key: Key) -> bool {
        if !self.files_page_is_shown() {
            return false;
        }
        // A **panel** over the page has the keyboard: the panel's own keys come
        // first, and the page's regions are behind it. The page is a tab and a
        // panel is a floating thing — and the floating thing is what the
        // person is looking at.
        if self.modal.is_some() {
            return false;
        }
        // An open drop-down or column menu owns the keys.
        if self.sftp_float.is_some() {
            return self.sftp_float_key(&key);
        }
        // A **path field** that has the keyboard owns every key.
        if let Some(side) = self.files_path_edit {
            return self.files_path_press(side, key);
        }
        // The path box's drop-down, from the keyboard (`sftp.path_menu_key`).
        if self.sidebar_key_is("sftp.path_menu_key", &key) {
            let side = self.files_focus_side();
            self.files_open_path_menu(side);
            return true;
        }
        // The **selection**: `Ctrl+A` selects every row of the pane the
        // keyboard is in, and `Ctrl+I` inverts it.
        if self
            .files_select_all_key
            .as_ref()
            .is_some_and(|binding| binding.matches(&key))
        {
            self.files_select_all();
            return true;
        }
        if self
            .files_invert_key
            .as_ref()
            .is_some_and(|binding| binding.matches(&key))
        {
            self.files_invert_selection();
            return true;
        }
        if self
            .files_copy_key
            .as_ref()
            .is_some_and(|binding| binding.matches(&key))
        {
            self.files_copy();
            return true;
        }
        if self
            .files_move_key
            .as_ref()
            .is_some_and(|binding| binding.matches(&key))
        {
            self.files_move();
            return true;
        }
        // The **queue's** keys. `Ctrl+Q` is the window's quit chord, so the
        // queue takes `Alt+Q`; `Delete` in the queue stops the chosen
        // transfer and never deletes a file.
        if key.alt && !key.ctrl && key.code == KeyCode::Char('q') {
            if let Some(tab) = self.files.as_mut() {
                tab.region = crate::transfer_queue::FilesRegion::Queue;
            }
            return true;
        }
        if key.code == KeyCode::Delete
            && self.files_region() == crate::transfer_queue::FilesRegion::Queue
        {
            self.files_button(crate::transfer_queue::CANCEL);
            return true;
        }
        // `Space` and `Enter` on the chosen transfer pause it or, when it is
        // paused, resume it. A row that asks a question keeps `Enter` for its
        // answer, and a row that can do neither leaves the key to the shell.
        if matches!(key.code, KeyCode::Char(' ') | KeyCode::Enter)
            && !key.ctrl
            && !key.alt
            && self.files_region() == crate::transfer_queue::FilesRegion::Queue
            && self.files_chosen_question().is_none()
        {
            if let Some(action) = self.files_queue_toggle_key() {
                self.files_button(action);
                return true;
            }
        }
        // The **copy and the paste**: `Ctrl+C` and `Ctrl+V` in the
        // **files** context.
        //
        // They are checked **here**, before the panel's own keys and long
        // before the shell could see them: the terminal's `Ctrl+C` is the
        // child's SIGINT, and a pane that owns the keyboard must not hand
        // that key to the shell behind it.
        if self
            .files_copy_selection_key
            .as_ref()
            .is_some_and(|binding| binding.matches(&key))
        {
            self.files_copy_selection();
            return true;
        }
        if self
            .files_paste_key
            .as_ref()
            .is_some_and(|binding| binding.matches(&key))
        {
            self.files_paste();
            return true;
        }
        // The **refresh**: `sftp.refresh_key` (`Ctrl+R`) re-reads **both**
        // panes of the page — the same answer the toolbar's *Refresh* button
        // gives.
        if self
            .files_refresh_key
            .as_ref()
            .is_some_and(|binding| binding.matches(&key))
        {
            self.files_refresh();
            return true;
        }
        // The **file operations**: the rename, the new folder and the
        // delete.
        if self
            .files_rename_key
            .as_ref()
            .is_some_and(|binding| binding.matches(&key))
        {
            self.files_rename();
            return true;
        }
        if self
            .files_new_folder_key
            .as_ref()
            .is_some_and(|binding| binding.matches(&key))
        {
            self.files_new_folder();
            return true;
        }
        if self
            .files_delete_key
            .as_ref()
            .is_some_and(|binding| binding.matches(&key))
        {
            self.files_delete();
            return true;
        }
        // The **sync panel**: `sftp.sync_key` — the plan is shown before
        // anything is written.
        if self
            .files_sync_key
            .as_ref()
            .is_some_and(|binding| binding.matches(&key))
        {
            self.files_sync();
            return true;
        }
        // The **hidden entries**: `sftp.hidden_key` shows or
        // hides the entries whose name starts with a dot, in the pane the
        // keyboard is in. The key was bound and dead — the model's
        // `toggle_hidden` had no reader.
        if self
            .files_hidden_key
            .as_ref()
            .is_some_and(|binding| binding.matches(&key))
        {
            self.files_toggle_hidden();
            return true;
        }
        // The **filter**: `sftp.filter_key` asks for the text
        // the listing is narrowed by. The key was bound and dead — the
        // model's `set_filter` had no reader.
        if self
            .files_filter_key
            .as_ref()
            .is_some_and(|binding| binding.matches(&key))
        {
            self.files_filter();
            return true;
        }
        // The **sorting**: the column headings had no keyboard door — the
        // click sorted the pane and the sort was remembered, and the headings
        // were reachable with the mouse only. The key cycles the column and
        // the direction of the pane the keyboard is in.
        if self
            .files
            .as_ref()
            .and_then(|tab| tab.sort_key)
            .is_some_and(|binding| binding.matches(&key))
        {
            self.files_sort();
            return true;
        }
        // The **Commander** keys of the page (Files redesign, part 7): F7 new
        // folder, F8 delete, Insert/Space select, and type to jump.
        if self.files_commander_press(key) {
            return true;
        }
        // The **page's own** navigation: the focused region takes the keys
        // it needs, and **every other key reaches the terminal behind it** —
        // the page is a **tab**, not a keyboard trap.
        //
        // ## Only the keys the region **uses**
        //
        // A page that swallows a key it does not use is a **dead** key — it
        // neither moved nor reached the shell, which rule 2 does not allow
        //
        // So each region takes **its own** keys and lets the rest through:
        // the panes and the queue take the cursor's keys, the two button
        // regions take the arrows and `Enter`, and `Enter` in the local pane
        // and in the queue is the **shell's** newline.
        use crate::transfer_queue::FilesRegion;
        let region = self.files_region();
        let plain = !key.ctrl && !key.alt;
        match region {
            FilesRegion::Local | FilesRegion::Remote | FilesRegion::Queue => match key.code {
                emuterra_termcore::KeyCode::Up if plain => {
                    self.files_move_cursor(-1);
                    return true;
                }
                emuterra_termcore::KeyCode::Down if plain => {
                    self.files_move_cursor(1);
                    return true;
                }
                emuterra_termcore::KeyCode::Home if plain => {
                    self.files_cursor_edge(true);
                    return true;
                }
                emuterra_termcore::KeyCode::End if plain => {
                    self.files_cursor_edge(false);
                    return true;
                }
                // The **chosen row's question**: the
                // answers are in the row, and `Left`/`Right` move between
                // them and `Enter` presses the focused one. The keys are the
                // region's **only** when the chosen row asks — a row with no
                // question takes no key, and the shell keeps them.
                emuterra_termcore::KeyCode::Left
                    if plain && self.files_chosen_question().is_some() =>
                {
                    self.files_move_answer(-1);
                    return true;
                }
                emuterra_termcore::KeyCode::Right
                    if plain && self.files_chosen_question().is_some() =>
                {
                    self.files_move_answer(1);
                    return true;
                }
                emuterra_termcore::KeyCode::Enter
                    if plain && self.files_chosen_question().is_some() =>
                {
                    self.files_press_answer();
                    return true;
                }
                _ => {}
            },
            FilesRegion::Toolbar | FilesRegion::QueueButtons => match key.code {
                emuterra_termcore::KeyCode::Left if plain => {
                    self.files_move_button(-1);
                    return true;
                }
                emuterra_termcore::KeyCode::Right if plain => {
                    self.files_move_button(1);
                    return true;
                }
                _ => {}
            },
        }
        // `Enter` is the **remote pane's** open, the toolbar's press and the
        // queue's buttons' press — and in the other two regions it is the
        // shell's newline.
        if plain
            && key.code == emuterra_termcore::KeyCode::Enter
            && matches!(
                region,
                FilesRegion::Remote | FilesRegion::Toolbar | FilesRegion::QueueButtons
            )
        {
            self.files_press_enter();
            return true;
        }
        // `Tab` walks the page's regions and `Shift+Tab` walks them
        // backwards — the same walk the panel's `Tab` did between its lists
        // and its buttons.
        //
        // **`Shift+Tab` is its own code.** The window's own key translation
        // turns `Tab` with `Shift` held into [`emuterra_termcore::KeyCode::BackTab`]
        // (the encoder writes `CSI Z` for it), so a `Tab` with `shift` set
        // never arrives: the walk backwards is the **`BackTab`** arm.
        match key.code {
            emuterra_termcore::KeyCode::Tab if plain => {
                self.files_focus_next(key.shift);
                return true;
            }
            emuterra_termcore::KeyCode::BackTab if plain => {
                self.files_focus_next(true);
                return true;
            }
            _ => {}
        }
        false
    }

    /// The Commander scheme's keys that sit beside the configured ones: `F7`
    /// makes a folder and `F8` deletes (beside `sftp.new_folder_key` and
    /// `sftp.delete_key`), `Insert` and `Space` select, and letters jump to the
    /// entry they begin. Only in a pane; the confirm before a delete is the
    /// delete's own.
    pub(crate) fn files_commander_press(&mut self, key: Key) -> bool {
        use crate::transfer_queue::FilesRegion;
        use emuterra_termcore::KeyCode;
        let region = self.files_region();
        let in_pane = matches!(region, FilesRegion::Local | FilesRegion::Remote);
        let plain = !key.ctrl && !key.alt;
        // A letter is the page's (type-to-jump) only once the person has
        // **engaged** a pane with the keyboard or the pointer; before that a
        // letter reaches the terminal behind the page.
        match key.code {
            KeyCode::Up
            | KeyCode::Down
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::PageUp
            | KeyCode::PageDown
            | KeyCode::Tab => self.files_engaged = true,
            KeyCode::Escape => self.files_engaged = false,
            _ => {}
        }
        match key.code {
            KeyCode::F(2) if key.shift && !key.ctrl && !key.alt => {
                if self.files.as_ref().is_some_and(|tab| tab.remote_available) {
                    self.files_compare();
                }
                true
            }
            KeyCode::Escape if plain && self.files_compare_clear() => true,
            KeyCode::F(4) if plain && !key.shift && in_pane => {
                self.files_edit();
                true
            }
            KeyCode::Enter if key.alt && !key.ctrl && !key.shift && in_pane => {
                self.files_properties();
                true
            }
            _ if self
                .files_page_new_folder_key
                .as_ref()
                .is_some_and(|b| b.matches(&key)) =>
            {
                self.files_new_folder();
                true
            }
            _ if self
                .files_page_delete_key
                .as_ref()
                .is_some_and(|b| b.matches(&key)) =>
            {
                self.files_delete();
                true
            }
            _ if in_pane
                && self
                    .files_select_next_key
                    .as_ref()
                    .is_some_and(|b| b.matches(&key)) =>
            {
                self.files_toggle_and_advance();
                true
            }
            KeyCode::Char(' ')
                if plain
                    && in_pane
                    && self.files_engaged
                    && !self.type_ahead.is_active(std::time::Instant::now()) =>
            {
                self.files_toggle_and_advance();
                true
            }
            KeyCode::Char(c) if plain && in_pane && self.files_engaged && !c.is_control() => {
                let prefix = self
                    .type_ahead
                    .push(c, std::time::Instant::now())
                    .to_string();
                let side = self.files_focus_side();
                if let Some(tab) = self.files.as_mut() {
                    tab.pane_mut(side).jump_to_prefix(&prefix);
                }
                self.request_redraw();
                true
            }
            _ => false,
        }
    }

    /// *Compare* (Shift+F2): marks, in both panes, what differs between the two
    /// folders by name, size and modified time. Esc clears the marks.
    pub(crate) fn files_compare(&mut self) {
        if let Some(tab) = self.files.as_mut() {
            tab.compare_panes();
        }
        self.request_redraw();
    }

    /// Clears the *Compare* marks; `false` when there were none.
    pub(crate) fn files_compare_clear(&mut self) -> bool {
        let had = self
            .files
            .as_mut()
            .is_some_and(|tab| tab.compare.take().is_some());
        if had {
            self.request_redraw();
        }
        had
    }

    /// `Insert`: selects the row under the cursor and moves down.
    fn files_toggle_and_advance(&mut self) {
        let side = self.files_focus_side();
        if let Some(tab) = self.files.as_mut() {
            tab.pane_mut(side).toggle_selection_and_advance();
        }
        self.request_redraw();
    }

    /// The button `Space`/`Enter` presses for the chosen transfer: *Pause*
    /// while it is active, *Resume* while it is paused, and nothing otherwise.
    pub(crate) fn files_queue_toggle_key(&self) -> Option<&'static str> {
        let tab = self.files.as_ref()?;
        let row = tab
            .queue
            .rows()
            .iter()
            .find(|row| Some(row.id) == tab.chosen)?;
        if row.state == crate::transfer_queue::QueueState::Paused {
            Some(crate::transfer_queue::RESUME)
        } else if row.state.is_active() {
            Some(crate::transfer_queue::PAUSE)
        } else {
            None
        }
    }

    /// The question of the **chosen** row, if it asks one.
    pub(crate) fn files_chosen_question(&self) -> Option<crate::transfer_queue::RowQuestion> {
        let tab = self.files.as_ref()?;
        let id = tab.chosen?;
        tab.question_of(id).cloned()
    }

    /// Moves the focused **answer** of the chosen row's question.
    pub(crate) fn files_move_answer(&mut self, delta: i64) {
        let Some(question) = self.files_chosen_question() else {
            return;
        };
        let count = question.answers.len() as i64;
        if count == 0 {
            return;
        }
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        let next = (tab.answer_index as i64 + delta).rem_euclid(count);
        tab.answer_index = next as usize;
    }

    /// Presses the focused **answer** of the chosen row's question.
    pub(crate) fn files_press_answer(&mut self) {
        let Some(question) = self.files_chosen_question() else {
            return;
        };
        let Some(answer) = question
            .answers
            .get(self.files_tab().map(|tab| tab.answer_index).unwrap_or(0))
            .copied()
        else {
            return;
        };
        self.files_answer_question(question.id, answer);
    }

    /// Which **region** of the page has the keyboard.
    pub(crate) fn files_region(&self) -> crate::transfer_queue::FilesRegion {
        self.files
            .as_ref()
            .map(|tab| tab.region)
            .unwrap_or(crate::transfer_queue::FilesRegion::Local)
    }

    /// The keyboard walks to the page's **next** region.
    pub(crate) fn files_focus_next(&mut self, back: bool) {
        let mut next = self.files_region().step(back);
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        // A hidden dock has no regions to walk: skip them.
        let dock_hidden = tab.queue.rows().is_empty() && tab.offer.is_empty();
        while dock_hidden
            && matches!(
                next,
                crate::transfer_queue::FilesRegion::Queue
                    | crate::transfer_queue::FilesRegion::QueueButtons
            )
        {
            next = next.step(back);
        }
        tab.region = next;
        // The **button** index belongs to the region it was in, and a region
        // that has buttons starts on its first one.
        tab.button = 0;
        // The **queue**'s region brings its chosen row with it: the row the
        // queue's buttons act on is the row the keyboard is on.
        if next == crate::transfer_queue::FilesRegion::Queue {
            self.files_move_chosen(0);
        }
    }

    /// Moves the focused **button** of the focused region.
    pub(crate) fn files_move_button(&mut self, delta: i64) {
        let count = match self.files_region() {
            crate::transfer_queue::FilesRegion::Toolbar => chrome::FILES_PAGE_TOOLS.len(),
            crate::transfer_queue::FilesRegion::QueueButtons => chrome::FILES_QUEUE_BUTTONS.len(),
            _ => return,
        } as i64;
        if count == 0 {
            return;
        }
        let Some(tab) = self.files.as_mut() else {
            return;
        };
        let next = (tab.button as i64 + delta).rem_euclid(count);
        tab.button = next as usize;
    }

    /// `Enter` in the focused region.
    ///
    /// In a **button** region it presses the button; in the **remote pane** it
    /// opens the row under the cursor, the way a double click does. The
    /// **local** pane's row has no activation of its own — the panel's local
    /// list had none either — and the **queue**'s rows are chosen with the
    /// cursor.
    pub(crate) fn files_press_enter(&mut self) {
        let region = self.files_region();
        let button = self.files.as_ref().map(|tab| tab.button).unwrap_or(0);
        match region {
            crate::transfer_queue::FilesRegion::Toolbar => {
                let Some(tool) = chrome::FILES_PAGE_TOOLS.get(button).copied() else {
                    return;
                };
                let side = self.files_focus_side();
                self.files_page_tool(side, tool);
            }
            crate::transfer_queue::FilesRegion::QueueButtons => {
                let Some(key) = chrome::FILES_QUEUE_BUTTONS.get(button).copied() else {
                    return;
                };
                self.files_button(key);
            }
            crate::transfer_queue::FilesRegion::Remote => {
                let index = self
                    .files
                    .as_ref()
                    .and_then(|tab| tab.remote.cursor_pos())
                    .unwrap_or(0);
                self.files_double_click(index);
            }
            crate::transfer_queue::FilesRegion::Local
            | crate::transfer_queue::FilesRegion::Queue => {}
        }
    }

    /// A button of the Files tab was pressed.
    ///
    /// The **key** is the promise and the label is the drawing, so the button
    /// answers by its key — the same answer for a click and for the keyboard.
    pub fn files_button(&mut self, key: &str) -> bool {
        // A button that would do nothing says so and does nothing.
        if matches!(
            key,
            crate::transfer_queue::PAUSE
                | crate::transfer_queue::RESUME
                | crate::transfer_queue::CANCEL
                | crate::transfer_queue::CANCEL_ALL
        ) && !self
            .files
            .as_ref()
            .is_some_and(|tab| tab.queue_button_enabled(key))
        {
            // The trash with nothing to stop keeps its older answer below.
            if key != crate::transfer_queue::CANCEL_ALL {
                self.note = tr!("transfer-queue.nothing-to-do");
                return true;
            }
        }
        match key {
            crate::transfer_queue::SPEED => {
                self.files_open_queue_menu(crate::path_box::FloatOwner::QueueSpeed);
                true
            }
            crate::transfer_queue::WHEN_DONE => {
                self.files_open_queue_menu(crate::path_box::FloatOwner::QueueWhenDone);
                true
            }
            crate::transfer_queue::PAUSE_ALL => {
                self.files_pause_all(true);
                true
            }
            crate::transfer_queue::RESUME_ALL => {
                self.files_pause_all(false);
                true
            }
            crate::transfer_queue::MOVE_UP | crate::transfer_queue::MOVE_DOWN => {
                let up = key == crate::transfer_queue::MOVE_UP;
                let selected = self.files_selected();
                let waiting = self
                    .files
                    .as_ref()
                    .and_then(|tab| tab.chosen_transfer(selected))
                    .is_some_and(|row| row.state == crate::transfer_queue::QueueState::Queued);
                if !waiting {
                    self.note = tr!("transfer-queue.move-only-waiting");
                    return true;
                }
                let id = self.files_chosen_id(selected);
                let request = if up {
                    crate::queue_worker::QueueRequest::MoveUp
                } else {
                    crate::queue_worker::QueueRequest::MoveDown
                };
                self.queue_worker_ask(id, request);
                self.refresh_files_panel();
                true
            }
            crate::transfer_queue::COPY => {
                self.files_copy();
                true
            }
            crate::transfer_queue::MOVE => {
                self.files_move();
                true
            }
            crate::transfer_queue::PAUSE => {
                // The row changes **now** (the panel's own answer) and the
                // **engine** is asked too: its next snapshot is the row's
                // truth, and a plan that has no task yet — a session with no
                // remote side — keeps the panel's answer.
                let selected = self.files_selected();
                let id = self.files_chosen_id(selected);
                let note = self
                    .files
                    .as_mut()
                    .map(|tab| tab.pause_chosen(selected))
                    .unwrap_or_else(|| tr!("transfer-queue.no-transfer-chosen"));
                self.note = note;
                self.queue_worker_ask(id, crate::queue_worker::QueueRequest::Pause);
                self.refresh_files_panel();
                true
            }
            crate::transfer_queue::RESUME => {
                let offer = self
                    .files
                    .as_ref()
                    .and_then(|tab| tab.selected_resume_offer())
                    .cloned();
                if let Some(task) = offer {
                    self.begin_journal_action(task, true);
                    self.refresh_files_panel();
                    return true;
                }
                let selected = self.files_selected();
                let id = self.files_chosen_id(selected);
                let note = self
                    .files
                    .as_mut()
                    .map(|tab| tab.resume_chosen(selected))
                    .unwrap_or_else(|| tr!("transfer-queue.no-transfer-chosen"));
                self.note = note;
                self.queue_worker_ask(id, crate::queue_worker::QueueRequest::Resume);
                self.refresh_files_panel();
                true
            }
            crate::transfer_queue::CANCEL => {
                let offer = self
                    .files
                    .as_ref()
                    .and_then(|tab| tab.selected_resume_offer())
                    .cloned();
                if let Some(task) = offer {
                    self.begin_journal_action(task, false);
                    self.refresh_files_panel();
                    return true;
                }
                // Cancel is destructive, so it acts on a row the person chose and
                // never on "the first one": with none chosen it says so.
                let chosen = self.files.as_ref().and_then(|tab| tab.chosen);
                let selected = chosen.and_then(|id| {
                    self.files
                        .as_ref()
                        .and_then(|tab| tab.queue.rows().iter().position(|row| row.id == id))
                });
                if selected.is_none() {
                    self.note = tr!("transfer-queue.no-transfer-chosen");
                    return true;
                }
                let finished = self
                    .files
                    .as_ref()
                    .and_then(|tab| tab.chosen_transfer(selected))
                    .is_some_and(|row| {
                        matches!(
                            row.state,
                            crate::transfer_queue::QueueState::Done
                                | crate::transfer_queue::QueueState::Failed
                                | crate::transfer_queue::QueueState::Cancelled
                        )
                    });
                let id = self.files_chosen_id(selected);
                let note = self
                    .files
                    .as_mut()
                    .map(|tab| tab.cancel_chosen(selected))
                    .unwrap_or_else(|| tr!("transfer-queue.no-transfer-chosen"));
                self.note = note;
                if !finished {
                    self.queue_worker_ask(id, crate::queue_worker::QueueRequest::Cancel);
                }
                self.refresh_files_panel();
                true
            }
            crate::transfer_queue::CANCEL_ALL => {
                let (done, note) = self
                    .files
                    .as_mut()
                    .map(|tab| tab.cancel_all())
                    .unwrap_or((false, tr!("transfer-queue.no-queue")));
                // With no queue to stop, the trash clears what nobody can
                // resume: the offered tasks of hosts that are gone.
                let stale = if done {
                    Vec::new()
                } else {
                    self.offers_of_unknown_hosts()
                };
                if !stale.is_empty() {
                    let forgotten = self.forget_journal_tasks(&stale);
                    self.note = tr!("files.offer-forgotten", "count" => &forgotten.to_string());
                    self.refresh_files_panel();
                    return true;
                }
                self.note = if done {
                    // The **engines'** queues are stopped too — every host's
                    // worker, not one window engine: the rows would be a
                    // wish otherwise, and the bytes would keep moving.
                    for entry in self.queue_workers.iter() {
                        entry.worker.send(crate::queue_worker::QueueRequest::Stop);
                    }
                    note
                } else {
                    tr!("status.cancel-nothing-yet", "note" => &note.to_string())
                };
                self.refresh_files_panel();
                true
            }
            crate::transfer_queue::PROPERTIES => {
                self.files_properties();
                true
            }
            crate::transfer_queue::PERMISSIONS => {
                self.files_permissions();
                true
            }
            crate::transfer_queue::SYNC => {
                self.files_sync();
                true
            }
            crate::transfer_queue::EDIT => {
                self.files_edit();
                true
            }
            crate::transfer_queue::CLOSE => {
                self.close_modal();
                true
            }
            _ => false,
        }
    }
}

/// The plan of a row drag between the panes: what the release queues and
/// what the preview says.
struct FilesDragPlan {
    /// Upload or download.
    direction: emuterra_core::transfer::Direction,
    /// The folder the files land in.
    folder: String,
    /// The destination when it is a folder row, not the pane's own folder.
    into: Option<crate::transfer_queue::Destination>,
    /// The transfers.
    transfers: Vec<crate::transfer_queue::PlannedTransfer>,
    /// The names refused, and why.
    refusals: Vec<String>,
}
