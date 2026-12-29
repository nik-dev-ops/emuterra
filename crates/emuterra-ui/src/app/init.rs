use super::*;

/// The catalogue the **settings** name, installed before the window's first
/// paint.
///
/// The translator is **global** (`emuterra_session::i18n`), and every row and
/// panel reads its words through it. The binary calls this after it has read
/// `settings.toml` (and applied a `--profile`, which may change
/// `ui.language`) and before it builds the application — a translator installed
/// after the first frame would be a window that speaks one language in its
/// title and another in its body.
///
/// The override directory is [`Paths::i18n_dir`] — `i18n/` beside
/// `settings.toml`, where a person corrects a translation without rebuilding
/// the program. It is a directory of **overrides**; the shipped catalogue is
/// compiled in, so a missing directory is not a fault.
pub fn install_language(
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::paths::Paths,
) -> emuterra_session::i18n::Translator {
    emuterra_session::i18n::install_from_settings(settings, Some(&paths.i18n_dir()))
}

/// The **catalogue's** own gap, as the sentence the guide promises.
///
/// A key that **no** catalogue has is shown as the key itself — a reader
/// announces *"a11y.scroll"*, and a person reads a key where a sentence
/// should be. The guide promises that the program **says so**, naming the
/// key, so that a missing translation is a fact a person can act on and not a
/// silent change of language: this is that sentence, and the status strip
/// shows it.
///
/// `None` when every key the program has read so far is in a catalogue — the
/// common case, and the one the strip stays quiet in.
pub fn language_fallback_note() -> Option<String> {
    emuterra_session::i18n::fallback_note()
}

/// The **notes** for the problems of the person's own **override** catalogues —
/// one sentence per broken line, in the window's language.
///
/// ## Why the window says it
///
/// An override file is a file **a person wrote** to correct a translation.
/// A line they got wrong is a line they have to fix, and the window is the
/// only place they will read about it: the built-in sentence is used for the
/// row the broken line was meant to correct, and without a note the person
/// would never know their correction did not happen.
///
/// The note names the **file** and the **line**: two overrides in the same
/// directory, one of them broken, are two different mistakes.
pub fn override_problem_notes(translator: &emuterra_session::i18n::Translator) -> Vec<String> {
    translator
        .problems()
        .iter()
        .map(|problem| {
            let file = emuterra_session::display_path(&problem.file);
            let line = problem.line.to_string();
            tr!(
                "i18n.override-problem",
                "file" => &file,
                "line" => &line,
                "problem" => &problem.text
            )
        })
        .collect()
}

/// `terminal.scroll_on_output` as the grid's own mode.
///
/// ## Why this is a function and not a `From<bool>`
///
/// Because the grid must not know what a `Settings` is, so the one place that reads the
/// schema is here, next to the two constructors and `main.rs`'s handover. The mapping is one
/// line and it is written once: `true` follows the output, `false` holds the reader's place,
/// and the **name** of the mode is what makes that reading obvious where the bool is used.
///
/// The schema's default is `false`, and it is read from `SPECS` rather than written here:
/// the value is only absent when the key is missing from a `Settings` that was never
/// populated, and the answer is the schema's either way.
pub fn output_scroll_from_settings(
    settings: &emuterra_session::Settings,
) -> emuterra_termcore::OutputScroll {
    if settings.bool_or_default("terminal.scroll_on_output") {
        emuterra_termcore::OutputScroll::Follow
    } else {
        emuterra_termcore::OutputScroll::Hold
    }
}

/// What the note says when broadcast **ends**, from either of its two doors.
///
/// One **call** because there are two places that end it — [`Action::ToggleBroadcast`]
/// and `Esc` — and two copies of one sentence is how a window ends up saying two
/// different things about the same state change. The sentence is the
/// catalogue's (`status.broadcast-off`), so it is read in the language the
/// window is in.
pub fn broadcast_off_note() -> String {
    tr!("status.broadcast-off")
}

/// A read-only callback told what the window shows after every frame — see
/// [`TerminalApp::with_observer`].
pub type Observer = std::sync::Arc<dyn Fn(&TerminalApp) + Send + Sync>;

/// The hook that re-reads the **tree**, boxed.
///
/// It answers with the rows **and** the hosts' facts, because the filter's
/// field prefixes are matched against them and a tree that was re-read
/// without them would answer a `user:` query with the users of the tree
/// before the import.
pub(super) type TreeReload = Box<
    dyn Fn() -> (
            Vec<TreeRow>,
            Vec<HostFacts>,
            Vec<crate::serial_transport::SerialTarget>,
        ) + Send
        + Sync,
>;
impl TerminalApp {
    /// Build the application from everything the settings schema provides.
    pub fn new(
        title: impl Into<String>,
        shell: std::ffi::OsString,
        metrics: RenderMetrics,
        faces: Faces,
        bindings: Bindings,
        max_fps: u16,
        chrome: ChromeConfig,
    ) -> Self {
        Self::blank(title, shell, metrics, faces, bindings, max_fps, chrome)
    }

    /// The one literal both constructors build on: a window with **no pane and no tab**.
    ///
    /// `program` is the shell a split or a new tab starts; the caller adds the first pane.
    fn blank(
        title: impl Into<String>,
        program: std::ffi::OsString,
        metrics: RenderMetrics,
        faces: Faces,
        bindings: Bindings,
        max_fps: u16,
        chrome: ChromeConfig,
    ) -> Self {
        let title = title.into();
        let path_label = title.clone();
        // The layout's `min_terminal_w` is **one cell**, and a cell is as wide as the face
        // the terminal is drawn with — so it is measured here, where the metrics are,
        // rather than read from the schema inside `ChromeConfig`. Without it the
        // narrow-window rule has nothing to compare against and every window keeps its
        // sidebar, right down to one that leaves the grid nothing.
        let mut chrome = chrome;
        chrome.min_terminal_w = metrics.cell_width.max(0.0);
        // The **settings'** fault, computed **before** the bindings are moved into
        // the window — the bindings are the window's from here on.
        let binding_fault = refused_binding_fault(&bindings);
        Self {
            // The interval and the sink are set by `with_rss_logging`, because the
            // low-level constructors take no `Settings` and a signature change
            // would reach every test and example for one field.
            perf: crate::instrument::Metrics::new(),
            overlay: false,
            overlay_lines: Vec::new(),
            // The animation the window runs, and the clock it counts on. The
            // configuration is handed over by the caller, and until it is,
            // **nothing animates**.
            animator: crate::motion::Animator::new(crate::motion::MotionConfig::none()),
            mouse: crate::mouse::MouseConfig::default_for_tests(),
            // The motion throttle and the clock it counts on. The limiter's
            // rate is replaced by `with_mouse_config`, which is where the
            // real settings arrive.
            motion_limiter: crate::mouse::MotionLimiter::default_for_tests(),
            // The paste settings and the paste that is waiting for an answer.
            // Both are replaced by `with_paste_config` and by the paste
            // itself.
            paste_config: crate::paste_dialog::PasteConfig::default_for_tests(),
            pending_paste: None,
            pending_suggestion: None,
            pending_ai_action: None,
            command_palette: None,
            ai_provider: None,
            ai_auditor: None,
            ai_answer: None,
            ai_requests: std::collections::HashMap::new(),
            mcp_waits: Vec::new(),
            mcp_input_marks: std::collections::HashMap::new(),
            mcp_activity: crate::mcp_activity::ActivityLog::new(),
            next_ai_request_id: 1,
            ai_subject: None,
            pending_ai_context: None,
            osc52_policy: crate::osc52::Osc52Policy::default_for_tests(),
            pending_osc52: None,
            copy_config: CopyConfig::default_for_tests(),
            pending_copy: None,
            motion_clock: Instant::now(),
            held_button: None,
            held_pane: None,
            held_cell: None,
            clipboard: Box::new(crate::clipboard::UnavailableClipboard::because(tr!(
                "status.clipboard-not-installed"
            ))),
            selection: None,
            selection_pane: None,
            selection_drag: None,
            macro_press: None,
            selection_clicks: None,
            selection_by_click: false,
            // The **schema's** own default, read the way the caret's settings
            // are read in the constructor.
            selection_word_chars: emuterra_session::Settings::default()
                .str_or_default("terminal.double_click_word_chars")
                .to_string(),
            copy_mode: None,
            copy_mode_enabled: emuterra_session::Settings::default()
                .bool_or_default("terminal.copy_mode_keys"),
            pending_text: None,
            last_scrollback_fault: None,
            zoom_pending: None,
            menu_proof_frames: None,
            menu_bar_proof_frames: None,
            panel_proof_frames: None,
            selection_proof_frames: None,
            pending_demo_state: None,
            demo_attempts: 0,
            shot: None,
            shot_deferred: 0,
            readback_capture: None,
            dpi_capture: None,
            scroll_proof: None,
            last_viewport: 0,
            zoom_proof_frames: None,
            zoom_readback_frames: None,
            zoom_before_pt: 0.0,
            zoom_after_pt: 0.0,
            zoom_chrome_before: None,
            zoom_ink_before: 0,
            zoom_cells_before: (0, 0),
            last_render_error: None,
            first_frame_at: None,
            metrics_report: None,
            ssh_config_path: None,
            typed_ssh_pending: None,
            save_offers_waiting: Vec::new(),
            save_offer_ready: None,
            offered_session: None,
            typed_ssh_offered: std::collections::BTreeSet::new(),
            typed_ssh_capture: crate::typed_ssh_offer::PasswordCapture::new(if cfg!(windows) {
                crate::typed_ssh_offer::CapturePlatform::Windows
            } else {
                crate::typed_ssh_offer::CapturePlatform::Linux
            }),
            typed_ssh_password: None,
            typed_ssh_command_line: None,
            typed_ssh_last_scanned_position: None,
            typed_ssh_scan_pending: false,
            typed_ssh_last_output_at: None,
            blank_grid: None,
            // The engine is here and **no definition is shipped**. `main()`
            // leaves it `None` and passes no spans, so the window behaves
            // exactly as it does without highlighting.
            syntax: crate::syntax::Definition::none(),
            syntax_options: HighlightOptions::default(),
            syntax_caches: Vec::new(),
            bookmark_syntax: BTreeMap::new(),
            // No startup macro is playing: a session opens, and only then is
            // the bookmark's sealed macro opened.
            startup_macro: None,
            // No macro directory, no recording, no macro and no playback
            // until the caller names the directory and something is recorded.
            macro_dir: None,
            macro_recorder: None,
            macro_recorded_panes: std::collections::HashMap::new(),
            macro_names: Vec::new(),
            macro_selected: None,
            macro_edit: None,
            macro_steps: None,
            macro_export: None,
            macro_playback: None,
            last_rss_log: None,
            rss_log_every: std::time::Duration::ZERO,
            // No proof is armed, so nothing has to settle until one is.
            settle: Settle::default(),
            settle_ms: PROOF_SETTLE_MS,
            zoom_settle: None,
            zoom_text_before: GridSubject::EMPTY,
            zoom_probe: None,
            zoom_atlas_before: None,
            rss_sink: None,
            // No settings file until `main.rs` hands one over, no drag in
            // progress, and the default arrow.
            settings_path: None,
            live_connect: None,
            // The scheduled update check: no window asks
            // on its own until `main.rs` hands over the file its attempts are
            // remembered in, and no window reaches a server through a door a proof
            // has not named.
            update_schedule: None,
            update_starter: None,
            recent_connections: Vec::new(),
            geometry_path: None,
            geometry_watch: crate::geometry::GeometryWatch::default(),
            pump_rotor: 0,
            settings_watch: SettingsFileWatch::default(),
            bookmarks_watch: FileChangeWatch::default(),
            sidebar_restore: 0.0,
            sidebar_auto_collapsed: false,
            sidebar_manual_narrow: false,
            sidebar_was_narrow: None,
            drag_from: None,
            drag_start_width: 0.0,
            tree_thumb_grab: 0.0,
            touchpad_rest: 0.0,
            drag_split: None,
            drag_start_ratio: None,
            // `keyboard.broadcast_enter_only` is the schema's own default, read the way
            // every other preference here is.
            broadcast: false,
            // The set starts **empty** because the window has no tabs yet;
            // every tab that opens adds itself (`add_pane`). A window built with
            // `with_session` starts with that session's tab selected.
            broadcast_tabs: std::collections::BTreeSet::new(),
            // The window opens on its ordinary view; the grid is a mode a person
            // asks for.
            view: crate::tile_view::ViewMode::Normal,
            tile_page_hold: None,
            // The strip is at its first tab until a wheel or an arrow moves it.
            tab_scroll: 0,
            tab_scroll_hold: None,
            broadcast_enter_only: emuterra_session::Settings::default()
                .bool_or_default("keyboard.broadcast_enter_only"),
            // The synchronised scrolling is empty until the broadcast is turned
            // on, and there is no source until then either — spelled out in
            // **both** constructors for the reason `broadcast` is.
            scroll_sync: crate::scroll_sync::ScrollSync::new(),
            scroll_source: None,
            cursor_icon: crate::splitter::PointerIcon::Default,
            // The URL rules, in **both** constructors. A field initialised in
            // only one of them is one value in one constructor and whatever the
            // struct default is in the other — the same reason `broadcast` is
            // spelled out twice.
            hover_url: None,
            url_modifier: crate::urls::UrlOpenModifier::Ctrl,
            url_underline: true,
            url_opener: std::sync::Arc::new(crate::urls::NoOpener),
            file_opener: std::sync::Arc::new(crate::urls::NoFileOpener),
            system_bell: || {},
            // The diagnostics panel is closed until a person opens it, and
            // the findings are read when it opens.
            diagnostics: None,
            // The **Keybindings page** is closed until a person opens it,
            // and the table is read when it opens.
            keybindings_page: None,
            // The command list is a **page** now, and it is closed until a
            // person opens it.
            commands_page: None,
            commands_behind: None,
            help_behind: None,
            diagnostics_behind: None,
            // No notice is on the screen until a fact happens, and the
            // clock is the system's until the caller hands over its own.
            notices: crate::notice::NoticeStack::new(),
            undo_delete: None,
            notice_clock: std::sync::Arc::new(crate::host_details_dialog::SystemClock::new()),
            chord_pending: None,
            // The shell-integration panel is closed until a person opens it,
            // and the world it works in is the one the caller handed over.
            shell_integration: None,
            shell_env: None,
            title,
            metrics,
            local_shell_plan: crate::session::ShellPlan {
                program,
                ..Default::default()
            },
            local_shell_choices: crate::session::local_shell_choices(),
            local_shell_choice_selected: 0,
            local_shell_choice_open: false,
            // The schema's bounds, in **both** constructors — a field
            // initialised in only one of them is one value in one constructor
            // and the default in the other.
            terminal_config: emuterra_termcore::TerminalConfig::default(),
            faces,
            font_families: crate::fonts::LazyFamilies::new(),
            bindings,
            max_fps,
            window: None,
            // No tab and no pane: the window opens with a session (or with the
            // Home tab), and both are added by the caller.
            tabs: Vec::new(),
            closed_tabs: tabs::ClosedTabHistory::default(),
            pane_ids: crate::pane_tree::PaneIds::new(),
            tab_ids: crate::tabs::TabIds::new(),
            pending_ipc_tabs: Vec::new(),
            prompt_pending: Vec::new(),
            pending_targets: Vec::new(),
            pending_titles: Vec::new(),
            pending_journal_action: None,
            prompt_events: Vec::new(),
            pending_pane_request: None,
            window_registry: None,
            window_id: None,
            move_targets: Vec::new(),
            split_bookmarks: Vec::new(),
            split_bookmark: None,
            close_confirmed: false,
            close_scope: CloseScope::Window,
            quit_confirmed: false,
            layout_frozen: false,
            confirm_close_with_sessions: false,
            // The layout file: the facts are the schema's own defaults until
            // the caller hands over the ones it resolved, and the sink is
            // empty until the caller gives the window a way to write the file.
            layout_config: crate::layout::LayoutConfig::default(),
            layout_debounce: crate::layout::Debounce::new(emuterra_session::defaults::default_i64(
                "ui.layout_save_debounce_ms",
            ) as u64),
            layout_sink: None,
            pending_placeholders: Vec::new(),
            panes: Vec::new(),
            active_tab: 0,
            // The strip has no cursor until it has the keyboard.
            tab_cursor: None,
            side_tab_cursor: 0,
            // The side panel has no keyboard until it is entered.
            panel_cursor: chrome::PanelKeyboard::default(),
            panel_awaits_rows: false,
            connector: None,
            prompt_details: false,
            credential_cache: None,
            opened: None,
            opening: None,
            // No connector means no worker to ask, so the bridge is made by
            // `on_open_session` — the one place a worker can arrive.
            prompts: None,
            prompt_open: None,
            parked: None,
            observer: None,
            note: String::new(),
            opening_note: None,
            // No note has been said yet: the **Details** cell is not drawn
            // until there is something to read.
            status_log: crate::status_details::StatusLog::new(),
            note_seen: std::cell::RefCell::new(None),
            note_kept: String::new(),
            // The **renderer's** fallback: `None` until a window's own surface
            // refuses, and then the sentence the window says once.
            renderer_fallback: None,
            // The **settings'** own fault, and the only one the window knows
            // about on its own: the schema refused a binding the file named.
            binding_fault,
            // No transient note and no lifetime until a caller hands one over.
            // `with_note_ms` is what reads `ui.note_ms`; a `Default` here would be a
            // second place the number lives.
            note_expiry: None,
            // The **catalogue's** own gap, until there is one.
            language_note: None,
            note_ms: 0,
            focused_image: None,
            image_quads: Vec::new(),
            image_anchors: Vec::new(),
            image_placeholders: Vec::new(),
            image_config: crate::images::ImageConfig::from_settings(
                &emuterra_session::Settings::default(),
            ),
            // The schema's own caret settings, and the window focused, and the
            // clock started now — so the first period is lit.
            caret: crate::cursor::CursorConfig::from_settings(
                &emuterra_session::Settings::default(),
            ),
            last_input: std::time::Instant::now(),
            last_scroll: None,
            scrollbar_shown: false,
            focused: true,
            cursor_lit: true,
            caret_only_frame: false,
            frame_cache: None,
            bell_flash_pending: false,
            chrome_builds: 0,
            frame_clock: String::new(),
            last_drawn_clock: String::new(),
            last_drawn_redraws: 0,
            applied: Vec::new(),
            applied_pixels: Vec::new(),
            mods: winit::keyboard::ModifiersState::empty(),
            // The two scrolling keys, read from the **schema** rather than typed here. A
            // caller with a `Settings` replaces them through `with_scroll_on_output` /
            // `with_scroll_on_keystroke`; a caller without one gets what this project
            // ships, which is what `Settings::default()` says.
            scroll_on_keystroke: emuterra_session::Settings::default()
                .bool_or_default("terminal.scroll_on_keystroke"),
            scroll_on_output: output_scroll_from_settings(&emuterra_session::Settings::default()),
            verify_frames: None,
            verify_frames_was: 0,
            redraw_requests: 0,
            connecting: 0,
            frames_asked: 0,
            ticks: 0,
            dump_grid: false,
            filter: crate::field::Field::default(),
            filter_pointer_click: crate::field::ClickStreak::default(),
            filter_open: false,
            // The facts and the mode are replaced by `with_host_facts` and
            // `with_filter_mode`, which is where the real ones arrive: the
            // window owns no settings and reads no files of its own.
            host_facts: Vec::new(),
            filter_mode: emuterra_session::filter::FilterMode::default(),
            filtered_rows: None,
            search_view: crate::sidebar_filter::SearchView::default(),
            bookmarks_damage: None,
            bookmarks_empty: None,
            search: crate::field::Field::default(),
            search_pointer_click: crate::field::ClickStreak::default(),
            search_open: false,
            searcher: None,
            search_matches: Vec::new(),
            search_at: None,
            search_rows_read: 0,
            search_pruned_at: 0,
            // No panel, scrolled to the top, and an About panel the caller has not
            // filled in — `with_about` is how it gets its facts.
            modal: None,
            modal_return_focus: None,
            popup_help_overrides: BTreeMap::new(),
            popup_disclosure_overrides: BTreeMap::new(),
            // A panel is a **sheet** until a page opens one — the four
            // questions are sheets, and the ten forms that became pages are
            // not.
            panel_container: PanelContainer::Sheet,
            modal_scroll: 0,
            modal_icon: crate::icons::IconId("info"),
            dialog_windows: false,
            dialog_open: false,
            dialog_requests: Vec::new(),
            dialog_last: None,
            dialog_geom: None,
            modal_origin: None,
            modal_drag: None,
            modal_resize: None,
            // The updater knows nothing until the panel is opened, and the
            // panel is opened by the person's own row.
            update: None,
            sudo_opening: None,
            crash: None,
            // No first-run steps, because the window was not told about them —
            // `with_onboarding` is how they arrive.
            onboarding: crate::onboarding::Onboarding::default(),
            settings: emuterra_session::Settings::default(),
            settings_page: crate::settings_page::SettingsPage::new(),
            // The page's tab is not in the strip until it is opened, and
            // nothing is behind it yet.
            settings_tab: false,
            files_tab: false,
            // The Help page's tab is not in the strip until it is opened, and
            // nothing is behind it yet.
            help_tab: false,
            help_page: crate::help_page::HelpPage::new(),
            help_pointer_click: crate::field::ClickStreak::default(),
            settings_behind: None,
            // The **form page**'s terminal — the pane behind the page that
            // is showing.
            form_behind: None,
            form_return_tab: None,
            modal_results: Vec::new(),
            // No host panel and nowhere to get one from, until a caller hands
            // the source over (`with_host_source`).
            host_panel: None,
            // The sheet goes with the panel — opened with it, cleared by
            // `close_modal` with it.
            session_sheet: None,
            // The syntax editor's draft, opened with its panel and cleared by
            // `close_modal` with it.
            syntax_editor: None,
            host_source: None,
            // The **Hosts page**, the import checklist and the rotation
            // are all closed until they are opened.
            hosts_page: None,
            hosts_behind: None,
            keybindings_behind: None,
            import_list: None,
            pending_keybinding_reset: None,
            conflict_dialog: None,
            files_engaged: false,
            conflict_dismissed: Vec::new(),
            transfer_confirm: None,
            move_batches: Vec::new(),
            pending_move: None,
            question_connections: Default::default(),
            when_done_panes: Default::default(),
            when_done_armed: false,
            files_layout_drag: None,
            sidebar_queue_focus: false,
            sidebar_done_seen: std::cell::RefCell::default(),
            demo_fixed_remote: false,
            speed_dialog: false,
            tree_prompt: None,
            connect_editing: None,
            // The two preset forms are closed until they are opened.
            preset_save: None,
            preset_new: None,
            // The step that asks where the hosts come from is closed until
            // it is opened.
            import_source: None,
            export_dialog: None,
            rotation: None,
            rotation_worker: None,
            remote_keys: None,
            // The vault's unlock is not running until a person asks for it.
            vault_unlock: None,
            // The parallel dialog is closed until it is opened, and the
            // runner is nobody's until a caller hands one over.
            parallel: None,
            parallel_worker: None,
            kept_parallel: None,
            kept_rotation: None,
            parallel_runner: None,
            parallel_setup: crate::parallel_dialog::ParallelSetup::from_defaults(),
            keygen_worker: None,
            local_files: crate::local_files::LocalFiles::default(),
            keygen_defaults: crate::keygen_dialog::Defaults::default(),
            host_picker: None,
            tree_reload: None,
            rotation_source: None,
            // The Connect dialog starts with the schema's own defaults
            // until a caller hands over the person's.
            connect_defaults: crate::connect_dialog::Defaults::default(),
            key_setup: None,
            key_batch: None,
            folder_key_panel: None,
            chrome,
            // The interface's runtime zoom starts at the person's own scale, and the
            // window's own factor is not known until one exists — `apply_scale` writes
            // it. No zoom has been asked for, so the factor is one and the chrome above
            // is `ui.ui_scale`'s own answer.
            chrome_zoom: 1.0,
            surface_scale: 1.0,
            // Nothing has been clicked yet, and `Focus::Terminal` is the window's default:
            // the first chord a person presses zooms the terminal they are looking at.
            zoom_focus: crate::mouse::ZoomTarget::Terminal,
            toolbar: toolbar_buttons(),
            // **No pane yet.** `new()` spawns its shell in `open()`, once the window
            // exists and its size is known — a pane created here would have to guess
            tree: vec![TreeRow {
                depth: 0,
                label: path_label.clone(),
                kind: crate::chrome::RowKind::Local,
                connected: true,
                icon: None,
                badges: Vec::new(),
                tags: Vec::new(),
            }],
            path_label,
            session_failed: false,
            side_tab: chrome::SideTab::Sessions,
            // The SFTP side tab. The pane is **None** until the tab is
            // opened, and the settings are the schema's own defaults until
            // the caller hands over the ones it read.
            sftp: None,
            sftp_owner: None,
            sftp_stash: std::collections::HashMap::new(),
            sftp_settings: crate::sftp_pane::SftpSettings::default(),
            sftp_state: emuterra_session::sftp_state::SftpState::new(),
            sftp_parent_key: None,
            sftp_refresh_key: None,
            sftp_details_open: false,
            files_after_connect: Vec::new(),
            sftp_last_phase: crate::file_state::LoadPhase::Idle,
            sftp_select_all_key: None,
            type_ahead: crate::type_ahead::TypeAhead::default(),
            sftp_path_key: None,
            sftp_focus: false,
            sftp_path_focus: false,
            sftp_path_field: crate::field::Field::default(),
            sftp_path_anchor: None,
            sftp_path_click: crate::field::ClickStreak::default(),
            files_path_field: crate::field::Field::default(),
            files_path_anchor: None,
            files_path_click: crate::field::ClickStreak::default(),
            files_path_edit: None,
            sftp_pick: None,
            // No dialog until the program hands over the system's picker.
            file_picker: std::sync::Arc::new(crate::file_dialog::NoPicker),
            sftp_planned: Vec::new(),
            sftp_open_after_fetch: None,
            sftp_view: None,
            // The tunnels panel: no tunnels and no worker until a caller
            // installs a driver.
            tunnel_panel: crate::tunnel_panel::TunnelPanel::new(Vec::new()),
            macro_scroll: 0,
            files_seen_cursors: (None, None),
            tunnels: None,
            // The tunnels' door: no driver until a caller hands one over.
            tunnel_driver: None,
            // The tunnels' actions: no form, no question, no store and the
            // schema's own defaults.
            tunnel_form: None,
            tunnel_edit: None,
            tunnel_question: None,
            tunnel_store: None,
            tunnel_default_bind: String::new(),
            tunnel_drag: None,
            tree_drag: None,
            tree_sort: emuterra_session::tree_order::TreeSort::Manual,
            tree_state_path: None,
            tree_state_saved: Vec::new(),
            bookmark_tunnels: std::collections::HashMap::new(),
            tunnel_expose_warning: true,
            // The serial console: no devices and the schema's own rules
            // until a caller hands them over.
            serial_targets: Vec::new(),
            serial_setup: crate::serial_transport::SerialSetup::from_settings(
                &emuterra_session::Settings::default(),
                std::path::Path::new(""),
            ),
            // The Files tab. The tab is **None** until it is opened, and its
            // panel is not on screen either.
            files: None,
            files_behind: None,
            files_drag: None,
            files_since: None,
            files_copy_key: None,
            files_move_key: None,
            files_rename_key: None,
            files_refresh_key: None,
            files_new_folder_key: None,
            files_delete_key: None,
            files_page_new_folder_key: None,
            files_page_delete_key: None,
            files_select_next_key: None,
            sftp_float: None,
            sftp_column_drag: None,
            sftp_path_pending_typed: None,
            files_path_pending_typed: None,
            path_completion: None,
            files_column_drag: None,
            files_queue_column_drag: None,
            sftp_copy_key: None,
            sftp_rename_key: None,
            sftp_delete_key: None,
            files_sync_key: None,
            files_hidden_key: None,
            files_filter_key: None,
            files_select_all_key: None,
            files_invert_key: None,
            files_copy_selection_key: None,
            files_paste_key: None,
            sync_panel: None,
            sync_worker: None,
            edit_workers: Vec::new(),
            edit_next_id: 0,
            edit_conflicts: std::collections::VecDeque::new(),
            edit_asking: None,
            edit_ask_owner: None,
            queue_workers: Vec::new(),
            queue_stream_opener: None,
            queue_shared: None,
            queue_worker_seq: 0,
            queue_finished: Default::default(),
            queue_reported: Default::default(),
            drop_prompt: None,
            drag_files: Default::default(),
            drop_name: None,
            edit_cache: std::path::PathBuf::new(),
            state_paths: None,
            edit_panel: None,
            edit_panel_from_sftp: false,
            file_ops: None,
            file_ops_owner: None,
            file_ops_stat: None,
            file_ops_from_sftp: false,
            hits: None,
            cursor: None,
            drop_anchor: None,
            hovered: None,
            demo_hover: None,
            pressed: None,
            middle_press_on_terminal: false,
            on_click: None,
            last_click: None,
            double_click_ms: None,
            // The tree is published only when a screen reader asks for it, and
            // the adapter is made only when the setting says the tree is wanted
            // at all.
            a11y: None,
            a11y_active: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            screen_reader: crate::a11y::ScreenReader::default(),
            a11y_proxy: None,
            ipc: None,
            ipc_wakeup: None,
            all_rows: Vec::new(),
            collapsed: Vec::new(),
            selected_row: None,
            search_row: 0,
            tree_scroll: 0.0,
            focus: Focus::Terminal,
            filter_pointer_anchor: None,
            settings_pointer_anchor: None,
            settings_pointer_click: crate::field::ClickStreak::default(),
            closing_requested: false,
            last_size: (0, 0),
            context: None,
            context_pane: None,
            context_tab: None,
            context_tunnel: None,
            context_macro: None,
            split_local: false,
            context_split_pane: None,
            // The point the menu was opened at — the place the *Select
            // Word* and *Select Line* rows select at.
            context_point: None,
            // The menu bar's drop-down and the sidebar edge's tooltip. Both start
            // closed — a window that opened with a panel over it would be a window
            // nobody could use.
            menu_bar: None,
            menu_bar_opened_by_hover: false,
            edge_hover_since: None,
            badge_tooltip: crate::badge_tooltip::BadgeTooltip::new(),
            host_tooltip: crate::badge_tooltip::BadgeTooltip::new(),
            setting_tooltip: crate::badge_tooltip::BadgeTooltip::new(),
            host_summary_source: None,
            host_summary_cache: std::sync::Mutex::new(None),
            tooltip_delay_ms: 500,
        }
    }
}
impl TerminalApp {
    /// The selection follows an **opened** tab: a new tab is selected, because the
    /// default is "every tab receives" and a new session that silently did not
    /// would be the one tab the person forgot to add.
    pub(super) fn tab_opened(&mut self, tab: usize) {
        self.broadcast_tabs.insert(tab);
    }

    /// The selection follows a **closed** tab: the tab leaves the set and every tab
    /// behind it shifts down by one, so the numbers keep naming the same sessions.
    pub(super) fn tab_closed(&mut self, tab: usize) {
        let mut next = std::collections::BTreeSet::new();
        for selected in std::mem::take(&mut self.broadcast_tabs) {
            if selected < tab {
                next.insert(selected);
            } else if selected > tab {
                next.insert(selected - 1);
            }
        }
        self.broadcast_tabs = next;
    }

    // -- the tile view and MultiExec ------------------------------

    /// The window's **view mode**: the ordinary window, or the grid.
    pub fn view(&self) -> &ViewMode {
        &self.view
    }
}
impl TerminalApp {
    /// Opens or closes **MultiExec** — the toolbar's *MultiExec* button.
    ///
    /// Opening selects **every tab**, turns the broadcast on and picks the
    /// smallest preset that holds them all, on the page of the tab being looked
    /// at. The previous view, the previous broadcast and the previous selection
    /// are remembered; closing restores the view and turns the broadcast off,
    /// while the selection — including a tile the person excluded — stays.
    pub fn toggle_multi_exec(&mut self) -> bool {
        if self.multi_exec() {
            return self.close_tiles();
        }
        self.open_multi_exec();
        true
    }

    /// Opens MultiExec. Public so a test can enter the mode without a toolbar.
    pub fn open_multi_exec(&mut self) -> bool {
        // From the plain tile view the grid's own *previous* is the view to come
        // back to; from the ordinary window it is the ordinary window itself.
        let previous = match &self.view {
            ViewMode::Tiles(tiles) => (*tiles.previous).clone(),
            ViewMode::Normal => ViewMode::Normal,
        };
        let previous_broadcast = self.broadcast;
        let previous_selection = self.broadcast_tabs.clone();
        let mut tiles = TileView::new(TileLayout::for_count(self.tabs.len()), previous);
        tiles.multi = true;
        tiles.previous_broadcast = previous_broadcast;
        tiles.previous_selection = previous_selection;
        let active = self.active_session_tab().unwrap_or(0);
        tiles.page = tiles.page_of(active);
        self.view = ViewMode::Tiles(tiles);
        // Only **connected** sessions take part; a failed or
        // waiting tab would otherwise be counted in "BROADCAST: N tabs".
        self.broadcast_tabs = (0..self.tabs.len())
            .filter(|tab| {
                self.tabs
                    .get(*tab)
                    .and_then(|t| self.pane_index_of(t.focused))
                    .and_then(|i| self.panes.get(i))
                    .is_some_and(|p| p.tab.connected && !p.session.is_eof())
            })
            .collect();
        self.broadcast = true;
        self.note = tr!("status.multi-exec-on", "count" => &self.broadcast_tabs.len().to_string());
        // A broadcast that scrolled nothing would be half the mode the person
        // asked for; the same call `Ctrl+Shift+B` makes.
        self.start_scroll_sync();
        self.view_changed();
        true
    }
}
impl TerminalApp {
    /// What entering or leaving the grid changes besides the mode itself.
    ///
    /// The programs are given the rectangles they are now drawn in — through
    /// [`Self::apply_size`], which tells only the panes whose grid changed, so a
    /// tab that was already at that size raises no `SIGWINCH`. Nothing else is
    /// touched: no tab, pane, session or line of scrollback moves.
    pub(super) fn view_changed(&mut self) {
        self.tile_page_hold = None;
        let size = self.size_now();
        if size.0 > 1 && size.1 > 1 {
            self.apply_size(size);
        }
        // The selection is clamped to the tabs that exist: a tab that closed
        // while the grid was up leaves nothing stale behind.
        let count = self.tabs.len();
        self.broadcast_tabs.retain(|tab| *tab < count);
        // The page is clamped for the same reason, so a page past the end cannot
        // be the one the next frame draws.
        if let Some(tiles) = self.view.tiles_mut() {
            tiles.page = tiles.page.min(tiles.pages(count) - 1);
        }
        self.scroll_active_tab_into_view();
        self.request_redraw();
    }
}
impl TerminalApp {
    /// Hands the window the **clock** the notices' ages are measured on.
    ///
    /// The window's **own** clock, and the caller's — so a test can **step**
    /// it and a notice's lifetime is an assertion and not a sleep.
    ///
    /// ## Why the window asks for one and does not read the system's
    ///
    /// Because a test that waits for a notice to end is a test that is slow,
    /// and flaky on a loaded machine. The clock is the same abstraction the
    /// password's reveal and the clipboard's clearing are measured on
    /// ([`crate::host_details_dialog::Clock`]), and the notice is the third
    /// thing in the window that has a lifetime.
    pub fn with_clock(
        mut self,
        clock: std::sync::Arc<dyn crate::host_details_dialog::Clock>,
    ) -> Self {
        self.notice_clock = clock;
        self
    }

    /// Hands the window the way to **re-read the tree**.
    ///
    /// The tree is the caller's — the window owns no file — and an import
    /// changes it. So the caller hands over a way to build it again, and the
    /// window asks for it after an import: a host that was imported and does
    /// not appear in the sidebar is an import that did not happen.
    ///
    /// The **serial devices** come back with the tree: they are part of the
    /// same list, and a device that the tree names and the window cannot open
    /// is a row that lies.
    pub fn with_tree_reload<F>(mut self, reload: F) -> Self
    where
        F: Fn() -> (
                Vec<TreeRow>,
                Vec<HostFacts>,
                Vec<crate::serial_transport::SerialTarget>,
            ) + Send
            + Sync
            + 'static,
    {
        self.tree_reload = Some(Box::new(reload));
        self
    }

    /// Hands the window where the **rotation** gets its facts from.
    ///
    /// The same reason as [`TerminalApp::with_host_source`]: the window owns
    /// no file and no store of its own, so the caller reads the settings and
    /// the paths and hands them over.
    pub fn with_rotation_source(mut self, source: crate::rotate_dialog::RotationSource) -> Self {
        self.rotation_source = Some(source);
        self
    }

    /// Hands the window what the **Connect dialog** starts with.
    ///
    /// The port, the auth mode and the "remember a password" switch are the
    /// **person's** settings, so the caller reads them and hands them over — the
    /// same arrangement as [`TerminalApp::with_host_source`] and
    /// [`TerminalApp::with_rotation_source`].
    pub fn with_connect_defaults(mut self, defaults: crate::connect_dialog::Defaults) -> Self {
        self.connect_defaults = defaults;
        self
    }
}
impl TerminalApp {
    /// Hands the Home tab the path its host count came from.
    ///
    /// Public because the path is the **caller's**: `main.rs` resolved
    /// `--ssh-config` into a `PathBuf` and read the tree out of it, and this is the
    /// only way the window can name the file honestly. Without it the Home page counts
    /// the hosts and leaves the source out, rather than claiming a path it never read.
    pub fn with_ssh_config_path(mut self, path: impl Into<String>) -> Self {
        let path = path.into();
        self.ssh_config_path = (!path.trim().is_empty()).then_some(path);
        self
    }

    /// Hands the window the `settings.toml` it may **write**.
    ///
    /// `main.rs` passes the very file it loaded the settings from, so a sidebar width
    /// dragged in the window and a key set by `emt config set` are the same bytes in
    /// the same file. An application built without this — every test that is not about
    /// persistence — still resizes; [`Self::persist`] says in the note that the width is
    /// not being remembered, which is the only honest thing it can say.
    /// The **picker** the window asks.
    ///
    /// The operating system's own dialog is the real one; a **test's** answers
    /// without asking anybody. The window asks **this**, so the download and
    /// the upload can be proved without a display server and without a person
    /// — and so that the flow's own answer is the seam's answer.
    pub fn with_file_picker(
        mut self,
        picker: std::sync::Arc<dyn crate::file_dialog::FilePicker>,
    ) -> Self {
        self.file_picker = picker;
        self
    }

    /// Whether this window's picker shows the operating system's dialog.
    #[doc(hidden)]
    pub fn file_picker_opens_system_dialog(&self) -> bool {
        self.file_picker.opens_system_dialog()
    }

    /// The person's directories: the journal, the edit copies, the syntax
    /// definitions, the home folder.
    ///
    /// The shipped binary hands them over. A window without them has none,
    /// and what needs one says so or uses nothing.
    pub fn with_state_paths(mut self, paths: emuterra_session::Paths) -> Self {
        self.edit_cache = paths.cache.join("edit");
        if self.keygen_defaults.path.is_empty() {
            self.keygen_defaults.path =
                emuterra_core::keygen_file::default_path(&self.keygen_defaults.key_type)
                    .map(|path| path.to_string_lossy().into_owned())
                    .unwrap_or_default();
        }
        self.state_paths = Some(paths);
        self
    }

    /// The transfer journal: the setting's file, else the one in the person's
    /// cache. Empty when the window has neither.
    pub(crate) fn journal_path(&self) -> std::path::PathBuf {
        let configured = self.settings.str_or_default("transfer.journal_path").trim();
        match &self.state_paths {
            Some(paths) => paths.transfers_journal(&self.settings),
            None => std::path::PathBuf::from(configured),
        }
    }

    /// The settings a transfer worker is started with: they name the journal.
    pub(crate) fn worker_settings(&self) -> emuterra_session::Settings {
        let mut settings = self.settings.clone();
        let journal = self.journal_path();
        if !journal.as_os_str().is_empty() {
            // The key takes any path; a refusal would leave the journal off.
            let _ = settings.set("transfer.journal_path", &journal.to_string_lossy());
        }
        settings
    }

    /// Every file and folder the window writes to, or lists, without having
    /// been told where by a setting. Empty means the window has none.
    #[doc(hidden)]
    pub fn default_state_paths(&self) -> Vec<(&'static str, std::path::PathBuf)> {
        vec![
            ("edit cache", self.edit_cache.clone()),
            ("transfer journal", self.journal_path()),
            ("syntax definitions", self.syntax_dir()),
            ("local pane", self.local_start_dir()),
            ("new key file", self.keygen_defaults.path.clone().into()),
        ]
    }

    pub fn with_settings_path(mut self, path: impl Into<std::path::PathBuf>) -> Self {
        let path: std::path::PathBuf = path.into();
        // **The one place a settings path enters this window**, so the page names the
        // file it writes and writes it. Two paths — one here, one handed to
        // `with_settings` — would be the same fact twice with nothing keeping them
        // together, and the page would print one file and write the other.
        self.popup_help_overrides = read_popup_help_overrides(&path);
        self.popup_disclosure_overrides = read_popup_disclosure_overrides(&path);
        self.recent_connections =
            emuterra_session::recent_connections::RecentConnectionStore::new(&path)
                .load()
                .unwrap_or_default();
        self.settings_path = Some(path);
        self
    }

    /// Hands the window the file its **scheduled update checks** are remembered
    /// in.
    ///
    /// `main.rs` passes `paths.update_check_file()`. The scheduler is armed here
    /// and **nowhere else**: a window that was never handed a file asks nobody on
    /// its own, because a program that checked on a timer it could not remember
    /// would check on every start.
    pub fn with_update_check_file(mut self, path: impl Into<std::path::PathBuf>) -> Self {
        self.update_schedule = Some(crate::update_schedule::Scheduler::new(path));
        self
    }

    /// Hands the window the **door a scheduled check goes out through**.
    ///
    /// A proof of the schedule counts the requests and answers them from a
    /// channel of its own, so that the flow is proved with **no server behind it**
    /// — the same reason [`Self::with_file_picker`] exists.
    pub fn with_update_starter(mut self, starter: crate::update_schedule::Starter) -> Self {
        self.update_starter = Some(starter);
        self
    }

    /// Hands the window the `window.toml` it reads and writes.
    ///
    /// `main.rs` passes `paths.window_geometry_file()` from the paths it
    /// **composed**: for a capture, that is the capture directory's file. The
    /// window then neither opens at the developer's remembered size nor
    /// overwrites the person's own geometry — the same rule
    /// [`Self::with_settings_path`] follows for the settings, applied to the
    /// window's own file.
    pub fn with_geometry_path(mut self, path: impl Into<std::path::PathBuf>) -> Self {
        self.geometry_path = Some(path.into());
        self
    }
}
impl TerminalApp {
    /// Writes one setting the way `emt config set` does.
    ///
    /// ## Why `Settings::update` and not `Settings::save`
    ///
    /// Because `update` is **the CLI's own call** (`crates/emuterra-cli/src/cmd_config.rs`):
    /// it loads the file, takes the file lock, sets one key and writes. A window that wrote
    /// the file its own way would race the CLI — two processes each holding a copy of the
    /// settings and each writing all of them back — and the loser's write would silently
    /// undo the winner's key.
    ///
    /// ## No path, no write
    ///
    /// An application built without a settings path says *"settings not saved: no settings
    /// file"* in the note, and an error goes to the note too. Nothing is written anywhere
    /// else: a window that invented a path beside the real one would create a
    /// configuration file that nobody edits again, and the width would look remembered until
    /// the next start.
    ///
    /// Returns whether the write happened, because a caller that also wants to say what it
    /// did must not overwrite the **reason** with a sentence about the thing — the note is
    /// one string, and the reason is the part a person needs.
    pub fn persist(&mut self, key: &str, value: &str) -> bool {
        match self.persist_refusal(key, value) {
            Ok(()) => true,
            Err(refusal) => {
                self.note = refusal.note();
                false
            }
        }
    }

    /// Writes one setting and says what the refusal was, in the **parts**.
    ///
    /// The **parts** and not the sentence: a caller that has to **add** to the
    /// refusal (the file it tried) must not read the refusal back out of a
    /// translated sentence.
    pub(super) fn persist_refusal(
        &mut self,
        key: &str,
        value: &str,
    ) -> Result<(), SettingsRefusal> {
        let Some(path) = self.settings_path.clone() else {
            return Err(SettingsRefusal::NoFile);
        };
        emuterra_session::Settings::update(&path, key, value).map_err(|e| {
            SettingsRefusal::Refused {
                key: key.to_string(),
                reason: e.to_string(),
            }
        })
    }

    /// How many **hosts** the sidebar's tree holds, for the Home tab's count line.
    ///
    /// Over [`Self::all_rows`] and not [`Self::tree`]: the count is of the config, so
    /// it does not move when somebody filters the sidebar or collapses a folder. Only
    /// [`RowKind::Session`] rows count — a folder is a group and the local-shell row an
    /// empty tree gets is not a host either.
    pub fn host_count(&self) -> usize {
        self.all_rows
            .iter()
            .filter(|r| matches!(r.kind, crate::chrome::RowKind::Session))
            .count()
    }

    pub(crate) fn record_recent_connection(&mut self, label: &str) {
        if !self.settings.bool_or_default("ui.recent_connections") {
            return;
        }
        let Some(path) = self.settings_path.as_ref() else {
            return;
        };
        let connected_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| duration.as_secs() as i64);
        let store = emuterra_session::recent_connections::RecentConnectionStore::new(path);
        if store.record(label, connected_at).is_ok() {
            self.recent_connections = store.load().unwrap_or_default();
        }
    }

    pub(crate) fn clear_recent_connections(&mut self) {
        let Some(path) = self.settings_path.as_ref() else {
            return;
        };
        if emuterra_session::recent_connections::RecentConnectionStore::new(path)
            .clear()
            .is_ok()
        {
            self.recent_connections.clear();
        }
    }

    /// What the Home tab's content area says, or `None` when Home is not what is being
    /// shown.
    ///
    /// `None` for a window with `ui.home_tab = false` **and** for a window whose
    /// active tab is a session's, and those are different answers a caller can tell
    /// apart by [`Self::home_tab`] and [`Self::active_tab`].
    pub fn home_content(&self) -> Option<chrome::HomeContent<'_>> {
        if !self.home_tab() || self.active_tab != 0 {
            return None;
        }
        let recent = if self.settings.bool_or_default("ui.recent_connections") {
            self.recent_connections.as_slice()
        } else {
            &[]
        };
        Some(home_content(
            self.host_count(),
            self.ssh_config_path.as_deref(),
            chrome::QuickConnect::Hint,
            self.onboarding.steps(),
            recent,
            self.settings.bool_or_default("ui.recent_connections"),
        ))
    }
}
impl TerminalApp {
    /// An application over a session the **caller** has already opened.
    ///
    /// For a remote shell. Opening an SSH connection is asynchronous, and this
    /// loop must not await, so the connection is made before the loop starts and
    /// handed over here — the window then pumps it exactly as it pumps a local
    /// pty, which is the point of [`crate::transport::Transport`].
    ///
    /// The size is taken from the session's own grid rather than from the
    /// window: the connection already asked the remote for a PTY of a given
    /// size, and the first [`TerminalApp::sync_size`] corrects both sides
    /// together.
    /// Puts a **window** into the application.
    ///
    /// ## Why it is public
    ///
    /// The application creates its own window inside the event loop, and the
    /// **CPU path's** window is the one a caller cannot get any other way: it
    /// is chosen by the process-wide decision
    /// ([`crate::software::force_cpu_path`]), and a caller that wants to
    /// exercise the rules that belong to it — the rules about the image store
    /// and the atlas, which a CPU-drawn window does not have — has to be able
    /// to hand that window over.
    ///
    /// ## What it does **not** do
    ///
    /// It does not open anything: the window is the caller's, and the caller
    /// has already made it. The application's own path
    /// ([`TerminalApp::open`]) is unchanged and does not use this.
    pub fn with_window(mut self, window: Window) -> Self {
        self.window = Some(window);
        self.resolve_dialog_windows();
        self
    }

    pub fn with_session(
        title: impl Into<String>,
        session: Session,
        metrics: RenderMetrics,
        faces: Faces,
        bindings: Bindings,
        max_fps: u16,
        chrome: ChromeConfig,
    ) -> Self {
        let title = title.into();
        let path_label = title.clone();
        // The **first pane's identity**, allocated before the window is built: a pane
        // is named by its identity and not by its position.
        let mut pane_ids = crate::pane_tree::PaneIds::new();
        let first_pane = pane_ids.allocate();
        // The **first tab's identity**: the IPC names a tab by it, and an
        // identity is never reused in a process.
        let mut tab_ids = crate::tabs::TabIds::new();
        // The first pane's **origin**: a remote session came from a host and a
        // local one from the shell.
        let origin = origin_of(&session, &path_label);
        let mut app = Self::blank(
            title,
            crate::session::shell_from_environment(),
            metrics,
            faces,
            bindings,
            max_fps,
            chrome,
        );
        // One tab, holding the one pane: a session opens in a tab of its own, and a
        // cut made in it adds a pane to **this** tab.
        app.panes = vec![Pane::new(first_pane, session, path_label, None, origin)];
        app.tabs = vec![Tab::of_one(first_pane, tab_ids.allocate())];
        app.pane_ids = pane_ids;
        app.tab_ids = tab_ids;
        // The set starts with that session's tab selected.
        app.broadcast_tabs = std::iter::once(0).collect();
        // The session this application was handed is the tab being shown, and with
        // `ui.home_tab` on that is the tab **after** Home rather than tab 0. Written
        // after the struct because `home_tab()` reads `self.chrome`.
        app.active_tab = crate::tabs::tab_of_session(app.home_tab(), 0);
        app
    }

    /// What new output does to a viewport that is scrolled back.
    ///
    /// `follow` is `terminal.scroll_on_output`, and it is pushed down to **every** open pane
    /// as well as remembered for the panes still to come: the setting is the person's and the
    /// grid is per session, so a second tab that ignored it would be a window where output
    /// drags the reader in one tab and not in the other.
    pub fn with_scroll_on_output(mut self, follow: bool) -> Self {
        self.scroll_on_output = if follow {
            emuterra_termcore::OutputScroll::Follow
        } else {
            emuterra_termcore::OutputScroll::Hold
        };
        let mode = self.scroll_on_output;
        for pane in &mut self.panes {
            pane.session.terminal_mut().set_output_scroll(mode);
        }
        self
    }

    /// Whether a keystroke that reaches the shell brings the view home.
    ///
    /// The other half of [`TerminalApp::with_scroll_on_output`], and a separate call because
    /// the two keys are separate: one is about what the shell writes and the other about what
    /// the person does.
    pub fn with_scroll_on_keystroke(mut self, home: bool) -> Self {
        self.scroll_on_keystroke = home;
        self
    }
}
impl TerminalApp {
    /// Both scrolling keys at once, from a `Settings` — what `main.rs` calls.
    ///
    /// One call for the pair so that a caller cannot read one key and forget the other: the
    /// two are the same feature and shipping half of it is the window where output never
    /// moves the view and typing never brings it back.
    pub fn with_scrolling(self, scroll_on_output: bool, scroll_on_keystroke: bool) -> Self {
        self.with_scroll_on_output(scroll_on_output)
            .with_scroll_on_keystroke(scroll_on_keystroke)
    }

    /// Open the window, start the shell, and run until the window closes.
    ///
    /// The loop's own error is propagated rather than discarded: `run_app`
    /// returns `Err` when the platform refuses to run the loop at all, and
    /// silently returning `Ok` in that case would report a terminal that
    /// started and stopped cleanly when it never ran.
    ///
    /// ## Why the router and not the window
    ///
    /// Because there is **one event loop** and it may have **many windows**.
    /// The window is the application of one window; `windows.rs` is the
    /// handler that owns the loop and routes the events. With one window —
    /// all a person sees today — the two do exactly what the window did on
    /// its own.
    pub fn run(self) -> Result<(), AppError> {
        // The **router** owns the loop: the window is the application of one
        // window, and `windows.rs` is the handler that gives every event to
        // the window it belongs to. With one window the two do exactly what
        // the window did on its own.
        crate::windows::WindowRouter::run(self)
    }

    /// Where the bands go for a window of `size`.
    ///
    /// One function so that sizing the grid and painting the chrome cannot
    /// disagree: both go through [`chrome::layout`], and the only question is what
    /// window size they are handed.
    ///
    /// It used to click at fixed coordinates — `420 420` and `700 500` — and a layout
    /// change moved the grid out from under both of them, which is a script that proves
    /// the wrong thing while exiting 0.
    pub fn layout_for(&self, size: (u32, u32)) -> Layout {
        chrome::layout(size, &self.chrome)
    }

    /// The size the last frame was built at.
    ///
    /// Public for the **hit map's regions** (`--capture-hits`): a driver that
    /// wants to click the tree's *empty space* needs the sidebar's own bottom,
    /// and that is the layout's answer at the window's real size — not a
    /// number typed into a script (`ci/button-sweep.sh`).
    pub fn window_size(&self) -> (u32, u32) {
        self.last_size
    }

    /// The window's own **native handle**, when the platform has one.
    ///
    /// On Windows that is the `HWND` the window's messages are addressed to —
    /// and the display-scale capture posts `WM_DPICHANGED` to it, because that
    /// message carries a pointer into the **sender's** memory and only the
    /// window's own process can be that sender
    /// ([`crate::capture_dpi`]).
    ///
    /// `None` when there is no window (a headless test) or when the platform's
    /// handle is not a Windows one.
    #[cfg(windows)]
    pub fn native_hwnd(&self) -> Option<isize> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let window = self.window.as_ref()?;
        let handle = window.window().window_handle().ok()?;
        match handle.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
            _ => None,
        }
    }

    /// The window's own native handle: a Windows-only notion, so `None` here.
    #[cfg(not(windows))]
    pub fn native_hwnd(&self) -> Option<isize> {
        None
    }
}
impl TerminalApp {
    /// Fills the tab strip and the session tree.
    ///
    /// Takes `&mut self` rather than arguments to `new` because these are the
    /// window's **contents**: they are known when the application is assembled,
    /// which is not when it is constructed.
    pub fn with_tree(mut self, tree: Vec<TreeRow>, path_label: impl Into<String>) -> Self {
        self.all_rows = tree;
        self.tree = self.all_rows.clone();
        self.path_label = path_label.into();
        self
    }

    /// Hands the window the **hosts' facts**, for the filter's field prefixes.
    ///
    /// `user:`, `group:`, `port:` and `host:` are matched against the
    /// **resolved** values, and the window has only the tree's rows — a row
    /// says its label and nothing else. So the caller that read the hosts
    /// hands the facts over, the same way it hands over the shell and the
    /// palette.
    pub fn with_host_facts(mut self, facts: Vec<emuterra_session::filter::HostFacts>) -> Self {
        self.host_facts = facts;
        self
    }

    /// Hands the window **how** the filter matches.
    ///
    /// `ui.sidebar_filter_mode`, read by the caller that has the settings:
    /// `fuzzy` is a subsequence of the alias and `substring` is the rule.
    pub fn with_filter_mode(mut self, mode: emuterra_session::filter::FilterMode) -> Self {
        self.filter_mode = mode;
        self
    }

    /// The shell a **local** pane runs.
    ///
    /// ## Why a builder and not a constructor argument
    ///
    /// [`TerminalApp::with_session`] takes a session that is **already open**, so
    /// it has no shell to be given — and the window still opens local tabs, so it
    /// still needs to know which shell those run. The value is the one
    /// `crate::session::resolve_local_shell` answers, handed over for the reason
    /// every other value is handed over.
    ///
    /// ## Why it is **one** field
    ///
    /// The window's first pane and every pane after it run the same shell, and
    /// they used to be two fields set from two places — so a window's first tab
    /// could run a different program from its second. One field is the only way
    /// "the shell this window runs" stays one fact.
    ///
    /// ## What this builder does **not** carry
    ///
    /// The **arguments and the environment** of the shell integration: a program
    /// alone is a shell without them, and a shell without them is not integrated.
    /// A caller that has the whole plan hands it over with
    /// [`TerminalApp::with_local_shell_plan`] instead — the window's own `main`
    /// does exactly that, and the panes after the first are integrated because of
    /// it.
    pub fn with_local_shell(mut self, shell: std::ffi::OsString) -> Self {
        self.local_shell_plan = crate::session::ShellPlan {
            program: shell,
            ..Default::default()
        };
        self
    }

    /// The **whole** plan every local pane of this window is started with: the
    /// program, the arguments it is started with and the environment it is given.
    ///
    /// This is the builder the product uses, because the shell integration is
    /// **arguments and environment** — a pane that is started with the program
    /// alone runs the shell without the integration, and the terminal then does
    /// not know where its prompt is.
    pub fn with_local_shell_plan(mut self, plan: crate::session::ShellPlan) -> Self {
        self.local_shell_plan = plan;
        self
    }

    /// The **motion** this window animates with, handed over by the caller that
    /// owns the settings.
    ///
    /// The caller builds it with
    /// [`crate::motion::MotionConfig::from_settings`], which reads
    /// `ui.animations` and `ui.animation_ms` out of the schema and asks the
    /// platform whether it wants reduced motion — so the window never reads a
    /// setting and never asks the operating system on its own.
    ///
    /// A window that was **not** given a configuration animates **nothing**:
    /// the animator's own default is [`crate::motion::MotionConfig::none`], and
    /// `ui.animations` defaults to `false` in the schema — so the picture the
    /// gallery took before the wiring is the picture the window draws after it.
    pub fn with_motion(mut self, config: crate::motion::MotionConfig) -> Self {
        self.animator = crate::motion::Animator::new(config);
        self
    }

    /// Whether the window publishes an **accessibility tree**.
    ///
    /// The caller reads the setting (`ui.screen_reader`) and hands the answer
    /// over, for the reason every other value is handed over: the window owns no
    /// settings.
    ///
    /// `off` makes **no adapter at all** — the window costs nothing and a
    /// person who does not want a screen reader does not get one. The other
    /// two words make the adapter and publish the tree **when a screen reader
    /// asks for it**, so a window nobody is reading pays nothing either.
    pub fn with_screen_reader(mut self, screen_reader: crate::a11y::ScreenReader) -> Self {
        self.screen_reader = screen_reader;
        self
    }

    /// The **progress** of the window's animation — the number the panel's fade
    /// is drawn with.
    ///
    /// **1.0 when nothing is animating**, so a window that draws without
    /// starting an animation draws the **final** state: that is the whole of
    /// the reduced-motion answer, and it is why the person's own
    /// `ui.animations = false` and the operating system's own answer produce
    /// the **same** drawing.
    ///
    /// The time is handed over, so the answer is a function of the elapsed time
    /// alone — the same rule [`crate::motion::Animator`] follows.
    pub fn motion_progress(&self, now: std::time::Instant) -> f32 {
        self.animator.progress(now)
    }

    /// How long until the next frame is needed — **`None` when nothing is
    /// moving**.
    ///
    /// The window asks for a frame when this answers `Some` and for **no** frame
    /// when it answers `None`: a window that asked for a frame every tick would
    /// repaint for ever over an animation that has already finished — which is
    /// what the polish bar's criterion 6 (input→pixel under 16 ms) is measured
    /// against.
    pub fn motion_next_frame(&self, now: std::time::Instant) -> Option<std::time::Duration> {
        self.animator.until_next_frame(now)
    }

    /// The bounds every session this window opens is built with.
    ///
    /// The scrollback limit and the bound on one escape sequence, read from
    /// the schema by `crate::session::limits_from_settings` and handed over
    /// for the reason every other value is handed over.
    pub fn with_terminal_limits(mut self, limits: emuterra_termcore::Limits) -> Self {
        self.terminal_config.limits = limits;
        self
    }

    /// The whole configuration every session this window opens is built with.
    ///
    /// The product's way in: `crate::session::config_from_settings` reads the
    /// bounds, the palette and the colour policy out of the schema in one
    /// place, and the window hands the whole thing over — so a session cannot
    /// be built with the bounds from the settings and the palette from
    /// somewhere else.
    pub fn with_terminal_config(mut self, config: emuterra_termcore::TerminalConfig) -> Self {
        self.terminal_config = config;
        self
    }
}
impl TerminalApp {
    /// Installs a function that is told what the window is showing, after every
    /// frame.
    ///
    /// ## Why it exists
    ///
    /// Because the state a person sees is **not reachable from outside the event
    /// loop**: the loop owns the application while it runs, so a front-end that
    /// embeds the window cannot ask "is a panel open?".
    ///
    /// ## What it is not
    ///
    /// It is **not** a way to drive the window. It is called with `&TerminalApp`
    /// — the window's own state, read-only — and it must not block: it is on
    /// the frame's path, and a slow observer is a slow window.
    pub fn with_observer(
        mut self,
        observer: impl Fn(&TerminalApp) + Send + Sync + 'static,
    ) -> Self {
        self.observer = Some(std::sync::Arc::new(observer));
        self
    }
}
impl TerminalApp {
    /// Installs the function that opens a session by name.
    ///
    /// Without one, clicking a row in the tree does nothing but put the name in the
    /// status strip — which is a visible, honest "nothing happened" rather than a
    /// button that swallows the click.
    ///
    /// ## This is also where the prompt bridge is made
    ///
    /// One channel per window, created with the connector because a connector is the
    /// only thing that can put a worker on the other end of it. Every worker gets a
    /// **clone** of the bridge ([`TerminalApp::prompt_bridge`]) and the window keeps
    /// the inbox, so four connects in flight are four questions the window can ask
    /// apart rather than four channels it has to keep in step.
    /// The cache the connector pins credentials in: a closed tab releases what
    /// its session authenticated with, and the secret is zeroized with it.
    pub fn with_credential_cache(
        mut self,
        cache: std::sync::Arc<emuterra_core::password::SessionCache>,
    ) -> Self {
        self.credential_cache = Some(cache);
        self
    }
}
impl TerminalApp {
    /// Opens a session by name, on a **worker thread**.
    ///
    /// A worker because an SSH handshake takes seconds and the event loop is also
    /// what draws the word "connecting": on the main thread the window would be
    /// frozen and would show nothing at all, which is the one state that looks like a
    /// crash.
    ///
    /// The Quick-connect row's way in: a **name** and nothing else, so the target
    /// carries no overrides.
    ///
    /// ## The name is turned into a target **here**
    ///
    /// A name is one thing with three meanings — a bookmark of the person's own, an
    /// alias of `~/.ssh/config`, or an address written out (`user@host`) — and the
    /// window does not decide which it is: [`TerminalApp::target_for`] asks the
    /// core's one function. A bookmark whose name differs from its hostname therefore
    /// dials the **hostname**, and a name that is none of the three is a **refusal
    /// with a sentence** on the status strip, not a connect that fails later.
    pub(super) fn start_connecting(&mut self, name: &str) -> Result<(), String> {
        self.start_connecting_with(name, Vec::new()).map(drop)
    }

    /// [`Self::start_connecting`] with directives of the person's own, which
    /// go in front of the target's. Answers the name the connection will come
    /// back under.
    pub(super) fn start_connecting_with(
        &mut self,
        name: &str,
        directives: Vec<(String, String)>,
    ) -> Result<String, String> {
        let mut target = match self.target_for(name) {
            Ok(target) => target,
            Err(why) => {
                // The person typed something the program does not know: the
                // status strip says so, in words, and **nothing is dialled**.
                self.note = why.clone();
                self.session_failed = true;
                self.request_redraw();
                return Err(why);
            }
        };
        target.command_line.splice(0..0, directives);
        let dialled = target.name.clone();
        // The tab is titled by the **bookmark** the person opened, while
        // the pane dials the **connect target** (an alias-only bookmark points at
        // its alias, so the two differ after a rename).
        let differs = target.name != name;
        if differs {
            self.pending_titles
                .push((target.name.clone(), name.to_string()));
        }
        let started = self.start_connecting_target(target);
        if differs && started.is_err() {
            self.pending_titles.pop();
        }
        started.map(|()| dialled)
    }

    /// Opens a session by name — **the quick-connect row's own path**.
    ///
    /// ## Why the IPC goes through this and not through its own code
    ///
    /// Because "open a tab for this host" is **one** act with **one** meaning,
    /// and a second implementation would be a second answer to the question
    /// "what does opening a tab do". The row's `Enter` comes here, and the
    /// socket's `OpenTab` comes here, and there is nothing else to keep in
    /// step.
    ///
    /// ## The answer
    ///
    /// `Err` with the reason when the session could **not be started** — an
    /// unknown name, or a build with no connector. The row shows the reason on
    /// the status strip; the socket turns it into a **refusal** the client can
    /// act on.
    pub fn open_host_by_name(&mut self, name: &str) -> Result<(), String> {
        self.start_connecting(name)
    }

    /// The target a name stands for.
    ///
    /// ## Why the window asks the **core**
    ///
    /// Because the window and the shell must not each decide what a name
    /// means: `emuterra_core::target_for` is the one function that does it, and
    /// the window only hands it the files it was given.
    ///
    /// ## The window that was told nothing
    ///
    /// A window that does not know where the bookmarks are cannot look one up,
    /// and the name is then **a name**: the target the window has always built.
    /// The window owns no file of its own, so there is nothing else it could do
    /// — and a window that guessed would be a window that dialled a host the
    /// person did not ask for.
    pub(super) fn target_for(&self, name: &str) -> Result<crate::connect::ConnectTarget, String> {
        let Some(source) = self.host_source.as_ref() else {
            return Ok(crate::connect::ConnectTarget::named(name));
        };
        Ok(crate::connect::target_for(name, &source.ssh_config, Some(&source.bookmarks))?.target)
    }
}
impl TerminalApp {
    /// Opens a session for a **target**, on a worker thread.
    ///
    /// The target is the Connect dialog's: a host and the overrides the
    /// person gave. The worker's answer comes back under the target's
    /// **name**, because that is what the tab is titled with.
    pub(super) fn start_connecting_target(
        &mut self,
        target: crate::connect::ConnectTarget,
    ) -> Result<(), String> {
        self.start_connecting_watched(target, None)
    }

    /// [`Self::start_connecting_target`], noting in `refused` a question of
    /// this connect that was cancelled or refused.
    pub(super) fn start_connecting_watched(
        &mut self,
        target: crate::connect::ConnectTarget,
        refused: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    ) -> Result<(), String> {
        let name = target.name.clone();
        // The **bridge only** is cloned out of the window's channel: `PromptInbox`
        // is deliberately not `Clone` (its pending map is state, and a second copy of
        // it would answer questions nobody polls), so the tuple is not cloned and the
        // half that is needed is asked for by name.
        let (Some(connector), Some(tx), Some(bridge)) = (
            self.connector.clone(),
            self.opening.clone(),
            self.prompt_bridge(),
        ) else {
            let reason = tr!("status.no-session-bridge", "name" => &name);
            self.note = reason.clone();
            // The bar's dot is `danger` for this. Set here, at the place that reports
            // it, rather than read out of the note — see the field's doc.
            self.session_failed = true;
            return Err(reason);
        };
        let bridge = match refused {
            Some(refused) => bridge.noting_refusals(refused),
            None => bridge,
        };
        self.session_failed = false;
        self.note = tr!("status.connecting-to", "name" => &name.to_string());
        // The window's own count of the connections that are **on their way**.
        // It is what tells the loop that there is work to poll for: the connect
        // channel is always there, and a channel that is always there says
        // nothing about whether a connection is in flight.
        self.connecting = self.connecting.saturating_add(1);
        let for_thread = name.clone();
        let remembered = target.clone();
        let window_size = self.active_ssh_window_size();
        // A thread that panics would take the **process** with it, and a failure
        // inside a connector is exactly the kind of thing that panics — an unwrap on
        // a key path. So the whole body is caught and reported as an `Err` with the
        // panic's own words, which the status strip shows: a bare "could not connect"
        // would hide a bug behind the same sentence as a refused port.
        let started = std::thread::Builder::new()
            .name(format!("emuterra-connect-{for_thread}"))
            .spawn(move || {
                let opened = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    connector(&target, bridge, window_size)
                }))
                .unwrap_or_else(|payload| Err(panic_reason(&for_thread, payload)));
                let _ = tx.send((for_thread, opened));
            })
            .map(|_| ())
            .map_err(|e| {
                self.note = tr!("status.thread-not-started", "name" => &name.to_string(), "e" => &e.to_string());
                self.session_failed = true;
                self.note.clone()
            });
        match started {
            Ok(()) => {
                self.prompt_pending
                    .push((name.to_string(), std::time::Instant::now()));
                self.pending_targets.push((name.to_string(), remembered));
                Ok(())
            }
            Err(reason) => {
                // The thread never started, so no connection is on its way: the
                // count goes down with the attempt.
                self.connecting = self.connecting.saturating_sub(1);
                Err(reason)
            }
        }
    }

    /// After a session is opened from the sidebar, the quick-connect row, the
    /// menu or the tree, the keyboard belongs to the **new terminal**.
    ///
    /// ## Why
    ///
    /// The tree keeps the keyboard for as long as a row is selected, and the open
    /// left the row selected: `Enter` opened another tab for every press and the
    /// keys meant for the new shell went to the tree. The selection is given up
    /// and a region that held the keyboard (the tree, the strips, a side panel)
    /// hands it back. A field the person started typing in meanwhile (the
    /// quick-connect row, a panel, a page) keeps it: an open that finishes late
    /// must not take the keys of something else.
    pub(super) fn hand_keyboard_to_the_opened_session(&mut self) {
        self.selected_row = None;
        if matches!(
            self.focus,
            Focus::Tree | Focus::Tabs | Focus::SideTabs | Focus::Status | Focus::Panel
        ) {
            self.tab_cursor = None;
            self.focus = Focus::Terminal;
        }
        self.request_redraw();
    }

    /// Takes whatever finished connecting and turns it into tabs.
    pub(super) fn collect_opened_inner(&mut self) -> bool {
        let mut changed = false;
        // Collected **first**, then acted on. Draining the receiver borrows
        // `self.opened`, and adding a pane mutates `self` — so doing both in one loop
        // is a borrow the compiler is right to refuse, and the fix is to take the
        // results out before touching anything.
        let mut finished: Vec<(String, Result<Session, String>)> = Vec::new();
        if let Some(rx) = self.opened.as_ref() {
            while let Ok(pair) = rx.try_recv() {
                finished.push(pair);
            }
        }
        for (name, opened) in finished {
            changed = true;
            // The save offer of a typed target follows a success only.
            let mut offered = None;
            if let Some(at) = self
                .save_offers_waiting
                .iter()
                .position(|(waiting, _)| *waiting == name)
            {
                let (_, command) = self.save_offers_waiting.remove(at);
                if opened.is_ok() {
                    offered = Some(command);
                }
            }
            // The connection this answer ends: the window's own count of the
            // connections on their way goes down with it.
            self.connecting = self.connecting.saturating_sub(1);
            // The target this answer belongs to: the pane keeps it.
            let target = self
                .pending_targets
                .iter()
                .position(|(waiting, _)| *waiting == name)
                .map(|at| self.pending_targets.remove(at).1);
            match opened {
                Ok(mut session) => {
                    if target.is_some() {
                        self.record_recent_connection(&name);
                    }
                    // Taken here, before the session is moved into a pane, and said at
                    // the end of this branch.
                    let password_reports = session.take_password_reports();
                    // The **forwards of the host's own configuration**
                    // (`LocalForward`, `RemoteForward`, `DynamicForward`) come
                    // back with the session: they are **the session's**, and
                    // they start with it. Taken here, before the session is
                    // moved into a pane.
                    let config_forwards = session.take_config_forwards();
                    // A **restored** host pane that was waiting for this session
                    // is filled by it: the pane is already there, in the tree,
                    // with its rectangle — the session belongs in it and not in
                    // a new tab.
                    //
                    // The **pane** the forwards belong to is the answer of the
                    // match: the session's forwards ride the pane that holds
                    // the session.
                    //
                    // The pane is named by its **identity** and resolved here:
                    // a pane that was closed while its connect was in flight is
                    // **gone**, and an answer for a pane that is gone is dropped
                    // — the session it opened closes with it, and nothing is
                    // written into the pane that took its place (CODE-A-1).
                    let placeholder_index = match self.take_placeholder_for(&name) {
                        Some(id) => match self.pane_index_of(id) {
                            Some(index) => Some(index),
                            None => {
                                drop(session);
                                continue;
                            }
                        },
                        None => None,
                    };
                    let forward_pane: Option<crate::pane_tree::PaneId> = match placeholder_index {
                        Some(index) => {
                            let Some(id) = self.panes.get(index).map(|pane| pane.id) else {
                                drop(session);
                                continue;
                            };
                            self.sftp_forget(id);
                            let reconnecting = self
                                .panes
                                .get(index)
                                .is_some_and(|pane| pane.reconnect.is_some());
                            if reconnecting {
                                let replaced = match self.panes.get_mut(index) {
                                    Some(pane) => pane.session.replace_connection(session),
                                    None => continue,
                                };
                                if let Err(error) = replaced {
                                    let base_ms = self
                                        .settings
                                        .int_or_default("ssh.reconnect_base_ms")
                                        .max(1)
                                        as u64;
                                    let max_ms =
                                        self.settings.int_or_default("ssh.reconnect_max_ms").max(1)
                                            as u64;
                                    if let Some(state) = self
                                        .panes
                                        .get_mut(index)
                                        .and_then(|pane| pane.reconnect.as_mut())
                                    {
                                        state.failed(
                                            error.to_string(),
                                            std::time::Instant::now(),
                                            base_ms,
                                            max_ms,
                                        );
                                    }
                                    // The reconnect's own failure owns the strip, so
                                    // the store's answer goes where a message that
                                    // must not be overwritten goes: the notice.
                                    self.say_password_reports(password_reports);
                                    continue;
                                }
                            } else if let Some(pane) = self.panes.get_mut(index) {
                                pane.session = session;
                            }
                            // The pane is **live** now: the placeholder's button is
                            // gone with its sentence. Left behind, the next resize
                            // (a later split halves this pane) wrote the sentence
                            // again over the live session and dropped it (the first
                            // split's shell died when a second split was made).
                            if let Some(pane) = self.panes.get_mut(index) {
                                pane.retry_button = None;
                                pane.tab.connected = true;
                                pane.tab.kind = crate::chrome::SessionKind::Remote;
                                pane.target = target;
                                pane.reconnect = None;
                            }
                            // The pane is marked live above, so the resize cannot rewrite the
                            // placeholder over it. The session was opened at the size the window
                            // had **then** - none at all, for a host restored at start - and
                            // `apply_size` only tells a pane whose grid changed. Forget what was
                            // applied to this pane so the next apply brings the new session (and
                            // its remote PTY) to the pane's real size; left alone, the shell stayed
                            // at its opening size and drew into a blank pane.
                            if let Some(applied) = self.applied.get_mut(index) {
                                *applied = (0, 0);
                            }
                            let size = self.size_now();
                            if size != (0, 0) {
                                self.apply_size(size);
                            }
                            let output_scroll = self.scroll_on_output;
                            if let Some(pane) = self.panes.get_mut(index) {
                                pane.session.terminal_mut().set_output_scroll(output_scroll);
                            }
                            self.note.clear();
                            self.session_failed = false;
                            self.hand_keyboard_to_the_opened_session();
                            self.note_layout_change();
                            Some(id)
                        }
                        None => {
                            // The title is the bookmark's name; the origin (what a
                            // saved layout dials) stays the connect target's.
                            let title = self
                                .pending_titles
                                .iter()
                                .position(|(waiting, _)| *waiting == name)
                                .map(|at| self.pending_titles.remove(at).1)
                                .unwrap_or_else(|| name.clone());
                            let active_before = self.active_tab;
                            let keep_owner_focus = self
                                .pending_ipc_tabs
                                .iter()
                                .any(|pending| pending.host == name && !pending.focus);
                            self.add_pane(session, title);
                            if let Some(pane) = self.panes.last_mut() {
                                pane.target = target;
                                if pane.origin.is_host() {
                                    pane.origin =
                                        emuterra_session::layout::PaneOrigin::host(name.clone());
                                }
                            }
                            self.start_prompt_watch(&name);
                            self.hand_keyboard_to_the_opened_session();
                            // What the IPC asked for this tab — the **layout**
                            // and the **title** — applied to the tab that has
                            // just opened.
                            self.apply_pending_ipc_tab(&name);
                            if keep_owner_focus {
                                self.active_tab = active_before;
                            }
                            self.note.clear();
                            self.session_failed = false;
                            self.panes.last().map(|pane| pane.id)
                        }
                    };
                    // *Open in Files* asked for this host: the new session's tab was
                    // selected on arrival, and the page goes back in front of it.
                    if let Some(at) = self.files_after_connect.iter().position(|n| *n == name) {
                        self.files_after_connect.remove(at);
                        self.open_files_tab_over(forward_pane);
                    }
                    if let Some(command) = offered {
                        self.save_offer_ready = Some((command, forward_pane));
                    }
                    if let Some(pane_id) = forward_pane {
                        if let Some(pane) = self.panes.iter().position(|pane| pane.id == pane_id) {
                            self.complete_pending_journal_action(pane);
                        }
                    }
                    // The **bookmark's** tunnels: they start with the
                    // session they belong to, and they stop with it.
                    self.start_the_bookmarks_tunnels(&name);
                    // **The last word is the store's**: the strip says what happened
                    // to the password the person asked to remember, after the success
                    // cleared it.
                    self.say_password_reports(password_reports);
                    // The **forwards** start **after** the success cleared the
                    // strip, so that a forward which could not be run is said
                    // and not overwritten by the connect's own news.
                    if let Some(pane) = forward_pane {
                        self.start_config_forwards(pane, config_forwards);
                    }
                }
                // **The reason, not "could not connect"**. A `None` said the same
                // thing for a missing identity file, a refused port, a refused host
                // key and a bad password, and a person who cannot tell them apart has
                // four places to look instead of one.
                Err(reason) => {
                    self.files_after_connect.retain(|n| *n != name);
                    let failed_journal_host =
                        self.pending_journal_action
                            .as_ref()
                            .is_some_and(|action| match action {
                                PendingJournalAction::Resume(task)
                                | PendingJournalAction::Cancel(task) => task.alias == name,
                            });
                    if failed_journal_host {
                        self.pending_journal_action = None;
                    }
                    // The pane that was waiting for this answer, by **identity**
                    // and resolved to an index now: an index held while the panes
                    // shift names another terminal (CODE-A-1).
                    let reconnect_pane = self
                        .pending_placeholders
                        .iter()
                        .find(|(waiting, _)| waiting == &name)
                        .and_then(|(_, id)| self.pane_index_of(*id))
                        .filter(|index| {
                            self.panes
                                .get(*index)
                                .is_some_and(|pane| pane.reconnect.is_some())
                        });
                    if let Some(index) = reconnect_pane {
                        self.take_placeholder_for(&name);
                        let base_ms =
                            self.settings.int_or_default("ssh.reconnect_base_ms").max(1) as u64;
                        let max_ms =
                            self.settings.int_or_default("ssh.reconnect_max_ms").max(1) as u64;
                        if let Some(state) = self
                            .panes
                            .get_mut(index)
                            .and_then(|pane| pane.reconnect.as_mut())
                        {
                            state.failed(
                                reason.clone(),
                                std::time::Instant::now(),
                                base_ms,
                                max_ms,
                            );
                        }
                        self.note = tr!(
                            "session.reconnect-failed",
                            "name" => &name,
                            "reason" => &reason
                        );
                        // The whole sentence is kept for the details panel.
                        self.remember_event(self.note.clone());
                        self.raise_notice(crate::notice::NoticeKind::Fact, self.note.clone());
                        self.session_failed = true;
                        continue;
                    }
                    // **The status strip gets the short form**: the
                    // full reason - a changed host key's sentence is two hundred
                    // characters - is cut by the strip and was sitting on whatever
                    // tab happened to be active. The full text is on the failed
                    // connection's own tab and in a notice.
                    let whole = tr!(
                        "status.named-with-reason",
                        "name" => &name,
                        "reason" => &reason
                    );
                    self.note = if whole.chars().count() <= STATUS_NOTE_LIMIT {
                        whole.clone()
                    } else {
                        tr!(
                            "status.connect-failed-short",
                            "name" => &name,
                            "reason" => &short_failure_reason(&reason)
                        )
                    };
                    // The **whole** sentence is kept: the strip says the short
                    // form, and the details panel holds the reason in full.
                    self.remember_event(whole.clone());
                    self.raise_notice(
                        crate::notice::NoticeKind::Fact,
                        tr!(
                            "status.named-with-reason",
                            "name" => &name,
                            "reason" => &reason
                        ),
                    );
                    self.session_failed = true;
                    // The failure **has a tab**: the target, the reason and
                    // the key that dials again, in the pane the person looks
                    // at — not a status line that is gone in a moment, and
                    // not a red dot on a tab that did nothing.
                    let title = self
                        .pending_titles
                        .iter()
                        .position(|(waiting, _)| *waiting == name)
                        .map(|at| self.pending_titles.remove(at).1);
                    self.show_connect_failure(&name, &reason, target, title);
                    // A failed prompt watch has nothing to watch.
                    self.prompt_pending.retain(|(n, _)| *n != name);
                }
            }
        }
        changed |= self.raise_waiting_save_offer();
        changed
    }
}
impl TerminalApp {
    /// resolved by the caller.
    pub fn with_double_click_ms(mut self, ms: u64) -> Self {
        self.double_click_ms = Some(ms);
        self
    }
}
impl TerminalApp {
    /// How long the pointer rests on the sidebar's edge before its tooltip appears —
    /// `ui.tooltip_delay_ms`.
    ///
    /// Handed over rather than read, for the reason [`TerminalApp::with_note_ms`]
    /// gives: the default lives in `emuterra-session`'s schema and the window owns
    /// no settings.
    pub fn with_tooltip_delay_ms(mut self, ms: u64) -> Self {
        self.tooltip_delay_ms = ms;
        self
    }

    /// Installs the caret's settings — `terminal.cursor_style`,
    /// `terminal.cursor_blink`, `terminal.cursor_blink_ms`.
    ///
    /// A builder and not constructor arguments, for the reason
    /// [`TerminalApp::with_note_ms`] is one: the two constructors are called from
    /// eleven places including every test in this crate, and a signature change
    /// would reach all of them for one field.
    ///
    /// It **takes the light with it**: the lit state is recomputed, so a window
    /// handed `blink = false` stops asking for frames rather than waiting for an
    /// edge that will now never come.
    pub fn with_cursor(mut self, cursor: crate::cursor::CursorConfig) -> Self {
        self.caret = cursor;
        self.cursor_lit = self.cursor_lit_now();
        self
    }

    /// Reads the font select's families with `reader` instead of this machine's
    /// font database (tests).
    pub fn with_font_family_reader(mut self, reader: fn() -> crate::fonts::FontFamilies) -> Self {
        self.font_families = crate::fonts::LazyFamilies::with_reader(reader);
        self
    }

    /// Whether a font select ever asked for the installed families — `false`
    /// until the first select opens (the system database is not read at
    /// start-up).
    pub fn font_families_were_asked(&self) -> bool {
        self.font_families.was_asked()
    }

    /// Waits for a requested families read (tests).
    pub fn wait_for_font_families(&mut self, timeout: std::time::Duration) -> bool {
        let done = self.font_families.wait(timeout);
        self.take_font_families();
        done
    }

    /// Moves the families the worker has read onto the page; `true` when it
    /// changed anything.
    pub(super) fn take_font_families(&mut self) -> bool {
        if self.settings_page.families.is_some() {
            return false;
        }
        match self.font_families.ready() {
            Some(list) => {
                self.settings_page.families = Some(list);
                true
            }
            None => false,
        }
    }
}
impl TerminalApp {
    /// Installs the design's mouse configuration and a clipboard.
    ///
    /// A builder and not constructor arguments, for the same reason
    /// [`TerminalApp::with_rss_logging`] is one: the low-level constructors take no
    /// `Settings`, and a window that cannot open a clipboard still has to open.
    ///
    /// The clipboard's `Option<String>` is the **reason** it is missing, and the caller is
    /// expected to put it in the status strip.
    pub fn with_mouse(
        mut self,
        mouse: crate::mouse::MouseConfig,
        clipboard: Box<dyn crate::clipboard::Clipboard>,
        clipboard_problem: Option<String>,
    ) -> Self {
        self = self.with_mouse_config(mouse);
        self.clipboard = clipboard;
        if let Some(why) = clipboard_problem {
            self.note = tr!("status.clipboard-unavailable-why", "why" => &why.to_string());
        }
        self
    }

    /// Installs the design's mouse configuration, and **only** that.
    ///
    /// A separate builder from [`Self::with_mouse`] because that one also
    /// installs the **clipboard**, and a window that has a clipboard of its own
    /// still wants the mouse configuration the person's `settings.toml` says —
    /// which is how `terminal.mouse_reporting`,
    /// `terminal.mouse_bypass_modifier`, `terminal.mouse_motion_max_hz`,
    /// `terminal.alt_scroll` and `terminal.focus_reporting` reach the shipped
    /// binary at all.
    ///
    /// The throttle is rebuilt here, because its rate is one of the settings
    /// that just arrived.
    pub fn with_mouse_config(mut self, mouse: crate::mouse::MouseConfig) -> Self {
        self.motion_limiter = crate::mouse::MotionLimiter::new(mouse.motion_max_hz);
        self.mouse = mouse;
        self
    }

    /// Installs the **characters that are part of a word**.
    ///
    /// `terminal.double_click_word_chars`, read out of the schema by the
    /// caller and handed over, the way every other person's setting reaches
    /// the window.
    ///
    /// ## Why it is **not** in [`crate::mouse::MouseConfig`]
    ///
    /// Because the characters are a **`String`** — they come from a person's
    /// settings file and their number is not known — and `MouseConfig` is a
    /// `Copy` type. A `Copy` struct with a `String` in it is a trap: the
    /// "copy" would be a bitwise copy of a heap pointer. So the characters
    /// live here, and the mouse configuration keeps the one value it owns.
    ///
    /// The default is the **schema's** own, read out of
    /// [`emuterra_session::Settings::default`].
    pub fn with_selection_word_chars(mut self, chars: String) -> Self {
        self.selection_word_chars = chars;
        self
    }

    /// Installs the **copy's** settings, and **only** that.
    ///
    /// `terminal.copy_max_bytes` and `terminal.copy_on_select`, read out of
    /// the schema by the caller and handed over, the way every other
    /// person's setting reaches the window.
    ///
    /// A separate builder from [`Self::with_mouse`] and the other `with_*`
    /// builders because the copy's two numbers are **one** thing: a window
    /// that took the limit and not the switch would copy over the limit and
    /// never copy as the drag ends, and nobody could say which half was
    /// missing.
    pub fn with_copy_config(mut self, copy: CopyConfig) -> Self {
        self.copy_config = copy;
        self
    }

    /// Installs the **copy mode's** settings, and **only** that.
    ///
    /// `terminal.copy_mode_keys`, read out of the schema by the caller and
    /// handed over, the way every other person's setting reaches the window.
    ///
    /// A **builder and not a constructor argument**, for the reason
    /// [`Self::with_mouse_config`] is one: the low-level constructors take no
    /// `Settings`, and the switch is **the person's**.
    ///
    /// It is the **first reader** of the key: the key was in the schema from
    /// the beginning and nothing read it, so the program promised a mode it
    /// did not have.
    pub fn with_copy_mode_keys(mut self, enabled: bool) -> Self {
        self.copy_mode_enabled = enabled;
        self
    }

    /// Installs the **clipboard**, and **only** that.
    ///
    /// The window's own clipboard is the system's, and a test needs to be able
    /// to read what was copied — so the clipboard is behind a trait and this
    /// is the door that puts a test's own behind it. A **separate** builder
    /// from [`Self::with_mouse`] because that one also installs the mouse
    /// configuration, and a test that wants a clipboard should not have to
    /// think about the mouse to get one.
    pub fn with_clipboard(mut self, clipboard: Box<dyn crate::clipboard::Clipboard>) -> Self {
        self.clipboard = clipboard;
        self
    }

    /// Installs the **world the shell-integration panel works in**, and
    /// **only** that.
    ///
    /// The panel edits the **person's own** rc files, so a test has to be
    /// able to point it at a **temporary** home — and the environment is the
    /// one value that carries both the home and the settings file, because a
    /// panel that had one and not the other would name a script nobody wrote.
    pub fn with_shell_integration_env(
        mut self,
        env: crate::shell_integration_dialog::ShellIntegrationEnv,
    ) -> Self {
        self.shell_env = Some(env);
        self
    }
}
impl TerminalApp {
    /// Installs the **paste settings**, and **only** that.
    ///
    /// A builder and not constructor arguments, for the same reason
    /// [`Self::with_mouse_config`] is one: the low-level constructors take no
    /// `Settings`, and the checks a paste is analysed with, the size past
    /// which a paste is confirmed and the switch that says whether a risky
    /// paste is confirmed at all are **the person's** settings.
    ///
    /// This is the path by which `terminal.paste_checks`,
    /// `terminal.paste_confirm_risky`, `keyboard.paste_warning_kb` and
    /// `terminal.bracketed_paste` reach the shipped binary at all — four keys
    /// that existed in the schema and that nothing read.
    pub fn with_paste_config(mut self, paste: crate::paste_dialog::PasteConfig) -> Self {
        self.paste_config = paste;
        self
    }
}
impl TerminalApp {
    /// The URL rules, handed over by the caller.
    ///
    /// `modifier` is `terminal.url_open_modifier` and `underline` is
    /// `terminal.url_underline`; both are read by `main.rs` from the schema,
    /// for the reason every other value in this struct is.
    pub fn with_url_rules(
        mut self,
        modifier: crate::urls::UrlOpenModifier,
        underline: bool,
    ) -> Self {
        self.url_modifier = modifier;
        self.url_underline = underline;
        self
    }

    /// The door the operating system is behind.
    ///
    /// The shipped binary installs [`crate::urls::SystemOpener`]; a test
    /// installs its own, so **no test ever launches anything**.
    pub fn with_url_opener(mut self, opener: crate::urls::SharedOpener) -> Self {
        self.url_opener = opener;
        self
    }

    /// The door the operating system is behind for a **file**.
    ///
    /// The shipped binary installs [`crate::urls::SystemFileOpener`]; a test
    /// installs its own, so **no test ever launches an editor**.
    pub fn with_file_opener(mut self, opener: crate::urls::SharedFileOpener) -> Self {
        self.file_opener = opener;
        self
    }

    /// The sound of the terminal bell.
    ///
    /// The shipped binary installs [`crate::urls::system_bell`]; a window
    /// without it is silent.
    pub fn with_system_bell(mut self, bell: fn()) -> Self {
        self.system_bell = bell;
        self
    }
}
impl TerminalApp {
    /// What is under the pointer: a URL found in the text, or a link a program
    /// opened (`OSC 8`).
    ///
    /// **One** question and one answer, because a cell inside an `OSC 8` span
    /// is one target and not two: the link wins over the text it covers,
    /// because the link is what says what a click would open.
    pub fn target_under_pointer(&self, x: f32, y: f32) -> Option<emuterra_termcore::url::Target> {
        let size = self.size_now();
        let (pane, row, col) = self.cell_under_pointer(size, x, y)?;
        let grid = self.panes.get(pane)?.session.terminal().grid();
        let target = emuterra_termcore::url::target_at_visual_cell(grid, row, col);
        match target {
            Some(emuterra_termcore::url::Target::Url(_)) if !self.terminal_config.url_detection => {
                None
            }
            other => other,
        }
    }

    /// The name of the machine the active session is on, when the window knows
    /// it.
    ///
    /// The **name the session was opened under** — the alias for a remote
    /// session, and nothing for a local shell.
    ///
    /// ## Why `None` is not "everything is local"
    ///
    /// Because `OSC 7`'s host and a `file:` link's host name **a machine**, and
    /// the only machine this session may open a path on is its own. When the
    /// window does not know the name, a path that names a host is **not**
    /// local: it is not shown and it is not opened. That is the safe
    /// direction, and it is the same rule the terminal's own
    /// [`emuterra_termcore::Cwd::is_local_to`] follows.
    pub fn session_host(&self) -> Option<&str> {
        let pane = self.active_pane()?;
        if !pane.session.is_remote() {
            return None;
        }
        Some(pane.tab.title.as_str())
    }

    /// Whether a reported directory is on the active session's own machine.
    ///
    /// A remote session's own names are its alias, its resolved host name and
    /// the short form of that name. A local session has none, so only a
    /// directory that names no host is its own.
    pub(crate) fn is_own_cwd(&self, cwd: &emuterra_termcore::Cwd) -> bool {
        if cwd.is_local_to(None) {
            return true;
        }
        let Some(pane) = self.active_pane().filter(|pane| pane.session.is_remote()) else {
            return false;
        };
        let alias = pane
            .target
            .as_ref()
            .map(|target| target.name.as_str())
            .or_else(|| pane.origin.host_name())
            .unwrap_or(pane.tab.title.as_str());
        if cwd.is_local_to(Some(alias)) {
            return true;
        }
        let hostname = self
            .host_facts
            .iter()
            .find(|facts| facts.alias == alias)
            .map_or(alias, |facts| facts.hostname.as_str());
        // An address has no short form.
        let short = hostname
            .parse::<std::net::IpAddr>()
            .is_err()
            .then(|| hostname.split('.').next())
            .flatten();
        cwd.is_local_to(Some(hostname)) || short.is_some_and(|name| cwd.is_local_to(Some(name)))
    }

    /// The working directory of the active session, if it is on this session's
    /// own machine.
    ///
    /// `OSC 7` — a shell sends it after every prompt, and the status bar shows
    /// the directory the program is in. A directory that names **another**
    /// machine is not shown: the path belongs to somebody else's machine.
    ///
    /// The path is the one a person reads: a Windows drive is written with
    /// the native separator (`C:\Users\user`), because that is how the
    /// machine it names writes it.
    pub fn cwd_path(&self) -> Option<String> {
        let pane = self.active_pane()?;
        let cwd = pane.session.terminal().cwd()?;
        if !self.is_own_cwd(cwd) {
            return None;
        }
        Some(cwd.display_path())
    }

    /// The URL the pointer is over, as the status strip shows it.
    pub fn hover_url(&self) -> Option<&str> {
        self.hover_url.as_deref()
    }
}
impl TerminalApp {
    /// Puts **text** in the active pane, once the window is open.
    ///
    /// ## What this is for
    ///
    /// A window that has not opened has **no pane**: the shell is started when
    /// the window is, because it has to be sized to the window. So text cannot
    /// be put in the pane before the loop starts — and a screenshot of a
    /// terminal that shows nothing but a prompt is a picture of a prompt.
    ///
    /// The text is written **into the grid**, the way a program's output is, and
    /// not into the shell's input: a shell would echo it and then try to run
    /// it, and a line of `error: connection refused` is not a command.
    ///
    /// ## Why it is the **grid** and not the shell
    ///
    /// Because the question this answers is "what does the terminal draw", and
    /// the shell is not the terminal. What a program writes to the pty and
    /// what the grid holds arrive at the same place — the grid — and the
    /// highlighter reads the grid. So the text lands where a program's output
    /// would land, and the highlighting sees it exactly as it would see a
    /// program's output.
    ///
    /// ## The first line is **skipped** by the highlighter
    ///
    /// `terminal.syntax_skip_first_line` is on by default, so the text is written
    /// after a newline: the first **visible** line is the one a person is typing
    /// into, and this is not that.
    ///
    /// ## The line feeds become a carriage return and a line feed
    ///
    /// Because a program's output reaches a terminal through a **pty**, and the
    /// pty's `ONLCR` turns every line feed into a carriage return and a line
    /// feed. A line feed on its own moves the cursor **down** and leaves the
    /// column where it was, so a multi-line text written straight into the
    /// grid draws every line where the previous one ended — a staircase, and
    /// not the picture a program produces.
    ///
    /// The translation is [`emuterra_termcore::onlcr`]'s — the same one the
    /// shell's own output goes through — and it is the reason the text in the
    /// gallery picture starts at the left margin.
    pub fn with_typed_text(mut self, text: impl Into<String>) -> Self {
        self.pending_text = Some(text.into());
        self
    }

    /// Writes the pending text into the active pane, and forgets it.
    ///
    /// Returns whether anything was written. The text is written **once**: a
    /// window that typed it on every frame would fill its own scrollback.
    pub fn apply_pending_text(&mut self) -> bool {
        let Some(text) = self.pending_text.take() else {
            return false;
        };
        let Some(pane) = self.active_pane_mut() else {
            // No pane yet: the text is **put back**, because the window has not
            // opened and the pane will be there in a moment.
            self.pending_text = Some(text);
            return false;
        };
        // A leading newline, because the first visible line is the one the
        // highlighter leaves alone, and the line feeds become carriage
        // returns — see the note on [`TerminalApp::with_typed_text`].
        let bytes = format!("\n{}\n", emuterra_termcore::onlcr(&text));
        pane.session.terminal_mut().advance(bytes.as_bytes());
        true
    }
}
impl TerminalApp {
    /// Turns the RSS sampler on, from `ui.rss_log_seconds` and the log file.
    ///
    /// A separate call rather than a constructor argument: the two low-level constructors
    /// take no `Settings`, and adding a `Settings` to them would reach every test and
    /// example for one field only the real application needs.
    pub fn with_rss_logging(
        mut self,
        every: std::time::Duration,
        sink: Option<std::fs::File>,
    ) -> Self {
        self.rss_log_every = every;
        self.rss_sink = sink;
        // The window's **start** is the sampler's first `last`, and this line is what makes
        // the first line land one full interval from now rather than **never**.
        //
        // It was `None` here at first, and `rss_due` answers `false` for `None` — so the
        // first sample was skipped, and because `last_rss_log` is only set by a write that
        // never happened, **every** sample was skipped. The sampler was off and the log
        // stayed empty, which is exactly what a broken sampler looks like from the outside:
        // a log file that is created and never written to.
        //
        // A test of the sampler end to end has to start this clock too, and there is only
        // one place that can.
        self.last_rss_log = Some(std::time::Instant::now());
        self
    }
}
