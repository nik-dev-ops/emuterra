//! **Journey 3** — a person runs one command on a **fleet** of four hosts.
//!
//! ## What the day looks like
//!
//! 1. four sessions are open — the four tabs of a person who works on a fleet;
//! 2. the person presses the toolbar's **MultiExec** button, and the window
//!    becomes a 2×2 grid of the four sessions;
//! 3. the person **checks** the four tiles — the checkboxes are theirs, and
//!    one of them is unticked and ticked again;
//! 4. the person types **one** command, and **all four** panes receive it and
//!    show it;
//! 5. the person presses **`Ctrl+C`**, which is the focused pane's alone;
//! 6. the person **leaves** the mode, and a keystroke goes to **one** pane
//!    again.
//!
//! ## What is measured
//!
//! The bytes are read off the four **recording transports**, the tiles are read
//! off the window's own **model**, and the grid is read off the **painted
//! frame**.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Bindings, TerminalApp};
use emuterra_ui::chrome::{ChromeConfig, Hit};
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

/// The size the window is drawn at.
const WINDOW: (u32, u32) = (1920, 1129);

/// The command the person types.
const COMMAND: &str = "systemctl status nginx";

/// How long the window may take to reach an awaited state.
const BOUND: Duration = Duration::from_secs(10);

/// How long one poll waits.
const POLL: Duration = Duration::from_millis(5);

// ---------------------------------------------------------------------------
// The fake hosts
// ---------------------------------------------------------------------------

/// A host that **echoes** what it is told — so the pane shows the command the
/// person typed and not only the bytes the transport received.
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

/// The window, over four **remote** sessions — the fleet.
fn a_window() -> (TerminalApp, Vec<Arc<Mutex<Vec<u8>>>>) {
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
    );
    for (index, session) in sessions.into_iter().enumerate() {
        app.add_pane(session, format!("web-{}", index + 2));
    }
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

/// Ticks until `ready` says yes, and says what was waited for when it does not.
fn wait_for(app: &mut TerminalApp, what: &str, ready: impl Fn(&TerminalApp) -> bool) {
    let deadline = Instant::now() + BOUND;
    loop {
        app.tick();
        if ready(app) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{what} within {BOUND:?}; the note is {:?}",
            app.note()
        );
        std::thread::sleep(POLL);
    }
}

/// The centre of the toolbar's **MultiExec** button, from the window's own hit
/// map — so the click is the click and not a guess at a coordinate.
fn multi_exec_button(app: &mut TerminalApp) -> (f32, f32) {
    let map = app.refresh_hits(WINDOW);
    let spot = map
        .toolbar
        .iter()
        .find(|spot| {
            matches!(spot.hit, Hit::ToolbarButton(index)
                if emuterra_ui::chrome::toolbar_key(index) == Some("toolbar.multi-exec"))
        })
        .expect("the toolbar has a MultiExec button");
    (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    )
}

/// The centre of the tile's **checkbox**, from the window's own hit map.
fn tile_check(app: &mut TerminalApp, tab: usize) -> (f32, f32) {
    let map = app.refresh_hits(WINDOW);
    let spot = map
        .tile_checks
        .iter()
        .find(|spot| spot.hit == Hit::TileCheck(tab))
        .unwrap_or_else(|| panic!("tile {tab} has a checkbox: {:?}", map.tile_checks));
    (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    )
}

// ---------------------------------------------------------------------------
// The journey
// ---------------------------------------------------------------------------

/// The whole day, in one test: **one command on four hosts at once**.
#[test]
fn a_person_runs_one_command_on_a_fleet_of_four_hosts() {
    let (mut app, recorders) = a_window();
    let mut step = 0;

    // -- 1. four sessions are open -------------------------------------------
    step += 1;
    println!("STEP {step}: four sessions are open");
    assert_eq!(app.pane_count(), 4, "the fleet is four sessions");
    assert_eq!(recorders.len(), 4, "and four hosts behind them");

    // -- 2. the person presses MultiExec -------------------------------------
    step += 1;
    println!("STEP {step}: the person presses the toolbar's MultiExec button");
    let button = multi_exec_button(&mut app);
    let hit = app.window_click(button);
    assert!(
        matches!(hit, Hit::ToolbarButton(_)),
        "the click landed on another target: {hit:?}"
    );
    assert!(
        app.in_tiles(),
        "the button did not open the grid (note: {:?})",
        app.note()
    );
    assert!(
        app.multi_exec(),
        "and the grid is MultiExec, not a plain tile view"
    );
    assert_eq!(
        app.tile_layout(),
        Some(emuterra_ui::tile_view::TileLayout::Quad),
        "four tabs are a 2x2 grid"
    );
    assert_eq!(
        app.visible_panes(WINDOW).len(),
        4,
        "every session is a live tile"
    );

    // -- 3. the person checks the four tiles ----------------------------------
    step += 1;
    println!("STEP {step}: the four tiles are the person's to check");
    assert_eq!(
        app.broadcast_tabs(),
        vec![0, 1, 2, 3],
        "MultiExec starts with every connected session checked"
    );
    // The fourth is unticked and ticked again — the checkbox is a control, not
    // a picture of a default.
    let check = tile_check(&mut app, 3);
    assert_eq!(
        app.click_at(check.0, check.1),
        Hit::TileCheck(3),
        "the click landed on the tile's checkbox"
    );
    assert_eq!(
        app.broadcast_tabs(),
        vec![0, 1, 2],
        "the unticked tile left the set: {:?}",
        app.broadcast_tabs()
    );
    let check = tile_check(&mut app, 3);
    app.click_at(check.0, check.1);
    assert_eq!(
        app.broadcast_tabs(),
        vec![0, 1, 2, 3],
        "and the ticked tile came back: {:?}",
        app.broadcast_tabs()
    );

    // -- 4. one command, four panes ------------------------------------------
    step += 1;
    println!("STEP {step}: the person types one command");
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

    // -- 5. and all four panes show it ---------------------------------------
    step += 1;
    println!("STEP {step}: all four panes show the command");
    wait_for(&mut app, "the four panes did not show the command", |app| {
        (0..4).all(|pane| app.pane_contains(pane, COMMAND))
    });
    for pane in 0..4 {
        assert!(
            app.pane_contains(pane, COMMAND),
            "pane {pane} does not show the command"
        );
    }
    // And the grid is what is drawn: the four tile headers are on the screen.
    let frame = app.paint_frame(WINDOW);
    let labels: Vec<&str> = frame
        .labels
        .iter()
        .map(|label| label.text.as_str())
        .collect();
    for title in ["web-1", "web-2", "web-3", "web-4"] {
        assert!(
            labels.iter().any(|label| label.contains(title)),
            "the tile of `{title}` is not drawn: {labels:?}"
        );
    }

    // -- 6. Ctrl+C reaches every checked tile --------------------------------
    step += 1;
    println!("STEP {step}: Ctrl+C reaches every checked tile");
    let focused = app.active_index().expect("a focused pane");
    let targets = app.write_targets_for(b"\x03");
    assert_eq!(
        targets,
        vec![0, 1, 2, 3],
        "the interrupt reached {targets:?} and not the four checked tiles: a person \\
         who interrupted a command on a fleet means to interrupt it everywhere"
    );
    assert_eq!(
        focused, 3,
        "the keyboard is in the last tile: the focused pane is {focused}"
    );

    // -- 7. the person leaves the mode ----------------------------------------
    step += 1;
    println!("STEP {step}: the person leaves the mode");
    app.run_chrome_action(emuterra_ui::chrome::ChromeSource::Menu, "View");
    let rows = app.open_menu_rows();
    let row = rows
        .iter()
        .position(|row| matches!(row.action, emuterra_ui::chrome::ChromeAction::ExitTiles))
        .expect("the View menu has a Single view row");
    assert!(
        app.choose_menu_bar_row(row),
        "the row did not act (note: {:?})",
        app.note()
    );
    assert!(!app.in_tiles(), "the grid is still showing");
    assert!(
        !app.broadcast_is_on(),
        "and the broadcast is still on (note: {:?})",
        app.note()
    );

    // -- 8. and a keystroke goes to one pane again ---------------------------
    step += 1;
    println!("STEP {step}: a keystroke goes to one pane again");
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
    assert_eq!(
        reached[0], focused,
        "and it went to the pane the keyboard was in"
    );

    println!("JOURNEY 3: {step} steps, one command on four hosts");
}
