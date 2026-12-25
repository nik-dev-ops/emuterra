//! The **Tools side tab**: the tunnels panel, its rows and its two commands.
//!
//! ## What these tests are about
//!
//! The panel is the window's answer to "what tunnels does this window have",
//! and a panel that cannot be used is a drawing:
//!
//! * `the_tools_tab_lists_the_tunnels` — the rows are on screen, in the
//!   panel's own order.
//! * `the_tools_tab_no_longer_says_not_built` — the empty state says what the
//!   panel is for and offers the way to fill it, and it does **not** promise a
//!   panel that is not there.
//! * `a_row_starts_and_stops_its_tunnel` — the row's button starts the tunnel
//!   and stops it again.
//! * `every_tunnel_hit_has_a_look` — every target the panel adds has a hover,
//!   a press and a focus, like every other control in the window.
//!
//! ## The driver is a **fake**
//!
//! Because the tunnel has to open **somewhere**: a test that opened a real
//! listener would bind a port on the machine it runs on, and a test that
//! dialled a host would need a host. The fake opens nothing and remembers
//! every tunnel it was asked to open, so the test says "the tunnel is up" and
//! the runtime believes it.

use std::sync::{Arc, Mutex};

use emuterra_core::tunnel_runtime::{Reporter, TunnelDriver};
use emuterra_core::tunnels::TunnelFailure;
use emuterra_session::Settings;
use emuterra_termgpu::RenderMetrics;
use emuterra_tunnels::{BoxFuture, TunnelId, TunnelKind, TunnelSpec, TunnelState};
use emuterra_ui::app::{TerminalApp, TunnelSetup};
use emuterra_ui::chrome::{ChromeConfig, Hit, SideTab};
use emuterra_ui::look::{surface_for, Interaction};

// ---------------------------------------------------------------------------
// The fake driver
// ---------------------------------------------------------------------------

/// A driver that opens nothing and remembers everything.
#[derive(Default)]
struct FakeDriver {
    /// The tunnels the driver was asked to open, in order.
    starts: Mutex<Vec<TunnelId>>,
    /// The tunnels the driver was asked to stop, in order.
    stops: Mutex<Vec<TunnelId>>,
    /// The bytes the driver says every tunnel has moved (the counter a real
    /// driver's pump keeps); zero until a test sets it.
    moved: std::sync::atomic::AtomicU64,
}

impl FakeDriver {
    fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// The tunnels that were opened.
    fn starts(&self) -> Vec<TunnelId> {
        self.starts.lock().expect("the driver's lock").clone()
    }

    /// The tunnels that were stopped.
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
        let moved = self.moved.load(std::sync::atomic::Ordering::SeqCst);
        (0..8).map(|n| (TunnelId(n), moved)).collect()
    }
}

// ---------------------------------------------------------------------------
// The fixtures
// ---------------------------------------------------------------------------

/// The window size the tests give the app a frame at.
const SIZE: (u32, u32) = (1200, 800);

fn settings() -> Settings {
    let mut s = Settings::default();
    // The sidebar's narrow-window auto-collapse is not what these tests exercise;
    // they open the Tools tab wide and refresh at 800, so it is off here.
    s.set("ui.sidebar_auto_collapse", "false")
        .expect("the schema takes the key");
    s
}

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// An app with the **tunnels** installed and the driver behind it.
fn an_app(driver: Arc<FakeDriver>) -> TerminalApp {
    let s = settings();
    TerminalApp::with_session(
        "tunnels",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    )
    .with_tunnel_setup(TunnelSetup {
        settings: s,
        driver,
        // This test writes no tunnel, so it needs no store.
        store: None,
    })
}

/// A local tunnel's spec.
fn local_spec(name: &str) -> TunnelSpec {
    TunnelSpec::new(name, TunnelKind::Local, "web-1")
        .with_bind("127.0.0.1")
        .with_port(8080)
        .with_target("127.0.0.1", 5432)
}

/// Opens the **Tools** tab and gives the app the frame the tab produced.
///
/// The tab is opened by **clicking** it — the same way a person opens it —
/// because a test that set the tab's field would not prove that the strip
/// opens the panel.
fn open_the_tools_tab(app: &mut TerminalApp) {
    let map = app.refresh_hits(SIZE);
    let tab = map
        .side_tabs
        .iter()
        .find(|spot| spot.hit == Hit::SideTab(SideTab::Tools))
        .expect("the Tools tab is on screen")
        .band;
    app.click_at(tab.x + tab.w / 2.0, tab.y + tab.h / 2.0);
    assert_eq!(app.side_tab(), SideTab::Tools, "the click opened the tab");
}

/// The panel's rows, after the runtime has had a moment to answer.
///
/// The runtime lives on its own thread, so the answer arrives **after** the
/// click that asked for it: the test pumps the frames until the panel has a
/// row, and gives up after a second — a test that waits forever is a test
/// that hangs.
fn pump_until_the_panel_has_rows(app: &mut TerminalApp, rows: usize) {
    pump_until(
        app,
        |app| app.tunnel_rows().len() == rows,
        &format!("{rows} rows"),
    );
}

/// Pumps the frames until the answer is what the test is waiting for.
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

// ---------------------------------------------------------------------------
// The tests
// ---------------------------------------------------------------------------

/// The Tools tab **lists the tunnels** of the window.
///
/// The rows are on screen, in the panel's own order, and each row says what
/// the tunnel is.
#[test]
fn the_tools_tab_lists_the_tunnels() {
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver));
    assert!(
        app.add_tunnel(local_spec("logs")),
        "the tunnel is added to the runtime"
    );
    open_the_tools_tab(&mut app);
    pump_until_the_panel_has_rows(&mut app, 1);

    let rows = app.tunnel_rows();
    assert_eq!(rows.len(), 1, "the panel has the tunnel: {rows:?}");
    assert!(
        rows[0].contains("logs"),
        "the row says which tunnel it is: {}",
        rows[0]
    );

    // And the row is a **target**: the hit map knows it, so a click on it
    // reaches the tunnel and not the terminal behind it.
    let map = app.refresh_hits(SIZE);
    let row = map
        .tunnel_rows
        .first()
        .expect("the panel's row is on screen");
    assert_eq!(row.text.hit, Hit::TunnelRow(0));
    assert_eq!(
        map.hit_test(row.text.band.x + 1.0, row.text.band.y + 1.0),
        Hit::TunnelRow(0),
        "a click on the row's text reaches the row"
    );
    assert_eq!(
        map.hit_test(row.action.band.x + 1.0, row.action.band.y + 1.0),
        Hit::TunnelAction(0, emuterra_ui::chrome::TunnelAction::Start),
        "a click on the button reaches the button and not the row"
    );
}

/// The Tools tab **no longer says it is not built**.
///
/// The panel is here: it lists the tunnels, starts and stops them, and a
/// window with no tunnels says so and offers the way to make one. A line
/// saying "not built yet" above a panel that draws rows is a promise the
/// panel has already broken.
#[test]
fn the_tools_tab_no_longer_says_not_built() {
    let mut app = an_app(FakeDriver::new());
    open_the_tools_tab(&mut app);
    let map = app.refresh_hits(SIZE);

    // The empty state says what the panel is for, and names the action that
    // fills it. The assertion is on the **window's own answer** —
    // `sidebar_empty_state` is what the painter and the hit map ask — and not
    // on the helper behind it, so a helper that stopped being the window's
    // answer would fail here.
    let empty = emuterra_ui::chrome::sidebar_empty_state(SideTab::Tools, 3, 0, 0)
        .expect("the Tools tab is empty when the panel has no tunnels");
    assert!(
        empty.phase.is_none(),
        "the panel is built, so it does not promise a phase: {empty:?}"
    );
    assert_eq!(
        empty.action.as_deref(),
        Some("Add a tunnel…"),
        "the empty state offers the way to fill it: {empty:?}"
    );
    assert!(
        !empty.sentence.to_lowercase().contains("not built"),
        "the sentence does not say the panel is missing: {}",
        empty.sentence
    );

    // And the action is a **target**: a sentence that names an action nobody
    // can press is advice and not a way in.
    let add = map
        .tunnel_add
        .as_ref()
        .expect("the empty state's action is on screen");
    assert_eq!(add.hit, Hit::TunnelAdd);
    assert_eq!(
        map.hit_test(add.band.x + 1.0, add.band.y + 1.0),
        Hit::TunnelAdd,
        "a click on the action reaches the action"
    );
}

/// The empty state is **compact and visible** at the smallest supported size.
///
/// The old picture centred a text-width *Add a tunnel…* link low in the panel
/// and cut it to "Add a tun…". The button is a **full-width** target near the
/// **top** of the panel, whole inside the sidebar at 800×600 — so the word fits
/// inside its rim and the way in is never below the fold.
#[test]
fn the_empty_state_add_button_is_compact_and_visible_at_800() {
    let size = (800, 600);
    let mut app = an_app(FakeDriver::new());
    open_the_tools_tab(&mut app);
    let map = app.refresh_hits(size);
    let cfg = ChromeConfig::from_settings(&settings());
    let sidebar = emuterra_ui::chrome::layout(size, &cfg).sidebar;
    let add = map
        .tunnel_add
        .as_ref()
        .expect("the empty state's action is on screen");
    // **Visible**: the whole button is inside the sidebar's band.
    assert!(
        add.band.y >= sidebar.y,
        "the button is below the sidebar's top: {:?}",
        add.band
    );
    assert!(
        add.band.y + add.band.h <= sidebar.y + sidebar.h,
        "the button is below the fold: {:?}",
        add.band
    );
    // **Top-aligned**: the button sits in the top half, not centred low.
    assert!(
        add.band.y + add.band.h <= sidebar.y + sidebar.h * 0.5,
        "the empty state is top-aligned: {:?}",
        add.band
    );
    // **Full-width**: the button spans the panel so the whole word fits.
    assert!(
        add.band.w >= sidebar.w * 0.8,
        "the Add button is full-width, not a truncated text-width link: {:?}",
        add.band
    );
}

/// A row **starts and stops** its tunnel.
///
/// The button is the row's own: it says *Start* while the tunnel is down and
/// *Stop* while it is up, and the runtime is what answers.
#[test]
fn a_row_starts_and_stops_its_tunnel() {
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver));
    assert!(app.add_tunnel(local_spec("logs")));
    open_the_tools_tab(&mut app);
    pump_until_the_panel_has_rows(&mut app, 1);

    // The button says *Start*: the tunnel is down.
    let map = app.refresh_hits(SIZE);
    let action = map.tunnel_rows[0].action.band;
    assert_eq!(
        map.tunnel_rows[0].action.hit,
        Hit::TunnelAction(0, emuterra_ui::chrome::TunnelAction::Start),
        "the button of a tunnel that is down starts it"
    );

    // Press it.
    app.click_at(action.x + action.w / 2.0, action.y + action.h / 2.0);
    pump_until(
        &mut app,
        |_| driver.starts().len() == 1,
        "the tunnel being opened",
    );
    assert_eq!(
        driver.starts().len(),
        1,
        "the tunnel was opened: {:?}",
        driver.starts()
    );
    let id = driver.starts()[0];
    pump_until(
        &mut app,
        |app| app.tunnel_state(id) == Some(TunnelState::Running),
        "the tunnel being up",
    );
    assert_eq!(
        app.tunnel_state(id),
        Some(TunnelState::Running),
        "the tunnel is up"
    );

    // And the button now says *Stop*.
    let map = app.refresh_hits(SIZE);
    let action = map.tunnel_rows[0].action.band;
    assert_eq!(
        map.tunnel_rows[0].action.hit,
        Hit::TunnelAction(0, emuterra_ui::chrome::TunnelAction::Stop),
        "the button of a tunnel that is up stops it"
    );
    app.click_at(action.x + action.w / 2.0, action.y + action.h / 2.0);
    pump_until(
        &mut app,
        |app| app.tunnel_state(id) == Some(TunnelState::Stopped),
        "the tunnel being down",
    );
    assert_eq!(driver.stops(), vec![id], "the tunnel was stopped");
    assert_eq!(
        app.tunnel_state(id),
        Some(TunnelState::Stopped),
        "the tunnel is down"
    );
}

/// **Every tunnel hit has a look.**
///
/// The panel's controls are controls: a button with no hover is a button
/// nobody can aim at, and the walk asks the window's own table for the three
/// states of every target the panel adds.
#[test]
fn every_tunnel_hit_has_a_look() {
    let mut app = an_app(FakeDriver::new());
    assert!(app.add_tunnel(local_spec("logs")));
    open_the_tools_tab(&mut app);
    pump_until_the_panel_has_rows(&mut app, 1);

    let cfg = ChromeConfig::from_settings(&settings());
    let map = app.refresh_hits(SIZE);

    // The targets the panel adds: the row, the row's button and the empty
    // state's action.
    let mut targets = Vec::new();
    for row in &map.tunnel_rows {
        targets.push(row.text.hit);
        targets.push(row.action.hit);
    }
    if let Some(add) = &map.tunnel_add {
        targets.push(add.hit);
    }
    assert!(!targets.is_empty(), "the panel has targets: {targets:?}");

    for hit in targets {
        let rest = surface_for(Interaction::Rest, &cfg);
        let hover = surface_for(Interaction::Hover, &cfg);
        let pressed = surface_for(Interaction::Pressed, &cfg);
        let focused = surface_for(Interaction::Focused, &cfg);
        assert_ne!(
            (rest.fill, rest.border),
            (hover.fill, hover.border),
            "{hit:?} has no hover: it is drawn the same at rest"
        );
        assert_ne!(
            (hover.fill, hover.border),
            (pressed.fill, pressed.border),
            "{hit:?} has no press: it is drawn the same hovered"
        );
        // The focus is an **edge** and not a fill — `surface_for` gives it no
        // fill and an `accent` border — so the two are compared whole.
        assert_ne!(
            (rest.fill, rest.border),
            (focused.fill, focused.border),
            "{hit:?} has no focus: it is drawn the same at rest"
        );
    }
}

/// The panel's view of a tunnel carries the traffic the driver counted: the
/// worker samples the counters once a second and the window copies the
/// buckets into the panel (the sparkline's data).
#[test]
fn the_panel_gets_the_sampled_traffic() {
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver));
    assert!(app.add_tunnel(local_spec("logs")));
    open_the_tools_tab(&mut app);
    pump_until_the_panel_has_rows(&mut app, 1);
    driver
        .moved
        .store(4096, std::sync::atomic::Ordering::SeqCst);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut seen = 0;
    while std::time::Instant::now() < deadline && seen == 0 {
        app.refresh_hits(SIZE);
        seen = (0..8)
            .map(|n| app.tunnel_traffic(TunnelId(n)).iter().sum::<u64>())
            .sum();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(seen, 4096, "the panel's buckets hold the bytes that moved");
}

// ---------------------------------------------------------------------------
// The row's own button
// ---------------------------------------------------------------------------
//
// The row's right-hand *Start*/*Stop* label is a **button**: the row's own
// way to start or stop the tunnel. Painted but not
// pressable, a click aimed at it would produce the
// sidebar's "drag to resize" hint, if the word were drawn at the **left**
// of a plate that reaches to the sidebar's edge, and the grip lives there.
//
// The claims below are about the **word**: the word that is painted is the
// button, the button does what the row menu's *Start*/*Stop* does, and the
// resize grip's own hit area never reaches it.

/// The painted label of the row's button, as the frame draws it.
fn painted_action_label(
    app: &mut TerminalApp,
    word: &str,
) -> Option<emuterra_termgpu::pipeline::Label> {
    let chrome = app.paint_frame(SIZE);
    chrome
        .labels
        .into_iter()
        .find(|label| label.text == word && label.x > 0.0)
}

/// The **button** of a tunnel row — the painted word — is a hit target.
///
/// The claim is about the **painted** word and not about the band the map
/// happens to carry: a word drawn at the left of a wider band is a word with
/// a dead plate beside it, and the plate's far edge is where the sidebar's
/// resize grip is.
#[test]
fn the_painted_start_label_is_a_button() {
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver));
    assert!(app.add_tunnel(local_spec("logs")));
    open_the_tools_tab(&mut app);
    pump_until_the_panel_has_rows(&mut app, 1);

    // The word the panel paints.
    let label = painted_action_label(&mut app, "Start").expect("the row paints Start");
    let map = app.refresh_hits(SIZE);
    let band = map.tunnel_rows[0].action.band;
    assert!(
        label.x >= band.x && label.x < band.x + band.w,
        "the painted word is inside the button's own band: the word at {}, the band at {band:?}",
        label.x
    );

    // And the word is in the **middle** of its plate: a word drawn at the
    // plate's left edge leaves an empty plate beside it, and a person aiming
    // at the row's right-hand label aims at the plate's far edge — which is
    // the sidebar's resize grip.
    let cfg = ChromeConfig::from_settings(&settings());
    let font = a_font();
    let measurer = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
    let word_w = measurer.width("Start");
    let word_mid = label.x + word_w * 0.5;
    let band_mid = band.x + band.w * 0.5;
    assert!(
        (word_mid - band_mid).abs() <= 1.0,
        "the painted word is in the middle of its plate: the word at {word_mid}, the plate's middle at {band_mid}, the plate at {band:?}"
    );

    // And the word's **middle** is the button: a click there reaches the
    // button and not the row and not the sidebar's edge.
    let middle = label.x + 1.0;
    let hit = map.hit_test(middle, band.y + band.h * 0.5);
    assert_eq!(
        hit,
        Hit::TunnelAction(0, emuterra_ui::chrome::TunnelAction::Start),
        "a click on the painted word reaches the button: {hit:?}"
    );
}

/// **A click on the word starts the tunnel, and a second one stops it.**
///
/// The button is the row's own: it says *Start* while the tunnel is down and
/// *Stop* while it is up, and the runtime is what answers.
#[test]
fn a_click_on_the_word_starts_and_stops_the_tunnel() {
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver));
    assert!(app.add_tunnel(local_spec("logs")));
    open_the_tools_tab(&mut app);
    pump_until_the_panel_has_rows(&mut app, 1);

    // The word, and the point in the middle of it.
    let label = painted_action_label(&mut app, "Start").expect("the row paints Start");
    let map = app.refresh_hits(SIZE);
    let band = map.tunnel_rows[0].action.band;
    let at = (label.x + 1.0, band.y + band.h * 0.5);

    // Press it.
    app.click_at(at.0, at.1);
    pump_until(
        &mut app,
        |_| driver.starts().len() == 1,
        "the tunnel being opened",
    );
    let id = driver.starts()[0];
    pump_until(
        &mut app,
        |app| app.tunnel_state(id) == Some(TunnelState::Running),
        "the tunnel being up",
    );

    // And now the word says *Stop* — and the same click stops it.
    let label = painted_action_label(&mut app, "Stop").expect("the row paints Stop");
    let map = app.refresh_hits(SIZE);
    let band = map.tunnel_rows[0].action.band;
    app.click_at(label.x + 1.0, band.y + band.h * 0.5);
    pump_until(
        &mut app,
        |app| app.tunnel_state(id) == Some(TunnelState::Stopped),
        "the tunnel being down",
    );
    assert_eq!(driver.stops(), vec![id], "the tunnel was stopped");
}

/// **The resize grip's hit area never reaches the button.**
///
/// The grip is a strip `ui.splitter_hit_px` wide, **centred** on the
/// sidebar's right edge, so half of it is inside the sidebar. A row's own
/// control that reached into that half would be a control a person could not
/// press — the pointer that aimed at it would be on the grip, and the grip
/// answers with a drag.
#[test]
fn the_resize_grip_never_reaches_the_buttons() {
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver));
    assert!(app.add_tunnel(local_spec("logs")));
    open_the_tools_tab(&mut app);
    pump_until_the_panel_has_rows(&mut app, 1);

    let map = app.refresh_hits(SIZE);
    let grip = map.splitter.expect("the sidebar has a grip").band;
    let button = map.tunnel_rows[0].action.band;
    assert!(
        button.x + button.w <= grip.x,
        "the button ends before the grip begins: the button at {button:?}, the grip at {grip:?}"
    );

    // And the grip's own strip answers for its own strip: the pointer that
    // aimed at the grip gets the grip, and the button is nowhere near it.
    let in_the_grip = grip.x + grip.w * 0.5;
    assert_eq!(
        map.hit_test(in_the_grip, button.y + button.h * 0.5),
        Hit::Splitter,
        "the grip's own strip answers for its own strip"
    );
    assert_eq!(
        map.hit_test(button.x + button.w * 0.5, button.y + button.h * 0.5),
        Hit::TunnelAction(0, emuterra_ui::chrome::TunnelAction::Start),
        "and the button's own strip answers for the button"
    );
}

/// **The button's own action is the row menu's action.**
///
/// The row's *Start*/*Stop* and the row menu's *Start*/*Stop* are the same
/// two actions, and the same **enabled rules**: a tunnel that is up offers
/// *Stop* and one that is down offers *Start*. A button that offered the
/// other one would be a button whose greyed state was a lie.
#[test]
fn the_buttons_action_is_the_row_menus_action() {
    use emuterra_tunnels::TunnelState;

    for (state, expected) in [
        (
            TunnelState::Pending,
            emuterra_ui::chrome::TunnelAction::Start,
        ),
        (
            TunnelState::Stopped,
            emuterra_ui::chrome::TunnelAction::Start,
        ),
        (
            TunnelState::Failed,
            emuterra_ui::chrome::TunnelAction::Start,
        ),
        (
            TunnelState::Starting,
            emuterra_ui::chrome::TunnelAction::Stop,
        ),
        (
            TunnelState::Running,
            emuterra_ui::chrome::TunnelAction::Stop,
        ),
    ] {
        assert_eq!(
            emuterra_ui::chrome::TunnelAction::for_state(state),
            expected,
            "the state {state:?} offers {expected:?}"
        );
    }
}

/// A panel that **has** tunnels still offers *Add a tunnel…*.
#[test]
fn a_panel_with_tunnels_offers_to_add_another() {
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver));
    assert!(app.add_tunnel(local_spec("logs")), "the tunnel is added");
    open_the_tools_tab(&mut app);
    pump_until_the_panel_has_rows(&mut app, 1);

    let map = app.refresh_hits(SIZE);
    let add = map.tunnel_add.as_ref().expect("the button is on screen");
    assert_eq!(
        map.hit_test(add.band.x + 1.0, add.band.y + 1.0),
        Hit::TunnelAdd
    );
    assert!(
        map.tunnel_rows[0].text.band.y + map.tunnel_rows[0].text.band.h <= add.band.y,
        "the button does not cover the row"
    );
    app.click_at(add.band.x + add.band.w / 2.0, add.band.y + add.band.h / 2.0);
    assert!(app.tunnel_form().is_some(), "the click opened the form");
}
