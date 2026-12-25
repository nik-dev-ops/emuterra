//! Every **local** pane of a window runs the **whole** shell plan.
//!
//! ## What this file is for
//!
//! The shell integration is not a program: it is the **arguments** and the
//! **environment** the local shell is started with (`--rcfile`, `ZDOTDIR`,
//! `--init-command`). The window's **first** pane was started with the whole
//! plan, and every pane **after** it — the `+` tab, a split, a restored layout
//! — was started with the **program alone**, so the prompt marks (OSC 133), the
//! prompt jump list and `F3` were blind in every pane but the first.
//!
//! The defect is invisible in a screenshot of one pane and in the first pane's
//! own behaviour, so the claim is made about the **second** pane: the program
//! it runs, the arguments it was given and the environment it was given.
//!
//! ## How the claim is observed
//!
//! The plan the window is given is a **recording** one: the plan starts the
//! **test binary itself** with one extra argument, and the test the recorder
//! runs writes down **its own arguments** and **one environment variable** into
//! a file. The pane the person opened is then asked for the file, and the
//! file's content is the pane's own answer: the arguments and the environment
//! arrived, or the pane ran the program alone.
//!
//! The recorder is the test binary and not a shell, because a shell would need
//! a command line with quotes in it, and a quoted command line is a different
//! argument on every platform (and `cmd.exe` does not read one the way the C
//! runtime writes it).
//!
//! A pane started with the program alone writes **nothing**: the recorder's
//! argument is what is being claimed, and there is no argument.
//!
//! ## Why the pane is **pumped**
//!
//! A child under a ConPTY asks where the cursor is (`ESC [ 6 n`) and **waits**
//! for the answer before it runs anything, so a test that never reads the pane
//! sees a child that never starts. The window's own frame answers the question
//! ([`emuterra_ui::session::Session::pump`]); the test pumps the new pane the
//! same way.

use std::time::{Duration, Instant};

/// The word the recorder writes, so the file cannot be confused with anything
/// else the test wrote.
const MARKER: &str = "EMUTERRA-PANE-PLAN-RECORDED";

/// The environment variable that carries the **file** to write into.
const FILE_VAR: &str = "EMUTERRA_PANE_PLAN_FILE";

/// The environment variable that carries the **word**.
const VALUE_VAR: &str = "EMUTERRA_PANE_PLAN_VALUE";

/// The **argument** the recorder is started with, and looks for in its own
/// arguments.
///
/// A **word of its own**, so it cannot be found by accident.
const ARG_MARKER: &str = "emuterra-pane-plan-argument";

/// How long the recorder may take to write its file.
///
/// A **bound** and not a wait: the loop returns the moment the file is there,
/// and this is what it gives up after. The pane starts a **process**, and a
/// process takes a moment.
const RECORD_BOUND: Duration = Duration::from_secs(30);

/// The plan a window is given: a program that writes down what it was given.
///
/// The **arguments** carry the recorder's own name and the marker, and the
/// **environment** carries the file and the word: both halves of the
/// integration have to arrive, so both are in the claim.
fn a_recording_plan(file: &std::path::Path) -> emuterra_ui::session::ShellPlan {
    emuterra_ui::session::ShellPlan {
        program: std::ffi::OsString::from(
            std::env::current_exe().expect("the test binary has a path"),
        ),
        args: vec![
            std::ffi::OsString::from("--exact"),
            std::ffi::OsString::from(
                "shell_integration_panes::the_recorder_writes_down_what_it_was_given",
            ),
            std::ffi::OsString::from(ARG_MARKER),
        ],
        env: vec![
            (
                std::ffi::OsString::from(FILE_VAR),
                file.as_os_str().to_os_string(),
            ),
            (
                std::ffi::OsString::from(VALUE_VAR),
                std::ffi::OsString::from(MARKER),
            ),
        ],
        ..emuterra_ui::session::ShellPlan::default()
    }
}

/// The recorder: the test the program starts.
///
/// It writes **its own arguments** and the **word** into the file the
/// environment names, and it does nothing at all when the environment names no
/// file — which is the case when the test suite runs it as an ordinary test.
#[test]
fn the_recorder_writes_down_what_it_was_given() {
    let Ok(file) = std::env::var(FILE_VAR) else {
        // Not a recorder run: the test suite runs this test as any other.
        return;
    };
    let args = std::env::args().collect::<Vec<String>>().join(" ");
    let value = std::env::var(VALUE_VAR).unwrap_or_default();
    let text = format!("{args}\n{value}\n");
    if let Err(e) = std::fs::write(&file, text) {
        panic!("the recorder could not write {file}: {e}");
    }
}

/// An application with one local pane and the given plan.
///
/// The pane the window starts with is a **real** local shell, because the claim
/// is about the panes **after** it.
fn an_app_with(plan: emuterra_ui::session::ShellPlan) -> emuterra_ui::TerminalApp {
    let settings = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_ui::TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_local_shell_plan(plan)
}

/// Pumps the active pane until the recorder's file is there.
///
/// The pane is pumped because a child under a ConPTY waits for the answer to
/// its cursor question before it does anything, and the answer comes from the
/// read ([`emuterra_ui::session::Session::pump`]).
fn wait_for_the_record(
    app: &mut emuterra_ui::TerminalApp,
    file: &std::path::Path,
) -> Option<String> {
    let deadline = Instant::now() + RECORD_BOUND;
    loop {
        if let Ok(text) = std::fs::read_to_string(file) {
            if text.contains(MARKER) {
                return Some(text);
            }
        }
        if let Some(session) = app.active_session_mut() {
            let _ = session.pump();
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A **split** opens a pane that runs the whole plan.
///
/// The pane is the second one: the first is the window's own, and the claim is
/// about the panes after it.
#[test]
fn a_split_pane_runs_the_whole_plan() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let file = dir.path().join("split.txt");
    let mut app = an_app_with(a_recording_plan(&file));

    assert!(
        app.split_pane(emuterra_ui::split::SplitAxis::Vertical),
        "the split happened"
    );
    assert_eq!(app.pane_count(), 2, "and it opened a second pane");

    let text = wait_for_the_record(&mut app, &file).unwrap_or_else(|| {
        panic!(
            "the new pane did not write the file: the arguments and the environment \
             of the plan did not arrive ({})",
            file.display()
        )
    });
    assert!(
        text.contains(ARG_MARKER),
        "the pane was given the arguments of the plan: {text:?}"
    );
    assert!(
        text.contains(MARKER),
        "and the environment of the plan: {text:?}"
    );
}

/// The `+` button opens a tab that runs the whole plan.
#[test]
fn a_new_tab_runs_the_whole_plan() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let file = dir.path().join("tab.txt");
    let mut app = an_app_with(a_recording_plan(&file));

    assert!(app.open_local_tab(), "the tab opened");

    let text = wait_for_the_record(&mut app, &file).unwrap_or_else(|| {
        panic!(
            "the new tab did not write the file: the arguments and the environment \
             of the plan did not arrive ({})",
            file.display()
        )
    });
    assert!(
        text.contains(ARG_MARKER),
        "the tab was given the arguments of the plan: {text:?}"
    );
    assert!(
        text.contains(MARKER),
        "and the environment of the plan: {text:?}"
    );
}

/// The plan is **one** fact: the window's own field says what every local pane
/// runs, and it says the whole of it.
///
/// A window that kept the program and the plan in two fields could answer with
/// the program in one pane and the plan in another; the field is the claim.
#[test]
fn the_window_keeps_the_whole_plan() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let file = dir.path().join("field.txt");
    let plan = a_recording_plan(&file);
    let app = an_app_with(plan.clone());

    assert_eq!(
        app.local_shell_plan.program, plan.program,
        "the window keeps the program"
    );
    assert_eq!(
        app.local_shell_plan.args, plan.args,
        "and the arguments of the integration"
    );
    assert_eq!(
        app.local_shell_plan.env, plan.env,
        "and the environment of the integration"
    );
}
