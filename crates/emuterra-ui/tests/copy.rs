//! **copying** — and two HTML rows.
//!
//! ## What this file proves
//!
//! The copy is one feature with **three** flavours, and it is reached by
//! three doors: the **`Ctrl+Shift+C` chord**, the context menu's *Copy* row,
//! and **`Alt`+middle**. This file proves that the three doors are one
//! feature, that a copy with nothing selected says so and sends **nothing**
//! to the program, that a copy over `terminal.copy_max_bytes` asks first,
//! that `terminal.copy_on_select` copies as the drag ends, and that a copy of
//! the history and the screen is **one text**.
//!
//! ## How the copy is made
//!
//! Through the window's **own** path — `press`, `run_context_action` and
//! `on_button` — and not through a function that only the test calls. A test
//! that drove a private "make a copy" door would prove that the door works
//! and not that the window does.
//!
//! ## The bytes the program received
//!
//! Through a **recording transport** ([`emuterra_ui::transport::Transport`]):
//! "the chord did not reach the program" is a claim about bytes, and a claim
//! about bytes cannot be checked by a test that cannot see them.

use std::io;
use std::sync::{Arc, Mutex};

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Bindings, CopyConfig};
use emuterra_ui::chrome::{ChromeConfig, RowKind, TreeRow};
use emuterra_ui::clipboard::{ClipError, Clipboard, MemoryClipboard};
use emuterra_ui::context_menu::ContextAction;
use emuterra_ui::mouse::{Button, MouseConfig};
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

/// The window this file draws at.
const WINDOW: (u32, u32) = (900, 700);

/// The cell the test face draws with: `RenderMetrics::for_test`'s own numbers.
const CELL_W: f32 = 8.0;
const CELL_H: f32 = 16.0;

/// The text this file's terminal holds.
///
/// Two rows: the first is a **word** with the characters the schema joins
/// (`web-1.example.com`), the second is a plain line — so a selection that
/// covers one row can be told apart from one that covers both.
const TEXT: &str = "alpha web-1.example.com\r\nsecond line";

/// A transport that keeps every byte the window writes to the program.
struct Recorder {
    written: Arc<Mutex<Vec<u8>>>,
}

impl Transport for Recorder {
    /// Nothing to read: the program in this file never says anything.
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written
            .lock()
            .expect("the recorder's lock")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// A clipboard that shares what it holds with the test.
///
/// The window owns a `Box<dyn Clipboard>` and the test wants to read what is
/// on it afterwards, so the clipboard lives behind an `Arc`.
struct SharedClipboard(Arc<Mutex<MemoryClipboard>>);

impl Clipboard for SharedClipboard {
    fn set_primary(&mut self, text: &str) -> Result<(), ClipError> {
        self.0
            .lock()
            .expect("the clipboard's lock")
            .set_primary(text)
    }

    fn set_text(&mut self, text: &str) -> Result<(), ClipError> {
        self.0.lock().expect("the clipboard's lock").set_text(text)
    }

    fn set_html(&mut self, html: &str, alt_text: &str) -> Result<(), ClipError> {
        self.0
            .lock()
            .expect("the clipboard's lock")
            .set_html(html, alt_text)
    }

    fn get_text(&self) -> Result<String, ClipError> {
        self.0.lock().expect("the clipboard's lock").get_text()
    }

    fn has_text(&self) -> bool {
        self.0.lock().expect("the clipboard's lock").has_text()
    }

    fn is_available(&self) -> bool {
        self.0.lock().expect("the clipboard's lock").is_available()
    }
}

/// The application under test, the bytes the program received and the
/// clipboard.
struct Fixture {
    app: emuterra_ui::TerminalApp,
    written: Arc<Mutex<Vec<u8>>>,
    clipboard: Arc<Mutex<MemoryClipboard>>,
}

impl Fixture {
    /// The bytes the program has received.
    fn sent(&self) -> Vec<u8> {
        self.written.lock().expect("the recorder's lock").clone()
    }

    /// The text on the clipboard.
    fn clipboard_text(&self) -> String {
        self.clipboard
            .lock()
            .expect("the clipboard's lock")
            .get_text()
            .unwrap_or_default()
    }

    /// The HTML on the clipboard, when there is one.
    fn clipboard_html(&self) -> Option<String> {
        self.clipboard.lock().expect("the clipboard's lock").html()
    }

    /// The origin of the grid, in window pixels.
    fn origin(&self) -> (f32, f32) {
        let band = self.app.layout_for(WINDOW).terminal;
        (band.x, band.y)
    }

    /// A point inside the terminal band, in the given **one-based** cell.
    fn point_in(&self, row: u32, col: u32) -> (f32, f32) {
        let (ox, oy) = self.origin();
        (
            ox + (col as f32 - 1.0) * CELL_W + CELL_W / 2.0,
            oy + (row as f32 - 1.0) * CELL_H + CELL_H / 2.0,
        )
    }

    /// The note the status strip shows.
    fn note(&self) -> String {
        self.app.note().to_string()
    }
}

/// The settings this file builds on.
fn settings() -> emuterra_session::Settings {
    let mut s = emuterra_session::Settings::default();
    // The sidebar's narrow-window auto-collapse is not what these tests exercise;
    // they set up at a wide size and refresh narrow, so it is off here.
    s.set("ui.sidebar_auto_collapse", "false")
        .expect("the schema takes the key");
    // The shipped default is on; these tests that look at the copy by itself
    // start with it off and turn it on where they need it.
    s.set("terminal.copy_on_select", "false")
        .expect("the schema takes the key");
    s
}

/// The window, over a recording transport and a clipboard the test can read.
fn a_window(settings: &emuterra_session::Settings) -> Fixture {
    let written = Arc::new(Mutex::new(Vec::new()));
    let session = Session::from_transport(
        Box::new(Recorder {
            written: written.clone(),
        }),
        80,
        24,
    );
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let clipboard = Arc::new(Mutex::new(MemoryClipboard::new()));
    let mut app = emuterra_ui::TerminalApp::with_session(
        "hosts",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        Bindings::from_settings(settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(settings),
    )
    .with_mouse_config(MouseConfig::from_settings(settings))
    .with_clipboard(Box::new(SharedClipboard(clipboard.clone())))
    .with_copy_config(CopyConfig::from_settings(settings))
    .with_tree(
        vec![TreeRow {
            depth: 0,
            label: "PROD".to_string(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: vec![],
            tags: Vec::new(),
        }],
        "hosts".to_string(),
    );
    // One frame: without it there is no hit map, and "the press was over the
    // terminal band" is a question nothing can answer.
    app.refresh_hits(WINDOW);
    Fixture {
        app,
        written,
        clipboard,
    }
}

/// The application with the text in it.
fn a_terminal(settings: &emuterra_session::Settings) -> Fixture {
    let mut f = a_window(settings);
    feed(&mut f.app, TEXT.as_bytes());
    f
}

/// Feeds bytes into the terminal, as a program would.
fn feed(app: &mut emuterra_ui::TerminalApp, bytes: &[u8]) {
    app.active_session_mut()
        .expect("a pane with a session")
        .terminal_mut()
        .advance(bytes);
}

/// The press, the drag and the release — the three halves of a gesture.
fn drag(f: &mut Fixture, from: (f32, f32), to: (f32, f32)) {
    f.app.press_in_terminal(from);
    f.app.on_pointer_moved(to.0, to.1);
    f.app.on_button_released();
}

/// A window with a **selection** over the first five letters of the first
/// row — the word `alpha`.
fn a_window_with_a_selection(settings: &emuterra_session::Settings) -> Fixture {
    let mut f = a_terminal(settings);
    let from = f.point_in(1, 1);
    let to = f.point_in(1, 6);
    drag(&mut f, from, to);
    f
}

/// Presses a key and **carries out** what it means.
///
/// The window's own two halves: `TerminalApp::press` decides and
/// `TerminalApp::apply` does. A test that only pressed the key would be
/// testing the decision and not the copy.
fn press(app: &mut emuterra_ui::TerminalApp, key: Key) {
    let action = app.press(key).expect("the key means something");
    app.apply(action);
}

/// A window with a selection over the **whole first row** — twenty-three
/// characters, so a copy of it is over a limit of sixteen.
fn a_window_with_a_long_selection(settings: &emuterra_session::Settings) -> Fixture {
    let mut f = a_terminal(settings);
    let from = f.point_in(1, 1);
    let to = f.point_in(1, 24);
    drag(&mut f, from, to);
    f
}

/// `Ctrl+Shift+C` — the copy chord.
fn ctrl_shift_c() -> Key {
    Key {
        code: KeyCode::Char('C'),
        ctrl: true,
        shift: true,
        alt: false,
    }
}

// ---------------------------------------------------------------------------
// The three doors
// ---------------------------------------------------------------------------

/// The chord and the menu's row are **one feature**: the same text on the
/// clipboard, from either door.
#[test]
fn the_copy_key_copies_what_the_menu_copies() {
    let mut f = a_window_with_a_selection(&settings());

    // The chord.
    press(&mut f.app, ctrl_shift_c());
    let by_key = f.clipboard_text();
    assert_eq!(by_key, "alpha", "the chord copied the selection");

    // The menu's row, into an empty clipboard.
    f.clipboard
        .lock()
        .expect("the clipboard's lock")
        .set_text("")
        .expect("the clipboard is emptied");
    f.app.run_context_action(ContextAction::Copy);
    let by_menu = f.clipboard_text();
    assert_eq!(
        by_menu, by_key,
        "the chord and the menu's row copied different things"
    );
}

/// With nothing selected the copy says so, and **nothing** reaches the
/// program: the chord is the window's, and a copy that interrupted the
/// program it was copying from would be worse than no copy.
#[test]
fn copy_with_nothing_selected_says_so_and_sends_nothing() {
    let mut f = a_terminal(&settings());
    press(&mut f.app, ctrl_shift_c());
    assert!(
        f.note().contains("nothing is selected"),
        "the status strip does not say so: {}",
        f.note()
    );
    assert!(
        f.sent().is_empty(),
        "the chord reached the program: {:?}",
        f.sent()
    );
    assert!(
        f.clipboard_text().is_empty(),
        "the clipboard was written with nothing selected"
    );
}

/// A copy of the **history** and the **screen** is **one text** — not two
/// halves and not a gap where the history ends.
#[test]
fn a_copy_of_the_history_and_the_screen_is_one_text() {
    let mut f = a_window(&settings());
    // Forty lines, so the first rows leave the screen and become history.
    for i in 0..40 {
        feed(&mut f.app, format!("row-{i:02}\r\n").as_bytes());
    }
    // The selection is made over the **model's** own points, because the
    // history is not on the screen and a pointer cannot reach it without
    // scrolling: the claim is about the copy, and the copy is the model's.
    let (anchor, head) = {
        let grid = f
            .app
            .active_session()
            .expect("a pane with a session")
            .terminal()
            .grid();
        assert!(
            grid.scrollback_len() > 0,
            "the terminal did not scroll, so there is no history to copy"
        );
        let first = grid.line_id_of(0);
        let last = grid.line_id_of(grid.scrollback_len());
        (
            emuterra_termcore::selection::Point::new(first, 0),
            emuterra_termcore::selection::Point::new(last, 5),
        )
    };
    let grid = f
        .app
        .active_session()
        .expect("a pane with a session")
        .terminal()
        .grid();
    let selection = emuterra_termcore::selection::Selection::of(
        grid,
        anchor,
        head,
        emuterra_termcore::selection::SelectionMode::Stream,
    );
    f.app.set_selection(0, selection);

    press(&mut f.app, ctrl_shift_c());
    let text = f.clipboard_text();
    assert!(
        text.starts_with("row-00"),
        "the copy does not start at the history's first row: {text:?}"
    );
    assert!(
        text.contains("\n"),
        "the history and the screen came out as one line: {text:?}"
    );
    assert_eq!(
        text.lines().count(),
        18,
        "the copy is not the history and the screen: {text:?}"
    );
    assert!(
        text.ends_with("row-17"),
        "the screen's first row is not in the copy: {text:?}"
    );
}

// ---------------------------------------------------------------------------
// The limit
// ---------------------------------------------------------------------------

/// A copy over `terminal.copy_max_bytes` **asks first**, and the clipboard is
/// not touched until the person says yes.
#[test]
fn a_copy_over_the_limit_asks_first() {
    let mut cfg = settings();
    cfg.set("terminal.copy_max_bytes", "16")
        .expect("the schema takes the value");
    let mut f = a_window_with_a_long_selection(&cfg);
    // The clipboard starts with something, so "the clipboard was changed" is
    // a claim about the copy and not about an empty clipboard.
    f.clipboard
        .lock()
        .expect("the clipboard's lock")
        .set_text("before")
        .expect("the clipboard takes the text");

    press(&mut f.app, ctrl_shift_c());
    assert!(
        f.app.copy_dialog_is_open(),
        "the copy over the limit was not asked about"
    );
    assert_eq!(
        f.clipboard_text(),
        "before",
        "the clipboard was changed before the person said yes"
    );
    assert!(
        f.note().contains("16"),
        "the note does not name the limit: {}",
        f.note()
    );

    // The answer: *Copy*.
    f.app.copy_dialog_button(emuterra_ui::app::COPY_CONFIRM);
    assert_eq!(
        f.clipboard_text(),
        "alpha web-1.example.com",
        "the confirmed copy did not reach the clipboard"
    );
}

/// `0` means **no limit**: a copy of any size goes straight to the
/// clipboard.
#[test]
fn a_limit_of_zero_is_no_limit() {
    let mut cfg = settings();
    cfg.set("terminal.copy_max_bytes", "0")
        .expect("the schema takes the value");
    let mut f = a_window_with_a_long_selection(&cfg);
    press(&mut f.app, ctrl_shift_c());
    assert!(
        !f.app.copy_dialog_is_open(),
        "a limit of zero asked about a copy of twenty-three characters"
    );
    assert_eq!(
        f.clipboard_text(),
        "alpha web-1.example.com",
        "the copy did not happen"
    );
}

/// A cancelled copy is a copy that **did not happen**.
#[test]
fn a_cancelled_copy_changes_nothing() {
    let mut cfg = settings();
    cfg.set("terminal.copy_max_bytes", "16")
        .expect("the schema takes the value");
    let mut f = a_window_with_a_long_selection(&cfg);
    press(&mut f.app, ctrl_shift_c());
    assert!(f.app.copy_dialog_is_open());
    f.app.copy_dialog_button(emuterra_ui::app::COPY_CANCEL);
    assert!(
        f.clipboard_text().is_empty(),
        "a cancelled copy wrote to the clipboard: {:?}",
        f.clipboard_text()
    );
    assert!(
        !f.app.copy_dialog_is_open(),
        "the panel is still open after the answer"
    );
}

/// The **large copy** panel follows the popup rules: the title names the
/// goal **and** the subject, there is no heading that repeats the title,
/// the explanation is one sentence, and the buttons are ordered **Cancel
/// first, Copy last** — with **Cancel** still the default, so a stray
/// `Enter` changes nothing.
#[test]
fn the_large_copy_panel_says_what_it_is_and_keeps_cancel_the_default() {
    use emuterra_ui::modal::ModalRow;

    let panel =
        emuterra_ui::app::copy_limit_panel(4096, 16, emuterra_ui::clipboard::CopyOver::Text);
    assert_eq!(
        panel.title, "Copy large selection",
        "the title does not name the goal and the subject: {:?}",
        panel.title
    );
    assert!(
        !panel
            .rows
            .iter()
            .any(|row| matches!(row, ModalRow::Heading(_))),
        "the panel repeats its title as a heading: {:?}",
        panel.rows
    );
    let buttons = panel
        .rows
        .iter()
        .find_map(|row| match row {
            ModalRow::Buttons { buttons, .. } => Some(buttons.clone()),
            _ => None,
        })
        .expect("the panel has a foot");
    let keys: Vec<&str> = buttons.iter().map(|b| b.key.as_str()).collect();
    assert_eq!(
        keys,
        vec![
            emuterra_ui::app::COPY_CANCEL,
            emuterra_ui::app::COPY_CONFIRM
        ],
        "the foot is not ordered Cancel first and Copy last: {keys:?}"
    );
    assert_eq!(
        buttons[1].role,
        emuterra_ui::modal::ButtonRole::Primary,
        "the action the panel exists for is not the primary one"
    );
    let selected = panel
        .rows
        .iter()
        .find_map(|row| match row {
            ModalRow::Buttons { selected, .. } => Some(*selected),
            _ => None,
        })
        .expect("the panel has a foot");
    assert_eq!(
        selected, 0,
        "the default is not Cancel: a stray Enter would copy {selected:?}"
    );
}

/// The panel's **default** is still Cancel: an `Enter` on the large-copy
/// panel changes nothing.
#[test]
fn enter_on_the_large_copy_panel_cancels_it() {
    let mut cfg = settings();
    cfg.set("terminal.copy_max_bytes", "16")
        .expect("the schema takes the value");
    let mut f = a_window_with_a_long_selection(&cfg);
    press(&mut f.app, ctrl_shift_c());
    assert!(f.app.copy_dialog_is_open(), "the limit panel did not open");
    assert!(
        f.app.modal_press(Key {
            code: KeyCode::Enter,
            ctrl: false,
            shift: false,
            alt: false,
        }),
        "the panel did not take the Enter"
    );
    assert!(
        !f.app.copy_dialog_is_open(),
        "the panel is still open after the default was taken"
    );
    assert!(
        f.clipboard_text().is_empty(),
        "Enter on the panel copied: {:?}",
        f.clipboard_text()
    );
}

// ---------------------------------------------------------------------------
// The copy as the drag ends
// ---------------------------------------------------------------------------

/// `terminal.copy_on_select` copies the selection **as the drag ends**.
#[test]
fn copy_on_select_copies_when_the_drag_ends() {
    let mut cfg = settings();
    cfg.set("terminal.copy_on_select", "true")
        .expect("the schema takes the value");
    let mut f = a_terminal(&cfg);
    let from = f.point_in(1, 1);
    let to = f.point_in(1, 6);
    drag(&mut f, from, to);
    assert_eq!(
        f.clipboard_text(),
        "alpha",
        "the drag did not copy the selection it made"
    );
}

/// A drag puts the selected text on the **primary selection** (the one a
/// middle click in another program pastes), with `copy_on_select` off and
/// without touching the clipboard proper.
#[test]
fn a_drag_sets_the_primary_selection_and_not_the_clipboard() {
    let mut f = a_terminal(&settings());
    let from = f.point_in(1, 1);
    let to = f.point_in(1, 6);
    drag(&mut f, from, to);
    let primary = f.clipboard.lock().expect("the clipboard's lock").primary();
    assert_eq!(primary.as_deref(), Some("alpha"));
    assert!(
        f.clipboard_text().is_empty(),
        "the clipboard proper was written"
    );
}

/// The shipped default is **on**: a window given no settings copies the selection as the
/// drag ends.
#[test]
fn copy_on_select_is_on_by_default() {
    let mut f = a_terminal(&emuterra_session::Settings::default());
    let from = f.point_in(1, 1);
    let to = f.point_in(1, 6);
    drag(&mut f, from, to);
    assert_eq!(f.clipboard_text(), "alpha");
}

/// A change written to the switch is in force in the **running** window.
#[test]
fn copy_on_select_follows_a_settings_write_without_a_restart() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut f = a_terminal(&settings());
    f.app = f.app.with_settings_path(dir.path().join("settings.toml"));
    let from = f.point_in(1, 1);
    let to = f.point_in(1, 6);
    drag(&mut f, from, to);
    assert!(f.clipboard_text().is_empty());
    assert!(f.app.apply_setting("terminal.copy_on_select", "true"));
    drag(&mut f, from, to);
    assert_eq!(f.clipboard_text(), "alpha");
}

/// The other input policies the window was handed at start follow a write too
/// (the Settings page's Apply/OK and the settings-file watcher share the path).
#[test]
fn input_policies_follow_a_settings_write_without_a_restart() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut f = a_terminal(&settings());
    f.app = f.app.with_settings_path(dir.path().join("settings.toml"));
    let wheel_before = f.app.mouse.wheel_lines;
    assert!(f.app.apply_setting("terminal.wheel_lines", "7"));
    assert_ne!(f.app.mouse.wheel_lines, wheel_before);
    assert_eq!(f.app.mouse.wheel_lines, 7.0);

    assert!(f.app.apply_setting("terminal.bracketed_paste", "false"));
    assert!(!f.app.paste_config.bracketed);
    assert!(f.app.apply_setting("terminal.bracketed_paste", "true"));
    assert!(f.app.paste_config.bracketed);

    assert!(f.app.apply_setting("terminal.osc52_allow_read", "true"));
    assert!(f.app.osc52_policy.allow_read);
    assert!(f.app.apply_setting("terminal.osc52_allow_read", "false"));
    assert!(!f.app.osc52_policy.allow_read);

    assert!(f.app.apply_setting("terminal.copy_max_bytes", "16"));
    assert_eq!(f.app.copy_config.max_bytes, 16);
}

/// And **off** is off: the drag selects and nothing is copied.
#[test]
fn without_copy_on_select_a_drag_copies_nothing() {
    let mut f = a_terminal(&settings());
    let from = f.point_in(1, 1);
    let to = f.point_in(1, 6);
    drag(&mut f, from, to);
    assert!(
        f.clipboard_text().is_empty(),
        "the drag copied without being asked to: {:?}",
        f.clipboard_text()
    );
}

// ---------------------------------------------------------------------------
// The mouse
// ---------------------------------------------------------------------------

/// `Alt`+middle copies — the design's row, whatever `terminal.middle_click`
/// says.
#[test]
fn alt_middle_copies() {
    let mut f = a_window_with_a_selection(&settings());
    f.app.set_mods(winit::keyboard::ModifiersState::ALT);
    let at = f.point_in(1, 1);
    f.app.on_button(Button::Middle, at);
    assert_eq!(
        f.clipboard_text(),
        "alpha",
        "`Alt`+middle did not copy the selection"
    );
}

/// The window's *Copy with colours* puts **both** flavours on the
/// clipboard: the HTML for a mail client and the plain text for a terminal.
#[test]
fn copy_with_colours_puts_html_and_text() {
    let mut f = a_window_with_a_selection(&settings());
    f.app.run_context_action(ContextAction::CopyWithColour);
    let html = f.clipboard_html().expect("the HTML flavour");
    assert!(
        html.starts_with("<pre>"),
        "the HTML flavour is a pre: {html}"
    );
    assert!(
        f.clipboard_text().contains("alpha"),
        "the plain text is beside the HTML: {:?}",
        f.clipboard_text()
    );
}

/// The window's *Copy as HTML* puts the **source** of the HTML on the
/// clipboard as text — a different answer from *Copy with colours*.
#[test]
fn copy_as_html_puts_the_source_as_text() {
    let mut f = a_window_with_a_selection(&settings());
    f.app.run_context_action(ContextAction::CopyAsHtml);
    let text = f.clipboard_text();
    assert!(text.starts_with("<pre>"), "the source is the text: {text}");
    assert!(
        f.clipboard_html().is_none(),
        "the HTML flavour was written as well"
    );
}

/// A window whose selection covers **every** row of a long history.
///
/// The selection is made over the **model's** own points, because the history
/// is not on the screen: the claim is about the copy, and the copy is the
/// model's.
fn a_window_with_a_selection_of_the_whole_history(
    settings: &emuterra_session::Settings,
    rows: usize,
) -> Fixture {
    let mut f = a_window(settings);
    for i in 0..rows {
        feed(&mut f.app, format!("row-{i:04}\r\n").as_bytes());
    }
    let selection = {
        let grid = f
            .app
            .active_session()
            .expect("a pane with a session")
            .terminal()
            .grid();
        let first = grid.line_id_of(0);
        let last = grid.line_id_of(grid.scrollback_len() + grid.rows() as usize - 1);
        emuterra_termcore::selection::Selection::of(
            grid,
            emuterra_termcore::selection::Point::new(first, 0),
            emuterra_termcore::selection::Point::new(last, 5),
            emuterra_termcore::selection::SelectionMode::Stream,
        )
    };
    f.app.set_selection(0, selection);
    f
}

/// The limit is checked **before** the text is built, and the copy's **work**
/// is bounded by it.
///
/// A copy of a few hundred rows over a limit of sixteen bytes must cost the
/// **limit** and not the size of the selection: the walk stops as soon as the
/// size passes it, and the number of rows it read is the **instrument** of
/// the bound.
#[test]
fn the_limit_is_checked_before_the_text_is_built() {
    let mut cfg = settings();
    cfg.set("terminal.copy_max_bytes", "16")
        .expect("the schema takes the value");
    let mut f = a_window_with_a_selection_of_the_whole_history(&cfg, 500);

    press(&mut f.app, ctrl_shift_c());

    assert!(
        f.app.copy_dialog_is_open(),
        "the copy over the limit was not asked about"
    );
    let rows_read = f
        .app
        .copy_rows_read()
        .expect("the refused copy says how many rows it read");
    assert!(
        rows_read <= 8,
        "the copy read {rows_read} rows: the bound is on the work, and 500 rows were selected"
    );
    assert!(
        f.note().contains("16"),
        "the note does not name the limit: {}",
        f.note()
    );
    assert!(
        f.clipboard_text().is_empty(),
        "the clipboard was written before the person said yes"
    );
}

/// The **HTML** is bounded by the **same** limit, in **its own bytes**.
///
/// The HTML is up to **60.26×** the text (measured), so a limit that counted
/// only the text let a copy put sixty times the size on the clipboard. Here
/// the text is **under** the limit and the HTML is **over** it, so the panel
/// must name the **HTML**.
#[test]
fn the_html_is_bounded_by_the_same_limit() {
    let mut cfg = settings();
    cfg.set("terminal.copy_max_bytes", "64")
        .expect("the schema takes the value");
    let mut f = a_window_with_a_long_selection(&cfg);

    // The text of this selection is 23 bytes — under the limit of 64 — and
    // the HTML of it is over it. The panel must say which of the two it is.
    f.app.run_context_action(ContextAction::CopyWithColour);
    assert!(
        f.app.copy_dialog_is_open(),
        "the HTML over the limit was not asked about"
    );
    assert!(
        f.note().contains("HTML"),
        "the note does not name the size that passed the limit: {}",
        f.note()
    );
    assert!(
        f.clipboard_text().is_empty(),
        "the clipboard was written before the person said yes"
    );
}

/// The text of a copy is built **once**.
///
/// It used to be built **twice** — once by the window and once by the seam —
/// and the copy that was **refused** was the one that cost the most. The
/// counter is the instrument: a copy that built the text twice would move it
/// twice.
#[test]
fn the_text_is_built_once() {
    let mut f = a_window_with_a_selection(&settings());
    emuterra_termcore::selection::reset_text_builds();

    press(&mut f.app, ctrl_shift_c());

    assert_eq!(
        emuterra_termcore::selection::text_builds(),
        1,
        "the text of the copy was not built exactly once"
    );
    assert_eq!(
        f.clipboard_text(),
        "alpha",
        "the copy did not happen: {}",
        f.note()
    );
}

/// The copy panel's **Copy** button keeps the selection it is asking about.
///
/// ## The defect this pins
///
/// `press_in_terminal` ran `begin_selection` on **every** left press, and that
/// clears the selection. The panel is drawn **over** the terminal, so a click on
/// its *Copy* button cleared the selection first — and the answer then
/// truthfully said *"the selection is gone — nothing was copied"*. The
/// keyboard's `Enter` was fine, because it does not come through the pointer
/// path; the mouse's click did not. It shows with a
/// copy over `terminal.copy_max_bytes`.
#[test]
fn the_copy_panels_copy_button_keeps_the_selection() {
    let mut cfg = settings();
    cfg.set("terminal.copy_max_bytes", "16")
        .expect("the schema takes the value");
    let mut f = a_window_with_a_long_selection(&cfg);
    press(&mut f.app, ctrl_shift_c());
    assert!(f.app.copy_dialog_is_open(), "the limit panel did not open");

    // The button's own place, from the frame's own hit map — the same one a real
    // click answers.
    f.app.refresh_hits(WINDOW);
    let (ordinal, _, _) = f
        .app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, key)| key == emuterra_ui::app::COPY_CONFIRM)
        .expect("the panel has a Copy button");
    let spot = f
        .app
        .hit_map()
        .modal_buttons
        .into_iter()
        .find(|s| s.hit == emuterra_ui::chrome::Hit::ModalButton(ordinal))
        .expect("the Copy button is in the hit map");
    let at = (
        spot.band.x + spot.band.w / 2.0,
        spot.band.y + spot.band.h / 2.0,
    );

    f.app.press_in_terminal(at);

    assert_eq!(
        f.clipboard_text(),
        "alpha web-1.example.com",
        "the mouse's Copy button copied nothing: {}",
        f.note()
    );
}

// ---------------------------------------------------------------------------
// Copy-on-select copies exactly what is highlighted.
// ---------------------------------------------------------------------------

/// A click, then a drag that begins **somewhere else** inside the double-click
/// window, is a drag: the second press is not the second click of a double
/// click, because it is not on the cell the first one was on. Counted by time
/// alone it selected the whole word under the press and ignored the drag, so a
/// part of a path copied as the whole path.
#[test]
fn a_press_elsewhere_after_a_click_is_a_drag_and_copies_what_it_covers() {
    let mut cfg = settings();
    cfg.set("terminal.copy_on_select", "true")
        .expect("the schema takes the value");
    let mut f = a_terminal(&cfg);
    // A plain click on the first row, which leaves a click streak of one.
    let click = f.point_in(2, 1);
    f.app.press_in_terminal(click);
    f.app.on_button_released();
    // Now a drag over `eb-` inside `web-1.example.com`.
    let from = f.point_in(1, 8);
    let to = f.point_in(1, 10);
    drag(&mut f, from, to);
    assert_eq!(
        f.clipboard_text(),
        "eb-",
        "the copy is not the text the drag highlighted"
    );
    let copied = f.clipboard_text();
    let selection = f.app.selection().expect("the drag made a selection");
    let grid = f
        .app
        .active_session_mut()
        .expect("a session")
        .terminal()
        .grid();
    assert_eq!(selection.text(grid), copied);
}

/// A double click on the **same** cell is still a word.
#[test]
fn a_double_click_on_one_cell_still_selects_the_word() {
    let mut f = a_terminal(&settings());
    let at = f.point_in(1, 8);
    f.app.press_in_terminal(at);
    f.app.on_button_released();
    f.app.press_in_terminal(at);
    f.app.on_button_released();
    let selection = f.app.selection().expect("a word is selected");
    let grid = f
        .app
        .active_session_mut()
        .expect("a session")
        .terminal()
        .grid();
    assert_eq!(selection.text(grid), "web-1.example.com");
}

/// A double click highlights a word, and copy-on-select copies **that**.
#[test]
fn a_double_click_copies_the_word_it_highlights() {
    let mut cfg = settings();
    cfg.set("terminal.copy_on_select", "true")
        .expect("the schema takes the value");
    let mut f = a_terminal(&cfg);
    let at = f.point_in(1, 8);
    f.app.press_in_terminal(at);
    f.app.on_button_released();
    f.app.press_in_terminal(at);
    f.app.on_button_released();
    assert_eq!(f.clipboard_text(), "web-1.example.com");
}

// ---------------------------------------------------------------------------
// Copy-on-select, again and again.
// ---------------------------------------------------------------------------

/// A window with copy-on-select on and the file's text in it.
fn a_copying_terminal() -> Fixture {
    let mut cfg = settings();
    cfg.set("terminal.copy_on_select", "true")
        .expect("the schema takes the value");
    a_terminal(&cfg)
}

/// A real drag: the press, **several** motions (the first inside the press's
/// own cell, as a hand makes them), and the release.
fn hand_drag(f: &mut Fixture, from: (f32, f32), to: (f32, f32)) {
    f.app.on_pointer_moved(from.0, from.1);
    f.app.press_in_terminal(from);
    f.app.on_pointer_moved(from.0 + 1.0, from.1);
    let mid = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
    f.app.on_pointer_moved(mid.0, mid.1);
    f.app.on_pointer_moved(to.0, to.1);
    f.app.on_button_released();
}

/// The text of the window's selection, read from the model.
fn selected_text(f: &mut Fixture) -> String {
    let selection = f.app.selection().expect("a selection");
    let grid = f
        .app
        .active_session_mut()
        .expect("a session")
        .terminal()
        .grid();
    selection.text(grid)
}

/// Three drags in a row: each one's text is on the clipboard, exactly.
#[test]
fn every_drag_in_a_row_copies_its_own_text() {
    let mut f = a_copying_terminal();
    let cases = [
        ((1, 1), (1, 5), "alpha"),
        ((2, 1), (2, 6), "second"),
        ((1, 7), (1, 11), "web-1"),
        ((2, 8), (2, 11), "line"),
    ];
    for (i, (from, to, want)) in cases.into_iter().enumerate() {
        let a = f.point_in(from.0, from.1);
        let b = f.point_in(to.0, to.1);
        hand_drag(&mut f, a, b);
        assert_eq!(selected_text(&mut f), want, "selection {i}");
        assert_eq!(f.clipboard_text(), want, "copy {i}: {}", f.note());
    }
}

/// A selection that **starts where the previous one started** is a drag again,
/// and copies what it covers.
#[test]
fn a_drag_from_the_same_cell_as_the_last_one_copies_what_it_covers() {
    let mut f = a_copying_terminal();
    let a = f.point_in(1, 1);
    let b = f.point_in(1, 5);
    hand_drag(&mut f, a, b);
    assert_eq!(f.clipboard_text(), "alpha");
    let c = f.point_in(1, 3);
    hand_drag(&mut f, a, c);
    assert_eq!(f.clipboard_text(), "alp", "the second drag: {}", f.note());
    let d = f.point_in(2, 6);
    hand_drag(&mut f, a, d);
    assert_eq!(
        f.clipboard_text(),
        "alpha web-1.example.com\nsecond",
        "the third drag: {}",
        f.note()
    );
}

/// A click to clear, then a drag from the clicked cell inside the
/// double-click time: the second press is a double press, and its drag grows
/// the selection **by words** (as xterm and Windows Terminal do). It used to
/// ignore the drag and copy the pressed word.
#[test]
fn a_click_then_a_drag_from_the_same_cell_grows_by_words() {
    let mut f = a_copying_terminal();
    let a = f.point_in(1, 1);
    let b = f.point_in(1, 5);
    hand_drag(&mut f, a, b);
    // A click on a cell clears the selection …
    let at = f.point_in(2, 1);
    f.app.on_pointer_moved(at.0, at.1);
    f.app.press_in_terminal(at);
    f.app.on_button_released();
    // … and a drag that starts on the same cell right after it is a double
    // press with a drag: `second` to `line`, whole words.
    let to = f.point_in(2, 9);
    hand_drag(&mut f, at, to);
    assert_eq!(selected_text(&mut f), "second line");
    assert_eq!(f.clipboard_text(), "second line", "{}", f.note());
}

/// A frame runs **during** the drag while output scrolls the history — the
/// way a window always runs — and the copy as the drag ends is still the
/// highlighted text.
#[test]
fn a_frame_after_output_during_a_drag_keeps_the_copy() {
    let mut f = a_copying_terminal();
    for i in 0..40 {
        feed(&mut f.app, format!("\r\nold-{i:02} text").as_bytes());
    }
    let frame = |f: &mut Fixture| {
        f.app
            .active_session_mut()
            .expect("a session")
            .terminal_mut()
            .relay_scrollback();
    };
    frame(&mut f);
    f.app.refresh_hits(WINDOW);
    for round in 0..3 {
        let a = f.point_in(2, 1);
        let b = f.point_in(2, 6);
        f.app.on_pointer_moved(a.0, a.1);
        f.app.press_in_terminal(a);
        f.app.on_pointer_moved(b.0, b.1);
        let highlighted = selected_text(&mut f);
        // Output arrives and a frame runs before the button comes up.
        feed(&mut f.app, format!("\r\nnew-{round}").as_bytes());
        frame(&mut f);
        f.app.on_button_released();
        assert!(highlighted.starts_with("old-"), "{highlighted:?}");
        assert_eq!(
            f.clipboard_text(),
            highlighted,
            "round {round}: the copy is not the highlighted text: {}",
            f.note()
        );
    }
}

/// Output between two selections — the screen scrolls — and the second copy
/// is still exactly what is highlighted.
#[test]
fn output_between_selections_does_not_change_the_next_copy() {
    let mut f = a_copying_terminal();
    let a = f.point_in(1, 1);
    let b = f.point_in(1, 5);
    hand_drag(&mut f, a, b);
    assert_eq!(f.clipboard_text(), "alpha");
    for i in 0..40 {
        feed(&mut f.app, format!("\r\nout-{i:02} tail").as_bytes());
    }
    f.app.refresh_hits(WINDOW);
    // The bottom row now holds `out-39 tail`.
    let rows = f
        .app
        .active_session_mut()
        .expect("a session")
        .terminal()
        .grid()
        .rows() as u32;
    let c = f.point_in(rows, 1);
    let d = f.point_in(rows, 6);
    hand_drag(&mut f, c, d);
    assert_eq!(f.clipboard_text(), "out-39", "{}", f.note());
    let e = f.point_in(rows - 1, 8);
    let g = f.point_in(rows - 1, 11);
    hand_drag(&mut f, e, g);
    assert_eq!(f.clipboard_text(), "tail", "{}", f.note());
}

/// Scrolled back into the history, two selections in a row copy what they
/// highlight.
#[test]
fn selections_in_scrolled_history_copy_what_they_highlight() {
    let mut f = a_copying_terminal();
    for i in 0..60 {
        feed(&mut f.app, format!("\r\nhist-{i:02} x").as_bytes());
    }
    f.app
        .active_session_mut()
        .expect("a session")
        .terminal_mut()
        .scroll_by(10);
    f.app.refresh_hits(WINDOW);
    for row in [1u32, 3] {
        let a = f.point_in(row, 1);
        let b = f.point_in(row, 7);
        hand_drag(&mut f, a, b);
        let highlighted = selected_text(&mut f);
        assert!(highlighted.starts_with("hist-"), "{highlighted:?}");
        assert_eq!(f.clipboard_text(), highlighted, "row {row}: {}", f.note());
    }
}

/// Double and triple clicks, repeated: each copies the word or line it
/// highlights.
#[test]
fn word_and_line_selections_in_a_row_copy_what_they_highlight() {
    let mut f = a_copying_terminal();
    let word = f.point_in(1, 9);
    for _ in 0..2 {
        f.app.on_pointer_moved(word.0, word.1);
        f.app.press_in_terminal(word);
        f.app.on_button_released();
    }
    assert_eq!(f.clipboard_text(), "web-1.example.com");
    // Let the click streak lapse with a drag elsewhere, then a triple click.
    let a = f.point_in(2, 1);
    let b = f.point_in(2, 3);
    hand_drag(&mut f, a, b);
    assert_eq!(f.clipboard_text(), "sec");
    let line = f.point_in(2, 4);
    for _ in 0..3 {
        f.app.on_pointer_moved(line.0, line.1);
        f.app.press_in_terminal(line);
        f.app.on_button_released();
    }
    assert_eq!(f.clipboard_text(), "second line", "{}", f.note());
    // And a plain drag after it still copies.
    let c = f.point_in(1, 1);
    let d = f.point_in(1, 5);
    hand_drag(&mut f, c, d);
    assert_eq!(f.clipboard_text(), "alpha", "{}", f.note());
}

/// A click whose hand trembled **inside the cell it pressed** is a click: it
/// clears the highlight and leaves the clipboard with the last copy. Before
/// the fix the tremble made a one-character selection and copy-on-select put
/// that character on the clipboard, over the text the person had copied.
#[test]
fn a_click_that_trembles_inside_its_cell_does_not_replace_the_copy() {
    let mut f = a_copying_terminal();
    let a = f.point_in(1, 1);
    let b = f.point_in(1, 5);
    hand_drag(&mut f, a, b);
    assert_eq!(f.clipboard_text(), "alpha");
    let at = f.point_in(2, 3);
    f.app.on_pointer_moved(at.0, at.1);
    f.app.press_in_terminal(at);
    f.app.on_pointer_moved(at.0 + 1.0, at.1 + 1.0);
    f.app.on_button_released();
    assert!(f.app.selection().is_none(), "a click selected a cell");
    assert_eq!(f.clipboard_text(), "alpha", "{}", f.note());
}

/// A double click whose hand trembled between the two clicks is still a
/// double click, and copies the word.
#[test]
fn a_double_click_with_a_tremble_copies_the_word() {
    let mut f = a_copying_terminal();
    let at = f.point_in(1, 9);
    f.app.on_pointer_moved(at.0, at.1);
    f.app.press_in_terminal(at);
    f.app.on_pointer_moved(at.0 + 1.0, at.1);
    f.app.on_button_released();
    f.app.press_in_terminal((at.0 + 1.0, at.1));
    f.app.on_button_released();
    assert_eq!(f.clipboard_text(), "web-1.example.com", "{}", f.note());
}

/// Two panes of a split: selections that alternate between them copy the
/// text of the pane each was made in.
#[test]
fn selections_alternating_between_split_panes_copy_their_own_pane() {
    let mut f = a_copying_terminal();
    assert!(
        f.app.split_pane(emuterra_ui::split::SplitAxis::Vertical),
        "the cut was made"
    );
    let second = (0..f.app.pane_count())
        .find(|p| *p != 0)
        .expect("the new pane");
    let _ = f.app.focus_pane(second);
    feed(&mut f.app, b"other pane text");
    f.app.refresh_hits(WINDOW);
    // Each pane's grid origin, from the frame's own drawings.
    let origin = |f: &Fixture, pane: usize| {
        f.app
            .pane_drawings(WINDOW)
            .into_iter()
            .find(|d| d.pane == pane)
            .map(|d| d.at)
            .expect("the pane is drawn")
    };
    let cell = |o: (f32, f32), row: u32, col: u32| {
        (
            o.0 + (col as f32 - 1.0) * CELL_W + CELL_W / 2.0,
            o.1 + (row as f32 - 1.0) * CELL_H + CELL_H / 2.0,
        )
    };
    let first = origin(&f, 0);
    let other = origin(&f, second);
    for round in 0..2 {
        // The grid's first visible row depends on how the split laid the
        // pane out, so the claim is the copy's: it is the highlighted text of
        // the pane the drag was in, every time.
        hand_drag(&mut f, cell(first, 1, 1), cell(first, 1, 5));
        assert_eq!(f.app.selection_pane(), Some(0));
        assert_eq!(f.app.active_pane_index(), Some(0));
        let mine = selected_text(&mut f);
        assert!(!mine.is_empty() && !mine.contains("other"), "{mine:?}");
        assert_eq!(f.clipboard_text(), mine, "round {round}: {}", f.note());
        hand_drag(&mut f, cell(other, 1, 1), cell(other, 1, 5));
        assert_eq!(f.app.selection_pane(), Some(second));
        assert_eq!(f.app.active_pane_index(), Some(second));
        let theirs = selected_text(&mut f);
        assert_eq!(theirs, "other");
        assert_eq!(f.clipboard_text(), theirs, "round {round}: {}", f.note());
    }
}

// ---------------------------------------------------------------------------
// CODE-A-2: a selection belongs to the pane it was made in
// ---------------------------------------------------------------------------

/// A selection over the first five columns of the **first visible line** of
/// the pane the window is showing.
fn a_selection_over_the_first_line(
    app: &emuterra_ui::TerminalApp,
) -> emuterra_termcore::selection::Selection {
    use emuterra_termcore::selection::{Point, Selection, SelectionMode};
    let grid = app
        .active_session()
        .expect("a pane with a session")
        .terminal()
        .grid();
    let first = grid.line_id_of(grid.scrollback_len());
    Selection::of(
        grid,
        Point::new(first, 0),
        Point::new(first, 5),
        SelectionMode::Stream,
    )
}

/// Two panes of a split, each with text of its own: a copy from the wrong
/// pane cannot be mistaken for the right one.
fn two_panes_with_their_own_text() -> (Fixture, usize) {
    let mut f = a_window(&settings());
    assert!(
        f.app.split_pane(emuterra_ui::split::SplitAxis::Vertical),
        "the cut was made"
    );
    assert_eq!(f.app.pane_count(), 2);
    let _ = f.app.focus_pane(0);
    feed(&mut f.app, b"alpha text");
    let _ = f.app.focus_pane(1);
    feed(&mut f.app, b"other pane text");
    assert!(f.app.pane_contains(0, "alpha"), "the first pane's text");
    assert!(f.app.pane_contains(1, "other"), "the second pane's text");
    (f, 1)
}

/// Closing the pane a selection was made in leaves **no** selection: the pane
/// that took its place must not inherit the highlight, and `Ctrl+Shift+C`
/// must copy nothing.
#[test]
fn closing_a_pane_drops_or_reindexes_its_selection_without_selecting_the_survivor() {
    let (mut f, _second) = two_panes_with_their_own_text();
    // The selection is made in the **first** pane.
    let _ = f.app.focus_pane(0);
    let selection = a_selection_over_the_first_line(&f.app);
    f.app.set_selection(0, selection);
    assert_eq!(f.app.selection_pane(), Some(0));

    // That pane closes, and the other one takes its index.
    assert!(f.app.close_pane(0), "the pane was closed");
    assert_eq!(f.app.pane_count(), 1);

    assert!(
        f.app.selection().is_none(),
        "the pane that took its place inherited the selection"
    );
    assert_eq!(
        f.app.selection_pane(),
        None,
        "the selection still names a pane"
    );
    press(&mut f.app, ctrl_shift_c());
    assert!(
        f.clipboard_text().is_empty(),
        "the copy took the other pane's text: {:?}",
        f.clipboard_text()
    );
}

/// Closing a pane **above** the selected one keeps the selection on the same
/// pane — the pane moves down by one index, and the selection moves with it.
#[test]
fn closing_a_pane_above_keeps_the_selection_on_the_same_pane() {
    let (mut f, second) = two_panes_with_their_own_text();
    // The selection is made in the **second** pane.
    let _ = f.app.focus_pane(second);
    let selection = a_selection_over_the_first_line(&f.app);
    f.app.set_selection(second, selection);
    let selected = f.app.pane_id(second).expect("the pane's identity");

    // The pane above it closes, and the selected pane moves down by one.
    assert!(f.app.close_pane(0), "the pane above was closed");
    assert_eq!(
        f.app.pane_id(0),
        Some(selected),
        "the selected pane is left"
    );
    assert_eq!(
        f.app.selection_pane(),
        Some(0),
        "the selection stayed on the old index"
    );
    press(&mut f.app, ctrl_shift_c());
    assert_eq!(
        f.clipboard_text(),
        "other",
        "the copy did not take the selected pane's text: {}",
        f.note()
    );
}
