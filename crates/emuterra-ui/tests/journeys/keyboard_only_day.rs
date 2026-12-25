//! **Journey 9** — a whole day **without the mouse**.
//!
//! ## What the day looks like
//!
//! The three journeys a person really does in a day, done with the **keyboard
//! alone**:
//!
//! 1. a host is opened **from the tree** — the region chord, the arrows and
//!    `Enter`;
//! 2. a **macro** is recorded, edited and played — the side tabs and the
//!    panel's own keys;
//! 3. one command is run on a **fleet** — the menu bar's row.
//!
//! ## The rule of the day
//!
//! **The pointer is never used.** Every step goes through a key, and after
//! every step the **focus ring** is where the keys go: the ring is drawn on the
//! row the arrow moved to, on the tab the cursor stands on, and on the side tab
//! the keyboard is in.
//!
//! ## The grid is left with the keyboard
//!
//! The **MultiExec grid is keyboard-reversible**: while the grid shows, two
//! keys stay the window's — the menu bar's chord (`Ctrl+F10`) opens the menu
//! bar so the *View → Multi-execution mode* row is reachable, and `Esc` leaves
//! the grid (once the broadcast is off, which the first `Esc` already does).
//! The journey proves both doors rather than asserting the old mouse-only
//! limitation.
//!
//! ## What is measured
//!
//! The bytes are read off the **recording transports**, the macro is read back
//! through the **store**, and the ring is read off the **painted frame**.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_session::macros::{MacroStore, Step};
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Bindings, Focus, TerminalApp};
use emuterra_ui::chrome::{Band, ChromeConfig, Hit, RowKind, TreeRow};
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

/// The size the window is drawn at.
const WINDOW: (u32, u32) = (1200, 800);

/// The command the person types into the session.
const COMMAND: &str = "uptime";

/// The macro's name.
const NAME: &str = "deploy";

/// How long the window may take to reach an awaited state.
const BOUND: Duration = Duration::from_secs(10);

/// How long one poll waits.
const POLL: Duration = Duration::from_millis(5);

/// The bytes a host received.
type Bytes = Arc<Mutex<Vec<u8>>>;

/// The slot the connector fills with the host it opened.
type Opened = Arc<Mutex<Option<Bytes>>>;

// ---------------------------------------------------------------------------
// The fake hosts
// ---------------------------------------------------------------------------

/// A host that **echoes** what it is told, so the pane shows the command.
struct Echo {
    written: Arc<Mutex<Vec<u8>>>,
    incoming: Arc<Mutex<Vec<u8>>>,
}

impl Echo {
    fn new() -> (Self, Arc<Mutex<Vec<u8>>>) {
        let written = Arc::new(Mutex::new(Vec::new()));
        let incoming = Arc::new(Mutex::new(Vec::new()));
        (
            Self {
                written: written.clone(),
                incoming: incoming.clone(),
            },
            written,
        )
    }
}

impl Transport for Echo {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut incoming = self.incoming.lock().expect("the host's lock");
        if incoming.is_empty() {
            return Err(io::Error::from(io::ErrorKind::WouldBlock));
        }
        let count = incoming.len().min(buf.len());
        buf[..count].copy_from_slice(&incoming[..count]);
        incoming.drain(..count);
        Ok(count)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written
            .lock()
            .expect("the host's lock")
            .extend_from_slice(bytes);
        self.incoming
            .lock()
            .expect("the host's lock")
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
        true
    }
}

// ---------------------------------------------------------------------------
// The window
// ---------------------------------------------------------------------------

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The tree the person is looking at: two hosts and nothing else.
fn the_tree() -> Vec<TreeRow> {
    ["web-1", "web-2"]
        .into_iter()
        .map(|label| TreeRow {
            depth: 0,
            label: label.to_string(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        })
        .collect()
}

/// The window, its hosts and the macro directory.
fn a_window(dir: &std::path::Path, opened: Opened) -> (TerminalApp, Vec<Bytes>) {
    let settings = emuterra_session::Settings::default();
    let mut recorders = Vec::new();
    let mut sessions = Vec::new();
    for _ in 0..4 {
        let (echo, written) = Echo::new();
        recorders.push(written);
        sessions.push(Session::from_transport(Box::new(echo), 80, 24));
    }
    let mut app = TerminalApp::with_session(
        "web-1",
        sessions.remove(0),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_tree(the_tree(), "hosts".to_string())
    .with_macro_dir(dir);
    for (index, session) in sessions.into_iter().enumerate() {
        app.add_pane(session, format!("web-{}", index + 2));
    }
    let opened_by_the_connector = opened.clone();
    app = app.on_open_session(move |_target, _bridge| {
        let (echo, written) = Echo::new();
        *opened_by_the_connector
            .lock()
            .expect("the opened host's lock") = Some(written);
        Ok(Session::from_transport(Box::new(echo), 80, 24))
    });
    app.set_window_size(WINDOW);
    app.refresh_hits(WINDOW);
    (app, recorders)
}

/// A key, with the modifiers the test names and no others.
fn key(code: KeyCode, ctrl: bool, shift: bool) -> Key {
    Key {
        code,
        ctrl,
        shift,
        alt: false,
    }
}

/// A letter, as the shell would receive it.
fn typed(character: char) -> Key {
    Key {
        code: KeyCode::Char(character),
        ctrl: false,
        shift: false,
        alt: false,
    }
}

/// Presses a key through the window's own door and carries out what it means.
fn press(app: &mut TerminalApp, key: Key) {
    if let Some(action) = app.press(key) {
        app.apply(action);
    }
}

/// The **region** chord, `Ctrl+F6`.
fn region(app: &mut TerminalApp) {
    press(app, key(KeyCode::F(6), true, false));
}

/// Ticks until `ready` says yes, and says what was waited for when it does not.
fn wait_for(app: &mut TerminalApp, what: &str, ready: impl Fn(&TerminalApp) -> bool) {
    let deadline = Instant::now() + BOUND;
    loop {
        app.tick();
        app.collect_opened();
        if ready(app) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{what} within {BOUND:?}; the note is {:?} and the focus is {:?}",
            app.note(),
            app.focus()
        );
        std::thread::sleep(POLL);
    }
}

/// The bands the **focus rings** are drawn on, as the painted frame has them.
fn rings(app: &mut TerminalApp) -> Vec<(f32, f32, f32, f32)> {
    app.paint_frame(WINDOW)
        .rects
        .iter()
        .filter(|rect| rect.border > 0.0)
        .map(|rect| (rect.x, rect.y, rect.w, rect.h))
        .collect()
}

/// Whether a focus ring is drawn on `band`.
///
/// The ring is drawn **inside** the band — a few pixels narrower, because the
/// selection bar has its own place — so the test asks whether the ring's
/// centre is on the band and its top edge is the band's top edge.
fn ring_on(app: &mut TerminalApp, band: &Band) -> bool {
    rings(app).iter().any(|(x, y, w, h)| {
        let centre_x = x + w / 2.0;
        let centre_y = y + h / 2.0;
        centre_x >= band.x
            && centre_x <= band.x + band.w
            && centre_y >= band.y
            && centre_y <= band.y + band.h
            && (y - band.y).abs() <= 2.0
    })
}

/// The band of the tree's row `index`, from the window's own hit map.
fn tree_row_band(app: &mut TerminalApp, index: usize) -> Band {
    let map = app.refresh_hits(WINDOW);
    map.tree_rows
        .iter()
        .find(|spot| spot.hit == Hit::TreeRow(index))
        .unwrap_or_else(|| panic!("row {index} is on screen: {:?}", map.tree_rows))
        .band
}

/// The band of the tab the strip's cursor is on.
fn tab_band(app: &mut TerminalApp) -> Band {
    let cursor = app.tab_cursor().expect("the cursor is on a tab");
    let map = app.refresh_hits(WINDOW);
    map.tabs
        .iter()
        .find(|spot| spot.hit == Hit::Tab(cursor))
        .unwrap_or_else(|| panic!("the tab {cursor} is on screen: {:?}", map.tabs))
        .band
}

/// The band of the side tab the strip's cursor is on.
fn side_tab_band(app: &mut TerminalApp) -> Band {
    let map = app.refresh_hits(WINDOW);
    let spot = map
        .side_tabs
        .iter()
        .find(|spot| matches!(spot.hit, Hit::SideTab(emuterra_ui::chrome::SideTab::Macros)))
        .unwrap_or_else(|| panic!("the Macros tab is on screen: {:?}", map.side_tabs));
    spot.band
}

// ---------------------------------------------------------------------------
// The journey
// ---------------------------------------------------------------------------

/// The whole day, in one test: **three journeys, and the mouse never used**.
#[test]
fn a_person_works_a_whole_day_with_the_keyboard_alone() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let store = MacroStore::new(dir.path());
    let opened: Opened = Arc::new(Mutex::new(None));
    let (mut app, recorders) = a_window(dir.path(), Arc::clone(&opened));
    let mut step = 0;

    // =====================================================================
    // Part one — a host, opened from the tree
    // =====================================================================

    // -- 1. the keyboard goes to the tree ------------------------------------
    step += 1;
    println!("STEP {step}: the keyboard goes to the tree");
    region(&mut app);
    assert_eq!(app.focus(), Focus::Tree, "the chord did not reach the tree");
    let first = tree_row_band(&mut app, 0);
    assert!(
        ring_on(&mut app, &first),
        "the focus ring is not on the tree's row {first:?}: {:?}",
        rings(&mut app)
    );

    // -- 2. the arrow walks to the second host -------------------------------
    step += 1;
    println!("STEP {step}: the arrow walks to the second host");
    press(&mut app, key(KeyCode::Down, false, false));
    assert_eq!(
        app.selected_row(),
        Some(1),
        "the arrow did not move the tree's selection"
    );
    let second = tree_row_band(&mut app, 1);
    assert!(
        ring_on(&mut app, &second),
        "the focus ring did not follow the selection: {:?}",
        rings(&mut app)
    );
    assert!(
        !ring_on(&mut app, &first),
        "the ring stayed on the row the keyboard left"
    );

    // -- 3. Enter opens the session ------------------------------------------
    step += 1;
    println!("STEP {step}: Enter opens the session");
    let panes_before = app.pane_count();
    press(&mut app, key(KeyCode::Enter, false, false));
    wait_for(&mut app, "the session did not open", |app| {
        app.pane_count() > panes_before
    });
    assert_eq!(
        app.focus(),
        Focus::Terminal,
        "the keyboard did not follow the session it opened"
    );
    let written = opened
        .lock()
        .expect("the opened host's lock")
        .clone()
        .expect("the connector opened a host");

    // -- 4. the person types a command ---------------------------------------
    step += 1;
    println!("STEP {step}: the person types a command");
    for character in COMMAND.chars() {
        press(&mut app, typed(character));
    }
    press(&mut app, key(KeyCode::Enter, false, false));
    assert_eq!(
        written.lock().expect("the host's lock").as_slice(),
        format!("{COMMAND}\r").as_bytes(),
        "the command did not reach the host"
    );

    // -- 5. the keyboard goes to the tab strip --------------------------------
    step += 1;
    println!("STEP {step}: the keyboard goes to the tab strip");
    region(&mut app);
    region(&mut app);
    assert_eq!(
        app.focus(),
        Focus::Tabs,
        "the chords did not reach the tabs"
    );
    let tab = tab_band(&mut app);
    assert!(
        ring_on(&mut app, &tab),
        "the focus ring is not on the tab {tab:?}: {:?}",
        rings(&mut app)
    );

    // -- 6. and Delete closes the tab ----------------------------------------
    step += 1;
    println!("STEP {step}: Delete closes the tab");
    press(&mut app, key(KeyCode::Delete, false, false));
    assert_eq!(
        app.pane_count(),
        panes_before,
        "the tab did not close: the pane is still there"
    );
    press(&mut app, key(KeyCode::Escape, false, false));
    assert_eq!(
        app.focus(),
        Focus::Terminal,
        "the keyboard did not come back to the terminal"
    );

    // =====================================================================
    // Part two — a macro, recorded and played
    // =====================================================================

    // -- 7. the keyboard goes to the side tabs -------------------------------
    step += 1;
    println!("STEP {step}: the keyboard goes to the side tabs");
    for _ in 0..3 {
        region(&mut app);
    }
    assert_eq!(
        app.focus(),
        Focus::SideTabs,
        "the chords did not reach the side tabs"
    );

    // -- 8. the arrows walk to the Macros tab --------------------------------
    step += 1;
    println!("STEP {step}: the arrows walk to the Macros tab");
    // The strip's order is Sessions, Tools, Macros, Sftp — the third one.
    for _ in 0..2 {
        press(&mut app, key(KeyCode::Right, false, false));
    }
    press(&mut app, key(KeyCode::Enter, false, false));
    assert_eq!(
        app.side_tab(),
        emuterra_ui::chrome::SideTab::Macros,
        "the keyboard did not open the Macros panel"
    );
    let macros_tab = side_tab_band(&mut app);
    assert!(
        ring_on(&mut app, &macros_tab),
        "the focus ring is not on the Macros tab {macros_tab:?}: {:?}",
        rings(&mut app)
    );

    // -- 9. and Down goes into the panel -------------------------------------
    step += 1;
    println!("STEP {step}: and Down goes into the panel");
    press(&mut app, key(KeyCode::Down, false, false));
    assert_eq!(
        app.focus(),
        Focus::Panel,
        "the keyboard did not enter the panel"
    );

    // -- 10. the Record button asks for the name -----------------------------
    step += 1;
    println!("STEP {step}: the Record button asks for the name");
    press(&mut app, key(KeyCode::Enter, false, false));
    assert!(app.modal_is_open(), "the name is not asked for");
    for character in NAME.chars() {
        press(&mut app, typed(character));
    }
    press(&mut app, key(KeyCode::Enter, false, false));
    assert!(app.is_recording(), "the recording did not start");

    // -- 11. the keyboard goes back to the terminal ---------------------------
    step += 1;
    println!("STEP {step}: the keyboard goes back to the terminal");
    press(&mut app, key(KeyCode::Escape, false, false));
    press(&mut app, key(KeyCode::Escape, false, false));
    assert_eq!(
        app.focus(),
        Focus::Terminal,
        "the keyboard did not come back to the terminal"
    );

    // -- 12. the person types the command that is recorded -------------------
    step += 1;
    println!("STEP {step}: the person types the command that is recorded");
    // The tree's row is **still selected**: the region chords selected it and
    // nothing gave the selection up, and a selected row keeps the tree's keys
    // — so the `Enter` would have opened a session instead of running the
    // command. `Esc` is the way to give the selection up.
    if app.selected_row().is_some() {
        press(&mut app, key(KeyCode::Escape, false, false));
    }
    assert_eq!(
        app.selected_row(),
        None,
        "the tree still holds a row, and its `Enter` would open a session"
    );
    let pane = app.active_index().expect("the keyboard is in a pane");
    let recorded_into = if pane < recorders.len() {
        recorders[pane].clone()
    } else {
        written.clone()
    };
    recorded_into.lock().expect("the host's lock").clear();
    for character in COMMAND.chars() {
        press(&mut app, typed(character));
    }
    press(&mut app, key(KeyCode::Enter, false, false));
    assert_eq!(
        recorded_into.lock().expect("the host's lock").as_slice(),
        format!("{COMMAND}\r").as_bytes(),
        "the command did not reach the shell"
    );

    // -- 13. the keyboard stops the recording -------------------------------
    step += 1;
    println!("STEP {step}: the keyboard stops the recording");
    for _ in 0..3 {
        region(&mut app);
    }
    press(&mut app, key(KeyCode::Down, false, false));
    assert_eq!(
        app.focus(),
        Focus::Panel,
        "the keyboard did not enter the panel"
    );
    press(&mut app, key(KeyCode::Tab, false, false));
    press(&mut app, key(KeyCode::Right, false, false));
    press(&mut app, key(KeyCode::Enter, false, false));
    assert!(!app.is_recording(), "the recording did not stop");
    let macro_ = store.load(NAME).expect("the macro was written");
    assert_eq!(
        macro_.steps,
        vec![Step::Keys(format!("{COMMAND}\r").into_bytes())],
        "the macro holds the bytes the shell received: {:?}",
        macro_.steps
    );

    // -- 14. and plays it ----------------------------------------------------
    step += 1;
    println!("STEP {step}: and plays it");
    recorded_into.lock().expect("the host's lock").clear();
    // The **row** first — the actions work on the selected row — and then the
    // panel's *Play* button. `Shift+Tab` walks back to the rows and `Tab` walks
    // forward to the buttons.
    press(&mut app, key(KeyCode::BackTab, false, true));
    assert_eq!(
        app.macro_selected(),
        Some(0),
        "the macro is not selected: the panel's rows are where the choice is made"
    );
    press(&mut app, key(KeyCode::Tab, false, false));
    press(&mut app, key(KeyCode::Right, false, false));
    press(&mut app, key(KeyCode::Enter, false, false));
    wait_for(&mut app, "the macro never played", |_| {
        recorded_into.lock().expect("the host's lock").as_slice()
            == format!("{COMMAND}\r").as_bytes()
    });
    assert_eq!(
        recorded_into.lock().expect("the host's lock").as_slice(),
        format!("{COMMAND}\r").as_bytes(),
        "the pane did not receive exactly the macro's bytes"
    );
    // The keyboard goes back to the terminal for the last part of the day: the
    // panel gives it to the side tabs, and the side tabs give it to the shell.
    press(&mut app, key(KeyCode::Escape, false, false));
    press(&mut app, key(KeyCode::Escape, false, false));
    assert_eq!(
        app.focus(),
        Focus::Terminal,
        "the keyboard did not come back to the terminal"
    );

    // =====================================================================
    // Part three — one command on a fleet
    // =====================================================================

    // -- 15. the menu bar opens ----------------------------------------------
    step += 1;
    println!("STEP {step}: the menu bar opens");
    press(&mut app, key(KeyCode::F(10), true, false));
    assert!(
        app.menu_bar_is_open(),
        "the menu bar did not open (note: {:?})",
        app.note()
    );

    // -- 16. the arrows walk to the View menu --------------------------------
    step += 1;
    println!("STEP {step}: the arrows walk to the View menu");
    for _ in 0..2 {
        assert!(
            app.menu_bar_key(key(KeyCode::Right, false, false)),
            "the arrow was not the bar's"
        );
    }
    assert_eq!(
        app.open_menu_label(),
        Some("View"),
        "the bar did not walk to the View menu"
    );

    // -- 17. and down to the Multi-execution mode row ------------------------
    step += 1;
    println!("STEP {step}: and down to the Multi-execution mode row");
    let rows = app.open_menu_rows();
    let wanted = rows
        .iter()
        .position(|row| {
            matches!(
                row.action,
                emuterra_ui::chrome::ChromeAction::ToggleMultiExec
            )
        })
        .expect("the View menu has a Multi-execution mode row");
    for _ in 0..rows.len() {
        if app.open_menu_selected() == Some(wanted) {
            break;
        }
        assert!(
            app.menu_bar_key(key(KeyCode::Down, false, false)),
            "the arrow was not the menu's"
        );
    }
    assert_eq!(
        app.open_menu_selected(),
        Some(wanted),
        "the highlight never reached the row"
    );

    // -- 18. Enter opens the grid --------------------------------------------
    step += 1;
    println!("STEP {step}: Enter opens the grid");
    assert!(
        app.menu_bar_key(key(KeyCode::Enter, false, false)),
        "Enter was not the menu's"
    );
    assert!(
        app.in_tiles(),
        "the grid did not open (note: {:?})",
        app.note()
    );
    assert!(
        app.multi_exec(),
        "and it is MultiExec, not a plain tile view"
    );
    assert_eq!(
        app.tile_layout(),
        Some(emuterra_ui::tile_view::TileLayout::Quad),
        "four tabs are a 2x2 grid"
    );

    // -- 19. one command, four panes ------------------------------------------
    step += 1;
    println!("STEP {step}: one command, four panes");
    for recorder in &recorders {
        recorder.lock().expect("the host's lock").clear();
    }
    for character in COMMAND.chars() {
        press(&mut app, typed(character));
    }
    press(&mut app, key(KeyCode::Enter, false, false));
    let expected = format!("{COMMAND}\r");
    for (index, recorder) in recorders.iter().enumerate() {
        assert_eq!(
            recorder.lock().expect("the host's lock").as_slice(),
            expected.as_bytes(),
            "host {index} did not receive the command"
        );
    }

    // -- 20. the mode's own broadcast control stops the typing ----------------
    step += 1;
    println!("STEP {step}: the mode's own broadcast control stops the typing");
    press(&mut app, key(KeyCode::Char('b'), true, true));
    assert!(
        !app.broadcast_is_on(),
        "the broadcast is still on (note: {:?})",
        app.note()
    );
    for recorder in &recorders {
        recorder.lock().expect("the host's lock").clear();
    }
    press(&mut app, typed('x'));
    let reached: Vec<usize> = recorders
        .iter()
        .enumerate()
        .filter(|(_, recorder)| !recorder.lock().expect("the host's lock").is_empty())
        .map(|(index, _)| index)
        .collect();
    assert_eq!(
        reached.len(),
        1,
        "the keystroke reached {reached:?} and not one pane"
    );

    // -- 21. the grid is left with the keyboard --------------------------------
    step += 1;
    println!("STEP {step}: the grid is left with the keyboard");
    // Two doors, both proven here.
    //
    // (a) The menu bar's chord. While the grid shows, `Ctrl+F10` is the
    //     window's, not the shell's: it opens the menu bar so *View →
    //     Multi-execution mode* is reachable without the mouse. The old
    //     behaviour wrote the chord to the shell and the bar stayed shut —
    //     that was the trap.
    for recorder in &recorders {
        recorder.lock().expect("the host's lock").clear();
    }
    press(&mut app, key(KeyCode::F(10), true, false));
    assert!(
        app.menu_bar_is_open(),
        "the menu bar did not open while the grid showed (note: {:?})",
        app.note()
    );
    assert!(
        recorders
            .iter()
            .all(|recorder| recorder.lock().expect("the host's lock").is_empty()),
        "the menu bar's chord reached a shell while it should have opened the bar"
    );
    // Close the bar the way the real dispatcher routes it (the menu owns the
    // keyboard first), so the next `Esc` is the grid's and not the menu's.
    assert!(
        app.menu_bar_key(key(KeyCode::Escape, false, false)),
        "the menu's own `Esc` did not close the bar"
    );
    assert!(!app.menu_bar_is_open(), "the bar stayed open");

    // (b) `Esc` leaves the grid. The broadcast is already off (step 20), so
    //     this `Esc` is the mode's exit, not the broadcast's — the terminal
    //     idiom: `Esc` stops the sending, `Esc` again leaves the grid.
    press(&mut app, key(KeyCode::Escape, false, false));
    assert!(
        !app.multi_exec(),
        "the grid did not leave MultiExec on `Esc` (note: {:?})",
        app.note()
    );
    assert!(!app.in_tiles(), "the grid stayed on screen after `Esc`");

    println!("JOURNEY 9: {step} steps, and the mouse was never used");
}
