//! **Journey 7** — a person adds a **tunnel**, starts it, watches it, stops it
//! and deletes it.
//!
//! ## What the day looks like
//!
//! 1. the person opens the **Tools** panel and adds a **local** tunnel;
//! 2. the tunnel is on the panel, and the **file** holds it;
//! 3. the person presses the row's **Start** — the tunnel runs, and the status
//!    strip counts it;
//! 4. the tunnel **carries traffic**, and the panel's sparkline has the
//!    samples;
//! 5. the person presses the row's **Stop**, and the tunnel is down;
//! 6. the person deletes the row, and the file does not hold it any more.
//!
//! ## What is measured
//!
//! The file is read through the **store** (the file the command line reads
//! too), the row is read off the window's own **model**, and the traffic is
//! read off the panel's own **samples**.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_core::tunnel_runtime::{Reporter, TunnelDriver};
use emuterra_core::tunnels::TunnelFailure;
use emuterra_session::Settings;
use emuterra_termcore::{Key, KeyCode};
use emuterra_tunnels::{BoxFuture, TunnelId, TunnelSpec};
use emuterra_ui::app::{Bindings, TerminalApp, TunnelSetup};
use emuterra_ui::chrome::{bottom_bar_texts, ChromeConfig, Hit, SideTab};
use emuterra_ui::context_menu::ContextAction;
use emuterra_ui::tunnel_form::TunnelStorePaths;

/// The size the window is drawn at.
const WINDOW: (u32, u32) = (1200, 800);

/// The name the person gives the tunnel.
const NAME: &str = "logs";

/// The host the tunnel rides.
const HOST: &str = "web-1";

/// Where the traffic goes.
const TARGET: &str = "127.0.0.1";

/// The port the traffic goes to.
const TARGET_PORT: &str = "5432";

/// How long the window may take to reach an awaited state.
const BOUND: Duration = Duration::from_secs(10);

/// How long one poll waits.
const POLL: Duration = Duration::from_millis(5);

// ---------------------------------------------------------------------------
// The fake driver
// ---------------------------------------------------------------------------

/// A driver that opens nothing and remembers everything — and counts the bytes
/// the tunnel would have moved, so the panel's sparkline has samples.
#[derive(Default)]
struct FakeDriver {
    starts: Mutex<Vec<TunnelId>>,
    stops: Mutex<Vec<TunnelId>>,
    /// The bytes each tunnel has moved so far.
    totals: Mutex<Vec<(TunnelId, u64)>>,
}

impl FakeDriver {
    fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn starts(&self) -> Vec<TunnelId> {
        self.starts.lock().expect("the driver's lock").clone()
    }

    fn stops(&self) -> Vec<TunnelId> {
        self.stops.lock().expect("the driver's lock").clone()
    }

    /// Says that the tunnel `id` moved `bytes` more bytes.
    fn moved(&self, id: TunnelId, bytes: u64) {
        let mut totals = self.totals.lock().expect("the driver's lock");
        match totals.iter_mut().find(|(other, _)| *other == id) {
            Some((_, total)) => *total += bytes,
            None => totals.push((id, bytes)),
        }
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
        self.totals.lock().expect("the driver's lock").clone()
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

/// The window, its driver and the file the tunnels are written to.
fn a_window(driver: Arc<FakeDriver>, store: Option<TunnelStorePaths>) -> TerminalApp {
    let settings = Settings::default();
    let mut app = TerminalApp::with_session(
        "tunnels",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_tunnel_setup(TunnelSetup {
        settings,
        driver,
        store,
    });
    app.refresh_hits(WINDOW);
    app
}

/// A named key, as the window's own key map builds it.
fn named(name: winit::keyboard::NamedKey) -> Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(name),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// Presses a key through the window's own door and carries out what it means.
fn press(app: &mut TerminalApp, key: Key) {
    if let Some(action) = app.press(key) {
        app.apply(action);
    }
}

/// Types into the field the form has the keyboard in.
fn type_into(app: &mut TerminalApp, word: &str) {
    for character in word.chars() {
        assert!(
            app.press(Key {
                code: KeyCode::Char(character),
                ctrl: false,
                shift: false,
                alt: false,
            })
            .is_none(),
            "the page took the key"
        );
    }
}

/// Presses the button of the open panel with that key.
fn press_button(app: &mut TerminalApp, key: &str) {
    let ordinal = app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, k)| k == key)
        .unwrap_or_else(|| {
            panic!(
                "the panel draws a `{key}` button: {:?}",
                app.modal_buttons()
            )
        })
        .0;
    assert_eq!(
        app.modal_button_press(ordinal).as_deref(),
        Some(key),
        "the press answers with the button's key"
    );
}

/// Ticks until `ready` says yes, and says what was waited for when it does not.
fn wait_for(app: &mut TerminalApp, what: &str, ready: impl Fn(&TerminalApp) -> bool) {
    let deadline = Instant::now() + BOUND;
    loop {
        app.tick();
        app.refresh_hits(WINDOW);
        if ready(app) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{what} within {BOUND:?}; the note is {:?} and the rows are {:?}",
            app.note(),
            app.tunnel_rows()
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

/// The centre of the tunnel row's **action** button, from the window's own hit
/// map.
fn row_action(app: &mut TerminalApp, index: usize) -> (f32, f32) {
    let map = app.refresh_hits(WINDOW);
    let spot = map
        .tunnel_rows
        .get(index)
        .unwrap_or_else(|| panic!("the panel has a row {index}: {:?}", map.tunnel_rows));
    let band = spot.action.band;
    (band.x + band.w * 0.5, band.y + band.h * 0.5)
}

// ---------------------------------------------------------------------------
// The journey
// ---------------------------------------------------------------------------

/// The whole day, in one test: **a tunnel a person starts and stops**.
#[test]
fn a_person_adds_a_tunnel_starts_it_watches_it_stops_it_and_deletes_it() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let tunnels_file = dir.path().join("tunnels.toml");
    let settings_file = dir.path().join("settings.toml");
    let driver = FakeDriver::new();
    let mut app = a_window(
        Arc::clone(&driver),
        Some(TunnelStorePaths {
            tunnels_file: tunnels_file.clone(),
            settings_file: settings_file.clone(),
        }),
    );
    let store = emuterra_session::tunnels_file::TunnelStore::with_settings(
        tunnels_file.clone(),
        settings_file,
    );
    let mut step = 0;

    // -- 1. the person opens the Tools panel ---------------------------------
    step += 1;
    println!("STEP {step}: the person opens the Tools panel");
    let tab = side_tab(&mut app, SideTab::Tools);
    assert_eq!(
        app.click_at(tab.0, tab.1),
        Hit::SideTab(SideTab::Tools),
        "the click landed on another target"
    );
    assert_eq!(app.side_tab(), SideTab::Tools, "the panel is open");

    // -- 2. and adds a local tunnel ------------------------------------------
    step += 1;
    println!("STEP {step}: the person adds a local tunnel");
    // A port of this test's own, so the *Add* does not meet a port another
    // test is holding.
    let port = emuterra_ui::tunnel_form::a_free_port().expect("a free loopback port");
    app.open_tunnel_form();
    // The **kind** is the first row and it is a choice, so the name is the
    // second one.
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown));
    type_into(&mut app, NAME);
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown));
    type_into(&mut app, HOST);
    // The bind is the schema's own default, and the port is the free one.
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown));
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown));
    type_into(&mut app, &port.to_string());
    // The **target**: the address and the port the traffic goes to.
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown));
    type_into(&mut app, TARGET);
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown));
    type_into(&mut app, TARGET_PORT);
    press_button(&mut app, emuterra_ui::tunnel_form::ADD);
    wait_for(&mut app, "the tunnel did not reach the panel", |app| {
        app.tunnel_rows().len() == 1
    });

    // -- 3. the panel and the file hold the same tunnel ----------------------
    step += 1;
    println!("STEP {step}: the panel and the file hold the same tunnel");
    let row = app.tunnel_rows()[0].clone();
    assert!(row.contains(NAME), "the row names the tunnel: {row:?}");
    assert!(
        row.contains(&format!("127.0.0.1:{port}")),
        "the row holds the bind and the port: {row:?}"
    );
    assert!(
        row.contains(&format!("{TARGET}:{TARGET_PORT}")),
        "and the target the traffic goes to: {row:?}"
    );
    let stored = store.tunnels().expect("the tunnels file is readable");
    assert_eq!(stored.len(), 1, "the file holds the tunnel: {stored:?}");
    assert_eq!(stored[0].name, NAME, "the name is the person's own");
    assert_eq!(stored[0].kind, "local", "the kind is the model's own word");
    assert_eq!(
        stored[0].bind, "127.0.0.1",
        "the bind is the schema's default"
    );
    assert_eq!(
        stored[0].local_port, port,
        "the port is the one that was typed"
    );
    assert_eq!(stored[0].remote_host, TARGET, "the target's address");
    assert_eq!(stored[0].remote_port, 5432, "the target's port");
    assert_eq!(
        stored[0]
            .passthrough
            .get("host")
            .and_then(|value| value.as_str()),
        Some(HOST),
        "the host the tunnel rides is written down: {:?}",
        stored[0].passthrough
    );

    // -- 4. the person starts the tunnel -------------------------------------
    step += 1;
    println!("STEP {step}: the person starts the tunnel");
    let id = TunnelId(1);
    let start = row_action(&mut app, 0);
    assert_eq!(
        app.click_at(start.0, start.1),
        Hit::TunnelAction(0, emuterra_ui::chrome::TunnelAction::Start),
        "the click landed on another target"
    );
    wait_for(&mut app, "the tunnel did not start", |app| {
        app.tunnel_state(id) == Some(emuterra_tunnels::TunnelState::Running)
    });
    assert_eq!(driver.starts(), vec![id], "the tunnel was opened once");
    let row = app.tunnel_rows()[0].clone();
    assert!(
        row.contains("running"),
        "the row says the tunnel is running: {row:?}"
    );
    assert_eq!(
        app.status_strip("12:00").tunnels,
        1,
        "the status strip counts the running tunnel"
    );
    let (_, right) = bottom_bar_texts(&app.status_strip("12:00"));
    assert!(
        right.contains(&"tunnels: 1".to_string()),
        "and the strip says so in words: {right:?}"
    );

    // -- 5. the tunnel carries traffic ---------------------------------------
    step += 1;
    println!("STEP {step}: the tunnel carries traffic");
    driver.moved(id, 4096);
    wait_for(&mut app, "the traffic never reached the panel", |app| {
        !app.tunnel_traffic(id).is_empty()
    });
    let traffic = app.tunnel_traffic(id);
    assert!(
        traffic.iter().any(|bucket| *bucket > 0),
        "the sparkline has a second with traffic in it: {traffic:?}"
    );

    // -- 6. the person stops the tunnel --------------------------------------
    step += 1;
    println!("STEP {step}: the person stops the tunnel");
    let stop = row_action(&mut app, 0);
    assert_eq!(
        app.click_at(stop.0, stop.1),
        Hit::TunnelAction(0, emuterra_ui::chrome::TunnelAction::Stop),
        "the click landed on another target"
    );
    wait_for(&mut app, "the tunnel did not stop", |app| {
        app.tunnel_state(id) == Some(emuterra_tunnels::TunnelState::Stopped)
    });
    assert_eq!(driver.stops(), vec![id], "the tunnel was stopped once");
    assert_eq!(
        app.status_strip("12:00").tunnels,
        0,
        "the status strip counts no running tunnel"
    );

    // -- 7. the person deletes the row ---------------------------------------
    step += 1;
    println!("STEP {step}: the person deletes the row");
    let map = app.refresh_hits(WINDOW);
    let band = map.tunnel_rows[0].text.band;
    assert!(
        app.on_button(
            emuterra_ui::mouse::Button::Right,
            (band.x + 4.0, band.y + band.h / 2.0)
        ),
        "the right click opened the row's menu"
    );
    app.run_context_action(ContextAction::TunnelDelete);
    wait_for(&mut app, "the row did not leave the panel", |app| {
        app.tunnel_rows().is_empty()
    });
    assert!(
        store
            .tunnels()
            .expect("the tunnels file is readable")
            .is_empty(),
        "and the file does not hold the tunnel any more"
    );

    println!("JOURNEY 7: {step} steps, and the tunnel is gone again");
}
