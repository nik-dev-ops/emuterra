use std::io;
use std::sync::{Arc, Mutex};

use emuterra_session::Settings;
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Action, Bindings, TerminalApp};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::clipboard::{Clipboard, MemoryClipboard};
use emuterra_ui::session::Session;
use emuterra_ui::transport::Transport;

#[derive(Clone, Default)]
struct Recorder(Arc<Mutex<Vec<u8>>>);

impl Transport for Recorder {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    }
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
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

/// The **remote** recorder: a transport that answers as an SSH session, so the
/// window's own rules about hosts (a *host* pane is a remote pane) apply.
///
/// The window reproduced here has four **SSH** tabs and the Home tab, and MultiExec
/// left the ordinary view behind. A local shell and an SSH session differ in
/// exactly two places the window can see — `Session::is_remote` and the pane's
/// *origin* — so the fixture that reproduces it is a remote
/// transport, not a local shell.
#[derive(Clone, Default)]
struct RemoteRecorder(Arc<Mutex<Vec<u8>>>);

impl Transport for RemoteRecorder {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    }
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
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
        true
    }
}

struct Fixture {
    app: TerminalApp,
    recorders: [Recorder; 3],
    clipboard: Arc<Mutex<MemoryClipboard>>,
}

#[derive(Clone)]
struct SharedClipboard(Arc<Mutex<MemoryClipboard>>);

impl Clipboard for SharedClipboard {
    fn set_text(&mut self, text: &str) -> Result<(), emuterra_ui::clipboard::ClipError> {
        self.0.lock().unwrap().set_text(text)
    }
    fn set_html(
        &mut self,
        html: &str,
        alt_text: &str,
    ) -> Result<(), emuterra_ui::clipboard::ClipError> {
        self.0.lock().unwrap().set_html(html, alt_text)
    }
    fn set_primary(&mut self, text: &str) -> Result<(), emuterra_ui::clipboard::ClipError> {
        self.0.lock().unwrap().set_primary(text)
    }
    fn get_text(&self) -> Result<String, emuterra_ui::clipboard::ClipError> {
        self.0.lock().unwrap().get_text()
    }
    fn get_primary_text(&self) -> Result<String, emuterra_ui::clipboard::ClipError> {
        self.0.lock().unwrap().get_primary_text()
    }
    fn has_text(&self) -> bool {
        self.0.lock().unwrap().has_text()
    }
    fn is_available(&self) -> bool {
        true
    }
}

fn fixture() -> Fixture {
    fixture_with_modes([false; 3], true)
}

fn fixture_with_modes(bracketed: [bool; 3], multi_exec: bool) -> Fixture {
    let settings = Settings::default();
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("bundled test font");
    let recorders = [
        Recorder::default(),
        Recorder::default(),
        Recorder::default(),
    ];
    let session = |recorder: &Recorder, bracketed: bool| {
        let mut session = Session::from_transport(Box::new(recorder.clone()), 80, 24);
        if bracketed {
            session.terminal_mut().advance(b"\x1b[?2004h");
        }
        session
    };
    let mut first_session = session(&recorders[0], bracketed[0]);
    first_session.terminal_mut().advance(b"copied");
    let mut app = TerminalApp::with_session(
        "local-1",
        first_session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(emuterra_termgpu::atlas::load_font(&font).unwrap()),
        Bindings::from_settings(&settings).unwrap(),
        0,
        ChromeConfig::from_settings(&settings),
    );
    app.add_pane(session(&recorders[1], bracketed[1]), "local-2".into());
    app.add_pane(session(&recorders[2], bracketed[2]), "local-3".into());
    if multi_exec {
        app.open_multi_exec();
    }
    Fixture {
        app,
        recorders,
        clipboard: Arc::new(Mutex::new(MemoryClipboard::new())),
    }
}

fn fixture_with_clipboard() -> Fixture {
    fixture_with_clipboard_text("pasted")
}

/// The window: **four SSH tabs** and the Home tab, at the window size.
///
/// The tabs are **remote** (a transport that answers as an SSH session), so the
/// window's own rules about *host* panes apply — the ones the local-shell
/// fixture never reaches.
fn ssh_fixture() -> (TerminalApp, Vec<RemoteRecorder>) {
    let settings = Settings::default();
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("bundled test font");
    let recorders: Vec<RemoteRecorder> = (0..4).map(|_| RemoteRecorder::default()).collect();
    let session =
        |recorder: &RemoteRecorder| Session::from_transport(Box::new(recorder.clone()), 80, 24);
    let mut app = TerminalApp::with_session(
        "web-1",
        session(&recorders[0]),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(emuterra_termgpu::atlas::load_font(&font).unwrap()),
        Bindings::from_settings(&settings).unwrap(),
        0,
        ChromeConfig::from_settings(&settings),
    );
    for (index, recorder) in recorders.iter().enumerate().skip(1) {
        app.add_pane(session(recorder), format!("web-{index}"));
    }
    app.set_window_size(OWNER_WINDOW);
    (app, recorders)
}

/// The window size.
const OWNER_WINDOW: (u32, u32) = (1920, 1129);

fn fixture_with_clipboard_text(text: &str) -> Fixture {
    let mut f = fixture();
    let clipboard = f.clipboard.clone();
    {
        let mut clipboard = clipboard.lock().unwrap();
        clipboard.set_text(text).unwrap();
        clipboard.set_primary(text).unwrap();
    }
    f.app = f.app.with_mouse(
        emuterra_ui::mouse::MouseConfig::from_settings(&Settings::default()),
        Box::new(SharedClipboard(clipboard)) as Box<dyn Clipboard>,
        None,
    );
    f
}

fn fixture_with_clipboard_without_multi_exec() -> Fixture {
    let mut f = fixture_with_modes([false; 3], false);
    let clipboard = f.clipboard.clone();
    {
        let mut clipboard = clipboard.lock().unwrap();
        clipboard.set_text("pasted").unwrap();
        clipboard.set_primary("pasted").unwrap();
    }
    f.app = f.app.with_mouse(
        emuterra_ui::mouse::MouseConfig::from_settings(&Settings::default()),
        Box::new(SharedClipboard(clipboard)) as Box<dyn Clipboard>,
        None,
    );
    f
}

fn fixture_with_tab_and_clipboard() -> Fixture {
    let mut f = fixture_with_clipboard_without_multi_exec();
    assert!(f.app.open_local_tab(), "a second tab opens");
    f.app.refresh_hits((1400, 900));
    f
}

fn hit_center(app: &TerminalApp, hit: emuterra_ui::chrome::Hit) -> (f32, f32) {
    let map = app.hit_map();
    let band = match hit {
        emuterra_ui::chrome::Hit::Terminal => map.terminal.band,
        emuterra_ui::chrome::Hit::Tab(_) => {
            map.tabs
                .iter()
                .find(|spot| matches!(spot.hit, emuterra_ui::chrome::Hit::Tab(_)))
                .expect("a tab is present")
                .band
        }
        emuterra_ui::chrome::Hit::ToolbarButton(_) => {
            map.toolbar
                .first()
                .expect("a toolbar button is present")
                .band
        }
        _ => panic!("unsupported test hit"),
    };
    if hit == emuterra_ui::chrome::Hit::Terminal {
        // The band can be taller than its fixed row count. Use its first cell
        // rather than assuming the geometric center is inside the grid.
        (band.x + 1.0, band.y + 1.0)
    } else {
        (band.x + band.w / 2.0, band.y + band.h / 2.0)
    }
}

#[test]
fn middle_click_split_between_grid_and_chrome_never_broadcasts() {
    use emuterra_ui::chrome::Hit;
    use emuterra_ui::mouse::Button;

    let mut f = fixture_with_clipboard();
    f.app.refresh_hits((1400, 900));
    let grid = hit_center(&f.app, Hit::Terminal);
    let toolbar = hit_center(&f.app, Hit::ToolbarButton(0));

    f.app.on_pointer_moved(grid.0, grid.1);
    f.app.on_button(Button::Middle, grid);
    f.app.on_pointer_moved(toolbar.0, toolbar.1);
    assert!(
        !f.app.on_middle_released(),
        "grid-to-toolbar is not a paste"
    );
    assert_all_bytes(&f, b"");

    f.app.on_pointer_moved(toolbar.0, toolbar.1);
    f.app.on_button(Button::Middle, toolbar);
    f.app.on_pointer_moved(grid.0, grid.1);
    assert!(
        !f.app.on_middle_released(),
        "toolbar-to-grid is not a paste"
    );
    assert_all_bytes(&f, b"");
}

fn key(code: KeyCode, ctrl: bool, shift: bool) -> Key {
    Key {
        code,
        ctrl,
        shift,
        alt: false,
    }
}

fn press(f: &mut Fixture, key: Key) {
    if let Some(action) = f.app.press(key) {
        f.app.apply(action);
    }
}

fn assert_all_bytes(f: &Fixture, bytes: &[u8]) {
    for (i, recorder) in f.recorders.iter().enumerate() {
        assert_eq!(
            *recorder.0.lock().unwrap(),
            bytes,
            "pane {i} received different bytes"
        );
    }
}

#[test]
fn every_terminal_key_in_multi_exec_reaches_all_three_panes() {
    let mut f = fixture();
    f.app = f.app.with_broadcast_enter_only(true);
    for (key, bytes) in [
        (key(KeyCode::Char('c'), true, false), b"\x03".as_slice()),
        (key(KeyCode::Enter, false, false), b"\r"),
        (key(KeyCode::Char('d'), true, false), b"\x04"),
        (key(KeyCode::Char('z'), true, false), b"\x1a"),
        (key(KeyCode::Char('l'), true, false), b"\x0c"),
        (key(KeyCode::Tab, false, false), b"\t"),
        (key(KeyCode::F(1), false, false), b"\x1bOP"),
        (key(KeyCode::Up, false, false), b"\x1b[A"),
        (key(KeyCode::F(9), false, false), b"\x1b[20~"),
    ] {
        press(&mut f, key);
        assert_all_bytes(&f, bytes);
        for recorder in &f.recorders {
            recorder.0.lock().unwrap().clear();
        }
    }
}

#[test]
fn escape_and_the_broadcast_chord_stay_with_multiexec() {
    let mut f = fixture();
    assert_eq!(f.app.press(key(KeyCode::Escape, false, false)), None);
    assert!(!f.app.broadcast_is_on(), "Escape stops broadcast");
    let toggle = key(KeyCode::Char('b'), true, true);
    let action = f.app.press(toggle);
    assert_eq!(action, Some(Action::ToggleBroadcast));
    f.app.apply(action.unwrap());
    assert!(
        f.app.broadcast_is_on(),
        "the broadcast chord turns it on again"
    );
    assert_all_bytes(&f, b"");
}

/// The decision: the grid is **keyboard-reversible**. The first `Esc` stops the
/// broadcast and is *not* the mode's exit; the second `Esc` — broadcast already
/// off, no menu open — leaves the grid through the same `close_tiles` the
/// mouse's tile-exit and the *View* row call. The terminal idiom: `Esc` stops
/// the sending, `Esc` again leaves.
#[test]
fn the_second_escape_leaves_the_grid() {
    let mut f = fixture();
    assert!(f.app.multi_exec(), "the fixture is in MultiExec");
    assert_eq!(
        f.app.press(key(KeyCode::Escape, false, false)),
        None,
        "the first Esc stops the broadcast and is not the exit"
    );
    assert!(
        !f.app.broadcast_is_on(),
        "the first Esc stopped the broadcast"
    );
    assert!(f.app.multi_exec(), "and the grid is still showing");
    let action = f.app.press(key(KeyCode::Escape, false, false));
    assert_eq!(
        action,
        Some(Action::ExitMultiExec),
        "the second Esc is the mode's exit"
    );
    f.app.apply(action.unwrap());
    assert!(!f.app.multi_exec(), "MultiExec is gone");
    assert!(!f.app.in_tiles(), "and the grid closed");
}

/// `Ctrl+F10` is the **window's** while the grid shows, not the shell's. The old
/// behaviour wrote the chord to the shell and the bar stayed shut — that was the
/// trap. It now opens the menu bar so the *View → Multi-execution mode* row is
/// reachable without the mouse.
#[test]
fn the_menu_bar_chord_opens_the_bar_while_the_grid_shows() {
    let mut f = fixture();
    let action = f.app.press(key(KeyCode::F(10), true, false));
    assert_eq!(
        action,
        Some(Action::OpenMenuBar),
        "the chord is the menu bar's, not the shell's"
    );
    f.app.apply(action.unwrap());
    assert!(
        f.app.menu_bar_is_open(),
        "the menu bar opened over the grid"
    );
    assert_all_bytes(&f, b"");
}

#[test]
fn ctrl_shift_c_remains_a_window_copy_action_during_multi_exec() {
    let mut f = fixture_with_modes([false; 3], false);
    let grid = f
        .app
        .active_session()
        .expect("the source session exists")
        .terminal()
        .grid();
    let line = grid.first_line_id();
    let selection = emuterra_termcore::selection::Selection::of(
        grid,
        emuterra_termcore::selection::Point::new(line, 0),
        emuterra_termcore::selection::Point::new(line, 6),
        emuterra_termcore::selection::SelectionMode::Stream,
    );
    f.app.set_selection(0, selection);
    f.app.open_multi_exec();
    f.app = f
        .app
        .with_clipboard(Box::new(SharedClipboard(f.clipboard.clone())));
    let action = f.app.press(key(KeyCode::Char('c'), true, true));
    assert_eq!(action, Some(Action::Copy));
    f.app.apply(action.unwrap());
    assert_all_bytes(&f, b"");
    assert_eq!(f.clipboard.lock().unwrap().get_text().unwrap(), "copied");
}

#[test]
fn paste_text_is_broadcast_and_bracketed_per_pane() {
    let mut f = fixture_with_modes([true, false, true], true);
    f.app.paste_text("pasted".into());
    assert_eq!(
        *f.recorders[0].0.lock().unwrap(),
        b"\x1b[200~pasted\x1b[201~"
    );
    assert_eq!(*f.recorders[1].0.lock().unwrap(), b"pasted");
    assert_eq!(
        *f.recorders[2].0.lock().unwrap(),
        b"\x1b[200~pasted\x1b[201~"
    );
}

#[test]
fn configured_and_shift_insert_paste_shortcuts_broadcast() {
    for key in [
        key(KeyCode::Char('v'), true, true),
        key(KeyCode::Insert, false, true),
    ] {
        let mut f = fixture_with_clipboard();
        press(&mut f, key);
        assert_all_bytes(&f, b"pasted");
    }
}

#[test]
fn right_click_middle_click_and_context_paste_broadcast() {
    let mut right = fixture_with_clipboard();
    right
        .app
        .on_button(emuterra_ui::mouse::Button::Right, (500.0, 300.0));
    assert_all_bytes(&right, b"pasted");

    let mut middle = fixture_with_clipboard();
    middle.app.refresh_hits((1400, 900));
    let terminal = middle.app.hit_map().terminal.band;
    let at = (terminal.x + terminal.w / 2.0, terminal.y + terminal.h / 2.0);
    middle.app.on_pointer_moved(at.0, at.1);
    middle.app.on_button(emuterra_ui::mouse::Button::Middle, at);
    middle.app.on_pointer_moved(at.0, at.1);
    assert!(middle.app.on_middle_released());
    assert_all_bytes(&middle, b"pasted");

    let mut menu = fixture_with_clipboard();
    menu.app
        .run_context_action(emuterra_ui::context_menu::ContextAction::Paste);
    assert_all_bytes(&menu, b"pasted");
}

#[test]
fn middle_click_pastes_only_when_press_and_release_are_on_terminal_grid() {
    use emuterra_ui::mouse::Button;

    let mut tab_click = fixture_with_tab_and_clipboard();
    let tab = hit_center(&tab_click.app, emuterra_ui::chrome::Hit::Tab(0));
    tab_click.app.on_pointer_moved(tab.0, tab.1);
    tab_click.app.on_button(Button::Middle, tab);
    tab_click.app.on_pointer_moved(tab.0, tab.1);
    assert!(
        tab_click.app.on_middle_released(),
        "middle release closes the tab"
    );
    assert_all_bytes(&tab_click, b"");

    let mut tab_to_grid = fixture_with_tab_and_clipboard();
    let tab = hit_center(&tab_to_grid.app, emuterra_ui::chrome::Hit::Tab(0));
    let grid = hit_center(&tab_to_grid.app, emuterra_ui::chrome::Hit::Terminal);
    tab_to_grid.app.on_pointer_moved(tab.0, tab.1);
    tab_to_grid.app.on_button(Button::Middle, tab);
    tab_to_grid.app.on_pointer_moved(grid.0, grid.1);
    assert!(
        !tab_to_grid.app.on_middle_released(),
        "tab-to-grid does not paste"
    );
    assert_all_bytes(&tab_to_grid, b"");

    let mut grid_to_tab = fixture_with_tab_and_clipboard();
    let tab = hit_center(&grid_to_tab.app, emuterra_ui::chrome::Hit::Tab(0));
    let grid = hit_center(&grid_to_tab.app, emuterra_ui::chrome::Hit::Terminal);
    grid_to_tab.app.on_pointer_moved(grid.0, grid.1);
    grid_to_tab.app.on_button(Button::Middle, grid);
    grid_to_tab.app.on_pointer_moved(tab.0, tab.1);
    assert!(
        grid_to_tab.app.on_middle_released(),
        "release over tab closes it"
    );
    assert_all_bytes(&grid_to_tab, b"");

    let mut grid_click = fixture_with_clipboard_without_multi_exec();
    grid_click.app.refresh_hits((1400, 900));
    let grid = hit_center(&grid_click.app, emuterra_ui::chrome::Hit::Terminal);
    grid_click.app.on_pointer_moved(grid.0, grid.1);
    grid_click.app.on_button(Button::Middle, grid);
    assert_all_bytes(&grid_click, b"");
    grid_click.app.on_pointer_moved(grid.0, grid.1);
    assert!(
        grid_click.app.on_middle_released(),
        "grid-to-grid pastes on release"
    );
    let active = grid_click.app.active_pane_index().expect("an active pane");
    assert_eq!(*grid_click.recorders[active].0.lock().unwrap(), b"pasted");

    let mut left_window = fixture_with_clipboard_without_multi_exec();
    left_window.app.refresh_hits((1400, 900));
    let grid = hit_center(&left_window.app, emuterra_ui::chrome::Hit::Terminal);
    left_window.app.on_pointer_moved(grid.0, grid.1);
    left_window.app.on_button(Button::Middle, grid);
    left_window.app.cursor = None;
    assert!(
        !left_window.app.on_middle_released(),
        "a release after leaving the window is not a grid paste"
    );
    assert_all_bytes(&left_window, b"");
}

#[test]
fn risky_paste_opens_one_confirmation_and_sends_to_all_afterward() {
    let text = "x".repeat(2048);
    let mut f = fixture_with_clipboard_text(&text);
    let mut config = emuterra_ui::paste_dialog::PasteConfig::default_for_tests();
    config.warning_kb = 1;
    f.app = f.app.with_paste_config(config);

    press(&mut f, key(KeyCode::Char('v'), true, true));
    assert!(
        f.app.paste_dialog_is_open(),
        "the broadcast paste needs one confirmation"
    );
    assert_all_bytes(&f, b"");
    f.app.paste_dialog_button(emuterra_ui::paste_dialog::PASTE);
    assert_all_bytes(&f, text.as_bytes());
}

/// **Every MultiExec door opens the grid**, over four **SSH** tabs and the Home
/// tab.
///
/// Without this the button could leave the ordinary view behind: the tab bar was
/// still there, one terminal was drawn, and the bar said *BROADCAST: 4 tabs* and
/// *multi-execution mode: 4 tabs*. The model had entered the mode, so the window
/// was the half that did not follow.
///
/// The doors are the ones a person can use: the **toolbar button** (through the
/// window's own hit map, so the click is the click), the **View menu row**, and
/// the **public function** the first two call.
#[test]
fn every_multi_exec_door_opens_the_grid_over_four_ssh_tabs() {
    // ---- the toolbar button, through the window's own hit map -----------------
    let (mut app, recorders) = ssh_fixture();
    app.refresh_hits(OWNER_WINDOW);
    let map = app.hit_map();
    let button = map
        .toolbar
        .iter()
        .find(|spot| {
            matches!(
                spot.hit,
                emuterra_ui::chrome::Hit::ToolbarButton(index)
                    if emuterra_ui::chrome::toolbar_key(index) == Some("toolbar.multi-exec")
            )
        })
        .expect("the toolbar has a MultiExec button");
    let at = (
        button.band.x + button.band.w * 0.5,
        button.band.y + button.band.h * 0.5,
    );
    assert_eq!(
        app.window_click(at),
        emuterra_ui::chrome::Hit::ToolbarButton(
            emuterra_ui::chrome::TOOLBAR_ITEMS
                .iter()
                .position(|key| *key == "toolbar.multi-exec")
                .expect("the MultiExec button's key")
        ),
        "the click landed on another target"
    );
    assert!(
        app.in_tiles(),
        "the toolbar's MultiExec button left the ordinary view (note: {:?})",
        app.note()
    );
    assert_eq!(
        app.tile_layout(),
        Some(emuterra_ui::tile_view::TileLayout::Quad),
        "four tabs are a 2x2 grid"
    );
    assert_eq!(
        app.visible_panes(OWNER_WINDOW).len(),
        4,
        "every SSH session is a live tile"
    );
    // The **painted frame** carries the grid: the tile bar's sentence and the
    // four tile headers.
    let chrome = app.paint_frame(OWNER_WINDOW);
    let labels: Vec<&str> = chrome
        .labels
        .iter()
        .map(|label| label.text.as_str())
        .collect();
    let bar =
        emuterra_ui::tile_view::bar_text(emuterra_ui::tile_view::TileLayout::Quad, 0, 1, true);
    assert!(
        labels.contains(&bar.as_str()),
        "the tile bar is not drawn: {labels:?}"
    );
    // The **tab strip** is gone and the **grid** is there: the map is the
    // window's own geometry, so it says what is on the screen.
    let map = app.hit_map();
    assert!(
        map.tabs.is_empty(),
        "the tab strip is still a target over the grid"
    );
    assert_eq!(map.tiles.len(), 4, "the four tiles are not on the screen");
    // The window's **own clip** for the tiled frame must keep the whole grid's
    // damage: the renderer draws nothing else, and a frame that draws nothing
    // leaves the ordinary view on the screen.
    let clip = app.full_frame_clip(OWNER_WINDOW);
    let clamped = clip.clamped_to_surface(OWNER_WINDOW.0, OWNER_WINDOW.1);
    assert!(
        matches!(clamped.cells, emuterra_termcore::DamageRegion::Full),
        "the tiled frame's clip lost its damage: {:?}",
        clamped.cells
    );
    assert!(
        matches!(
            app.frame_damage_for(OWNER_WINDOW),
            emuterra_termcore::DamageRegion::Full
        ),
        "the tiled frame's damage must be the whole grid"
    );
    // A keystroke reaches **all four** tiles.
    app.apply(Action::Write(b"echo GRID\r".to_vec()));
    for (index, recorder) in recorders.iter().enumerate() {
        assert_eq!(
            *recorder.0.lock().unwrap(),
            b"echo GRID\r",
            "tile {index} received nothing"
        );
    }

    // ---- the View menu's *Multi-execution mode* row ---------------------------
    let (mut app, _) = ssh_fixture();
    app.run_chrome_action(emuterra_ui::chrome::ChromeSource::Menu, "View");
    app.refresh_hits(OWNER_WINDOW);
    let rows = app.open_menu_rows();
    let row = rows
        .iter()
        .position(|row| {
            matches!(
                row.action,
                emuterra_ui::chrome::ChromeAction::ToggleMultiExec
            )
        })
        .expect("the View menu has a Multi-execution mode row");
    let map = app.hit_map();
    let spot = map
        .menu_rows
        .iter()
        .find(|spot| spot.hit == emuterra_ui::chrome::Hit::MenuRow(row))
        .expect("the row is in the hit map");
    let at = (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    );
    assert!(
        app.menu_click(at),
        "the click was consumed by the menu (note: {:?})",
        app.note()
    );
    assert!(
        app.in_tiles(),
        "the View menu's Multi-execution mode row left the ordinary view (note: {:?})",
        app.note()
    );
    assert_eq!(
        app.tile_layout(),
        Some(emuterra_ui::tile_view::TileLayout::Quad),
        "four tabs are a 2x2 grid"
    );

    // ---- the public function the two doors call ------------------------------
    let (mut app, _) = ssh_fixture();
    assert!(app.toggle_multi_exec());
    assert!(app.in_tiles(), "the mode did not open the grid");
    assert_eq!(
        app.tile_layout(),
        Some(emuterra_ui::tile_view::TileLayout::Quad),
        "four tabs are a 2x2 grid"
    );
    assert_eq!(app.visible_panes(OWNER_WINDOW).len(), 4);
}

/// An **ordinary** frame is a **full** frame.
///
/// The renderer clears the surface and draws the cells its damage names, so a
/// frame that named only the changed rows would wipe everything around them.
/// The window's **partial** frame is the caret's — the one that carries a
/// pixel scissor and loads the surface instead of clearing it — and every
/// other frame is a whole one.
#[test]
fn an_ordinary_frame_is_a_full_frame() {
    let (mut app, _) = ssh_fixture();
    assert!(
        matches!(
            app.frame_damage_for(OWNER_WINDOW),
            emuterra_termcore::DamageRegion::Full
        ),
        "an ordinary frame must redraw the whole grid"
    );
}

/// Every session a paste reaches must have asked for bracketed paste, or each
/// line of it could run as it arrives.
#[test]
fn a_multiline_paste_asks_when_any_target_is_not_bracketed() {
    let mut fixture = fixture_with_modes([true, false, true], true);
    assert!(fixture.app.focus_pane(0));

    fixture.app.paste_text("one\ntwo".to_string());

    assert!(
        fixture.app.paste_dialog_is_open(),
        "the paste was not asked about"
    );
    for recorder in &fixture.recorders {
        assert!(recorder.0.lock().unwrap().is_empty());
    }
}

#[test]
fn a_multiline_paste_into_bracketed_targets_only_does_not_ask() {
    let mut fixture = fixture_with_modes([true; 3], true);

    fixture.app.paste_text("one\ntwo".to_string());

    assert!(!fixture.app.paste_dialog_is_open());
    for recorder in &fixture.recorders {
        assert!(!recorder.0.lock().unwrap().is_empty());
    }
}

#[test]
fn a_multiline_paste_asks_when_bracketing_is_switched_off() {
    let mut fixture = fixture_with_modes([true; 3], false);
    let mut config = emuterra_ui::paste_dialog::PasteConfig::from_settings(&Settings::default());
    config.bracketed = false;
    fixture.app = fixture.app.with_paste_config(config);

    fixture.app.paste_text("one\ntwo".to_string());

    assert!(
        fixture.app.paste_dialog_is_open(),
        "the paste was not asked about"
    );
}
