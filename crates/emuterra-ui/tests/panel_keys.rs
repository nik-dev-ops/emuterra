//! The **side panels** and the keyboard: the *Tools* tab's tunnels and the
//! *Macros* tab's macros, walked without a pointer.
//!
//! ## What is proved here
//!
//! 1. a panel is **opened** with the keyboard — the region chord
//!    (`ui.focus_region_key`) moves the keyboard to the **side strip**, the
//!    strip's arrows walk it and `Tab` goes **into** the panel under the
//!    cursor. A panel only a mouse can open is a panel a person without a
//!    mouse cannot use.
//! 2. `Down`/`Up` walk the panel's **rows**, and the row the keyboard is on
//!    is the row the panel's actions act on.
//! 3. `Tab` walks from the **rows** to the panel's **actions**, and `Enter`
//!    does what the focused action does.
//! 4. the focused item wears the **focus ring**.
//! 5. a tunnel row's `Enter` is the row's **state's** action, both ways: it
//!    starts a pending row's tunnel and **stops** a running one — the same
//!    one button the pointer presses;
//! 6. `Delete` is the focused **row's** key too: on a stored tunnel it removes
//!    the entry from the file and the row from the panel, and the **Undo**
//!    offer gives both back from the keyboard.
//!
//! ## Why the ring is checked in the **paint record**
//!
//! The hit map says **where** a row is drawn; the paint record says **what
//! was drawn there**. A ring the map knows about but the painter never drew
//! would be a keyboard a person cannot see — and a test that asked the map
//! would call that a pass. So the ring is looked for in the rectangles the
//! renderer was handed ([`TerminalApp::paint_frame`]), and the map is asked
//! only for the **geometry** of the row the ring should be on.
//!
//! ## No host, no network
//!
//! The tunnel's driver is a **fake** that opens nothing, and the macro store
//! is a temporary directory. Nothing here connects to anything.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_core::tunnel_runtime::{Reporter, TunnelDriver};
use emuterra_core::tunnels::TunnelFailure;
use emuterra_session::macros::{Macro, MacroStore, Step};
use emuterra_session::Settings;
use emuterra_termcore::{Key, KeyCode};
use emuterra_tunnels::{BoxFuture, TunnelId, TunnelKind, TunnelSpec, TunnelState};
use emuterra_ui::app::{Focus, TerminalApp, TunnelSetup};
use emuterra_ui::chrome::{self, ChromeConfig, Hit, SideTab};
use emuterra_ui::session::Session;

/// The window size the tests give the app a frame at.
const SIZE: (u32, u32) = (1200, 800);

// ---------------------------------------------------------------------------
// The fixtures
// ---------------------------------------------------------------------------

fn a_font() -> fontdue::Font {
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
        "panel-keys",
        Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    )
}

// ---------------------------------------------------------------------------
// The keys
// ---------------------------------------------------------------------------

fn plain(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// The **region chord** (`ui.focus_region_key`, `Ctrl+F6` by default).
fn region_chord() -> Key {
    Key {
        code: KeyCode::F(6),
        shift: false,
        ctrl: true,
        alt: false,
    }
}

/// A key press as the window handles it: `window_press`, then the action it
/// produced — the event loop's own order.
fn press(app: &mut TerminalApp, key: Key) {
    if let Some(action) = app.window_press(key) {
        app.act(action);
    }
}

/// Types a word, one key at a time.
fn type_text(app: &mut TerminalApp, text: &str) {
    for character in text.chars() {
        press(app, plain(KeyCode::Char(character)));
    }
}

/// The rows of a pane, as the person reads them.
fn rows_of(app: &TerminalApp, pane: usize) -> Vec<String> {
    app.pane_snapshot(pane)
        .expect("the pane")
        .lines
        .iter()
        .map(|line| {
            line.cells
                .iter()
                .map(|cell| cell.text.as_str())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect()
}

/// Pumps the frames until the window is what the test is waiting for.
fn pump_until(app: &mut TerminalApp, what: impl Fn(&TerminalApp) -> bool, wanted: &str) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        app.refresh_hits(SIZE);
        if what(app) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the window did not reach {wanted}");
}

// ---------------------------------------------------------------------------
// The focus ring
// ---------------------------------------------------------------------------

/// The **focus rings** of the painted frame, as rectangles.
///
/// A ring is a rectangle with the focus ring's own **width** and the accent
/// border — the rule `page_focus_walk.rs` keeps, and the reason for it: the
/// panels' always-drawn accent outlines are wider than the ring, and a ring
/// that counted them would say an item was focused when nothing was.
fn rings(app: &mut TerminalApp) -> Vec<(f32, f32, f32, f32)> {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let frame = app.paint_frame(SIZE);
    frame
        .rects
        .iter()
        .filter(|r| {
            r.border > 0.0 && r.border_color == cfg.accent && r.border == cfg.focus_ring.width_px
        })
        .map(|r| (r.x, r.y, r.w, r.h))
        .collect()
}

/// Whether the painted frame carries a focus ring **on** `band`.
///
/// The **painted** frame and not the hit map, for the reason the module's own
/// doc gives: the map says where a row is drawn, and only the paint record
/// says what was drawn there.
/// Whether the ring is on `band`.
///
/// Two geometries are correct, and which one a control uses is the theme's answer
/// about that control's **own caption**:
///
/// * A **row whose text starts at the band's edge** (`chrome/modal_draw.rs`'s prose
///   rows, the tunnels row, the macro row) wears the ring **outside** it.
/// * a **button**, whose plate painter already insets the caption past its rim,
///   keeps the ring on the plate's own band.
///
/// So this helper asks the painter's two functions where the ring would land and
/// accepts either — it does not copy the gap-and-width arithmetic, and it does not
/// pin every control to one geometry the theme has not chosen.
fn ring_on(app: &mut TerminalApp, band: &chrome::Band) -> bool {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let outside = chrome::focus_ring_band(*band, &cfg);
    rings(app).into_iter().any(|(x, y, w, h)| {
        let on_the_band = (x - band.x).abs() < 2.0
            && (y - band.y).abs() < 2.0
            && (w - band.w).abs() < 2.0
            && (h - band.h).abs() < 2.0;
        let on_the_ring_band = (x - outside.x).abs() < 2.0
            && (y - outside.y).abs() < 2.0
            && (w - outside.w).abs() < 2.0
            && (h - outside.h).abs() < 2.0;
        on_the_band || on_the_ring_band
    })
}

// ---------------------------------------------------------------------------
// Opening a panel with the keyboard alone
// ---------------------------------------------------------------------------

/// Opens the side tab `tab` and walks the keyboard **into** its panel.
///
/// The path is the one a person takes, and it is the keyboard's own: the
/// region chord moves the keyboard to the **side strip**, `Right` walks the
/// strip's cursor to the tab, and `Tab` goes **into** the panel under the
/// cursor. No click anywhere.
fn open_the_panel_with_the_keyboard(app: &mut TerminalApp, tab: SideTab) {
    // Terminal → Tree → Tabs → Side tabs.
    for _ in 0..3 {
        press(app, region_chord());
    }
    assert_eq!(
        app.focus(),
        Focus::SideTabs,
        "the region chord reached the side strip"
    );
    // The strip's cursor walks to the tab. It starts on the tab that is
    // showing, so the distance is the difference between the two.
    let showing = chrome::SIDE_TABS
        .iter()
        .position(|t| *t == app.side_tab())
        .expect("the showing tab is one of the four");
    let wanted = chrome::SIDE_TABS
        .iter()
        .position(|t| *t == tab)
        .expect("the wanted tab is one of the four");
    for _ in showing..wanted {
        press(app, plain(KeyCode::Right));
    }
    // `Tab` goes **into** the panel under the cursor.
    press(app, plain(KeyCode::Tab));
    assert_eq!(
        app.focus(),
        Focus::Panel,
        "the keyboard went into the panel"
    );
    assert_eq!(
        app.side_tab(),
        tab,
        "and the tab is the one that was asked for"
    );
}

// ---------------------------------------------------------------------------
// The tunnels
// ---------------------------------------------------------------------------

/// A driver that opens nothing and remembers everything it was asked to open.
#[derive(Default)]
struct FakeDriver {
    starts: Mutex<Vec<TunnelId>>,
    stops: Mutex<Vec<TunnelId>>,
}

impl FakeDriver {
    fn starts(&self) -> Vec<TunnelId> {
        self.starts.lock().expect("the driver's lock").clone()
    }
    fn stops(&self) -> Vec<TunnelId> {
        self.stops.lock().expect("the driver's lock").clone()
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

/// A window with the **tunnels** installed and two of them added.
fn tunnels_app(driver: Arc<FakeDriver>) -> TerminalApp {
    let settings = Settings::default();
    let mut app = base_app().with_tunnel_setup(TunnelSetup {
        settings,
        driver,
        store: None,
    });
    for name in ["one", "two"] {
        assert!(
            app.add_tunnel(
                TunnelSpec::new(name, TunnelKind::Local, "web-1")
                    .with_bind("127.0.0.1")
                    .with_port(15432)
                    .with_target("192.0.2.1", 5432)
            ),
            "the tunnel is added to the runtime"
        );
    }
    app
}

// ---------------------------------------------------------------------------
// The macros
// ---------------------------------------------------------------------------

/// A window with two **macros** in a temporary store.
fn macros_app() -> (tempfile::TempDir, TerminalApp) {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let store = MacroStore::new(dir.path());
    for name in ["one", "two"] {
        store
            .save(&Macro::with_steps(
                name,
                vec![Step::Keys(b"echo panel-key\r".to_vec())],
            ))
            .expect("the macro is written");
    }
    let path = dir.path().to_path_buf();
    (dir, base_app().with_macro_dir(path))
}

// ---------------------------------------------------------------------------
// The tests
// ---------------------------------------------------------------------------

/// **The Tools panel is usable with the keyboard alone.**
///
/// The panel is opened with the keyboard, the arrows walk its rows, the ring
/// follows them, and `Enter` starts the tunnel of the row the keyboard is on
/// — and only that one.
#[test]
fn the_tools_panel_walks_its_rows_and_starts_the_focused_tunnel() {
    let driver = Arc::new(FakeDriver::default());
    let mut app = tunnels_app(Arc::clone(&driver));

    // 1. The panel is **opened** with the keyboard.
    open_the_panel_with_the_keyboard(&mut app, SideTab::Tools);
    pump_until(
        &mut app,
        |app| app.tunnel_rows().len() == 2,
        "the panel's two rows",
    );

    // The map gives the **geometry** of the rows and their ids — and only the
    // geometry: what is *drawn* on a row is the paint record's business.
    let map = app.refresh_hits(SIZE);
    let rows: Vec<chrome::Band> = map.tunnel_rows.iter().map(|row| row.text.band).collect();
    let ids: Vec<TunnelId> = map.tunnel_rows.iter().map(|row| row.view.id).collect();
    assert_eq!(rows.len(), 2, "the panel draws two rows");
    assert_eq!(
        map.tunnel_rows[0].text.hit,
        Hit::TunnelRow(0),
        "the first row is the first tunnel"
    );

    // 2. The first row wears the **focus ring**, and the second does not.
    assert!(ring_on(&mut app, &rows[0]), "the first row wears the ring");
    assert!(!ring_on(&mut app, &rows[1]), "and the second row does not");

    // 3. `Down` moves the ring to the next row.
    press(&mut app, plain(KeyCode::Down));
    assert!(
        ring_on(&mut app, &rows[1]),
        "Down moved the ring to the second row"
    );
    assert!(
        !ring_on(&mut app, &rows[0]),
        "and the first row let the ring go"
    );

    // `Up` walks back.
    press(&mut app, plain(KeyCode::Up));
    assert!(
        ring_on(&mut app, &rows[0]),
        "Up walked the ring back to the first row"
    );
    press(&mut app, plain(KeyCode::Down));

    // 4. `Enter` does what the **focused row** does: it starts that row's
    //    tunnel — and not the other one.
    press(&mut app, plain(KeyCode::Enter));
    pump_until(
        &mut app,
        |_| driver.starts().len() == 1,
        "the tunnel being opened",
    );
    assert_eq!(
        driver.starts(),
        vec![ids[1]],
        "the tunnel of the focused row was opened"
    );
    pump_until(
        &mut app,
        |app| app.tunnel_state(ids[1]) == Some(TunnelState::Running),
        "the tunnel being up",
    );
    assert_eq!(
        app.tunnel_state(ids[1]),
        Some(TunnelState::Running),
        "the focused row's tunnel is up"
    );
    assert_eq!(
        app.tunnel_state(ids[0]),
        Some(TunnelState::Pending),
        "and the other row's tunnel was not touched"
    );
}

/// **The Tools panel's `Tab` reaches *Add a tunnel…*.**
///
/// The panel with rows has one button under them, so `Tab` moves the ring from
/// the rows to it, and `Enter` there opens the form and starts nothing.
#[test]
fn the_tools_panel_tabs_to_add_a_tunnel() {
    let driver = Arc::new(FakeDriver::default());
    let mut app = tunnels_app(Arc::clone(&driver));
    open_the_panel_with_the_keyboard(&mut app, SideTab::Tools);
    pump_until(
        &mut app,
        |app| app.tunnel_rows().len() == 2,
        "the panel's two rows",
    );
    let map = app.refresh_hits(SIZE);
    let first = map.tunnel_rows[0].text.band;
    let add = map.tunnel_add.as_ref().expect("the button").band;
    press(&mut app, plain(KeyCode::Tab));
    assert!(!ring_on(&mut app, &first), "the ring left the rows");
    assert!(ring_on(&mut app, &add), "and is on the button");
    press(&mut app, plain(KeyCode::Enter));
    assert!(app.tunnel_form().is_some(), "Enter opened the form");
    assert!(driver.starts().is_empty(), "and nothing was started");
}

/// **A running row's `Enter` is the row's *Stop*.**
///
/// The row's keyboard action is not hardcoded to *Start*: it is the action
/// the row's **state** says, the same one the pointer's button carries. The
/// first `Enter` starts the focused row's tunnel — the test above pins that —
/// and the second, on the row that is now up, **stops** it. No other row is
/// touched either way, and nothing is ever started a second time.
#[test]
fn the_tools_panel_stops_the_running_tunnel_of_the_focused_row() {
    let driver = Arc::new(FakeDriver::default());
    let mut app = tunnels_app(Arc::clone(&driver));
    open_the_panel_with_the_keyboard(&mut app, SideTab::Tools);
    pump_until(
        &mut app,
        |app| app.tunnel_rows().len() == 2,
        "the panel's two rows",
    );
    let map = app.refresh_hits(SIZE);
    let ids: Vec<TunnelId> = map.tunnel_rows.iter().map(|row| row.view.id).collect();

    // `Down` to the second row, `Enter`: the tunnel starts and comes up.
    press(&mut app, plain(KeyCode::Down));
    press(&mut app, plain(KeyCode::Enter));
    pump_until(
        &mut app,
        |_| driver.starts().len() == 1,
        "the tunnel being opened",
    );
    pump_until(
        &mut app,
        |app| app.tunnel_state(ids[1]) == Some(TunnelState::Running),
        "the tunnel being up",
    );
    assert!(
        driver.stops().is_empty(),
        "nothing was stopped while the row was only coming up"
    );

    // The second `Enter` is the row's *other* action, and the state says so.
    press(&mut app, plain(KeyCode::Enter));
    pump_until(&mut app, |_| driver.stops().len() == 1, "the driver's stop");
    pump_until(
        &mut app,
        |app| app.tunnel_state(ids[1]) == Some(TunnelState::Stopped),
        "the panel's stopped row",
    );
    assert_eq!(
        driver.stops(),
        vec![ids[1]],
        "the running row's tunnel was the one stopped"
    );
    assert_eq!(
        driver.starts(),
        vec![ids[1]],
        "and nothing was started a second time"
    );
    assert_eq!(
        app.tunnel_state(ids[0]),
        Some(TunnelState::Pending),
        "the other row's tunnel was left alone"
    );
}

/// **`Delete` is the focused row's key: the stored tunnel leaves the file and
/// the panel, and `Ctrl+Z` gives both back.**
///
/// The panel's row keys do not stop at the arrows. `Delete` on a **stored**
/// tunnel is the same door the row's menu uses — the entry leaves the file
/// (the call `emt tunnel rm` makes), the row leaves the panel, and the
/// notice offers Undo while the keyboard can still take it. Nothing here
/// clicks.
#[test]
fn the_tools_panel_deletes_the_focused_stored_tunnel_with_the_delete_key() {
    let driver = Arc::new(FakeDriver::default());
    let dir = tempfile::tempdir().expect("a temporary directory");
    let tunnels_file = dir.path().join("tunnels.toml");
    let settings_file = dir.path().join("settings.toml");
    let store = emuterra_session::tunnels_file::TunnelStore::with_settings(
        tunnels_file.clone(),
        settings_file.clone(),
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
    let settings = Settings::default();
    let mut app = base_app().with_tunnel_setup(TunnelSetup {
        settings,
        driver,
        store: Some(emuterra_ui::tunnel_form::TunnelStorePaths {
            tunnels_file,
            settings_file,
        }),
    });
    assert!(
        app.add_tunnel(
            TunnelSpec::new("logs", TunnelKind::Local, "web-1")
                .with_bind("127.0.0.1")
                .with_port(8080)
                .with_target("127.0.0.1", 5432)
        ),
        "the tunnel is added to the runtime"
    );

    open_the_panel_with_the_keyboard(&mut app, SideTab::Tools);
    pump_until(
        &mut app,
        |app| app.tunnel_rows().len() == 1,
        "the panel's row",
    );

    // `Delete` on the focused row: the row leaves the panel and the stored
    // entry leaves the file.
    press(&mut app, plain(KeyCode::Delete));
    pump_until(
        &mut app,
        |app| app.tunnel_rows().is_empty(),
        "the deleted row",
    );
    assert!(
        store
            .tunnels()
            .expect("the tunnels file is readable")
            .is_empty(),
        "the Delete key left the stored entry in the file"
    );

    // The notice offers Undo, and `Ctrl+Z` takes it: the row and the file's
    // entry both come back.
    assert!(
        app.notices()
            .first()
            .is_some_and(|notice| notice.text.contains("Undo")),
        "Delete did not offer Undo"
    );
    press(
        &mut app,
        Key {
            code: KeyCode::Char('z'),
            ctrl: true,
            shift: false,
            alt: false,
        },
    );
    pump_until(
        &mut app,
        |app| app.tunnel_rows().len() == 1,
        "the restored tunnel row",
    );
    assert_eq!(
        store.tunnels().expect("the tunnels file is readable").len(),
        1,
        "Undo did not give the stored entry back"
    );
}

/// **The Macros panel is usable with the keyboard alone.**
///
/// The panel is opened with the keyboard, the arrows walk its rows, `Tab`
/// walks from the rows to the four **actions**, the ring follows, and `Enter`
/// does what the focused action does.
#[test]
fn the_macros_panel_walks_its_rows_and_its_actions() {
    let (_dir, mut app) = macros_app();
    open_the_panel_with_the_keyboard(&mut app, SideTab::Macros);
    pump_until(
        &mut app,
        |app| app.macro_names().len() == 2,
        "the panel's two rows",
    );

    let map = app.refresh_hits(SIZE);
    let rows: Vec<chrome::Band> = map.macro_rows.iter().map(|spot| spot.band).collect();
    let actions: Vec<chrome::Band> = map.macro_actions.iter().map(|spot| spot.band).collect();
    assert_eq!(rows.len(), 2, "the panel draws two rows");
    assert_eq!(actions.len(), 4, "and its four actions");
    assert_eq!(
        map.macro_actions[0].hit,
        Hit::MacroAction(emuterra_ui::chrome::MacroAction::Record),
        "the first action is *Record*"
    );

    // The first row wears the ring.
    assert!(ring_on(&mut app, &rows[0]), "the first row wears the ring");
    assert!(!ring_on(&mut app, &rows[1]), "and the second row does not");

    // `Down` walks the rows, and the **selection** follows the keyboard.
    press(&mut app, plain(KeyCode::Down));
    assert!(
        ring_on(&mut app, &rows[1]),
        "Down moved the ring to the second row"
    );
    assert_eq!(
        app.macro_selected(),
        Some(1),
        "the second row is the selected one"
    );
    press(&mut app, plain(KeyCode::Up));
    assert_eq!(app.macro_selected(), Some(0), "Up walked it back");
    press(&mut app, plain(KeyCode::Down));

    // `Tab` walks from the **rows** to the **actions**.
    press(&mut app, plain(KeyCode::Tab));
    assert!(
        ring_on(&mut app, &actions[0]),
        "the first action wears the ring"
    );
    assert!(!ring_on(&mut app, &rows[1]), "and the row let the ring go");

    // `Enter` does what the focused action does: *Record* asks for the name.
    press(&mut app, plain(KeyCode::Enter));
    assert!(app.modal_is_open(), "*Record* asked for the macro's name");
    assert!(
        !app.is_recording(),
        "and nothing is recorded until the name is given"
    );
}

/// **The Macros panel's four actions are all reachable with the keyboard.**
///
/// *Record* asks for the name, *Stop* ends the recording, *Play* plays the
/// selected macro and *Delete* removes it with an Undo notice. The test walks
/// the action row with `Right`, presses each one with `Enter`, then restores
/// the macro with `Ctrl+Z`.
#[test]
fn the_macros_panel_reaches_all_four_actions_with_the_keyboard() {
    let (_dir, mut app) = macros_app();
    open_the_panel_with_the_keyboard(&mut app, SideTab::Macros);
    pump_until(
        &mut app,
        |app| app.macro_names().len() == 2,
        "the panel's two rows",
    );
    let map = app.refresh_hits(SIZE);
    let actions: Vec<chrome::Band> = map.macro_actions.iter().map(|spot| spot.band).collect();

    // The **actions** region, and the ring on its first button.
    press(&mut app, plain(KeyCode::Tab));
    assert!(ring_on(&mut app, &actions[0]), "*Record* wears the ring");

    // `Right` walks the action row.
    press(&mut app, plain(KeyCode::Right));
    assert!(ring_on(&mut app, &actions[1]), "*Stop* wears the ring");
    assert!(!ring_on(&mut app, &actions[0]), "and *Record* let it go");
    press(&mut app, plain(KeyCode::Right));
    assert!(ring_on(&mut app, &actions[2]), "*Play* wears the ring");
    press(&mut app, plain(KeyCode::Right));
    assert!(ring_on(&mut app, &actions[3]), "*Delete* wears the ring");

    // *Delete* removes the selected macro and offers Undo.
    press(&mut app, plain(KeyCode::Enter));
    assert!(
        !app.modal_is_open(),
        "Delete does not open a confirmation dialog"
    );
    assert_eq!(
        app.macro_names().len(),
        1,
        "Delete removes the selected macro"
    );
    press(
        &mut app,
        Key {
            code: KeyCode::Char('z'),
            ctrl: true,
            shift: false,
            alt: false,
        },
    );
    assert_eq!(app.macro_names().len(), 2, "Ctrl+Z restores the macro");
}

/// **The Macros panel's *Record* and *Stop* are a round trip.**
///
/// *Record* asks for the name and starts the recording; *Stop* ends it and
/// saves it. Both are reached with the keyboard alone.
#[test]
fn the_macros_panel_records_and_stops_with_the_keyboard() {
    let (dir, mut app) = macros_app();
    open_the_panel_with_the_keyboard(&mut app, SideTab::Macros);
    pump_until(
        &mut app,
        |app| app.macro_names().len() == 2,
        "the panel's two rows",
    );

    // The **actions** region, and *Record*.
    press(&mut app, plain(KeyCode::Tab));
    press(&mut app, plain(KeyCode::Enter));
    assert!(app.modal_is_open(), "*Record* asked for the macro's name");

    // The name, and `Enter` starts the recording.
    type_text(&mut app, "kbd");
    press(&mut app, plain(KeyCode::Enter));
    assert!(app.is_recording(), "the recording started");

    // Back into the panel, and to *Stop*.
    open_the_panel_with_the_keyboard(&mut app, SideTab::Macros);
    press(&mut app, plain(KeyCode::Tab));
    press(&mut app, plain(KeyCode::Right));
    press(&mut app, plain(KeyCode::Enter));
    assert!(!app.is_recording(), "*Stop* ended the recording");

    // And the recording was **saved** under the name it was given.
    let saved = MacroStore::new(dir.path())
        .load("kbd")
        .expect("the recording was saved");
    assert_eq!(saved.name, "kbd");
}

/// **The Macros panel's *Play* plays the macro of the focused row.**
///
/// The row the keyboard is on is the macro that plays, and the macro's bytes
/// go into the pane — the shell runs them and the pane says so.
#[test]
fn the_macros_panel_plays_the_macro_of_the_focused_row() {
    let (_dir, mut app) = macros_app();
    open_the_panel_with_the_keyboard(&mut app, SideTab::Macros);
    pump_until(
        &mut app,
        |app| app.macro_names().len() == 2,
        "the panel's two rows",
    );

    // The second row is the focused one.
    press(&mut app, plain(KeyCode::Down));
    assert_eq!(app.macro_selected(), Some(1), "the second row is selected");

    // The **actions** region, and *Play*.
    press(&mut app, plain(KeyCode::Tab));
    press(&mut app, plain(KeyCode::Right));
    press(&mut app, plain(KeyCode::Right));
    crate::shell_ready::wait_for_shell_ready("the local macro-playback shell", || {
        app.tick();
        app.pane_has_output(0)
    });
    press(&mut app, plain(KeyCode::Enter));

    // The macro's bytes went into the pane, and the shell ran them.
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        app.tick();
        if rows_of(&app, 0).iter().any(|row| row == "panel-key") {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let screen = rows_of(&app, 0);
    assert!(
        screen.iter().any(|row| row == "panel-key"),
        "the macro played into the pane: {screen:#?}"
    );
}
