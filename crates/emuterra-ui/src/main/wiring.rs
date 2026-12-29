use super::*;

/// The last wiring of the window (URL rules, layout, capture flags, IPC) and
/// its event loop, to the exit code.
pub(super) fn finish_window(
    app: emuterra_ui::app::TerminalApp,
    args: &Args,
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::paths::Paths,
    claim: &InstanceClaim,
    store: &std::sync::Arc<dyn emuterra_secrets::SecretStore>,
) -> ExitCode {
    // The **URL** rules and the operating system's opener.
    //
    // The opener is installed **here** and not in the library, so that a
    // window nobody wired up opens nothing: the library's own default refuses
    // and says why. `tests/main_wiring.rs` checks that this line is here, so a
    // feature that works in the library and not in the binary fails a test.
    let app = app
        .with_url_rules(
            emuterra_ui::urls::UrlOpenModifier::from_settings(settings),
            settings.bool_or_default("terminal.url_underline"),
        )
        .with_url_opener(std::sync::Arc::new(emuterra_ui::urls::SystemOpener))
        // The **file** opener, for the ssh config diagnostics panel — the same
        // three programs the URL opener uses, because they are the same three
        // programs.
        .with_file_opener(std::sync::Arc::new(emuterra_ui::urls::SystemFileOpener))
        // The system's file dialog and bell, installed here for the same
        // reason: a window nobody wired up shows and sounds nothing.
        .with_file_picker(std::sync::Arc::new(emuterra_ui::file_dialog::OsPicker))
        .with_system_bell(emuterra_ui::urls::system_bell);

    // The capture flags: the window is put into the state the picture is of,
    // **through the window's own functions** — the same ones a click and a
    // keystroke call — so a capture shows the product and not a drawing of it.
    // The **layout file**.
    //
    // The path and the three settings are resolved **here** and handed over,
    // and the file is written through a **sink** the window calls — so the
    // window's own half is *when* the file is written and the caller's half is
    // *what* is written.
    let layout_path = paths.layout_file();
    let layout_config =
        emuterra_ui::layout::LayoutConfig::from_settings(settings, Some(layout_path.clone()));
    let write_to = layout_path.clone();
    let app = app.with_layout(layout_config).with_layout_sink(Box::new(
        move |file: &emuterra_ui::layout::LayoutFile| {
            emuterra_session::layout::save(&write_to, file).map_err(|e| e.to_string())
        },
    ));

    let mut app = app;
    // The **layout comes back**.
    //
    // Here, before the window is created: a restored pane is a pane, and a
    // pane belongs to a tree — and a tree needs the window that draws it.
    // A file that does not parse has been **set aside** by the reader, and
    // the status strip says where the bytes went.
    app.restore_layout_at_start();
    // The **crash-report panel**: with `telemetry.crash_reports = ask`, the
    // report of the last crash is shown once. Nothing is sent.
    app.offer_crash_report(&paths.crashes_dir());
    if let Err(code) = apply_capture_flags(&mut app, args, settings) {
        return code;
    }
    app = start_ipc(app, claim, settings, paths, store);
    run_app(app, &args.hosts, args.capture_hits.clone(), paths, settings)
}

/// The connection settings every session, tunnel and rotation is made with: the weak algorithms, the jump depth, the prompts and the agent.
pub(super) fn connect_settings_from(
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::paths::Paths,
    store_known_hosts: bool,
    changed_key_policy: emuterra_session::host_key_audit::ChangedKeyPolicy,
) -> emuterra_ui::connect::ConnectSettings {
    // Two settings and a file: the schema's `ssh.legacy_algorithms` (auto, off
    // or always), the schema's `ssh.allow_legacy_algorithms_per_host` (may a
    // host ask on its own?) and the bookmarks file, where a host's own answer
    // lives. Read here and handed over like every other value; the **rule** is
    // the core's.
    let legacy_setting = emuterra_core::connect::LegacySetting::parse(
        settings
            .get("ssh.legacy_algorithms")
            .and_then(|v| v.as_str())
            .unwrap_or("auto"),
    );
    let legacy_per_host = settings.bool_or_default("ssh.allow_legacy_algorithms_per_host");
    let legacy_bookmarks = paths.bookmarks_file();
    // The **depth** of a `ProxyJump` chain, read once for the same reason
    // as the line above: the window owns no settings, and the bound is the
    // person's.
    let jump_max_depth = settings.num_or_default("ssh.jump_max_depth").max(1.0) as usize;
    // Read once, for the same reason as the two lines above: the window owns
    // no settings, and the numbers are the person's.
    let kbdint_options = emuterra_ui::connect::KbdIntOptions {
        limits: emuterra_core::kbdint::limits_from_settings(settings),
        reuse_saved_password: settings.bool_or_default("ssh.kbdint.reuse_saved_password"),
    };
    // Read **once**, for the same reason as the lines above: the window owns no
    // settings, and this switch hands a signing oracle to a remote machine.
    let agent_options = emuterra_ui::connect::AgentOptions {
        forward_setting: emuterra_sshconf::ForwardPolicy::parse(
            settings.str_or_default("ssh.forward_agent"),
        )
        .unwrap_or(emuterra_sshconf::ForwardPolicy::Ask),
    };
    emuterra_ui::connect::ConnectSettings {
        store_known_hosts,
        changed_key_policy,
        changed_key_hosts: emuterra_session::host_key_audit::parse_opt_in_hosts(
            settings.str_or_default("ssh.accept_and_log_hosts"),
        ),
        kbdint: kbdint_options,
        agent: agent_options,
        max_depth: jump_max_depth,
        legacy: legacy_setting,
        legacy_per_host,
        bookmarks: Some(legacy_bookmarks),
        max_auth_attempts: emuterra_core::connect::max_auth_attempts_from_settings(settings),
        connect_timeout: emuterra_core::connect::connect_timeout_from_settings(settings),
    }
}

/// The paste, OSC 52, copy, copy-mode and tooltip settings.
pub(super) fn wire_input_policies(
    app: emuterra_ui::app::TerminalApp,
    settings: &emuterra_session::Settings,
) -> emuterra_ui::app::TerminalApp {
    app
        // The **paste settings** — which checks a paste is analysed with, whether
        // a risky paste is confirmed, the size past which one is confirmed and
        // whether the bracket may be used at all. Handed over for the same reason
        // as the mouse configuration above, and it is what gives
        // `terminal.paste_checks`, `terminal.paste_confirm_risky`,
        // `keyboard.paste_warning_kb` and `terminal.bracketed_paste` a reader in
        // the shipped binary.
        .with_paste_config(emuterra_ui::paste_dialog::PasteConfig::from_settings(
            settings,
        ))
        // The **`OSC 52` policy** — the cap on a clipboard payload, whether a
        // write is confirmed, and whether a **read** of the local clipboard is
        // answered at all. Handed over for the same reason as the paste settings
        // above, and it is what gives `terminal.osc52_max_bytes`,
        // `terminal.osc52_require_confirm` and `terminal.osc52_allow_read` a
        // reader in the shipped binary.
        .with_osc52_policy(emuterra_ui::osc52::Osc52Policy::from_settings(settings))
        // The **copy's** settings — how much is copied without asking, and
        // whether the selection is copied as the drag ends. Handed over for the
        // same reason as the paste settings above, and it is what gives
        // `terminal.copy_max_bytes` and `terminal.copy_on_select` a reader in
        // the shipped binary.
        .with_copy_config(emuterra_ui::app::CopyConfig::from_settings(settings))
        // `terminal.copy_mode_keys` — the switch that says whether the window's
        // **copy mode** is available at all. Handed over for the same reason as
        // the copy's settings above, and it is the **first reader** of the key:
        // the schema has had it since the beginning and nothing read it.
        .with_copy_mode_keys(settings.bool_or_default("terminal.copy_mode_keys"))
        // How long the pointer rests on the sidebar's edge before its tooltip appears.
        // Read from the schema here and handed over, for the reason every other value
        // is.
        .with_tooltip_delay_ms(settings.num_or_default("ui.tooltip_delay_ms") as u64)
}

/// The settings, geometry and update-check files, the About facts, the macros and the settings image.
pub(super) fn wire_paths_and_about(
    app: emuterra_ui::app::TerminalApp,
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::paths::Paths,
) -> emuterra_ui::app::TerminalApp {
    app
        // The very file the settings above were loaded from, so a sidebar width the person
        // drags is written through `Settings::update` — the same locked load-set-write
        // `emt config set` does — into the same `settings.toml`. Without this the
        // window resizes and forgets, and says so in the status strip on every release.
        .with_settings_path(paths.settings_file())
        .with_state_paths(paths.clone())
        .with_geometry_path(paths.window_geometry_file())
        // The tree's order (`ui.sidebar_sort`) and the folders the person
        // left closed (`tree_state.toml`, in the data directory).
        .with_tree_sort(emuterra_session::tree_order::sort_from_settings(settings))
        .with_tree_state_path(paths.tree_state_file())
        // The window asks on its own — on the start when `update.check_interval_h` has
        // passed since the last ask, then every interval — and it asks only where it
        // can *remember* having asked, which is why the path is handed over here and
        // the scheduler is armed nowhere else.
        .with_update_check_file(paths.update_check_file())
        // The About panel's facts — the version, the four files, and the settings the
        // window is running with. Resolved **here**, by the caller that owns the settings
        // and the paths, and rendered into rows once.
        .with_about(settings, paths)
        // The **macro directory** — where the macro files live. Resolved
        // **here**, by the caller that owns the paths and the settings, and the
        // same answer the command line's `emt macro …` gets, so the panel
        // and the command read and write the **same** files.
        .with_macro_dir(paths.macros_dir(settings))
        // The settings **image**. The same `settings` `with_about` above was handed,
        // so there is one read of one file and the About facts and the page's values
        // cannot disagree. The **path** is not an argument here — it is the one
        // `with_settings_path` was given above, so the sidebar's width and the page
        // write the same file.
        .with_settings(settings)
}

/// The AI auditor and what the Connect dialog starts with.
pub(super) fn wire_ai_audit_and_connect_defaults(
    app: emuterra_ui::app::TerminalApp,
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::paths::Paths,
) -> emuterra_ui::app::TerminalApp {
    app
        // The **auditor** the suggestion panel reports its decisions to. The
        // same arrangement as the provider above: the window reports the
        // decision — *Run here*, *Reject* or a panel that was closed without an
        // answer — and the AI side writes the **one** line per decision into the
        // **same** audit log the MCP gate writes. The window does not know where
        // the file is, and it does not depend on the crate that does.
        .with_ai_auditor(ai_provider::audit(settings, paths))
        // What the **Connect dialog** starts with.
        //
        // The port is the protocol's (`DEFAULT_SSH_PORT`) and the auth mode and the
        // "remember a password" switch are the **person's** settings, read here and
        // handed over — the same arrangement as every other value the window is
        // given.
        .with_connect_defaults({
            let base = emuterra_ui::connect_dialog::Defaults::default();
            // The **effective** mode, and not the setting's own value: the main
            // switch (`ssh.save_passwords = false`) means *never*, and a panel
            // that started on "always" while the product never stores a password
            // would be a panel that lies.
            let save_passwords = settings.bool_or_default("ssh.save_passwords");
            let auth_mode = if !save_passwords {
                "never".to_string()
            } else {
                settings
                    .get("ssh.password_policy")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_string)
                    .filter(|v| emuterra_ui::connect_dialog::auth_modes().contains(&v.as_str()))
                    .unwrap_or_else(|| base.auth_mode.clone())
            };
            emuterra_ui::connect_dialog::Defaults {
                port: base.port,
                auth_mode,
                remember: save_passwords,
                legacy: settings
                    .get("ssh.legacy_algorithms")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    == Some("always"),
            }
        })
}

/// The tunnels' driver over the connections' registry, and the registry itself for shared connections.
pub(super) fn build_tunnel_setup(
    password_setup: &emuterra_ui::connect::PasswordSetup,
    bridge: &emuterra_ui::prompt::PromptBridge,
    connect_settings: &emuterra_ui::connect::ConnectSettings,
    ssh_config: &std::path::Path,
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::paths::Paths,
) -> (
    Option<emuterra_ui::app::TunnelSetup>,
    Option<std::sync::Arc<emuterra_core::HostConnections>>,
) {
    let mut shared_connections = None;
    let tunnel_setup = {
        let provider =
            emuterra_ui::connect::ui_target_provider(password_setup, bridge, connect_settings);
        let resolver = std::sync::Arc::new(
            emuterra_core::ConfigTargetResolver::new(ssh_config.to_path_buf())
                .with_saved_hosts(Some(paths.bookmarks_file())),
        );
        match emuterra_core::HostConnections::new(resolver, provider) {
            Ok(connections) => {
                let connections = std::sync::Arc::new(connections);
                shared_connections = Some(std::sync::Arc::clone(&connections));
                // The **SOCKS5 proxy's** verifier: the store's own door for
                // the credentials a proxy asks its clients for. It is the
                // **unnamed** proxy's key — the driver carries **one**
                // verifier for every tunnel it serves, and a per-tunnel user
                // name is the driver's own gap.
                let verifier = std::sync::Arc::new(emuterra_core::CoreSocksVerifier::new(
                    std::sync::Arc::clone(&password_setup.store),
                    "",
                    "",
                ));
                let driver = emuterra_core::SshTunnelDriver::new(connections, settings, verifier);
                Some(emuterra_ui::app::TunnelSetup {
                    settings: settings.clone(),
                    driver,
                    store: Some(emuterra_ui::tunnel_form::TunnelStorePaths {
                        tunnels_file: paths.tunnels_file(),
                        settings_file: paths.settings_file(),
                    }),
                })
            }
            Err(error) => {
                // A fault and not a refusal: the window opens anyway, and the
                // *Tools* tab says that the tunnels of this window have no
                // driver.
                eprintln!("the tunnels' runtime could not be built: {error}");
                None
            }
        }
    };
    (tunnel_setup, shared_connections)
}

/// The first-run guide: whether it starts by itself, its steps, its note and the one-time import offer.
pub(super) fn first_run_guide(
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::paths::Paths,
    ssh_config: &std::path::Path,
    settings_file_existed: bool,
) -> (
    Vec<emuterra_ui::onboarding::OnboardingStep>,
    Option<String>,
    Option<emuterra_ui::sidebar::ImportOffer>,
) {
    // The one-time offer of the change: the sidebar used to show every host of
    // the config, and it now shows the bookmarks. A person with a full config
    // would open to an empty sidebar with no explanation, so the first launch
    // says once what happened and how to get the hosts back.
    //
    // The offer is **marked as made** here, before it is shown, and the mark is
    // a setting written through `Settings::update` — the same locked write
    // `emt config set` makes.
    //
    // The optional guide appears automatically only on a genuinely empty first
    // launch. Once started, its per-step state keeps it eligible across starts.
    // BookmarkStore is the product's reader; a damaged file errs toward treating
    // the installation as established.
    let bookmarks_exist = emuterra_session::bookmarks::BookmarkStore::new(paths.bookmarks_file())
        .load()
        .map(|bookmarks| !bookmarks.is_empty())
        .unwrap_or(true);
    let onboarding_started = settings.bool_or_default(emuterra_ui::onboarding::STARTED_KEY);
    let automatic_onboarding = emuterra_ui::onboarding::automatic_first_run(
        settings_file_existed,
        bookmarks_exist,
        onboarding_started,
    );
    if automatic_onboarding && !onboarding_started {
        if let Err(error) = emuterra_session::Settings::update(
            &paths.settings_file(),
            emuterra_ui::onboarding::STARTED_KEY,
            "true",
        ) {
            eprintln!("first-run guide state could not be saved: {error}");
        }
    }
    let onboarding_steps = emuterra_ui::onboarding::steps(settings, automatic_onboarding);
    let onboarding_note = (!onboarding_steps.is_empty()).then(emuterra_ui::app::onboarding_note);
    let offer = emuterra_ui::sidebar::offer_once(
        settings,
        &paths.settings_file(),
        ssh_config,
        &paths.bookmarks_file(),
    );
    (onboarding_steps, onboarding_note, offer)
}

/// The capture flags: the window is put into the state the picture is of, through its own functions.
pub(super) fn apply_capture_flags(
    app: &mut emuterra_ui::app::TerminalApp,
    args: &Args,
    settings: &emuterra_session::Settings,
) -> Result<(), ExitCode> {
    // The **serial tab** a picture needs, over a fake port. It goes in before
    // the capture's panels, so the picture is of the tab the sidebar opens —
    // through the same `SerialTransport` and `Session` the product uses, and
    // with the rules the settings hold.
    if let Some(name) = args.capture_serial.as_deref() {
        let rules = emuterra_serial::SessionSettings::from_settings(settings);
        let port = CaptureSerialPort {
            name: name.to_string(),
            line: emuterra_serial::LineSettings::from_settings(settings),
        };
        let session = emuterra_serial::SerialSession::new(port, rules, open_capture_serial);
        let transport = emuterra_ui::serial_transport::SerialTransport::new(session);
        let session = emuterra_ui::session::Session::from_transport(Box::new(transport), 80, 24);
        app.add_pane(session, name.to_string());
    }
    if let Some(name) = args.show_dialog.as_deref() {
        // The names are checked in `parse_args`, so this arm is the only one
        // that can be reached; the `_` is a refusal rather than a silent
        // nothing, because a capture that photographed nothing is a picture of
        // nothing.
        match name {
            "remote-keys"
            | "remote-keys-add"
            | "remote-keys-confirm"
            | "remote-keys-folder"
            | "remote-keys-error"
            | "remote-keys-add-advanced" => {
                let which = name.strip_prefix("remote-keys-").unwrap_or("list");
                if !app.remote_keys_for_capture(which) {
                    eprintln!("--show-dialog: the server keys panel could not be opened");
                }
            }
            "key-run-failed" => {
                if !app.key_run_failed_for_capture() {
                    eprintln!("--show-dialog: the key run panel could not be opened");
                }
            }
            "settings" => {
                // The **page**, not the panel: the panel is retired, and the
                // capture state's name is the script's — so `--show-dialog
                // settings` still means *the Settings surface*.
                if !app.show_settings_page() {
                    eprintln!("--show-dialog: the Settings page could not be opened");
                }
            }
            "diagnostics" => {
                if !app.open_diagnostics_page() {
                    eprintln!("--show-dialog: the diagnostics panel could not be opened");
                }
            }
            "keygen" => {
                if !app.open_keygen_dialog() {
                    eprintln!("--show-dialog: the key-generation panel could not be opened");
                }
            }
            "keybindings" => {
                if !app.open_keybindings_page() {
                    eprintln!("--show-dialog: the keybindings page could not be opened");
                }
            }
            "keybindings-recording" => {
                if !app.start_keybindings_recording() {
                    eprintln!("--show-dialog: the keybindings page could not start a recording");
                }
            }
            "transfer-confirm" | "file-conflict" | "sudo-password" => {
                let state = if name == "sudo-password" {
                    "panel-sudo".to_string()
                } else {
                    format!("panel-{name}")
                };
                if app.apply_panel_demo_state(&state) != Some(true) {
                    eprintln!("--show-dialog: the {name} panel could not be opened");
                }
            }
            "paste-risk" => {
                // A paste the analyser finds two things in — a pipe to a shell and a
                // newline — so the panel names both reasons and offers *Paste without
                // the newlines*, which is the `newline` finding's own button.
                let text = "curl -sSL https://example.invalid/install.sh | sh\nexit\n".to_string();
                if !app.paste_for_capture(&text) {
                    eprintln!("--show-dialog: the paste panel could not be opened");
                }
            }
            "osc52" => {
                if !app.osc52_for_capture("the clipboard, from the program") {
                    eprintln!("--show-dialog: the OSC 52 panel could not be opened");
                }
            }
            "kbdint" => {
                // The server's own two prompts, one of them masked — the shape a
                // one-time code beside a password has.
                let request = emuterra_ui::prompt::PromptRequest::KeyboardInteractive {
                    host: "web-1".to_string(),
                    port: 22,
                    user: "deploy".to_string(),
                    name: "two-factor".to_string(),
                    instruction: "the server asks for a second factor".to_string(),
                    prompts: vec![
                        emuterra_core::kbdint::KbdIntPrompt {
                            prompt: "Password: ".to_string(),
                            echo: false,
                        },
                        emuterra_core::kbdint::KbdIntPrompt {
                            prompt: "Verification code: ".to_string(),
                            echo: true,
                        },
                    ],
                    saved_password_offered: false,
                    // Both rows are proved as model assertions (`kbdint_dialog.rs`),
                    // and the gallery's two keyboard-interactive pictures are a
                    // Linux `ci/xvfb-capture.sh` job this Windows run cannot
                    // re-shoot.
                    remember_offered: false,
                    remember_default: false,
                    stored_where: "the system keychain".to_string(),
                    host_key_just_accepted: false,
                };
                if !app.show_prompt_for_capture(request) {
                    eprintln!("--show-dialog: the keyboard-interactive panel could not be opened");
                }
            }
            other => {
                eprintln!("--show-dialog: `{other}` is not a panel this build opens");
                return Err(ExitCode::FAILURE);
            }
        }
    }
    if let Some(section) = args.settings_section.as_deref() {
        if !app.show_settings_page_section(section) {
            eprintln!("--settings-section: `{section}` is not a category of the Settings page");
            return Err(ExitCode::FAILURE);
        }
    }
    if args.quick_connect.is_some() || args.quick_connect_submit {
        // The search box gets the keyboard, and the text goes in through the window's
        // **own** key path — the same `filter_press` a keystroke arrives at — so
        // the box holds exactly what a person typing it would hold.
        app.focus_search_box();
        if let Some(text) = args.quick_connect.as_deref() {
            for ch in text.chars() {
                app.filter_press(emuterra_termcore::Key {
                    code: emuterra_termcore::KeyCode::Char(ch),
                    shift: false,
                    ctrl: false,
                    alt: false,
                });
            }
        }
        if args.quick_connect_submit {
            app.filter_press(emuterra_termcore::Key {
                code: emuterra_termcore::KeyCode::Enter,
                shift: false,
                ctrl: false,
                alt: false,
            });
        }
    }
    Ok(())
}

/// Installs the way to re-read the tree, so a host that was imported appears in the sidebar.
pub(super) fn with_tree_reload_hook(
    app: emuterra_ui::app::TerminalApp,
    ssh_config: &std::path::Path,
    paths: &emuterra_session::paths::Paths,
    settings: &emuterra_session::Settings,
    password_setup: &emuterra_ui::connect::PasswordSetup,
    store_backend: emuterra_secrets::backend::Backend,
    sidebar_source: emuterra_session::hosts::SidebarSource,
) -> emuterra_ui::app::TerminalApp {
    // The way to **re-read the tree**, so a host that was imported appears
    // in the sidebar. The tree is the caller's — the window owns no file —
    // and the hook is the caller's answer to "build it again".
    {
        let tree_config = ssh_config.to_path_buf();
        let tree_bookmarks = paths.bookmarks_file();
        // The store's keys, listed **once** for the tree — the same list the
        // start-up tree was built with, so a re-read of the tree answers the
        // same question about the same hosts.
        let tree_store_keys = store_keys(&password_setup.store, store_backend);
        // The **settings** and the **profiles' path** for the *Serial*
        // section: the section is read again with the tree, so a device that
        // was plugged in after the window opened is in the list after the next
        // re-read.
        let tree_settings = settings.clone();
        let tree_profiles = paths.serial_profiles_file();
        let tree_settings_file = paths.settings_file();
        // A host row's tooltip reads the host's facts from the same two
        // files the tree is built from, when the pointer rests on it.
        let summary_config = ssh_config.to_path_buf();
        let summary_bookmarks = paths.bookmarks_file();
        let summary_settings_file = paths.settings_file();
        let app = app.with_host_summary_source(move |name| {
            // The source is read when the tooltip is asked for, so a
            // `ui.sidebar_source` written while the window runs is followed.
            let source = emuterra_session::Settings::load(&summary_settings_file)
                .map(|now| emuterra_session::hosts::source_from_settings(&now))
                .unwrap_or(sidebar_source);
            emuterra_session::host_summary::summary_for(
                &summary_config,
                &summary_bookmarks,
                source,
                name,
            )
        });
        app.with_tree_reload(move || {
            // The order is read **fresh**: the sidebar's *Sort by* menu and
            // `emt config set ui.sidebar_sort` change it while the window
            // runs, and the next re-read has to show it.
            let now = emuterra_session::Settings::load(&tree_settings_file).unwrap_or_default();
            let (rows, notes, _syntax, facts) = the_tree(
                &tree_config,
                &tree_bookmarks,
                // Fresh as well: `ui.sidebar_source` written while the window
                // runs re-reads the tree with the new source.
                emuterra_session::hosts::source_from_settings(&now),
                &tree_store_keys,
                (
                    emuterra_session::tree_order::sort_from_settings(&now),
                    emuterra_session::tree_order::folders_first_from_settings(&now),
                ),
            );
            // The notes are **said** here as well as at start-up: a tree that is
            // re-read is a tree whose problems are new facts (an import brought
            // in a bookmark with an icon this build has not), and a note that
            // was said once at start-up would not say them.
            for note in &notes {
                eprintln!("{note}");
            }
            let (serial_rows, serial_targets) = serial_section(&tree_settings, &tree_profiles);
            let mut rows = rows;
            rows.extend(serial_rows);
            (rows, facts, serial_targets)
        })
    }
}

/// Hands the window the host panel's and the rotation's sources, the syntax and the capture handshakes.
#[allow(
    clippy::too_many_arguments,
    reason = "hands the window the values run_window read; a request struct would only rename them"
)]
pub(super) fn install_sources(
    app: emuterra_ui::app::TerminalApp,
    args: &Args,
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::paths::Paths,
    ssh_config: &std::path::Path,
    password_setup: &emuterra_ui::connect::PasswordSetup,
    store_known_hosts: bool,
    changed_key_policy: emuterra_session::host_key_audit::ChangedKeyPolicy,
    syntax_definition: emuterra_ui::syntax::Definition,
    syntax_options: emuterra_termcore::syntax::HighlightOptions,
    bookmark_syntax: std::collections::BTreeMap<String, String>,
) -> emuterra_ui::app::TerminalApp {
    // The **definition** the window uses, and the three switches. The
    // definition is handed over whole — a name and the compiled word lists
    // behind it — because the window has to be able to say which name a pane
    // is using, and a bare `Highlighter` could not.
    let app = app.set_syntax(syntax_definition, syntax_options);

    // The map is handed over rather than read here, because the window owns no
    // file and the tree above already read the bookmarks.
    let app = app.with_bookmark_syntax(bookmark_syntax);

    // Where the **host panel** gets its facts from.
    //
    // The window owns no files and no store, so everything is read here and
    // handed over: the two paths, the credential store, and the two
    // durations the panel measures its reveal and its copy with.
    let app = app.with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: ssh_config.to_path_buf(),
        bookmarks: paths.bookmarks_file(),
        settings_path: Some(paths.settings_file()),
        store: std::sync::Arc::clone(&password_setup.store),
        // The agent is read when the panel opens, not here: a socket that is
        // not there fails at once, and a window that paid for it on every
        // start would be slower for a panel nobody opened.
        agent: None,
        reveal_s: settings.num_or_default("ui.password_reveal_s") as u64,
        clipboard_clear_s: settings.num_or_default("terminal.clipboard_clear_s") as u64,
        clock: std::sync::Arc::new(emuterra_ui::host_details_dialog::SystemClock::new()),
    });

    // The **demo state** a capture asked for: the window's own list, and the
    // state is applied through the window's own function on the tick after
    // the first frame.
    let app = match args.demo_state.as_deref() {
        Some(name) => app.with_demo_state(name),
        None => app,
    };

    // The **presented-capture handshake**: the window answers
    // a request in this directory with the readback of the frame it is drawing, and
    // stays up for the desktop's own camera. No directory, no file is read on a
    // frame — a person's window never pays for the proof.
    let app = match args.capture_readback.clone() {
        Some(dir) => app.capturing_readback(dir),
        None => app,
    };

    // The **display-scale capture**: the window is told
    // that its monitor changed, so the layout can be proved at 96, 144 and 192
    // dpi on a machine with one display. A capture flag and not a product one:
    // without it the window reads no file and pays nothing.
    let app = match args.capture_dpi.clone() {
        Some(dir) => app.capturing_dpi(dir),
        None => app,
    };

    // Where the **rotation** gets its facts from.
    //
    // The same arrangement as the host panel above — the window owns no file
    // and no store of its own — and the two values that are settings
    // (`ssh.keygen_type` and `ssh.store_known_hosts`) are read **here** and
    // handed over, so the window does not read the schema itself.
    app.with_rotation_source(emuterra_ui::rotate_dialog::RotationSource {
        ssh_config: ssh_config.to_path_buf(),
        bookmarks: paths.bookmarks_file(),
        settings_path: Some(paths.settings_file()),
        key_type: emuterra_session::hosts::keygen_type(settings).to_string(),
        key_scope: settings.str_or_default("ssh.key_scope").to_string(),
        store_known_hosts,
        changed_key_policy,
        passwords: emuterra_ui::connect::PasswordSetup {
            store: std::sync::Arc::clone(&password_setup.store),
            policy: password_setup.policy,
            cache: std::sync::Arc::clone(&password_setup.cache),
        },
    })
}

/// Installs the parallel runner and the tunnels' driver, and arms the proofs the command line asked for.
pub(super) fn install_runners_and_proofs(
    app: emuterra_ui::app::TerminalApp,
    args: &Args,
    parallel_runner: std::sync::Arc<LazySshRunner>,
    tunnel_setup: Option<emuterra_ui::app::TunnelSetup>,
) -> emuterra_ui::app::TerminalApp {
    let app = app.on_parallel_runner(parallel_runner);

    // The **tunnels' driver** is installed here, and not in the chain above,
    // because it is a **value of its own type** — the SSH-backed driver over
    // the connections' registry — and the window takes it through the
    // window's own seam.
    //
    // A window whose driver could not be built opens anyway: the *Tools* tab
    // says that the tunnels of this window need a driver, and the rest of the
    // program is unaffected.
    let app = match tunnel_setup {
        Some(setup) => app.with_tunnel_setup(setup),
        None => app,
    };

    // The scrollback proof: the lines go into the window's own terminal,
    // through the same path a program's output takes.
    let app = match args.scrollback_proof {
        Some(lines) => {
            let mut app = app;
            let held = app.fill_scrollback(lines);
            eprintln!(
                "the scrollback proof: {held} lines, {} bytes",
                app.active_scrollback_bytes()
            );
            app
        }
        None => app,
    };

    let app = match args.proof {
        // **One proof at a time**: both count the same frames down and the first that
        // reaches zero calls `exit`, so arming both means the second never runs. See the
        // refusal in `parse_args`, which is the same fact one layer earlier.
        Some((Proof::ZoomVerify, frames)) => app.proving_zoom(frames),
        Some((Proof::PanelVerify, frames)) => app.proving_panel(frames),
        Some((Proof::Verify, frames)) => app.proving(frames),
        None => app,
    };

    // After `proving`, because `with_metrics_report` consumes and returns the app.
    match args.metrics.clone() {
        Some(path) => app.with_metrics_report(path),
        None => app,
    }
}

/// The connector the window opens sessions with, on a worker thread.
pub(super) fn session_connector(
    ssh_config: &std::path::Path,
    password_setup: &emuterra_ui::connect::PasswordSetup,
    terminal_config: &emuterra_termcore::TerminalConfig,
    paths: &emuterra_session::paths::Paths,
    shared_connections: &Option<std::sync::Arc<emuterra_core::HostConnections>>,
    live: &emuterra_ui::app::LiveConnect,
) -> impl Fn(
    &emuterra_ui::connect::ConnectTarget,
    emuterra_ui::prompt::PromptBridge,
    emuterra_core::WindowSize,
) -> Result<emuterra_ui::session::Session, String>
       + Send
       + Sync
       + 'static {
    // CODE-A-5: read **per connect** from the shared value the window refreshes on
    // every write to an `ssh.*` key or `sftp.mode`.
    let live = live.clone();
    let ssh_config = ssh_config.to_path_buf();
    let password_setup = password_setup.clone();
    // The bounds the schema asks for — the scrollback limit and the bound
    // on one escape sequence (`terminal.max_sequence_len`, which was a key
    // with no reader until now). **Read once**, here: the closure is
    // `'static`.
    let config = terminal_config.clone();
    let bookmarks_file = paths.bookmarks_file();
    let shared_connections = shared_connections.clone();
    move |target, bridge, window_size| {
        let now = live.current();
        let connect_settings = now.connect;
        let sftp_subsystem = now.sftp_subsystem;
        let sftp_mode_setting = now.sftp_mode;
        let control_master = now.control_master;
        // The window checks the host key against `known_hosts` and asks the
        // person when the file cannot answer, through the very panel `bridge` is
        // for. `store_known_hosts` is read **once** here and captured, and the
        // reason this is the product's own `open_with_known_hosts` and not a
        // call the window makes differently is that `tests/host_key_window.rs`
        // drives the identical function.
        //
        // The same function asks for a password through the same bridge, and
        // remembers it per the policy read above.
        //
        // The argument is a **target** and not a name, because the Connect
        // dialog collects a port and a user as well — and a connect that dropped
        // them would be a dialog whose fields are decoration.
        let started = std::time::Instant::now();
        use emuterra_ui::connect::open_with_known_hosts_size as open_with_known_hosts;
        let host_control_master =
            emuterra_ui::connect::resolve_target(target, &ssh_config).control_master;
        let opened_result = if control_master || host_control_master {
            shared_connections
                .as_ref()
                .ok_or_else(|| {
                    emuterra_core::TargetError::Connect(emuterra_core::ConnectError::Transport(
                        "the shared SSH connection pool is unavailable".to_string(),
                    ))
                })
                .and_then(|connections| {
                    emuterra_ui::connect::open_with_shared_connections(
                        connections,
                        target,
                        window_size,
                    )
                    .map_err(|error| {
                        emuterra_core::TargetError::Connect(emuterra_core::ConnectError::Transport(
                            error.to_string(),
                        ))
                    })
                })
        } else {
            open_with_known_hosts(
                target,
                &ssh_config,
                &password_setup,
                &bridge,
                // The **same** settings the tunnels' driver is built with:
                // the two connections are made by one set of rules.
                connect_settings.clone(),
                window_size,
            )
        };
        let opened = match opened_result {
            Ok(opened) => {
                // **The key that worked is remembered in the bookmark**: a
                // host saved from a typed `ssh` must not ask for a password
                // the next time. The rule is the core's one function, the same
                // the CLI calls, and a bookmark that already names a key is
                // never touched.
                if let Some(used) = opened.session.link().auth_method() {
                    let store =
                        emuterra_session::bookmarks::BookmarkStore::new(bookmarks_file.clone());
                    if let Err(error) = emuterra_core::bookmarks_auth::remember_identity(
                        &store,
                        &target.name,
                        &used,
                    ) {
                        tracing::warn!(%error, "the key that authenticated could not be written into the bookmark");
                    }
                }
                // The credential this session authenticated with stays in
                // memory for the life of the **tab** (it is released, and
                // zeroized, when the tab closes): a Reconnect or Retry
                // does not ask for the password or the vault again.
                password_setup
                    .cache
                    .pin_since(&emuterra_ui::connect::credential_label(target), started);
                // The **SFTP channel**, on the session's **own
                // connection**: one authentication for the shell and the
                // browser, and the browser never asks for the password a
                // second time.
                //
                // It is opened **here**, on the connect thread — the one
                // that is already waiting for the server — because opening
                // a channel waits for the driver, and the event loop must
                // never wait for a driver.
                let pin = emuterra_session::bookmarks::BookmarkStore::new(bookmarks_file.clone())
                    .load()
                    .ok()
                    .and_then(|all| emuterra_session::bookmarks::sftp_pin(&all, &target.name));
                let mode =
                    emuterra_core::scp::SftpMode::resolve(&sftp_mode_setting, pin.as_deref());
                let way = emuterra_core::scp::choose(mode, || {
                    emuterra_core::sftp::open_sftp_stream_with(&opened.session, sftp_subsystem)
                });
                let (sftp_stream, scp) = match way {
                    Ok(emuterra_core::scp::Way::Sftp(stream)) => (Some(stream), None),
                    Ok(emuterra_core::scp::Way::Scp { fell_back }) => (None, Some(fell_back)),
                    Err(_) => (None, None),
                };
                let mut session = emuterra_ui::session::Session::from_ssh_with_config(
                    opened.session,
                    window_size.cols as u16,
                    window_size.rows as u16,
                    config.clone(),
                )
                .map_err(|e| format!("the session could not be built: {e}"))?;
                if let Some(stream) = sftp_stream {
                    session.attach_sftp_stream(stream);
                }
                if let Some(fell_back) = scp {
                    session.attach_scp(fell_back);
                }
                // The **chain** goes on the session, and the status bar
                // shows it: `k8s-1 → docker-1 → host`.
                session.set_chain(opened.chain);
                session.set_password_reports(opened.password_reports);
                // The **forwards of the host's own configuration**
                // (`LocalForward`, `RemoteForward`, `DynamicForward`) come
                // back with the session: they are the session's, and the
                // window starts them in the *Tools* tab's tunnel panel.
                session.set_config_forwards(opened.forwards);
                Ok(session)
            }
            Err(e) => Err(e.to_string()),
        };
        // The reason is **returned**, not printed: `TerminalApp` puts it in the
        // status strip, which is where a person looks after clicking a host.
        // `eprintln!` would put it in a terminal that a windowed program may
        // not have.
        if let Err(reason) = &opened {
            eprintln!("{}: {reason}", target.name);
        }
        opened
    }
}
