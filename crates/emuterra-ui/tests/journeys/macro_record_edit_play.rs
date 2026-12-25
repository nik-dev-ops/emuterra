//! **Journey 6** — a person records a macro, **edits** a step of it, saves it
//! and plays it.
//!
//! ## What the day looks like
//!
//! 1. the person opens the **Macros** panel;
//! 2. presses **Record**, names the macro, and the recording starts;
//! 3. types a command into the shell — the macro records the **bytes**;
//! 4. presses **Stop**, and the macro is written;
//! 5. opens the step editor and **changes the step's text**;
//! 6. presses **Save**;
//! 7. presses **Play**, and the pane receives **exactly** the bytes the saved
//!    macro holds.
//!
//! ## What is measured
//!
//! The macro is read back through the **store** (the file the command line
//! reads too), and the bytes the pane received are read off the **recording
//! transport**.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_session::macros::{MacroStore, Step};
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Bindings, TerminalApp};
use emuterra_ui::chrome::{ChromeConfig, Hit, MacroAction, SideTab};
use emuterra_ui::context_menu::ContextAction;
use emuterra_ui::modal::ModalRow;
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

/// The size the window is drawn at.
const WINDOW: (u32, u32) = (1200, 800);

/// The name the person gives the macro.
const NAME: &str = "deploy";

/// The command the person types while recording.
const COMMAND: &str = "uptime";

/// The command the macro holds **after** the edit.
const EDITED: &str = "uptime -v";

/// How long the window may take to reach an awaited state.
const BOUND: Duration = Duration::from_secs(10);

/// How long one poll waits.
const POLL: Duration = Duration::from_millis(5);

/// The step editor's **text** row.
const TEXT_ROW: usize = 5;

/// The step editor's **list** row.
const LIST_ROW: usize = 1;

// ---------------------------------------------------------------------------
// The fake shell
// ---------------------------------------------------------------------------

/// A shell that keeps every byte the window wrote to it.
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
            .expect("the shell's lock")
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

/// The window, its macro directory and the shell behind it.
fn a_window(dir: &std::path::Path) -> (TerminalApp, Arc<Mutex<Vec<u8>>>) {
    let settings = emuterra_session::Settings::default();
    let written = Arc::new(Mutex::new(Vec::new()));
    let session = Session::from_transport(
        Box::new(Recorder {
            written: written.clone(),
        }),
        80,
        24,
    );
    let mut app = TerminalApp::with_session(
        "text",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    )
    .with_macro_dir(dir);
    app.refresh_hits(WINDOW);
    (app, written)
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

/// The centre of the side tab, from the window's own hit map.
fn side_tab(app: &mut TerminalApp, tab: SideTab) -> (f32, f32) {
    let map = app.refresh_hits(WINDOW);
    let spot = map
        .side_tabs
        .iter()
        .find(|spot| spot.hit == Hit::SideTab(tab))
        .unwrap_or_else(|| panic!("the {tab:?} tab is on screen: {:?}", map.side_tabs));
    (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    )
}

/// The centre of the panel's **action**, from the window's own hit map.
fn panel_action(app: &mut TerminalApp, action: MacroAction) -> (f32, f32) {
    let map = app.refresh_hits(WINDOW);
    let spot = map
        .macro_actions
        .iter()
        .find(|spot| spot.hit == Hit::MacroAction(action))
        .unwrap_or_else(|| {
            panic!(
                "the panel draws the {action:?} action: {:?}",
                map.macro_actions
            )
        });
    (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    )
}

/// The centre of the macro **row**, from the window's own hit map.
fn macro_row(app: &mut TerminalApp, index: usize) -> (f32, f32) {
    let map = app.refresh_hits(WINDOW);
    let spot = map
        .macro_rows
        .iter()
        .find(|spot| spot.hit == Hit::MacroRow(index))
        .unwrap_or_else(|| panic!("the macro row {index} is on screen: {:?}", map.macro_rows));
    (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    )
}

/// The ordinal of the modal's button with that key.
fn modal_button(app: &TerminalApp, key: &str) -> usize {
    app.modal_buttons()
        .into_iter()
        .find(|(_, _, k)| k == key)
        .unwrap_or_else(|| {
            panic!(
                "the panel draws a `{key}` button: {:?}",
                app.modal_buttons()
            )
        })
        .0
}

/// Types into the modal's row `row`, replacing what was there.
fn type_into(app: &mut TerminalApp, row: usize, text: &str) {
    app.focus_modal_row(row);
    press(app, key(KeyCode::End, false, false));
    for _ in 0..60 {
        press(app, key(KeyCode::Backspace, false, false));
    }
    for character in text.chars() {
        press(app, typed(character));
    }
}

// ---------------------------------------------------------------------------
// The journey
// ---------------------------------------------------------------------------

/// The whole day, in one test: **record a macro, edit a step, save it, play
/// it**.
#[test]
fn a_person_records_a_macro_edits_a_step_saves_it_and_plays_it() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let store = MacroStore::new(dir.path());
    let (mut app, written) = a_window(dir.path());
    let mut step = 0;

    // -- 1. the person opens the Macros panel ---------------------------------
    step += 1;
    println!("STEP {step}: the person opens the Macros panel");
    let tab = side_tab(&mut app, SideTab::Macros);
    assert_eq!(
        app.click_at(tab.0, tab.1),
        Hit::SideTab(SideTab::Macros),
        "the click landed on another target"
    );
    assert_eq!(app.side_tab(), SideTab::Macros, "the panel is open");

    // -- 2. presses Record and names the macro -------------------------------
    step += 1;
    println!("STEP {step}: the person presses Record and names the macro");
    let record = panel_action(&mut app, MacroAction::Record);
    assert_eq!(
        app.click_at(record.0, record.1),
        Hit::MacroAction(MacroAction::Record),
        "the click landed on another target"
    );
    assert!(app.modal_is_open(), "the name is asked for");
    type_into(&mut app, 0, NAME);
    let button = modal_button(&app, "record");
    app.modal_button_press(button);
    assert!(app.is_recording(), "the recording did not start");

    // -- 3. types a command into the shell ------------------------------------
    step += 1;
    println!("STEP {step}: the person types a command into the shell");
    app.focus_terminal();
    for character in COMMAND.chars() {
        press(&mut app, typed(character));
    }
    press(&mut app, key(KeyCode::Enter, false, false));
    assert_eq!(
        written.lock().expect("the shell's lock").as_slice(),
        format!("{COMMAND}\r").as_bytes(),
        "the command reached the shell"
    );

    // -- 4. presses Stop, and the macro is written ----------------------------
    step += 1;
    println!("STEP {step}: the person presses Stop and the macro is written");
    let stop = panel_action(&mut app, MacroAction::Stop);
    assert_eq!(
        app.click_at(stop.0, stop.1),
        Hit::MacroAction(MacroAction::Stop),
        "the click landed on another target"
    );
    assert!(!app.is_recording(), "the recording did not stop");
    let recorded = store.load(NAME).expect("the macro was written");
    assert_eq!(
        recorded.steps,
        vec![Step::Keys(format!("{COMMAND}\r").into_bytes())],
        "the macro holds the bytes the shell received: {:?}",
        recorded.steps
    );
    assert_eq!(
        app.macro_names(),
        [NAME.to_string()],
        "and the panel lists it"
    );

    // -- 5. opens the step editor and changes the step ------------------------
    step += 1;
    println!("STEP {step}: the person edits the step's text");
    let row = macro_row(&mut app, 0);
    assert!(
        app.on_button(emuterra_ui::mouse::Button::Right, row),
        "the right click opened the row's menu"
    );
    app.run_context_action(ContextAction::MacroEdit);
    assert!(app.modal_is_open(), "the step editor is not open");
    assert_eq!(
        app.modal_title(),
        emuterra_session::tr!("macro-steps.title"),
        "and it is the step editor"
    );
    type_into(&mut app, TEXT_ROW, &format!("{EDITED}\\r"));
    {
        let ModalRow::List { items, .. } = &app.modal_rows()[LIST_ROW] else {
            panic!("row {LIST_ROW} is the list");
        };
        assert!(
            items[0].label.contains(EDITED),
            "the list shows the edited step: {:?}",
            items[0].label
        );
    }

    // -- 6. presses Save ------------------------------------------------------
    step += 1;
    println!("STEP {step}: the person presses Save");
    let save = modal_button(&app, "save");
    app.modal_button_press(save);
    assert!(!app.modal_is_open(), "the editor is still open");
    let saved = store.load(NAME).expect("the macro was written");
    assert_eq!(
        saved.steps,
        vec![Step::Keys(format!("{EDITED}\r").into_bytes())],
        "the store holds the edited step: {:?}",
        saved.steps
    );

    // -- 7. presses Play ------------------------------------------------------
    step += 1;
    println!("STEP {step}: the person presses Play");
    written.lock().expect("the shell's lock").clear();
    let row = macro_row(&mut app, 0);
    app.click_at(row.0, row.1);
    assert_eq!(app.macro_selected(), Some(0), "the row is selected");
    let play = panel_action(&mut app, MacroAction::Play);
    assert_eq!(
        app.click_at(play.0, play.1),
        Hit::MacroAction(MacroAction::Play),
        "the click landed on another target"
    );
    wait_for(&mut app, "the macro never played", |_| {
        written.lock().expect("the shell's lock").as_slice() == format!("{EDITED}\r").as_bytes()
    });

    // -- 8. the pane received exactly the macro's bytes ----------------------
    step += 1;
    println!("STEP {step}: the pane received exactly the macro's bytes");
    assert_eq!(
        written.lock().expect("the shell's lock").as_slice(),
        format!("{EDITED}\r").as_bytes(),
        "the pane received other bytes than the macro holds"
    );

    println!("JOURNEY 6: {step} steps, and the macro played what it holds");
}

/// A click the **program** takes is recorded too.
///
/// `vim` and `htop` **grab the mouse**: the window hands the press to the program
/// and the program draws its own screen over the terminal. The recording's door was
/// only on the path that does **not** hand the mouse over, so a macro recorded in
/// such a program was missing **every** click that program received — the macro
/// played the typing and none of the clicking.
#[test]
fn a_click_the_program_takes_is_recorded() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let (mut app, _written) = a_window(dir.path());
    // The program **grabs the mouse**: the grid's modes say so, and then the
    // window gives the press to the program.
    {
        let session = app.active_session_mut().expect("a session");
        let mut modes = *session.terminal().grid().modes();
        modes.mouse_tracking = emuterra_termcore::MouseTracking::Normal;
        session.terminal_mut().grid_mut().set_modes(modes);
    }
    assert!(app.start_recording("grabbed"), "the recording starts");
    let taken = app.on_pointer_press(emuterra_ui::mouse::Button::Left, (400.0, 300.0));
    assert!(taken, "the program took the press");
    assert!(app.stop_recording(), "the recording stops");
    let store = MacroStore::new(dir.path());
    let macro_ = store.load("grabbed").expect("the macro is written");
    assert!(
        macro_
            .steps
            .iter()
            .any(|step| matches!(step, Step::Mouse(_))),
        "the click the program took is in the macro: {:?}",
        macro_.steps
    );
}
