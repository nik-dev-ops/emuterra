//! The window's **crash-report panel**.
//!
//! `ask` + a report on disk -> the panel shows the file's text; `off` -> no
//! panel; a report that was shown is not shown again; *Save as draft…* writes
//! a file and sends nothing. Every fixture is a temporary directory.

use emuterra_ui::app::TerminalApp;

const REPORT: &str = "emt crash report\nversion: 0.1.0\npanic: boom at src/x.rs:1\nbacktrace:\n  0: frame_a\n  1: frame_b\n";

fn app(mode: &str) -> TerminalApp {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("telemetry.crash_reports", mode)
        .expect("the key is in the schema");
    TerminalApp::new(
        "emuterra",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the default bindings parse"),
        60,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_settings(&settings)
}

fn crashes() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("20261101-120000.txt");
    std::fs::write(&file, REPORT).unwrap();
    (dir, file)
}

#[test]
fn ask_shows_the_panel_with_the_text_of_the_file() {
    let (dir, _file) = crashes();
    let mut app = app("ask");
    assert!(app.offer_crash_report(dir.path()));
    assert!(app.crash_panel_is_open());
    let shown = app.crash_panel_text().expect("text");
    assert_eq!(shown, REPORT.trim_end());
}

#[test]
fn off_shows_no_panel_and_keeps_the_file() {
    let (dir, file) = crashes();
    let mut app = app("off");
    assert!(!app.offer_crash_report(dir.path()));
    assert!(!app.crash_panel_is_open());
    assert!(file.is_file());
    assert!(!dir.path().join("20261101-120000.seen").exists());
}

#[test]
fn a_seen_report_is_not_shown_again() {
    let (dir, file) = crashes();
    let mut first = app("ask");
    assert!(first.offer_crash_report(dir.path()));
    assert!(first.press_crash_button("crash-dismiss"));
    assert!(!first.crash_panel_is_open());
    let mut second = app("ask");
    assert!(!second.offer_crash_report(dir.path()), "shown once");
    assert!(file.is_file(), "the report is never deleted");
}

#[test]
fn save_as_draft_writes_a_file_beside_the_report() {
    let (dir, _file) = crashes();
    let mut app = app("ask");
    app.offer_crash_report(dir.path());
    assert!(app.press_crash_button("crash-draft"));
    let draft = std::fs::read_to_string(dir.path().join("20261101-120000.draft.txt")).unwrap();
    assert!(draft.contains("boom at src/x.rs:1"));
    assert!(draft.starts_with("Subject: Emuterra crash"));
    assert!(
        app.crash_panel_is_open(),
        "the panel stays for the next button"
    );
}

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The crash report's warning bar is **two sentences**. The
/// heading and the introduction were joined with a space and the heading had
/// no full stop, so the bar read "The last run crashed This report stays…".
#[test]
fn the_crash_report_bar_is_two_sentences() {
    use emuterra_ui::modal::ModalRow;
    let panel = emuterra_ui::crash_panel::CrashPanel {
        path: std::path::PathBuf::from("20261217-021400.txt"),
        text: "panic: demo fixture at src/main.rs:1".into(),
    };
    let modal = panel.modal();
    let Some(ModalRow::InfoBar { text, .. }) = modal
        .rows
        .iter()
        .find(|row| matches!(row, ModalRow::InfoBar { .. }))
    else {
        panic!("the panel has no warning bar: {:?}", modal.rows);
    };
    assert!(
        text.starts_with("The last run crashed. This report stays"),
        "the bar is not two sentences: {text}"
    );
    assert!(
        !text.contains("crashed This"),
        "the two sentences run together: {text}"
    );
}

/// A long backtrace is never cut. The report stands in a
/// read-only multi-line box (it wraps and scrolls) and, because the box can use
/// more room, the window is resizable.
#[test]
fn a_long_backtrace_is_a_scrollable_read_only_box_in_a_resizable_window() {
    use emuterra_ui::modal::ModalRow;
    let long = (0..60)
        .map(|n| format!("  {n}: some::very::long::module::path::function_{n} at /src/{n}.rs"))
        .collect::<Vec<_>>()
        .join("\n");
    let panel = emuterra_ui::crash_panel::CrashPanel {
        path: std::path::PathBuf::from("20261217-021400.txt"),
        text: format!("panic: boom\n{long}\n"),
    };
    let modal = panel.modal();
    let boxed = modal.rows.iter().find_map(|row| match row {
        ModalRow::Input { field, .. } => Some(field),
        _ => None,
    });
    let field = boxed.expect("the report is one box");
    assert!(field.is_read_only() && field.is_multiline());
    assert_eq!(
        emuterra_ui::crash_panel::CrashPanel::shown_text(&modal),
        format!("panic: boom\n{long}"),
        "the whole report is in the box"
    );
    assert!(
        modal.has_growing_row(),
        "a scrolling box makes the window resizable"
    );
}

/// The keyboard starts on the buttons, not in the read-only report box.
#[test]
fn the_crash_panel_starts_on_its_buttons() {
    let panel = emuterra_ui::crash_panel::CrashPanel {
        path: std::path::PathBuf::from("20261217-021400.txt"),
        text: "panic: boom".into(),
    };
    assert!(panel.modal().focused_button_key().is_some());
}
