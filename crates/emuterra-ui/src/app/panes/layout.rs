use super::*;

/// Watches **one file** for another writer (`emt bookmark add`, `import`, an editor): its
/// modification time and length, looked at every [`Self::EVERY`]. The first look is the
/// baseline and reports nothing; a file that appears or disappears is a change.
#[derive(Debug, Default)]
pub struct FileChangeWatch {
    pub(crate) stamp: Option<Option<(std::time::SystemTime, u64)>>,
    pub(crate) last_check: Option<std::time::Instant>,
}
impl FileChangeWatch {
    /// How often the file is looked at.
    pub const EVERY: std::time::Duration = std::time::Duration::from_millis(700);

    /// Whether `path` changed since the last look that was made.
    pub fn poll(&mut self, now: std::time::Instant, path: &std::path::Path) -> bool {
        if self
            .last_check
            .is_some_and(|at| now.duration_since(at) < Self::EVERY)
        {
            return false;
        }
        self.last_check = Some(now);
        let stamp = std::fs::metadata(path)
            .ok()
            .and_then(|m| m.modified().ok().map(|t| (t, m.len())));
        let changed = self.stamp.is_some_and(|before| before != stamp);
        self.stamp = Some(stamp);
        changed
    }
}

/// Watches `settings.toml` for **another writer** (`emt config set`, an editor) and says
/// which live-capable keys changed in the file since it was last read.
///
/// What the window holds as its settings may differ from the file on purpose (`--profile`
/// is applied in memory), so the watch compares the file with **the file as it was last
/// read**, never with the window's own image: only a key someone changed in the file is
/// applied, and the window's own writes (the Settings page) change nothing here.
#[derive(Debug, Default)]
pub struct SettingsFileWatch {
    pub(crate) mtime: Option<std::time::SystemTime>,
    pub(crate) last_check: Option<std::time::Instant>,
    pub(crate) last_file: Option<emuterra_session::Settings>,
}
impl SettingsFileWatch {
    /// How often the file's time is looked at.
    pub const EVERY: std::time::Duration = std::time::Duration::from_millis(700);

    /// Whether a change of `key` in the file is applied to the running window.
    ///
    /// Every schema key is, through the one write path the Settings page takes
    /// (`after_settings_write`), except the ones that are read only at start
    /// (`defaults::APPLIES_AFTER_RESTART`): those wait for the next start, and
    /// `emt config set` says so when it writes them.
    pub fn is_watched(key: &str) -> bool {
        emuterra_session::defaults::applies(key) != emuterra_session::defaults::Applies::Restart
    }

    /// Looks at `path` at `now`: the changed live keys with their new text, or nothing.
    pub fn poll(
        &mut self,
        now: std::time::Instant,
        path: &std::path::Path,
    ) -> Vec<(&'static str, String)> {
        if self
            .last_check
            .is_some_and(|at| now.duration_since(at) < Self::EVERY)
        {
            return Vec::new();
        }
        self.last_check = Some(now);
        let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        if mtime == self.mtime && self.last_file.is_some() {
            return Vec::new();
        }
        self.mtime = mtime;
        let Ok(file) = emuterra_session::Settings::load(path) else {
            return Vec::new();
        };
        let mut changed = Vec::new();
        if let Some(before) = &self.last_file {
            for spec in emuterra_session::defaults::SPECS {
                let key = spec.key;
                if !Self::is_watched(key) || before.get(key) == file.get(key) {
                    continue;
                }
                // A key taken out of the file (`config reset`) is back at its default.
                let text = match file.get(key) {
                    Some(toml::Value::String(s)) => s.clone(),
                    Some(toml::Value::Array(items)) => items
                        .iter()
                        .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string))
                        .collect::<Vec<_>>()
                        .join(","),
                    Some(other) => other.to_string(),
                    None => spec.default.to_string(),
                };
                changed.push((key, text));
            }
        }
        self.last_file = Some(file);
        changed
    }
}

/// The size a **restored** pane is born with.
///
/// The window's **own** size is not known when the layout is restored — the
/// restore happens before the window exists — and the real size is applied to
/// the pane on the first frame, exactly as it is for every other pane. So this
/// is only the size the pane starts at, and it is the same `80x24` the
/// window's own first session is opened at.
pub(crate) const RESTORED_PANE_COLS: u16 = 80;

/// The rows of a restored pane — see [`RESTORED_PANE_COLS`].
pub(crate) const RESTORED_PANE_ROWS: u16 = 24;

/// What a restore did.
///
/// The report is what the caller — and the test — asks about: how many tabs
/// and panes came back, how many hosts were asked to connect by themselves,
/// and what the status strip says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestoreReport {
    /// The tabs that came back.
    pub tabs: usize,
    /// The panes that came back.
    pub panes: usize,
    /// The hosts that were asked to connect by themselves.
    pub connected: usize,
    /// What the status strip says — empty when there was nothing to say.
    pub note: String,
}

/// Where a pane came from, asked of the **session** it holds.
///
/// A **remote** session came from a host — and the title is the host's name,
/// the same name the tab shows, which is an alias and **never** a password. A
/// **local** session came from the shell, and the shell is the **configured**
/// one: the pane does not name a program here, because the program a local pane
/// runs is the window's own `local_shell`.
pub(crate) fn origin_of(session: &Session, title: &str) -> emuterra_session::layout::PaneOrigin {
    if session.is_remote() {
        emuterra_session::layout::PaneOrigin::host(title)
    } else {
        emuterra_session::layout::PaneOrigin::Local { program: None }
    }
}

/// The text a pane is **showing**, as one string.
///
/// The **viewport** and not the grid: a `wait_for` matches what a person can
/// see, and the grid holds the scrollback too — text the pane is not showing
/// is not what a macro waited for. The same rule the copy path follows
/// (`emuterra_termcore::Grid::viewport_row_text`).
pub(crate) fn screen_text_of(pane: &Pane) -> String {
    let grid = pane.session.terminal().grid();
    let mut out = String::new();
    for row in 0..grid.rows() {
        if row > 0 {
            out.push('\n');
        }
        out.push_str(&grid.viewport_row_text(row));
    }
    out
}
impl TerminalApp {
    /// How far the pane's view is scrolled back from the live bottom, in lines.
    ///
    /// The number the synchronised scrolling carries: the **distance from the
    /// bottom**, not the row the view starts at, because two panes rarely have the
    /// same history and "ten lines back from the live edge" is a place both of them
    /// can be at.
    pub fn pane_viewport_top(&self, index: usize) -> usize {
        self.panes
            .get(index)
            .map(|pane| pane.session.terminal().viewport_top())
            .unwrap_or(0)
    }

    /// Puts the pane's view `lines_back` lines back from the live bottom.
    ///
    /// Through the grid's own [`emuterra_termcore::Grid::scroll_by`], and not
    /// through a setter this window does not have: the grid owns `viewport_top`,
    /// and its clamp (`0..=scrollback_len()`) is the clamp the rule wants.
    pub(crate) fn set_pane_viewport_top(&mut self, index: usize, lines_back: usize) -> bool {
        let Some(pane) = self.panes.get_mut(index) else {
            return false;
        };
        let current = pane.session.terminal().viewport_top();
        let delta = lines_back as i64 - current as i64;
        pane.session.terminal_mut().scroll_by(delta)
    }

    /// Starts the synchronised scrolling: the focused pane is the source, every
    /// other pane follows it, and every pane that had detached comes back.
    ///
    /// The panes are put **where the source stands** as they join, because a
    /// broadcast over three panes that show three different places is a broadcast
    /// of nothing: the point of the synchronisation is that the panes are at the
    /// same place before the first scroll.
    pub(crate) fn start_scroll_sync(&mut self) {
        self.scroll_source = self.active_pane_index();
        self.scroll_sync.rejoin_all();
        self.scroll_sync.set_followers(self.scroll_followers());
        if let Some(source) = self.scroll_source {
            self.apply_scroll_sync(source);
        }
    }

    /// Carries the source's scroll to the panes that follow.
    ///
    /// The **model** answers which panes move and how far; this is the part that
    /// moves them. The two are apart on purpose: the rule is a pure module with a
    /// test for every clause of it, and this is the window's hands.
    pub(crate) fn apply_scroll_sync(&mut self, source: usize) {
        let lines_back = self.pane_viewport_top(source);
        // The histories are read **now**, not when the broadcast was turned on: a
        // pane's program keeps printing while the person reads, and the clamp is
        // against the history the pane has *now*.
        self.scroll_sync.set_followers(self.scroll_followers());
        let targets = self.scroll_sync.on_source_scroll(lines_back);
        for (pane, back) in targets {
            self.set_pane_viewport_top(pane, back);
        }
    }

    /// The person moved a pane's view by hand.
    ///
    /// The source's scroll is carried to the panes that follow; a pane that is
    /// **not** the source and that the person scrolls by hand **leaves** the
    /// synchronisation, and the status strip says so.
    ///
    /// With the broadcast **off** nothing happens at all: the panes scroll on
    /// their own, and the broadcast's reach does not outlive the broadcast.
    pub(crate) fn sync_manual_scroll(&mut self, pane: usize) {
        if !self.broadcast {
            return;
        }
        let Some(source) = self.scroll_source else {
            return;
        };
        if pane == source {
            self.apply_scroll_sync(source);
            return;
        }
        if self.scroll_sync.on_manual_scroll(pane) {
            let title = self
                .panes
                .get(pane)
                .map(|p| p.tab.title.clone())
                .unwrap_or_default();
            self.note = crate::scroll_sync::detached_note(&title);
        }
    }

    /// Which panes a write of `bytes` would reach **right now**.
    ///
    /// The list [`Self::apply`] actually walks, asked as a question — so "the bar says
    /// three panes and `Ctrl+C` reaches one" are the same two calls a test makes, and a
    /// routing rule that changed could not leave the bar's number behind.
    pub fn write_targets_for(&self, bytes: &[u8]) -> Vec<usize> {
        // **`None` first, and it is the Home tab.** There is no pane to type into there,
        // and `unwrap_or(0)` would answer "pane 0" — which exists the moment one tab is
        // open, and is a session the person cannot see. `tests/panes.rs::
        // keystrokes_on_the_home_tab_reach_no_shell` caught that, and it is the same
        // failure the tab/pane split was about: an index that means something else.
        let Some(focused) = self.active_pane_index() else {
            return Vec::new();
        };
        // A page owns the keyboard while it is shown. What the page does not
        // take is **dropped**, never typed into the session hidden behind it.
        if self.grid_hidden_by_page() {
            return Vec::new();
        }
        // A tab behind the one being looked at is in the set only because a person put it
        // there — by opening it (all tabs start selected) or by the right-click menu — and
        // a split tab contributes every one of its panes. **Tiles send to their own
        // panes**: a tile is the tab's focused pane, so MultiExec reaches exactly the
        // tiles on the screen.
        //
        // `broadcast_targets` adds the **focused pane** when the selection does not
        // hold it: typing in an excluded tile reaches that tile and the included
        // ones (the measured rule), never only the other tabs.
        let panes = if self.in_tiles() {
            self.tile_target_panes()
        } else {
            self.broadcast_target_panes()
        };
        let multi_exec = self.multi_exec();
        broadcast_targets(
            &panes,
            self.panes.len(),
            focused,
            self.broadcast && (multi_exec || broadcasts(bytes, self.broadcast_enter_only)),
            is_interrupt(bytes) && !multi_exec,
        )
    }
}
impl TerminalApp {
    // ── The layout file ──
    //
    // The window's half of the layout: what the file holds, **when** it is
    // written, and what comes back at the start.
    //
    // The **file** itself is `emuterra-session`'s (`layout.rs`), and the window owns
    // no file of its own: the path and the settings are resolved by `main.rs` and
    // handed over, and the file is written through a **sink** the caller gives the
    // window.

    /// Hands the window the layout file's facts.
    pub fn with_layout(mut self, config: crate::layout::LayoutConfig) -> Self {
        self.layout_debounce = crate::layout::Debounce::new(config.debounce_ms);
        self.layout_config = config;
        self
    }

    /// Hands the window the **sink** the layout file is written through.
    pub fn with_layout_sink(mut self, sink: crate::layout::LayoutSink) -> Self {
        self.layout_sink = Some(sink);
        self
    }

    /// The layout file's facts, as the window has them.
    pub fn layout_config(&self) -> &crate::layout::LayoutConfig {
        &self.layout_config
    }

    /// The window's layout, as the file's model.
    ///
    /// ## What is in the file
    ///
    /// The **tabs**, each with its **tree** and the **leaf** that has the
    /// focus — and, in every leaf, **where the pane came from**. Nothing else:
    /// no password, no passphrase, no host key, no working directory and no
    /// scrollback, because [`PaneOrigin`] has no field that could hold one.
    pub fn layout_snapshot(&self) -> crate::layout::LayoutFile {
        let tabs: Vec<crate::layout::TabLayout> = self
            .tabs
            .iter()
            .filter_map(|tab| {
                let tree = crate::layout::node_to_layout(&tab.tree, |id| {
                    let index = self.pane_index_of(id)?;
                    let pane = self.panes.get(index)?;
                    Some(crate::layout::LeafFacts {
                        title: pane.tab.title.clone(),
                        origin: pane.origin.clone(),
                    })
                })?;
                let focused = tab
                    .tree
                    .leaves()
                    .iter()
                    .position(|leaf| *leaf == tab.focused)
                    .unwrap_or(0);
                Some(crate::layout::TabLayout {
                    focused,
                    tree,
                    custom_title: tab.custom_title.clone(),
                    color: tab.color.clone(),
                })
            })
            .collect();
        crate::layout::LayoutFile::new(vec![crate::layout::WindowLayout { tabs }])
    }
}
impl TerminalApp {
    /// Writes the file if a write is due — and whether it wrote.
    ///
    /// Called from [`TerminalApp::tick`], which is the window's per-frame
    /// work: the deadline is noticed on a frame, and a window that is killed
    /// before the deadline has the **previous** file, which is whole.
    pub fn tick_layout(&mut self) -> bool {
        if !self.layout_debounce.take() {
            return false;
        }
        self.write_layout()
    }

    /// Re-reads the tree when another writer (`emt bookmark add`, `import`) changed
    /// `bookmarks.toml` — the same effect as *Ctrl+Shift+R*, without the key.
    pub(crate) fn tick_bookmarks_file(&mut self) -> bool {
        let Some(path) = self.host_source.as_ref().map(|s| s.bookmarks.clone()) else {
            return false;
        };
        if !self.bookmarks_watch.poll(std::time::Instant::now(), &path) {
            return false;
        }
        self.refresh_tree();
        self.refresh_bookmarks_damage();
        true
    }

    /// Applies the live keys another writer changed in `settings.toml` (`emt config set
    /// ui.theme …` against a running window) through the very path the Settings page takes.
    pub(crate) fn tick_settings_file(&mut self) {
        let Some(path) = self.settings_path.clone() else {
            return;
        };
        let changed = self.settings_watch.poll(std::time::Instant::now(), &path);
        if changed.is_empty() {
            return;
        }
        let mut keys: Vec<&str> = Vec::new();
        for (key, value) in &changed {
            if self.settings.set(key, value).is_ok() {
                keys.push(key);
            }
        }
        if !keys.is_empty() {
            self.after_settings_write(&keys);
        }
    }

    /// Writes the window's size and place **while it runs**, once it has stood still.
    ///
    /// The geometry used to be written only by a clean close, so a window that was killed
    /// or crashed came back at the default size although its layout (debounced) did survive.
    pub(crate) fn tick_geometry(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let Some(geometry) = window.geometry() else {
            return;
        };
        if self
            .geometry_watch
            .observe(std::time::Instant::now(), geometry)
        {
            if let Err(error) = window.save_geometry() {
                tracing::warn!("the window geometry could not be saved: {error}");
            }
        }
    }

    /// Writes the layout file **now**.
    ///
    /// The window's own exit calls this, and a `kill -9` does not — which is
    /// why the debounced write is the one that matters.
    pub fn write_layout(&mut self) -> bool {
        // The final write has been made: what is left of the window is the
        // wreck of a close, not the person's layout.
        if self.layout_frozen {
            return false;
        }
        let file = self.layout_snapshot();
        let outcome = match self.layout_sink.as_mut() {
            Some(sink) => sink(&file),
            None => return false,
        };
        match outcome {
            Ok(()) => true,
            Err(why) => {
                self.note = tr!("status.layout-not-written", "why" => &why.to_string());
                false
            }
        }
    }

    /// The last write of the layout, at the close, and no write after it.
    ///
    /// A window with **no** tab has nothing to say, and the file keeps what
    /// the last change wrote.
    pub(crate) fn write_layout_final(&mut self) {
        if self.layout_frozen {
            return;
        }
        if !self.tabs.is_empty() {
            self.write_layout();
        }
        self.layout_frozen = true;
    }

    /// Restores the layout at the start, if the setting says so.
    ///
    /// ## The three answers
    ///
    /// * **no file** — there is no layout, and that is not a fault;
    /// * **a file that does not parse** — it has been **set aside** by the
    ///   reader (`layout.toml.bad-<timestamp>`), the bytes are still there and
    ///   the status strip says where they went;
    /// * **a file** — it is restored, and the hosts in it come back as
    ///   placeholders unless `general.restore_connect` says otherwise.
    pub fn restore_layout_at_start(&mut self) -> RestoreReport {
        if !self.layout_config.restore_on_start {
            return RestoreReport::default();
        }
        // `general.start_tab = empty` means the window starts with **nothing**
        // restored — and the file is left where it is, so the next start can
        // restore it.
        if self.layout_config.start_tab == crate::layout::StartTab::Empty {
            return RestoreReport::default();
        }
        let Some(path) = self.layout_config.path.clone() else {
            return RestoreReport::default();
        };
        match emuterra_session::layout::load(&path) {
            Ok(None) => RestoreReport::default(),
            Ok(Some(file)) => self.restore_layout(&file, self.layout_config.restore_connect),
            Err(fault) => {
                let note = match &fault {
                    emuterra_session::layout::LayoutError::Parse { path, .. } => tr!(
                        "status.layout-set-aside",
                        "path" => &path.display().to_string()
                    ),
                    other => tr!(
                        "status.layout-not-readable",
                        "why" => &other.to_string()
                    ),
                };
                self.note = note.clone();
                RestoreReport {
                    note,
                    ..RestoreReport::default()
                }
            }
        }
    }

    /// Restores a layout into the window.
    ///
    /// ## What comes back
    ///
    /// * a **local** pane runs the **configured** shell — the same
    ///   `local_shell` the window's own first pane runs — and **not** the
    ///   program the file names;
    /// * a **host** pane comes back as a **placeholder** and says so, and it
    ///   connects by itself only when `general.restore_connect` says
    ///   `connect`.
    pub fn restore_layout(
        &mut self,
        file: &crate::layout::LayoutFile,
        mode: crate::layout::RestoreConnect,
    ) -> RestoreReport {
        let Some(window) = file.windows.first() else {
            return RestoreReport::default();
        };
        let mut report = RestoreReport::default();
        let mut panes: Vec<Pane> = Vec::new();
        let mut tabs: Vec<Tab> = Vec::new();
        for tab in &window.tabs {
            let mut leaves = Vec::new();
            let tree = crate::layout::layout_to_node(&tab.tree, &mut self.pane_ids, &mut leaves);
            let focused = crate::layout::focused_leaf(&tree, tab.focused)
                .or_else(|| tree.leaves().first().copied());
            for (id, facts) in &leaves {
                let (session, button) = self.session_for_restored(facts);
                panes.push(Pane::new(
                    *id,
                    session,
                    facts.title.clone(),
                    None,
                    facts.origin.clone(),
                ));
                // A restored host pane has the same drawn button a failed or an
                // ended pane has: a click on it connects.
                if let Some(pane) = panes.last_mut() {
                    pane.retry_button = button;
                }
                // A **host** pane that is not connected says so, and the tab
                // strip's dot is the place that says it.
                if facts.origin.is_host() {
                    if let Some(pane) = panes.last_mut() {
                        pane.tab.connected = false;
                    }
                }
                report.panes += 1;
            }
            let Some(focused) = focused else {
                continue;
            };
            tabs.push(Tab {
                id: self.tab_ids.allocate(),
                tree,
                focused,
                attention: false,
                custom_title: tab.custom_title.clone(),
                color: tab.color.clone(),
            });
            report.tabs += 1;
        }
        if panes.is_empty() {
            return report;
        }
        // The restored panes **replace** the window's own first pane: the
        // window was given a local shell so that it has something to show, and
        // the layout is what the person asked for.
        self.panes = panes;
        self.tabs = tabs;
        // Every restored tab is **selected** for the broadcast — they are all of the
        // window's tabs, which is the default — and the strip starts at the first one;
        // the active tab is scrolled into view below.
        self.broadcast_tabs = (0..self.tabs.len()).collect();
        self.tab_scroll = 0;
        // Which tab shows after the restore (`general.start_tab`): the **Home**
        // tab, or the last tab that came back.
        let start_tab = match self.layout_config.start_tab {
            crate::layout::StartTab::Last => {
                crate::tabs::tab_of_session(self.home_tab(), self.tabs.len().saturating_sub(1))
            }
            crate::layout::StartTab::Browser | crate::layout::StartTab::Empty => 0,
        };
        self.note_active_tab(start_tab);
        self.scroll_active_tab_into_view();
        // The grids are not current any more: the panes are new.
        self.applied = Vec::new();
        // The hosts that connect **by themselves** — and only when the person
        // asked for it (`general.restore_connect = connect`).
        if mode == crate::layout::RestoreConnect::Connect {
            for index in 0..self.panes.len() {
                if self.is_placeholder(index) {
                    self.connect_placeholder(index);
                    report.connected += 1;
                }
            }
        }
        report
    }

    /// The session a restored pane gets.
    ///
    /// A **local** pane runs the **configured** shell: the file names what the
    /// pane *was*, and a hand-edited `layout.toml` must not be able to make
    /// the window run a program at every start.
    ///
    /// A **host** pane gets a **placeholder**: a pane that is there, says what
    /// it is, and waits to be asked.
    pub(crate) fn session_for_restored(
        &mut self,
        facts: &crate::layout::LeafFacts,
    ) -> (Session, Option<RetryButton>) {
        let session = match &facts.origin {
            emuterra_session::layout::PaneOrigin::Local { .. } => {
                match Session::spawn_with_plan(
                    &self.local_shell_plan,
                    RESTORED_PANE_COLS,
                    RESTORED_PANE_ROWS,
                    self.terminal_config.clone(),
                ) {
                    Ok(mut session) => {
                        session
                            .terminal_mut()
                            .set_output_scroll(self.scroll_on_output);
                        session
                    }
                    // A shell that does not start is a pane that is **not**
                    // connected — and the pane is still there, because a tab
                    // that lost its pane would be a hole in the layout.
                    Err(_) => Session::placeholder(RESTORED_PANE_COLS, RESTORED_PANE_ROWS),
                }
            }
            emuterra_session::layout::PaneOrigin::Host { name, .. } => {
                let sentence = emuterra_session::tr!("layout.placeholder", "host" => name.as_str());
                let mut session = Session::placeholder(RESTORED_PANE_COLS, RESTORED_PANE_ROWS);
                let button = Self::write_pane_button(
                    &mut session,
                    format!("\r\n  {sentence}"),
                    tr!("session.connect-button"),
                    PaneButtonStyle::of(&self.chrome, true),
                );
                return (session, button);
            }
        };
        (session, None)
    }
}
