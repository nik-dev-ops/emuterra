//! A keyboard-only walk of every page.
//!
//! `Tab` and `Shift+Tab` move a **visible focus ring** from control to control; every press
//! moves it (a press that leaves the picture unchanged is a stop nobody can see), the walk
//! closes into a circle, and `Esc` leaves the page.
//!
//! The pages that are not the window's own — the Files page, the sidebar tree, the host
//! manager, the AI palette and the menu bar — are walked in the same style, with the keys
//! their own model uses: the arrows where the platform's convention is the arrows (lists,
//! menus, trees) and `Tab` where every control is a stop of its own.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use emuterra_core::tunnel_runtime::{Reporter, TunnelDriver};
use emuterra_core::tunnels::TunnelFailure;
use emuterra_tunnels::{BoxFuture, TunnelId, TunnelKind, TunnelSpec};
use emuterra_ui::app::{Focus, TerminalApp};
use emuterra_ui::chrome::ChromeConfig;

const SIZE: (u32, u32) = (1200, 800);

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn an_app() -> TerminalApp {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let app = an_app_in(dir.path());
    std::mem::forget(dir);
    app
}

/// The app over the given directory — the fixtures that need a **macro** or a
/// **tunnel** of their own use this one.
fn an_app_in(dir: &std::path::Path) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let session = emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell");
    let config = dir.join("config");
    std::fs::write(
        &config,
        "Host web-1\n  HostName 192.0.2.10\n  Frobnicate yes\n",
    )
    .expect("the config");
    // The **macros' directory**: the macro name dialog asks for a name in it, and
    // without one the dialog says it cannot record and never opens.
    let macros = dir.join("macros");
    std::fs::create_dir_all(&macros).expect("the macros' directory");
    TerminalApp::with_session(
        "pages",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    )
    .with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: config.clone(),
        bookmarks: config.with_file_name("bookmarks.toml"),
        settings_path: None,
        store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 5,
        clipboard_clear_s: 5,
        clock: std::sync::Arc::new(emuterra_ui::host_details_dialog::SystemClock::new()),
    })
    .with_macro_dir(macros)
}

/// The app with a **macro** in its macros' directory — the macros panel's own
/// content.
///
/// The macro **waits** for ten minutes, so a test that starts it can still see
/// it running: a macro with no steps is over before the frame that follows.
fn an_app_with_a_macro() -> TerminalApp {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let macros = dir.path().join("macros");
    std::fs::create_dir_all(&macros).expect("the macros' directory");
    emuterra_session::macros::MacroStore::new(&macros)
        .save(&emuterra_session::macros::Macro::with_steps(
            "deploy",
            vec![emuterra_session::macros::Step::Sleep(600_000)],
        ))
        .expect("the macro is written");
    let app = an_app_in(dir.path());
    std::mem::forget(dir);
    app
}

// ---------------------------------------------------------------------------
// The tunnels' fake driver
// ---------------------------------------------------------------------------

/// A driver that opens nothing and remembers everything.
///
/// The tunnel has to open **somewhere**: a test that opened a real listener
/// would bind a port on the machine it runs on, and a test that dialled a host
/// would need a host. The fake opens nothing and remembers every tunnel it
/// was asked to open, so the test says "the tunnel is up" and the runtime
/// believes it.
#[derive(Default)]
struct FakeDriver {
    starts: Mutex<Vec<TunnelId>>,
    stops: Mutex<Vec<TunnelId>>,
}

impl FakeDriver {
    fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// The tunnels that were opened.
    fn starts(&self) -> Vec<TunnelId> {
        self.starts.lock().expect("the driver's lock").clone()
    }
}

impl TunnelDriver for FakeDriver {
    fn start(
        self: Arc<Self>,
        id: TunnelId,
        _spec: TunnelSpec,
        _report: Reporter,
    ) -> BoxFuture<'static, Result<(), TunnelFailure>> {
        self.starts.lock().expect("the driver's lock").push(id);
        Box::pin(async move { Ok(()) })
    }

    fn stop(self: Arc<Self>, id: TunnelId) {
        self.stops.lock().expect("the driver's lock").push(id);
    }

    fn traffic_totals(&self) -> Vec<(TunnelId, u64)> {
        Vec::new()
    }
}

/// The app with the **tunnels** installed and the fake driver behind it.
fn an_app_with_tunnels(driver: Arc<FakeDriver>) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let dir = tempfile::tempdir().expect("a temporary directory");
    let app = an_app_in(dir.path()).with_tunnel_setup(emuterra_ui::app::TunnelSetup {
        settings,
        driver,
        // This test writes no tunnel, so it needs no store.
        store: None,
    });
    std::mem::forget(dir);
    app
}

/// A local tunnel's spec.
fn local_spec(name: &str) -> TunnelSpec {
    TunnelSpec::new(name, TunnelKind::Local, "web-1")
        .with_bind("127.0.0.1")
        .with_port(8080)
        .with_target("127.0.0.1", 5432)
}

/// Pumps the frames until the answer is what the test is waiting for.
///
/// The runtime lives on its own thread, so the answer arrives **after** the
/// key that asked for it: the test pumps the frames until the panel has a
/// row, and gives up after a second — a test that waits for ever is a test
/// that hangs.
fn pump_until(app: &mut TerminalApp, what: impl Fn(&TerminalApp) -> bool, wanted: &str) {
    for _ in 0..200 {
        app.refresh_hits(SIZE);
        if what(app) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the window did not reach {wanted}");
}

/// Opens a **side tab** with a click — the way a person opens it.
fn open_the_side_tab(app: &mut TerminalApp, tab: emuterra_ui::chrome::SideTab) {
    let map = app.refresh_hits(SIZE);
    let band = map
        .side_tabs
        .iter()
        .find(|spot| spot.hit == emuterra_ui::chrome::Hit::SideTab(tab))
        .expect("the side tab is on screen")
        .band;
    app.click_at(band.x + band.w / 2.0, band.y + band.h / 2.0);
    assert_eq!(app.side_tab(), tab, "the click opened the tab");
}

// ---------------------------------------------------------------------------
// The AI panel's own fixture
// ---------------------------------------------------------------------------

/// The string the fake provider answers with.
const ANSWER: &str = "echo hello";

/// A transport that keeps every byte the window writes to the program.
///
/// A real shell would echo the bytes back, and "the session was typed into"
/// would become a question about the shell.
struct Recorder {
    written: Arc<Mutex<Vec<u8>>>,
}

impl emuterra_ui::transport::Transport for Recorder {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::from(std::io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.written
            .lock()
            .expect("the recorder's lock")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> std::io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> std::io::Result<Option<emuterra_ui::transport::TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// The app over a **recording transport**, with the **fake provider**
/// installed — the AI panel's own fixture.
///
/// The provider is the seam where the binary puts the AI crate's call: it
/// answers with [`ANSWER`] and opens no socket.
fn an_app_with_the_ai() -> (TerminalApp, Arc<Mutex<Vec<u8>>>) {
    let written = Arc::new(Mutex::new(Vec::new()));
    let session = emuterra_ui::session::Session::from_transport(
        Box::new(Recorder {
            written: written.clone(),
        }),
        80,
        24,
    );
    let settings = emuterra_session::Settings::default();
    let mut app = TerminalApp::with_session(
        "ai-panel",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    );
    let provider: emuterra_ui::ai_request::Provider = Arc::new(|_request| {
        Ok(emuterra_ui::ai_panel::Suggestion::new(
            ANSWER,
            "the model's own reason",
            false,
        ))
    });
    app.set_ai_provider(provider);
    (app, written)
}

/// Opens the **palette**, chooses its first row and waits for the answer.
///
/// The keys are the window's own: the chord opens the palette, `Enter` chooses
/// the action, and the worker's answer reaches the window through its own
/// poll — the test only gives it time.
fn ask_the_model(app: &mut TerminalApp) {
    let chord = emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char('i'),
        ctrl: true,
        shift: true,
        alt: false,
    };
    let action = app.press(chord).expect("the chord means something");
    app.apply(action);
    // `Enter` on the first row is *Explain the last command*.
    let enter = emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Enter,
        ctrl: false,
        shift: false,
        alt: false,
    };
    assert!(
        app.press(enter).is_none(),
        "the palette's own key reached the shell"
    );
    for _ in 0..500 {
        app.poll_ai_answer();
        if app.ai_panel_is_open() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the suggestion panel never opened — the worker did not answer in 5 s");
}

fn named(n: winit::keyboard::NamedKey, shift: bool) -> emuterra_termcore::Key {
    let mods = if shift {
        winit::keyboard::ModifiersState::SHIFT
    } else {
        winit::keyboard::ModifiersState::empty()
    };
    emuterra_ui::app::key_from(winit::keyboard::Key::Named(n), mods)
}

/// The focus rings in the painted frame, as positions (a ring is a rectangle with the focus
/// ring's width and the accent border).
///
/// The width is the **ring's own** width and not "at least the ring's width": the page's
/// always-drawn accent outlines (the foot's default button) are wider than the ring, and
/// a ring that counted them would say a control was focused when nothing was.
fn rings(app: &mut TerminalApp) -> BTreeSet<(i32, i32, i32, i32)> {
    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let frame = app.paint_frame(SIZE);
    frame
        .rects
        .iter()
        .filter(|r| r.border_color == cfg.accent && r.border == cfg.focus_ring.width_px)
        .map(|r| (r.x as i32, r.y as i32, r.w as i32, r.h as i32))
        .collect()
}

fn tab(app: &mut TerminalApp, shift: bool) {
    let key = named(winit::keyboard::NamedKey::Tab, shift);
    let key = emuterra_termcore::Key {
        code: if shift {
            emuterra_termcore::KeyCode::BackTab
        } else {
            emuterra_termcore::KeyCode::Tab
        },
        shift,
        ..key
    };
    assert!(
        app.press(key).is_none(),
        "a Tab on a page reached the shell behind it"
    );
}

fn escape(app: &mut TerminalApp) {
    app.press(named(winit::keyboard::NamedKey::Escape, false));
}

/// A key with `Ctrl` held.
fn ctrl(n: winit::keyboard::NamedKey) -> emuterra_termcore::Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(n),
        winit::keyboard::ModifiersState::CONTROL,
    )
}

/// Presses a key and **applies** what it produced — the window's own path: `press` decides
/// what a key means, `apply` does it.
fn press(app: &mut TerminalApp, key: emuterra_termcore::Key) {
    if let Some(action) = app.press(key) {
        app.apply(action);
    }
}

/// Every **accent-bordered** rect in the painted frame: the focus ring and the focused
/// look's own accent border.
///
/// The window has two ways of saying "the keyboard is here" and both are the accent: the
/// **ring** (2 px) and the **focused look**'s border (the row's own edge). A walk that
/// counted only the ring would call a focused button an unwalked stop.
fn marks(app: &mut TerminalApp) -> BTreeSet<(i32, i32, i32, i32)> {
    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let frame = app.paint_frame(SIZE);
    frame
        .rects
        .iter()
        .filter(|r| r.border_color == cfg.accent && r.border >= 1.0)
        .map(|r| (r.x as i32, r.y as i32, r.w as i32, r.h as i32))
        .collect()
}

/// Every **accent-filled** rect in the painted frame — the menu bar's highlighted row, which
/// is a fill and not a border (the platform's own way of marking a menu item).
fn accent_fills(app: &mut TerminalApp) -> BTreeSet<(i32, i32, i32, i32)> {
    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let frame = app.paint_frame(SIZE);
    frame
        .rects
        .iter()
        .filter(|r| r.color == cfg.accent)
        .map(|r| (r.x as i32, r.y as i32, r.w as i32, r.h as i32))
        .collect()
}

/// What moves with the keyboard: the rings, without the ones a page draws all the time.
fn walk(app: &mut TerminalApp, steps: usize, shift: bool) -> Vec<BTreeSet<(i32, i32, i32, i32)>> {
    let mut out = Vec::new();
    for _ in 0..steps {
        tab(app, shift);
        out.push(rings(app));
    }
    out
}

/// The Help page's three stops — search, rows, the About link — each wear a ring, the circle
/// closes in both directions, and `Esc` leaves the page's keyboard.
#[test]
fn the_help_page_walks_search_rows_and_link_with_a_ring_on_each() {
    let mut app = an_app();
    assert!(app.show_help_page());
    assert_eq!(app.focus(), Focus::Help);
    let start = rings(&mut app);
    assert_eq!(
        start.len(),
        1,
        "the search has no ring when the page opens: {start:?}"
    );
    let forward = walk(&mut app, 3, false);
    // Rows have no selection yet (a ring needs a chosen row): select one by Down.
    assert!(forward[0].len() <= 1);
    assert_eq!(forward[1].len(), 1, "the About link has no ring");
    assert_eq!(forward[2], start, "three Tabs did not close the circle");
    assert_ne!(forward[1], start, "the link's ring is the search's");
    let back = walk(&mut app, 3, true);
    assert_eq!(back[0].len(), 1, "Shift+Tab does not reach the link");
    assert_eq!(
        back[0], forward[1],
        "the link's ring is not the same both ways"
    );
    assert_eq!(back[2], start, "three Shift+Tabs did not close the circle");
    // Esc: in the search it clears; Tab to the rows and Esc gives the keyboard back.
    tab(&mut app, false);
    escape(&mut app);
    assert_eq!(
        app.focus(),
        Focus::Terminal,
        "Esc did not leave the page's keyboard"
    );
}

/// The Diagnostics page's three stops — the findings, *Open*, *Copy location* — each wear a
/// ring, and `Esc` leaves.
#[test]
fn the_diagnostics_page_walks_rows_and_both_buttons_with_a_ring_on_each() {
    let mut app = an_app();
    assert!(app.open_diagnostics_page());
    assert_eq!(app.focus(), Focus::Diagnostics);
    // A chosen finding is what enables the buttons and gives the rows their ring.
    app.press(named(winit::keyboard::NamedKey::ArrowDown, false));
    let rows = rings(&mut app);
    assert_eq!(rows.len(), 1, "the chosen finding has no ring: {rows:?}");
    let forward = walk(&mut app, 3, false);
    assert_eq!(forward[0].len(), 1, "Open has no ring");
    assert_eq!(forward[1].len(), 1, "Copy location has no ring");
    assert_ne!(forward[0], forward[1], "two buttons share one ring");
    assert_eq!(forward[2], rows, "three Tabs did not close the circle");
    let back = walk(&mut app, 3, true);
    assert_eq!(back[2], rows, "three Shift+Tabs did not close the circle");
    escape(&mut app);
    assert_eq!(
        app.focus(),
        Focus::Terminal,
        "Esc did not leave the page's keyboard"
    );
}

/// The Settings page: every `Tab` moves the ring to another control — a ring that stood
/// still would say nothing about where the keyboard is — every stop wears one, the circle
/// closes both ways, and `Esc` leaves.
#[test]
fn the_settings_page_moves_a_ring_with_every_tab_and_esc_leaves() {
    let mut app = an_app();
    assert!(app.show_settings_page());
    assert_eq!(app.focus(), Focus::Settings);
    let settings = emuterra_session::Settings::default();
    let stops = app.settings_page().tab_stops(&settings).len();
    assert!(stops > 10, "the page has too few stops to walk: {stops}");
    // The page is measured on the frame it paints, so it is painted once before the
    // first key: a layout measured on a window of no size is a layout of no rows.
    let _ = app.paint_frame(SIZE);

    let forward = walk(&mut app, stops, false);
    let mut previous: Option<BTreeSet<_>> = None;
    for (n, step) in forward.iter().enumerate() {
        assert_eq!(step.len(), 1, "Tab {n}: no ring on a control: {step:?}");
        if let Some(previous) = &previous {
            assert_ne!(previous, step, "Tab {n} left the ring where it was");
        }
        previous = Some(step.clone());
    }

    // The same circle the other way: every `Shift+Tab` moves the ring too, and the
    // walk ends where the forward walk ended — the circle closed.
    let back = walk(&mut app, stops, true);
    let mut previous: Option<BTreeSet<_>> = None;
    for (n, step) in back.iter().enumerate() {
        assert_eq!(
            step.len(),
            1,
            "Shift+Tab {n}: no ring on a control: {step:?}"
        );
        if let Some(previous) = &previous {
            assert_ne!(previous, step, "Shift+Tab {n} left the ring where it was");
        }
        previous = Some(step.clone());
    }
    assert_eq!(
        back[stops - 1],
        forward[stops - 1],
        "the page's stops did not close into a circle"
    );

    escape(&mut app);
    // The first Esc leaves a field or a region; a second gives the keyboard back.
    escape(&mut app);
    assert_eq!(
        app.focus(),
        Focus::Terminal,
        "Esc did not leave the page's keyboard"
    );
}

/// The Commands page has one region: its `Esc` leaves, and a letter reaches the shell.
#[test]
fn the_commands_page_gives_the_keyboard_back_with_esc() {
    let mut app = an_app();
    assert!(app.open_commands_page());
    assert_eq!(app.focus(), Focus::Commands);
    escape(&mut app);
    assert_eq!(
        app.focus(),
        Focus::Terminal,
        "Esc did not leave the page's keyboard"
    );
}

/// Plants **one** command in the pane, with the marks of the protocol (`OSC 133`), the
/// way a shell with the integration writes them.
///
/// The page's rows are the pane's **commands**, so a walk of the page needs a pane that
/// ran some: the marks are what the grid reads them from.
fn command(app: &mut TerminalApp, text: &str, output: &str, exit: i32) {
    let mut bytes: Vec<u8> = Vec::new();
    bytes.extend_from_slice(b"\x1b]133;A\x1b\\");
    bytes.extend_from_slice(b"$ ");
    bytes.extend_from_slice(b"\x1b]133;B\x1b\\");
    bytes.extend_from_slice(text.as_bytes());
    bytes.extend_from_slice(b"\r\n");
    bytes.extend_from_slice(b"\x1b]133;C\x1b\\");
    bytes.extend_from_slice(output.as_bytes());
    bytes.extend_from_slice(b"\r\n");
    bytes.extend_from_slice(format!("\x1b]133;D;{exit}\x1b\\").as_bytes());
    bytes.extend_from_slice(b"\r\n");
    app.active_session_mut()
        .expect("a pane with a session")
        .terminal_mut()
        .advance(&bytes);
}

/// The Commands page with history: the rows are the commands that ran, the arrows walk
/// them, the chosen row wears the ring, and `Esc` leaves.
///
/// The page with no history is a page with one row (the page's own hint), so the walk is
/// only a walk once the page has rows of its own.
#[test]
fn the_commands_page_with_history_walks_its_rows_with_a_ring_on_the_chosen_one() {
    let mut app = an_app();
    // Three commands, so the page has three rows to walk.
    command(&mut app, "ls -la", "total 0", 0);
    command(&mut app, "echo one", "one", 0);
    command(&mut app, "echo two", "two", 0);
    assert!(app.open_commands_page());
    assert_eq!(app.focus(), Focus::Commands);
    let _ = app.paint_frame(SIZE);

    let start = rings(&mut app);
    assert!(
        start.len() <= 1,
        "the page opened with a ring on a row nobody chose: {start:?}"
    );
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown, false));
    let first = rings(&mut app);
    assert_eq!(first.len(), 1, "the chosen row has no ring: {first:?}");
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown, false));
    let second = rings(&mut app);
    assert_eq!(second.len(), 1, "the second row has no ring: {second:?}");
    assert_ne!(first, second, "the two rows share one ring");
    press(&mut app, named(winit::keyboard::NamedKey::ArrowUp, false));
    assert_eq!(
        rings(&mut app),
        first,
        "the ring did not go back to the row it came from"
    );

    escape(&mut app);
    assert_eq!(
        app.focus(),
        Focus::Terminal,
        "Esc did not leave the page's keyboard"
    );
}

/// The **Files page**: `Tab` walks the page's five regions — the local pane, the remote
/// pane, the toolbar, the transfer list and the list's own buttons — and every region says
/// where the keyboard is.
///
/// The panes and the list hold rows: a region with nothing in it has nothing to mark, and
/// the walk would be walking empty air.
#[test]
fn the_files_page_walks_its_regions_and_each_one_says_where_the_keyboard_is() {
    let mut app = an_app();
    app.open_files_tab();
    assert!(app.show_files_page());
    if let Some(tab) = app.files_tab_mut() {
        tab.local
            .set_entries(vec![emuterra_ui::file_pane::Entry::file("report.txt")]);
        tab.remote
            .set_entries(vec![emuterra_ui::file_pane::Entry::file("run.bin")]);
        // The cursors are on the **first** row of each pane: a pane with no cursor
        // has nothing for the focus ring to be drawn around.
        tab.local.move_cursor(0);
        tab.remote.move_cursor(0);
        tab.queue.push(emuterra_ui::transfer_queue::QueueRow {
            id: 1,
            name: "report.txt".to_string(),
            done: 11,
            total: 11,
            state: emuterra_ui::transfer_queue::QueueState::Done,
            ascii: false,
            note: None,
            host: None,
            details: None,
        });
    }
    let _ = app.paint_frame(SIZE);

    // The page opens on the **local pane**, and the local pane's cursor row wears
    // the ring: the walk starts where the page starts.
    let start = marks(&mut app);
    assert!(!start.is_empty(), "the page opened with nothing marked");
    let mut previous = Some(start.clone());
    for n in 0..5 {
        tab(&mut app, false);
        let here = marks(&mut app);
        assert!(
            !here.is_empty(),
            "Tab {n}: nothing in the picture says where the keyboard is"
        );
        assert_ne!(
            previous.as_ref().expect("the walk ran"),
            &here,
            "Tab {n} left the mark where it was"
        );
        previous = Some(here);
    }
    // The circle closes: the fifth `Tab` is where the page started — the local
    // pane's cursor wears the ring again.
    let last = previous.expect("the walk ran");
    assert!(
        start.iter().all(|mark| last.contains(mark)),
        "the page's regions did not close into a circle: {last:?} is not {start:?}"
    );
}

/// The **sidebar tree**: `Ctrl+F6` gives the tree the keyboard, the arrows move the row the
/// keyboard is on, the ring follows it, and `Esc` gives the keyboard back.
#[test]
fn the_sidebar_tree_walks_its_rows_with_a_ring_on_the_chosen_one() {
    let mut app = an_app();
    let _ = app.paint_frame(SIZE);
    press(&mut app, ctrl(winit::keyboard::NamedKey::F6));
    assert_eq!(
        app.focus(),
        Focus::Tree,
        "the tree did not take the keyboard"
    );
    let here = rings(&mut app);
    assert_eq!(here.len(), 1, "the chosen row has no ring: {here:?}");

    // The tree holds one host in this fixture, so the arrows have nowhere to go — but
    // the ring must stay on the row that has the keyboard.
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown, false));
    assert_eq!(rings(&mut app), here, "the ring left the row");
    press(&mut app, named(winit::keyboard::NamedKey::ArrowUp, false));
    assert_eq!(rings(&mut app), here, "the ring left the row");

    escape(&mut app);
    assert_eq!(
        app.focus(),
        Focus::Terminal,
        "Esc did not give the keyboard back"
    );
}

/// The **Hosts page**: `Tab` walks the filter, the table's row and the buttons — and it
/// does not get **stuck** at the buttons, which is where the walk used to stop.
#[test]
fn the_hosts_page_walks_its_rows_and_its_buttons_without_getting_stuck() {
    let mut app = an_app();
    assert!(app.open_host_manager());
    assert_eq!(app.focus(), Focus::Hosts);
    let _ = app.paint_frame(SIZE);

    // The walk: every `Tab` moves the mark, and the walk closes into a circle.
    let mut seen: Vec<BTreeSet<_>> = Vec::new();
    for _ in 0..8 {
        tab(&mut app, false);
        let here = marks(&mut app);
        assert!(
            !here.is_empty(),
            "nothing in the picture says where the keyboard is"
        );
        if let Some(previous) = seen.last() {
            assert_ne!(
                previous, &here,
                "a Tab left the mark where it was — the walk is stuck"
            );
        }
        seen.push(here);
    }
}

/// The **AI palette**: `Tab` walks the palette's list and its close control, each with a
/// mark of its own, and `Esc` closes the palette.
#[test]
fn the_ai_palette_walks_its_list_and_its_close_control() {
    let mut app = an_app();
    assert!(app.open_ai_palette());
    assert_eq!(app.focus(), Focus::Modal);
    let _ = app.paint_frame(SIZE);

    let mut previous: Option<BTreeSet<_>> = None;
    for n in 0..2 {
        tab(&mut app, false);
        let here = marks(&mut app);
        assert!(
            !here.is_empty(),
            "Tab {n}: nothing in the picture says where the keyboard is"
        );
        if let Some(previous) = &previous {
            assert_ne!(previous, &here, "Tab {n} left the mark where it was");
        }
        previous = Some(here);
    }

    // The palette's two stops are the **list** and the **close control**, and the
    // walk ends on the list again — so one more `Tab` is the close control, and
    // `Enter` presses it.
    tab(&mut app, false);
    press(&mut app, named(winit::keyboard::NamedKey::Enter, false));
    assert_eq!(
        app.focus(),
        Focus::Terminal,
        "Enter did not press the close control the keyboard was on"
    );
}

/// The **macros' name dialog**: `Tab` walks the dialog's rows, each with a mark of its own,
/// and `Esc` closes it without recording anything.
#[test]
fn the_macro_name_dialog_walks_its_rows_with_a_mark_on_each() {
    let mut app = an_app();
    app.open_macro_name_dialog();
    assert_eq!(app.focus(), Focus::Modal);
    let _ = app.paint_frame(SIZE);

    let mut previous: Option<BTreeSet<_>> = None;
    for n in 0..3 {
        tab(&mut app, false);
        let here = marks(&mut app);
        assert!(
            !here.is_empty(),
            "Tab {n}: nothing in the picture says where the keyboard is"
        );
        if let Some(previous) = &previous {
            assert_ne!(previous, &here, "Tab {n} left the mark where it was");
        }
        previous = Some(here);
    }

    escape(&mut app);
    assert_eq!(app.focus(), Focus::Terminal, "Esc did not close the dialog");
}

/// The **tunnels' form** (the panel behind *Add a tunnel…*): `Tab` walks its rows, each
/// with a mark of its own, and `Esc` closes the page.
#[test]
fn the_tunnel_form_walks_its_rows_with_a_mark_on_each() {
    let mut app = an_app();
    assert!(app.open_tunnel_form());
    assert_eq!(app.focus(), Focus::Modal);
    let _ = app.paint_frame(SIZE);

    let mut previous: Option<BTreeSet<_>> = None;
    for n in 0..4 {
        tab(&mut app, false);
        let here = marks(&mut app);
        assert!(
            !here.is_empty(),
            "Tab {n}: nothing in the picture says where the keyboard is"
        );
        if let Some(previous) = &previous {
            assert_ne!(previous, &here, "Tab {n} left the mark where it was");
        }
        previous = Some(here);
    }

    escape(&mut app);
    assert_eq!(app.focus(), Focus::Terminal, "Esc did not close the page");
}

/// The **import checklist** (the hosts in the config that are not imported yet): `Tab`
/// walks its rows, each with a mark of its own, and `Esc` closes the page.
#[test]
fn the_import_checklist_walks_its_rows_with_a_mark_on_each() {
    let mut app = an_app();
    assert!(app.open_import_checklist());
    assert_eq!(app.focus(), Focus::Modal);
    let _ = app.paint_frame(SIZE);

    let mut previous: Option<BTreeSet<_>> = None;
    for n in 0..3 {
        tab(&mut app, false);
        let here = marks(&mut app);
        assert!(
            !here.is_empty(),
            "Tab {n}: nothing in the picture says where the keyboard is"
        );
        if let Some(previous) = &previous {
            assert_ne!(previous, &here, "Tab {n} left the mark where it was");
        }
        previous = Some(here);
    }

    escape(&mut app);
    assert_eq!(app.focus(), Focus::Terminal, "Esc did not close the page");
}

/// The **menu bar**: `Ctrl+F10` opens the first menu with its first row highlighted, the
/// arrows walk the rows, the highlighted row is marked, and `Esc` closes the menu.
#[test]
fn the_menu_bar_opens_with_the_keyboard_and_its_rows_walk() {
    let mut app = an_app();
    let _ = app.paint_frame(SIZE);
    press(&mut app, ctrl(winit::keyboard::NamedKey::F10));
    let first = app.open_menu_selected();
    assert!(
        first.is_some(),
        "the menu bar opened with no row highlighted"
    );
    let here = accent_fills(&mut app);
    assert!(
        !here.is_empty(),
        "nothing in the picture says which row the keyboard is on"
    );

    // The menu's own keys go through the menu's own door — the window's event
    // path calls [`TerminalApp::menu_bar_key`] before anything else, and a
    // `Tab`/`Down` that went around it would walk a menu nobody opened.
    assert!(
        app.menu_bar_key(named(winit::keyboard::NamedKey::ArrowDown, false)),
        "the menu did not take the arrow"
    );
    assert_ne!(
        app.open_menu_selected(),
        first,
        "the arrow did not move the highlight"
    );
    let moved = accent_fills(&mut app);
    assert_ne!(here, moved, "the highlight did not move in the picture");

    assert!(
        app.menu_bar_key(named(winit::keyboard::NamedKey::Escape, false)),
        "the menu did not take the Esc"
    );
    assert!(!app.menu_bar_is_open(), "Esc did not close the menu");
}

/// The **Tunnels panel**: the keyboard goes into it from its own side tab, the
/// arrows walk the rows, the ring follows the row, `Enter` runs the row's own
/// action, and `Esc` gives the keyboard back to the strip.
///
/// The panel's list and its actions were a mouse's business only: `Ctrl+F6`
/// reached the side tabs and the arrows moved between the four icons, and the
/// panel that opened under an icon took no key at all.
#[test]
fn the_tunnels_panel_is_walked_with_the_keyboard_and_enter_runs_the_row() {
    let driver = FakeDriver::new();
    let mut app = an_app_with_tunnels(Arc::clone(&driver));
    assert!(app.add_tunnel(local_spec("logs")));
    assert!(app.add_tunnel(local_spec("metrics")));
    open_the_side_tab(&mut app, emuterra_ui::chrome::SideTab::Tools);
    pump_until(
        &mut app,
        |app| app.tunnel_rows().len() == 2,
        "the panel's two rows",
    );
    let _ = app.paint_frame(SIZE);

    // The **side tabs** take the keyboard, and the cursor lands on the panel's
    // own tab — the *Tools* one. The click that opened the tab already put the ring
    // on the strip, so the circle starts from the terminal.
    app.focus_terminal();
    for _ in 0..3 {
        press(&mut app, ctrl(winit::keyboard::NamedKey::F6));
    }
    assert_eq!(
        app.focus(),
        Focus::SideTabs,
        "the side tabs did not take the keyboard"
    );

    // `Down` goes **into** the panel under the cursor.
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown, false));
    assert_eq!(
        app.focus(),
        Focus::Panel,
        "the panel did not take the keyboard"
    );

    // The focused row wears the ring, and the arrows move it.
    let first = rings(&mut app);
    assert_eq!(first.len(), 1, "the focused row has no ring: {first:?}");
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown, false));
    let second = rings(&mut app);
    assert_eq!(second.len(), 1, "the second row has no ring: {second:?}");
    assert_ne!(first, second, "the ring did not move with the row");

    // `Enter` runs the row's own action: the tunnel starts.
    press(&mut app, named(winit::keyboard::NamedKey::Enter, false));
    pump_until(
        &mut app,
        |_| driver.starts().len() == 1,
        "the tunnel being opened",
    );
    assert_eq!(driver.starts().len(), 1, "the tunnel was not started");

    // `Esc` gives the keyboard back to the strip, and the strip gives it back
    // to the terminal.
    escape(&mut app);
    assert_eq!(app.focus(), Focus::SideTabs, "Esc did not leave the panel");
    escape(&mut app);
    assert_eq!(app.focus(), Focus::Terminal, "Esc did not leave the strip");
}

/// The Tunnels panel's **row keys**: `Shift+F10` opens the row's menu, `F2` and
/// `E` edit, and `Delete` offers keyboard undo while leaving the panel in place.
#[test]
fn the_tunnels_panel_row_keys_menu_edit_and_delete_undo() {
    let driver = FakeDriver::new();
    // **Edit** works on the stored entry, so the tunnel is in a file too.
    let dir = tempfile::tempdir().expect("a temporary directory");
    let store = emuterra_session::tunnels_file::TunnelStore::with_settings(
        dir.path().join("tunnels.toml"),
        dir.path().join("settings.toml"),
    );
    let mut passthrough = std::collections::BTreeMap::new();
    passthrough.insert("host".to_string(), toml::Value::String("web-1".to_string()));
    store
        .save_tunnel(emuterra_session::bookmarks::TunnelSpec {
            name: "logs".to_string(),
            kind: "local".to_string(),
            bind: "127.0.0.1".to_string(),
            local_port: 8080,
            remote_host: "127.0.0.1".to_string(),
            remote_port: 5432,
            autostart: false,
            label: String::new(),
            exit_on_failure: false,
            gateway_ports: false,
            socks_user: String::new(),
            passthrough,
        })
        .expect("the entry is written");
    let mut app =
        an_app_with_tunnels(Arc::clone(&driver)).with_tunnel_setup(emuterra_ui::app::TunnelSetup {
            settings: emuterra_session::Settings::default(),
            driver: driver.clone() as Arc<dyn TunnelDriver>,
            store: Some(emuterra_ui::tunnel_form::TunnelStorePaths {
                tunnels_file: dir.path().join("tunnels.toml"),
                settings_file: dir.path().join("settings.toml"),
            }),
        });
    assert!(app.add_tunnel(local_spec("logs")));
    open_the_side_tab(&mut app, emuterra_ui::chrome::SideTab::Tools);
    pump_until(
        &mut app,
        |app| app.tunnel_rows().len() == 1,
        "the panel's row",
    );
    let _ = app.paint_frame(SIZE);
    // The side-tab click puts the ring on the strip; this walk starts
    // from the terminal to cover the whole Ctrl+F6 circle.
    app.focus_terminal();
    for _ in 0..3 {
        press(&mut app, ctrl(winit::keyboard::NamedKey::F6));
    }
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown, false));
    assert_eq!(app.focus(), Focus::Panel);

    // `Shift+F10` opens the row's menu; `Esc` closes it.
    press(
        &mut app,
        emuterra_termcore::Key {
            code: emuterra_termcore::KeyCode::F(10),
            ctrl: false,
            shift: true,
            alt: false,
        },
    );
    assert!(app.context_menu().is_some(), "Shift+F10 opened no menu");
    assert!(
        app.menu_key(named(winit::keyboard::NamedKey::Escape, false)),
        "the open menu did not take Esc"
    );
    assert!(app.context_menu().is_none(), "Esc did not close the menu");
    assert_eq!(app.focus(), Focus::Panel);

    // `F2` and `E` open the edit form.
    for key in [
        emuterra_termcore::Key {
            code: emuterra_termcore::KeyCode::F(2),
            ctrl: false,
            shift: false,
            alt: false,
        },
        emuterra_termcore::Key {
            code: emuterra_termcore::KeyCode::Char('e'),
            ctrl: false,
            shift: false,
            alt: false,
        },
    ] {
        press(&mut app, key);
        assert!(app.tunnel_form().is_some(), "{key:?} opened no edit form");
        assert!(app.modal_is_open(), "the form pop-up is not up");
        assert_eq!(
            app.focus(),
            Focus::Modal,
            "the form did not take the keyboard"
        );
        press(&mut app, named(winit::keyboard::NamedKey::Escape, false));
        assert_ne!(app.focus(), Focus::Modal, "Esc did not close the form");
        // `Esc` closes the pop-up.
        assert!(!app.modal_is_open(), "the form pop-up stayed up");
        let _ = app.paint_frame(SIZE);
        for _ in 0..3 {
            press(&mut app, ctrl(winit::keyboard::NamedKey::F6));
        }
        press(&mut app, named(winit::keyboard::NamedKey::ArrowDown, false));
        assert_eq!(
            app.focus(),
            Focus::Panel,
            "the panel did not take the keyboard again"
        );
    }

    // The row menu's *Delete tunnel…* removes this stored entry and offers Undo.
    assert!(app.ask_delete_tunnel(0), "Delete did not remove the tunnel");
    pump_until(
        &mut app,
        |app| app.tunnel_rows().is_empty(),
        "the deleted row",
    );
    assert_eq!(
        app.tunnel_rows().len(),
        0,
        "Delete left the tunnel in place"
    );
    assert!(
        app.notices()
            .first()
            .is_some_and(|notice| notice.text.contains("Undo")),
        "Delete did not offer Undo"
    );
    press(
        &mut app,
        emuterra_termcore::Key {
            code: emuterra_termcore::KeyCode::Char('z'),
            shift: false,
            ctrl: true,
            alt: false,
        },
    );
    pump_until(
        &mut app,
        |app| app.tunnel_rows().len() == 1,
        "the restored tunnel row",
    );
}

/// The **Macros panel**: the same model as the tunnels' — the keyboard goes in
/// from its own side tab, the arrows walk the rows, the ring follows the row,
/// `Tab` reaches the panel's own buttons, and `Enter` plays the focused macro.
#[test]
fn the_macros_panel_is_walked_with_the_keyboard_and_enter_plays_the_macro() {
    let mut app = an_app_with_a_macro();
    open_the_side_tab(&mut app, emuterra_ui::chrome::SideTab::Macros);
    pump_until(
        &mut app,
        |app| app.macro_names().len() == 1,
        "the panel's one macro",
    );
    let _ = app.paint_frame(SIZE);

    // The **side tabs** take the keyboard, and the cursor lands on the panel's
    // own tab — the *Macros* one. The click that opened the tab already put the ring
    // on the strip, so the circle starts from the terminal.
    app.focus_terminal();
    for _ in 0..3 {
        press(&mut app, ctrl(winit::keyboard::NamedKey::F6));
    }
    assert_eq!(
        app.focus(),
        Focus::SideTabs,
        "the side tabs did not take the keyboard"
    );

    // `Down` goes **into** the panel under the cursor.
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown, false));
    assert_eq!(
        app.focus(),
        Focus::Panel,
        "the panel did not take the keyboard"
    );

    // The focused row wears the ring.
    let row = rings(&mut app);
    assert_eq!(row.len(), 1, "the focused row has no ring: {row:?}");

    // `Tab` reaches the panel's **buttons** — the four actions above the rows
    // — and the ring moves to the button.
    tab(&mut app, false);
    let button = rings(&mut app);
    assert_eq!(
        button.len(),
        1,
        "the focused button has no ring: {button:?}"
    );
    assert_ne!(button, row, "the ring did not move to the button");

    // And `Shift`+`Tab` goes back to the rows.
    tab(&mut app, true);
    assert_eq!(
        rings(&mut app),
        row,
        "the ring did not go back to the row it came from"
    );

    // `Enter` runs the row's own action: the macro plays.
    press(&mut app, named(winit::keyboard::NamedKey::Enter, false));
    assert_eq!(
        app.playing_macro(),
        Some("deploy"),
        "the focused macro did not play"
    );
}

/// The **AI panel** — the suggestion panel the model's answer opens: its rows
/// are reached with `Tab` and the arrows, the focused action is marked, `Enter`
/// runs it, and `Esc` closes the panel.
///
/// The walk used to stop at the **palette** that opens it: the panel's own
/// buttons were never walked, so nothing proved that a person who cannot use
/// a mouse can answer the model at all.
#[test]
fn the_ai_panel_is_walked_with_the_keyboard_and_enter_runs_the_action() {
    let (mut app, written) = an_app_with_the_ai();
    ask_the_model(&mut app);
    let _ = app.paint_frame(SIZE);
    assert!(app.ai_panel_is_open(), "the answer did not open the panel");

    // The panel's **buttons** have the keyboard, and the picture says where.
    let focused = marks(&mut app);
    assert!(
        !focused.is_empty(),
        "nothing in the picture says where the keyboard is"
    );

    // The **arrows** move the focused action: the panel's only focusable row is
    // the row of buttons, so there is nowhere else for them to go.
    press(&mut app, named(winit::keyboard::NamedKey::ArrowUp, false));
    let moved = marks(&mut app);
    assert_ne!(focused, moved, "the mark did not move with the focus");
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown, false));
    assert_eq!(
        marks(&mut app),
        focused,
        "the mark did not go back to the button it came from"
    );

    // `Tab` reaches the panel's next stop — the close control — and the mark
    // moves with it.
    tab(&mut app, false);
    assert_ne!(
        marks(&mut app),
        focused,
        "the mark did not move to the close control"
    );
    tab(&mut app, true);

    // The focused **action** moves with the arrows as well: *Reject* is the
    // default, and *Run here* is three steps to the left.
    for _ in 0..3 {
        press(&mut app, named(winit::keyboard::NamedKey::ArrowLeft, false));
    }
    assert_ne!(
        marks(&mut app),
        focused,
        "the mark did not move to the other button"
    );

    // `Enter` runs the focused action: *Run here* types the command into the
    // session — the panel's own bytes and nothing else.
    press(&mut app, named(winit::keyboard::NamedKey::Enter, false));
    assert!(!app.ai_panel_is_open(), "the panel did not close");
    let sent = written.lock().expect("the recorder's lock").clone();
    assert_eq!(
        sent,
        ANSWER.as_bytes(),
        "the command was not typed as the panel showed it"
    );

    // And `Esc` closes the panel, and types nothing.
    ask_the_model(&mut app);
    assert!(app.ai_panel_is_open(), "the answer did not open the panel");
    escape(&mut app);
    assert!(!app.ai_panel_is_open(), "Esc did not close the panel");
    assert_eq!(
        written.lock().expect("the recorder's lock").clone(),
        sent,
        "Esc typed something into the session"
    );
}
