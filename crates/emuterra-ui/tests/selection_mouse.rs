//! Selecting with the mouse.
//!
//! ## What this file proves
//!
//! The **decisions** are the model's and the window's (`app.rs`); what this
//! file proves is the half that touches a real grid: a drag makes a selection, `Alt`
//! makes a rectangle, a double click makes a word, a triple click makes a line, a
//! program that asked for the mouse keeps it, and a selection that stopped meaning what
//! it meant is **dropped** rather than moved.
//!
//! ## How the gestures are made
//!
//! Through the window's **own** path — [`emuterra_ui::TerminalApp::press_in_terminal`],
//! [`emuterra_ui::TerminalApp::on_pointer_moved`] and
//! [`emuterra_ui::TerminalApp::on_button_released`] — and not through a
//! function that only the test calls. A test that drove a private "make a
//! selection" door would prove that the door works and not that the mouse
//! does.
//!
//! ## The bytes the program received
//!
//! "The program received no mouse report" is a claim about bytes, and a claim about
//! bytes cannot be checked by a test that cannot see them.

use std::io;
use std::sync::{Arc, Mutex};

use emuterra_ui::app::Bindings;
use emuterra_ui::chrome::{ChromeConfig, RowKind, TreeRow};
use emuterra_ui::mouse::{Button, MouseConfig, SelectionDrag};
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

/// The window this file draws at.
const WINDOW: (u32, u32) = (900, 700);

/// The cell the test face draws with: `RenderMetrics::for_test`'s own numbers.
const CELL_W: f32 = 8.0;
const CELL_H: f32 = 16.0;

/// The text this file's terminal holds.
///
/// Two rows and nothing else: the first is a **word** with the characters the
/// schema joins (`web-1.example.com`), the second is a plain line, so a
/// selection that covers both rows can be told apart from one that covers one.
const TEXT: &str = "alpha web-1.example.com\r\nsecond line";

/// A transport that keeps every byte the window writes to the program.
struct Recorder {
    written: Arc<Mutex<Vec<u8>>>,
}

impl Transport for Recorder {
    /// Nothing to read: the program in this file never says anything.
    ///
    /// `WouldBlock` and not `Ok(0)`: a zero-length read is the **end** of the
    /// stream, and a session that ended is a different state from a session
    /// that has nothing to say yet.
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

/// The application under test, and the bytes the program received.
struct Fixture {
    app: emuterra_ui::TerminalApp,
    written: Arc<Mutex<Vec<u8>>>,
}

impl Fixture {
    /// The bytes the program has received, and the recorder is emptied.
    fn take(&self) -> Vec<u8> {
        let mut guard = self.written.lock().expect("the recorder's lock");
        std::mem::take(&mut *guard)
    }

    /// The bytes the program has received, without emptying the recorder.
    fn bytes(&self) -> Vec<u8> {
        self.written.lock().expect("the recorder's lock").clone()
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

    /// The text the window's selection holds.
    fn selected_text(&self) -> Option<String> {
        let selection = self.app.selection()?;
        let pane = self.app.selection_pane()?;
        let grid = self.app.active_session().map(|s| s.terminal().grid())?;
        let _ = pane;
        Some(selection.text(grid))
    }
}

/// The application, over a recording transport, with one frame drawn.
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
    .with_tree(
        vec![TreeRow {
            depth: 0,
            label: "PROD".to_string(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        }],
        "hosts".to_string(),
    );
    // One frame: without it there is no hit map, and "the press was over the
    // terminal band" is a question nothing can answer.
    app.refresh_hits(WINDOW);
    Fixture { app, written }
}

/// The settings this file builds on.
fn settings() -> emuterra_session::Settings {
    emuterra_session::Settings::default()
}

/// The application with the text in it.
fn a_terminal(settings: &emuterra_session::Settings) -> Fixture {
    let mut f = a_window(settings);
    f.app
        .active_session_mut()
        .expect("a pane with a session")
        .terminal_mut()
        .advance(TEXT.as_bytes());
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

/// The click — a press and a release with **no** motion between them.
fn click(f: &mut Fixture, at: (f32, f32)) {
    f.app.press_in_terminal(at);
    f.app.on_button_released();
}

// ---------------------------------------------------------------------------
// The drag
// ---------------------------------------------------------------------------

/// A plain drag is a **stream** of text.
#[test]
fn a_drag_selects_a_stream() {
    let mut f = a_terminal(&settings());
    let from = f.point_in(1, 1);
    let to = f.point_in(1, 6);
    drag(&mut f, from, to);
    let selection = f.app.selection().expect("the drag made a selection");
    assert_eq!(
        selection.mode,
        emuterra_termcore::selection::SelectionMode::Stream,
        "a plain drag is a stream"
    );
    assert_eq!(
        f.selected_text().as_deref(),
        Some("alpha"),
        "the drag covered the five letters of `alpha`"
    );
}

/// `Alt`+drag is the **rectangle**.
#[test]
fn alt_drag_selects_a_block() {
    let mut f = a_terminal(&settings());
    f.app.set_mods(winit::keyboard::ModifiersState::ALT);
    let from = f.point_in(1, 2);
    let to = f.point_in(2, 4);
    drag(&mut f, from, to);
    let selection = f.app.selection().expect("the drag made a selection");
    assert_eq!(
        selection.mode,
        emuterra_termcore::selection::SelectionMode::Block,
        "`Alt`+drag is a rectangle"
    );
    // The rectangle is the **same columns of every row**: `lph` of the first
    // row and `eco` of the second. A stream would have taken the rest of the
    // first row and the beginning of the second.
    assert_eq!(
        f.selected_text().as_deref(),
        Some("lph\neco"),
        "the rectangle is the same columns of both rows"
    );
}

/// The setting swaps what a **plain** drag does — and `Alt` still gives the
/// other one.
#[test]
fn the_setting_swaps_the_plain_drag() {
    let mut cfg = settings();
    cfg.set("terminal.selection_drag", "block")
        .expect("the schema takes the value");
    let mut f = a_terminal(&cfg);
    let from = f.point_in(1, 2);
    let to = f.point_in(2, 4);
    drag(&mut f, from, to);
    let selection = f.app.selection().expect("the drag made a selection");
    assert_eq!(
        selection.mode,
        emuterra_termcore::selection::SelectionMode::Block,
        "the setting made the plain drag a rectangle"
    );

    // And `Alt` gives the **other** one: a stream.
    let mut f = a_terminal(&cfg);
    f.app.set_mods(winit::keyboard::ModifiersState::ALT);
    let from = f.point_in(1, 2);
    let to = f.point_in(2, 4);
    drag(&mut f, from, to);
    let selection = f.app.selection().expect("the drag made a selection");
    assert_eq!(
        selection.mode,
        emuterra_termcore::selection::SelectionMode::Stream,
        "`Alt` always gives the other mode"
    );
}

/// The mouse configuration reads the setting, so the window and the schema
/// cannot disagree about what a plain drag does.
#[test]
fn the_mouse_configuration_reads_the_drag_setting() {
    let mut cfg_settings = settings();
    cfg_settings
        .set("terminal.selection_drag", "block")
        .expect("the schema takes the value");
    let cfg = MouseConfig::from_settings(&cfg_settings);
    assert_eq!(
        cfg.selection_drag,
        SelectionDrag::Block,
        "the setting reached the mouse configuration"
    );
    assert_eq!(
        MouseConfig::from_settings(&settings()).selection_drag,
        SelectionDrag::Stream,
        "and the default is a stream"
    );
}

// ---------------------------------------------------------------------------
// The clicks
// ---------------------------------------------------------------------------

/// A **double click** selects a word — and the word is the one the schema's
/// joining characters make.
#[test]
fn a_double_click_selects_a_word() {
    let mut f = a_terminal(&settings());
    // The click is on `example`, in the middle of `web-1.example.com`.
    let at = f.point_in(1, 14);
    f.app.press_in_terminal(at);
    f.app.on_button_released();
    f.app.press_in_terminal(at);
    f.app.on_button_released();
    assert_eq!(
        f.selected_text().as_deref(),
        Some("web-1.example.com"),
        "the double click took the whole name, dots and dashes included"
    );
}

/// A **triple click** selects the whole line.
#[test]
fn a_triple_click_selects_the_line() {
    let mut f = a_terminal(&settings());
    let at = f.point_in(1, 3);
    for _ in 0..3 {
        f.app.press_in_terminal(at);
        f.app.on_button_released();
    }
    let selection = f
        .app
        .selection()
        .expect("the triple click made a selection");
    assert_eq!(
        selection.mode,
        emuterra_termcore::selection::SelectionMode::Line,
        "a triple click selects the line"
    );
    assert_eq!(
        f.selected_text().as_deref(),
        Some(TEXT.split("\r\n").next().expect("a first row")),
        "the whole first row"
    );
}

// ---------------------------------------------------------------------------
// The program that asked for the mouse
// ---------------------------------------------------------------------------

/// Turns the mouse reporting **on** in the terminal: mode `1000` and the SGR
/// encoding `1006`.
fn mouse_mode_on(app: &mut emuterra_ui::TerminalApp) {
    feed(app, b"\x1b[?1006h\x1b[?1000h");
}

/// A program that has the mouse **keeps** it: a drag in the terminal selects
/// nothing, and the program gets the report.
#[test]
fn a_drag_in_a_mouse_reporting_program_selects_nothing_without_the_bypass() {
    let mut f = a_terminal(&settings());
    mouse_mode_on(&mut f.app);
    let from = f.point_in(1, 1);
    let to = f.point_in(1, 6);
    // The press goes to the program — the window's own handling does not run.
    assert!(
        f.app.on_pointer_press(Button::Left, from),
        "the program did not take the press"
    );
    // And even if the window's own path is asked, it refuses: the program has
    // the mouse.
    f.app.press_in_terminal(from);
    f.app.on_pointer_moved(to.0, to.1);
    f.app.on_button_released();
    assert!(
        f.app.selection().is_none(),
        "the window selected while the program had the mouse"
    );
    assert!(
        !f.take().is_empty(),
        "and the program received no mouse report at all"
    );
}

/// The **bypass** gives the pointer back: the drag selects and the program is
/// told nothing.
#[test]
fn a_bypassed_drag_selects_and_reports_nothing() {
    let mut f = a_terminal(&settings());
    mouse_mode_on(&mut f.app);
    f.app.set_mods(winit::keyboard::ModifiersState::SHIFT);
    let from = f.point_in(1, 1);
    let to = f.point_in(1, 6);
    assert!(
        !f.app.on_pointer_press(Button::Left, from),
        "the program took the press even though the bypass was held"
    );
    drag(&mut f, from, to);
    assert_eq!(
        f.selected_text().as_deref(),
        Some("alpha"),
        "the bypassed drag selected the text"
    );
    assert!(
        f.bytes().is_empty(),
        "the program was told about the drag: {:?}",
        f.bytes()
    );
}

// ---------------------------------------------------------------------------
// What clears a selection
// ---------------------------------------------------------------------------

/// A click without a drag **clears** the selection.
#[test]
fn a_click_without_a_drag_clears_the_selection() {
    let mut f = a_terminal(&settings());
    let from = f.point_in(1, 1);
    let to = f.point_in(1, 6);
    drag(&mut f, from, to);
    assert!(f.app.selection().is_some(), "the drag made a selection");
    let at = f.point_in(1, 12);
    click(&mut f, at);
    assert!(
        f.app.selection().is_none(),
        "the click left the selection where it was"
    );
}

/// **Typing does not** clear the selection: a person who selected something
/// and pressed a key may still want to copy it.
#[test]
fn typing_keeps_the_selection() {
    let mut f = a_terminal(&settings());
    let from = f.point_in(1, 1);
    let to = f.point_in(1, 6);
    drag(&mut f, from, to);
    assert!(f.app.selection().is_some(), "the drag made a selection");
    let key = emuterra_ui::app::key_from(
        winit::keyboard::Key::Character("x".into()),
        winit::keyboard::ModifiersState::empty(),
    );
    f.app.press(key);
    assert!(
        f.app.selection().is_some(),
        "typing took the selection away"
    );
}

/// A **reflow** drops the selection instead of moving it: the rows were
/// re-laid, so the ids name other text.
#[test]
fn a_reflow_drops_the_selection_instead_of_moving_it() {
    let mut f = a_terminal(&settings());
    let from = f.point_in(1, 1);
    let to = f.point_in(1, 6);
    drag(&mut f, from, to);
    assert!(f.app.selection().is_some(), "the drag made a selection");
    // A **width** change: the rows are re-laid and the ids move.
    f.app
        .active_session_mut()
        .expect("a pane with a session")
        .terminal_mut()
        .resize(40, 24);
    assert!(
        f.app.selection().is_none(),
        "the selection survived a reflow and now names other text"
    );
}

/// The **alternate screen** drops the selection: the rows it named belong to
/// another buffer.
#[test]
fn the_alternate_screen_drops_the_selection() {
    let mut f = a_terminal(&settings());
    let from = f.point_in(1, 1);
    let to = f.point_in(1, 6);
    drag(&mut f, from, to);
    assert!(f.app.selection().is_some(), "the drag made a selection");
    feed(&mut f.app, b"\x1b[?1049h");
    assert!(
        f.app.selection().is_none(),
        "the selection survived the switch to the alternate screen"
    );
}

// ---------------------------------------------------------------------------
// The drawing
// ---------------------------------------------------------------------------

/// The selection is drawn as a **background override** over exactly the cells
/// it covers, in `terminal.selection_color`.
#[test]
fn the_selection_is_drawn_in_the_selection_colour() {
    let mut f = a_terminal(&settings());
    let from = f.point_in(1, 1);
    let to = f.point_in(1, 6);
    drag(&mut f, from, to);
    let selection = f.app.selection().expect("the drag made a selection");
    let grid = f
        .app
        .active_session()
        .expect("a pane with a session")
        .terminal()
        .grid();
    let colour = f.app.metrics.selection_color;
    let highlights = emuterra_ui::app::selection_highlights(grid, &selection, colour);
    assert_eq!(
        highlights.len(),
        1,
        "the selection covers one row, and the row is the one the drag was on"
    );
    let h = highlights[0];
    assert_eq!(h.row, 0, "the first row of the grid");
    assert_eq!(
        (h.start, h.end),
        (0, 6),
        "the five letters and the cell after"
    );
    assert_eq!(h.bg, colour, "in the selection's own colour");
    assert_eq!(h.fg, None, "and the cell keeps its own text colour");
}
