//! The **tunnels panel's rows**: the **reorder** and the **bookmark's**
//! tunnels that start with their session.
//!
//! ## What these tests are about
//!
//! * `the_keyboard_moves_a_row_and_the_order_is_saved` — `Alt+Down` moves the
//!   focused row to another place, the strip says which row moved, and the
//!   order is **written back** to `tunnels.toml`.
//! * `the_pointer_drags_a_row_to_another_place` — the same move with the
//!   pointer: a row that is dragged to another row is moved there.
//! * `the_bookmarks_tunnels_start_with_the_session` — the tunnels of a
//!   bookmark are raised when the session that bookmark opens, and the panel
//!   lists them.
//! * `a_tunnel_that_did_not_start_is_said` — a tunnel of the bookmark that
//!   cannot run is **said** on the strip: it is not a silent absence.
//!
//! ## The driver is a **fake**
//!
//! The tunnel has to open **somewhere**: the fake opens nothing and remembers
//! every tunnel it was asked to open, so the test says "the tunnel is up" and
//! the runtime believes it. **No host, no network**.

use std::sync::{Arc, Mutex};

use emuterra_core::tunnel_runtime::{Reporter, TunnelDriver};
use emuterra_core::tunnels::TunnelFailure;
use emuterra_session::bookmarks::{Bookmark, BookmarkStore, TunnelSpec as StoredTunnel};
use emuterra_session::Settings;
use emuterra_termcore::{Key, KeyCode};
use emuterra_termgpu::RenderMetrics;
use emuterra_tunnels::{BoxFuture, TunnelId, TunnelKind, TunnelSpec};
use emuterra_ui::app::{TerminalApp, TunnelSetup};
use emuterra_ui::chrome::{ChromeConfig, Hit, SideTab};
use emuterra_ui::tunnel_form::TunnelStorePaths;

// ---------------------------------------------------------------------------
// The fake driver
// ---------------------------------------------------------------------------

/// A driver that opens nothing and remembers everything.
#[derive(Default)]
struct FakeDriver {
    /// The tunnels the driver was asked to open, in order.
    starts: Mutex<Vec<TunnelId>>,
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

    fn stop(self: Arc<Self>, _id: TunnelId) {}
}

// ---------------------------------------------------------------------------
// The fixtures
// ---------------------------------------------------------------------------

/// The window size the tests give the app a frame at.
const SIZE: (u32, u32) = (1200, 800);

fn settings() -> Settings {
    Settings::default()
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
fn an_app(driver: Arc<FakeDriver>, store: Option<TunnelStorePaths>) -> TerminalApp {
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
        store,
    })
}

/// A store in a temporary directory — the file the tunnels are written to.
fn a_store(dir: &tempfile::TempDir) -> TunnelStorePaths {
    TunnelStorePaths {
        tunnels_file: dir.path().join("tunnels.toml"),
        settings_file: dir.path().join("settings.toml"),
    }
}

/// The store over the temporary directory — what the **file** holds.
fn the_store(paths: &TunnelStorePaths) -> emuterra_session::tunnels_file::TunnelStore {
    emuterra_session::tunnels_file::TunnelStore::with_settings(
        paths.tunnels_file.clone(),
        paths.settings_file.clone(),
    )
}

/// A tunnel of the **stored** shape — the one `tunnels.toml` holds.
fn stored(name: &str, port: u16, autostart: bool) -> StoredTunnel {
    StoredTunnel {
        name: name.to_string(),
        kind: "local".to_string(),
        bind: "127.0.0.1".to_string(),
        local_port: port,
        remote_host: "127.0.0.1".to_string(),
        remote_port: 5432,
        autostart,
        label: name.to_string(),
        exit_on_failure: false,
        gateway_ports: false,
        socks_user: String::new(),
        passthrough: Default::default(),
    }
}

/// A tunnel of the **running** shape — the one the runtime holds.
fn running(name: &str, port: u16) -> TunnelSpec {
    TunnelSpec::new(name, TunnelKind::Local, "web-1")
        .with_bind("127.0.0.1")
        .with_port(port)
        .with_target("127.0.0.1", 5432)
}

/// Opens the **Tools** tab and gives the app the frame the tab produced.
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

/// The names of the tunnels in the **file**, in the file's order.
fn the_file_order(paths: &TunnelStorePaths) -> Vec<String> {
    the_store(paths)
        .tunnels()
        .expect("the tunnels file is readable")
        .iter()
        .map(|tunnel| tunnel.name.clone())
        .collect()
}

/// `Alt+Down`, as the window's own key map builds it.
fn alt_down() -> Key {
    Key {
        code: KeyCode::Down,
        shift: false,
        ctrl: false,
        alt: true,
    }
}

/// `Alt+Up`, as the window's own key map builds it.
fn alt_up() -> Key {
    Key {
        code: KeyCode::Up,
        shift: false,
        ctrl: false,
        alt: true,
    }
}

// ---------------------------------------------------------------------------
// The tests
// ---------------------------------------------------------------------------

/// **The keyboard moves a row, and the order is saved.**
///
/// The row that moves is the focused one, the strip says which row it was,
/// and the **file** keeps the order: an arrangement that is gone when the
/// window closes is not an arrangement.
#[test]
fn the_keyboard_moves_a_row_and_the_order_is_saved() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let paths = a_store(&dir);
    let store = the_store(&paths);
    store
        .save_tunnel(stored("one", 8080, false))
        .expect("the tunnel");
    store
        .save_tunnel(stored("two", 8081, false))
        .expect("the tunnel");

    let mut app = an_app(FakeDriver::new(), Some(paths.clone()));
    assert!(app.add_tunnel(running("one", 8080)), "the tunnel is added");
    assert!(app.add_tunnel(running("two", 8081)), "the tunnel is added");
    open_the_tools_tab(&mut app);
    pump_until(
        &mut app,
        |app| app.tunnel_rows().len() == 2,
        "the panel's two rows",
    );
    assert_eq!(app.tunnel_order(), vec!["one", "two"], "the file's order");

    // The **first** row is focused — a click gives the panel the keyboard.
    let map = app.refresh_hits(SIZE);
    let row = map.tunnel_rows[0].text.band;
    app.click_at(row.x + 1.0, row.y + 1.0);

    // `Alt+Down` moves it down.
    app.press(alt_down());
    assert_eq!(
        app.tunnel_order(),
        vec!["two", "one"],
        "the row is under the other one"
    );
    assert!(
        app.note().contains("one"),
        "the strip says which row moved: {}",
        app.note()
    );

    // And the **file** keeps the order.
    assert_eq!(
        the_file_order(&paths),
        vec!["two", "one"],
        "the order is written back"
    );

    // And back again.
    app.press(alt_up());
    assert_eq!(app.tunnel_order(), vec!["one", "two"], "the row is back");
    assert_eq!(
        the_file_order(&paths),
        vec!["one", "two"],
        "and so is the file"
    );
}

/// **The pointer drags a row to another place.**
///
/// The same move as the keyboard's: a row that is dragged onto another row
/// is moved there, and the order is written back.
#[test]
fn the_pointer_drags_a_row_to_another_place() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let paths = a_store(&dir);
    let store = the_store(&paths);
    store
        .save_tunnel(stored("one", 8080, false))
        .expect("the tunnel");
    store
        .save_tunnel(stored("two", 8081, false))
        .expect("the tunnel");

    let mut app = an_app(FakeDriver::new(), Some(paths.clone()));
    assert!(app.add_tunnel(running("one", 8080)), "the tunnel is added");
    assert!(app.add_tunnel(running("two", 8081)), "the tunnel is added");
    open_the_tools_tab(&mut app);
    pump_until(
        &mut app,
        |app| app.tunnel_rows().len() == 2,
        "the panel's two rows",
    );

    // The press on the **first** row starts the drag.
    let map = app.refresh_hits(SIZE);
    let first = map.tunnel_rows[0].text.band;
    let second = map.tunnel_rows[1].text.band;
    app.click_at(first.x + 1.0, first.y + 1.0);

    // The pointer moves to the **second** row, and the button comes up there.
    app.on_pointer_moved(second.x + 1.0, second.y + 1.0);
    app.on_button_released();

    assert_eq!(
        app.tunnel_order(),
        vec!["two", "one"],
        "the row was dragged to the other place"
    );
    assert_eq!(
        the_file_order(&paths),
        vec!["two", "one"],
        "the order is written back"
    );
}

/// **The bookmark's tunnels start with the session.**
///
/// The tunnels of a bookmark are raised when the session that bookmark opens,
/// and the panel lists them: they are the window's tunnels, and the panel is
/// where the window's tunnels are.
#[test]
fn the_bookmarks_tunnels_start_with_the_session() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let paths = a_store(&dir);
    let bookmarks = dir.path().join("bookmarks.toml");
    let store = BookmarkStore::with_settings(bookmarks.clone(), paths.settings_file.clone());
    store
        .upsert(Bookmark {
            name: "web-1".to_string(),
            hostname: "10.0.0.1".to_string(),
            tunnels: vec![stored("logs", 8080, true)],
            ..Bookmark::default()
        })
        .expect("the bookmark is written");

    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver), Some(paths.clone()));
    app = app.with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: dir.path().join("ssh_config"),
        bookmarks: bookmarks.clone(),
        settings_path: Some(paths.settings_file.clone()),
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
    });

    // The session opens — and the bookmark's tunnels come with it.
    assert!(
        app.start_bookmark_tunnels("web-1", 0),
        "the bookmark was found and its tunnels were raised"
    );
    pump_until(
        &mut app,
        |app| app.tunnel_rows().len() == 1,
        "the panel's one row",
    );
    assert!(
        app.tunnel_rows()[0].contains("logs"),
        "the panel lists the bookmark's tunnel: {:?}",
        app.tunnel_rows()
    );
    pump_until(
        &mut app,
        |_| driver.starts().len() == 1,
        "the tunnel being opened",
    );
    assert_eq!(
        driver.starts().len(),
        1,
        "the tunnel of the bookmark was opened: {:?}",
        driver.starts()
    );
}

/// **The tunnels that started are said.**
///
/// The strip says a tunnel that did **not** start, and it says the ones that
/// did: the bookmark's tunnels come up with the session, and a person who
/// cannot see that they are up cannot tell a working bookmark from a broken
/// one.
#[test]
fn the_tunnels_that_started_are_said() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let paths = a_store(&dir);
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver), Some(paths.clone()));

    let bookmark = Bookmark {
        name: "web-1".to_string(),
        hostname: "10.0.0.1".to_string(),
        // A port of its own: the tunnels are **real** listeners, and two tests
        // that bind the same port at the same time are one refused tunnel
        // between them.
        tunnels: vec![stored("logs", 8123, true)],
        ..Bookmark::default()
    };
    // The **pane's own identity**: the tunnels are the session's, and the
    // pane is what stops them. The identity is not the number 0 — it is
    // whatever the window's own numbering gave this pane.
    let owner = app.pane_id(0).expect("the window has a pane").0;
    assert!(
        app.autostart_bookmark_tunnels(&bookmark, owner),
        "the tunnels are handed to the runtime"
    );
    pump_until(
        &mut app,
        |app| !app.note().is_empty(),
        "the strip saying that the tunnel started",
    );
    assert!(
        app.note().contains("web-1"),
        "the strip names the bookmark: {}",
        app.note()
    );
}

/// **A tunnel that did not start is said.**
///
/// A bookmark may carry a tunnel that cannot run — a port of zero, a target
/// that is not there. The tunnel is **not** raised, and the strip says which
/// tunnel it was and why: a tunnel that did not start and said nothing is a
/// tunnel nobody can fix.
#[test]
fn a_tunnel_that_did_not_start_is_said() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let paths = a_store(&dir);
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver), Some(paths.clone()));

    // A tunnel of **port zero** cannot be run: the listener has no port.
    let bookmark = Bookmark {
        name: "web-1".to_string(),
        hostname: "10.0.0.1".to_string(),
        tunnels: vec![stored("broken", 0, true)],
        ..Bookmark::default()
    };
    assert!(
        app.autostart_bookmark_tunnels(&bookmark, 0),
        "the tunnels are handed to the runtime"
    );
    pump_until(
        &mut app,
        |app| !app.note().is_empty(),
        "the strip saying why the tunnel did not start",
    );
    assert!(
        app.note().contains("broken"),
        "the strip names the tunnel: {}",
        app.note()
    );
    assert!(
        driver.starts().is_empty(),
        "the tunnel was not opened: {:?}",
        driver.starts()
    );
}

/// **The stored tunnels are on the panel from the start.**
///
/// A tunnel nobody raised is not a tunnel that is gone: the file holds the
/// person's tunnels, and the panel shows every one of them — **stopped**,
/// because a tunnel that opens on its own is a tunnel nobody asked for.
#[test]
fn the_stored_tunnels_are_on_the_panel_at_the_start() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let paths = a_store(&dir);
    let store = the_store(&paths);
    // The **stored** shape the command line writes: the host the tunnel
    // rides is in the entry's own `host` key.
    let mut tunnel = stored("one", 8080, false);
    tunnel
        .passthrough
        .insert("host".to_string(), toml::Value::String("web-1".to_string()));
    store.save_tunnel(tunnel).expect("the tunnel");

    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver), Some(paths.clone()));
    open_the_tools_tab(&mut app);
    pump_until(
        &mut app,
        |app| app.tunnel_rows().len() == 1,
        "the stored tunnel's row",
    );
    assert!(
        app.tunnel_rows()[0].contains("one"),
        "the row is the stored tunnel: {:?}",
        app.tunnel_rows()
    );
    assert!(
        driver.starts().is_empty(),
        "a stored tunnel is not opened on its own: {:?}",
        driver.starts()
    );
    assert_eq!(
        app.tunnel_order(),
        vec!["one"],
        "the file's order is the panel's order"
    );
}
