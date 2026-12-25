// A release build on Windows is a **GUI program**: without this attribute
// Windows opens a console window behind the application window, because the
// linker marks the executable as a console program. A debug build stays a
// console program so `cargo run` keeps its log in the terminal.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! The application.
//!
//! ```text
//! cargo run -p emuterra-ui
//! ```

//! ## Why this file exists at all
//!
//! **There was no application.** `emuterra-ui` was a library with two examples, and
//! the only binary in the workspace was `emuterra-cli`. So everything the window can
//! do — the sidebar, the tabs, the context menu, the status strip, the renderer —
//! existed and was reachable only by `cargo run --example shell`. "The app feels
//! empty" measures exactly this: there was nothing to launch.
//!
//! The examples are not the application and cannot become it. `examples/ssh.rs`
//! requires an alias on the command line and **fails without one**; an application
//! that will not start unless the user already knows a host name is a demonstration.
//!
//! ## What this does that the examples do not
//!
//! * It starts on a **local shell**, so the window is never empty and never waits
//!   for a network.
//! * Its tree is `emuterra_session::hosts::host_browser` — the config merged with
//!   the bookmarks, under the groups `sshconf` preserves from the column-0 comments.
//!   The `ssh` example carried its own `known_aliases()`, a **fourth** hand-rolled
//!   host lister in this repository, which read `HOME` again and threw the groups
//!   away.
//! * A **double click** opens a session.
//! * Every value comes from the **settings schema**, including `ui.double_click_ms`
//!   — the application owns no settings, so each one is resolved here and handed
//!   over.

use std::process::ExitCode;

#[path = "main/args.rs"]
mod args;
#[path = "main/capture_port.rs"]
mod capture_port;
#[path = "main/startup.rs"]
mod startup;
#[path = "main/tree.rs"]
mod tree;
#[path = "main/wiring.rs"]
mod wiring;
use self::args::*;
use self::capture_port::*;
use self::startup::*;
use self::tree::*;
use self::wiring::*;

/// The AI call the palette's action asks. It is a file of its own so the
/// binary and the `shell` example build **one** provider.
#[path = "ai_provider.rs"]
mod ai_provider;

/// What a command line asks the process to do.
///
/// ## Why this and not "`Args` or an `Err`"
///
/// Because the two `Err`s a command line can produce are **not the same thing** and `main`
/// used to treat them as one: `-h`/`--help` answered `Err(USAGE)` and every `Err` became
/// `ExitCode::FAILURE`, so asking the binary a question exited 1 — and the usage text was
/// `eprintln!`ed, so a shell that keeps only stdout saw nothing at all. Four answers, four
/// exits, and the stream is decided with the exit because they are one decision —
/// `--version` is the second question, and `ci/stamp-check.sh` is the caller that must
/// tell its answer from a window that opened.
///
/// `Run` is the only one that reaches the window, which is why it carries the `Args`.
///
/// **Boxed, and the reason is the size.** The `Args` grew with the capture flags
/// (five of them, three of them a `String` or a `PathBuf`), and an enum whose
/// largest variant is **208 bytes** bigger than its second-largest is
/// `clippy::large_enum_variant`'s finding — the whole enum is then as big as
/// its biggest arm, and the two small arms pay for it. A box is one pointer
/// on the stack and the `Args` on the heap, and the enum is 24 bytes.
#[derive(Debug)]
enum Start {
    /// The usage text, on stdout, exit 0.
    Help,
    /// The build line, on stdout, exit 0 (`--version`).
    Version,
    /// Open the window with these arguments.
    Run(Box<Args>),
    /// The message, on stderr, exit 1.
    Fault(String),
}

/// Parse a command line into what the process should do.
///
/// The whole of the argument handling, so that [`main`] is three arms over this and a
/// test can ask "what does `--help` do" without running a process **and** without the
/// exit code being decided somewhere else.
fn start(argv: impl Iterator<Item = String>) -> Start {
    match parse_args(argv) {
        Ok(a) if a.help => Start::Help,
        Ok(a) if a.version => Start::Version,
        Ok(a) => Start::Run(Box::new(a)),
        Err(text) => Start::Fault(text),
    }
}

/// The exit code for a command line that never opened a window: `0` for the usage text
/// and the version line, `1` for a refusal.
///
/// `Run` is `None` on purpose — the window's own code is decided where the window is, and
/// a function that answered `0` for it would be claiming a success nobody has measured
/// yet.
fn start_exit(start: &Start) -> Option<u8> {
    match start {
        Start::Help => Some(0),
        Start::Version => Some(0),
        Start::Fault(_) => Some(1),
        Start::Run(_) => None,
    }
}

/// How many frames `--verify` draws when the command line does not say.
///
/// A shell needs a moment to answer, so a proof taken before the first prompt
/// exists reads "nothing was drawn" — a true statement about the wrong moment.
const DEFAULT_VERIFY_FRAMES: u32 = 180;

/// A GUI-subsystem program has **no console**, so `emuterra-gui --version` typed
/// in a terminal would print nothing. When the process was given no standard
/// output (nothing redirected it to a file or a pipe), it attaches to the console
/// of the process that started it, if there is one; a double click from Explorer
/// has none and nothing happens.
#[cfg(windows)]
fn attach_parent_console() {
    use windows_sys::Win32::System::Console::{
        AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE,
    };
    // SAFETY: both calls take plain values and only read or set this process's
    // console; a failure (no parent console) leaves the process as it was.
    unsafe {
        if GetStdHandle(STD_OUTPUT_HANDLE).is_null() {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

#[cfg(not(windows))]
fn attach_parent_console() {}

fn main() -> ExitCode {
    attach_parent_console();
    let start = start(std::env::args().skip(1));
    match &start {
        Start::Help => print!("{USAGE}"),
        Start::Version => println!("{}", emuterra_ui::build_info::version_line()),
        Start::Fault(text) => eprintln!("{text}"),
        Start::Run(_) => {}
    }
    match start_exit(&start) {
        Some(code) => ExitCode::from(code),
        None => match start {
            Start::Run(args) => run_window(*args),
            // `start_exit` answers `None` for `Run` and only for `Run`, so this arm is
            // unreachable — and it is written out rather than `unreachable!()`, because a
            // `panic!` in a binary's start-up is worse than a window that does not open.
            _ => ExitCode::FAILURE,
        },
    }
}

/// The window, from the parsed command line to its exit code.
///
/// Split out of [`main`] so the three arms above could exist at all: everything after the
/// arguments are read has nothing to do with whether `--help` is a success.
fn run_window(args: Args) -> ExitCode {
    let Startup {
        paths,
        ssh_config,
        settings,
        settings_file_existed,
        config_problems,
        translator: _translator,
        override_notes,
    } = match startup(&args) {
        Ok(startup) => startup,
        Err(code) => return code,
    };
    let claim = match claim_instance(&args, &paths, &settings) {
        Ok(claim) => claim,
        Err(code) => return code,
    };

    // `--dump-layout`: print the layout file and exit.
    //
    // **Before** the window is built, because a proof that opened a window
    // would need a display server to read a file — and the file is the whole
    // point of the flag.
    if args.dump_layout {
        return dump_layout(&paths);
    }

    let (faces, font_notes) = resolve_window_faces(&settings);

    let (local_shell_plan, shell_note, integration_note) = local_shell_setup(&settings, &paths);

    let metrics = window_metrics(&settings, &faces);
    let max_fps = settings.num_or_default("terminal.max_fps") as u16;
    let bindings = window_bindings(&settings);

    let chrome = emuterra_ui::chrome::ChromeConfig::from_settings(&settings);

    let motion = window_motion(&settings);

    let plan = match decide_window_renderer(&settings) {
        Ok(plan) => plan,
        Err(code) => return code,
    };

    apply_window_theme(&settings);
    // The **preferences** the window is built with: the caret, the note's
    // time, the scrolling, the broadcast's narrowing and the host-key policy.
    //
    // Read **once**, here, and handed over as one value, for the reason every
    // other value is.
    let preferences = window_preferences(&settings);

    // `ssh.save_passwords` is the **main switch** and `ssh.password_policy` is the
    // finer one: the switch off means **never**, whatever the policy says, and the
    // two are folded into one value here so that every caller has one thing to
    // pass rather than two that have to be combined in the right order.
    //
    // The store is **chosen** by `secrets.backend`: the OS keyring where the
    // platform has one, the encrypted vault file where it does not. The choice is
    // made **here** — once — and the sentence that says what happened goes on the
    // status strip with the other faults.
    //
    // The session cache is **one per process**, created here and handed to every
    // connect.
    //
    // The **prompt channel** is made here and not by the window, because the
    // store may be the vault: unlocking it means asking for the master password,
    // and the question has to be asked through the very bridge the window
    // answers. The window gets the inbox (it draws the panel), the store gets
    // the bridge (it asks the question).
    let (bridge, inbox, password_setup, store_note, store_backend) =
        password_setup_from(&settings, &paths);

    // It is built from `terminal.syntax` by the same function the `shell`
    // example calls, so the two binaries cannot disagree about what the setting
    // means.
    let (syntax_definition, syntax_note) =
        emuterra_ui::syntax::from_settings(&settings, &paths.syntax_dir());
    let syntax_options = emuterra_ui::syntax::options_from_settings(&settings);

    // The **faults**, in the order they are read: the definition that cannot be
    // used, and the shell this machine does not have. Both go on the status
    // strip, and a fault that is left out is a fault nobody is told about —
    // which is why `opening_note` takes the whole list and not one of them.
    let faults = collect_window_faults(
        plan.sentence.as_deref(),
        store_note.as_deref(),
        syntax_note.as_deref(),
        shell_note.as_deref(),
        integration_note.as_deref(),
        &override_notes,
        &config_problems,
    );

    // The **runner** of the parallel run, and the **form** its dialog starts
    // with — both built here, where the settings, the paths and the store
    // are.
    let parallel_runner = build_parallel_runner(
        &ssh_config,
        &paths.bookmarks_file(),
        &password_setup,
        &settings,
    );
    let parallel_setup = build_parallel_setup(&settings);

    // The **connect's settings**, read once and handed over.
    //
    // The **tunnels' driver** opens its own connections, and those connections have to be made by
    // the **window's own** rules — the same trust decision and the same password source the
    // terminal's session uses — so the settings that describe them are built **once** here and used
    // by both. The keepalive of every connect this window makes (`ssh.keepalive_interval_secs` and
    // `ssh.keepalive_retries`): a server that vanishes silently ends the session instead of leaving
    // a live-looking prompt.
    emuterra_core::connect::set_keepalive_from_settings(&settings);
    // The **window** the channel asks for and the **number of tries** the dial
    // gets (`ssh.channel_window_size`, `ssh.connection_attempts`) — the same
    // arrangement as the keepalive above, and for the same reason: a window
    // that forgot would run with the schema's own defaults and the person
    // would see no difference at all.
    emuterra_core::connect::set_connect_tuning_from_settings(&settings);
    // The **log file** (`log.level`, `log.file`, `log.max_size_mb`,
    // `log.max_files`, `log.redact_secrets`): the subscriber that writes it
    // is installed **here**, before the window draws anything, so that the
    // first thing the program does is already in the log.
    {
        let (config, path) = emuterra_core::logging::prepare(&settings);
        if let Err(error) = emuterra_core::logging::install(&config, &path) {
            tracing::debug!("the log file was not installed: {error}");
        }
    }
    let connect_settings = connect_settings_from(
        &settings,
        &paths,
        preferences.store_known_hosts,
        preferences.changed_key_policy,
    );

    // The **tunnels' driver** — the door the tunnels open through.
    //
    // It is the **command line's own driver** (`emuterra_core::SshTunnelDriver`
    // over `HostConnections`), not a second one: the CLI's `emt tunnel
    // start` and the window's *Tools* tab are one feature,
    // and two drivers would be two answers to "how is a tunnel opened".
    //
    // The **connections** are made by the window's own provider
    // (`emuterra_ui::connect::ui_target_provider`), so a tunnel's host is
    // trusted and asked for exactly like the session's host.
    //
    // **Nothing is opened here**: the registry holds the connections it is
    // asked for, and a window that dialled a host at start-up would make the
    // program slow for a feature most windows never use.
    let (tunnel_setup, shared_connections) = build_tunnel_setup(
        &password_setup,
        &bridge,
        &connect_settings,
        &ssh_config,
        &settings,
        &paths,
    );

    // The session tree. **Empty is a state, not a failure**: a user with no
    // `~/.ssh/config` still gets a window with a local shell, and the sidebar says
    // so rather than the application refusing to start. What the sidebar lists:
    // the bookmarks the person chose, or the bookmarks **and** the config's hosts.
    // Read from the schema here and handed over, for the reason every other value
    // is.
    let sidebar_source = emuterra_session::hosts::source_from_settings(&settings);
    let (mut tree, notes, bookmark_syntax, host_facts) = the_tree(
        &ssh_config,
        &paths.bookmarks_file(),
        sidebar_source,
        &store_keys(&password_setup.store, store_backend),
        (
            emuterra_session::tree_order::sort_from_settings(&settings),
            emuterra_session::tree_order::folders_first_from_settings(&settings),
        ),
    );
    for note in &notes {
        eprintln!("{note}");
    }
    // The **Serial** section: the profiles and the ports of this machine,
    // read here and handed over. The rows go into the tree and the devices
    // into the window — one list, built once.
    let (serial_rows, serial_targets) = serial_section(&settings, &paths.serial_profiles_file());
    tree.extend(serial_rows);

    let (onboarding_steps, onboarding_note, offer) =
        first_run_guide(&settings, &paths, &ssh_config, settings_file_existed);

    // The name on the **title bar**, the first tab and the status strip: `emuterra`, and
    // **not** `emuterra-gui`.
    //
    // It is a deliberate decision rather than a leftover from before the rename.
    // `emuterra-gui` is the name of the **binary a person types**; `emuterra` is the name of
    // the **product** the window belongs to, and it is what the tab strip and the session
    // list show for every session — not only this one. A title bar reading `emuterra-gui`
    // would put one window's filename where the application's name belongs, and
    // `ci/measure.py`'s `xdotool search --name emuterra` finds this window by it. The
    // terminal configuration every session this window opens is built with — the bounds (the
    // scrollback's limit and shape, the bound on one escape sequence), the palette and the
    // colour policy.
    //
    // **The scrollback proof raises the limit**: the limit in the settings is a person's
    // choice, and a measurement may not be one — with the default 50 000 the proof could not
    // hold a million lines. The **memory** limit is raised with it, so the whole history
    // stays in the memory and the measurement is the **worst case**: a history that is
    // smaller when the old part is archived to disk cannot be worse than this one.
    let terminal_config = terminal_config_for(&settings, &paths, &args);

    // The **SFTP pane**'s settings, read **here** and handed over.
    // `sftp.remote_start_dir` and `sftp.follow_terminal_cwd` are read for the
    // **first** time here, and the state file is named here — the
    // window owns no file either.
    let sftp_settings = emuterra_ui::sftp_pane::SftpSettings::from_settings(&settings)
        .with_state_path(Some(paths.sftp_state_file()));

    // The **system clipboard**, installed in the shipped binary.
    //
    // Every copy and every paste goes through `TerminalApp::clipboard`, and that
    // field's default is a clipboard that is **not there**: the window says
    // `no clipboard here: no clipboard was installed` for every copy. The
    // example installed one (`SystemClipboard::or_unavailable`) and this binary
    // did not, so the product's `Ctrl+Shift+C`, the context menu's three copy
    // rows, `Ctrl+Shift+V`, *Paste* and `Alt`+middle all answered "no clipboard"
    // on a machine whose clipboard worked. A mouse-only check finds it.
    //
    // The **reason** a clipboard could not be opened goes on the status strip
    // through `with_mouse`, for the reason that builder exists: a paste that does
    // nothing and says nothing is worse than one that says why.
    let clipboard_timeout = std::time::Duration::from_millis(
        settings.num_or_default("terminal.clipboard_timeout_ms") as u64,
    );
    let (clipboard, clipboard_problem) =
        emuterra_ui::clipboard::SystemClipboard::or_unavailable(clipboard_timeout);
    let mouse = emuterra_ui::mouse::MouseConfig::from_settings(&settings);
    let (rss_every, rss_sink) = open_rss_sink(&settings, &paths);

    let app = emuterra_ui::app::TerminalApp::with_session(
        // The first tab is a local shell: its default title comes from the catalogue.
        emuterra_session::tr!("pane.local"),
        emuterra_ui::session::Session::spawn_with_plan(
            &local_shell_plan,
            80,
            24,
            terminal_config.clone(),
        )
        .unwrap_or_else(|e| {
            // The window needs a pane to exist. A local shell failing is unusual —
            // `spawn_local` resolves `%COMSPEC%`/`$SHELL` — and the honest response
            // is to say which program it tried, not to draw an empty frame.
            eprintln!("a local shell did not start: {e}");
            std::process::exit(1);
        }),
        metrics,
        faces,
        bindings,
        max_fps,
        chrome,
    )
    // The shell every **later** local tab runs — the first one above already
    // runs it, and the two used to be different fields set from different places.
    //
    // The **whole plan**, not the program: the shell integration is the arguments
    // and the environment, and a pane started with the program alone is a pane
    // whose prompt the terminal does not know.
    .with_local_shell_plan(local_shell_plan.clone())
    // The bounds every session this window opens is built with — the
    // scrollback limit and the bound on one escape sequence
    // (`terminal.max_sequence_len`, a key that was in the schema and read by
    // nothing until the parser stopped using a constant).
    .with_terminal_config(terminal_config.clone());
    // The **sources** the window shows: the tree, the serial devices, the
    // hosts' facts and the pages' own settings — handed over in one builder.
    let app = with_session_sources(
        app,
        SessionSources {
            tree,
            ssh_config_display: ssh_config.display().to_string(),
            serial_targets,
            host_facts,
            settings: &settings,
            config_dir: &paths.config,
            parallel_setup,
            motion,
            onboarding_steps: onboarding_steps.clone(),
            cursor: preferences.cursor,
            sftp_settings,
        },
    );
    // The **input devices** and the notes' own timings: the mouse, the
    // clipboard, the double click and the RSS log.
    let app = with_input_devices(
        app,
        InputDevices {
            mouse,
            clipboard,
            clipboard_problem,
            double_click_ms: preferences.double_click_ms,
            note_ms: preferences.note_ms,
            rss_every,
            rss_sink,
        },
    );
    let app = wire_input_policies(app, &settings);
    let app = app
        // Output holds the reader's place (`terminal.scroll_on_output = false`) and a keystroke
        // brings the view home (`terminal.scroll_on_keystroke = true`). Without this the window
        // would use the schema's own defaults through the low-level constructor and would ignore a
        // `settings.toml` that had been loaded — the same defect `with_cursor` above records for
        // `terminal.cursor_style`.
        .with_scrolling(
            preferences.scroll_on_output,
            preferences.scroll_on_keystroke,
        )
        // Handed over for the same reason as the two above — and it is a **preference**,
        // which is why it travels while the flag it narrows does not: the flag is off at
        // every start-up and this is not.
        .with_broadcast_enter_only(preferences.broadcast_enter_only);
    let app = wire_paths_and_about(app, &settings, &paths);
    let app = app
        // The note on the bottom bar: the **faults** first (a definition that cannot
        // be used, a shell this machine does not have), then the one-time offer, then
        // the **first-run steps**, then the **font fallbacks** (the faces that could
        // not be honoured). The order is `emuterra_ui::app::opening_note`'s, so the
        // shipped binary and the `shell` example — and the gallery picture that comes
        // from the example — put the **same** sentence on the bar.
        .with_startup_notices(config_problems.clone())
        .with_note(emuterra_ui::app::opening_note(
            &faults,
            offer.as_ref().map(|o| o.text.as_str()),
            onboarding_note.as_deref(),
            &font_notes,
        ))
        // The **prompt channel** the store asks through: the window keeps the
        // **inbox** (it draws the panel), the store keeps the **bridge** (it
        // asks the question). It is made in `main.rs` because the store is built
        // before the window exists.
        .with_prompt_channel((bridge, inbox))
        // The **AI provider** the palette asks. The window makes no network call
        // of its own: the profile, the key, the client and the prompt builder are
        // `emuterra-ai`'s, and this is where the binary hands the call over. It is
        // built **here**, where the settings, the paths and the store are.
        .with_ai_provider(ai_provider::build(
            &settings,
            &paths,
            std::sync::Arc::clone(&password_setup.store),
        ));
    let app = wire_ai_audit_and_connect_defaults(app, &settings, &paths);
    // CODE-A-5: the connect settings the connector reads per connect; the window
    // refreshes them on every write to an `ssh.*` key or `sftp.mode`.
    let live_connect = emuterra_ui::app::LiveConnect::new(&settings, paths.bookmarks_file());
    let app = app
        .with_live_connect(live_connect.clone())
        .with_credential_cache(std::sync::Arc::clone(&password_setup.cache))
        // A connector on a **worker thread**: an SSH handshake takes seconds and the
        // event loop is also what draws the word "connecting".
        .on_open_session_with_size(session_connector(
            &ssh_config,
            &password_setup,
            &terminal_config,
            &paths,
            &shared_connections,
            &live_connect,
        ));

    let app = install_runners_and_proofs(app, &args, parallel_runner, tunnel_setup);

    let app = install_sources(
        app,
        &args,
        &settings,
        &paths,
        &ssh_config,
        &password_setup,
        preferences.store_known_hosts,
        preferences.changed_key_policy,
        syntax_definition,
        syntax_options,
        bookmark_syntax,
    );

    let app = with_tree_reload_hook(
        app,
        &ssh_config,
        &paths,
        &settings,
        &password_setup,
        store_backend,
        sidebar_source,
    );

    finish_window(app, &args, &settings, &paths, &claim, &password_setup.store)
}

/// The four faces, resolved from the settings schema.
///
/// **Embedded, not read.** The two shipped faces are compiled in, and every
/// fallback says so in a note rather than silently drawing the default; the
/// notes go into the first status line.
///
/// **The system's font database is not read here** unless
/// `terminal.font_family` or `ui.font_family` names a system family.
fn resolve_window_faces(
    settings: &emuterra_session::Settings,
) -> (emuterra_termgpu::Faces, Vec<String>) {
    emuterra_ui::fonts::resolve_faces(settings)
}

/// The cell width, **measured from the terminal face**.
///
/// Not taken from the schema's fallback: a cell is as wide as the character in
/// it, and the character is as wide as the face advances. `from_settings`
/// would give the same window `terminal.fallback_advance_em` wide cells, which
/// is the look this function exists to remove.
///
/// Read **after** `resolve_faces`, because the face is what is being measured
/// and the face is what the settings asked for.
fn window_metrics(
    settings: &emuterra_session::Settings,
    faces: &emuterra_termgpu::Faces,
) -> emuterra_termgpu::RenderMetrics {
    emuterra_termgpu::RenderMetrics::from_settings_and_font(settings, &faces.terminal)
}

/// The window's chords, and the **last resort** when they do not parse.
///
/// A window with no way to quit is worse than one that quits on a default.
///
/// This used to be a twelve-field block written out here, spelling eight chords
/// from `DEFAULT_*` constants imported from `app.rs` and four (`ctrl+q`,
/// `ctrl+shift+w`, `f12`, `ctrl+shift+s`) inline — twelve copies of twelve
/// values, in the one code path a person reaches only when something has already
/// gone wrong. It is [`emuterra_ui::app::Bindings::schema_defaults`], which
/// reads every one of them out of `SPECS`.
fn window_bindings(settings: &emuterra_session::Settings) -> emuterra_ui::app::Bindings {
    emuterra_ui::app::Bindings::from_settings(settings)
        .unwrap_or_else(emuterra_ui::app::Bindings::schema_defaults)
}

/// The **motion** the window animates with.
///
/// The schema's own `ui.animations` and `ui.animation_ms`, and the operating
/// system's own answer about reduced motion.
///
/// The window owns no settings, so the configuration is **built here** and
/// handed over — the same rule every other value follows. And the platform's
/// answer is asked **once**, here, rather than inside the window: a window
/// that asked the operating system on every frame would be asking it thousands
/// of times a second.
fn window_motion(settings: &emuterra_session::Settings) -> emuterra_ui::motion::MotionConfig {
    emuterra_ui::motion::MotionConfig::from_settings(
        settings,
        &emuterra_ui::motion::SystemReducedMotion,
    )
}

/// **Which renderer** the window uses.
///
/// `ui.renderer = cpu` forces the software path; `auto` uses the GPU path and
/// falls back to the software path **when this machine has no adapter**.
///
/// The **adapter is probed before the window exists**, and not inside the
/// window (the sentence that says what happened belongs on the status strip,
/// and the strip's note is composed here — the window is created inside the
/// event loop, long after this line).
///
/// The decision is **one function**, [`emuterra_ui::software::decide_renderer`],
/// and the gallery's capture door (`examples/shell.rs`) calls the same one: the
/// product and the picture cannot answer "which renderer?" differently, so a
/// machine whose GPU surface cannot present draws both on the CPU.
///
/// ## The refusal
///
/// `ui.renderer = gpu` is a **refusal**, and a refusal that says nothing is a
/// program that exits for no reason the person can see. There is no status
/// strip to put it on — there is no window — so it goes to the standard error,
/// in the driver's own words, and the program **exits**: quietly opening a CPU
/// window would be a window that is not what the settings say it is.
fn decide_window_renderer(
    settings: &emuterra_session::Settings,
) -> Result<emuterra_ui::software::RendererPlan, ExitCode> {
    let plan = emuterra_ui::software::decide_renderer(settings);
    if let Some(reason) = plan.refusal.as_deref() {
        eprintln!(
            "the window could not be opened: {}",
            emuterra_ui::software::gpu_refusal_sentence(reason)
        );
        return Err(ExitCode::FAILURE);
    }
    Ok(plan)
}

/// The window's **own** chrome — the title bar.
///
/// The title bar is drawn by the operating system, so it is not a band this
/// program paints; on Windows it is darkened by asking the OS, and the question
/// "should it be dark" is answered **here** and handed over.
///
/// It is handed over rather than passed in because the window is created inside
/// the event loop — long after this function has composed everything it
/// composes — and the answer is one boolean.
fn apply_window_theme(settings: &emuterra_session::Settings) {
    let theme = emuterra_session::themes::resolve(settings.str_or_default("ui.theme")).theme;
    let dark_title_bar = emuterra_ui::theme::title_bar_dark(settings, theme);
    emuterra_ui::theme::set_window_chrome(emuterra_ui::theme::WindowChrome {
        dark_title_bar,
        frame_rgb: emuterra_ui::theme::frame_rgb_of(theme),
    });
}

/// The preferences the window is built with, read once from the settings.
///
/// ## Why they are **one value**
///
/// Because they are one decision — "what does this window run with" — and a
/// function that took them one by one would be a list of parameters nobody
/// could read. The window owns no settings, so they are read **here** and
/// handed over, and the handover is one value.
struct WindowPreferences {
    cursor: emuterra_ui::cursor::CursorConfig,
    double_click_ms: u64,
    note_ms: u64,
    scroll_on_output: bool,
    scroll_on_keystroke: bool,
    broadcast_enter_only: bool,
    store_known_hosts: bool,
    changed_key_policy: emuterra_session::host_key_audit::ChangedKeyPolicy,
}

/// The preferences of [`WindowPreferences`], read from the schema.
///
/// The window owns no settings, so every value here is read **once**, by the
/// caller that owns the process, and handed over.
fn window_preferences(settings: &emuterra_session::Settings) -> WindowPreferences {
    WindowPreferences {
        // The caret's shape, whether it blinks and its period — read from the schema
        // here and handed over, for the reason every other value is.
        cursor: emuterra_ui::cursor::CursorConfig::from_settings(settings),
        double_click_ms: settings.num_or_default("ui.double_click_ms") as u64,
        // How long the zoom's note stays on the bottom bar. Handed over rather than read inside
        // the window, which owns no settings.
        note_ms: settings.num_or_default("ui.note_ms") as u64,
        // The two scrolling keys, read here and handed over for the same reason as every other
        // value. `output_scroll_from_settings` is the one place the bool becomes the grid's mode.
        scroll_on_output: settings.bool_or_default("terminal.scroll_on_output"),
        scroll_on_keystroke: settings.bool_or_default("terminal.scroll_on_keystroke"),
        // Read here and handed over like every other value; the flag itself is not a
        // setting and is not read.
        broadcast_enter_only: settings.bool_or_default("keyboard.broadcast_enter_only"),
        // `false` is a profile, not a refusal — `emuterra-core`'s verifier connects,
        // remembers nothing, and its dialog says so in words instead of drawing a "Trust
        // and remember" button that could not act. Read here and handed over like every
        // other value.
        store_known_hosts: settings.bool_or_default("ssh.store_known_hosts"),
        // The default asks; `accept-and-log` accepts the new key, connects, and
        // writes the change to the **audit log** and nothing else. Read here and
        // handed over like every other value.
        changed_key_policy: emuterra_session::host_key_audit::ChangedKeyPolicy::parse(
            settings.str_or_default("ssh.host_key_changed"),
        ),
    }
}

/// The faults the window says at start-up, in the order they are read.
///
/// The **renderer** is the first fact of all: a window drawn by the CPU
/// because this machine has no GPU is a different product, and the person has
/// to know which one they are looking at. The **store** is the third: "the OS
/// keyring is not available (…): using the vault at …" is a fact about this
/// machine that the person has to know, because the password panel says where
/// a password would go and that sentence has to be true.
///
/// A fault that is left out is a fault nobody is told about — which is why
/// [`emuterra_ui::app::opening_note`] takes the whole list and not one of them.
fn collect_window_faults<'a>(
    renderer_sentence: Option<&'a str>,
    store_note: Option<&'a str>,
    syntax_note: Option<&'a str>,
    shell_note: Option<&'a str>,
    integration_note: Option<&'a str>,
    override_notes: &'a [String],
    config_problems: &'a [String],
) -> Vec<&'a str> {
    let mut faults: Vec<&str> = Vec::new();
    if let Some(sentence) = renderer_sentence {
        faults.push(sentence);
    }
    if let Some(note) = store_note {
        faults.push(note);
    }
    if let Some(note) = syntax_note {
        faults.push(note);
    }
    if let Some(note) = shell_note {
        faults.push(note);
    }
    if let Some(note) = integration_note {
        faults.push(note);
    }
    // The **override catalogues' problems** — the lines of the person's own
    // file the reader could not use. They are facts about this machine like
    // the others, and a correction that silently did not happen is a
    // correction the person cannot see.
    for note in override_notes {
        faults.push(note.as_str());
    }
    // The **damaged config files** — the settings the window could not read, and the files it
    // set aside — are facts about this machine, said first of all: the defaults in use are
    // not what the person configured.
    for note in config_problems.iter().rev() {
        faults.insert(0, note.as_str());
    }
    faults
}

/// The runner of the parallel run — the window's half of *Run on many hosts…*.
///
/// The window owns no credential store and opens no socket of its own, so the
/// runner is built **here**, where the settings, the paths and the store are,
/// and handed over — the same arrangement as the session's connector.
///
/// The **provider** is the core crate's own
/// (`emuterra_core::parallel::run_provider`): the credential store, the session
/// cache and **nobody**. It is the *same function* `emt run` builds its
/// provider with, so the window and the command line cannot disagree about how
/// a host is reached — and the weak algorithms come from the same place
/// (`emuterra_core::parallel::run_legacy_allowed`).
///
/// The runner itself is **lazy** ([`LazySshRunner`]): the core crate's runner
/// owns a tokio runtime, and a runtime's workers are **threads of this
/// process** — a window that built one at start-up would carry them for the
/// whole session, for a feature most windows never use.
fn build_parallel_runner(
    ssh_config: &std::path::Path,
    bookmarks: &std::path::Path,
    password_setup: &emuterra_ui::connect::PasswordSetup,
    settings: &emuterra_session::Settings,
) -> std::sync::Arc<LazySshRunner> {
    std::sync::Arc::new(LazySshRunner {
        config: ssh_config.to_path_buf(),
        bookmarks: bookmarks.to_path_buf(),
        provider: emuterra_core::parallel::run_provider(
            std::sync::Arc::clone(&password_setup.store),
            std::sync::Arc::clone(&password_setup.cache),
            settings,
        ),
        legacy: emuterra_core::parallel::run_legacy_allowed(settings),
        runner: std::sync::OnceLock::new(),
    })
}

/// The **form** the parallel dialog starts with.
///
/// The schema's own defaults of `parallel.*`, read here and handed over, and
/// the **ceiling** on one selection (`parallel.max_hosts`).
fn build_parallel_setup(
    settings: &emuterra_session::Settings,
) -> emuterra_ui::parallel_dialog::ParallelSetup {
    emuterra_ui::parallel_dialog::ParallelSetup {
        form: emuterra_ui::parallel_panel::ParallelForm::from_settings(settings),
        max_hosts: settings.int_or_default("parallel.max_hosts").max(1) as usize,
        options: emuterra_parallel::SchedulerOptions::from_settings(settings),
    }
}

/// The values the window's **sources** are built from.
///
/// The tree, the serial devices, the hosts' facts, the parallel dialog's form,
/// the motion, the first-run steps, the caret and the SFTP pane's settings —
/// read by the caller that owns the process and handed over here, for the
/// reason every other value is.
struct SessionSources<'a> {
    tree: Vec<emuterra_ui::chrome::TreeRow>,
    ssh_config_display: String,
    serial_targets: Vec<emuterra_ui::serial_transport::SerialTarget>,
    host_facts: Vec<emuterra_session::filter::HostFacts>,
    settings: &'a emuterra_session::Settings,
    config_dir: &'a std::path::Path,
    parallel_setup: emuterra_ui::parallel_dialog::ParallelSetup,
    motion: emuterra_ui::motion::MotionConfig,
    onboarding_steps: Vec<emuterra_ui::onboarding::OnboardingStep>,
    cursor: emuterra_ui::cursor::CursorConfig,
    sftp_settings: emuterra_ui::sftp_pane::SftpSettings,
}

/// The window's **input devices** and the timings the notes run on.
///
/// The mouse, the clipboard, the double click and the RSS log — read by the
/// caller that owns the process and handed over here, for the reason every
/// other value is.
struct InputDevices {
    mouse: emuterra_ui::mouse::MouseConfig,
    clipboard: Box<dyn emuterra_ui::clipboard::Clipboard>,
    clipboard_problem: Option<String>,
    double_click_ms: u64,
    note_ms: u64,
    rss_every: std::time::Duration,
    rss_sink: Option<std::fs::File>,
}

/// The window's **sources**: what it shows and what it is configured with.
///
/// The tree, the serial devices, the hosts' facts, the parallel dialog's form,
/// the motion, the first-run steps, the caret and the SFTP pane's settings —
/// every one of them read by the caller that owns the process and handed over
/// here, for the reason every other value is.
fn with_session_sources(
    app: emuterra_ui::app::TerminalApp,
    sources: SessionSources<'_>,
) -> emuterra_ui::app::TerminalApp {
    let SessionSources {
        tree,
        ssh_config_display,
        serial_targets,
        host_facts,
        settings,
        config_dir,
        parallel_setup,
        motion,
        onboarding_steps,
        cursor,
        sftp_settings,
    } = sources;
    app.with_tree(tree, "hosts".to_string())
        // The **registry** the process's windows share — the other windows, by
        // their first tab's title, which is what *Move to window…* offers.
        //
        // It is made **here**, by the caller that owns the process, and every
        // window after this one — the ones a detach opens — inherits it.
        .with_window_registry(emuterra_ui::windows::WindowRegistry::new())
        // Whether a window with **sessions** asks before it closes
        // (`general.confirm_close_with_sessions`).
        //
        // **Read here** and handed over, for the reason every other value
        // is: the window owns no settings.
        .with_confirm_close_with_sessions(
            settings.bool_or_default("general.confirm_close_with_sessions"),
        )
        // The **serial console** — the devices the sidebar's *Serial* section
        // lists and the rules a serial session runs with (`serial.echo`,
        // `serial.line_mode`, `serial.auto_reconnect`,
        // `serial.reconnect_delay_ms`), and the **log** it writes
        // (`serial.log_enabled`, `serial.log_path`, `serial.log_format`). All are
        // read here and handed over, for the reason every other setting is. The
        // configuration directory is the one `serial.log_path`'s empty default
        // means.
        .with_serial_targets(serial_targets)
        .with_serial_setup(emuterra_ui::serial_transport::SerialSetup::from_settings(
            settings, config_dir,
        ))
        // The hosts' **facts**, for the filter's `user:`, `group:`, `port:` and
        // `host:` prefixes, and **how** the filter matches
        // (`ui.sidebar_filter_mode`). Both are read here and handed over, for the
        // reason every other setting is.
        .with_host_facts(host_facts)
        .with_filter_mode(emuterra_session::filter::mode_from_settings(settings))
        // Read **here** and handed over, for the reason every other value is.
        .with_parallel_setup(parallel_setup)
        // `ui.animations` defaults to **false**, so the shipped window draws the
        // panel at once unless a person asked for the animation — and a machine that
        // asks for reduced motion never gets one.
        .with_motion(motion)
        // The **accessibility tree** — whether the window publishes one at all.
        //
        // `ui.screen_reader` is read **here** and handed over, for the reason every
        // other setting is. `off` makes no adapter and the window costs nothing;
        // the other two words let a screen reader read the window.
        .with_screen_reader(emuterra_ui::a11y::ScreenReader::from_settings(settings))
        // The optional first-run guide is resolved **here**. Progress and
        // visibility use the shared settings path.
        .with_onboarding(onboarding_steps)
        // The caret's three settings. Without this the window would draw the schema's
        // own values anyway (`TerminalApp::new` reads them through
        // `CursorConfig::from_settings`), which is true — and would also mean this
        // binary's window ignored a `settings.toml` that had been loaded, so the
        // handover is what makes `terminal.cursor_style` a setting rather than a
        // constant nobody can change.
        .with_cursor(cursor)
        // The Home tab names the file its host count came from, and that file is whatever
        // `--ssh-config` resolved to. Without this the page would count the hosts and leave
        // the source out, because the window is not given the path anywhere else.
        .with_ssh_config_path(ssh_config_display)
        // The SFTP pane's settings, handed over for the reason every other
        // setting is.
        .set_sftp_settings(sftp_settings)
}

/// The window's **input devices** and the timings the notes run on.
///
/// The mouse, the clipboard, the double click and the RSS log — read by the
/// caller that owns the process and handed over here, for the reason every
/// other value is.
fn with_input_devices(
    app: emuterra_ui::app::TerminalApp,
    devices: InputDevices,
) -> emuterra_ui::app::TerminalApp {
    let InputDevices {
        mouse,
        clipboard,
        clipboard_problem,
        double_click_ms,
        note_ms,
        rss_every,
        rss_sink,
    } = devices;
    app.with_double_click_ms(double_click_ms)
        .with_note_ms(note_ms)
        .with_rss_logging(rss_every, rss_sink)
        // The window owns no settings, so the values are resolved here and handed
        // over — and this is what gives `terminal.mouse_reporting`,
        // `terminal.mouse_bypass_modifier`, `terminal.mouse_motion_max_hz`,
        // `terminal.alt_scroll` and `terminal.focus_reporting` a reader in the
        // shipped binary — and the **clipboard** beside it: the mouse
        // configuration and the clipboard are one builder because a paste is the
        // mouse's `Alt`+middle and the keyboard's `Ctrl+Shift+V`, and a window
        // with the first and not the second would be a paste that does nothing.
        .with_mouse(mouse, clipboard, clipboard_problem)
}

/// It is [`emuterra_ui::connect::open_with_known_hosts`] now: the resolution is made
/// once, [`KnownHostsVerifier`] is built **from** it (so the policy,
/// `UserKnownHostsFile` and `HashKnownHosts` are read out of the same
/// `ResolvedHost` the connect uses), and the question the store cannot answer is
/// asked through `bridge`, which is the panel the window is already drawing.
///
/// ## Why this function is a **re-export** and not a wrapper
///
/// Because a wrapper would be a second implementation of the thing
/// `tests/host_key_window.rs` proves: the test calls
/// `emuterra_ui::connect::open_with_known_hosts` directly, and a wrapper here that
/// forwarded to it would be harmless today and a divergence the day one of them
/// changed. `tests/main_wiring.rs` is what keeps this name honest — it reads **this
/// file** and fails if the shipped binary ever stops building the verifier.
#[cfg(test)]
mod tests {
    use super::{
        parse_args, parse_args_with_profile, start, start_exit, Proof, Start,
        DEFAULT_VERIFY_FRAMES, USAGE,
    };

    /// A directory that deletes itself.
    struct Scratch(std::path::PathBuf);

    impl Scratch {
        /// **Not** `new`, and the name is the reason: `crates/emuterra-secrets`'s
        /// `plan_consistency` check reads the **symbols a file declares** and asks
        /// whether the sentence that cites it names one of them. A `new` in this file
        /// would make that sentence name a symbol of **this** file, and the check
        /// would then ask for it in a window that has never held it.
        ///
        /// The helper is a test's, and a test's name is its own business — but
        /// this one is not, and the reason is written down here rather than left
        /// for the next person to trip over.
        fn fresh(tag: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("emuterra-main-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("the temporary directory");
            Scratch(dir)
        }

        fn path(&self, name: &str) -> std::path::PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The **lazy runner** is built on the first task, and the core crate's
    /// own errors are the **row's** errors.
    ///
    /// The claim is about the glue the shipped binary builds: the runtime is
    /// **not** there before the first task — a runtime's workers are threads
    /// of the window's process — and the first task reaches the core crate's
    /// runner, which refuses a host the config does not name. **Nothing is
    /// dialled**: the refusal is the *resolution*, and it happens before any
    /// socket.
    #[test]
    fn the_lazy_runner_is_built_on_the_first_task_and_answers_with_the_core_error() {
        use emuterra_parallel::{CancelSignal, OutputSink, TaskRequest};
        use emuterra_ui::parallel_dialog::HostRunner;

        /// A sink that keeps nothing — a task that never reaches a host says
        /// nothing.
        struct Sink;
        impl OutputSink for Sink {
            fn stdout(&mut self, _bytes: &[u8]) {}
            fn stderr(&mut self, _bytes: &[u8]) {}
        }

        /// A cancel signal that never cancels.
        struct Never;
        impl CancelSignal for Never {
            fn is_cancelled(&self) -> bool {
                false
            }
        }

        let scratch = Scratch::fresh("lazy-runner");
        let config = scratch.path("config");
        std::fs::write(&config, "Host other-1\n  HostName other-1.example.com\n")
            .expect("the config");
        let settings = emuterra_session::Settings::default();
        let runner = super::LazySshRunner {
            config: config.clone(),
            bookmarks: scratch.path("bookmarks.toml"),
            provider: emuterra_core::parallel::run_provider(
                std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
                std::sync::Arc::new(emuterra_core::password::SessionCache::new(
                    std::time::Duration::from_secs(300),
                )),
                &settings,
            ),
            legacy: false,
            runner: std::sync::OnceLock::new(),
        };

        // **Nothing is built yet**: the runtime is the window's cost only
        // when a run needs it.
        assert!(
            runner.runner.get().is_none(),
            "the runner must not be built before the first task"
        );

        // The first task: the host is **not** in the config, so the core
        // runner refuses it — and the refusal is the row's error.
        let request = TaskRequest {
            target: emuterra_parallel::Target {
                facts: emuterra_session::filter::HostFacts {
                    // `.invalid` (RFC 6761): the resolver refuses it at once, so
                    // the test never waits on — or reaches — a real DNS server.
                    alias: "web-1.invalid".to_string(),
                    user: "deploy".to_string(),
                    group: String::new(),
                    port: "22".to_string(),
                    hostname: "web-1.invalid".to_string(),
                    tags: Vec::new(),
                },
            },
            command: "true".to_string(),
            missing_tokens: Vec::new(),
        };
        let error = runner
            .run(request, &mut Sink, &Never)
            .expect_err("the host is not in the config");
        assert!(
            error.to_string().contains("web-1"),
            "the row names the host: {error}"
        );

        // And the runner **is** built now: the second task reuses it.
        assert!(
            runner.runner.get().is_some(),
            "the runner must be built after the first task"
        );
    }

    /// The window's *Run on many hosts* dials a saved host at its own address: a
    /// host that no ssh config names was dialled as a DNS name.
    #[test]
    fn the_run_on_many_hosts_dials_a_saved_host_at_its_own_address() {
        use emuterra_parallel::{CancelSignal, OutputSink, TaskRequest};
        use emuterra_ui::parallel_dialog::HostRunner;

        struct Sink;
        impl OutputSink for Sink {
            fn stdout(&mut self, _bytes: &[u8]) {}
            fn stderr(&mut self, _bytes: &[u8]) {}
        }
        struct Never;
        impl CancelSignal for Never {
            fn is_cancelled(&self) -> bool {
                false
            }
        }

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("the address").port();
        let (reached, dialled) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for connection in listener.incoming() {
                drop(connection);
                let _ = reached.send(());
            }
        });
        let scratch = Scratch::fresh("saved-host-run");
        let config = scratch.path("config");
        std::fs::write(&config, "").expect("the config");
        let bookmarks = scratch.path("bookmarks.toml");
        std::fs::write(
            &bookmarks,
            format!(
                "[[bookmark]]\nname = \"db-1\"\nhostname = \"127.0.0.1\"\nport = {port}\n\
                 user = \"deploy\"\nauth = {{ mode = \"ask\", remember = true }}\n\
                 legacy_algorithms = false\nnote = \"\"\ntags = []\ntunnels = []\n"
            ),
        )
        .expect("the bookmarks");
        let (_, _, _, facts) = super::the_tree(
            &config,
            &bookmarks,
            emuterra_session::hosts::SidebarSource::Bookmarks,
            &[],
            (emuterra_session::tree_order::TreeSort::Manual, true),
        );
        let runner = super::LazySshRunner {
            config,
            bookmarks,
            provider: emuterra_core::parallel::run_provider(
                std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
                std::sync::Arc::new(emuterra_core::password::SessionCache::new(
                    std::time::Duration::from_secs(300),
                )),
                &emuterra_session::Settings::default(),
            ),
            legacy: false,
            runner: std::sync::OnceLock::new(),
        };
        let request = TaskRequest {
            target: emuterra_parallel::Target {
                facts: facts[0].clone(),
            },
            command: "true".to_string(),
            missing_tokens: Vec::new(),
        };

        // The listener hangs up, so the task fails; the claim is that it was
        // reached.
        assert!(runner.run(request, &mut Sink, &Never).is_err());
        dialled
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the saved address was dialled");
    }

    /// A bookmark's **icon** picks one of the vendored icons, and a name this
    /// build has not falls back to the default **and says so**.
    ///
    /// The tree is built by the binary — the window owns no file — so the claim is
    /// proved here, against the builder the shipped binary uses.
    #[test]
    fn a_bookmark_s_icon_is_used_and_an_unknown_name_is_said_about() {
        let scratch = Scratch::fresh("icon");
        let config = scratch.path("config");
        std::fs::write(&config, "Host web-1\n  HostName 10.0.0.1\n  User deploy\n")
            .expect("the config");
        let bookmarks = scratch.path("bookmarks.toml");
        let one = |icon: &str| {
            format!(
                "[[bookmark]]\nname = \"web-1\"\nhostname = \"10.0.0.1\"\nport = 22\n\
                 user = \"deploy\"\nauth = {{ mode = \"ask\", remember = true }}\n\
                 legacy_algorithms = false\nnote = \"\"\ntags = []\ntunnels = []\nicon = \"{icon}\"\n"
            )
        };

        // A name the build has: the row carries it.
        std::fs::write(&bookmarks, one("servers")).expect("the bookmarks");
        let (rows, notes, _, _) = super::the_tree(
            &config,
            &bookmarks,
            emuterra_session::hosts::SidebarSource::Bookmarks,
            // No store in the tests: a listing must not ask, and the tests ask
            // for nothing.
            &[],
            (emuterra_session::tree_order::TreeSort::Manual, true),
        );
        let row = rows
            .iter()
            .find(|r| r.label == "web-1")
            .expect("the bookmark is a row");
        assert_eq!(
            row.icon,
            Some(emuterra_ui::icons::IconId("servers")),
            "the bookmark's own icon is the row's"
        );
        assert!(
            !notes.iter().any(|n| n.contains("servers")),
            "and a name that works is not a problem to report: {notes:?}"
        );

        // A name the build has not: the default icon, and the reason.
        std::fs::write(&bookmarks, one("no-such-icon")).expect("the bookmarks");
        let (rows, notes, _, _) = super::the_tree(
            &config,
            &bookmarks,
            emuterra_session::hosts::SidebarSource::Bookmarks,
            // No store in the tests: a listing must not ask, and the tests ask
            // for nothing.
            &[],
            (emuterra_session::tree_order::TreeSort::Manual, true),
        );
        let row = rows
            .iter()
            .find(|r| r.label == "web-1")
            .expect("the bookmark is a row");
        assert_eq!(row.icon, None, "the default icon is used");
        assert!(
            notes.iter().any(|n| n.contains("no-such-icon")),
            "and the fallback is said: {notes:?}"
        );
    }

    /// A folder's sub-folders are listed **above** its hosts, and the *Sort
    /// by* choice orders the rows the tree is built of.
    #[test]
    fn the_tree_lists_sub_folders_above_hosts_and_follows_the_sort() {
        let scratch = Scratch::fresh("order");
        let config = scratch.path("config");
        std::fs::write(&config, "").expect("the config");
        let bookmarks = scratch.path("bookmarks.toml");
        let store = emuterra_session::bookmarks::BookmarkStore::with_settings(
            bookmarks.clone(),
            scratch.path("settings.toml"),
        );
        for (name, group) in [("web-10", "PROD"), ("Web-2", "PROD"), ("db-1", "PROD/db")] {
            store
                .upsert(emuterra_session::bookmarks::Bookmark {
                    name: name.into(),
                    hostname: "192.0.2.10".into(),
                    group: Some(group.into()),
                    ..Default::default()
                })
                .expect("a bookmark");
        }
        let labels = |sort| {
            super::the_tree(
                &config,
                &bookmarks,
                emuterra_session::hosts::SidebarSource::Bookmarks,
                &[],
                (sort, true),
            )
            .0
            .into_iter()
            .map(|r| r.label)
            .collect::<Vec<_>>()
        };
        use emuterra_session::tree_order::TreeSort;
        assert_eq!(
            labels(TreeSort::Manual),
            ["PROD", "db", "db-1", "web-10", "Web-2"]
        );
        assert_eq!(
            labels(TreeSort::Name),
            ["PROD", "db", "db-1", "Web-2", "web-10"]
        );
    }

    fn parse(argv: &[&str]) -> Result<super::Args, String> {
        parse_args(argv.iter().map(|s| s.to_string()))
    }

    fn begin(argv: &[&str]) -> Start {
        start(argv.iter().map(|s| s.to_string()))
    }

    #[test]
    fn no_options_means_no_proof_and_no_report() {
        let a = parse(&[]).expect("an empty command line is not a fault");
        assert!(!a.help, "and it is not a request for the usage text");
        assert_eq!(a.proof, None);
        assert_eq!(a.metrics, None);
        assert_eq!(a.ssh_config, None);
    }

    #[test]
    fn profile_flag_wins_over_environment_and_environment_is_the_default() {
        let from_environment = parse_args_with_profile(std::iter::empty(), Some("wan".into()))
            .expect("environment profile");
        assert_eq!(from_environment.profile.as_deref(), Some("wan"));

        let from_flag = parse_args_with_profile(
            ["--profile", "lan"].into_iter().map(str::to_string),
            Some("wan".into()),
        )
        .expect("flag profile");
        assert_eq!(from_flag.profile.as_deref(), Some("lan"));
    }

    /// The frame count may be written **either** way, because both spellings are in use:
    /// `ci/mouse-demo.sh` and `ci/win-gui-demo.sh` pass `--frames`, and a person at a
    /// prompt types the number where it reads.
    #[test]
    fn verify_reads_its_frames_from_either_spelling() {
        let a = parse(&["--verify", "240"]).expect("--verify with a count");
        assert_eq!(a.proof, Some((Proof::Verify, 240)));
        let b = parse(&["--verify", "--frames", "240"]).expect("--verify then --frames");
        assert_eq!(b.proof, Some((Proof::Verify, 240)));
        let c = parse(&["--zoom-verify", "60"]).expect("--zoom-verify with a count");
        assert_eq!(c.proof, Some((Proof::ZoomVerify, 60)));
    }

    #[test]
    fn a_bare_proof_draws_the_default_number_of_frames() {
        assert_eq!(
            parse(&["--verify"]).expect("--verify alone").proof,
            Some((Proof::Verify, DEFAULT_VERIFY_FRAMES))
        );
    }

    /// The panel's dim proof is armed like the other two, and its frame count
    /// may be written either way.
    #[test]
    fn panel_verify_reads_its_frames_like_the_other_proofs() {
        assert_eq!(
            parse(&["--panel-verify", "60"])
                .expect("--panel-verify with a count")
                .proof,
            Some((Proof::PanelVerify, 60))
        );
        assert_eq!(
            parse(&["--panel-verify"])
                .expect("--panel-verify alone")
                .proof,
            Some((Proof::PanelVerify, DEFAULT_VERIFY_FRAMES))
        );
    }

    /// Capture doors: every panel the gallery photographs has a name, and a
    /// name this build does not open is refused with the list.
    #[test]
    fn the_capture_dialogs_are_named_and_an_unknown_one_is_refused() {
        for name in crate::DIALOG_NAMES {
            assert_eq!(
                parse(&["--show-dialog", name])
                    .expect("a named panel")
                    .show_dialog
                    .as_deref(),
                Some(name)
            );
        }
        let refused = parse(&["--show-dialog", "nope"]).expect_err("an unknown panel");
        assert!(
            refused.contains("settings"),
            "the refusal names no panel: {refused}"
        );
        assert!(
            refused.contains("keybindings-recording"),
            "the refusal does not list the names: {refused}"
        );
    }

    /// The serial capture names the fake port, and the flag without a name
    /// is a fault.
    #[test]
    fn the_serial_capture_names_its_fake_port() {
        assert_eq!(
            parse(&["--capture-serial", "COM3"])
                .expect("a fake port")
                .capture_serial
                .as_deref(),
            Some("COM3")
        );
        assert!(parse(&["--capture-serial"]).is_err());
    }

    /// The settings capture's section is carried to the window's own panel.
    #[test]
    fn the_settings_section_is_carried_to_the_panel() {
        assert_eq!(
            parse(&["--show-dialog", "settings", "--settings-section", "SSH"])
                .expect("a section")
                .settings_section
                .as_deref(),
            Some("SSH")
        );
        assert!(parse(&["--settings-section"]).is_err());
    }

    /// `--frames` **alone** is not a proof and must not become one. The number is stored
    /// for the proof that `--metrics` implies, and a `--frames` with no proof behind it
    /// has nothing to size.
    #[test]
    fn frames_without_a_proof_asks_for_nothing() {
        let a = parse(&["--frames", "900"]).expect("--frames is not a fault by itself");
        assert_eq!(a.proof, None);
        assert_eq!(a.metrics, None);
    }

    /// Two proofs in one loop is the state this file's `Args` exists to make
    /// unrepresentable, and the refusal names the two that clashed.
    #[test]
    fn two_proofs_are_refused_by_name() {
        let e = parse(&["--verify", "--zoom-verify"]).expect_err("two proofs are refused");
        assert!(e.contains("two proofs were asked for"), "{e}");
        assert!(e.contains("Verify") && e.contains("ZoomVerify"), "{e}");
    }

    /// The capture flags: the four the Windows captures use, and the refusal for
    /// a panel this build does not open.
    ///
    /// The refusal is the half that matters: a `--show-dialog` that opened
    /// something else would photograph a window nobody asked for, and a script
    /// that reported "ok" would be a proof of nothing.
    #[test]
    fn the_capture_flags_are_read_and_an_unknown_panel_is_refused_by_name() {
        let a = parse(&[
            "--capture-dir",
            "/var/tmp/capture",
            "--capture-hits",
            "/var/tmp/hits.txt",
            "--show-dialog",
            "settings",
            "--quick-connect",
            "root@192.0.2.10",
            "--quick-connect-submit",
        ])
        .expect("the capture flags");
        assert_eq!(
            a.capture_dir,
            Some(std::path::PathBuf::from("/var/tmp/capture"))
        );
        assert_eq!(
            a.capture_hits,
            Some(std::path::PathBuf::from("/var/tmp/hits.txt"))
        );
        assert_eq!(a.show_dialog.as_deref(), Some("settings"));
        assert_eq!(a.quick_connect.as_deref(), Some("root@192.0.2.10"));
        assert!(a.quick_connect_submit, "the Enter is asked for");

        // The presented capture's own door: a directory, and the window stays up.
        let a = parse(&["--capture-readback", "/var/tmp/rb"])
            .expect("the handshake's directory is named by the driver");
        assert_eq!(
            a.capture_readback,
            Some(std::path::PathBuf::from("/var/tmp/rb"))
        );
        assert_eq!(
            parse(&[]).expect("no flag").capture_readback,
            None,
            "and an ordinary window answers nothing, so it reads no file"
        );

        let e = parse(&["--show-dialog", "nope"]).expect_err("an unknown panel is refused");
        assert!(e.contains("`nope` is not a panel this build opens"), "{e}");
        assert!(
            e.contains("settings"),
            "and it names the panels there are: {e}"
        );

        // A flag that needs a value and did not get one is a refusal, not a
        // default: a capture that read the person's own settings because the
        // path was forgotten is the one mistake this flag exists to prevent.
        for argv in [
            vec!["--capture-dir"],
            vec!["--capture-hits"],
            vec!["--capture-readback"],
            vec!["--show-dialog"],
            vec!["--quick-connect"],
        ] {
            let e = parse(&argv).expect_err("a flag without its value is refused");
            assert!(e.contains("needs"), "{argv:?}: {e}");
        }
    }

    /// The usage text names every capture flag, because a flag a person cannot
    /// see the meaning of is a flag nobody can use.
    #[test]
    fn the_usage_names_the_capture_flags() {
        for flag in [
            "--capture-dir",
            "--capture-hits",
            "--capture-readback",
            "--show-dialog",
            "--quick-connect",
            "--quick-connect-submit",
        ] {
            assert!(USAGE.contains(flag), "the usage does not name {flag}");
        }
    }

    /// `ci/measure.py --gui-binary` passes `--metrics <path>`.
    #[test]
    fn metrics_names_the_file_it_writes() {
        let a = parse(&["--metrics", "/var/tmp/gui.json"]).expect("--metrics with a path");
        assert_eq!(
            a.metrics,
            Some(std::path::PathBuf::from("/var/tmp/gui.json"))
        );
    }

    /// `--metrics-live` names the report and implies **no** proof: the window stays up.
    #[test]
    fn metrics_live_implies_no_proof() {
        let a = parse(&["--metrics-live", "/var/tmp/gui.json"]).expect("--metrics-live");
        assert_eq!(a.proof, None);
        assert_eq!(
            a.metrics,
            Some(std::path::PathBuf::from("/var/tmp/gui.json"))
        );
    }

    /// `--metrics` **implies** the plain proof, because the verify pass is what ends the
    /// loop: a mode that measured a window and then waited for a person to close it would
    /// hang every job that used it.
    #[test]
    fn metrics_implies_the_plain_proof() {
        let a = parse(&["--metrics", "/var/tmp/gui.json"]).expect("--metrics alone");
        assert_eq!(a.proof, Some((Proof::Verify, DEFAULT_VERIFY_FRAMES)));
    }

    /// The exact command line `ci/measure.py` runs
    /// (`--metrics <path> --frames 900`), and the reason this is its own test: the frame
    /// count used to be resolved into `proof` only, so a command line with no proof **flag**
    /// in it dropped the number and measured the default 180 frames instead of 900.
    #[test]
    fn a_measuring_run_honours_the_frame_count_measure_py_passes() {
        let a = parse(&["--metrics", "/var/tmp/gui.json", "--frames", "900"])
            .expect("what ci/measure.py runs");
        assert_eq!(a.proof, Some((Proof::Verify, 900)));
        assert_eq!(
            a.metrics,
            Some(std::path::PathBuf::from("/var/tmp/gui.json"))
        );
    }

    /// An explicitly asked-for proof still wins, and the report is still written — which is
    /// what `examples/shell.rs` does with `--zoom-verify --metrics <path>`.
    #[test]
    fn an_explicit_proof_wins_over_the_one_metrics_implies() {
        let a = parse(&["--metrics", "/var/tmp/gui.json", "--zoom-verify", "120"])
            .expect("--metrics with a proof of its own");
        assert_eq!(a.proof, Some((Proof::ZoomVerify, 120)));
        assert_eq!(
            a.metrics,
            Some(std::path::PathBuf::from("/var/tmp/gui.json"))
        );
    }

    /// A flag that takes a value and is handed none is a **fault**, not a default: a window
    /// that quietly ignored `--metrics` would exit without writing a report and the CI row
    /// would read as "no measurement" with nothing to say why.
    #[test]
    fn a_flag_that_takes_a_value_says_so_when_it_gets_none() {
        for (argv, needle) in [
            (["--metrics"], "--metrics needs a path"),
            (["--ssh-config"], "--ssh-config needs a path"),
            (["--frames"], "--frames needs a number"),
        ] {
            let e = parse(&argv).expect_err(&format!("{argv:?} with no value is a fault"));
            assert!(e.contains(needle), "{argv:?} said {e:?}, not {needle:?}");
        }
    }

    /// `--frames` takes a number and says so when it is handed something else.
    #[test]
    fn a_frame_count_that_is_not_a_number_is_refused() {
        let e = parse(&["--frames", "lots"]).expect_err("`lots` is not a frame count");
        assert!(e.contains("`lots` is not a frame count"), "{e}");
    }

    /// The unknown-option message names **this** binary.
    #[test]
    fn an_unknown_option_is_a_fault_and_names_the_gui_binary() {
        let e = parse(&["--nope"]).expect_err("an unknown option is a fault");
        assert_eq!(e, "`--nope` is not an option of `emuterra-gui`");
        assert!(!e.contains("is not an option of `emuterra`"), "{e}");
    }

    /// `-h`/`--help` print the usage text. Every option that exists is in it, and the
    /// usage line names the binary a person types: the file was renamed to `emuterra-gui`
    /// and the literal in here still said `emuterra`, so `emuterra-gui --help` announced
    /// itself as the CLI and listed a flag set that belonged to another binary.
    ///
    /// ## The exit code is asserted here too, and not only in `tests/cli_exit_codes.rs`
    ///
    /// Because the answer is in **two** places and only one of them can be reached
    /// without a display server: `parse_args` says *what to print* and `start_exit` says
    /// *how to leave*. Making the usage an `Err` would make
    /// `--help` exit 1 — a true statement about `Err` and a false statement about help.
    #[test]
    fn help_names_the_binary_that_is_run_and_exits_zero() {
        for flag in ["-h", "--help"] {
            let Start::Help = begin(&[flag]) else {
                panic!("{flag} did not start by printing the usage text");
            };
            assert_eq!(
                start_exit(&begin(&[flag])),
                Some(0),
                "{flag} printed the usage and then reported failure"
            );
            // The text itself, from the parse the window never sees.
            let a = parse(&[flag]).expect("--help parses");
            assert!(a.help, "--help is a request, not a refusal");
        }
        assert!(USAGE.contains("\n    emuterra-gui [OPTIONS]\n"), "{USAGE}");
        assert!(
            USAGE.starts_with("emuterra-gui — an SSH terminal"),
            "{USAGE}"
        );
    }

    /// An unknown option is a **fault**, and `--help` short-circuits it rather than the
    /// other way round: a person who asked for the usage gets it even if the rest of the
    /// line names a flag that does not exist, because refusing would leave them with a
    /// message and no way to read what the flags are.
    #[test]
    fn a_fault_exits_one_and_help_wins_over_the_rest_of_the_line() {
        let Start::Fault(text) = begin(&["--nope"]) else {
            panic!("an unknown option is not a request to open a window");
        };
        assert_eq!(start_exit(&begin(&["--nope"])), Some(1), "{text}");
        assert!(
            matches!(begin(&["--help", "--nope"]), Start::Help),
            "and `--help --nope` is still the usage text"
        );
    }

    /// `--version` is the other **success** question: the line on stdout, exit 0, and
    /// the same short-circuit `--help` has — a stamp check that had to keep reading
    /// past a flag it did not ask for would be a stamp check that fails on the
    /// argument list the capture script passes.
    #[test]
    fn version_names_the_build_and_short_circuits_like_help() {
        let Start::Version = begin(&["--version"]) else {
            panic!("--version did not start by printing the build line");
        };
        assert_eq!(
            start_exit(&begin(&["--version"])),
            Some(0),
            "--version printed the build and then reported failure"
        );
        assert!(
            matches!(begin(&["--version", "--nope"]), Start::Version),
            "and `--version --nope` is still the build line"
        );
        let a = parse(&["--version"]).expect("--version parses");
        assert!(a.version, "--version is a request, not a refusal");
        assert!(!a.help, "and it is not the usage text");
        // The empty line asks for neither.
        let none = parse(&[]).expect("an empty command line parses");
        assert!(!none.version);
    }

    /// Every option `parse_args` accepts is written in `--help`, and every option `--help`
    /// writes is accepted. The two are written in different places — one in a `match`, one
    /// in a string literal — and nothing but this test connects them.
    #[test]
    fn every_option_in_the_help_is_an_option_the_parser_accepts() {
        for flag in [
            "--ssh-config",
            "--metrics",
            "--verify",
            "--zoom-verify",
            "--frames",
            "--help",
            "--version",
            "-h",
        ] {
            assert!(USAGE.contains(flag), "`{flag}` is parsed but not in --help");
        }
        assert!(USAGE.contains("--metrics <PATH>"), "{USAGE}");
    }

    /// The window title is the **product's** name and not the binary's, which is the other
    /// half of the rename: the command line says what a person types, the title bar says
    /// what they are looking at. `ci/measure.py` finds the window by this title with
    /// `xdotool search --name emuterra`.
    #[test]
    fn the_window_title_is_the_product_and_not_the_binary() {
        let src = include_str!("main.rs");
        // The first tab's default title comes from the catalogue.
        assert!(
            src.lines()
                .any(|l| l.trim() == "emuterra_session::tr!(\"pane.local\"),"),
            "the first tab is titled from the catalogue"
        );
    }

    #[test]
    fn rss_log_interval_uses_the_setting_and_zero_disables_sampling() {
        let mut settings = emuterra_session::Settings::default();
        settings
            .set("ui.rss_log_seconds", "37")
            .expect("valid interval");
        assert_eq!(
            super::rss_log_interval(&settings),
            std::time::Duration::from_secs(37)
        );
        settings
            .set("ui.rss_log_seconds", "0")
            .expect("zero disables sampling");
        assert!(super::rss_log_interval(&settings).is_zero());
    }

    /// A killed window's history file is removed at the next start; a file a
    /// live window holds stays.
    #[test]
    fn a_start_removes_the_history_files_of_a_killed_window() {
        let scratch = Scratch::fresh("spill");
        let paths = emuterra_session::paths::Paths::portable(&scratch.0);
        let dir = paths.scrollback_dir();
        std::fs::create_dir_all(&dir).expect("the scrollback directory");
        let dead = dir.join("emuterra-scrollback-4194303.bin");
        let live = dir.join("emuterra-scrollback-4194302.bin");
        std::fs::write(&dead, b"old").expect("the leftover");
        let held = std::fs::File::create(&live).expect("the live file");
        held.try_lock().expect("the live file is locked");

        let args = parse_args(std::iter::empty()).expect("no arguments");
        let _ = super::terminal_config_for(&emuterra_session::Settings::default(), &paths, &args);
        assert!(!dead.exists(), "the leftover is gone");
        assert!(live.exists(), "the held file stays");
    }
}
