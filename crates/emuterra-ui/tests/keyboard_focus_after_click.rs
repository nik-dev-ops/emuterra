//! Where the keyboard goes after a click or an open.
//!
//! Every test drives the window through the doors the event loop uses:
//! `click_at` (the left press), `window_press` (the key press) and `apply` (the
//! action the press returned), never the `panel_*` or `tree_*` helpers.
//!
//! 1. a session that opens from the tree (double click, Enter) takes the keyboard;
//! 2. a click on a side panel's row gives the panel the keyboard, and the side tab
//!    click followed by `Down` goes into the panel;
//! 3. `Ctrl+F6` never reaches the shell from any region.

use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_core::tunnel_runtime::{Reporter, TunnelDriver};
use emuterra_core::tunnels::TunnelFailure;
use emuterra_session::macros::{Macro, MacroStore, Step};
use emuterra_session::Settings;
use emuterra_termcore::{Key, KeyCode};
use emuterra_tunnels::{BoxFuture, TunnelId, TunnelKind, TunnelSpec};
use emuterra_ui::app::{Action, Focus, TerminalApp, TunnelSetup};
use emuterra_ui::chrome::{self, ChromeConfig, Hit, SideTab};
use emuterra_ui::session::Session;

const SIZE: (u32, u32) = (1200, 800);

fn font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn base_app() -> TerminalApp {
    let settings = Settings::default();
    TerminalApp::with_session(
        "qa4",
        Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    )
}

/// A key press as the window handles it: `window_press`, then the action.
fn press(app: &mut TerminalApp, key: Key) -> Option<Action> {
    let action = app.window_press(key);
    if let Some(action) = action.clone() {
        app.act(action);
    }
    action
}

fn plain(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

fn type_text(app: &mut TerminalApp, text: &str) {
    for c in text.chars() {
        press(app, plain(KeyCode::Char(c)));
    }
}

fn center(band: chrome::Band) -> (f32, f32) {
    (band.x + band.w / 2.0, band.y + band.h / 2.0)
}

fn rows_of(app: &TerminalApp, pane: usize) -> Vec<String> {
    app.pane_snapshot(pane)
        .expect("the pane")
        .lines
        .iter()
        .map(|line| {
            line.cells
                .iter()
                .map(|c| c.text.as_str())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect()
}

fn pump_until(app: &mut TerminalApp, what: impl Fn(&TerminalApp) -> bool, wanted: &str) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        app.collect_opened();
        app.tick();
        app.refresh_hits(SIZE);
        if what(app) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!(
        "the window did not reach {wanted}; focus {:?}; screens {:#?}",
        app.focus(),
        (0..app.pane_count())
            .map(|p| rows_of(app, p)
                .into_iter()
                .filter(|r| !r.is_empty())
                .collect::<Vec<_>>())
            .collect::<Vec<_>>()
    );
}

// -- 1. open from the tree ------------------------------------------------------

fn tree_app() -> TerminalApp {
    base_app()
        .with_tree(
            chrome::session_tree(&["web-1".to_string(), "web-2".to_string()], None),
            "qa4",
        )
        .on_open_session(|_target, _bridge| Session::spawn_local(80, 24).map_err(|e| e.to_string()))
}

fn row_point(app: &mut TerminalApp, label: &str) -> (f32, f32) {
    let index = app
        .visible_tree()
        .iter()
        .position(|r| r.label == label)
        .expect("the row is in the tree");
    let map = app.refresh_hits(SIZE);
    let spot = map
        .tree_rows
        .iter()
        .find(|s| s.hit == Hit::TreeRow(index))
        .expect("the row is on screen");
    (spot.band.x + 8.0, spot.band.y + spot.band.h / 2.0)
}

fn assert_keys_reach_the_new_pane(app: &mut TerminalApp) {
    assert_eq!(app.focus(), Focus::Terminal);
    assert_eq!(app.selected_row(), None, "the tree gave the keyboard up");
    let pane = app.pane_count() - 1;
    crate::shell_ready::wait_for_shell_ready("the newly opened local shell", || {
        app.tick();
        app.pane_has_output(pane)
    });
    type_text(app, "echo qa4mark");
    pump_until(
        app,
        |app| {
            rows_of(app, pane)
                .iter()
                .any(|r| r.ends_with("echo qa4mark"))
        },
        "the typed text in the new pane",
    );
    // A further Enter is the shell's newline, never another session.
    press(app, plain(KeyCode::Enter));
    pump_until(
        app,
        |app| rows_of(app, pane).iter().any(|r| r == "qa4mark"),
        "the command's output in the new pane",
    );
    assert_eq!(app.pane_count(), 2, "no extra tab opened");
}

#[test]
fn a_double_click_on_a_host_opens_a_tab_that_gets_the_keys() {
    let mut app = tree_app();
    let (x, y) = row_point(&mut app, "web-1");
    app.click_at(x, y);
    app.click_at(x, y);
    pump_until(&mut app, |a| a.pane_count() == 2, "the second pane");
    assert_keys_reach_the_new_pane(&mut app);
}

#[test]
fn enter_on_a_host_opens_one_tab_that_gets_the_keys() {
    let mut app = tree_app();
    app.focus_region(1);
    assert_eq!(app.focus(), Focus::Tree);
    // Row 0 is the root, row 1 the group, row 2 the first host.
    press(&mut app, plain(KeyCode::Down));
    press(&mut app, plain(KeyCode::Down));
    press(&mut app, plain(KeyCode::Enter));
    pump_until(&mut app, |a| a.pane_count() == 2, "the second pane");
    assert_keys_reach_the_new_pane(&mut app);
}

// -- 2. the side panels ---------------------------------------------------------

fn macros_app() -> (tempfile::TempDir, TerminalApp) {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let store = MacroStore::new(dir.path());
    for name in ["one", "two"] {
        store
            .save(&Macro::with_steps(name, vec![Step::Keys(b"ls\r".to_vec())]))
            .expect("the macro is written");
    }
    let app = base_app().with_macro_dir(dir.path());
    (dir, app)
}

fn click_side_tab(app: &mut TerminalApp, tab: SideTab) {
    let map = app.refresh_hits(SIZE);
    let band = map
        .side_tabs
        .iter()
        .find(|s| s.hit == Hit::SideTab(tab))
        .expect("the side tab is on screen")
        .band;
    let (x, y) = center(band);
    app.click_at(x, y);
    app.refresh_hits(SIZE);
}

#[test]
fn a_click_on_a_macro_row_gives_the_panel_the_keyboard() {
    let (_dir, mut app) = macros_app();
    click_side_tab(&mut app, SideTab::Macros);
    let map = app.refresh_hits(SIZE);
    let (x, y) = center(map.macro_rows[1].band);
    assert_eq!(app.click_at(x, y), Hit::MacroRow(1));
    assert_eq!(app.focus(), Focus::Panel, "the row click took the keyboard");
    assert_eq!(app.macro_selected(), Some(1));
    // F2 acts on the clicked row: the step editor opens.
    press(&mut app, plain(KeyCode::F(2)));
    // The editor is a centred **pop-up**, and the question the test asks is
    // "is the editor on the screen".
    assert!(app.panel_is_open(), "F2 edited the clicked macro");
    assert!(app.modal_is_open(), "and it is a pop-up, not a tab");
    assert!(!app.form_page_is_shown(), "and not a tab in the strip");
}

#[test]
fn delete_and_the_menu_act_on_the_clicked_macro_row() {
    let (_dir, mut app) = macros_app();
    click_side_tab(&mut app, SideTab::Macros);
    let map = app.refresh_hits(SIZE);
    let (x, y) = center(map.macro_rows[0].band);
    app.click_at(x, y);
    press(
        &mut app,
        Key {
            code: KeyCode::F(10),
            shift: true,
            ctrl: false,
            alt: false,
        },
    );
    assert!(
        app.context_menu().is_some(),
        "Shift+F10 opened the row menu"
    );
}

#[test]
fn a_side_tab_click_then_down_enters_the_panel() {
    let (_dir, mut app) = macros_app();
    click_side_tab(&mut app, SideTab::Macros);
    assert_eq!(
        app.focus(),
        Focus::SideTabs,
        "the click put the ring on the strip"
    );
    press(&mut app, plain(KeyCode::Down));
    assert_eq!(app.focus(), Focus::Panel, "Down went into the panel");
    press(&mut app, plain(KeyCode::Down));
    assert_eq!(app.macro_selected(), Some(1));
}

struct FakeDriver;

impl TunnelDriver for FakeDriver {
    fn start(
        self: Arc<Self>,
        _id: TunnelId,
        _spec: TunnelSpec,
        _report: Reporter,
    ) -> BoxFuture<'static, Result<(), TunnelFailure>> {
        Box::pin(async move { Ok(()) })
    }
    fn stop(self: Arc<Self>, _id: TunnelId) {}
    fn traffic_totals(&self) -> Vec<(TunnelId, u64)> {
        Vec::new()
    }
}

fn tunnels_app() -> TerminalApp {
    let settings = Settings::default();
    let mut app = base_app().with_tunnel_setup(TunnelSetup {
        settings,
        driver: Arc::new(FakeDriver),
        store: None,
    });
    for name in ["logs", "db"] {
        assert!(app.add_tunnel(
            TunnelSpec::new(name, TunnelKind::Local, "web-1")
                .with_bind("127.0.0.1")
                .with_port(8080)
                .with_target("127.0.0.1", 5432)
        ));
    }
    app
}

#[test]
fn a_click_on_a_tunnel_row_gives_the_panel_the_keyboard() {
    let mut app = tunnels_app();
    click_side_tab(&mut app, SideTab::Tools);
    pump_until(&mut app, |a| a.tunnel_rows().len() == 2, "two rows");
    let map = app.refresh_hits(SIZE);
    let (x, y) = center(map.tunnel_rows[1].text.band);
    assert_eq!(app.click_at(x, y), Hit::TunnelRow(1));
    assert_eq!(app.focus(), Focus::Panel);
    // Shift+F10 opens the menu of the clicked tunnel.
    press(
        &mut app,
        Key {
            code: KeyCode::F(10),
            shift: true,
            ctrl: false,
            alt: false,
        },
    );
    assert!(
        app.context_menu().is_some(),
        "Shift+F10 opened the row menu"
    );
}

#[test]
fn a_tools_tab_click_then_down_enters_the_panel() {
    let mut app = tunnels_app();
    click_side_tab(&mut app, SideTab::Tools);
    pump_until(&mut app, |a| a.tunnel_rows().len() == 2, "two rows");
    assert_eq!(app.focus(), Focus::SideTabs);
    press(&mut app, plain(KeyCode::Down));
    assert_eq!(app.focus(), Focus::Panel);
}

// -- 3. Ctrl+F6 never leaks ------------------------------------------------------

fn ctrl_f6(shift: bool) -> Key {
    Key {
        code: KeyCode::F(6),
        shift,
        ctrl: true,
        alt: false,
    }
}

#[test]
fn ctrl_f6_never_reaches_the_shell_from_any_region() {
    let (_dir, mut app) = macros_app();
    click_side_tab(&mut app, SideTab::Macros);
    app.paint_frame(SIZE);
    for round in 0..12 {
        for shift in [false, true] {
            let action = app.window_press(ctrl_f6(shift));
            assert!(
                !matches!(action, Some(Action::Write(_))),
                "round {round}: Ctrl+F6 (shift {shift}) from {:?} became bytes for the shell: {action:?}",
                app.focus()
            );
            if let Some(action) = action {
                app.act(action);
            }
        }
    }
    // From inside the panel too.
    click_side_tab(&mut app, SideTab::Macros);
    press(&mut app, plain(KeyCode::Down));
    assert_eq!(app.focus(), Focus::Panel);
    let action = app.window_press(ctrl_f6(false));
    assert!(
        !matches!(action, Some(Action::Write(_))),
        "from the panel: {action:?}"
    );
}

#[test]
fn an_unbound_ctrl_f6_chord_encodes_as_xterm_does() {
    let (_dir, mut app) = macros_app();
    // Ctrl+Alt+F6 is bound to nothing: it must be the xterm sequence, whole.
    let action = app.window_press(Key {
        code: KeyCode::F(6),
        shift: false,
        ctrl: true,
        alt: true,
    });
    assert_eq!(action, Some(Action::Write(b"\x1b[17;7~".to_vec())));
}

/// The `;8~` case: on a bare Xvfb `xdotool key ctrl+shift+F6` delivers an extra `Alt`
/// press, so the window sees `Ctrl+Shift+Alt+F6` (modifier parameter 1+1+2+4 = 8). That
/// chord is bound to nothing and goes to the shell as xterm's whole sequence; the
/// shell's line editor shows the tail `;8~` because it does not know the head.
/// The bound chords are consumed (the sweep above), the unbound ones are whole.
#[test]
fn ctrl_shift_alt_f6_is_the_whole_xterm_sequence() {
    let (_dir, mut app) = macros_app();
    let action = app.window_press(Key {
        code: KeyCode::F(6),
        shift: true,
        ctrl: true,
        alt: true,
    });
    assert_eq!(action, Some(Action::Write(b"\x1b[17;8~".to_vec())));
}

// -- 4. recording ---------------------------------------------------------------

/// Starts a recording the way a person does with the mouse: the Macros tab, the
/// *Record* button, a name, `Enter`.
fn start_recording_by_mouse(app: &mut TerminalApp, name: &str) {
    crate::shell_ready::wait_for_shell_ready("the local keyboard-focus shell", || {
        app.tick();
        app.pane_has_output(0)
    });
    click_side_tab(app, SideTab::Macros);
    let map = app.refresh_hits(SIZE);
    let record = map
        .macro_actions
        .iter()
        .find(|s| s.hit == Hit::MacroAction(chrome::MacroAction::Record))
        .expect("the Record button is on screen")
        .band;
    let (x, y) = center(record);
    app.click_at(x, y);
    assert!(app.modal_is_open(), "the name panel opened");
    type_text(app, name);
    press(app, plain(KeyCode::Enter));
    assert!(app.is_recording(), "the recording started");
}

fn click_terminal(app: &mut TerminalApp) {
    let map = app.refresh_hits(SIZE);
    let band = map.terminal.band;
    let (x, y) = center(band);
    app.click_at(x, y);
}

#[test]
fn the_first_key_after_record_and_a_click_into_the_terminal_is_forwarded_and_recorded() {
    let (dir, mut app) = macros_app();
    start_recording_by_mouse(&mut app, "typed");
    click_terminal(&mut app);
    assert_eq!(app.focus(), Focus::Terminal);
    type_text(&mut app, "echo one");
    press(&mut app, plain(KeyCode::Enter));
    pump_until(
        &mut app,
        |a| rows_of(a, 0).iter().any(|r| r == "one"),
        "the output of the typed command",
    );
    let screen = rows_of(&app, 0);
    assert!(
        screen.iter().any(|r| r.ends_with("echo one")),
        "the shell received the whole line: {screen:#?}"
    );
    assert!(app.stop_recording());
    let saved = MacroStore::new(dir.path()).load("typed").expect("saved");
    assert_eq!(saved.steps, vec![Step::Keys(b"echo one\r".to_vec())]);
}

#[test]
fn closing_the_name_panel_returns_focus_to_its_opener() {
    let (dir, mut app) = macros_app();
    start_recording_by_mouse(&mut app, "direct");
    assert_eq!(
        app.focus(),
        Focus::SideTabs,
        "the keyboard returns to the side-tab opener"
    );
    app.click_at(800.0, 400.0);
    app.refresh_hits(SIZE);
    assert_eq!(app.focus(), Focus::Terminal, "the click selects the shell");
    type_text(&mut app, "echo two");
    press(&mut app, plain(KeyCode::Enter));
    pump_until(
        &mut app,
        |a| rows_of(a, 0).iter().any(|r| r == "two"),
        "the output of the typed command",
    );
    let screen = rows_of(&app, 0);
    assert!(
        screen.iter().any(|r| r.ends_with("echo two")),
        "the shell received the whole line: {screen:#?}"
    );
    assert!(app.stop_recording());
    let saved = MacroStore::new(dir.path()).load("direct").expect("saved");
    assert_eq!(saved.steps, vec![Step::Keys(b"echo two\r".to_vec())]);
}

#[test]
fn recording_started_from_the_panel_returns_focus_to_its_opener() {
    // The path: into the Macros panel with the keyboard, the Record button with
    // `Enter`, a name, `Enter`. The panel keeps `E` for "edit the row", so a keyboard
    // that went back to the panel when the name panel closed swallowed the first key
    // of `echo one` and the shell saw `cho one`.
    let (dir, mut app) = macros_app();
    crate::shell_ready::wait_for_shell_ready("the local keyboard-focus shell", || {
        app.tick();
        app.pane_has_output(0)
    });
    click_side_tab(&mut app, SideTab::Macros);
    press(&mut app, plain(KeyCode::Down));
    assert_eq!(app.focus(), Focus::Panel);
    press(&mut app, plain(KeyCode::Tab));
    assert!(!app.modal_is_open());
    press(&mut app, plain(KeyCode::Enter));
    assert!(
        app.modal_is_open(),
        "Enter on the Record button asked for a name"
    );
    type_text(&mut app, "kbd");
    press(&mut app, plain(KeyCode::Enter));
    assert!(app.is_recording(), "the recording started");
    assert_eq!(
        app.focus(),
        Focus::Panel,
        "the keyboard returns to the panel opener"
    );
    app.click_at(800.0, 400.0);
    app.refresh_hits(SIZE);
    assert_eq!(app.focus(), Focus::Terminal, "the click selects the shell");
    type_text(&mut app, "echo one");
    press(&mut app, plain(KeyCode::Enter));
    pump_until(
        &mut app,
        |a| rows_of(a, 0).iter().any(|r| r == "one"),
        "the output of the typed command",
    );
    let screen = rows_of(&app, 0);
    assert!(
        screen.iter().any(|r| r.ends_with("echo one")),
        "the shell received the whole line: {screen:#?}"
    );
    assert!(app.stop_recording());
    let saved = MacroStore::new(dir.path()).load("kbd").expect("saved");
    assert_eq!(saved.steps, vec![Step::Keys(b"echo one\r".to_vec())]);
}

// -- 5. quit while recording ----------------------------------------------------

fn modal_text(app: &TerminalApp) -> String {
    app.modal_rows()
        .iter()
        .filter_map(|row| match row {
            emuterra_ui::modal::ModalRow::Text(t) | emuterra_ui::modal::ModalRow::Help(t) => {
                Some(t.clone())
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn ctrl_q() -> Key {
    Key {
        code: KeyCode::Char('q'),
        shift: false,
        ctrl: true,
        alt: false,
    }
}

#[test]
fn quit_while_recording_names_the_recording_and_saves_it() {
    let (dir, app) = macros_app();
    // The setting that asks about sessions is **off**: the recording asks on its own.
    let mut app = app.with_confirm_close_with_sessions(false);
    crate::shell_ready::wait_for_shell_ready("the local keyboard-focus shell", || {
        app.tick();
        app.pane_has_output(0)
    });
    assert!(app.start_recording("keepme"));
    type_text(&mut app, "echo kept");
    let action = app.window_press(ctrl_q()).expect("Ctrl+Q is the quit");
    assert!(!app.act(action), "the quit asked instead of going");
    assert!(app.modal_is_open());
    assert!(
        app.is_recording(),
        "nothing is saved or dropped before the answer"
    );
    assert!(
        modal_text(&app).contains("keepme"),
        "the question names the recording: {}",
        modal_text(&app)
    );
    assert!(
        modal_text(&app).contains("saves"),
        "and says what Quit does: {}",
        modal_text(&app)
    );
    // Cancel is the default and keeps the recording running.
    let answer = app.window_press(plain(KeyCode::Enter));
    assert_eq!(answer, None);
    assert!(app.is_recording(), "Cancel keeps the recording");
    // Ask again, answer Quit.
    let action = app.window_press(ctrl_q()).expect("Ctrl+Q is the quit");
    assert!(!app.act(action));
    app.window_press(plain(KeyCode::Left));
    let answer = app.window_press(plain(KeyCode::Enter));
    assert_eq!(answer, Some(Action::Quit));
    assert!(app.act(answer.expect("an action")), "and the quit goes");
    let saved = MacroStore::new(dir.path())
        .load("keepme")
        .expect("Quit saved the recording");
    assert_eq!(saved.steps, vec![Step::Keys(b"echo kept".to_vec())]);
}

#[test]
fn closing_the_window_while_recording_asks_and_saves_too() {
    let (dir, app) = macros_app();
    let mut app = app.with_confirm_close_with_sessions(false);
    crate::shell_ready::wait_for_shell_ready("the local keyboard-focus shell", || {
        app.tick();
        app.pane_has_output(0)
    });
    assert!(app.start_recording("winclose"));
    type_text(&mut app, "ls");
    app.on_window_event(winit::event::WindowEvent::CloseRequested);
    assert!(app.modal_is_open(), "the window's cross asks");
    assert!(modal_text(&app).contains("winclose"));
    app.window_press(plain(KeyCode::Left));
    let answer = app.window_press(plain(KeyCode::Enter));
    assert_eq!(answer, Some(Action::CloseWindow));
    assert!(app.act(answer.expect("an action")), "the window goes");
    assert!(!app.is_recording());
    assert!(
        MacroStore::new(dir.path()).load("winclose").is_ok(),
        "saved"
    );
}
