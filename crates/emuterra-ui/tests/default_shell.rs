//! `terminal.default_shell` in the GUI.
//!
//! ## What this file is for
//!
//! The key has been in the schema since the beginning — "empty = $SHELL /
//! COMSPEC" — and **nothing read it**. The window's local tabs ran whatever
//! `Session::spawn_local` resolved, which is the environment's shell, and the
//! first tab of a window ran a *different* field from the tabs after it. A
//! person who set `terminal.default_shell = /usr/bin/fish` got a terminal that
//! ignored it, and no way to tell that the setting was ignored.
//!
//! ## The claims, and what proves each one
//!
//! | Claim | Test |
//! |---|---|
//! | the key names the program that runs | [`the_key_names_the_program_that_runs`] |
//! | an empty key means the platform's shell | [`an_empty_key_means_the_platforms_shell`] |
//! | a program this machine does not have is refused **and said so** | [`a_program_this_machine_does_not_have_falls_back_and_says_so`] |
//! | the refusal reaches the **status strip** | [`the_refusal_reaches_the_status_strip`] |
//! | the configured shell really runs, and its output reaches the grid | [`the_configured_shells_marker_reaches_the_grid`] |
//!
//! The last one is the only claim about the **product** rather than about a
//! function: it starts a real pty, runs the configured program, and reads the
//! grid. A resolution that answered the right question and started the wrong
//! program would pass the other four.

#[cfg(unix)]
use std::time::{Duration, Instant};

/// The marker the configured shell prints.
///
/// A **word of its own**, so it cannot be found by accident in the prompt, in
/// an error message or in the shell's own noise.
#[cfg(unix)]
const MARKER: &str = "EMUTERRA-DEFAULT-SHELL-MARKER";

/// How long the marker may take to arrive.
///
/// A **bound** and not a wait: the loop below returns the moment the marker is
/// on the grid, and this is what it gives up after. It is named, because a
/// bound written as a literal inside a loop is a bound nobody can find.
#[cfg(unix)]
const MARKER_BOUND: Duration = Duration::from_secs(10);

/// The settings a person would write `terminal.default_shell` into.
fn settings_with_shell(shell: &str) -> emuterra_session::Settings {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("terminal.default_shell", shell)
        .expect("`terminal.default_shell` is a string key in the schema");
    settings
}

/// The tab's shell selector keeps the configured plan as its default while
/// allowing a one-tab override.
#[test]
fn an_os_shell_override_does_not_replace_the_configured_default() {
    use emuterra_ui::session::{local_shell_choices, plan_for_local_shell_choice};

    let choices = local_shell_choices();
    assert_eq!(
        choices.first().and_then(|choice| choice.label_key),
        Some("local-shell.default")
    );
    #[cfg(windows)]
    for choice in choices.iter().skip(1) {
        assert!(matches!(
            choice.label_key,
            Some(
                "local-shell.cmd"
                    | "local-shell.powershell"
                    | "local-shell.pwsh"
                    | "local-shell.wsl"
            )
        ));
    }
    #[cfg(unix)]
    {
        let shells = std::fs::read_to_string("/etc/shells").expect("the system shell list exists");
        for choice in choices.iter().skip(1) {
            let path = choice
                .value
                .as_ref()
                .expect("non-default choices name a shell");
            assert!(
                shells.lines().any(|line| line.trim() == path),
                "{path:?} is not in /etc/shells"
            );
            assert!(choice.label.is_some(), "Unix choices show their shell path");
        }
    }
    let configured = emuterra_ui::session::ShellPlan {
        program: std::ffi::OsString::from("configured-shell"),
        args: vec![std::ffi::OsString::from("--configured")],
        env: Vec::new(),
        ..emuterra_ui::session::ShellPlan::default()
    };
    let picked = choices.iter().find(|choice| choice.value.is_some());
    if let Some(choice) = picked {
        let tab_plan = plan_for_local_shell_choice(choice, &configured).unwrap();
        assert_eq!(tab_plan.program, choice.value.clone().unwrap());
        assert_eq!(configured.program, "configured-shell");
        assert_eq!(configured.args, ["--configured"]);
    } else {
        panic!("the test system must expose at least one non-default shell");
    }
}

/// The whole visible grid as one string, one line per row.
#[cfg(unix)]
fn grid_text(s: &emuterra_ui::session::Session) -> String {
    let g = s.terminal().grid();
    let mut out = String::new();
    for r in 0..g.rows() {
        out.push_str(&g.row_text(r));
        out.push('\n');
    }
    out
}

/// The key names the program that runs.
///
/// The program is **one this machine has** — the test binary itself — because a
/// value that is not there is a different claim, and
/// [`a_program_this_machine_does_not_have_falls_back_and_says_so`] is the one
/// that is about it.
#[test]
fn the_key_names_the_program_that_runs() {
    let program = std::env::current_exe().expect("the test binary has a path");
    let settings = settings_with_shell(&program.to_string_lossy());
    let (shell, note) = emuterra_ui::session::resolve_local_shell(&settings);
    assert_eq!(
        shell.to_string_lossy(),
        program.to_string_lossy(),
        "the key names the program, and the program is the one that runs"
    );
    assert!(
        note.is_none(),
        "a program that exists is not a fault, so there is nothing to say: {note:?}"
    );
}

/// A **bare name** is looked for on `PATH`, the way a shell would.
///
/// `bash` is a program and `./bash` is a file in the working directory; a
/// resolution that treated the value as a path would refuse every bare name
/// and fall back to the platform's shell every time.
#[test]
fn a_bare_name_is_looked_for_on_the_path() {
    #[cfg(unix)]
    let name = "sh";
    #[cfg(windows)]
    let name = "cmd.exe";

    let settings = settings_with_shell(name);
    let (shell, note) = emuterra_ui::session::resolve_local_shell(&settings);
    assert_eq!(
        shell.to_string_lossy(),
        name,
        "a bare name that is on the PATH is used as it is written"
    );
    assert!(
        note.is_none(),
        "a program on the PATH is not a fault: {note:?}"
    );
}

/// An empty key means the platform's shell — the schema's own wording, "empty =
/// $SHELL / COMSPEC".
#[test]
fn an_empty_key_means_the_platforms_shell() {
    let settings = settings_with_shell("   ");
    let (shell, note) = emuterra_ui::session::resolve_local_shell(&settings);
    assert_eq!(
        shell,
        emuterra_ui::session::shell_from_environment(),
        "an empty key is the environment's shell, which is what the schema says"
    );
    assert!(
        note.is_none(),
        "the default is not a fault, so there is nothing to say: {note:?}"
    );
}

/// A program this machine does not have is refused, and the refusal **says
/// which value was refused** — a person who typed a path and got a different
/// shell needs to know which one.
#[test]
fn a_program_this_machine_does_not_have_falls_back_and_says_so() {
    let settings = settings_with_shell("/no/such/shell/on/this/machine");
    let (shell, note) = emuterra_ui::session::resolve_local_shell(&settings);
    assert_eq!(
        shell,
        emuterra_ui::session::shell_from_environment(),
        "a program that is not there falls back to the platform's shell"
    );
    let note = note.expect("a refused setting is a fault, and a fault is said");
    assert!(
        note.contains("/no/such/shell/on/this/machine"),
        "the sentence names the value that was refused: {note}"
    );
    assert!(
        note.contains("terminal.default_shell"),
        "the sentence names the key, so a reader knows where to look: {note}"
    );
}

/// The refusal reaches the **status strip**.
///
/// The status strip is where a person looks after the window opens, and a
/// fault that is not on it is a fault nobody is told about. The path is the
/// product's own: the sentence is composed by `opening_note` and handed to the
/// window, which is what `main.rs` and the `shell` example do.
#[test]
fn the_refusal_reaches_the_status_strip() {
    let settings = settings_with_shell("/no/such/shell/on/this/machine");
    let (_, note) = emuterra_ui::session::resolve_local_shell(&settings);
    let note = note.expect("a refused setting is a fault");

    let app = emuterra_ui::app::TerminalApp::new(
        "emuterra",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the default bindings parse"),
        60,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_note(emuterra_ui::app::opening_note(
        &[note.as_str()],
        None,
        None,
        &[],
    ));

    assert!(
        app.note().contains("/no/such/shell/on/this/machine"),
        "the status strip does not carry the fault: {:?}",
        app.note()
    );
}

/// The configured shell **really runs**, and what it printed reaches the grid.
///
/// This is the only test here that is about the product rather than about a
/// function: it starts a **real pty**, runs the configured program, and reads
/// the grid the program's output was parsed into. A resolution that answered
/// the right question and started the wrong program would pass every other
/// test in this file.
#[test]
fn the_configured_shells_marker_reaches_the_grid() {
    #[cfg(windows)]
    {
        // A Windows pty starts a program **with no arguments** — that is how
        // Windows Terminal starts `cmd.exe` — and a `.cmd` file needs
        // `cmd.exe /c`, which `Session::spawn` does not do. A marker script is
        // therefore a POSIX thing, and this claim is checked on the platform
        // that has one.
        eprintln!(
            "skipped: the marker script is a POSIX shell script, and a Windows pty \
             starts a program with no arguments"
        );
    }

    #[cfg(unix)]
    {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let script = dir.path().join("marker.sh");
        std::fs::write(&script, format!("#!/bin/sh\necho {MARKER}\n"))
            .expect("the marker script is written");
        make_executable(&script);

        let settings = settings_with_shell(&script.to_string_lossy());
        let (shell, note) = emuterra_ui::session::resolve_local_shell(&settings);
        assert!(
            note.is_none(),
            "the script exists, so there is nothing to say"
        );
        assert_eq!(
            shell.to_string_lossy(),
            script.to_string_lossy(),
            "the configured script is the program that runs"
        );

        let mut session = emuterra_ui::session::Session::spawn(shell, 80, 24)
            .expect("the configured shell starts under a pty");

        let deadline = Instant::now() + MARKER_BOUND;
        let mut text = String::new();
        while Instant::now() < deadline {
            let _ = session.pump();
            text = grid_text(&session);
            if text.contains(MARKER) {
                break;
            }
            // The pty master is **non-blocking**, so a pump that finds
            // nothing returns at once. This yields the timeslice rather than
            // sleeping: the answer arrives when the shell writes, and a fixed
            // sleep would be a wait for a moment nobody can name.
            std::thread::yield_now();
        }
        assert!(
            text.contains(MARKER),
            "the configured shell ran, but its marker never reached the grid: {text:?}"
        );
    }
}

/// The bundled test face, for the window the status strip belongs to.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// Make `path` runnable.
///
/// A shell script is run **because it has the bit**, not because it is named
/// `*.sh` — so the bit is what the test sets, and a machine whose `umask` took
/// it away would fail here rather than silently fall back.
#[cfg(unix)]
fn make_executable(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = std::fs::metadata(path)
        .expect("the marker script exists")
        .permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(path, permissions).expect("the mode is set");
}

// The claims, and what proves each one:
//
// | Claim | Test |
// |---|---|
// | `auto` starts bash with the init file | `auto_starts_bash_with_the_init_file` |
// | `off` starts the shell **exactly as before** | `off_starts_the_shell_as_before` |
// | a shell with no script is not injected | `an_unknown_shell_is_not_injected` |
// | a login shell still reads its profile | `a_login_shell_still_reads_its_profile` |
// | the real bash emits the `OSC 133` marks | `the_real_local_bash_emits_marks` |
// | **no file of the person is written** | `no_file_in_home_is_written` |
//
// Every test runs under a **temporary `HOME`**: the developer's own `~/.bashrc`
// is never read and never written, and no host is contacted.
// ---------------------------------------------------------------------------

/// The settings a person would write the shell integration into.
///
/// `integration` is `auto` or `off`, and `login` says whether the shell reads
/// its profile.
fn settings_with_integration(
    shell: &str,
    integration: &str,
    login: bool,
) -> emuterra_session::Settings {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("terminal.default_shell", shell)
        .expect("`terminal.default_shell` is a string key in the schema");
    settings
        .set("terminal.shell_integration", integration)
        .expect("`terminal.shell_integration` is an enum key in the schema");
    settings
        .set("terminal.shell_login", if login { "true" } else { "false" })
        .expect("`terminal.shell_login` is a bool key in the schema");
    settings
}

/// The paths of a **temporary** program directory.
///
/// The scripts are written beside the settings file, so a test that must not
/// touch the developer's own configuration needs paths of its own.
fn temporary_paths(dir: &std::path::Path) -> emuterra_session::Paths {
    emuterra_session::Paths {
        config: dir.join("config"),
        data: dir.join("data"),
        cache: dir.join("cache"),
        portable_base: None,
    }
}

/// The plan for a shell, with the scripts written where the plan points.
fn plan_for(
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::Paths,
) -> emuterra_ui::session::ShellPlan {
    emuterra_session::shell_integration::write_scripts(&paths.shell_integration_dir())
        .expect("the scripts are written");
    let (plan, note) = emuterra_ui::session::resolve_local_shell_plan(settings, paths);
    assert!(
        note.is_none(),
        "a shell that is there is not a fault, so there is nothing to say: {note:?}"
    );
    plan
}

/// The arguments of a plan, as text.
fn args_of(plan: &emuterra_ui::session::ShellPlan) -> Vec<String> {
    plan.args
        .iter()
        .map(|a| a.to_string_lossy().to_string())
        .collect()
}

/// `auto` starts bash with the **init file**.
///
/// The file is the one beside `settings.toml`, and it is the file that reads
/// the person's own `~/.bashrc` first — the integration is *added*, and the
/// person's shell is not replaced by it.
#[test]
fn auto_starts_bash_with_the_init_file() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let paths = temporary_paths(dir.path());
    let settings = settings_with_integration("bash", "auto", false);
    let plan = plan_for(&settings, &paths);

    let args = args_of(&plan);
    assert_eq!(
        args.len(),
        2,
        "bash is started with the init file and nothing else: {args:?}"
    );
    assert_eq!(
        args[0], "--rcfile",
        "the file is named the way bash names it"
    );
    assert!(
        args[1].ends_with("bash-init.sh"),
        "the file is the init file and not something else: {args:?}"
    );
    assert!(
        args[1].starts_with(paths.shell_integration_dir().to_string_lossy().as_ref()),
        "the file is beside the settings file and not somewhere else: {args:?}"
    );
}

/// `off` starts the shell **exactly as it was started before**.
///
/// The argument list is **empty** and the environment carries nothing: a
/// person who turns the integration off gets the shell they had, and not a
/// shell with half of the integration.
#[test]
fn off_starts_the_shell_as_before() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let paths = temporary_paths(dir.path());
    let settings = settings_with_integration("bash", "off", true);
    let plan = plan_for(&settings, &paths);

    assert!(
        plan.args.is_empty(),
        "the shell is started with no arguments at all: {:?}",
        args_of(&plan)
    );
    assert!(
        plan.env.is_empty(),
        "the shell is started with no environment of its own: {:?}",
        plan.env
    );
    assert_eq!(
        plan.program.to_string_lossy(),
        "bash",
        "the program is the same"
    );
}

/// A shell this program has **no script for**, and that this machine has.
///
/// The claim is *"a shell with no script is not injected"*, and it needs a
/// program that is **there**: a path that does not exist is a different claim
/// (the setting is refused and the platform's shell used instead), and a test
/// that mixed the two would pass for the wrong reason on a machine without
/// `/bin/sh`. Unix's `/bin/sh` is such a shell.
///
/// On Windows the command processor is **integrated** now — it is the shell of
/// every Windows machine, and the plan gives it the marks through its
/// `PROMPT` — so the program with no integration there is one that is not a
/// shell at all: the test binary itself.
fn a_shell_with_no_script() -> String {
    #[cfg(unix)]
    {
        "/bin/sh".to_string()
    }
    #[cfg(windows)]
    {
        std::env::current_exe()
            .expect("the test binary has a path")
            .to_string_lossy()
            .into_owned()
    }
}

/// A shell this program has **no script for** is started exactly as it was.
///
/// `sh` is a shell and it is not one of the three: a program that injected
/// something into every shell it could name would be a program that broke the
/// shells it does not understand.
#[test]
fn an_unknown_shell_is_not_injected() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let paths = temporary_paths(dir.path());
    let settings = settings_with_integration(&a_shell_with_no_script(), "auto", true);
    let plan = plan_for(&settings, &paths);

    assert!(
        plan.args.is_empty(),
        "a shell with no script is started with no arguments: {:?}",
        args_of(&plan)
    );
    assert!(
        plan.env.is_empty(),
        "a shell with no script is started with no environment: {:?}",
        plan.env
    );
}

/// A **login** shell still reads its profile.
///
/// The rule is `terminal.shell_login`, and the claim is about the **shell**,
/// not about a function: a real bash is started under a real pty, with a
/// profile of the test's own, and the profile's marker has to reach the
/// grid.
///
/// The file bash is started with is `bash-login.sh` and **not**
/// `bash-init.sh`, because bash **ignores `--rcfile` for a login shell** —
/// measured: `bash --rcfile <file> -l -i` read the profile and not the file.
/// The login file therefore reads the profile itself.
#[cfg(unix)]
#[test]
fn a_login_shell_still_reads_its_profile() {
    const MARKER: &str = "EMUTERRA-PROFILE-MARKER";

    let dir = tempfile::tempdir().expect("a temporary directory");
    let paths = temporary_paths(dir.path());
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).expect("the temporary HOME is made");
    std::fs::write(home.join(".bash_profile"), format!("PS1='{MARKER}> '\n"))
        .expect("the profile is written");

    let settings = settings_with_integration("bash", "auto", true);
    let mut plan = plan_for(&settings, &paths);
    assert!(
        args_of(&plan).iter().any(|a| a.ends_with("bash-login.sh")),
        "a login shell is started with the login file: {:?}",
        args_of(&plan)
    );

    // The child's `HOME` is the temporary one, so the profile of the test is
    // the profile that is read — and the developer's own is not.
    plan.env
        .push((std::ffi::OsString::from("HOME"), home.into_os_string()));
    plan.env.push((
        std::ffi::OsString::from("TERM"),
        std::ffi::OsString::from("xterm-256color"),
    ));

    let mut session = emuterra_ui::session::Session::spawn_with_plan(
        &plan,
        80,
        24,
        emuterra_termcore::TerminalConfig::default(),
    )
    .expect("the shell starts under a pty");

    crate::shell_ready::wait_for_shell_ready("the configured local bash shell", || {
        let _ = session.pump();
        grid_text(&session).contains("EMUTERRA-PROFILE-MARKER>")
    });

    let deadline = Instant::now() + MARKER_BOUND;
    let mut text = String::new();
    while Instant::now() < deadline {
        let _ = session.pump();
        text = grid_text(&session);
        if text.contains(MARKER) {
            break;
        }
        std::thread::yield_now();
    }
    assert!(
        text.contains(MARKER),
        "the login shell did not read its profile: {text:?}"
    );
}

/// The **real** local bash emits the `OSC 133` marks.
///
/// This is the only claim here that is about the **product**: a real pty, the
/// real bash, the real scripts — and the marks are read off the **grid**, the
/// way the terminal reads them, and not out of the bytes the shell wrote.
#[cfg(unix)]
#[test]
fn the_real_local_bash_emits_marks() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let paths = temporary_paths(dir.path());
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).expect("the temporary HOME is made");
    std::fs::write(home.join(".bashrc"), "PS1='EMUTERRA-MARKED> '\n")
        .expect("the rc file is written");

    let settings = settings_with_integration("bash", "auto", false);
    let mut plan = plan_for(&settings, &paths);
    plan.env
        .push((std::ffi::OsString::from("HOME"), home.into_os_string()));
    plan.env.push((
        std::ffi::OsString::from("TERM"),
        std::ffi::OsString::from("xterm-256color"),
    ));

    let mut session = emuterra_ui::session::Session::spawn_with_plan(
        &plan,
        80,
        24,
        emuterra_termcore::TerminalConfig::default(),
    )
    .expect("the shell starts under a pty");

    crate::shell_ready::wait_for_shell_ready("the configured local bash shell", || {
        let _ = session.pump();
        grid_text(&session).contains("EMUTERRA-MARKED>")
    });

    // The command is typed into the shell **after the prompt is drawn**: the
    // marks are what the shell says about it — the `C` before it runs and the
    // `D` with its status after — and a command typed before the prompt was
    // drawn is a command the terminal cannot place.
    //
    // The command **prints something**: the `C` belongs to the row the output
    // begins on and the `D` to the row of the next prompt, and a command with
    // no output at all puts both on the same row — which the mark reader
    // cannot order (a row carries its marks, not their order). That is a
    // known limit of the mark reader.
    let deadline = Instant::now() + MARKER_BOUND;
    session
        .write_input(b"echo hello\r")
        .expect("the command is typed into the shell");
    let mut commands: Vec<emuterra_termcore::Command> = Vec::new();
    while Instant::now() < deadline {
        let _ = session.pump();
        commands = session.terminal().grid().commands();
        if commands.iter().any(|c| c.exit.is_some()) {
            break;
        }
        std::thread::yield_now();
    }
    assert!(
        !commands.is_empty(),
        "the shell emitted no command at all: the marks never arrived"
    );
    // The **finished** command: the list is newest first, and the newest one
    // is the prompt that is waiting for the next command.
    let command = commands
        .iter()
        .find(|c| c.exit.is_some())
        .expect("the command that ran finished");
    assert_eq!(
        command.text.trim(),
        "echo hello",
        "the command the terminal knows about is the one that ran"
    );
    assert_eq!(
        command.exit,
        Some(0),
        "the command finished with the status it really had"
    );
}

/// **No file of the person's home is written**.
///
/// The integration is *injected*: the scripts are the program's own, beside
/// `settings.toml`, and the shell is started with them. The home directory is
/// compared **before and after** — the names and the bytes — because a file
/// that was written and then deleted would leave no trace in a name-only
/// comparison.
#[cfg(unix)]
#[test]
fn no_file_in_home_is_written() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let paths = temporary_paths(dir.path());
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).expect("the temporary HOME is made");
    std::fs::write(home.join(".bashrc"), "PS1='EMUTERRA-QUIET> '\n")
        .expect("the rc file is written");

    let before = home_snapshot(&home);

    let settings = settings_with_integration("bash", "auto", true);
    let mut plan = plan_for(&settings, &paths);
    plan.env.push((
        std::ffi::OsString::from("HOME"),
        home.clone().into_os_string(),
    ));
    plan.env.push((
        std::ffi::OsString::from("TERM"),
        std::ffi::OsString::from("xterm-256color"),
    ));

    let mut session = emuterra_ui::session::Session::spawn_with_plan(
        &plan,
        80,
        24,
        emuterra_termcore::TerminalConfig::default(),
    )
    .expect("the shell starts under a pty");

    let deadline = Instant::now() + MARKER_BOUND;
    while Instant::now() < deadline {
        let _ = session.pump();
        if session
            .terminal()
            .grid()
            .commands()
            .iter()
            .any(|c| c.exit.is_some())
        {
            break;
        }
        std::thread::yield_now();
    }

    let after = home_snapshot(&home);
    assert_eq!(
        before, after,
        "the shell wrote something into the home directory"
    );
}

/// Every file under `dir`, with its bytes: the home directory, as it is.
#[cfg(unix)]
fn home_snapshot(dir: &std::path::Path) -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path
                .strip_prefix(dir)
                .unwrap_or(&path)
                .to_string_lossy()
                .to_string();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(bytes) = std::fs::read(&path) {
                out.push((name, bytes));
            }
        }
    }
    out.sort();
    out
}

// ---------------------------------------------------------------------------
// The Windows shells.
//
// `cmd.exe` and PowerShell are the shells of a Windows machine, and they had
// **no integration at all**: the plan knew bash, zsh and fish, so a Windows
// pane had no prompt marks, no prompt jump list, no `F3` and no working
// directory. The plan now integrates the three:
//
// | Shell | How |
// |---|---|
// | PowerShell 5.1, PowerShell 7 | the shell runs a script of ours |
// | `cmd.exe` | the plan sets `PROMPT` |
//
// The claims, and what proves each one:
//
// | Claim | Test |
// |---|---|
// | the plan starts PowerShell with **our script** | `the_plan_starts_powershell_with_our_script` |
// | the plan gives `cmd.exe` a `PROMPT` **with the marks** | `the_plan_sets_the_cmd_prompt_with_the_marks` |
// | a real PowerShell **marks its prompt** | `the_real_local_powershell_marks_its_prompt` |
// | a real PowerShell **marks the command that ran** | `the_real_local_powershell_marks_the_command` |
// | a real `pwsh` marks its command too | `the_real_local_pwsh_marks_the_command` |
// | a real `cmd.exe` **marks its prompt** | `the_real_local_cmd_marks_its_prompt` |
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod windows_shells {
    use std::time::{Duration, Instant};

    /// How long the marks may take to arrive.
    ///
    /// A **bound** and not a wait: the loop returns the moment the marks are
    /// on the grid, and this is what it gives up after.
    const BOUND: Duration = Duration::from_secs(30);

    /// The whole visible grid as one string, one line per row.
    fn grid_text(s: &emuterra_ui::session::Session) -> String {
        let g = s.terminal().grid();
        let mut out = String::new();
        for r in 0..g.rows() {
            out.push_str(&g.row_text(r));
            out.push('\n');
        }
        out
    }

    /// Whether any row of the grid carries the **prompt** mark.
    ///
    /// The mark is on the **row**, the way the terminal reads it: a row that
    /// starts a prompt is a row the prompt jump list can land on.
    fn prompt_marked(s: &emuterra_ui::session::Session) -> bool {
        let g = s.terminal().grid();
        let rows = g.rows();
        if rows == 0 {
            return false;
        }
        let mut found = false;
        g.for_each_row_rev(0, usize::from(rows) - 1, |_, line| {
            if line.marks().prompt {
                found = true;
            }
        });
        found
    }

    /// The plan for a Windows shell, with the scripts written where the plan
    /// points.
    fn plan_for(shell: &str, paths: &emuterra_session::Paths) -> emuterra_ui::session::ShellPlan {
        let settings = super::settings_with_integration(shell, "auto", false);
        emuterra_session::shell_integration::write_scripts(&paths.shell_integration_dir())
            .expect("the scripts are written");
        let (plan, note) = emuterra_ui::session::resolve_local_shell_plan(&settings, paths);
        assert!(
            note.is_none(),
            "a shell that is there is not a fault, so there is nothing to say: {note:?}"
        );
        plan
    }

    /// Give a real shell test its own profile and temporary-file roots.
    ///
    /// These tests exercise the shell integration inside Emuterra's terminal,
    /// so `TERM=dumb` from the test runner would correctly disable the marks
    /// and an inherited PowerShell profile would make the result machine
    /// dependent. Keep the real shell, and give it the terminal and private
    /// paths the application provides.
    fn isolate_powershell_environment(
        plan: &mut emuterra_ui::session::ShellPlan,
        root: &std::path::Path,
    ) {
        let root = root.to_string_lossy();
        let drive = if root.as_bytes().get(1) == Some(&b':') {
            &root[..2]
        } else {
            ""
        };
        let home_path = &root[drive.len()..];
        let values = [
            ("HOME", root.as_ref()),
            ("USERPROFILE", root.as_ref()),
            ("HOMEDRIVE", drive),
            ("HOMEPATH", home_path),
            ("APPDATA", root.as_ref()),
            ("LOCALAPPDATA", root.as_ref()),
            ("TEMP", root.as_ref()),
            ("TMP", root.as_ref()),
            ("TERM", "xterm-256color"),
        ];
        for (key, value) in values {
            plan.env.retain(|(existing, _)| existing != key);
            plan.env.push((key.into(), value.into()));
        }
    }

    /// The arguments of a plan, as text.
    fn args_of(plan: &emuterra_ui::session::ShellPlan) -> Vec<String> {
        plan.args
            .iter()
            .map(|a| a.to_string_lossy().to_string())
            .collect()
    }

    /// The plan starts PowerShell with **our script**.
    ///
    /// The script is the program's own, beside `settings.toml`, and the shell
    /// **reads** it (`-Command ". <file>"`) — the person's own profile is
    /// read first, because PowerShell reads the profiles before it runs the
    /// command it was given.
    #[test]
    fn the_plan_starts_powershell_with_our_script() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let paths = super::temporary_paths(dir.path());
        let plan = plan_for("powershell.exe", &paths);

        let args = args_of(&plan);
        assert!(
            args.iter().any(|a| a == "-NoLogo"),
            "the shell is started without its banner: {args:?}"
        );
        assert!(
            args.iter().any(|a| a == "-NoExit"),
            "the shell stays alive after the script: {args:?}"
        );
        let command = args.last().expect("the command is the last argument");
        assert!(
            command.starts_with(". '"),
            "the script is read by the shell: {command}"
        );
        let script = paths.shell_integration_dir().join("powershell.ps1");
        assert!(
            script.is_file(),
            "the script is written beside the settings file: {}",
            script.display()
        );
        assert!(
            command.contains(&script.to_string_lossy().to_string()),
            "the script the shell reads is the one the plan wrote: {command}"
        );
    }

    /// The plan gives `cmd.exe` a `PROMPT` **with the marks**.
    ///
    /// `cmd.exe` has no prompt to hook: it prints the value of the variable,
    /// so the marks go into it — and the person's own prompt is kept.
    #[test]
    fn the_plan_sets_the_cmd_prompt_with_the_marks() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let paths = super::temporary_paths(dir.path());
        let plan = plan_for("cmd.exe", &paths);

        assert!(
            plan.args.is_empty(),
            "cmd.exe is started with no arguments: {:?}",
            args_of(&plan)
        );
        let prompt = plan
            .env
            .iter()
            .find(|(key, _)| key == "PROMPT")
            .map(|(_, value)| value.to_string_lossy().to_string())
            .expect("the plan sets PROMPT");
        assert!(
            prompt.contains("$E]133;A$E\\"),
            "the A mark is not in the prompt: {prompt}"
        );
        assert!(
            prompt.contains("$E]133;B$E\\"),
            "the B mark is not in the prompt: {prompt}"
        );
        assert!(
            prompt.contains("$E]7;file:///$P$E\\"),
            "the working directory is not in the prompt: {prompt}"
        );
    }

    /// A real PowerShell **marks its prompt**.
    #[test]
    fn the_real_local_powershell_marks_its_prompt() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let paths = super::temporary_paths(dir.path());
        let mut plan = plan_for("powershell.exe", &paths);
        isolate_powershell_environment(&mut plan, dir.path());

        let mut session = emuterra_ui::session::Session::spawn_with_plan(
            &plan,
            80,
            24,
            emuterra_termcore::TerminalConfig::default(),
        )
        .expect("the shell starts under a pty");

        let deadline = Instant::now() + BOUND;
        while Instant::now() < deadline {
            let _ = session.pump();
            if prompt_marked(&session) {
                break;
            }
            std::thread::yield_now();
        }
        assert!(
            prompt_marked(&session),
            "the PowerShell prompt was not marked: {:?}",
            grid_text(&session)
        );
    }

    /// A real PowerShell **marks the command that ran**.
    ///
    /// The command is typed **after** the prompt is drawn: the marks are
    /// what the shell says about it, and a command typed before the prompt
    /// was drawn is a command the terminal cannot place.
    #[test]
    fn the_real_local_powershell_marks_the_command() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let paths = super::temporary_paths(dir.path());
        let mut plan = plan_for("powershell.exe", &paths);
        isolate_powershell_environment(&mut plan, dir.path());

        let mut session = emuterra_ui::session::Session::spawn_with_plan(
            &plan,
            80,
            24,
            emuterra_termcore::TerminalConfig::default(),
        )
        .expect("the shell starts under a pty");

        let deadline = Instant::now() + BOUND;
        while Instant::now() < deadline {
            let _ = session.pump();
            if prompt_marked(&session) {
                break;
            }
            std::thread::yield_now();
        }
        assert!(
            prompt_marked(&session),
            "the PowerShell prompt was not marked: {:?}",
            grid_text(&session)
        );

        session
            .write_input(b"echo hello\r")
            .expect("the command is typed into the shell");
        let deadline = Instant::now() + BOUND;
        let mut commands: Vec<emuterra_termcore::Command> = Vec::new();
        while Instant::now() < deadline {
            let _ = session.pump();
            commands = session.terminal().grid().commands();
            if commands.iter().any(|c| c.exit.is_some()) {
                break;
            }
            std::thread::yield_now();
        }
        let command = commands
            .iter()
            .find(|c| c.exit.is_some())
            .unwrap_or_else(|| {
                panic!(
                    "the command that ran was not marked: {:?}",
                    grid_text(&session)
                )
            });
        assert_eq!(
            command.text.trim(),
            "echo hello",
            "the command the terminal knows about is the one that ran"
        );
        assert_eq!(
            command.exit,
            Some(0),
            "the command finished with the status it really had"
        );
    }

    /// The absolute path of `program`, as the shell would find it.
    ///
    /// `where.exe` searches the `PATH` with the rules of `PATHEXT`, and its
    /// **first** line is the program that would be run.
    fn find_on_path(program: &str) -> Option<std::path::PathBuf> {
        let out = std::process::Command::new("where.exe")
            .arg(program)
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(std::path::PathBuf::from)
            .find(|p| p.is_file())
    }

    /// A real `pwsh` marks its command too.
    ///
    /// A program that is **not** on this machine is reported as skipped and
    /// not as a failure: `pwsh` is not on every Windows machine, and its
    /// absence is not a broken integration.
    #[test]
    fn the_real_local_pwsh_marks_the_command() {
        let Some(program) = find_on_path("pwsh") else {
            println!("[skipped] pwsh is not on this machine; its scenario did not run");
            return;
        };
        let dir = tempfile::tempdir().expect("a temporary directory");
        let paths = super::temporary_paths(dir.path());
        let plan = plan_for(&program.to_string_lossy(), &paths);

        let mut session = emuterra_ui::session::Session::spawn_with_plan(
            &plan,
            80,
            24,
            emuterra_termcore::TerminalConfig::default(),
        )
        .expect("the shell starts under a pty");

        let deadline = Instant::now() + BOUND;
        while Instant::now() < deadline {
            let _ = session.pump();
            if prompt_marked(&session) {
                break;
            }
            std::thread::yield_now();
        }
        assert!(
            prompt_marked(&session),
            "the pwsh prompt was not marked: {:?}",
            grid_text(&session)
        );

        session
            .write_input(b"echo hello\r")
            .expect("the command is typed into the shell");
        let deadline = Instant::now() + BOUND;
        let mut commands: Vec<emuterra_termcore::Command> = Vec::new();
        while Instant::now() < deadline {
            let _ = session.pump();
            commands = session.terminal().grid().commands();
            if commands.iter().any(|c| c.exit.is_some()) {
                break;
            }
            std::thread::yield_now();
        }
        let command = commands
            .iter()
            .find(|c| c.exit.is_some())
            .unwrap_or_else(|| {
                panic!(
                    "the command that ran was not marked: {:?}",
                    grid_text(&session)
                )
            });
        assert_eq!(
            command.text.trim(),
            "echo hello",
            "the command the terminal knows about is the one that ran"
        );
        assert_eq!(
            command.exit,
            Some(0),
            "the command finished with the status it really had"
        );
    }

    /// A real `cmd.exe` **marks its prompt**.
    ///
    /// `cmd.exe` has no hook that runs before a command, so the command
    /// marks are not there — but the prompt is marked, and that is what the
    /// prompt jump list and `F3` need.
    #[test]
    fn the_real_local_cmd_marks_its_prompt() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let paths = super::temporary_paths(dir.path());
        let plan = plan_for("cmd.exe", &paths);

        let mut session = emuterra_ui::session::Session::spawn_with_plan(
            &plan,
            80,
            24,
            emuterra_termcore::TerminalConfig::default(),
        )
        .expect("the shell starts under a pty");

        let deadline = Instant::now() + BOUND;
        while Instant::now() < deadline {
            let _ = session.pump();
            if prompt_marked(&session) {
                break;
            }
            std::thread::yield_now();
        }
        assert!(
            prompt_marked(&session),
            "the cmd.exe prompt was not marked: {:?}",
            grid_text(&session)
        );
    }

    /// A **native** command reports **its own** status.
    ///
    /// The status is the one the program left behind, and not the one of an
    /// older command: a shell that reports the status of the wrong command
    /// is worse than a shell that reports none.
    #[test]
    fn the_real_local_powershell_reports_the_status_of_the_command() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let paths = super::temporary_paths(dir.path());
        let mut plan = plan_for("powershell.exe", &paths);
        isolate_powershell_environment(&mut plan, dir.path());

        let mut session = emuterra_ui::session::Session::spawn_with_plan(
            &plan,
            80,
            24,
            emuterra_termcore::TerminalConfig::default(),
        )
        .expect("the shell starts under a pty");

        let deadline = Instant::now() + BOUND;
        while Instant::now() < deadline {
            let _ = session.pump();
            if prompt_marked(&session) {
                break;
            }
            std::thread::yield_now();
        }
        assert!(
            prompt_marked(&session),
            "the PowerShell prompt was not marked: {:?}",
            grid_text(&session)
        );

        session
            .write_input(b"cmd /c exit 3\r")
            .expect("the command is typed into the shell");
        let deadline = Instant::now() + BOUND;
        let mut commands: Vec<emuterra_termcore::Command> = Vec::new();
        while Instant::now() < deadline {
            let _ = session.pump();
            commands = session.terminal().grid().commands();
            if commands.iter().any(|c| c.exit.is_some()) {
                break;
            }
            std::thread::yield_now();
        }
        let command = commands
            .iter()
            .find(|c| c.exit.is_some())
            .unwrap_or_else(|| {
                panic!(
                    "the command that ran was not marked: {:?}",
                    grid_text(&session)
                )
            });
        assert_eq!(
            command.text.trim(),
            "cmd /c exit 3",
            "the command the terminal knows about is the one that ran"
        );
        assert_eq!(
            command.exit,
            Some(3),
            "the command finished with the status it really had"
        );
    }
}
