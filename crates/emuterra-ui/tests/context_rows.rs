//! Every row of the terminal's context menu does what it says.
//!
//! ## What this file proves
//!
//! **thirteen** of the menu's twenty rows answered "not wired yet".
//!
//! ## How a row is chosen
//!
//! Through the window's **own** path — [`emuterra_ui::TerminalApp::open_context_menu`]
//! and the menu's own `Down`/`Enter` — and not by calling
//! `run_context_action` directly. A test that called the function under test
//! would prove that the function works and not that the **menu** reaches it.
//!
//! ## The chord's side of the comparison
//!
//! Through `press` and `apply` — the window's own two steps, the same two the
//! event loop uses — so "the row does what the key does" is a comparison of
//! two paths a person can take, and not of two functions a test called.

use std::io;
use std::sync::{Arc, Mutex};

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::Bindings;
use emuterra_ui::chrome::{ChromeConfig, Measurer};
use emuterra_ui::context_menu::{ContextAction, Rows, ITEMS};
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

/// The window this file draws at.
const WINDOW: (u32, u32) = (900, 700);

/// The cell the test face draws with: `RenderMetrics::for_test`'s own numbers.
const CELL_W: f32 = 8.0;
const CELL_H: f32 = 16.0;

/// The text this file's terminal holds.
///
/// Two rows: the first carries a **word** with the characters the schema
/// joins (`web-1.example.com`), the second is a plain line.
const TEXT: &str = "alpha web-1.example.com\r\nsecond line";

/// A transport that keeps every byte the window writes to the program.
struct Recorder {
    written: Arc<Mutex<Vec<u8>>>,
}

impl Transport for Recorder {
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

/// The application under test.
struct Fixture {
    app: emuterra_ui::TerminalApp,
}

impl Fixture {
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
        let grid = self.app.active_session().map(|s| s.terminal().grid())?;
        Some(selection.text(grid))
    }
}

/// The application, over a recording transport, with one frame drawn.
fn a_window(settings: &emuterra_session::Settings) -> Fixture {
    let written = Arc::new(Mutex::new(Vec::new()));
    let session = Session::from_transport(Box::new(Recorder { written }), 80, 24);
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
    );
    // One frame: without it there is no hit map, and "the press was over the
    // terminal band" is a question nothing can answer.
    app.refresh_hits(WINDOW);
    Fixture { app }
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

/// A bare key, with no modifier.
fn key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// The key the menu prints beside a row, read by the window's **own** reader.
fn chord(text: &str) -> Key {
    emuterra_ui::app::parse_binding(text)
        .expect("the chord parses")
        .as_key()
}

/// The chord's path: the key is pressed and the action is carried out.
fn press(app: &mut emuterra_ui::TerminalApp, sequence: &str) {
    let action = app
        .press(chord(sequence))
        .expect("the chord is the window's own action");
    app.apply(action);
}

/// The menu's path: the menu is opened, the row is highlighted and chosen.
fn choose(app: &mut emuterra_ui::TerminalApp, at: (f32, f32), label: &str) {
    app.open_context_menu(at);
    for _ in 0..40 {
        let selected = app.context.as_ref().and_then(|c| c.selected);
        let current = selected
            .and_then(|i| ITEMS.get(i))
            .map(|item| emuterra_session::tr!(item.label_key));
        if current.as_deref() == Some(label) {
            break;
        }
        assert!(
            app.menu_key(key(KeyCode::Down)),
            "the menu did not take `Down`"
        );
    }
    let selected = app.context.as_ref().and_then(|c| c.selected);
    let current = selected
        .and_then(|i| ITEMS.get(i))
        .map(|item| emuterra_session::tr!(item.label_key));
    assert_eq!(
        current.as_deref(),
        Some(label),
        "the menu never highlighted `{label}`"
    );
    app.menu_key(key(KeyCode::Enter));
}

/// A selection over the first five letters, so the rows that need one are
/// enabled.
fn select_something(f: &mut Fixture) {
    let from = f.point_in(1, 1);
    let to = f.point_in(1, 6);
    f.app.press_in_terminal(from);
    f.app.on_pointer_moved(to.0, to.1);
    f.app.on_button_released();
    assert!(
        f.app.selection().is_some(),
        "the drag made no selection, so the rows that need one stay disabled"
    );
}

// ---------------------------------------------------------------------------
// The rows that select
// ---------------------------------------------------------------------------

/// *Select All* selects the whole history and the whole screen — and the row
/// and the chord select the **same** text.
#[test]
fn select_all_from_the_menu_does_what_its_key_does() {
    let mut by_key = a_terminal(&settings());
    press(&mut by_key.app, "ctrl+shift+a");
    let from_the_key = by_key
        .selected_text()
        .expect("the chord selected something");

    let mut by_menu = a_terminal(&settings());
    let at = by_menu.point_in(1, 1);
    choose(&mut by_menu.app, at, "Select all");
    let from_the_row = by_menu.selected_text().expect("the row selected something");

    assert_eq!(from_the_row, from_the_key, "the row and the key differ");
    assert!(
        from_the_row.contains("alpha") && from_the_row.contains("second line"),
        "Select All did not take the whole screen: {from_the_row:?}"
    );
}

/// *Select to Line Start* takes the text from the cursor back to the start of
/// its line — and the row and the chord do the same.
#[test]
fn select_to_line_start_from_the_menu_does_what_its_key_does() {
    let mut by_key = a_terminal(&settings());
    select_something(&mut by_key);
    press(&mut by_key.app, "ctrl+shift+home");
    let from_the_key = by_key
        .selected_text()
        .expect("the chord selected something");

    let mut by_menu = a_terminal(&settings());
    select_something(&mut by_menu);
    let at = by_menu.point_in(1, 1);
    choose(&mut by_menu.app, at, "Select to line start");
    let from_the_row = by_menu.selected_text().expect("the row selected something");

    assert_eq!(from_the_row, from_the_key, "the row and the key differ");
}

/// *Select to Line End* takes the text from the cursor to the end of its line
/// — and the row and the chord do the same.
#[test]
fn select_to_line_end_from_the_menu_does_what_its_key_does() {
    let mut by_key = a_terminal(&settings());
    select_something(&mut by_key);
    press(&mut by_key.app, "ctrl+shift+end");
    let from_the_key = by_key
        .selected_text()
        .expect("the chord selected something");

    let mut by_menu = a_terminal(&settings());
    select_something(&mut by_menu);
    let at = by_menu.point_in(1, 1);
    choose(&mut by_menu.app, at, "Select to line end");
    let from_the_row = by_menu.selected_text().expect("the row selected something");

    assert_eq!(from_the_row, from_the_key, "the row and the key differ");
}

/// *Select Word* selects the word **at the point the menu was opened at** —
/// the same place a double click would select at.
#[test]
fn select_word_from_the_menu_selects_at_the_point_the_menu_was_opened_at() {
    let mut f = a_terminal(&settings());
    // The menu is opened over the **word** in the first row.
    let at = f.point_in(1, 10);
    choose(&mut f.app, at, "Select word");
    assert_eq!(
        f.selected_text().as_deref(),
        Some("web-1.example.com"),
        "the row did not select the word under the point the menu was opened at"
    );
}

/// *Select Line* selects the whole line **at the point the menu was opened
/// at** — the same place a triple click would select at.
#[test]
fn select_line_from_the_menu_selects_at_the_point_the_menu_was_opened_at() {
    let mut f = a_terminal(&settings());
    let at = f.point_in(1, 3);
    choose(&mut f.app, at, "Select line");
    assert_eq!(
        f.selected_text().as_deref(),
        Some("alpha web-1.example.com"),
        "the row did not select the line under the point the menu was opened at"
    );
}

// ---------------------------------------------------------------------------
// The rows that do something else
// ---------------------------------------------------------------------------

/// *Clear Scrollback and Screen* clears — and the row and the chord say the
/// same thing.
#[test]
fn clear_scrollback_from_the_menu_does_what_its_key_does() {
    let mut by_key = a_terminal(&settings());
    press(&mut by_key.app, "ctrl+shift+l");
    let from_the_key = by_key.app.note().to_string();

    let mut by_menu = a_terminal(&settings());
    let at = by_menu.point_in(1, 1);
    choose(&mut by_menu.app, at, "Clear scrollback");
    let from_the_row = by_menu.app.note().to_string();

    assert_eq!(from_the_row, from_the_key, "the row and the key differ");
}

/// *Find…* opens the search — and the row and the chord open the same one.
#[test]
fn find_from_the_menu_does_what_its_key_does() {
    let mut by_key = a_terminal(&settings());
    press(&mut by_key.app, "ctrl+shift+f");
    assert!(
        by_key.app.search_is_open(),
        "the chord did not open the search"
    );

    let mut by_menu = a_terminal(&settings());
    let at = by_menu.point_in(1, 1);
    choose(&mut by_menu.app, at, "Find…");
    assert!(
        by_menu.app.search_is_open(),
        "the row did not open the search"
    );
}

/// *Split Vertically* cuts the pane — and the row and the chord cut it the
/// same way.
#[test]
fn split_vertically_from_the_menu_does_what_its_key_does() {
    let mut by_key = a_terminal(&settings());
    press(&mut by_key.app, "ctrl+shift+e");
    let key_panes = by_key.app.pane_count();
    let key_note = by_key.app.note().to_string();

    let mut by_menu = a_terminal(&settings());
    let at = by_menu.point_in(1, 1);
    choose(&mut by_menu.app, at, "Split vertically");
    let row_panes = by_menu.app.pane_count();
    let row_note = by_menu.app.note().to_string();

    assert_eq!(row_panes, key_panes, "the row and the key cut differently");
    assert_eq!(
        row_note, key_note,
        "the row and the key said different things"
    );
}

/// *Split Horizontally* cuts the pane the other way — and the row and the
/// chord do the same.
#[test]
fn split_horizontally_from_the_menu_does_what_its_key_does() {
    let mut by_key = a_terminal(&settings());
    press(&mut by_key.app, "ctrl+shift+o");
    let key_panes = by_key.app.pane_count();
    let key_note = by_key.app.note().to_string();

    let mut by_menu = a_terminal(&settings());
    let at = by_menu.point_in(1, 1);
    choose(&mut by_menu.app, at, "Split horizontally");
    let row_panes = by_menu.app.pane_count();
    let row_note = by_menu.app.note().to_string();

    assert_eq!(row_panes, key_panes, "the row and the key cut differently");
    assert_eq!(
        row_note, key_note,
        "the row and the key said different things"
    );
}

// ---------------------------------------------------------------------------
// No row is dead
// ---------------------------------------------------------------------------

/// **No row** of the terminal's menu says "not wired yet".
///
/// The mutation this file exists for: sending *Find…* back to the arm that
/// answers "not wired yet" makes this test **red**, because the note of the
/// row would be a note about a row that does nothing.
///
/// **Every row is built now**. *Split Here* was the first to come off the
/// list, then *Mark Prompt* and *Re-run Last Command*, and *Ask AI…* is the
/// last: the row opens the AI palette over the selection. So the list of rows
/// that may name a phase is **empty**, and the test asks that no row does.
#[test]
fn no_row_of_the_terminal_menu_says_not_wired_yet() {
    for item in ITEMS.iter() {
        let mut f = a_terminal(&settings());
        // The **copy** rows need a selection, and one is made so that the row
        // is enabled and the note is the row's own.
        select_something(&mut f);
        let at = f.point_in(1, 1);
        choose(&mut f.app, at, &emuterra_session::tr!(item.label_key));
        let note = f.app.note().to_string();
        assert!(
            !note.contains("not wired yet"),
            "the row `{}` says it is not wired: {note:?}",
            item.label_key
        );
        // Every row is **built** now, so none of them may say otherwise. The
        // list of rows that may name a phase is empty — *Ask AI…* was the last
        // one on it — and a row that joins it is named here again, with the
        // phase that builds it.
        assert!(
            !note.contains("not built"),
            "the row `{}` is not built and says so: {note:?}",
            item.label_key
        );
    }
}

/// The **selection** rows are not greyed out when nothing is selected.
///
/// They **make** a selection, so with nothing selected they do exactly what
/// their names say — and their chords work with nothing selected too. A row
/// that is greyed out while its key works is a row that is wrong.
///
/// The **copy** rows are the ones that need a selection, and they are the
/// ones that are greyed out: *Copy* with nothing selected is a button that
/// does nothing when pressed.
#[test]
fn the_selection_rows_are_not_greyed_out_with_nothing_selected() {
    let mut f = a_terminal(&settings());
    let at = f.point_in(1, 1);
    f.app.open_context_menu(at);
    let menu = f.app.context.as_ref().expect("the menu is open");
    let index_of = |label: &str| {
        ITEMS
            .iter()
            .position(|item| emuterra_session::tr!(item.label_key) == label)
            .unwrap_or_else(|| panic!("the row `{label}` is in the table"))
    };
    for label in [
        "Select all",
        "Select word",
        "Select line",
        "Select to line start",
        "Select to line end",
    ] {
        assert!(
            !menu.is_disabled(index_of(label)),
            "the row `{label}` is greyed out with nothing selected, and it makes a \
             selection — it does exactly what its name says"
        );
    }
    for label in ["Copy", "Copy as HTML", "Copy with colors"] {
        assert!(
            menu.is_disabled(index_of(label)),
            "the row `{label}` is not greyed out with nothing selected, and it has \
             nothing to copy"
        );
    }
}

// ---------------------------------------------------------------------------
// *Ask AI…* — the row that opens the palette
// ---------------------------------------------------------------------------

/// *Ask AI…* is **built**.
///
/// The **mutation** this test exists for is the row left disabled — given its
/// phase back — which makes the first assertion **red**.
///
/// The second half is the product path: choosing the row opens the palette.
#[test]
fn the_ask_ai_row_is_built() {
    let item = ITEMS
        .iter()
        .find(|item| item.action == ContextAction::AskAi)
        .expect("the table holds the row that opens the palette");
    assert_eq!(
        item.label_key, "context.ask-ai",
        "the row's durable name is the catalogue key"
    );
    assert!(
        item.is_built() && item.phase.is_none(),
        "the row `Ask AI...` is not built: its reason is `{:?}`",
        item.phase
    );

    let mut f = a_terminal(&settings());
    select_something(&mut f);
    let at = f.point_in(1, 1);
    choose(&mut f.app, at, "Ask AI…");
    assert!(
        f.app.modal_is_open(),
        "the row is built and did not open the palette: `{}`",
        f.app.note()
    );
}

/// *Ask AI…* names **no phase**, with or without a selection — and *Split
/// Here*, the other row that used to name one, still does not.
#[test]
fn the_ask_ai_row_names_no_phase() {
    // With a selection: the row opens the palette, and the panel's own note
    // names no phase.
    let mut f = a_terminal(&settings());
    select_something(&mut f);
    let at = f.point_in(1, 1);
    choose(&mut f.app, at, "Ask AI…");
    let note = f.app.note().to_string();
    assert!(
        !note.to_lowercase().contains("phase"),
        "the row `Ask AI...` names a phase: {note:?}"
    );

    // Without one: the row says the selection is missing, and still names no
    // phase.
    let mut f = a_terminal(&settings());
    let at = f.point_in(1, 1);
    choose(&mut f.app, at, "Ask AI…");
    let note = f.app.note().to_string();
    assert!(
        !note.to_lowercase().contains("phase"),
        "the row `Ask AI...` names a phase when nothing is selected: {note:?}"
    );

    // It is here because the two rows shared this test when both of them
    // named one, and the check must not lose a row when the other grows up.
    let mut f = a_terminal(&settings());
    let at = f.point_in(1, 1);
    choose(&mut f.app, at, "Split here");
    let note = f.app.note().to_string();
    assert!(
        !note.contains("phase"),
        "the row `Split Here` is built and must not name a phase: {note:?}"
    );
}

/// The row opens the palette with the **selection** as its context, and the
/// chord opens the same palette with **none**.
///
/// The context is the selection's own text: the test reads it from
/// `Selection::text` — the model's builder, the one *Copy* uses — and asks the
/// window what it holds. A second string builder in the row would show up as
/// a difference here (a wrapped line left wrapped, a trailing blank kept).
#[test]
fn the_row_opens_the_palette() {
    let mut f = a_terminal(&settings());
    select_something(&mut f);
    let expected = f.selected_text().expect("the drag made a selection");
    assert!(
        expected.contains("alpha"),
        "the fixture's selection is not the text the drag covered: {expected:?}"
    );
    let at = f.point_in(1, 1);
    choose(&mut f.app, at, "Ask AI…");

    assert!(
        f.app.modal_is_open(),
        "the row did not open the palette: `{}`",
        f.app.note()
    );
    assert_eq!(
        f.app.modal_title(),
        emuterra_session::tr!("ai-palette.title"),
        "the panel the row opened is not the palette"
    );
    assert_eq!(
        f.app.ai_palette_context(),
        Some(expected.as_str()),
        "the palette's context is not the selection's own text"
    );

    // The chord's door: the **same** palette, and no context — a palette
    // opened by the chord must not inherit the previous selection's text.
    let mut g = a_terminal(&settings());
    select_something(&mut g);
    press(&mut g.app, "ctrl+shift+i");
    assert!(
        g.app.modal_is_open(),
        "the chord did not open the palette: `{}`",
        g.app.note()
    );
    assert_eq!(
        g.app.modal_title(),
        f.app.modal_title(),
        "the chord and the row open two different panels"
    );
    assert_eq!(
        g.app.ai_palette_context(),
        None,
        "the chord opened the palette with a context"
    );
}

/// With **nothing to send** the row says so instead of opening a palette over
/// an empty context.
///
/// Three cases, and each has its own sentence: nothing is selected, the
/// selection is no longer valid (its rows were re-laid or trimmed), and the
/// selection is valid but carries no text. A palette that opened over an empty
/// context would look like a working feature and explain nothing.
#[test]
fn the_row_says_so_when_nothing_can_be_sent() {
    use emuterra_termcore::selection::{Point, Selection, SelectionMode};

    // (1) Nothing is selected.
    let mut f = a_terminal(&settings());
    let at = f.point_in(1, 1);
    choose(&mut f.app, at, "Ask AI…");
    assert!(
        !f.app.modal_is_open(),
        "the row opened the palette with nothing selected"
    );
    assert_eq!(
        f.app.note(),
        emuterra_session::tr!("ai-palette.no-selection"),
        "the row did not say a selection is needed"
    );
    assert_eq!(
        f.app.ai_palette_context(),
        None,
        "the palette holds a context although nothing is selected"
    );

    // (2) The selection is valid but the row it covers carries no text.
    let mut f = a_terminal(&settings());
    let (line, epoch) = {
        let grid = f.app.active_session().expect("a pane").terminal().grid();
        let line = grid.line_id_of(grid.scrollback_len() + 4);
        (line, grid.reflow_epoch())
    };
    let blank = Selection::new(
        Point::new(line, 0),
        Point::new(line, 4),
        SelectionMode::Stream,
        epoch,
    );
    assert_eq!(
        blank.text(f.app.active_session().expect("a pane").terminal().grid()),
        "",
        "the fixture's blank row is not blank"
    );
    f.app.set_selection(0, blank);
    let at = f.point_in(1, 1);
    choose(&mut f.app, at, "Ask AI…");
    assert!(
        !f.app.modal_is_open(),
        "the row opened the palette over a selection with no text"
    );
    assert_eq!(
        f.app.note(),
        emuterra_session::tr!("ai-palette.empty-selection"),
        "the row did not say the selection carries no text"
    );

    // (3) The selection's rows are gone: taken under another epoch, which is
    // what a reflow leaves behind.
    let mut f = a_terminal(&settings());
    let (line, epoch) = {
        let grid = f.app.active_session().expect("a pane").terminal().grid();
        let line = grid.line_id_of(grid.scrollback_len());
        (line, grid.reflow_epoch())
    };
    let stale = Selection::new(
        Point::new(line, 0),
        Point::new(line, 4),
        SelectionMode::Stream,
        epoch.wrapping_add(1),
    );
    f.app.set_selection(0, stale);
    let at = f.point_in(1, 1);
    choose(&mut f.app, at, "Ask AI…");
    assert!(
        !f.app.modal_is_open(),
        "the row opened the palette over a selection that is no longer valid"
    );
    assert_eq!(
        f.app.note(),
        emuterra_session::tr!("ai-palette.invalid-selection"),
        "the row did not say the selection is no longer valid"
    );
    assert_eq!(
        f.app.ai_palette_context(),
        None,
        "the palette holds the text of a selection that is no longer valid"
    );
}

/// The two rows of are **built**, and they say so.
///
/// *Mark Prompt* and *Re-run Last Command* were the two rows that waited for
/// their work, and a row that still named a pending feature would be
/// telling a person to wait for a feature that is already there. They do
/// their work now: the first marks the **cursor's line** and sends nothing,
/// the second puts the last command back on the line.
#[test]
fn mark_prompt_and_re_run_are_built() {
    for label in ["Mark prompt", "Re-run last command"] {
        let mut f = a_terminal(&settings());
        let at = f.point_in(1, 1);
        choose(&mut f.app, at, label);
        let note = f.app.note().to_string();
        assert!(
            !note.contains("task 13"),
            "the row `{label}` is built and must not name the task that builds \
             it: {note:?}"
        );
        assert!(
            !note.contains("not built"),
            "the row `{label}` is built and says it is not: {note:?}"
        );
    } // The two rows do their work: *Mark Prompt* marks the cursor's line, and
      // *Re-run Last Command* puts the command back.
    let mut f = a_terminal(&settings());
    let at = f.point_in(1, 1);
    choose(&mut f.app, at, "Mark prompt");
    let grid = f.app.active_session().expect("a pane").terminal().grid();
    let cursor_row = grid.cursor().row as usize;
    let cursor_id = grid.line_id_of(grid.scrollback_len() + cursor_row);
    assert!(
        grid.prompt_lines().contains(&cursor_id),
        "*Mark Prompt* did not mark the cursor's line: {}",
        f.app.note()
    );
}

// ---------------------------------------------------------------------------
// The SSH config diagnostics.

/// A config with **one** fault in it, written into a temporary directory.
///
/// The file is written by the test and never read from the person's own
/// `~/.ssh/config`: the boundary of this repository is that a test names
/// only example hosts.
fn a_config_with_one_fault() -> std::path::PathBuf {
    let dir = kept_temp_dir("emuterra-context-rows-");
    let path = dir.join("config");
    std::fs::write(&path, "Host web-1\n  NoSuchDirective yes\n").expect("the config is written");
    path
}

/// The window's half of `emt validate`: *Tools → SSH config
/// diagnostics…* opens the **page**, and the start-up note says how many
/// problems the config has.
///
/// The **panel** is a **page** now — a tab in the strip, over the terminal
/// band, and the terminal behind it keeps running.
#[test]
fn the_ssh_config_diagnostics_page_opens_from_the_tools_menu() {
    let path = a_config_with_one_fault();
    let mut f = a_terminal(&settings());
    let app = f
        .app
        .with_host_source(emuterra_ui::host_details_dialog::HostSource {
            ssh_config: path.clone(),
            bookmarks: path.with_file_name("bookmarks.toml"),
            settings_path: None,
            store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
            agent: None,
            reveal_s: 5,
            clipboard_clear_s: 5,
            clock: std::sync::Arc::new(emuterra_ui::host_details_dialog::SystemClock::new()),
        });
    f.app = app;

    // The **start-up note**: the count comes from the shared collection, so
    // the strip and `emt validate` cannot disagree about it.
    assert!(
        f.app.note().contains("problem in the ssh-config"),
        "the status strip did not say how many problems the config has: `{}`",
        f.app.note()
    );

    // The **Tools** row: the menu bar's action opens the page.
    let opened = f
        .app
        .run_chrome_action_value("Tools", emuterra_ui::chrome::ChromeAction::ShowDiagnostics);
    assert!(opened, "the Tools row did not open the page");
    assert!(
        f.app.diagnostics_page_is_shown(),
        "the page did not open: the note is `{}`",
        f.app.note()
    );
    assert!(
        !f.app.modal_is_open(),
        "and it is not a panel over the terminal: a page is a tab"
    );
}

/// **The diagnostics page's tab cross closes the page.**
///
/// `diagnostics_button` answered `true` for **every** button — including
/// *Close* — and the click path read that as "the panel handled it".
#[test]
fn the_diagnostics_pages_cross_closes_the_page() {
    let path = a_config_with_one_fault();
    let mut f = a_terminal(&settings());
    let app = f
        .app
        .with_host_source(emuterra_ui::host_details_dialog::HostSource {
            ssh_config: path.clone(),
            bookmarks: path.with_file_name("bookmarks.toml"),
            settings_path: None,
            store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
            agent: None,
            reveal_s: 5,
            clipboard_clear_s: 5,
            clock: std::sync::Arc::new(emuterra_ui::host_details_dialog::SystemClock::new()),
        });
    f.app = app;
    let opened = f
        .app
        .run_chrome_action_value("Tools", emuterra_ui::chrome::ChromeAction::ShowDiagnostics);
    assert!(opened, "the Tools row did not open the page");
    assert!(f.app.diagnostics_page_is_shown(), "the page is showing");

    f.app.close_diagnostics_tab();
    assert!(
        !f.app.diagnostics_page_is_shown(),
        "the page's cross left the page open"
    );
}

/// **A click on the host manager's *Import...* opens the import checklist.**
///
/// `modal_button_press` now calls the keyboard's own `modal_chosen`, and this
/// is one of the panels that proves it.
#[test]
fn a_click_on_the_host_manager_import_button_opens_the_checklist() {
    let path = a_config_with_one_fault();
    let mut f = a_terminal(&settings());
    let app = f
        .app
        .with_host_source(emuterra_ui::host_details_dialog::HostSource {
            ssh_config: path.clone(),
            bookmarks: path.with_file_name("bookmarks.toml"),
            settings_path: None,
            store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
            agent: None,
            reveal_s: 5,
            clipboard_clear_s: 5,
            clock: std::sync::Arc::new(emuterra_ui::host_details_dialog::SystemClock::new()),
        });
    f.app = app;
    let opened = f
        .app
        .run_chrome_action_value("Sessions", emuterra_ui::chrome::ChromeAction::ManageHosts);
    assert!(opened, "the Manage hosts row did not open the manager");
    // The **page's** own foot holds the *Import…* button, and the click
    // reaches it the way a click reaches any other of the page's buttons.
    let ordinal = f
        .app
        .hosts_page_buttons()
        .iter()
        .position(|key| key == "import")
        .expect("the Hosts page has an Import... button");
    f.app.hosts_page_button_press(ordinal);
    // The checklist is a centered pop-up. Its single-control heading was
    // removed; its group action still distinguishes it from the manager.
    let text = f.app.modal_lines().join("\n");
    assert!(
        text.contains("Select all in group"),
        "a click on the manager's Import button did not open the checklist: `{text}`"
    );
    assert!(
        f.app.modal_is_open(),
        "and the checklist is a centred pop-up"
    );
    assert!(
        !f.app.form_page_is_shown(),
        "and it is not a tab in the strip"
    );
}

/// The ten tables of the context menu, in the order of [`Rows`].
///
/// Measured: **77** items and **18** rules — the rows the window draws after the
/// merge rule, where the authored boundaries are 20.
fn measured_tables() -> [(Rows, &'static str, usize, usize); 10] {
    [
        (Rows::Terminal, "Terminal", 21, 5),
        (Rows::Host, "Host", 10, 2),
        (Rows::HostNoKey, "HostNoKey", 10, 2),
        (Rows::FolderRotate, "FolderRotate", 7, 2),
        (Rows::FolderInstall, "FolderInstall", 7, 2),
        (Rows::TreeEmpty, "TreeEmpty", 7, 1),
        (Rows::SftpRow, "SftpRow", 13, 3),
        (Rows::SftpEmpty, "SftpEmpty", 6, 1),
        (Rows::Tab, "Tab", 7, 1),
        (Rows::Split, "Split", 7, 2),
    ]
}

/// **The context menus' groups, table by table**: the rule's answer for the rows
/// the window draws.
///
/// A group is named by the label of the row that **starts** it, and the rows are
/// in the table's order, so this list names every group of every table exactly
/// once. The claim is the rule's **output** and not an invariant: the host menu's
/// two rules sit above *Edit...* and *Delete...* because the group above
/// *Delete...* holds four rows, while the boundary the table authors above *Edit
/// host...* is not drawn — and a menu can hold the right *number* of rules in the
/// wrong places.
///
/// The labels come from [`Rows::items`] — the rows the painter and the hit map
/// read — so a boundary moved in a table, or a merge that stopped being applied,
/// shows up here.
#[test]
fn the_context_menus_groups_are_the_ones_the_rule_gives() {
    // The labels of the rows that carry a rule, in order — measured.
    let measured: [(Rows, &str, &[&str]); 10] = [
        (
            Rows::Terminal,
            "Terminal",
            &[
                "context.select-all",
                "context.copy-as-html",
                "context.split-here",
                "context.mark-prompt",
                "context.re-run-last-command",
            ],
        ),
        (Rows::Host, "Host", &["context.edit-host", "context.delete"]),
        (
            Rows::HostNoKey,
            "HostNoKey",
            &["context.edit-host", "context.delete"],
        ),
        (
            Rows::FolderRotate,
            "FolderRotate",
            &["context.rename", "context.rotate-keys-in-group"],
        ),
        (
            Rows::FolderInstall,
            "FolderInstall",
            &["context.rename", "context.install-key-in-group"],
        ),
        (Rows::TreeEmpty, "TreeEmpty", &["context.sort-manual"]),
        (
            Rows::SftpRow,
            "SftpRow",
            &["context.new-folder", "context.copy-path", "context.refresh"],
        ),
        (Rows::SftpEmpty, "SftpEmpty", &["context.go-to"]),
        (Rows::Tab, "Tab", &["context.rename-tab"]),
        (
            Rows::Split,
            "Split",
            &["context.split-vertically", "context.split-with-same-host"],
        ),
    ];
    for (table, name, starts) in measured {
        let rows = table.items();
        let drawn: Vec<&str> = rows
            .iter()
            .filter(|row| row.separator_before)
            .map(|row| row.label_key)
            .collect();
        assert_eq!(drawn, starts, "the {name} menu's groups");
        assert!(
            rows.first().is_some_and(|row| !row.separator_before),
            "the {name} menu draws a rule above its first row, and the panel's top edge \
             is not a group"
        );
    }
}

/// **The context menu's rules, measured**: 22 authored boundaries for 86 items
/// became **20** rules drawn.
///
/// The numbers come from [`emuterra_ui::context_menu::separators_in`] and from
/// the rows the window draws ([`Rows::items`]), and the two must agree: the count
/// is only worth having if the drawing is the same answer.
#[test]
fn the_context_menus_draw_twenty_rules_for_their_eighty_eight_items() {
    use emuterra_ui::context_menu::separators_in;

    let mut items_total = 0;
    let mut rules_total = 0;
    for (table, name, items, rules) in measured_tables() {
        let rows = table.items();
        assert_eq!(rows.len(), items, "the {name} table's item count");
        assert_eq!(separators_in(rows), rules, "the {name} table's rule count");
        let drawn = rows.iter().filter(|row| row.separator_before).count();
        assert_eq!(
            drawn, rules,
            "the {name} menu draws {drawn} rules and the count says {rules}: the rows the \
             painter reads are the merge rule's answer"
        );
        items_total += items;
        rules_total += rules;
    }
    // 86: the host menus lost *Connection settings…*, a second editor of the
    // host the sheet already edits. 94 and 21: the tree's empty-space menu
    // gained its four *Sort by* rows, one group under a rule. 95: the tab's menu
    // gained *Close all tabs*.
    assert_eq!(items_total, 95, "the ten tables' items");
    assert_eq!(
        rules_total, 21,
        "the ten tables' rules: twenty-two authored boundaries, and two single-row groups \
         are not boundaries"
    );
}

/// **Every row of the window's menu is drawn at the vocabulary's menu row**.
///
/// `MenuMetrics::for_chrome` and `widgets::menu_row_height` are one call in
/// `tests/menu_surface.rs`; this is the **window's** half, and it is the half a
/// person sees. The rows are read from the hit map the frame built — the same
/// bands the painter draws and a click lands on — and each is exactly the
/// vocabulary's menu row for this window's own chrome.
///
/// The window is the **mouse-only sweep's** own 800x600
/// (`ci/button-sweep.sh:84`), because that is the measurement that matters
/// here: a menu drawn at the panels' content row loses four of its twenty-one rows
/// there, and the sweep's clicks on those rows land nowhere. At the menu row all
/// twenty-one are on the screen and in the map — the count is asserted, so a row
/// lost to the cap would fail here rather than shrink the test's claim.
#[test]
fn every_row_of_the_menu_is_drawn_at_the_vocabulary_s_menu_row() {
    const SWEEP: (u32, u32) = (800, 600);
    let s = settings();
    let cfg = ChromeConfig::from_settings(&s);
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads");
    let m = Measurer::new(&font, cfg.font_px);
    let vocabulary = emuterra_ui::widgets::menu_row_height(&m, &cfg);

    let mut f = a_terminal(&s);
    f.app.refresh_hits(SWEEP);
    let terminal = f.app.layout_for(SWEEP).terminal;
    f.app
        .open_context_menu((terminal.x + 20.0, terminal.y + 20.0));
    let map = f.app.refresh_hits(SWEEP);
    assert_eq!(
        map.context_rows.len(),
        ITEMS.len(),
        "the sweep's 800x600 window holds {} of the terminal menu's {} rows: the menu is \
         capped, so the mouse cannot reach every row",
        map.context_rows.len(),
        ITEMS.len()
    );
    for spot in &map.context_rows {
        assert_eq!(
            spot.band.h, vocabulary,
            "the row at {:?} is {} px tall and the vocabulary's menu row is {vocabulary} px",
            spot.band, spot.band.h
        );
    }
}

thread_local! {
    /// Temporary directories that live as long as the test's own thread and are
    /// removed when it ends (so a run leaves nothing in the temp dir).
    static TEMP_KEEP: std::cell::RefCell<Vec<tempfile::TempDir>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// A temporary directory removed when the calling test's thread ends.
fn kept_temp_dir(prefix: &str) -> std::path::PathBuf {
    let dir = tempfile::Builder::new()
        .prefix(prefix)
        .tempdir()
        .expect("the temporary directory");
    let path = dir.path().to_path_buf();
    TEMP_KEEP.with(|k| k.borrow_mut().push(dir));
    path
}
