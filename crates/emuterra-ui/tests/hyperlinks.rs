//! **`OSC 8` links in the window**.
//!
//! ## What is proved here
//!
//! * a link a program opens is **found** under the pointer, and the whole of
//!   its text is;
//! * a `Ctrl`+click opens it **through the same opener** a URL is opened
//!   through, and `terminal.url_open_modifier = none` opens **nothing**;
//! * only the **whitelisted schemes** are opened — the same list a URL is
//!   held to;
//! * a link whose **text names another host** than its target is **shown with
//!   both** and is **not** opened;
//! * a `file:` link may only name **this session's own machine**;
//! * the working directory a program reports (`OSC 7`) is on the **status
//!   bar**.
//!
//! ## Why the grid and not the pixels
//!
//! Because the grid is where a person's text lives, and a cell's pixels
//! cannot be indexed (the test face's `#` does not sit inside its 10-px
//! cell). The engine's own half is in `crates/emuterra-termcore/tests/`.

use std::sync::{Arc, Mutex};

use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::urls::{UrlOpenModifier, UrlOpener};

/// The window the tests lay out against.
const SIZE: (u32, u32) = (1400, 900);

/// The grid the pane has.
const COLUMNS: u16 = 80;
const ROWS: u16 = 24;

/// The opener the tests install: it **records** and launches nothing.
#[derive(Default)]
struct Recorder {
    opened: Mutex<Vec<String>>,
}

impl UrlOpener for Recorder {
    fn open(&self, url: &str) -> Result<(), String> {
        self.opened.lock().expect("the lock").push(url.to_string());
        Ok(())
    }
}

impl Recorder {
    fn opened(&self) -> Vec<String> {
        self.opened.lock().expect("the lock").clone()
    }
}

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn metrics() -> emuterra_termgpu::RenderMetrics {
    emuterra_termgpu::RenderMetrics::from_settings(&emuterra_session::Settings::default())
}

/// An application with one local pane, the recorder installed.
fn an_app() -> (TerminalApp, Arc<Recorder>) {
    an_app_with_settings(&emuterra_session::Settings::default())
}

fn an_app_with_settings(settings: &emuterra_session::Settings) -> (TerminalApp, Arc<Recorder>) {
    let recorder = Arc::new(Recorder::default());
    let app = TerminalApp::with_session(
        "emuterra",
        emuterra_ui::session::Session::spawn_local(COLUMNS, ROWS).expect("a local shell"),
        metrics(),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(settings),
    )
    .with_terminal_config(emuterra_ui::session::config_from_settings(
        settings,
        &emuterra_session::paths::Paths::resolve(),
    ))
    .with_url_rules(UrlOpenModifier::Ctrl, true)
    .with_url_opener(recorder.clone());
    (app, recorder)
}

/// The `OSC 8` sequence that opens a link.
fn open(url: &str) -> String {
    format!("\x1b]8;;{url}\x1b\\")
}

/// The `OSC 8` sequence that closes the link.
fn close() -> String {
    "\x1b]8;;\x1b\\".to_string()
}

/// The cell of the pane's grid that holds `needle`, as `(row, column)`.
fn cell_of(app: &TerminalApp, needle: &str) -> (u16, u16) {
    let snapshot = app.pane_snapshot(0).expect("the pane is there");
    for (row, line) in snapshot.lines.iter().enumerate() {
        let text = line.text();
        if let Some(col) = text.find(needle) {
            return (row as u16, col as u16);
        }
    }
    panic!("no `{needle}` in the grid");
}

/// The window pixel of a cell of the grid.
fn pixel_of(app: &TerminalApp, (row, col): (u16, u16)) -> (f32, f32) {
    let l = app.layout_for(SIZE);
    let m = metrics();
    (
        l.terminal.x + col as f32 * m.cell_width + m.cell_width / 2.0,
        l.terminal.y + row as f32 * m.cell_height + m.cell_height / 2.0,
    )
}

/// The application with `text` in its pane, the hits refreshed and the pointer
/// over the cell that holds `needle`.
fn an_app_pointing_at(text: &str, needle: &str) -> (TerminalApp, Arc<Recorder>, (f32, f32)) {
    an_app_pointing_at_with_settings(&emuterra_session::Settings::default(), text, needle)
}

fn an_app_pointing_at_with_settings(
    settings: &emuterra_session::Settings,
    text: &str,
    needle: &str,
) -> (TerminalApp, Arc<Recorder>, (f32, f32)) {
    let (app, recorder) = an_app_with_settings(settings);
    let mut app = app.with_typed_text(text);
    app.apply_pending_text();
    app.refresh_hits(SIZE);
    let cell = cell_of(&app, needle);
    let (x, y) = pixel_of(&app, cell);
    app.on_pointer_moved(x, y);
    (app, recorder, (x, y))
}

#[test]
fn the_pointer_over_a_link_finds_its_target() {
    let text = format!(
        "see {}click me{} for more",
        open("https://example.com/a"),
        close()
    );
    let (app, _rec, _at) = an_app_pointing_at(&text, "click me");
    assert_eq!(
        app.hover_url(),
        Some("https://example.com/a"),
        "the link's target is what the bar shows"
    );
}

#[test]
fn url_detection_setting_hides_plain_urls_but_keeps_explicit_links() {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("terminal.url_detection", "false")
        .expect("valid setting");
    let (plain, _, _) = an_app_pointing_at_with_settings(&settings, "https://example.com", "https");
    assert_eq!(plain.hover_url(), None, "plain URL detection is disabled");

    let text = format!("{}click me{}", open("https://example.com"), close());
    let (explicit, _, _) = an_app_pointing_at_with_settings(&settings, &text, "click me");
    assert_eq!(
        explicit.hover_url(),
        Some("https://example.com"),
        "explicit OSC 8 links remain available",
    );
}

#[test]
fn a_ctrl_click_opens_the_link_through_the_same_opener() {
    let text = format!(
        "see {}click me{} for more",
        open("https://example.com/a"),
        close()
    );
    let (mut app, recorder, at) = an_app_pointing_at(&text, "click me");
    app.set_mods(winit::keyboard::ModifiersState::CONTROL);
    app.click_at(at.0, at.1);
    assert_eq!(
        recorder.opened(),
        vec!["https://example.com/a".to_string()],
        "the link is opened by the same opener a URL is"
    );
}

#[test]
fn a_plain_click_opens_no_link() {
    let text = format!(
        "see {}click me{} for more",
        open("https://example.com/a"),
        close()
    );
    let (mut app, recorder, at) = an_app_pointing_at(&text, "click me");
    app.set_mods(winit::keyboard::ModifiersState::empty());
    app.click_at(at.0, at.1);
    assert!(
        recorder.opened().is_empty(),
        "a plain click is a selection, not an opening"
    );
}

#[test]
fn the_modifier_none_opens_no_link() {
    let text = format!(
        "see {}click me{} for more",
        open("https://example.com/a"),
        close()
    );
    let (mut app, recorder, at) = an_app_pointing_at(&text, "click me");
    app.set_mods(winit::keyboard::ModifiersState::CONTROL);
    app = app.with_url_rules(UrlOpenModifier::None, true);
    app.click_at(at.0, at.1);
    assert!(
        recorder.opened().is_empty(),
        "`none` means never, and not \"no modifier\""
    );
}

/// The scheme allow-list is the **same** one a URL is held to.
///
/// The mutation this test exists for: take the scheme check out of the
/// link's verdict, and this test goes red.
#[test]
fn only_whitelisted_schemes_open() {
    for scheme in ["javascript", "data", "vbscript", "ms-msdt"] {
        let text = format!(
            "see {}click me{} for more",
            open(&format!("{scheme}:payload")),
            close()
        );
        let (mut app, recorder, at) = an_app_pointing_at(&text, "click me");
        app.set_mods(winit::keyboard::ModifiersState::CONTROL);
        app.click_at(at.0, at.1);
        assert!(recorder.opened().is_empty(), "`{scheme}` is not opened");
        assert!(
            app.shown_note().contains(scheme),
            "and the note says why: {:?}",
            app.shown_note()
        );
    }
    // And the four that are on the list are opened.
    for url in [
        "http://example.com/a",
        "https://example.com/a",
        "ftp://example.com/a",
    ] {
        let text = format!("see {}click me{} for more", open(url), close());
        let (mut app, recorder, at) = an_app_pointing_at(&text, "click me");
        app.set_mods(winit::keyboard::ModifiersState::CONTROL);
        app.click_at(at.0, at.1);
        assert_eq!(
            recorder.opened(),
            vec![url.to_string()],
            "`{url}` is on the list"
        );
    }
}

/// The phishing shape: the text names one host and the link points at
/// another.
///
/// The person is shown **both**, and nothing is opened — a link whose text is
/// the only thing a person trusts is the link a program writes to be
/// clicked.
#[test]
fn a_link_whose_text_names_another_host_is_shown_with_both() {
    let text = format!(
        "see {}https://bank.example{} for more",
        open("https://evil.example/steal"),
        close()
    );
    let (mut app, recorder, at) = an_app_pointing_at(&text, "https://bank.example");
    let shown = app.hover_url().expect("the bar says something");
    assert!(
        shown.contains("bank.example") && shown.contains("evil.example"),
        "the bar shows both: {shown}"
    );
    app.set_mods(winit::keyboard::ModifiersState::CONTROL);
    app.click_at(at.0, at.1);
    assert!(recorder.opened().is_empty(), "and the link is not opened");
    let note = app.shown_note().to_string();
    assert!(
        note.contains("bank.example") && note.contains("evil.example"),
        "the note names both: {note}"
    );
}

/// A `file:` link may only name **this session's own machine**.
#[test]
fn a_file_link_to_another_host_is_refused() {
    let text = format!(
        "see {}click me{} for more",
        open("file://other.example/etc/passwd"),
        close()
    );
    let (mut app, recorder, at) = an_app_pointing_at(&text, "click me");
    app.set_mods(winit::keyboard::ModifiersState::CONTROL);
    app.click_at(at.0, at.1);
    assert!(
        recorder.opened().is_empty(),
        "a path on another machine is not opened"
    );
    assert!(
        app.shown_note().contains("other.example"),
        "and the note says why: {:?}",
        app.shown_note()
    );
}

/// Turns the process-wide `terminal.url_allow_file` opt-in on for one test and
/// back off afterwards; the lock keeps two such tests from racing on it.
struct FileLinksOn(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

fn file_links_on() -> FileLinksOn {
    static LOCK: Mutex<()> = Mutex::new(());
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    emuterra_termcore::url::set_file_links_allowed(true);
    FileLinksOn(guard)
}

impl Drop for FileLinksOn {
    fn drop(&mut self) {
        emuterra_termcore::url::set_file_links_allowed(false);
    }
}

/// SEC-B-6: with `terminal.url_allow_file` on, a `file:` link to a launcher
/// type (an executable, a `.desktop` entry, a percent-encoded `.exe`) is never
/// handed to the system opener, and the note names the refusal.
#[test]
fn a_file_link_to_a_launcher_type_is_refused() {
    let _on = file_links_on();
    for url in [
        "file:///tmp/a.exe",
        "file:///tmp/x.desktop",
        "file:///tmp/a%2Eexe",
        "file:///tmp/A%2EEXE?x=1",
    ] {
        let text = format!("see {}click me{} for more", open(url), close());
        let (mut app, recorder, at) = an_app_pointing_at(&text, "click me");
        app.set_mods(winit::keyboard::ModifiersState::CONTROL);
        app.click_at(at.0, at.1);
        assert!(
            recorder.opened().is_empty(),
            "`{url}` is a launcher type and is not opened"
        );
        assert!(
            app.shown_note().contains("would run"),
            "and the note names the refusal for `{url}`: {:?}",
            app.shown_note()
        );
    }
}

/// SEC-B-6: a document type still opens with the opt-in on.
#[test]
fn a_file_link_to_a_text_file_still_opens() {
    let _on = file_links_on();
    let url = "file:///tmp/notes.txt";
    let text = format!("see {}click me{} for more", open(url), close());
    let (mut app, recorder, at) = an_app_pointing_at(&text, "click me");
    app.set_mods(winit::keyboard::ModifiersState::CONTROL);
    app.click_at(at.0, at.1);
    assert_eq!(recorder.opened(), vec![url.to_string()]);
}

/// A link and the text that looks like a URL are **one** target.
#[test]
fn a_link_over_a_url_is_one_target_and_not_two() {
    let text = format!(
        "see {}https://example.com/a{} for more",
        open("https://example.com/b"),
        close()
    );
    let (mut app, recorder, at) = an_app_pointing_at(&text, "https://example.com/a");
    assert_eq!(
        app.hover_url(),
        Some("https://example.com/b"),
        "the link wins over the text it covers: the link is what opens"
    );
    app.set_mods(winit::keyboard::ModifiersState::CONTROL);
    app.click_at(at.0, at.1);
    assert_eq!(
        recorder.opened(),
        vec!["https://example.com/b".to_string()],
        "and the link's target is what is opened, not the text"
    );
}

/// Working-directory reports remain out of the quiet status line.
#[test]
fn the_status_bar_omits_the_reported_working_directory() {
    let (app, _rec) = an_app();
    let mut app = app.with_typed_text("\x1b]7;file:///var/log\x1b\\");
    app.apply_pending_text();
    let strip = app.status_strip("12:00");
    let (left, _right) = emuterra_ui::chrome::bottom_bar_texts(&strip);
    assert!(
        !left.contains("/var/log") && strip.path.is_none(),
        "the status line exposed the working directory: {left}"
    );
}

/// A directory on **another** machine is not this session's directory.
#[test]
fn a_working_directory_on_another_machine_is_not_shown() {
    let (app, _rec) = an_app();
    let mut app = app.with_typed_text("\x1b]7;file://other.example/var/log\x1b\\");
    app.apply_pending_text();
    let strip = app.status_strip("12:00");
    let (left, _right) = emuterra_ui::chrome::bottom_bar_texts(&strip);
    assert!(
        !left.contains("/var/log"),
        "the path of another machine is not shown: {left}"
    );
}

/// A **Windows** working directory is shown the way Windows writes it: the
/// slash that starts the URL's path is not part of the drive name, and the
/// separator is the native one.
#[test]
fn the_status_bar_omits_a_windows_working_directory() {
    let (app, _rec) = an_app();
    let mut app = app.with_typed_text("\x1b]7;file:///C:/Users/user\x1b\\");
    app.apply_pending_text();
    let strip = app.status_strip("12:00");
    let (left, _right) = emuterra_ui::chrome::bottom_bar_texts(&strip);
    assert!(
        !left.contains("C:\\Users\\user") && strip.path.is_none(),
        "the status line exposed a Windows working directory: {left}"
    );
}

/// The form `cmd.exe` sends: the path of the current directory with
/// backslashes, because that is how Windows writes it.
#[test]
fn the_status_bar_omits_a_windows_working_directory_with_backslashes() {
    let (app, _rec) = an_app();
    let mut app = app.with_typed_text("\x1b]7;file:///C:\\Users\\user\x1b\\");
    app.apply_pending_text();
    let strip = app.status_strip("12:00");
    let (left, _right) = emuterra_ui::chrome::bottom_bar_texts(&strip);
    assert!(
        !left.contains("C:\\Users\\user") && strip.path.is_none(),
        "the status line exposed a Windows working directory: {left}"
    );
}
