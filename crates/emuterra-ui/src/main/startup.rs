use super::*;

/// The configured RSS sample interval; zero disables sampling.
pub(super) fn rss_log_interval(settings: &emuterra_session::Settings) -> std::time::Duration {
    std::time::Duration::from_secs(settings.num_or_default("ui.rss_log_seconds").max(0.0) as u64)
}

/// Everything `run_window` reads before it decides anything: the paths, the
/// settings (with the profile applied), the problems found in the person's files and
/// the installed translator.
pub(super) struct Startup {
    pub(super) paths: emuterra_session::paths::Paths,
    pub(super) ssh_config: std::path::PathBuf,
    pub(super) settings: emuterra_session::Settings,
    pub(super) settings_file_existed: bool,
    pub(super) config_problems: Vec<String>,
    /// Held for the life of the window, as the installed language was.
    pub(super) translator: emuterra_session::i18n::Translator,
    pub(super) override_notes: Vec<String>,
}

/// Of [`run_window`]: resolve the paths, install the crash reporter, load the
/// settings and the language. `Err` is the exit code of a start that cannot go on.
pub(super) fn startup(args: &Args) -> Result<Startup, ExitCode> {
    // The paths come from `emuterra_session::Paths`, and the settings from the file
    // it names — **not** from a default that pretends the user's file does not
    // exist. A missing or unreadable `settings.toml` falls back to the schema's own
    // values, because a window that refuses to appear over a bad config is worse
    // than one drawn at the defaults.
    let mut paths = emuterra_session::paths::Paths::resolve();
    // A capture reads the person's **own** directories unless it is told not to:
    // the sidebar is built from the bookmarks, so a picture taken against the
    // real `bookmarks.toml` would put real host names into a PNG — and
    // `crates/emuterra-secrets/tests/no_real_hosts.rs` cannot read a PNG. The
    // directory is the caller's, and nothing of the person's own is touched.
    if let Some(dir) = args.capture_dir.as_ref() {
        paths.config = dir.clone();
        paths.data = dir.clone();
        paths.cache = dir.clone();
    }
    // The log of host keys accepted without asking; the library resolves no
    // directory of its own.
    emuterra_ui::prompt::install_host_key_audit(paths.host_key_audit_file());

    // The ssh config the window reads. It is resolved **here**, before
    // anything else, because the crash reporter needs it: a report that named
    // the person's hosts would be a report the person cannot send.
    let ssh_config = args
        .ssh_config
        .clone()
        .unwrap_or_else(|| paths.ssh_config_file());

    // The **crash reporter**: a panic writes a file the person can send to
    // somebody else, and the file holds **no home path** and **no host name**.
    //
    // The hook is installed **here**, before anything else can panic, and the
    // redactor is given the ssh config so that the names the config names are
    // hidden. The config is read **when a report is written** and not now, so
    // a program that never crashes never parses it.
    //
    // **Nothing is sent.** The file is written locally and stays here; sending
    // it is a separate, explicit act (`telemetry.crash_reports`, `off` by
    // default).
    {
        let mut redactor = emuterra_core::crash::Redactor::new();
        redactor.hide_configured_hosts(&ssh_config);
        let build = emuterra_ui::build_info::crash_build();
        if let Err(e) = emuterra_core::crash::install(&paths.crashes_dir(), build, redactor) {
            // A fault and not a refusal: the window opens anyway, and the
            // person is told that a panic would leave no report.
            eprintln!("the crash reporter could not be installed: {e}");
        }
    }

    // A `settings.toml` that cannot be used: the window opens on the schema's defaults, and the
    // person is **told** — on the status strip and in a notice, with the file, the line and
    // column, and the fallback — instead of one line on a stderr nobody reads.
    let settings_file_existed = paths.settings_file().exists();
    let mut config_problems: Vec<String> = Vec::new();
    let mut settings = match emuterra_session::Settings::load(&paths.settings_file()) {
        Ok(s) => s,
        Err(e) => {
            let note = emuterra_ui::config_notes::settings_problem(&paths.settings_file(), &e);
            eprintln!("{note}");
            config_problems.push(note);
            emuterra_session::Settings::default()
        }
    };
    config_problems.extend(emuterra_ui::config_notes::file_notes(&paths, &settings));
    if let Some(profile) = args.profile.as_deref() {
        if let Err(e) = settings.activate_profile(profile) {
            eprintln!("cannot apply settings profile `{profile}`: {e}");
            return Err(ExitCode::FAILURE);
        }
    }

    // The **sweep** of the abandoned part files: a transfer killed between
    // the write and the rename leaves its `.emuterra-part-<token>` file next
    // to the destination, and the journal is what says which file that is.
    // The sweep removes **only** the part files the journal can name — the
    // tasks that will not be resumed — and a part file the journal cannot
    // name is left alone.
    //
    // It runs on a **worker thread**, so the first frame is not held up by a
    // file removal, and it is the same sweep the command line runs
    // (`emuterra_core::sweep`).
    {
        let journal = paths.transfers_journal(&settings);
        std::thread::spawn(move || {
            emuterra_core::sweep::sweep_journal_at(&journal);
        });
    }

    // The catalogue the person's settings name (and the profile may have changed
    // `ui.language`), installed **before the first paint**: every row, panel and
    // note reads its words through the global translator. The override directory
    // is `i18n/` beside `settings.toml`, where a correction can be made without
    // rebuilding the program.
    let translator = emuterra_ui::app::install_language(&settings, &paths);
    // The **override catalogues' problems** — the lines of the person's own
    // file the reader could not use. They go on the status strip with the
    // other facts about this machine, because a correction that silently did
    // not happen is a correction the person cannot see.
    let override_notes = emuterra_ui::app::override_problem_notes(&translator);
    Ok(Startup {
        paths,
        ssh_config,
        settings,
        settings_file_existed,
        config_problems,
        translator,
        override_notes,
    })
}

/// The single-instance decision of [`run_window`]: the socket's endpoint and limits, whether
/// this window is independent of a running one, and the lock it holds if it took it.
pub(super) struct InstanceClaim {
    pub(super) endpoint: emuterra_ipc::Endpoint,
    pub(super) timeout: std::time::Duration,
    pub(super) max_message: u64,
    pub(super) dedup_entries: usize,
    pub(super) independent: bool,
    /// Held until the process ends; the file's `Drop` releases it.
    pub(super) _lock: Option<emuterra_ipc::InstanceLock>,
}

/// Of [`run_window`]: the single-instance rules. `Err` is the exit code of a start that
/// hands its command line to the running window, or is refused.
pub(super) fn claim_instance(
    args: &Args,
    paths: &emuterra_session::paths::Paths,
    settings: &emuterra_session::Settings,
) -> Result<InstanceClaim, ExitCode> {
    // ── The single instance ─────────
    //
    // The **socket is the authority**: a window that is running answers it,
    // whatever the lock file says. The lock file is the second opinion, and it
    // is asked only when the socket did not answer — and a lock whose holder
    // cannot be **proven** alive is a lock whose holder is gone, so a file
    // nobody can explain never refuses a start for ever.
    let endpoint = emuterra_ipc::Endpoint::resolve(
        settings.str_or_default("cli.ipc_path"),
        &paths.ipc_socket(settings),
    );
    let timeout =
        std::time::Duration::from_millis(settings.num_or_default("cli.ipc_timeout_ms") as u64);
    let max_message = settings.num_or_default("cli.ipc_max_message_bytes") as u64;
    let dedup_entries = settings.num_or_default("cli.ipc_dedup_entries") as usize;
    let instance_mode = settings.str_or_default("general.single_instance");
    let a_window_runs = emuterra_ui::ipc_server::a_window_answers(&endpoint, timeout)
        || emuterra_ipc::holder_is_alive(&paths.instance_lock());
    // A **spawned** second window is independent: it has no socket of its own,
    // and the window that is already running keeps the one it has.
    //
    // A **capture** is independent in the same way, and for the same reason:
    // it is a private, scripted window that must open **even when the machine
    // already runs a window** — a capture that handed its command line to the
    // running window and exited would leave the script with no window and no
    // picture, and the reason would be an instance that has nothing to do with
    // the picture. So a capture never hands over, and it never holds the
    // running window's endpoint either: when another instance holds it, the
    // capture opens **alone**, exactly as a spawned second window does.
    let independent = a_window_runs && (instance_mode == "spawn" || args.is_capture());
    if a_window_runs && !independent {
        match instance_mode {
            "reuse" => {
                // The **hand-over**: the hosts on the command line go to the
                // window that is running, and this process exits.
                match hand_over(&endpoint, &args.hosts, timeout, max_message) {
                    Ok(()) => return Err(ExitCode::SUCCESS),
                    Err(e) => {
                        // The window went away in between. Opening a window of
                        // our own is better than exiting and leaving the
                        // person with nothing at all.
                        eprintln!(
                            "the running window did not take the command line ({e}); this window opens its own"
                        );
                    }
                }
            }
            "error" => {
                eprintln!(
                    "another Emuterra window is already running, and `general.single_instance` is `error`"
                );
                return Err(ExitCode::from(9));
            }
            _ => {}
        }
    }
    // The **lock**: taken by the window that serves the socket, and held for
    // as long as the process lives — the file's `Drop` is what releases it.
    let lock = if independent {
        None
    } else {
        match emuterra_ipc::InstanceLock::try_take(&paths.instance_lock()) {
            Ok(Some(lock)) => Some(lock),
            // Somebody took it in the moment between the question and this
            // line: the socket is the authority, and it did not answer, so
            // this window carries on without the lock.
            Ok(None) => None,
            Err(e) => {
                eprintln!("the single-instance lock could not be taken: {e}");
                None
            }
        }
    };
    Ok(InstanceClaim {
        endpoint,
        timeout,
        max_message,
        dedup_entries,
        independent,
        _lock: lock,
    })
}

/// Starts the IPC server and the MCP host for a window that owns the socket, and hands the
/// window its bridge. A window that cannot have the socket says so and carries on.
pub(super) fn start_ipc(
    mut app: emuterra_ui::app::TerminalApp,
    claim: &InstanceClaim,
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::paths::Paths,
    store: &std::sync::Arc<dyn emuterra_secrets::SecretStore>,
) -> emuterra_ui::app::TerminalApp {
    // The **IPC server**: the socket a second program talks to this window
    // over.
    //
    // It is started **here**, after the window is built, because the secret
    // prompt is asked through the **window's own** prompt bridge — and the
    // bridge belongs to the window.
    //
    // A window that cannot have the socket says so and carries on: a window
    // with no socket is still a window, and refusing to open because the
    // socket is taken would be a worse answer than the one the socket gives.
    // The levels that let the assistant act without asking warn in the log
    // and on the status strip, whatever the transport.
    emuterra_ui::mcp_host::announce(settings);
    let ipc_wakeup = emuterra_ui::ipc_server::Wakeup::default();
    if !claim.independent {
        match app.prompt_bridge() {
            Some(prompts) => {
                match emuterra_ui::ipc_server::IpcServer::start(
                    claim.endpoint.clone(),
                    claim.max_message,
                    claim.dedup_entries,
                    claim.timeout,
                    ipc_wakeup.clone(),
                    prompts,
                ) {
                    Ok((_server, bridge)) => {
                        app = app.with_ipc(bridge, ipc_wakeup.clone());
                        // The **MCP server over the network**: the window
                        // hosts it, and the strip says when it is
                        // listening.
                        //
                        // It is started **here**, after the socket is open,
                        // because a tool that needs a live session is
                        // answered by the window over that socket — the
                        // same bridge, the same gate and the same
                        // confirmation panel that the stdio server uses.
                        emuterra_ui::mcp_host::start(
                            settings,
                            std::sync::Arc::clone(store),
                            paths.ai_audit_file(settings),
                        );
                    }
                    Err(e) => {
                        eprintln!("the IPC socket could not be opened: {e}");
                    }
                }
            }
            None => {
                eprintln!("the IPC socket could not be opened: this window has no prompt bridge");
            }
        }
    }
    app
}

/// The last phase of [`run_window`]: the command line's hosts, the one observer (first-frame
/// marker and hit map) and the event loop.
pub(super) fn run_app(
    mut app: emuterra_ui::app::TerminalApp,
    hosts: &[String],
    capture_hits: Option<std::path::PathBuf>,
    paths: &emuterra_session::paths::Paths,
    settings: &emuterra_session::Settings,
) -> ExitCode {
    // The **hosts on the command line**: a tab for each of them, through the
    // **quick-connect row's own path** — the same function the row's `Enter`
    // takes, so a host named on the command line and a host typed into the
    // row are the same act.
    for host in hosts {
        let _ = app.open_host_by_name(host);
    }
    // The **first-frame marker** and the hit map, written for a driving script —
    // **one** observer, because the window has one.
    //
    // The **observer** is the only place that can see the window's own geometry
    // after a frame: it is called with the window's state, and the state is what
    // holds the hit map. The file is rewritten only when its contents change,
    // because a frame that changes nothing does not need a new file — and a
    // script that reads it while it is being written would read half a file.
    //
    // The **marker** is the updater's own: the staging swapped a new build
    // into place before this process started and kept the one it replaced, and
    // the rollback is armed — this build has to prove itself within this start.
    // The marker says that it did. It is written **once**, on the first turn of
    // the loop, and **only** when the updater is waiting for it: a run that was
    // never swapped writes nothing.
    let hit_map_path = capture_hits;
    let rollback = first_frame_marker(paths, settings);
    let marked = std::sync::atomic::AtomicBool::new(false);
    let last = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let seen = last.clone();
    app = app.with_observer(move |window| {
        // The marker the rollback reads: written once, on the first tick that
        // follows a **presented** frame. The frame count is asked *before*
        // the flag is swapped, or a tick with no frame would spend the flag.
        if window.frames_drawn() > 0 && !marked.swap(true, std::sync::atomic::Ordering::Relaxed) {
            if let Some(rollback) = rollback.as_ref() {
                let _ = rollback.mark_first_frame();
            }
        }
        let Some(path) = hit_map_path.as_ref() else {
            return;
        };
        let text = emuterra_ui::driver_text::hit_map_text(window);
        {
            let Ok(mut previous) = seen.lock() else {
                return;
            };
            if *previous == text {
                return;
            }
            *previous = text.clone();
        }
        // **Atomically**: a driver reads this file while the window is still
        // drawing, and `fs::write` truncates before it writes — a read that lands
        // in that gap sees a map with no targets, and a sweep then reports a real
        // control as "not found". A temporary file in the same directory and a
        // rename make a reader see the old map or the new one and never half of
        // either.
        let temporary = path.with_extension("tmp");
        if std::fs::write(&temporary, text).is_ok() {
            let _ = std::fs::rename(&temporary, path);
        }
    });

    let outcome = app.run();
    // An edited copy gets its last save before the process goes, for as long
    // as a transfer may stall.
    let stall = settings.int_or_default("transfer.timeout.stall_ms").max(0);
    emuterra_ui::edit_worker::wait_for_ending(std::time::Duration::from_millis(stall as u64));
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("the window failed: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The RSS sampling interval and its log file (zero keeps sampling off).
pub(super) fn open_rss_sink(
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::paths::Paths,
) -> (std::time::Duration, Option<std::fs::File>) {
    let rss_every = rss_log_interval(settings);
    let rss_sink = if rss_every.is_zero() {
        None
    } else {
        let path = paths.logs_dir().join("rss.log");
        match std::fs::create_dir_all(paths.logs_dir()).and_then(|()| {
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
        }) {
            Ok(file) => Some(file),
            Err(error) => {
                eprintln!("the RSS log could not be opened: {error}");
                None
            }
        }
    };
    (rss_every, rss_sink)
}

/// The terminal configuration every session is built with; the scrollback
/// proof raises its limits.
pub(super) fn terminal_config_for(
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::paths::Paths,
    args: &Args,
) -> emuterra_termcore::TerminalConfig {
    let mut terminal_config = emuterra_ui::session::config_from_settings(settings, paths);
    if let Some(lines) = args.scrollback_proof {
        terminal_config.limits.scrollback = lines;
        terminal_config.limits.scrollback_memory_lines = lines;
        // And **no file**: a measurement must not write outside the place it
        // was told to write.
        terminal_config.scrollback_spill_dir = None;
    }
    // Before the first pane: a killed window leaves its history files behind,
    // and the lock on a live window's files keeps them.
    if let Some(dir) = &terminal_config.scrollback_spill_dir {
        emuterra_termcore::remove_orphans(dir);
    }
    terminal_config
}

/// The prompt channel, the credential store and its session cache.
pub(super) fn password_setup_from(
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::paths::Paths,
) -> (
    emuterra_ui::prompt::PromptBridge,
    emuterra_ui::prompt::PromptInbox,
    emuterra_ui::connect::PasswordSetup,
    Option<String>,
    emuterra_secrets::backend::Backend,
) {
    let (bridge, inbox) = emuterra_ui::prompt::prompt_channel();
    // The vault locks itself when idle.
    emuterra_secrets::set_default_idle_lock_seconds(
        u64::try_from(settings.int_or_default("secrets.vault.idle_lock_seconds")).unwrap_or(900),
    );
    let (password_setup, store_note, store_backend) = {
        let policy = emuterra_core::password::policy_from_settings(settings);
        let cache_idle = settings.num_or_default("ssh.password_cache_idle_s") as u64;
        let unlocker =
            std::sync::Arc::new(emuterra_ui::connect::BridgeUnlocker::new(bridge.clone()));
        let selected =
            emuterra_core::password::selected_store(settings, &paths.vault_file(), unlocker);
        let note = selected
            .note
            .as_deref()
            .map(|n| emuterra_session::plain_store_note(n, &paths.vault_file()));
        let backend = selected.backend;
        (
            emuterra_ui::connect::PasswordSetup {
                store: selected.store,
                policy,
                cache: std::sync::Arc::new(emuterra_core::password::SessionCache::new(
                    std::time::Duration::from_secs(cache_idle),
                )),
            },
            note,
            backend,
        )
    };
    (bridge, inbox, password_setup, store_note, store_backend)
}

/// The local shell plan, with the shell-integration scripts it points at, and
/// the two fault notes that come out of resolving it.
///
/// ## What the plan is
///
/// The shell a **local** session runs: `terminal.default_shell`, or the
/// environment's (`$SHELL` / `%COMSPEC%`) — **with the shell integration**
/// when the setting asks for it.
///
/// **Resolved once, here, and handed over** — the window owns no settings —
/// and the same function serves the `shell` example, so the two
/// cannot disagree about what the key means. A value that names a program this
/// machine does not have falls back to the platform's shell **and says so**;
/// the sentence is a fault, and it goes on the status strip with the others.
///
/// The **plan** is what the window starts its shells with; the example still
/// starts the **program** alone (`resolve_local_shell`), because the example
/// is a drawing of a window and not the product's shell story.
///
/// The local shell **with the integration**: the program, the arguments it is
/// started with (`--rcfile`, `--init-command`) and the environment it is given
/// (`ZDOTDIR`).
///
/// Resolved **here**, where the settings and the paths are, and handed over
/// whole — the window owns no settings — because a plan that could be passed
/// in halves is a plan whose halves can disagree.
pub(super) fn local_shell_setup(
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::paths::Paths,
) -> (
    emuterra_ui::session::ShellPlan,
    Option<String>,
    Option<String>,
) {
    let (local_shell_plan, shell_note) =
        emuterra_ui::session::resolve_local_shell_plan(settings, paths);

    // The **scripts** the plan points at: the shell is started with them, and a
    // shell started with a file that is not there is a shell that is not
    // integrated.
    //
    // They are written **beside `settings.toml`** — in the program's own
    // configuration directory — and **no file of the person is touched**: the
    // local bash, zsh and fish are started *with* the scripts, so the terminal
    // knows where the prompt is without anything being edited.
    //
    // They are written **only when the plan uses them**: a person who turned
    // the integration off gets no files either.
    //
    // A failure to write them is a **fault**, and a fault goes on the status
    // strip: a window that silently started a shell without the integration
    // would be a window that says nothing about the feature it cannot do.
    let integration_note = if local_shell_plan.args.is_empty() && local_shell_plan.env.is_empty() {
        None
    } else {
        match emuterra_session::shell_integration::write_scripts(&paths.shell_integration_dir()) {
            Ok(()) => None,
            Err(e) => {
                let dir = paths.shell_integration_dir().display().to_string();
                Some(emuterra_session::tr!(
                    "shell-integration.write-failed",
                    "dir" => &dir,
                    "error" => &e.to_string()
                ))
            }
        }
    };
    (local_shell_plan, shell_note, integration_note)
}
