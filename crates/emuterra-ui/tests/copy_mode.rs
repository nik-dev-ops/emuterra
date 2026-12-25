//! **Copy mode in the window**.
//!
//! ## What this file proves
//!
//! This file is about the **window's** half of it:
//!
//! * the **chord** parses and enters the mode;
//! * **no key typed in copy mode reaches the program** — the mode is the
//!   window's own, so the program's keyboard mode was never changed and
//!   there is nothing to give back;
//! * with `terminal.copy_mode_keys` off, the chord belongs to the program
//!   again;
//! * `y` copies **the same text** the `Ctrl+Shift+C` chord copies — one
//!   copy, one door, one limit;
//! * `/` searches and `n` moves the cursor to the match;
//! * the **view follows the cursor** into the history;
//! * **leaving sends nothing**.
//!
//! ## How the keys are made
//!
//! Through the window's **own** path — [`emuterra_ui::TerminalApp::press`]
//! and [`emuterra_ui::TerminalApp::apply`] — and not through a function
//! that only the test calls. A test that drove a private "enter copy mode"
//! door would prove that the door works and not that the chord does.
//!
//! ## The bytes the program received
//!
//! Through a **recording transport** ([`emuterra_ui::transport::Transport`]):
//! "the key did not reach the program" is a claim about bytes, and a claim
//! about bytes cannot be checked by a test that cannot see them.

use std::io;
use std::sync::{Arc, Mutex};

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Bindings, CopyConfig};
use emuterra_ui::chrome::{ChromeConfig, RowKind, TreeRow};
use emuterra_ui::clipboard::{ClipError, Clipboard, MemoryClipboard};
use emuterra_ui::mouse::MouseConfig;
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

/// The text of the **history** this file scrolls back into.
///
/// Thirty lines, so that the terminal's history holds six of them and the
/// copy mode's cursor can go **into** the history — which is where "the view
/// follows the cursor" is a claim worth making.
const HISTORY: &str = "line one\r\nline two\r\nline three\r\nline four\r\nline five\r\n\
                       line six\r\nline seven\r\nline eight\r\nline nine\r\nline ten\r\n\
                       line eleven\r\nline twelve\r\nline thirteen\r\nline fourteen\r\n\
                       line fifteen\r\nline sixteen\r\nline seventeen\r\nline eighteen\r\n\
                       line nineteen\r\nline twenty\r\nline twenty-one\r\nline twenty-two\r\n\
                       line twenty-three\r\nline twenty-four\r\nline twenty-five\r\n\
                       line twenty-six\r\nline twenty-seven\r\nline twenty-eight\r\n\
                       line twenty-nine\r\nline thirty\r\n";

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
struct SharedClipboard(Arc<Mutex<MemoryClipboard>>);

impl Clipboard for SharedClipboard {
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
    emuterra_session::Settings::default()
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
    .with_copy_mode_keys(settings.bool_or_default("terminal.copy_mode_keys"))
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

/// Presses a key and **carries out** what it means.
///
/// The window's own two halves: `press` decides and `apply` does. A test
/// that only pressed the key would be testing the decision and not the mode.
fn press(app: &mut emuterra_ui::TerminalApp, key: Key) {
    if let Some(action) = app.press(key) {
        app.apply(action);
    }
}

/// A printable key.
fn typed(c: char) -> Key {
    Key {
        code: KeyCode::Char(c),
        ctrl: false,
        shift: c.is_uppercase(),
        alt: false,
    }
}

/// The **copy-mode chord** — `Ctrl+Shift+Space`.
fn chord() -> Key {
    Key {
        code: KeyCode::Char(' '),
        ctrl: true,
        shift: true,
        alt: false,
    }
}

/// The **copy** chord — `Ctrl+Shift+C`.
fn ctrl_shift_c() -> Key {
    Key {
        code: KeyCode::Char('C'),
        ctrl: true,
        shift: true,
        alt: false,
    }
}

/// Enters **copy mode**, through the chord.
fn enter(f: &mut Fixture) {
    press(&mut f.app, chord());
    assert!(
        f.app.copy_mode_is_on(),
        "the chord did not enter copy mode: {}",
        f.note()
    );
}

// ---------------------------------------------------------------------------
// The chord
// ---------------------------------------------------------------------------

/// The chord **parses** — the space bar is a key with a name, and a binding
/// that names it has to be printable back.
#[test]
fn ctrl_shift_space_parses() {
    let binding = emuterra_ui::app::parse_binding("ctrl+shift+space")
        .expect("the copy-mode chord is a sequence the parser holds");
    assert_eq!(
        binding.spec(),
        "ctrl+shift+space",
        "the chord reads back as it is written"
    );
    assert!(
        binding.matches(&chord()),
        "the parsed chord answers the press"
    );
    // And the **schema's** own default is the same chord.
    assert_eq!(
        emuterra_session::Settings::default().str_or_default("terminal.copy_mode_key"),
        "ctrl+shift+space",
        "the schema's default is the chord"
    );
}

/// The chord enters the mode, and the mode is the **window's** own.
#[test]
fn the_chord_enters_copy_mode() {
    let mut f = a_terminal(&settings());
    assert!(!f.app.copy_mode_is_on(), "the mode is off to begin with");
    enter(&mut f);
    assert!(f.app.copy_mode_is_on(), "the mode is on");
    assert_eq!(
        f.sent(),
        Vec::<u8>::new(),
        "the chord did not reach the program"
    );
}

/// With `terminal.copy_mode_keys` off, the chord belongs to the **program**
/// again — and the mode cannot be entered.
#[test]
fn copy_mode_keys_false_leaves_the_chord_to_the_program() {
    let mut cfg = settings();
    cfg.set("terminal.copy_mode_keys", "false")
        .expect("the schema takes the value");
    let mut f = a_terminal(&cfg);
    press(&mut f.app, chord());
    assert!(
        !f.app.copy_mode_is_on(),
        "the mode did not start with the switch off"
    );
    assert_eq!(
        f.sent(),
        vec![0x00],
        "the chord reached the program as Ctrl+Space"
    );
}

// ---------------------------------------------------------------------------
// The mode owns every key
// ---------------------------------------------------------------------------

/// **No** key typed in copy mode reaches the program.
///
/// A key that fell through to the shell would be a letter typed into the
/// program while a person was reading the scrollback.
#[test]
fn no_key_typed_in_copy_mode_reaches_the_program() {
    let mut f = a_terminal(&settings());
    enter(&mut f);
    // Every kind of key the mode can be given: letters, capitals, a control
    // chord, the arrows and the escape.
    for key in [
        typed('j'),
        typed('k'),
        typed('G'),
        typed('w'),
        typed('0'),
        typed('v'),
        Key {
            code: KeyCode::Char('u'),
            ctrl: true,
            shift: false,
            alt: false,
        },
        Key {
            code: KeyCode::Up,
            ctrl: false,
            shift: false,
            alt: false,
        },
        Key {
            code: KeyCode::Escape,
            ctrl: false,
            shift: false,
            alt: false,
        },
    ] {
        press(&mut f.app, key);
    }
    assert_eq!(
        f.sent(),
        Vec::<u8>::new(),
        "a key typed in copy mode reached the program"
    );
}

/// Leaving the mode sends **nothing** back.
///
/// The program's keyboard mode was never changed, so there is nothing to
/// restore: leaving is not a key the program ever saw.
#[test]
fn leaving_sends_nothing() {
    let mut f = a_terminal(&settings());
    enter(&mut f);
    press(&mut f.app, typed('j'));
    press(&mut f.app, typed('k'));
    press(&mut f.app, typed('q'));
    assert!(!f.app.copy_mode_is_on(), "the mode is off after `q`");
    assert_eq!(
        f.sent(),
        Vec::<u8>::new(),
        "leaving the mode sent something to the program"
    );
    // And `Esc` leaves it too.
    enter(&mut f);
    press(
        &mut f.app,
        Key {
            code: KeyCode::Escape,
            ctrl: false,
            shift: false,
            alt: false,
        },
    );
    assert!(!f.app.copy_mode_is_on(), "the mode is off after `Esc`");
    assert_eq!(
        f.sent(),
        Vec::<u8>::new(),
        "leaving the mode with `Esc` sent something to the program"
    );
}

// ---------------------------------------------------------------------------
// The copy
// ---------------------------------------------------------------------------

/// `y` copies **what the copy chord would copy**.
///
/// One copy, one door: the limit, the confirmation and the HTML are the
/// copy function's, and a second door would be two copies that could
/// disagree.
#[test]
fn y_copies_what_the_copy_key_would() {
    let mut f = a_terminal(&settings());
    enter(&mut f);
    // The cursor starts on the **newest** line of the buffer — the second
    // row of the text — and `v` starts a run of text there.
    press(&mut f.app, typed('v'));
    for _ in 0..4 {
        press(&mut f.app, typed('l'));
    }
    press(&mut f.app, typed('y'));

    let by_yank = f.clipboard_text();
    assert_eq!(
        by_yank, "secon",
        "`y` copied the five letters the cursor was over"
    );
    assert!(
        !f.app.copy_mode_is_on(),
        "`y` leaves the mode: the copy is the point of the mode"
    );

    // The **same text** through the copy chord, over a mouse selection of
    // the same five letters of the same row.
    let mut g = a_terminal(&settings());
    let from = g.point_in(2, 1);
    let to = g.point_in(2, 5);
    g.app.press_in_terminal(from);
    g.app.on_pointer_moved(to.0, to.1);
    g.app.on_button_released();
    press(&mut g.app, ctrl_shift_c());
    assert_eq!(
        g.clipboard_text(),
        by_yank,
        "`y` and the copy chord copied different things"
    );
}

/// `y` says **what it copied** — the copy's own sentence is the last word.
///
/// A sentence about the mode would be the last word otherwise, and "the mode
/// is over" is not what a person who pressed `y` wants to read.
#[test]
fn y_says_what_it_copied() {
    let mut f = a_terminal(&settings());
    enter(&mut f);
    press(&mut f.app, typed('v'));
    for _ in 0..4 {
        press(&mut f.app, typed('l'));
    }
    press(&mut f.app, typed('y'));
    assert!(
        f.note().contains("copied"),
        "the status strip says what was copied: {}",
        f.note()
    );
}

// ---------------------------------------------------------------------------
// The cursor
// ---------------------------------------------------------------------------

/// The **cursor** is drawn — one cell, on the row the cursor is on.
///
/// A cursor that is drawn on some other row is a cursor that lies, and a
/// cursor that is not drawn at all is a mode nobody can see.
#[test]
fn the_cursor_is_drawn_on_its_row() {
    let mut f = a_terminal(&settings());
    enter(&mut f);
    press(&mut f.app, typed('j'));
    let cursor = f.app.copy_mode_cursor().expect("the mode has a cursor");
    let highlights = f.app.copy_mode_cursor_highlight(0);
    assert_eq!(
        highlights.len(),
        1,
        "the cursor is one cell and one cell only"
    );
    let cell = highlights[0];
    assert_eq!(cell.start, cursor.col, "the cell is the cursor's column");
    assert_eq!(cell.end, cursor.col + 1, "and it is one cell wide");

    // And it is on the **row** the cursor is on.
    let grid = f
        .app
        .active_session()
        .expect("a pane with a session")
        .terminal()
        .grid();
    let index = (cursor.line.0 - grid.first_line_id().0) as usize;
    let row = index - grid.scrollback_len();
    assert_eq!(cell.row as usize, row, "the cell is on the cursor's row");
}

// ---------------------------------------------------------------------------
// The search
// ---------------------------------------------------------------------------
/// `/` searches and `n` moves the **cursor** to the match.
///
/// The copy mode's search is the window's own engine: `/` opens the
/// scrollback search bar, the needle is typed there, and `n` moves among
/// the matches the search found.
#[test]
fn slash_searches_and_n_moves_the_cursor_to_the_match() {
    let mut f = a_terminal(&settings());
    enter(&mut f);
    press(&mut f.app, typed('/'));
    assert!(
        f.app.search_is_open(),
        "the search bar is open: the mode's search is the window's search"
    );
    for c in "second".chars() {
        press(&mut f.app, typed(c));
    }
    press(
        &mut f.app,
        Key {
            code: KeyCode::Enter,
            ctrl: false,
            shift: false,
            alt: false,
        },
    );
    let matches = f.app.search_matches().len();
    assert_eq!(matches, 1, "the search found the one `second`");

    // The cursor is on the match — the second row, at its first column.
    let cursor = f.app.copy_mode_cursor().expect("the mode has a cursor");
    assert_eq!(cursor.col, 0, "the cursor is at the start of the match");
    let grid = f
        .app
        .active_session()
        .expect("a pane with a session")
        .terminal()
        .grid();
    let line = grid.line(cursor.line).expect("the cursor is on a line");
    let text: String = line.cells().iter().map(|c| c.ch()).collect();
    assert!(
        text.trim_start().starts_with("second"),
        "the cursor is on the match's line: {text:?}"
    );

    // And `n` moves it among the matches — here there is one, so it stays.
    press(&mut f.app, typed('n'));
    let after = f.app.copy_mode_cursor().expect("the mode has a cursor");
    assert_eq!(after, cursor, "`n` kept the cursor on the match");
}

// ---------------------------------------------------------------------------
// The view follows the cursor
// ---------------------------------------------------------------------------

/// The **view follows the cursor** into the history.
///
/// The machine does not scroll: it moves a cursor over the history, and the
/// window owns the view — so a cursor the view does not show is a cursor
/// nobody can see.
#[test]
fn the_view_follows_the_cursor_into_the_history() {
    let mut f = a_window(&settings());
    feed(&mut f.app, HISTORY.as_bytes());
    let before = f.app.pane_viewport_top(0);
    assert_eq!(before, 0, "the view starts at the live bottom");

    enter(&mut f);
    // Up, far enough to leave the screen and go into the history.
    for _ in 0..30 {
        press(&mut f.app, typed('k'));
    }
    let after = f.app.pane_viewport_top(0);
    assert!(
        after > 0,
        "the view followed the cursor into the history (viewport_top is {after})"
    );
}

// ---------------------------------------------------------------------------
// The help
// ---------------------------------------------------------------------------

/// The help panel lists the mode's **own** keys.
///
/// The table is the machine's (`COPY_MODE_KEYS`) and the sentences are in the
/// catalogue — the words a person reads are in the catalogues with the rest.
#[test]
fn the_help_lists_the_copy_mode_keys() {
    let rows = emuterra_ui::help_page::binding_lines(
        &Bindings::from_settings(&settings()).expect("bindings"),
    );
    let text: Vec<String> = rows.clone();
    let all = text.join("\n");
    assert!(all.contains("Copy mode"), "the help names the mode:\n{all}");
    assert!(
        all.contains("h j k l"),
        "the help lists the mode's keys:\n{all}"
    );
    assert!(
        all.contains("Ctrl+Shift+Space"),
        "the help prints this person's chord:\n{all}"
    );
    // And every key of the machine's table is in the panel.
    for row in emuterra_ui::copy_mode::COPY_MODE_KEYS {
        assert!(
            all.contains(row.keys),
            "the help does not list `{}`:\n{all}",
            row.keys
        );
    }
}

/// Every **action** of the machine's table is a key of the **catalogue**.
///
/// The sentences a person reads are in `assets/i18n/*.ftl`, and a key that
/// no catalogue has is a panel that shows the key itself.
#[test]
fn every_copy_mode_action_is_in_the_catalogue() {
    for row in emuterra_ui::copy_mode::COPY_MODE_KEYS {
        let text = emuterra_session::i18n::translate(row.action);
        assert_ne!(
            text, row.action,
            "the catalogue does not have `{}`",
            row.action
        );
    }
}
