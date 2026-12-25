//! The application: a window with a real shell in it.
//!
//! `cargo run -p emuterra-ui --example shell` opens a window, starts `/bin/sh`
//! under a pty, and shows what the shell prints. Type into it. `Ctrl+Q` closes
//! it, `Ctrl+C` interrupts the foreground command.
//!
//! ## Why this is a separate example from `hello`
//!
//! `hello` proves the **renderer** draws: one static string on the surface. This
//! one proves the **application**: pty → VT parser → grid → GPU, with a keyboard
//! going back the other way. It starts a real process, so it has a cost the
//! static example does not, and on a machine without a display it fails the same
//! way `hello` does (see the environment note in `hello.rs` and
//! `ci/gui-demo.sh`, which runs both).
//!
//! Nothing here is a literal a user could not change in `settings.toml`: the
//! frame cap, the metrics and the quit binding all come from the schema.

use std::process::ExitCode;

/// The AI call the palette's action asks — the same file `src/main.rs`
/// includes, so the picture is of the product's path and not of a second one.
#[path = "../src/ai_provider.rs"]
mod ai_provider;

fn main() -> ExitCode {
    // `--verify` draws a few frames, reads the real surface back, prints the
    // proof and exits with the verdict. It is the application-level counterpart of
    // `hello --verify`: that one proves the *renderer* draws a string, this one
    // proves a shell was started, its output was parsed into a grid, and the grid
    // reached the screen.
    let verify = std::env::args().any(|a| a == "--verify");

    // It **implies** `--verify` rather than being a separate mode: the verify pass is what
    // terminates the loop, and a mode that measured a window and then waited for a person
    // to close it would hang every job that used it.
    let args: Vec<String> = std::env::args().collect();
    let metrics_path = args
        .iter()
        .position(|a| a == "--metrics")
        .and_then(|i| args.get(i + 1))
        .map(std::path::PathBuf::from);
    let verify = verify || metrics_path.is_some();

    // `--settings PATH` reads the settings file the capture was staged with.
    //
    // The example has always started from the **schema's defaults**, which is
    // right for a picture of a fresh window and wrong for a picture of a
    // feature whose switch is a setting. The flag is the harness's, and a
    // file that does not parse is a message and an exit code — the same rule
    // every other flag here follows.
    let settings = match args
        .iter()
        .position(|a| a == "--settings")
        .and_then(|i| args.get(i + 1))
    {
        Some(path) => match emuterra_session::Settings::load(std::path::Path::new(path)) {
            Ok(settings) => settings,
            Err(e) => {
                eprintln!("--settings: {path}: {e}");
                return ExitCode::from(2);
            }
        },
        None => emuterra_session::Settings::default(),
    };

    // The **same** decision the shipped binary makes: a machine that cannot
    // present a GPU surface draws the picture on the CPU, and the picture is
    // still the window's own frame.
    //
    // It is printed because a capture has to say **which renderer** drew it —
    // a picture that claims to be the product's GPU path and was drawn by the
    // CPU is a picture of a different program. `ci/linux-capture.sh` reads this
    // line (and the window's own surface sentence) out of the run's log and
    // prints it as the capture's `renderer:` report.
    let plan = emuterra_ui::software::decide_renderer(&settings);
    if let Some(reason) = plan.refusal.as_deref() {
        // The **same refusal** the shipped binary makes: `ui.renderer = gpu`
        // on a machine that cannot start the GPU path is a refusal, not a
        // fallback, and a capture silently drawn on the CPU would be a
        // picture of a different program. The exit code is the binary's
        // (`1`), not an argument error's (`2`).
        eprintln!(
            "the capture could not be taken: {}",
            emuterra_ui::software::gpu_refusal_sentence(reason)
        );
        return ExitCode::FAILURE;
    }
    if plan.cpu {
        eprintln!(
            "the capture is drawn by the CPU: {}",
            emuterra_ui::software::forced_cpu_path().unwrap_or("the CPU path")
        );
    }

    // The **file the panel names and writes**: the one `--settings` named, and not
    // the person's own `settings.toml`. Without this the panel of a staged capture
    // said *"writes nowhere — this window was built without a settings file"*, and
    // the picture's whole subject is the panel naming the file it writes.
    let settings_path = args
        .iter()
        .position(|a| a == "--settings")
        .and_then(|i| args.get(i + 1))
        .map(std::path::PathBuf::from);
    // The paths, for the scrollback's spill directory.
    //
    // `--capture-dir PATH` is the same flag `emuterra-gui` has, and for the
    // same reason: a gallery capture reads the **capture's own** settings,
    // `ai.toml` and cache, and never the person's. Without it a picture of a
    // profile's answer would have to put `ai.toml` in the person's own config
    // directory.
    let mut paths = emuterra_session::Paths::resolve();
    if let Some(dir) = args
        .iter()
        .position(|a| a == "--capture-dir")
        .and_then(|i| args.get(i + 1))
    {
        let dir = std::path::PathBuf::from(dir);
        paths.config = dir.clone();
        paths.data = dir.clone();
        paths.cache = dir;
    }
    let _translator = emuterra_ui::app::install_language(&settings, &paths);

    let max_fps = settings.get_num("terminal.max_fps").unwrap_or(60.0) as u16;

    // The quit binding is a parsed value, not a string compared per keystroke,
    // and a value that does not parse becomes `Binding::never()` — which cannot
    // match — so a typo in the settings closes nothing instead of closing
    // everything. The failure is reported rather than hidden.
    // Both bindings from one place, so this example and the `ssh` one cannot end up
    // with different keys — and so a `terminal.close_tab_key` that does not parse is
    // reported here rather than discovered when `ctrl+w` does nothing. The examples
    // used to hand-roll this from one key; the second binding is what made that a
    // second copy to keep in step.
    let bindings = match emuterra_ui::app::Bindings::from_settings(&settings) {
        Some(b) => b,
        None => {
            eprintln!(
                "terminal.quit_key ({:?}) or terminal.close_tab_key ({:?}) is not a \
                 key sequence; the window will not close on any key",
                settings.get_str("terminal.quit_key"),
                settings.get_str("terminal.close_tab_key"),
            );
            emuterra_ui::app::Bindings::schema_defaults()
        }
    };

    // The display server comes from `ui.display_backend`. On this machine it
    // must be `x11`: the Wayland compositor is the winit#4306 failure.
    let backend = settings
        .get("ui.display_backend")
        .and_then(|v| v.as_str())
        .map(emuterra_ui::window::DisplayBackend::from_setting)
        .unwrap_or_default();
    let _ = backend; // read here so the key is visibly part of the app's config

    // **The product's four faces**, resolved by the same function `emuterra-gui` calls.
    // This example drew everything with `mono-test.ttf`, and it is the binary the
    // gallery's `--show-dialog` captures come from — so those pictures showed a window
    // the product never draws, and measured text with one face while the product draws
    // it with another.
    let (faces, font_notes) = emuterra_ui::fonts::resolve_faces(&settings);
    for note in &font_notes {
        eprintln!("{note}");
    }
    // The cell is measured from the terminal face, as `emuterra-gui` measures it —
    // `from_settings` alone gives `terminal.fallback_advance_em` cells.
    let metrics =
        emuterra_termgpu::RenderMetrics::from_settings_and_font(&settings, &faces.terminal);

    // The shell comes from `terminal.default_shell`, or `$SHELL` / `%COMSPEC%`.
    // A literal here would be `/bin/sh`, which does not exist on Windows — and a
    // Windows binary that exits with no window and no message is the worst way
    // to learn that.
    //
    // **The same function `emuterra-gui` calls**, the way the faces above are the
    // same function: two callers that each resolved the key their own way were
    // two callers that could disagree about what the key means — and the
    // gallery picture comes from *this* example, so a disagreement would be a
    // picture of a window the product never draws. A value that names a program
    // this machine does not have falls back to the platform's shell and says so;
    // the sentence is a fault and it goes on the status strip.
    let (shell, shell_note) = emuterra_ui::session::resolve_local_shell(&settings);
    println!("starting shell: {}", shell.to_string_lossy());

    // 180 frames at 60 FPS is three seconds: long enough for a shell to print its
    // first prompt, short enough that a CI job does not wait on it. The window's
    // shape and palette, from the same schema as everything else. `ChromeConfig`
    // is what puts the menu bar, the toolbar, the session tree, the tab strip and
    // the status strip around the terminal.
    let chrome = emuterra_ui::chrome::ChromeConfig::from_settings(&settings);

    // The **same** configuration the shipped binary builds, from the **same**
    // schema and the **same** door: a gallery picture is taken from this example,
    // and a picture of a window the product does not draw is not evidence of
    // anything.
    let motion = emuterra_ui::motion::MotionConfig::from_settings(
        &settings,
        &emuterra_ui::motion::SystemReducedMotion,
    );

    // The session tree is read from the **real** `~/.ssh/config`, so the window shows the
    // same sessions `emt hosts` lists.
    //
    // `--ssh-config <path>` names a different file — the same flag name the CLI
    // and the product binary use, because the three must not disagree about what
    // a host is.
    let ssh_config = ssh_config_path(&args);
    let tree = emuterra_ui::chrome::session_tree(&known_aliases(&ssh_config), None);

    // The **definition** the window highlights with, and the three switches.
    // The same two calls `emuterra-gui` makes, from the same functions — so
    // the example and the shipped binary cannot disagree about what
    // `terminal.syntax` means, and a gallery picture of the example is a
    // picture of the product.
    let (syntax_definition, syntax_note) = emuterra_ui::syntax::from_settings(
        &settings,
        &emuterra_session::Paths::resolve().syntax_dir(),
    );
    let syntax_options = emuterra_ui::syntax::options_from_settings(&settings);

    // The **faults**, in the order they are read: the renderer's own sentence
    // (the binary puts it first — a window drawn by the CPU is a different
    // product, and a picture of it has to show what the product's strip shows),
    // the definition that cannot be used, and the shell this machine does not
    // have. The **surface's** refusal is not here: it is discovered when the
    // window is created, and `TerminalApp::open` joins its sentence then.
    let mut faults: Vec<&str> = Vec::new();
    if let Some(sentence) = plan.sentence.as_deref() {
        faults.push(sentence);
    }
    if let Some(note) = syntax_note.as_deref() {
        faults.push(note);
    }
    if let Some(note) = shell_note.as_deref() {
        faults.push(note);
    }

    let app =
        emuterra_ui::TerminalApp::new("emuterra", shell, metrics, faces, bindings, max_fps, chrome)
            .with_tree(tree, "emuterra")
            // The caret's shape, blink and period, from the same schema as everything
            // else. This is the binary `ci/gui-demo.sh` and `ci/win-gui-demo.sh`
            // photograph, so it is the one whose caret ends up in the screenshots.
            .with_cursor(emuterra_ui::cursor::CursorConfig::from_settings(&settings))
            // `ui.animations` defaults to **false**, so the picture the gallery
            // took is the picture the product draws.
            .with_motion(motion)
            .set_syntax(syntax_definition, syntax_options)
            // The URL rules and the operating system's opener, from the same schema
            // and the same door `emuterra-gui` uses — so a gallery picture of the
            // example is a picture of the product.
            .with_url_rules(
                emuterra_ui::urls::UrlOpenModifier::from_settings(&settings),
                settings.bool_or_default("terminal.url_underline"),
            )
            .with_url_opener(std::sync::Arc::new(emuterra_ui::urls::SystemOpener))
            // The **status strip's** note: the faults first (a definition that
            // cannot be used, a shell this machine does not have), then the font
            // fallbacks. The same `opening_note` the shipped binary uses, so a
            // gallery picture of this example is a picture of the product.
            .with_note(emuterra_ui::app::opening_note(
                &faults,
                None,
                None,
                &font_notes,
            ))
            // The bounds every session this window opens is built with, from the
            // same schema the shipped binary reads.
            .with_terminal_config(emuterra_ui::session::config_from_settings(
                &settings, &paths,
            ))
            // The staged settings are the window's **own** settings, and the file
            // `--settings` named is the one the panel names and writes. A capture's
            // picture of the panel must show the file it was staged with, and one
            // built from the schema's defaults said *"writes nowhere"*.
            .with_settings(&settings);
    // The **host panel's** facts, handed over the way `emuterra-gui` hands
    // them over: the window owns no file and no store, and the **session
    // property sheet**'s picture is a picture of the sheet over a host — a
    // window that was not told where the ssh config is opens no panel and no
    // sheet, and the picture would be of a window that never had one.
    //
    // The store is an **empty memory store**: a picture asks for no password
    // and writes none, and the person's own keyring is never touched by a
    // capture.
    let app = app.with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: ssh_config.clone(),
        bookmarks: paths.bookmarks_file(),
        settings_path: Some(
            settings_path
                .clone()
                .unwrap_or_else(|| paths.settings_file()),
        ),
        store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
        // The agent is read when the panel opens, not here: a socket that is
        // not there fails at once, and a capture never asks for a key.
        agent: None,
        reveal_s: settings.num_or_default("ui.password_reveal_s") as u64,
        clipboard_clear_s: settings.num_or_default("terminal.clipboard_clear_s") as u64,
        clock: std::sync::Arc::new(emuterra_ui::host_details_dialog::SystemClock::new()),
    });
    // The **key rotation / install form** needs to know where the ssh config
    // and the bookmarks are (the gallery's `rotate-form` picture). The store
    // is a memory store: a picture never reads the person's keyring.
    let app = app.with_rotation_source(emuterra_ui::rotate_dialog::RotationSource {
        ssh_config: ssh_config.clone(),
        bookmarks: paths.bookmarks_file(),
        settings_path: Some(paths.settings_file()),
        key_type: emuterra_session::hosts::keygen_type(&settings).to_string(),
        key_scope: settings.str_or_default("ssh.key_scope").to_string(),
        store_known_hosts: false,
        changed_key_policy: emuterra_session::host_key_audit::ChangedKeyPolicy::Ask,
        passwords: emuterra_ui::connect::PasswordSetup {
            store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
            policy: emuterra_core::password::PasswordPolicy::Never,
            cache: std::sync::Arc::new(emuterra_core::password::SessionCache::new(
                std::time::Duration::from_secs(0),
            )),
        },
    });
    let app = match settings_path {
        Some(path) => app.with_settings_path(path),
        None => app,
    };
    // The SFTP pane's settings, handed over like every other value: a picture of
    // the browser must lay out the files the same way the product does.
    let app = app.set_sftp_settings(emuterra_ui::sftp_pane::SftpSettings::from_settings(
        &settings,
    ));
    // Every click is reported. This example installs **no** connector, so clicking a session
    // does not connect — and the window says so in its status strip rather than showing a
    // button that swallows the click. `--example ssh` is the one that connects.
    let mouse = emuterra_ui::mouse::MouseConfig::from_settings(&settings);
    let clipboard_timeout = std::time::Duration::from_millis(
        settings
            .get_num("terminal.clipboard_timeout_ms")
            .unwrap_or(500.0) as u64,
    );
    let (clipboard, clipboard_problem) =
        emuterra_ui::clipboard::SystemClipboard::or_unavailable(clipboard_timeout);
    println!(
        "right click: {}   middle button: {}   wheel: {} lines/notch   clipboard: {}",
        mouse.right_click.as_str(),
        mouse.middle_click.as_str(),
        mouse.lines_per_notch(),
        if clipboard_problem.is_some() {
            "unavailable"
        } else {
            "ready"
        }
    );
    let app = app.with_mouse(mouse, clipboard, clipboard_problem);

    // `--connect <alias>` opens a session **for real**: the alias goes into the
    // Quick connect field, `Enter` is pressed, and the window's own connector
    // runs — the one that checks the host key against `known_hosts` and asks
    // for a password.
    //
    // ## Why this flag is in an **example** and not in `emuterra-gui`
    //
    // Because the product binary has no way to be told to open a session, and
    // adding one would be a command line that reaches a server: a shipped
    // binary that can be pointed at a host and made to authenticate is a tool
    // for somebody else's account. The example is not the product, it is the
    // harness the product's photographs are taken with.
    //
    // ## Why the Quick connect field and not a call
    //
    // Because the field is the way a person opens a session, and the two steps
    // — the name, then `Enter` — go through `quick_press`, which is the same
    // function the keyboard goes through. A call that skipped it would prove
    // something slightly different from what a person does.
    let connect = connect_alias(&args);
    // The **prompt channel**, made here for the same reason `main.rs` makes it:
    // the store may be the vault file, and unlocking it means asking for the
    // master password through the bridge. The window keeps the inbox, the store
    // keeps the bridge.
    let (bridge, inbox) = emuterra_ui::prompt::prompt_channel();
    // The **AI provider** the palette asks. The example is a harness: the key
    // store is a **memory** store, so a keyed profile says "no key" and a
    // **local** profile (the fake endpoint) needs none — and no real key is
    // ever read by a picture.
    let app = app
        .with_prompt_channel((bridge.clone(), inbox))
        .with_ai_provider(ai_provider::build(
            &settings,
            &paths,
            std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
        ))
        // The **auditor** the suggestion panel reports its decisions to —
        // the same arrangement as in `main.rs`: the window reports the
        // decision and the AI side writes the line.
        .with_ai_auditor(ai_provider::audit(&settings, &paths));
    let app = match connect.clone() {
        Some(_) => {
            let ssh_config = ssh_config.clone();
            let password_setup = password_setup(&settings, &bridge);
            // **Read once**, here: the closure is `'static`, so it cannot borrow
            // the settings, and a value read inside it would have to be a copy
            // anyway.
            let store_known_hosts = settings.bool_or_default("ssh.store_known_hosts");
            // The **depth** of a `ProxyJump` chain, read once here for the
            // same reason as the line above.
            let jump_max_depth = settings.num_or_default("ssh.jump_max_depth").max(1.0) as usize;
            // The subsystem switch, read once for the same reason: the SFTP
            // channel the connect attaches is opened with it.
            let sftp_subsystem = settings.bool_or_default("ssh.sftp_subsystem");
            // The bounds the schema asks for, read once for the same reason
            // as the line above.
            let config = emuterra_ui::session::config_from_settings(&settings, &paths);
            app.on_open_session(move |name, bridge| {
                // The **product's** connect, not a copy of it:
                // `emuterra_ui::connect::open_with_known_hosts` is the function
                // `emuterra-gui` calls and the function `tests/host_key_window.rs`
                // drives, so the picture is of the product's path.
                match emuterra_ui::connect::open_with_known_hosts(
                    name,
                    &ssh_config,
                    &password_setup,
                    &bridge,
                    emuterra_ui::connect::ConnectSettings {
                        store_known_hosts,
                        max_depth: jump_max_depth,
                        ..Default::default()
                    },
                ) {
                    Ok(opened) => {
                        // The **SFTP channel**, on the session's own connection —
                        // the product's own `open_sftp_stream_with`, so a picture of
                        // the station's browser is a picture of the product's
                        // browser and not of a harness that forgot the channel.
                        let sftp_stream = emuterra_core::sftp::open_sftp_stream_with(
                            &opened.session,
                            sftp_subsystem,
                        )
                        .ok();
                        let mut session = emuterra_ui::session::Session::from_ssh_with_config(
                            opened.session,
                            80,
                            24,
                            config.clone(),
                        )
                        .map_err(|e| format!("the session could not be built: {e}"))?;
                        if let Some(stream) = sftp_stream {
                            session.attach_sftp_stream(stream);
                        }
                        // The **chain** goes on the session, and the status
                        // bar shows it.
                        session.set_chain(opened.chain);
                        Ok(session)
                    }
                    Err(e) => Err(e.to_string()),
                }
            })
        }
        None => app,
    };

    // ## Why this flag is in an **example** and not in `emuterra-gui`
    //
    // Because a shipped binary that can be told to draw a fake security dialog is a
    // phishing aid: `--show-dialog host-key-changed` would put a warning about an
    // intercepted session over a real terminal, with fingerprints in it, at the
    // request of whoever typed the command. The panel itself has no way to be
    // summoned — it is opened by a connect that really was refused — and this is the
    // only way to get it on screen without a server, so the flag lives where it
    // cannot be reached by someone running the product.
    //
    // The fingerprints are **computed from a key generated here**, not written down,
    // so the panel cannot be mistaken for a recorded session by anyone who reads the
    // example: two runs produce two different pairs, which is the truth about a host
    // that does not exist.
    let app = match show_dialog(&args) {
        Some(request) => {
            let id = SHOW_DIALOG_ID;
            let mut app = app;
            app.open_prompt_modal(
                id,
                emuterra_ui::prompt::prompt_modal(id, &request)
                    .expect("a host-key request has a panel"),
            );
            app
        }
        None => app,
    };

    // The log is `emuterra`'s own, beside the settings, so it is the file a person who
    // wants an overnight measurement already knows how to find. A window that cannot open it
    // simply has no sampler and still has the overlay — the two halves are independent.
    let rss_log = settings.rss_log();
    let every = std::time::Duration::from_secs_f64(f64::from(
        settings.get_num("ui.rss_log_seconds").unwrap_or(60.0),
    ));
    let app = app.with_rss_logging(every, rss_log.ok());
    let app = app.on_click(|hit, session, clicks| {
        // The third argument is what the application now decides: it owns the clock,
        // so every handler stopped reimplementing the double-click window.
        let how = match clicks {
            emuterra_ui::app::Clicks::Single => "click",
            emuterra_ui::app::Clicks::Double => "double click",
        };
        match (hit, session) {
            (emuterra_ui::chrome::Hit::TreeRow(i), Some(name)) => {
                println!("{how} on tree row {i}: {name}");
            }
            (other, _) => println!("{how}: {other:?}"),
        }
    });
    // `--menu-verify` opens the context menu, reads the surface back with and without it, and
    // prints how many pixels differ. It is the only proof that the menu is **drawn**, because
    // everything else about it — open in the state, 18 rows in the hit map — is state, and a
    // menu can be in all of that state and paint nothing.
    //
    // It implies `--verify`, like `--metrics` does: the verify pass is what ends the loop, and
    // a mode that measured a window and then waited for a person to close it would hang every
    // job that used it.
    let menu_verify = args.iter().any(|a| a == "--menu-verify");
    // `--menu-bar-verify` opens the menu bar's **drop-down** and reads the surface back
    // with and without it, counting the pixels that changed **inside the panel's own
    // rectangle**. It is the same proof the context menu has, for the same reason: a
    // menu can be open in the state, have its rows in the hit map, and paint nothing.
    let menu_bar_verify = args.iter().any(|a| a == "--menu-bar-verify");
    let zoom_verify = args.iter().any(|a| a == "--zoom-verify");
    // `--dump-grid` prints the **text** the window holds — the rows of the grid — when the
    // verify pass ends.
    //
    // ## Why it is beside the picture and not in it
    //
    // A capture is evidence of the **pixels**, and the text is the claim the picture is a
    // picture *of*. Checking one against the other needs both: the picture from
    // `ci/win-gui-demo.sh` and the rows from here. A picture of a terminal cannot be read
    // line by line, and a line of text cannot be looked at — so the two are printed by two
    // runs of the same binary with the same `--type-file`, and the gallery says so.
    //
    // It implies `--verify`, like `--metrics` does: the verify pass is what ends the loop.
    let dump_grid = args.iter().any(|a| a == "--dump-grid");
    // `None` of the four can be arranged from inside the window — the wheel and the command
    // come from `ci/mouse-demo.sh` — which is why it is a state and not a frame count.
    let scroll_verify = args.iter().any(|a| a == "--scroll-verify");
    // The drag comes from outside the window, so the proof is a **wait** for it and
    // not a frame count.
    let selection_verify = args.iter().any(|a| a == "--selection-verify");
    let verify = verify
        || menu_verify
        || menu_bar_verify
        || zoom_verify
        || scroll_verify
        || selection_verify
        || metrics_path.is_some()
        || dump_grid;

    // `--verify`'s own proof is armed for `--verify` and `--menu-verify` and **not** for
    // `--zoom-verify`.
    //
    // The zoom proof is **two phases** — apply, then wait a second's worth of frames for the
    // shell to repaint, then read back — and both phases count the same `verify_frames`. Arming
    // the plain verify proof alongside it meant that proof reached zero first and called
    // `std::process::exit` with its own line, and the zoom was never read back at all. The run
    // printed "drawn on the real surface" and the zoom check reported "no proof", which is the
    // honest answer to a question that was not asked.
    let app = if verify && !zoom_verify && !scroll_verify && !selection_verify {
        app.proving(verify_frames(&args))
    } else {
        app
    };
    let app = if menu_verify {
        app.proving_menu(verify_frames(&args))
    } else {
        app
    };
    let app = if menu_bar_verify {
        app.proving_menu_bar(verify_frames(&args))
    } else {
        app
    };
    let app = if zoom_verify {
        app.proving_zoom(verify_frames(&args))
    } else {
        app
    };
    let app = if scroll_verify {
        app.proving_scroll(verify_frames(&args))
    } else {
        app
    };
    let app = if selection_verify {
        app.proving_selection(verify_frames(&args))
    } else {
        app
    };
    // `--demo-state <NAME>` puts the window into a **state** the gallery
    // photographs — a selection, a search result or copy mode — through the
    // window's own functions. It is a **state capture** and not an input-path
    // proof: the pointer and the keyboard cannot be driven into a `PrintWindow`
    // capture, and the entry that made the pictures says so.
    let app = match demo_state(&args) {
        Some(name) => app.with_demo_state(name),
        None => app,
    };
    // `--shot PATH` writes the frame the window is showing, after `--shot-after`
    // frames, and exits. It is the Linux gallery's capture door: a wgpu surface is
    // in no `xwd` of the root window, so the picture has to come out of the
    // window's own readback (see `TerminalApp::shooting`).
    let app = match shot_request(&args) {
        Some((path, frames)) => app.shooting(path, frames),
        None => app,
    };
    // `--capture-readback DIR` is the **presented capture's** door, and the same one
    // `emuterra-gui` has (see its usage text): the driver writes `DIR/request`, the
    // next frame photographs itself into `DIR/frame.ppm`, and the desktop's own
    // camera — `ci/presented-capture` — copies the same rectangle off the screen a
    // few milliseconds later. It exits **nothing**, because the second camera has to
    // find the window still there.
    let app = match args
        .iter()
        .position(|a| a == "--capture-readback")
        .and_then(|i| args.get(i + 1))
        .filter(|v| !v.starts_with("--"))
        .map(std::path::PathBuf::from)
    {
        Some(dir) => app.capturing_readback(dir),
        None => app,
    };
    // The grid dump rides on the **plain** verify pass: it is the pass that
    // ends the loop, and a mode that measured a window and then waited for a
    // person to close it would hang every job that used it.
    let app = if dump_grid {
        app.proving(verify_frames(&args)).dumping_grid()
    } else {
        app
    };
    // How long a proof waits for the window to stop moving before it reads the surface back.
    // Applied to **both** proofs and to every other mode, because it costs nothing when no
    // proof is armed and it is the same number for a settle that does happen.
    let mut app = app.settling_for(settle_ms(&args));
    // `--type <text>` puts text **in the pane**, so a capture can photograph a
    // terminal that shows something.
    //
    // ## Why this flag exists
    //
    // Because a window with nothing in it shows a **prompt**, and a picture of a
    // prompt proves that the window opened and nothing more. The syntax
    // highlighting is a claim about **coloured words**, and a picture of a
    // prompt cannot show one — so the gallery needs a pane with text in it, and
    // the text has to be the corpus the highlighting is claimed on.
    //
    // ## Why the text goes into the **grid** and not into the shell
    //
    // Because a shell would echo it and then try to **run** it, and a line of
    // `error: connection refused` is not a command. The grid is where a
    // program's output lands, and the highlighter reads the grid — so the text
    // is seen exactly as a program's output would be.
    //
    // ## Why the text goes in **after** the window opens
    //
    // Because a window that has not opened has **no pane**: the shell is
    // started when the window is, because it has to be sized to the window.
    // The application holds the request and applies it at the first tick
    // (`TerminalApp::apply_pending_text`).
    //
    // ## Why there are **two** flags
    //
    // `--type` carries the text on the command line, and `--type-file` names a
    // file whose contents are the text. The second one is there because a
    // corpus line has **spaces** in it and `ci/win-gui-demo.sh` splits
    // `EMUTERRA_WIN_ARGS` on whitespace on purpose — so a corpus can only
    // reach a Windows capture as a **file**, and the file is one this
    // repository already holds. `--type` wins when both are given.
    if let Some(text) = typed_text(&args).or_else(|| typed_text_file(&args)) {
        app = app.with_typed_text(text);
    }
    // `--layout WxH` prints where every band of a window of that size goes and exits.
    //
    // It exists for `ci/mouse-demo.sh`, which has to click inside the terminal and used
    // to click at a coordinate typed into the script — `700 500`, read off a screenshot
    // of the layout as it was. Deriving the point from the **same** `layout` the window
    // draws from is what keeps the script's claim true across a layout change.
    if let Some(size) = layout_size(&args) {
        print!("{}", app.layout_for(size).describe());
        // The **cell size**, on a line of its own, because a script that clicks
        // on a known column has to know how wide a column is — and the only
        // honest source is the window's own metrics.
        let (cw, ch) = app.cell_size();
        println!("cell w={cw:.2} h={ch:.2}");
        return ExitCode::SUCCESS;
    }
    // After `proving`, because `with_metrics_report` consumes and returns the app.
    let app = match metrics_path {
        Some(path) => app.with_metrics_report(path),
        None => app,
    };
    // The alias is typed into the **Quick connect** field and `Enter` is
    // pressed — the two steps a person takes, through the same function the
    // keyboard goes through.
    //
    // It happens **before** the loop starts, so the connect is already in
    // flight when the first frame is drawn: the panel the connect asks for is
    // on the screen from the first moment, and a photograph taken seconds later
    // is of a window that was asked a question, not of one that has not got
    // round to asking.
    let mut app = app;
    if let Some(alias) = connect {
        app.focus_search_box();
        for c in alias.chars() {
            app.filter_press(key(emuterra_termcore::KeyCode::Char(c)));
        }
        app.filter_press(key(emuterra_termcore::KeyCode::Enter));
    }
    // **What the window is showing**, printed the moment it is showing it.
    //
    // A photograph of a window proves that something was drawn; it does not
    // prove *which* panel was on the screen, and a capture whose panel had been
    // dismissed photographs perfectly well. So the window says what it is
    // showing, in a line a script can wait for, and the script fails when the
    // line does not come.
    let app = app.with_observer(|app| {
        let state = state_of(app);
        let Some(state) = state else { return };
        let already = STATE.lock().expect("the state lock").replace(state.clone());
        if already.as_deref() != Some(state.as_str()) {
            println!("state: {state}");
            use std::io::Write;
            let _ = std::io::stdout().flush();
        }
    });
    match app.run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("emuterra could not run here: {e}");
            eprintln!(
                "this machine's Wayland compositor cannot sustain a window \
                 (winit#4306); use X11 — see ci/gui-demo.sh"
            );
            ExitCode::FAILURE
        }
    }
}

/// What the window was showing the last time it said so.
///
/// A `Mutex` because the observer runs on the event loop's thread and the
/// comparison is about **not saying the same thing twice**: the state is
/// printed when it changes, so a script can wait for one line and a person
/// reading the log sees the sequence.
static STATE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// What the window is showing, as one word a script can wait for.
///
/// | The word | The window is showing |
/// |---|---|
/// | `host-key-unknown` | — |
/// | `host-key-changed` | — |
/// | `password` | — |
/// | `session` | a session is open |
/// | `connect-failed` | the connect ended, and the reason is on the status strip |
fn state_of(app: &emuterra_ui::app::TerminalApp) -> Option<String> {
    // The panel first: a panel is what the photographs are of, and a session
    // can be open **and** a panel on top of it.
    if app.modal_is_open() {
        return Some(
            match app.modal_title() {
                // The **host-key panels** are named through the **catalogue**, the
                // way the password panel is: a script that waits for
                // `state: host-key-changed` must follow the panel and not the
                // words the catalogue happens to be drawing them in — the
                // changed panel's title is the owner-preserved shout *HOST KEY
                // CHANGED — possible attack*, so the drawn words are not the
                // ones this example used to match, and never were in another
                // language. `tr!` is the translator the window itself drew the
                // title with, so a Serbian run answers too.
                title if title == emuterra_session::tr!("host-key.unknown-title") => {
                    "host-key-unknown"
                }
                title if title == emuterra_session::tr!("host-key.changed-title") => {
                    "host-key-changed"
                }
                title if title == emuterra_session::tr!("password-dialog.title") => "password",
                other => {
                    return Some(format!("panel: {other}"));
                }
            }
            .to_string(),
        );
    }
    // A session: the **fixture's** greeting is in the pane, and a pane with a
    // word in it is a session that really carried something.
    if let Some(pane) = app.active_index() {
        if app.pane_contains(pane, "fixture server") {
            return Some("session".to_string());
        }
    }
    // The connect failed: the status strip says why, and the reason is the
    // diagnosis a script needs.
    let note = app.note();
    if !note.is_empty() && note.contains(": ") {
        return Some("connect-failed".to_string());
    }
    None
}

/// A key with no modifier held.
///
/// The struct has four fields and this is the one way to spell "a plain key
/// press", so the example cannot be a second opinion about what a character
/// key is.
fn key(code: emuterra_termcore::KeyCode) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// The alias `--connect` asked for, or `None` when the flag is not there.
///
/// **A bad value is a message and not a default**: a flag that silently falls
/// back is a flag whose typo produces a screenshot of the wrong thing.
fn connect_alias(args: &[String]) -> Option<String> {
    let at = args.iter().position(|a| a == "--connect")?;
    let alias = args.get(at + 1).cloned().unwrap_or_default();
    if alias.is_empty() {
        eprintln!("--connect wants an alias; it was given nothing");
        std::process::exit(2);
    }
    Some(alias)
}

/// The store, the policy and the session cache — **one decision**, and the same
/// three the product's `main.rs` builds.
fn password_setup(
    settings: &emuterra_session::Settings,
    bridge: &emuterra_ui::prompt::PromptBridge,
) -> emuterra_ui::connect::PasswordSetup {
    let policy = if !settings.bool_or_default("ssh.save_passwords") {
        emuterra_core::password::PasswordPolicy::Never
    } else {
        match settings
            .get("ssh.password_policy")
            .and_then(|v| v.as_str())
            .map(str::trim)
        {
            Some("never") => emuterra_core::password::PasswordPolicy::Never,
            Some("ask") => emuterra_core::password::PasswordPolicy::Ask,
            _ => emuterra_core::password::PasswordPolicy::Always,
        }
    };
    let cache_idle = settings.num_or_default("ssh.password_cache_idle_s") as u64;
    let unlocker = std::sync::Arc::new(emuterra_ui::connect::BridgeUnlocker::new(bridge.clone()));
    let paths = emuterra_session::Paths::resolve();
    let selected = emuterra_core::password::selected_store(settings, &paths.vault_file(), unlocker);
    emuterra_ui::connect::PasswordSetup {
        store: selected.store,
        policy,
        cache: std::sync::Arc::new(emuterra_core::password::SessionCache::new(
            std::time::Duration::from_secs(cache_idle),
        )),
    }
}

/// The text `--type <text>` asked for, if the command line has it.
///
/// `None` when the flag is not there, and `Some("")` when it is there with no
/// text — an empty pane is a state, and a flag that was asked for and got
/// nothing is a different thing from a flag that was not asked for.
fn typed_text(args: &[String]) -> Option<String> {
    let i = args.iter().position(|a| a == "--type")?;
    Some(args.get(i + 1).cloned().unwrap_or_default())
}

/// The text `--type-file <path>` asked for, if the command line has it.
///
/// ## Why there is a second flag
///
/// Because the text a capture wants is a **corpus**, and a corpus line has
/// spaces in it — and `ci/win-gui-demo.sh` splits `EMUTERRA_WIN_ARGS` on
/// whitespace on purpose, so `"--type error: connection refused"` arrives as
/// **three** arguments and the text is the first word of it. The corpus is a
/// **file** in the repository, so the flag names the file and the example reads
/// it.
///
/// The file is read **on the machine the example runs on** — the Windows side,
/// for a Windows capture — so the path has to be one that side can open, which
/// is why `ci/win-gui-demo.sh` copies the file there before it launches the
/// binary.
///
/// A file that cannot be read is a **message and not an empty pane**: a capture
/// of a window with nothing in it looks exactly like a capture of a window
/// whose text did not arrive, and the second one is a picture of a lie.
fn typed_text_file(args: &[String]) -> Option<String> {
    let i = args.iter().position(|a| a == "--type-file")?;
    let path = args.get(i + 1).map(String::as_str).unwrap_or_default();
    if path.is_empty() {
        eprintln!("--type-file wants a path; it was given nothing");
        std::process::exit(2);
    }
    match std::fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(e) => {
            eprintln!("--type-file: cannot read {path}: {e}");
            std::process::exit(2)
        }
    }
}

/// Every session in the config at `path`, included files included.
///
/// **Empty rather than an error** when the file cannot be read: a window that
/// refuses to open because a config file is missing is worse than a window whose
/// session tree is empty. `scan_all` rather than the top-level blocks, because
/// `Include` pulls hosts in from other files and a tree missing them would be
/// misleading — the CLI learned this the hard way (see `cmd_show`).
fn known_aliases(path: &std::path::Path) -> Vec<String> {
    if !path.exists() {
        return Vec::new();
    }
    let dir = path.parent().unwrap_or(path).to_path_buf();
    let opts = emuterra_sshconf::ResolveOpts::new(dir);
    let cfg = emuterra_sshconf::IncludeLoader::parse(path).0;
    cfg.scan_all(&opts)
        .hosts
        .iter()
        .flat_map(|b: &emuterra_sshconf::HostBlock| b.patterns.iter())
        // The authoritative "is this a session" rule, from the parser itself, so
        // this list and `emt hosts` cannot disagree.
        .filter(|p| emuterra_sshconf::is_concrete_alias(p))
        .cloned()
        .collect()
}

/// The `ssh/config` the example reads: `--ssh-config <path>`, or `~/.ssh/config`.
///
/// The home directory comes from the `sshconf` crate's own lookup rather than
/// `HOME`, because **`HOME` does not exist on Windows** and reading it there is
/// a defect this repository has already had once.
fn ssh_config_path(args: &[String]) -> std::path::PathBuf {
    if let Some(at) = args.iter().position(|a| a == "--ssh-config") {
        if let Some(path) = args.get(at + 1) {
            if !path.is_empty() {
                return std::path::PathBuf::from(path);
            }
        }
        eprintln!("--ssh-config wants a path; it was given nothing");
        std::process::exit(2);
    }
    match emuterra_sshconf::home_dir() {
        Some(home) => home.join(".ssh").join("config"),
        None => std::path::PathBuf::from(".ssh/config"),
    }
}

/// The window size `--layout WxH` asks about, or `None` when the flag is not there.
///
/// ## Why the flag is parsed here and not in `TerminalApp`
///
/// It is a **reporting** switch for a CI script, and the application's command line is
/// `TerminalApp`'s business: a flag that only prints text and never starts a loop does
/// not belong in the type that owns the loop. The parse rejects a malformed size with a
/// message rather than a default, for the reason `main.rs`'s `parse_args` gives — a
/// script that silently clicked somewhere else is worse than one that says so.
fn layout_size(args: &[String]) -> Option<(u32, u32)> {
    let i = args.iter().position(|a| a == "--layout")?;
    let value = args.get(i + 1)?;
    let bad = || {
        eprintln!("--layout wants WxH in pixels (for example 800x600); `{value}` is not that");
        std::process::exit(2);
    };
    let Some((w, h)) = value.split_once('x') else {
        bad();
        unreachable!("`bad` exits, and a refusal that returned would be a silent default")
    };
    Some((
        w.parse::<u32>().unwrap_or_else(|_| bad()),
        h.parse::<u32>().unwrap_or_else(|_| bad()),
    ))
}

/// How many frames a measuring run draws, from `--frames N`, or the default.
///
/// 180 is the same number `--verify` has always used, and the two modes must not differ in a
/// way that makes a verify run and a measuring run incomparable.
fn verify_frames(args: &[String]) -> u32 {
    args.iter()
        .position(|a| a == "--frames")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(180)
}

/// How long a `--*-verify` proof waits for the window to stop moving, from `--settle-ms N`,
/// or [`emuterra_ui::app::PROOF_SETTLE_MS`].
///
/// ## Why the flag exists at all
///
/// `PROOF_SETTLE_MS` is a second, which is right for a machine with a GPU. A **software**
/// rasteriser — what `Xvfb` gives a machine without one, and `libvulkan_lvp` is 7.5 MB of
/// this window's 151 MB — needs longer for a shell to repaint a whole grid. That is not an
/// argument for a bigger constant: it is an argument for a **default**, and `ci/mouse-demo.sh`
/// passes this flag so the number is in the script's own command line where a reader can
/// see it.
fn settle_ms(args: &[String]) -> u64 {
    args.iter()
        .position(|a| a == "--settle-ms")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(emuterra_ui::app::PROOF_SETTLE_MS)
}

// -- `--show-dialog` ------------------------------------------------------------

/// The question id the fixture panel carries.
///
/// Any number would do; it is a named constant because a **literal** `1` in two
/// places is two places to change, and because the panel's id is what a result would
/// be delivered against.
const SHOW_DIALOG_ID: u64 = 1;

/// The RFC 5737 address reserved for documentation, so the panel cannot name a host
/// that exists.
const FIXTURE_HOST: &str = "192.0.2.10";

/// The port the fixture claims. Not 22, so the panel is about a `[host]:port` a
/// person's own `known_hosts` would hold in the bracketed form.
const FIXTURE_PORT: u16 = 2222;

/// The **demo state** `--demo-state` asked for, or `None` for the ordinary window.
///
/// They are applied by `TerminalApp` through its own functions once a pane and a
/// frame exist.
///
/// **A bad value is a message and not a default**, the same rule `--show-dialog`
/// has: a flag whose typo silently falls back produces a screenshot of the wrong
/// state.
fn demo_state(args: &[String]) -> Option<String> {
    let at = args.iter().position(|a| a == "--demo-state")?;
    let name = args.get(at + 1).cloned().unwrap_or_default();
    // The **one** list, in the library: the window answers these states, so
    // the list is the window's and not this example's.
    let names = emuterra_ui::app::TerminalApp::demo_state_names();
    if names.contains(&name.as_str()) {
        Some(name)
    } else {
        eprintln!("--demo-state: `{name}` is not one of {}", names.join(", "));
        std::process::exit(2)
    }
}

/// `--shot PATH`: where the gallery capture writes its frame, and after how many
/// frames.
///
/// A pair and not two independent flags, because a shot with no path is a run that
/// draws and says nothing, and a path with no countdown is a picture of the first
/// frame — before the shell's prompt or the panel's listing has arrived. The count
/// has a default, so `--shot out.ppm` alone is well defined.
fn shot_request(args: &[String]) -> Option<(std::path::PathBuf, u32)> {
    let at = args.iter().position(|a| a == "--shot")?;
    let path = match args.get(at + 1) {
        Some(path) if !path.starts_with("--") => std::path::PathBuf::from(path),
        _ => {
            eprintln!("--shot wants a path to write");
            std::process::exit(2)
        }
    };
    let frames = args
        .iter()
        .position(|a| a == "--shot-after")
        .and_then(|i| args.get(i + 1))
        .and_then(|n| n.parse::<u32>().ok())
        .unwrap_or(180);
    Some((path, frames))
}

/// The panel `--show-dialog` asked for, or `None` for the ordinary window.
///
/// **A bad value is a message and not a default.** `main.rs` has the same rule and
/// the same reason: an option that silently falls back is an option whose typo
/// produces a screenshot of the wrong thing.
fn show_dialog(args: &[String]) -> Option<emuterra_ui::prompt::PromptRequest> {
    let at = args.iter().position(|a| a == "--show-dialog")?;
    let which = args.get(at + 1)?;
    match which.as_str() {
        "host-key-unknown" => Some(unknown_request()),
        "host-key-changed" => Some(changed_request()),
        other => {
            eprintln!("--show-dialog: `host-key-unknown` or `host-key-changed`, not `{other}`");
            std::process::exit(2)
        }
    }
}

/// A key generated **here**, and the fingerprints computed from it.
///
/// The two key types are never named: `ed25519_key()` and `public_key().clone()`
/// carry the type by inference, and `HostKeyEntry` is the library's own entry so the
/// SHA256 form is the same one a real connect would show. A literal pasted here
/// would be a fingerprint no host has, printed by a program that also computes real
/// ones — which is exactly how a fake ends up believed.
fn a_generated_key() -> emuterra_sshcore::HostKeyEntry {
    let key = emuterra_sshcore::test_support::ed25519_key();
    emuterra_sshcore::HostKeyEntry::new(key.public_key().clone())
}

/// The design's unknown-host question, for the photograph.
fn unknown_request() -> emuterra_ui::prompt::PromptRequest {
    let offered = a_generated_key();
    emuterra_ui::prompt::PromptRequest::HostKeyUnknown {
        host: FIXTURE_HOST.to_string(),
        port: FIXTURE_PORT,
        algorithm: offered.algorithm.clone(),
        sha256: offered.fingerprint_sha256.clone(),
        md5: emuterra_core::known_hosts::fingerprint_md5(&offered),
        hex: emuterra_core::known_hosts::fingerprint_hex(&offered),
        bits: emuterra_core::known_hosts::key_bits(&offered),
        // `ask` is the policy a config gets when it says nothing, so the panel shows
        // the sentence that explains why the program is asking at all.
        strict: "ask".to_string(),
        can_store: true,
    }
}

/// The design's changed-key question, for the photograph.
///
/// Two **independently generated** keys, because a changed-key panel showing one key
/// twice would not be a changed key and the picture would be a lie in a way nothing
/// in it would reveal.
fn changed_request() -> emuterra_ui::prompt::PromptRequest {
    let offered = a_generated_key();
    let recorded = a_generated_key();
    emuterra_ui::prompt::PromptRequest::HostKeyChanged {
        host: FIXTURE_HOST.to_string(),
        port: FIXTURE_PORT,
        algorithm: offered.algorithm.clone(),
        new_sha256: offered.fingerprint_sha256.clone(),
        new_md5: emuterra_core::known_hosts::fingerprint_md5(&offered),
        new_hex: emuterra_core::known_hosts::fingerprint_hex(&offered),
        new_bits: emuterra_core::known_hosts::key_bits(&offered),
        old_sha256: recorded.fingerprint_sha256.clone(),
        old_md5: emuterra_core::known_hosts::fingerprint_md5(&recorded),
        old_hex: emuterra_core::known_hosts::fingerprint_hex(&recorded),
        old_bits: emuterra_core::known_hosts::key_bits(&recorded),
        file: "C:/Users/tester/.ssh/known_hosts".to_string(),
        line: 12,
        // `no` is the only policy that allows the button, so the photograph shows all
        // three answers — and the test beside it proves the button is not drawn when
        // the policy forbids it.
        connect_anyway_allowed: true,
        strict: "no".to_string(),
    }
}
