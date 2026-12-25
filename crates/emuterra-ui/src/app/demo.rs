use super::*;

impl TerminalApp {
    /// A dropped SSH pane for the gallery, backed by the window's placeholder
    /// transport so the capture never opens a real or fictional network host.
    // developer's own: capture fixture
    pub(super) fn demo_dropped_ssh(&mut self) -> bool {
        if self
            .panes
            .last()
            .is_some_and(|pane| pane.reconnect.is_some())
        {
            return true;
        }
        self.add_pane(Session::placeholder(80, 24), "demo-host".to_string());
        let Some(index) = self.panes.len().checked_sub(1) else {
            return false;
        };
        if let Some(pane) = self.panes.get_mut(index) {
            pane.tab.kind = crate::chrome::SessionKind::Remote;
            pane.tab.connected = true;
            pane.origin = emuterra_session::layout::PaneOrigin::Host {
                name: "demo-host".to_string(),
                port: Some(22),
                user: Some("demo".to_string()),
            };
        }
        self.mark_session_stopped(index);
        true
    }

    /// The **quad with identities**: one tab, four panes, four different sessions
    /// — two hosts (one of them dropped), a local shell and a serial device.
    ///
    /// The **fake** part is the hosts and the device, exactly as
    /// [`Self::demo_ssh_tabs`]'s is: the sessions are the window's own local
    /// shells, so no network is touched and no device is opened. What the picture
    /// shows is the **shape** of the finding — four identical prompts that the
    /// headers now tell apart — and the tab's own title is left at `Local`, which
    /// is the point: the header names the session, never the tab.
    // developer's own: capture fixture
    pub(super) fn demo_pane_identity(&mut self) -> bool {
        if self.pane_count() < 4 && !self.split_into_four() {
            // The cut is made through the window's own door, and it applies the
            // window's size to the four new grids itself.
            return false;
        }
        let Some(tab) = self.active_session_tab() else {
            return false;
        };
        let leaves = self.tabs[tab].tree.leaves();
        if leaves.len() < 4 {
            return false;
        }
        let indexes: Vec<usize> = leaves
            .iter()
            .filter_map(|id| self.pane_index_of(*id))
            .collect();
        if indexes.len() < 4 {
            return false;
        }
        for (slot, index) in indexes.iter().enumerate() {
            let Some(pane) = self.panes.get_mut(*index) else {
                continue;
            };
            // The tab's title is the **same** for all four: the header must not
            // be reading it.
            pane.tab.title = "Local".to_string();
            match slot {
                0 => {
                    pane.tab.kind = chrome::SessionKind::Remote;
                    pane.tab.connected = true;
                    pane.origin = emuterra_session::layout::PaneOrigin::Host {
                        name: "web-1".to_string(),
                        port: Some(22),
                        user: Some("admin".to_string()),
                    };
                }
                1 => {
                    pane.tab.kind = chrome::SessionKind::Remote;
                    pane.tab.connected = false;
                    pane.origin = emuterra_session::layout::PaneOrigin::Host {
                        name: "db-1".to_string(),
                        port: Some(22),
                        user: Some("root".to_string()),
                    };
                }
                2 => {
                    pane.tab.kind = chrome::SessionKind::Local;
                    pane.tab.connected = true;
                    pane.origin = emuterra_session::layout::PaneOrigin::Local { program: None };
                }
                _ => {
                    pane.tab.kind = chrome::SessionKind::Serial;
                    pane.tab.connected = true;
                    pane.identity = Some("COM3".to_string());
                    pane.origin = emuterra_session::layout::PaneOrigin::Local { program: None };
                }
            }
        }
        self.focus_pane(indexes[0]);
        true
    }

    /// The window's own **SSH** tabs, over live sessions: the remote icon, the
    /// host's origin and the host's name.
    ///
    /// The **fake** part is the host: the session is the window's own local
    /// shell, so no network is touched and no host of anybody's is reached. What
    /// the picture shows is the **shape** of a typical window — four remote
    /// tabs in a MultiExec grid — which is what the capture is about.
    // developer's own: capture fixture
    pub(super) fn demo_ssh_tabs(&mut self, host: &str) {
        for index in 0..self.tabs.len() {
            let Some(pane) = self.panes.get_mut(index) else {
                continue;
            };
            pane.tab.kind = crate::chrome::SessionKind::Remote;
            pane.tab.connected = true;
            pane.tab.title = host.to_string();
            pane.origin = emuterra_session::layout::PaneOrigin::Host {
                name: host.to_string(),
                port: Some(22),
                user: Some("root".to_string()),
            };
        }
    }

    /// Clicks the toolbar's *MultiExec* button, through the window's own hit
    /// map — the door a person uses.
    ///
    /// Whether the click found the button: a capture that waits for a button
    /// that is not there yet must **not** claim the state is built.
    // developer's own: capture fixture
    pub(super) fn demo_click_the_multiexec_button(&mut self) -> bool {
        let map = self.hit_map();
        let Some(spot) = map.toolbar.iter().find(|spot| {
            matches!(
                spot.hit,
                crate::chrome::Hit::ToolbarButton(index)
                    if crate::chrome::toolbar_key(index) == Some("toolbar.multi-exec")
            )
        }) else {
            return false;
        };
        let at = (
            spot.band.x + spot.band.w * 0.5,
            spot.band.y + spot.band.h * 0.5,
        );
        self.window_click(at);
        self.multi_exec()
    }

    /// The **Files page**, with a row in its queue.
    ///
    /// The state goes through the window's **own** door: the page is opened
    /// by [`Self::open_files_tab`] and the queue's row is made by the page's
    /// own *Copy* — the same call a click makes.
    // developer's own: capture fixture
    pub(super) fn demo_files_page(&mut self) -> bool {
        if !self.files_page_is_shown() {
            self.open_files_tab();
            return false;
        }
        if self
            .files
            .as_ref()
            .map(|tab| !tab.queue.rows().is_empty())
            .unwrap_or(false)
        {
            return true;
        }
        {
            let Some(tab) = self.files.as_mut() else {
                return false;
            };
            tab.focus = crate::transfer_queue::PaneSide::Local;
            if !tab.local.rows().is_empty() {
                tab.local
                    .select_visible(0, crate::file_pane::SelectMode::Plain);
            }
        }
        self.files_copy();
        true
    }

    /// Two panes of **fictional** files, the way the Commander pictures need
    /// them: nothing of this machine is read or shown.
    // developer's own: capture fixture
    pub(super) fn demo_commander_panes(&mut self) -> bool {
        if !self.files_page_is_shown() {
            self.open_files_tab();
        }
        // The remote side is the capture's own fixed listing: no network, and
        // the window's refill from a session is switched off.
        self.demo_fixed_remote = true;
        let Some(tab) = self.files.as_mut() else {
            return false;
        };
        // The local pane is read once on its own after the tab opens: the
        // fixture is put back until its own rows are the ones showing.
        if tab.local_path == std::path::Path::new("/home/demo/projects")
            && tab
                .local
                .rows()
                .iter()
                .any(|row| row.entry.name == "deploy.sh")
        {
            return true;
        }
        let file = |name: &str, size: u64| {
            let mut entry = crate::file_pane::Entry::file(name).with_size(size);
            entry.modified = Some(1_781_704_920);
            entry
        };
        tab.remote_available = true;
        tab.remote_path = "/srv/releases".to_string();
        tab.remote_alias = Some("web-1".to_string());
        tab.remote_state = crate::file_pane::ListingState::Ready;
        tab.remote.set_entries(vec![
            file("app-1.4.2.tar.gz", 36_100_000),
            file("app-1.4.1.tar.gz", 35_900_000),
            file("changelog.md", 7_400),
            file("report.txt", 4_096),
        ]);
        tab.focus = crate::transfer_queue::PaneSide::Local;
        tab.local_path = std::path::PathBuf::from("/home/demo/projects");
        tab.local.set_entries(vec![
            file("report.txt", 2_048),
            file("notes-2026.txt", 18_300),
            file("backup-web-1.tar.gz", 482_000_000),
            file("deploy.sh", 1_240),
            file("diagram.png", 96_500),
        ]);
        tab.local
            .select_visible(0, crate::file_pane::SelectMode::Plain);
        tab.remote
            .select_visible(0, crate::file_pane::SelectMode::Plain);
        false
    }

    /// The **confirmation** of a copy: *F5* on a chosen file.
    // developer's own: capture fixture
    pub(super) fn demo_files_confirm(&mut self) -> bool {
        if !self.demo_commander_panes() {
            return false;
        }
        if self.modal_is_open() {
            return true;
        }
        self.files_copy();
        self.modal_is_open()
    }

    /// The **Commander page** with a running queue: a download, an upload, a
    /// waiting and a paused one, a batch and a finished one.
    // developer's own: capture fixture
    pub(super) fn demo_files_commander(&mut self) -> bool {
        use crate::transfer_queue::{QueueDetails, QueueRow, QueueState};
        if !self.demo_commander_panes() {
            return false;
        }
        let Some(tab) = self.files.as_mut() else {
            return false;
        };
        if !tab.queue.rows().is_empty() {
            return true;
        }
        let row = |id: u64,
                   name: &str,
                   state: QueueState,
                   done: u64,
                   total: u64,
                   upload: bool,
                   source: &str,
                   destination: &str,
                   speed: u64,
                   eta: Option<u64>,
                   group: Option<(u64, usize)>| QueueRow {
            id,
            name: name.to_string(),
            done,
            total,
            state,
            ascii: false,
            note: None,
            host: None,
            details: Some(QueueDetails {
                source: source.to_string(),
                destination: destination.to_string(),
                upload: Some(upload),
                group: group.map(|(g, _)| g),
                file_number: group.map(|(_, n)| n),
                file_count: group.map(|_| 3),
                speed_bps: speed,
                eta_seconds: eta,
                ..QueueDetails::default()
            }),
        };
        const MIB: u64 = 1024 * 1024;
        for demo in [
            row(
                1,
                "report.txt",
                QueueState::Running,
                14 * MIB,
                34 * MIB,
                false,
                "/srv/releases/report.txt",
                "/home/demo/projects",
                2 * MIB,
                Some(10),
                None,
            ),
            row(
                2,
                "backup-web-1.tar.gz",
                QueueState::Running,
                120 * MIB,
                459 * MIB,
                true,
                "/home/demo/projects/backup-web-1.tar.gz",
                "/srv/releases",
                5 * MIB / 2,
                Some(135),
                None,
            ),
            row(
                3,
                "diagram.png",
                QueueState::Queued,
                0,
                96_500,
                true,
                "/home/demo/projects/diagram.png",
                "/srv/releases",
                0,
                None,
                None,
            ),
            row(
                4,
                "changelog.md",
                QueueState::Paused,
                3_000,
                7_400,
                false,
                "/srv/releases/changelog.md",
                "/home/demo/projects",
                0,
                None,
                None,
            ),
            row(
                5,
                "logs-a.txt",
                QueueState::Queued,
                0,
                40_000,
                false,
                "/srv/releases/logs",
                "/home/demo/projects",
                0,
                None,
                Some((5, 1)),
            ),
            row(
                6,
                "logs-b.txt",
                QueueState::Queued,
                0,
                52_000,
                false,
                "/srv/releases/logs",
                "/home/demo/projects",
                0,
                None,
                Some((5, 2)),
            ),
            row(
                7,
                "logs-c.txt",
                QueueState::Queued,
                0,
                61_000,
                false,
                "/srv/releases/logs",
                "/home/demo/projects",
                0,
                None,
                Some((5, 3)),
            ),
            row(
                8,
                "notes-2026.txt",
                QueueState::Done,
                18_300,
                18_300,
                true,
                "/home/demo/projects/notes-2026.txt",
                "/srv/releases",
                0,
                None,
                None,
            ),
        ] {
            tab.queue.push(demo);
        }
        tab.chosen = Some(1);
        // The page remembers its table's height: seven lines show the batch.
        tab.queue_lines = 7;
        true
    }

    /// The queue table with **one running and one paused** transfer whose
    /// Windows paths are long (the queue-table proof). With `dragged` the Source
    /// column is wider and Destination narrower, as after a drag of the
    /// separator.
    // developer's own: capture fixture
    pub(super) fn demo_files_queue_table(&mut self, dragged: bool) -> bool {
        use crate::transfer_queue::{QueueDetails, QueueRow, QueueState};
        if !self.demo_commander_panes() {
            return false;
        }
        let Some(tab) = self.files.as_mut() else {
            return false;
        };
        if !tab.queue.rows().is_empty() {
            return true;
        }
        const MIB: u64 = 1024 * 1024;
        for (id, state, done, speed, eta) in [
            (1u64, QueueState::Running, 14 * MIB, 2 * MIB, Some(10u64)),
            (2, QueueState::Paused, 120 * MIB, 0, None),
        ] {
            tab.queue.push(QueueRow {
                id,
                name: "quarterly-report-final.pdf".to_string(),
                done,
                total: 459 * MIB,
                state,
                ascii: false,
                note: None,
                host: None,
                details: Some(QueueDetails {
                    source: r"C:\Users\demo\Documents\projects\quarterly\2026\quarterly-report-final.pdf"
                        .to_string(),
                    destination: "/srv/releases/archive/2026/quarterly/quarterly-report-final.pdf"
                        .to_string(),
                    upload: Some(true),
                    speed_bps: speed,
                    eta_seconds: eta,
                    ..QueueDetails::default()
                }),
            });
        }
        tab.chosen = Some(2);
        tab.queue_lines = 4;
        if dragged {
            tab.queue_widths = vec![0, 420, 0, 0, 0, 0, 0];
        }
        true
    }

    /// The **SFTP side tab in SCP mode**: the remote pane with the `SCP` badge
    /// beside its path, over a fake listing — no network.
    // developer's own: capture fixture
    pub(super) fn demo_sftp_scp(&mut self) -> bool {
        if self.side_tab != chrome::SideTab::Sftp || self.sftp.is_none() {
            self.side_tab = chrome::SideTab::Sftp;
            self.open_sftp_pane();
            return false;
        }
        if !self.sftp.as_ref().is_some_and(|pane| pane.is_scp()) {
            self.open_sftp_pane_with(Box::new(DemoScpLister), Some("web-1".to_string()));
            if let Some(pane) = self.sftp.as_mut() {
                pane.set_scp(true);
            }
            return false;
        }
        self.sftp
            .as_ref()
            .is_some_and(|pane| !pane.names().is_empty())
    }

    /// The sidebar browser with a running, a paused and a failed transfer in its
    /// panel (long names), and a 434.1 GiB file in the list. `hover` holds the
    /// paused row's *Resume* button in its hover look.
    // developer's own: capture fixture
    pub(super) fn demo_sftp_transfers(&mut self, hover: bool) -> bool {
        use crate::transfer_queue::{QueueDetails, QueueRow, QueueState};
        let ours = self
            .sftp
            .as_ref()
            .is_some_and(|pane| pane.alias() == Some("web-1"));
        if self.side_tab != chrome::SideTab::Sftp || !ours {
            self.side_tab = chrome::SideTab::Sftp;
            self.open_sftp_pane_with(Box::new(DemoBigLister), Some("web-1".to_string()));
            return false;
        }
        if self
            .sftp
            .as_ref()
            .is_some_and(|pane| pane.names().is_empty())
        {
            return false;
        }
        self.ensure_files_tab();
        let Some(tab) = self.files.as_mut() else {
            return false;
        };
        if tab.queue.rows().is_empty() {
            const MIB: u64 = 1024 * 1024;
            for (id, name, state, done, total, speed, eta, note) in [
                (
                    1u64,
                    "ubuntu-24.04.1-desktop-amd64-with-a-very-long-name.iso",
                    QueueState::Running,
                    1400 * MIB,
                    5800 * MIB,
                    7 * MIB + 600 * 1024,
                    Some(580u64),
                    None,
                ),
                (
                    2,
                    "quarterly-report-final-version-2.pdf",
                    QueueState::Paused,
                    120 * MIB,
                    459 * MIB,
                    0,
                    None,
                    None,
                ),
                (
                    3,
                    "database-backup-2026-12-18-full-snapshot-compressed.tar.gz",
                    QueueState::Failed,
                    10 * MIB,
                    900 * MIB,
                    0,
                    None,
                    Some("the server closed the connection".to_string()),
                ),
            ] {
                tab.queue.push(QueueRow {
                    id,
                    name: name.to_string(),
                    done,
                    total,
                    state,
                    ascii: false,
                    note,
                    host: None,
                    details: Some(QueueDetails {
                        source: format!("/srv/releases/{name}"),
                        destination: format!("/home/demo/{name}"),
                        upload: Some(false),
                        speed_bps: speed,
                        eta_seconds: eta,
                        ..QueueDetails::default()
                    }),
                });
            }
        }
        if hover {
            self.demo_hover = Some(chrome::Hit::FilesRowAction(2, chrome::RowAction::Resume));
        }
        true
    }

    /// The sidebar browser while it runs through **sudo**: the header carries
    /// the `sudo` badge in the warning colour, over the same fake listing.
    // developer's own: capture fixture
    pub(super) fn demo_sftp_sudo(&mut self) -> bool {
        if self.side_tab != chrome::SideTab::Sftp || self.sftp.is_none() {
            self.side_tab = chrome::SideTab::Sftp;
            self.open_sftp_pane();
            return false;
        }
        if !self.sftp.as_ref().is_some_and(|pane| pane.is_sudo()) {
            self.open_sftp_pane_with(Box::new(DemoScpLister), Some("web-1".to_string()));
            if let Some(pane) = self.sftp.as_mut() {
                pane.set_sudo(true);
            }
            return false;
        }
        self.sftp
            .as_ref()
            .is_some_and(|pane| !pane.names().is_empty())
    }

    /// The **picker's** fallback.
    ///
    /// The capture runs with a `PATH` **without** the desktop's file pickers,
    /// so the seam falls back to the **app's own pane** — and the picture is
    /// of that: the Files page, with the status strip naming the reason.
    ///
    /// The **remote pane's** rows are the capture's **own fixture** — a
    /// capture that photographs the product's own door needs the product's
    /// own pane to have something in it, and the names are the fixture's.
    /// The **door** is the product's: the page's own *Download*.
    // developer's own: capture fixture
    pub(super) fn demo_files_picker(&mut self) -> bool {
        if !self.files_page_is_shown() {
            self.open_files_tab();
            return false;
        }
        {
            let Some(tab) = self.files.as_mut() else {
                return false;
            };
            if tab.remote.rows().is_empty() {
                tab.remote_available = true;
                tab.remote_path = "/srv/log".to_string();
                tab.remote.set_entries(vec![
                    crate::file_pane::Entry::file("alpha.txt"),
                    crate::file_pane::Entry::file("notes.txt"),
                    crate::file_pane::Entry::file("report.txt"),
                ]);
                tab.remote
                    .select_visible(0, crate::file_pane::SelectMode::Plain);
                return false;
            }
        }
        if self.sftp_pick.is_some() {
            // The picker is **asked**: the answer comes back on a worker
            // thread, and the capture's own wait is long enough for it.
            return true;
        }
        self.files_download_with_picker();
        true
    }

    /// The **session sheet** on `tab`, for the gallery's picture.
    ///
    /// The window's own door: `open_host_details` opens the host panel and
    /// with it the sheet, and the tab is the **sheet's own**. The host is the
    /// gallery's fictional `web-1` — the demo config's host — and the picture
    /// says so in its caption.
    // developer's own: capture fixture
    pub(super) fn demo_open_session_sheet(&mut self, tab: crate::session_sheet::Tab) -> bool {
        if !self.open_host_details("web-1") {
            return false;
        }
        if let Some(sheet) = self.session_sheet.as_mut() {
            sheet.select(tab);
        }
        self.rebuild_host_panel();
        true
    }

    /// The **demo state** a gallery capture asked for (`--demo-state`), applied
    /// once a pane and a frame exist.
    ///
    /// The state is built through the window's **own** functions — the same
    /// `set_selection`, `toggle_search`/`run_search` and `enter_copy_mode` a test
    /// calls — so the capture shows the window the tests prove rather than a
    /// drawing of it.
    pub fn with_demo_state(mut self, name: impl Into<String>) -> Self {
        self.pending_demo_state = Some(name.into());
        self
    }

    /// The **demo states** a capture may ask for.
    ///
    /// The **one** list, in the library: the window's own error message, the
    /// `shell` example's flag and the gui binary's `--demo-state` all read it,
    /// so a state cannot be in one place and missing from another.
    ///
    /// The names are the **capture's** vocabulary — a state is a picture or a
    /// proof, not a product feature — and the list is here because the
    /// window's own [`Self::apply_pending_demo_state`] is what answers them.
    // developer's own: capture fixture
    pub fn demo_state_names() -> Vec<&'static str> {
        let mut names = vec![
            "home-page",
            "selection-stream",
            "selection-block",
            "search",
            "copy-mode",
            "ai-palette",
            "ai-suggestion",
            "settings",
            "settings-appearance",
            "settings-keyboard",
            "settings-font-select",
            "settings-ai-level",
            "settings-ai-rules",
            "settings-ai-hosts",
            "settings-search",
            "command-palette-discovery",
            "tab-color-menu",
            "typed-ssh-offer",
            "copy-limit-panel",
            "host-key-changed",
            "dropped-ssh",
            "undo-toast",
            "reopen-closed-tab",
            "menu-sessions",
            "context-menu",
            "submenu",
            "modal-dragged",
            "tiles-multiexec",
            "tiles-multiexec-4",
            "tiles-ssh-4",
            "tabs-12",
            "split-menu",
            // The **identity headers**: a quad of two hosts (one dropped), a
            // local shell and a serial device.
            "pane-identity",
            "files-page",
            "files-confirm",
            "files-commander",
            "files-queue-table",
            "files-queue-dragged",
            "files-queue-hover",
            "files-picker",
            "sftp-scp",
            "sftp-sudo",
            "sftp-transfers",
            "sftp-transfers-hover",
            "files-compare",
            "sheet-basic",
            "sheet-terminal",
            "help-page",
            "diagnostics-page",
            "commands-page",
            // The two surfaces that were modals and are tabs now.
            "hosts-page",
            "keybindings-page",
            "notice",
            // The **form page** — the container the ten purposes became. The
            // pictures are of the **three shapes** it has: a **list** (the
            // host manager), the same list with an **inline row** (the import
            // checklist) and a **form** (the connect form). One picture of
            // each shape says more than ten pictures of the same shape.
            "form-page",
            "form-page-checklist",
            "form-page-connect",
            // The **host picker**: the checklist of every saved host,
            // grouped by folder, over the *Run on many hosts* form.
            "host-picker",
            // The **key rotation / install form** (key-picker task, Part 2).
            "rotate-form",
        ];
        names.extend_from_slice(Self::PANEL_DEMO_STATES);
        names
    }

    /// Every `panel-*` state name, for the sweep and the test.
    pub fn panel_demo_state_names() -> &'static [&'static str] {
        Self::PANEL_DEMO_STATES
    }

    /// The demo state the window is still to apply, if any.
    ///
    /// A **capture's** question (`--demo-state`): a run that ends with a state
    /// still pending photographed a window that was never in it, and the shot's
    /// deferral asks this rather than guessing. A test asks it too, to pin that a
    /// name the capture script uses is a state the window accepted.
    pub fn pending_demo_state(&self) -> Option<&str> {
        self.pending_demo_state.as_deref()
    }

    /// Applies the pending demo state, once. Returns whether anything was done.
    ///
    /// Waits for a **pane** and for the **first drawn frame**, because the pane is
    /// created after the window opens and a reflow at start-up would drop a
    /// selection made before it settled.
    // developer's own: capture fixture
    pub fn apply_pending_demo_state(&mut self) -> bool {
        let Some(name) = self.pending_demo_state.clone() else {
            return false;
        };
        if self.frames_drawn() == 0 {
            return false;
        }
        let applied = match name.as_str() {
            "home-page" => {
                self.select_tab(0);
                self.show_onboarding();
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs() as i64);
                self.recent_connections = [
                    "build-west-europe-prod-03.example.internal",
                    "files.example",
                    "gateway.example",
                ]
                .into_iter()
                .enumerate()
                .map(
                    |(i, label)| emuterra_session::recent_connections::RecentConnection {
                        label: label.to_string(),
                        connected_at: now - (i as i64 * 3600),
                    },
                )
                .collect();
                true
            }
            "selection-stream" => {
                self.demo_selection(emuterra_termcore::selection::SelectionMode::Stream, 0, 16)
            }
            "selection-block" => {
                self.demo_selection(emuterra_termcore::selection::SelectionMode::Block, 4, 12)
            }
            "search" => self.demo_search(),
            "copy-mode" => self.demo_copy_mode(),
            // The second one goes through the palette's own activation, so
            // the panel is the one a person sees and not a second drawing.
            "ai-palette" => self.open_ai_palette(),
            "ai-suggestion" => {
                if self.open_ai_palette() {
                    self.ai_palette_activation(0);
                    true
                } else {
                    false
                }
            }
            // ── the modal-readability pictures ──────────────────────
            //
            // Every one of these goes through the window's **own** door: the button,
            // menu, dialog or view the state names. A state that were assembled from
            // the fields directly could photograph a window the product never draws,
            // which is the thing a picture is supposed to rule out. The state's name
            // is the capture script's, so `ci/linux-capture.sh` keeps asking for
            // `settings` and gets the page.
            "settings" => self.show_settings_page_section("Terminal"),
            // The same page on two other sections: *Appearance* (swatches, selects,
            // a modified row with its reset) and *Keyboard* (the shortcut rows).
            // *Appearance* opens on the **Sidebar & tree** group, where the capture's
            // settings file holds a modified row (`ui.sidebar_source`), so the picture
            // shows a reset icon with its `Default: …`.
            "settings-appearance" => {
                self.show_settings_page_section("Appearance")
                    && self.open_settings_hit("ui.sidebar_source")
            }
            "settings-keyboard" => self.show_settings_page_section("Keyboard"),
            // The AI section with the **permission level select open**, and on
            // the MCP command-rule lists.
            "settings-ai-level" => {
                self.show_settings_page_section("AI")
                    && self.settings_page.select_row("ai.permission")
                    && {
                        self.toggle_select_popup("ai.permission");
                        self.settings_page.popup.is_some()
                    }
            }
            "settings-ai-rules" => {
                self.show_settings_page_section("AI") && self.open_settings_hit("ai.mcp.rules.deny")
            }
            "settings-ai-hosts" => {
                self.show_settings_page_section("AI") && {
                    // Two per-host levels, as pending text: nothing is written.
                    self.settings_page.edit_row(
                        "ai.mcp.host_permission",
                        "PROD=ask\ntest-vm=auto-all",
                        "",
                    );
                    self.open_settings_hit("ai.mcp.host_permission")
                }
            }
            "settings-search" => {
                self.show_settings_page_section("Terminal") && {
                    self.settings_page.search.set_text("terminal.font_size");
                    self.settings_page.focus = crate::settings_page::PageFocus::Search;
                    true
                }
            }
            "command-palette-discovery" => {
                if !self.open_command_palette() {
                    false
                } else {
                    for ch in "terminal.font_size".chars() {
                        self.modal_press(emuterra_termcore::Key {
                            code: emuterra_termcore::KeyCode::Char(ch),
                            ctrl: false,
                            shift: false,
                            alt: false,
                        });
                    }
                    true
                }
            }
            "tab-color-menu" => {
                self.open_local_tab() && self.open_tab_menu(1) && self.open_tab_color_submenu()
            }
            "typed-ssh-offer" => self.demo_typed_ssh_offer(),
            "copy-limit-panel" => self.demo_copy_limit_panel(),
            "host-key-changed" => self.demo_host_key_changed(),
            "dropped-ssh" => self.demo_dropped_ssh(),
            "undo-toast" => self.delete_bookmark_with_undo("web-1"),
            "reopen-closed-tab" => self.demo_reopen_closed_tab(),
            // The Terminal section with the **font select open** — the list is the
            // machine's own installed families, so this picture is for a
            // developer's eyes and is not in the gallery's fixed set.
            "settings-font-select" => {
                self.show_settings_page_section("Terminal")
                    && self.settings_page.select_row("terminal.font_family")
                    && {
                        self.toggle_select_popup("terminal.font_family");
                        self.settings_page.popup.is_some()
                    }
            }
            // The **session sheet** on its *Basic* tab and on its *Terminal*
            // tab — the two pictures the slice owes the gallery. The state
            // goes through the window's **own** door (`open_host_details`),
            // so the picture is of the sheet a person sees and not of a
            // drawing the product never makes. Both go through the window's
            // **own** door — the page is opened by [`Self::open_files_tab`],
            // the queue's row is made by the page's own *Copy*, and the
            // picker is asked by the page's own *Download*.
            "files-page" => self.demo_files_page(),
            "files-confirm" => self.demo_files_confirm(),
            "files-commander" => self.demo_files_commander(),
            "files-queue-table" => self.demo_files_queue_table(false),
            "files-queue-dragged" => self.demo_files_queue_table(true),
            "files-queue-hover" => {
                // The paused row's *Resume* button in its hover look.
                self.demo_hover = Some(chrome::Hit::FilesRowAction(2, chrome::RowAction::Resume));
                let ready = self.demo_files_queue_table(false);
                // Another row is the chosen one, so the plate under the pointer
                // is not hidden by the selection's.
                if let Some(tab) = self.files.as_mut() {
                    tab.chosen = Some(1);
                }
                ready
            }
            "files-picker" => self.demo_files_picker(),
            "sftp-scp" => self.demo_sftp_scp(),
            "sftp-sudo" => self.demo_sftp_sudo(),
            "sftp-transfers" => self.demo_sftp_transfers(false),
            "sftp-transfers-hover" => self.demo_sftp_transfers(true),
            "files-compare" => {
                // The commander's two fixed listings, compared: report.txt
                // differs in size, the rest is on one side only.
                let ready = self.demo_commander_panes();
                if ready {
                    if let Some(tab) = self.files.as_mut() {
                        if tab.compare.is_none() {
                            tab.compare_panes();
                        }
                    }
                }
                ready
            }
            "sheet-basic" => self.demo_open_session_sheet(crate::session_sheet::Tab::Basic),
            "sheet-terminal" => self.demo_open_session_sheet(crate::session_sheet::Tab::Terminal),
            "menu-sessions" => self.open_menu_bar("Sessions"),
            "context-menu" => self.demo_open_terminal_menu(),
            "submenu" => self.demo_open_terminal_menu() && self.open_syntax_submenu(),
            "modal-dragged" => {
                if !self.modal_is_open() {
                    // Opened, and **not** yet placed: the next attempt writes the
                    // origin. Returning the panel's answer here would call the state
                    // applied on the frame it opened, and the picture would be of the
                    // centred panel.
                    //
                    // The state is the same one (a dragged panel); only the panel it
                    // drags changed, because a state that names a surface the product
                    // no longer has is a capture that photographs nothing.
                    //
                    // The **Keybindings panel** is a **page** now, so the state
                    // drags the **key generator** — the modal that still exists — for
                    // the same reason: a state that names a surface the product no
                    // longer has is a capture that photographs nothing.
                    self.open_keygen_dialog();
                    false
                } else {
                    self.modal_origin = Some((72.0, 56.0));
                    true
                }
            }
            // The grid of tiles, entered through *MultiExec*, with one tab
            // **excluded** from the broadcast: five sessions, the fifth a tile
            // whose checkbox is off.
            "tiles-multiexec" => {
                if self.tabs.len() < 5 {
                    self.open_local_tab();
                    false
                } else {
                    if !self.multi_exec() {
                        self.open_multi_exec();
                        self.toggle_broadcast_tab(2);
                    }
                    true
                }
            }
            // Four local fixture tabs, tiled with MultiExec for the geometry
            // regression capture at a 1920×1129 window size.
            "tiles-multiexec-4" => {
                if self.tabs.len() < 4 {
                    self.open_local_tab();
                    false
                } else {
                    if !self.multi_exec() {
                        self.open_multi_exec();
                        self.apply(Action::Write(b"printf '\\r\\nroot@web-1:~# '\r".to_vec()));
                        self.apply(Action::Write(vec![3]));
                    }
                    true
                }
            }
            // The window shown: **four SSH tabs** and the Home tab, and the
            // toolbar's *MultiExec* button opened the grid.
            //
            // The tabs are **fake SSH** ones — the remote icon, the host's
            // origin and the host's name, over a live session — so the picture
            // is a window of remote sessions and not four local shells in a grid.
            //
            // The button is **clicked**, through the window's own hit map, so
            // the picture is of the door a person uses and not of the function
            // behind it.
            "tiles-ssh-4" => {
                if self.tabs.len() < 4 {
                    self.open_local_tab();
                    false
                } else {
                    self.demo_ssh_tabs("web-1");
                    if !self.multi_exec() {
                        if !self.demo_click_the_multiexec_button() {
                            return false;
                        }
                        self.apply(Action::Write(b"printf '\\r\\nroot@web-1:~# '\r".to_vec()));
                    }
                    true
                }
            }
            // Twelve session tabs, with a middle one active so the strip has
            // hidden tabs on **both** sides and draws both arrows.
            "tabs-12" => {
                if self.tabs.len() < 12 {
                    self.open_local_tab();
                    false
                } else {
                    self.select_tab(6);
                    true
                }
            }
            "split-menu" => {
                self.open_split_menu();
                true
            }
            "pane-identity" => self.demo_pane_identity(),
            "help-page" => self.demo_help_page(),
            "diagnostics-page" => self.demo_diagnostics_page(),
            "commands-page" => self.demo_commands_page(),
            "notice" => self.demo_notice(),
            // The **form page** and the two shapes it has. Each state goes
            // through the window's **own** door, so the picture is of the page
            // a person sees and not of a drawing the product never makes.
            "form-page" => self.demo_form_page(),
            "hosts-page" => self.demo_hosts_page(),
            "keybindings-page" => self.demo_keybindings_page(),
            "form-page-checklist" => self.demo_form_page_with_the_checklist(),
            "form-page-connect" => self.demo_connect_form_page(),
            "host-picker" => self.demo_host_picker(),
            "rotate-form" => self.demo_rotate_form_page(),
            other if other.starts_with("panel-") => match self.apply_panel_demo_state(other) {
                Some(applied) => applied,
                None => {
                    eprintln!(
                        "--demo-state: `{other}` is not one of {}",
                        Self::demo_state_names().join(", ")
                    );
                    false
                }
            },
            other => {
                eprintln!(
                    "--demo-state: `{other}` is not one of {}",
                    Self::demo_state_names().join(", ")
                );
                false
            }
        };
        // A state that could not be built is retried for a **bounded** number of
        // frames — some states wait for a real connection — and then dropped with a
        // message: a capture that prints nothing is a run that hangs, and a capture
        // that photographs the wrong state is worse than no capture.
        self.demo_attempts += 1;
        if applied {
            self.pending_demo_state = None;
            println!("demo state: {name}");
        } else if self.demo_attempts >= 1200 {
            eprintln!("--demo-state: `{name}` could not be built");
            self.pending_demo_state = None;
        }
        if applied {
            self.request_redraw();
        }
        applied
    }

    /// The **host manager page**.
    ///
    /// The **list** shape of the form page: the config's hosts, in the band,
    /// with the page's own `✕` at the right end of the head. The page is
    /// opened through the window's own door, and the list is the panel's own
    /// rows — a migration is a change of **container**, never of **behaviour**.
    // developer's own: capture fixture
    pub(super) fn demo_form_page(&mut self) -> bool {
        if !self.hosts_page_is_shown() {
            self.open_hosts_page();
            return false;
        }
        true
    }

    /// The **Hosts page** — the host list as a **tab** in the strip, over
    /// the terminal that keeps running.
    // developer's own: capture fixture
    pub(super) fn demo_hosts_page(&mut self) -> bool {
        if !self.hosts_page_is_shown() {
            self.open_hosts_page();
            return false;
        }
        true
    }

    /// The **Keybindings page** — the table of rebindable actions as a
    /// **tab** in the strip.
    // developer's own: capture fixture
    pub(super) fn demo_keybindings_page(&mut self) -> bool {
        if !self.keybindings_page_is_shown() {
            self.open_keybindings_page();
            return false;
        }
        true
    }

    /// The **host manager's page with the import checklist**.
    ///
    /// The **inline row** shape: the manager's own list, and the checklist's
    /// own rows **below** it under the checklist's own heading — a list of
    /// questions inside a list of hosts, in one page.
    // developer's own: capture fixture
    pub(super) fn demo_form_page_with_the_checklist(&mut self) -> bool {
        if !self.import_list_is_open() {
            self.open_import_checklist();
            return false;
        }
        true
    }

    /// The **connect form page**.
    ///
    /// The **form** shape: the long form of the quick-connect row, with its
    /// fields, its row of choices and its row of buttons — drawn in the band
    /// over a terminal that keeps running.
    // developer's own: capture fixture
    pub(super) fn demo_connect_form_page(&mut self) -> bool {
        // The connect form is a centred **pop-up** and not a tab, so the
        // state's own guard asks the pop-up.
        if !self.modal_is_open() {
            self.open_connect_dialog();
            return false;
        }
        true
    }

    /// The **host picker** — the checklist of every saved host, grouped by
    /// folder, over the *Run on many hosts* form.
    ///
    /// The picture is of the **picker** — the form's own *Choose…* button
    /// opened it, and the button is pressed through the window's own key path.
    // developer's own: capture fixture
    pub(super) fn demo_host_picker(&mut self) -> bool {
        if !self.host_picker_is_open() {
            if !self.parallel_dialog_is_open() && !self.open_parallel_dialog() {
                return false;
            }
            self.open_host_picker();
            return false;
        }
        true
    }

    /// The **key rotation / install form** for the gallery's host `web-1`.
    // developer's own: capture fixture
    pub(super) fn demo_rotate_form_page(&mut self) -> bool {
        if !self.modal_is_open() {
            self.open_rotation("web-1");
            return false;
        }
        true
    }

    /// The **Help page** with a **search** in it.
    ///
    /// The picture is of the page **in use**: the search field with a word in
    /// it and the rows the search left. The search is typed through the
    /// page's **own** key path, so the picture is of the page a person sees
    /// and not of a state the capture set up behind its back.
    // developer's own: capture fixture
    pub(super) fn demo_help_page(&mut self) -> bool {
        if !self.help_page_is_shown() {
            self.show_help_page();
            return false;
        }
        if self.help_page.query().is_empty() {
            for c in "copy".chars() {
                self.help_page_press(emuterra_termcore::Key {
                    code: emuterra_termcore::KeyCode::Char(c),
                    shift: false,
                    ctrl: false,
                    alt: false,
                });
            }
            return false;
        }
        true
    }

    /// The **Diagnostics page** with its **findings**.
    ///
    /// The findings are the config's own — the capture runs against the
    /// gallery's **faulty** config, so the page has rows and not the empty
    /// sentence.
    // developer's own: capture fixture
    pub(super) fn demo_diagnostics_page(&mut self) -> bool {
        if !self.diagnostics_page_is_shown() {
            self.open_diagnostics_page();
            return false;
        }
        true
    }

    /// The **Commands page** with its **history**.
    ///
    /// The history is **planted**: the `OSC 133` marks are written into the
    /// pane's grid the way a shell with the integration would write them,
    /// because the capture's own shell marks no prompts. The **commands** are
    /// the pane's own — the page reads `Grid::commands()`, the one reader of
    /// the marks — so what the picture shows is what the page shows.
    // developer's own: capture fixture
    pub(super) fn demo_commands_page(&mut self) -> bool {
        let planted = self
            .active_pane()
            .map(|pane| !pane.session.terminal().grid().commands().is_empty())
            .unwrap_or(false);
        if !planted {
            self.plant_demo_commands();
            return false;
        }
        if !self.commands_page_is_shown() {
            self.open_commands_page();
            return false;
        }
        true
    }

    /// Writes the demo's **commands** into the pane, with the marks of the
    /// protocol.
    ///
    /// The order is iTerm2's: the `A` before the prompt, the `B` when the
    /// text begins, the `C` when the command runs, and the `D` when it has
    /// finished. The **newline comes before the `C`**, because the `C` is sent
    /// *"just before start of command output"*.
    // developer's own: capture fixture
    pub(super) fn plant_demo_commands(&mut self) {
        let Some(pane) = self.active_pane_mut() else {
            return;
        };
        let mut bytes: Vec<u8> = Vec::new();
        for (text, output, exit) in [
            ("ls -la", "file1\r\nfile2\r\n", 0),
            ("git status", "On branch main\r\nnothing to commit\r\n", 0),
            ("grep -r pattern .", "one hit\r\n", 1),
        ] {
            bytes.extend_from_slice(b"\x1b]133;A\x1b\\");
            bytes.extend_from_slice(b"$ ");
            bytes.extend_from_slice(b"\x1b]133;B\x1b\\");
            bytes.extend_from_slice(text.as_bytes());
            bytes.extend_from_slice(b"\r\n");
            bytes.extend_from_slice(b"\x1b]133;C\x1b\\");
            bytes.extend_from_slice(output.as_bytes());
            bytes.extend_from_slice(b"\r\n");
            bytes.extend_from_slice(format!("\x1b]133;D;{exit}\x1b\\").as_bytes());
            bytes.extend_from_slice(b"\r\n");
        }
        pane.session.terminal_mut().advance(&bytes);
    }

    /// A **notice** in the corner.
    ///
    /// The fact is the one the slice names first: a transfer finished.
    // developer's own: capture fixture
    pub(super) fn demo_notice(&mut self) -> bool {
        // The window's **own** notices do not stop this one: the capture wants
        // a transfer that finished, and the window may carry another fact at
        // the same time — the CPU fallback's notice is one, and the picture
        // shows both.
        let finished = self
            .notices()
            .iter()
            .any(|notice| notice.kind == crate::notice::NoticeKind::TransferFinished);
        if !finished {
            let name = "notes.txt";
            let text = emuterra_session::tr!("notice.transfer-finished", "name" => name);
            self.raise_notice(crate::notice::NoticeKind::TransferFinished, text);
            return false;
        }
        true
    }

    /// The **large-copy panel**: the panel that asks about a copy that is over
    /// the limit.
    ///
    /// It is a **fixture**, like the typed SSH offer above: the panel is built
    /// by the window's **own** builder — the same function the copy path
    /// calls — with a size and the limit it is over, so the picture is of the
    /// panel the window draws and not of a drawing.
    // developer's own: capture fixture
    pub(super) fn demo_copy_limit_panel(&mut self) -> bool {
        let limit = self.copy_config.max_bytes;
        // A size **over** the limit: the panel names the size it measured and
        // the limit it is over, so a size under the limit would be a different
        // panel.
        let bytes = limit.saturating_mul(2).max(1_048_576);
        self.open_modal(
            crate::app::copy_limit_panel(bytes, limit, crate::clipboard::CopyOver::Text),
            crate::icons::dialog_icon("dialog.demo-copy-limit"),
        );
        true
    }

    /// The typed SSH save offer, built through the window's own popup builder.
    // developer's own: capture fixture
    pub(super) fn demo_typed_ssh_offer(&mut self) -> bool {
        let Ok(command) = emuterra_session::typed_ssh::parse_typed_ssh("ssh deploy@web-1") else {
            return false;
        };
        self.typed_ssh_pending = Some(command);
        self.open_modal(
            crate::typed_ssh_offer::offer_modal("deploy@web-1", false),
            crate::icons::dialog_icon("dialog.demo-typed-ssh"),
        );
        true
    }

    /// A changed key for the gallery's fictional host and a staged known-hosts path.
    // developer's own: capture fixture
    pub(super) fn demo_host_key_changed(&mut self) -> bool {
        let request = crate::prompt::PromptRequest::HostKeyChanged {
            host: "web-1".to_string(),
            port: 2222,
            algorithm: "ssh-ed25519".to_string(),
            new_sha256: "SHA256:1uQpR6mVdPWfTfL1o0HDCzHq3tGqz5mE1J5nq0kF0WY".to_string(),
            new_md5: "99:88:77:66:55:44:33:22:11:00:ff:ee:dd:cc:bb:aa".to_string(),
            new_hex: "11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff".to_string(),
            new_bits: Some(256),
            old_sha256: "SHA256:6DkKpFnxBmxZkEQk5t3nFMPfYoZ3Zf4Kowp0kTGVHbQ".to_string(),
            old_md5: "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99".to_string(),
            old_hex: "00 11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff".to_string(),
            old_bits: Some(256),
            file: "/tmp/gal/known_hosts".to_string(),
            line: 12,
            connect_anyway_allowed: false,
            strict: "ask".to_string(),
        };
        let Some(modal) = crate::prompt::prompt_modal(1, &request) else {
            return false;
        };
        self.open_prompt_modal_for(1, &request, modal);
        true
    }

    /// Closes the newest local session and reopens it through the normal restore path.
    // developer's own: capture fixture
    pub(super) fn demo_reopen_closed_tab(&mut self) -> bool {
        if self.tabs.len() < 2 {
            self.open_local_tab();
            return false;
        }
        let newest = usize::from(self.home_tab()) + self.tabs.len() - 1;
        self.close_tab_now(newest);
        self.reopen_closed_tab()
    }

    /// Opens the terminal's context menu at the middle of the terminal band.
    ///
    /// The point is the window's **own** layout, not a coordinate in a script: the
    /// band is where the terminal is, and the menu opens where a right click there
    /// would open it.
    // developer's own: capture fixture
    pub(super) fn demo_open_terminal_menu(&mut self) -> bool {
        let l = self.layout_for(self.size_now());
        let at = (
            l.terminal.x + l.terminal.w / 2.0,
            l.terminal.y + l.terminal.h / 2.0,
        );
        self.open_context_menu(at);
        self.context.is_some()
    }

    /// The two selection states a capture needs, over the screen's own rows.
    // developer's own: capture fixture
    pub(super) fn demo_selection(
        &mut self,
        mode: emuterra_termcore::selection::SelectionMode,
        first_col: u16,
        last_col: u16,
    ) -> bool {
        let Some(pane) = self.active_pane_index() else {
            return false;
        };
        let Some(grid) = self.panes.get(pane).map(|p| p.session.terminal().grid()) else {
            return false;
        };
        // The **visible** rows, through the same function the painter uses to turn a
        // row into a line id — so the state and the picture agree about which rows
        // are meant.
        let anchor = Self::viewport_line_id(grid, 1);
        let head = Self::viewport_line_id(grid, 4);
        let selection = emuterra_termcore::selection::Selection::of(
            grid,
            emuterra_termcore::selection::Point::new(anchor, first_col),
            emuterra_termcore::selection::Point::new(head, last_col),
            mode,
        );
        self.set_selection(pane, selection);
        self.note = tr!("status.demo-selection", "mode" => &format!("{mode:?}").to_string());
        true
    }
}
impl TerminalApp {
    /// The copy-mode state a capture needs: the mode on, `v`, a run of `l` and a
    /// `j`, so the machine's selection is over the text.
    // developer's own: capture fixture
    pub(super) fn demo_copy_mode(&mut self) -> bool {
        if !self.copy_mode_is_on() {
            self.enter_copy_mode();
        }
        if !self.copy_mode_is_on() {
            return false;
        }
        let plain = |c: char| emuterra_termcore::Key {
            code: emuterra_termcore::KeyCode::Char(c),
            shift: false,
            ctrl: false,
            alt: false,
        };
        self.copy_mode_press(plain('v'));
        for _ in 0..12 {
            self.copy_mode_press(plain('l'));
        }
        self.copy_mode_press(plain('j'));
        self.copy_mode_is_on()
    }
}

/// What the IPC asked for a tab that is **not open yet**.
///
/// The **host** is the name the tab is opened under, and it is what the
/// request is matched by when the tab opens.
pub(super) struct PendingTab {
    /// The host the tab is for.
    pub(super) host: String,
    /// The layout of the tab (`v`, `h` or `quad`).
    pub(super) layout: Option<String>,
    /// The title of the tab.
    pub(super) title: Option<String>,
    /// Whether the new tab may take the focus (MCP's `open_session` says no).
    pub(super) focus: bool,
}

/// The fake remote side of the `sftp-scp` capture state: a fixed listing, no
/// network, every operation refused.
// developer's own: capture fixture
pub(super) struct DemoScpLister;
impl emuterra_core::sftp::DirectoryLister for DemoScpLister {
    fn list(
        &mut self,
        _path: &str,
    ) -> Result<emuterra_core::sftp::RemoteListing, emuterra_core::sftp::SftpFault> {
        use emuterra_core::sftp::{RemoteEntry, RemoteEntryKind};
        let entry = |name: &str, kind, size| RemoteEntry {
            name: name.to_string(),
            kind,
            size,
            modified: Some(1_704_164_640),
            uid: None,
            gid: None,
            permissions: None,
            target: None,
        };
        Ok(emuterra_core::sftp::RemoteListing {
            entries: vec![
                entry("backups", RemoteEntryKind::Directory, 0),
                entry("alpha.txt", RemoteEntryKind::File, 6),
                entry("notes.txt", RemoteEntryKind::File, 21),
                entry("report.txt", RemoteEntryKind::File, 11),
            ],
            truncated: false,
        })
    }
}
impl emuterra_core::sftp::RemoteFiles for DemoScpLister {
    fn mkdir(&mut self, _: &str) -> Result<(), emuterra_core::sftp::SftpFault> {
        Err(emuterra_core::sftp::SftpFault::Other("demo".to_string()))
    }
    fn rename(&mut self, _: &str, _: &str) -> Result<(), emuterra_core::sftp::SftpFault> {
        Err(emuterra_core::sftp::SftpFault::Other("demo".to_string()))
    }
    fn remove(&mut self, _: &str, _: bool) -> Result<(), emuterra_core::sftp::SftpFault> {
        Err(emuterra_core::sftp::SftpFault::Other("demo".to_string()))
    }
    fn set_permissions(&mut self, _: &str, _: u32) -> Result<(), emuterra_core::sftp::SftpFault> {
        Err(emuterra_core::sftp::SftpFault::Other("demo".to_string()))
    }
    fn stat(
        &mut self,
        _: &str,
    ) -> Result<emuterra_core::sftp::RemoteEntry, emuterra_core::sftp::SftpFault> {
        Err(emuterra_core::sftp::SftpFault::Other("demo".to_string()))
    }
}

/// The fake remote side of the `sftp-transfers` capture states: the `sftp-scp`
/// listing plus two large files, so the Size column is proved with a 434.1 GiB
/// value.
// developer's own: capture fixture
pub(super) struct DemoBigLister;
impl emuterra_core::sftp::DirectoryLister for DemoBigLister {
    fn list(
        &mut self,
        path: &str,
    ) -> Result<emuterra_core::sftp::RemoteListing, emuterra_core::sftp::SftpFault> {
        use emuterra_core::sftp::{RemoteEntry, RemoteEntryKind};
        let mut listing = DemoScpLister.list(path)?;
        let file = |name: &str, size| RemoteEntry {
            name: name.to_string(),
            kind: RemoteEntryKind::File,
            size,
            modified: Some(1_704_164_640),
            uid: None,
            gid: None,
            permissions: None,
            target: None,
        };
        listing
            .entries
            .push(file("kernel-image.iso", 466_100_000_000));
        listing.entries.push(file("backup-2026.tar", 216_600_000));
        Ok(listing)
    }
}
impl emuterra_core::sftp::RemoteFiles for DemoBigLister {
    fn mkdir(&mut self, path: &str) -> Result<(), emuterra_core::sftp::SftpFault> {
        DemoScpLister.mkdir(path)
    }
    fn rename(&mut self, from: &str, to: &str) -> Result<(), emuterra_core::sftp::SftpFault> {
        DemoScpLister.rename(from, to)
    }
    fn remove(&mut self, path: &str, dir: bool) -> Result<(), emuterra_core::sftp::SftpFault> {
        DemoScpLister.remove(path, dir)
    }
    fn set_permissions(
        &mut self,
        path: &str,
        mode: u32,
    ) -> Result<(), emuterra_core::sftp::SftpFault> {
        DemoScpLister.set_permissions(path, mode)
    }
    fn stat(
        &mut self,
        path: &str,
    ) -> Result<emuterra_core::sftp::RemoteEntry, emuterra_core::sftp::SftpFault> {
        DemoScpLister.stat(path)
    }
}
