//! **A keyboard-only walk of the tools and macros**.
//!
//! ## What this file proves
//!
//! The way in without a pointer, through the window's own `press`
//! path — the `menu_bar_key` door first, then `press` and `apply`, exactly as
//! the event handler does:
//!
//! 1. `Ctrl+F10` reaches *Tools → Port forwarding…* with the arrow keys, and
//!    `Enter` opens the *Tools* side tab — the same panel `Ctrl+Shift+U` opens;
//! 2. `Ctrl+Shift+X` opens the run dialog, the hosts and the command are
//!    **typed**, the preview names the host, `Enter` on *Run* starts the run,
//!    `Right` walks the three views and `Enter` closes the results;
//! 3. *Macros → Record a macro…* is reached with `Ctrl+F10` and `Enter`, and a
//!    name typed into its field starts the recording.
//!
//! ## What it records as a **limit**
//!
//! The *Macros* side tab and its four actions have **no key path of their
//! own**. The walk opens the recorder through the menu row — the same
//! `ChromeAction::RecordMacro` — and says so instead of pretending the panel is
//! reachable.
//!
//! ## No host, no network
//!
//! The run's runner is the file's own **fake** (`HostRunner`); every session is
//! a local shell, and the host names are examples.

use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_parallel::{CancelSignal, OutputSink, RunError, TaskRequest};
use emuterra_session::filter::HostFacts;
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{ChromeConfig, SideTab};
use emuterra_ui::modal::ModalRow;
use winit::keyboard::{Key as WinitKey, ModifiersState, NamedKey};

/// The fixture hosts of the run.
fn facts() -> Vec<HostFacts> {
    vec![HostFacts {
        alias: "web-1".to_string(),
        user: "deploy".to_string(),
        group: "PROD".to_string(),
        port: "22".to_string(),
        hostname: "web-1.example.com".to_string(),
        tags: Vec::new(),
    }]
}

/// A runner that answers at once and opens no socket.
struct FakeRunner;

impl emuterra_ui::parallel_dialog::HostRunner for FakeRunner {
    fn run(
        &self,
        _request: TaskRequest,
        sink: &mut dyn OutputSink,
        _cancel: &dyn CancelSignal,
    ) -> Result<u32, RunError> {
        sink.stdout(b"ok\n");
        Ok(0)
    }
}

/// A transport with **nothing to say**: the walk never reads the pane, and a
/// test that spawned a real shell would need one on every machine the suite
/// runs on (Windows has no `/bin/sh`; the `default_shell` group is that known
/// limit).
struct Quiet;

impl emuterra_ui::transport::Transport for Quiet {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<emuterra_ui::transport::TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// An application with one pane and the fake fleet.
fn an_app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads");
    let session = emuterra_ui::session::Session::from_transport(Box::new(Quiet), 80, 24);
    TerminalApp::with_session(
        "phase7",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(font),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    )
    .with_host_facts(facts())
    .on_parallel_runner(Arc::new(FakeRunner))
    // The recorder's directory: the panel needs one to ask for a name, and
    // the walk never saves a macro (it records and the test ends).
    .with_macro_dir(std::env::temp_dir().join("emuterra-phase7-walk-macros"))
}

/// A key with a named code and only the modifiers asked for.
fn key(code: KeyCode, ctrl: bool, shift: bool) -> Key {
    Key {
        code,
        ctrl,
        shift,
        alt: false,
    }
}

fn typed(c: char) -> Key {
    emuterra_ui::app::key_from(
        WinitKey::Character(c.to_string().into()),
        ModifiersState::empty(),
    )
}

fn named(name: NamedKey) -> Key {
    emuterra_ui::app::key_from(WinitKey::Named(name), ModifiersState::empty())
}

fn plain(code: KeyCode) -> Key {
    key(code, false, false)
}

fn ctrl_f10() -> Key {
    key(KeyCode::F(10), true, false)
}

fn ctrl_shift_u() -> Key {
    key(KeyCode::Char('u'), true, true)
}

fn ctrl_shift_x() -> Key {
    key(KeyCode::Char('x'), true, true)
}

/// The key a walk presses, through the **same order** the event handler uses.
fn walk_press(app: &mut TerminalApp, key: Key) {
    if app.menu_bar_key(key) {
        return;
    }
    if let Some(action) = app.press(key) {
        app.apply(action);
    }
}

fn step(n: usize, what: &str) {
    println!("STEP {n}: {what}");
}

/// Walk the open menu to the row called `label`, and press `Enter` on it.
fn choose_menu_row(app: &mut TerminalApp, menu: &str, label: &str) {
    let mut guard = 0;
    while app.open_menu_label() != Some(menu) {
        walk_press(app, plain(KeyCode::Right));
        guard += 1;
        assert!(guard < 20, "the menu bar never reached `{menu}`");
    }
    let at = app
        .open_menu_rows()
        .iter()
        .position(|row| row.label == label)
        .unwrap_or_else(|| panic!("`{menu}` has no `{label}` row"));
    guard = 0;
    while app.open_menu_selected() != Some(at) {
        walk_press(app, plain(KeyCode::Down));
        guard += 1;
        assert!(guard < 20, "the menu never reached `{label}`");
    }
    walk_press(app, plain(KeyCode::Enter));
}

/// The panel's rows, as text.
fn modal_text(app: &TerminalApp) -> String {
    app.modal_lines().join("\n")
}

/// `Ctrl+F10` → *Tools → Port forwarding…* opens the *Tools* side tab; the
/// chord opens the **same** panel from the terminal.
#[test]
fn the_tools_panel_is_reached_from_the_keyboard() {
    let mut app = an_app();
    let mut n = 0;
    n += 1;
    step(n, "Ctrl+F10 opens the first menu");
    walk_press(&mut app, ctrl_f10());
    assert!(app.menu_bar_is_open(), "the menu bar did not open");

    n += 1;
    step(n, "Right to Tools, Down to Tunnels…, Enter");
    choose_menu_row(&mut app, "Tools", "Tunnels…");
    assert_eq!(
        app.side_tab(),
        SideTab::Tools,
        "the keyboard row did not open the Tools tab"
    );
    assert!(!app.menu_bar_is_open(), "the menu stayed open");
    assert!(!app.modal_is_open(), "a modal opened over the panel");

    n += 1;
    step(n, "Ctrl+Shift+U opens the same panel from a fresh window");
    app = an_app();
    assert_eq!(
        app.side_tab(),
        SideTab::Sessions,
        "a fresh window starts on Sessions"
    );
    walk_press(&mut app, ctrl_shift_u());
    assert_eq!(
        app.side_tab(),
        SideTab::Tools,
        "`ui.tunnels_key` did not open the Tools tab"
    );
}

/// `Ctrl+Shift+X` opens the run dialog; its fields are typed, `Enter` on *Run*
/// starts the run, `Right` walks the three views and `Enter` closes it.
#[test]
fn the_run_dialog_is_filled_run_and_read_from_the_keyboard() {
    let mut app = an_app();
    let mut n = 0;
    n += 1;
    step(n, "Ctrl+Shift+X opens the run dialog");
    walk_press(&mut app, ctrl_shift_x());
    assert_eq!(
        app.modal_title(),
        "Run a command on hosts",
        "the chord did not open the run dialog"
    );

    n += 1;
    step(n, "the hosts are typed into the first field");
    for c in "web-1".chars() {
        assert!(
            app.press(typed(c)).is_none(),
            "the hosts field took the key"
        );
    }
    n += 1;
    step(n, "ArrowDown, and the command is typed");
    // The *Choose…* button stands between the hosts field and the command, so
    // the walk is two steps down.
    for _ in 0..2 {
        assert!(app.press(named(NamedKey::ArrowDown)).is_none());
    }
    for c in "true".chars() {
        assert!(
            app.press(typed(c)).is_none(),
            "the command field took the key"
        );
    }
    let text = modal_text(&app);
    assert!(
        text.contains("web-1") && text.contains("true"),
        "the preview does not name the host and its command:\n{text}"
    );

    n += 1;
    step(n, "Enter on Run starts the run");
    // The **Run** button's own row — not the first row of buttons: the
    // *Choose…* button is a row of buttons in the body, and it comes before
    // the foot.
    let buttons = app
        .modal_rows()
        .iter()
        .position(|row| {
            matches!(row, ModalRow::Buttons { buttons, .. }
                if buttons.iter().any(|b| b.key == emuterra_ui::parallel_dialog::RUN))
        })
        .expect("the dialog has a Run button row");
    app.focus_modal_row(buttons);
    assert!(
        app.press(named(NamedKey::Enter)).is_none(),
        "Enter took the key"
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.drain_parallel();
        if app
            .parallel_results()
            .map(|results| results.results().len())
            == Some(1)
        {
            break;
        }
        assert!(Instant::now() < deadline, "the row did not arrive");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        app.modal_title(),
        emuterra_session::tr!(emuterra_ui::parallel_dialog::RESULTS_TITLE),
        "the results did not open"
    );

    n += 1;
    step(n, "the list shows the stream, and back to the table");
    // The view switch opens the **shared list**: the arrow opens it, the
    // list's own arrow moves the highlight and `Enter` chooses.
    //
    // The window has a size: a **list** needs room to be drawn in.
    app.refresh_hits((1200, 800));
    assert!(app.press(named(NamedKey::ArrowRight)).is_none());
    assert!(app.press(named(NamedKey::ArrowDown)).is_none());
    assert!(app.press(named(NamedKey::Enter)).is_none());
    let stream = modal_text(&app);
    assert!(
        stream.contains("web-1$") && stream.contains("ok"),
        "the stream view is not the run's own text:\n{stream}"
    );
    assert!(app.press(named(NamedKey::ArrowRight)).is_none());
    assert!(app.press(named(NamedKey::ArrowUp)).is_none());
    assert!(app.press(named(NamedKey::Enter)).is_none());
    assert!(
        modal_text(&app).contains("web-1 — ok"),
        "the list did not come back to the table"
    );

    n += 1;
    step(n, "Enter on Close closes the results");
    let buttons = app
        .modal_rows()
        .iter()
        .position(|row| matches!(row, ModalRow::Buttons { .. }))
        .expect("the results have a button row");
    app.focus_modal_row(buttons);
    assert!(app.press(named(NamedKey::Enter)).is_none());
    assert!(!app.form_page_is_shown(), "the results stayed open");
}

/// *Macros → Record a macro…* is reached with the keyboard, and a typed name
/// starts the recording.
///
/// The *Macros* side tab's four actions have **no key path of their own**,
/// so this row is the keyboard's way into the recorder.
#[test]
fn the_recorder_asks_for_a_name_from_the_keyboard() {
    let mut app = an_app();
    let mut n = 0;
    n += 1;
    step(n, "Ctrl+F10, Right to Macros, Enter on Record a macro…");
    walk_press(&mut app, ctrl_f10());
    choose_menu_row(&mut app, "Macros", "Record macro…");
    assert!(
        app.modal_is_open(),
        "the menu row did not ask for the macro's name"
    );

    n += 1;
    step(n, "the name is typed and Enter starts the recording");
    for c in "walk".chars() {
        assert!(app.modal_press(typed(c)), "the name field took the key");
    }
    let buttons = app
        .modal_rows()
        .iter()
        .position(|row| matches!(row, ModalRow::Buttons { .. }))
        .expect("the name panel has a button row");
    app.focus_modal_row(buttons);
    assert!(app.modal_press(named(NamedKey::Enter)));
    assert!(app.is_recording(), "Enter did not start the recording");
    assert!(
        app.note().contains("recording walk"),
        "the strip does not say the recording started: {}",
        app.note()
    );
}
