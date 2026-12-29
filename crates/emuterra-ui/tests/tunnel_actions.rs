//! The **tunnels' actions**.
//!
//! ## What these tests are about
//!
//! * `the_menu_row_and_the_chord_open_the_same_panel` — *Tools → Port
//!   forwarding…* and `Ctrl+Shift+U` open **one** panel: the *Tools* side tab,
//!   where the tunnels of this window are.
//! * `the_panel_asks_before_a_bind_outside_the_loopback` — a tunnel that would
//!   listen outside the loopback is **asked about** before it starts, and it
//!   starts only because the person said so.
//! * `a_taken_port_asks_and_change_port_retries` — a port that is taken is a
//!   question with three answers, and *Use this port* tries again with a free
//!   one.
//! * `a_new_tunnel_is_written_to_the_file` — the tunnel the form describes is
//!   written to `tunnels.toml`, in the shape the command line writes.
//! * `the_help_window_names_the_tunnels_chord_as_bound` — the help panel says
//!   the tunnels' chord is **bound**, and prints this person's chord.
//!
//! ## The driver is a **fake**
//!
//! Because the tunnel has to open **somewhere**: the fake opens nothing and
//! remembers every tunnel it was asked to open, so the test says "the tunnel
//! is up" and the runtime believes it. **No host, no network** — and the port
//! the tests need is a **loopback** listener of the test's own.

use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use emuterra_core::tunnel_runtime::{Reporter, TunnelDriver};
use emuterra_core::tunnels::TunnelFailure;
use emuterra_session::Settings;
use emuterra_termcore::{Key, KeyCode};
use emuterra_termgpu::RenderMetrics;
use emuterra_tunnels::{BoxFuture, TunnelId, TunnelKind, TunnelSpec};
use emuterra_ui::app::{Action, TerminalApp, TunnelSetup};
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
    /// The tunnels the driver was asked to stop, in order.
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

/// The `Ctrl+Shift+U` chord, as the window's own key map builds it.
fn the_chord() -> Key {
    Key {
        code: KeyCode::Char('U'),
        shift: true,
        ctrl: true,
        alt: false,
    }
}

/// A named key, as the window's own key map builds it.
fn named(name: winit::keyboard::NamedKey) -> Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(name),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// Types a word into the focused field of the open panel.
fn type_into(app: &mut TerminalApp, word: &str) {
    for character in word.chars() {
        assert!(
            app.press(typed(character)).is_none(),
            "the page took the key"
        );
    }
}

/// One character, as the window's own key map builds it.
fn typed(character: char) -> Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Character(character.to_string().into()),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// The ordinal of a button of the open panel, by its key.
fn button(app: &TerminalApp, key: &str) -> usize {
    app.modal_buttons()
        .into_iter()
        .find(|(_, _, k)| k == key)
        .unwrap_or_else(|| panic!("the panel draws a `{key}` button"))
        .0
}

/// Presses a button of the open panel.
fn press(app: &mut TerminalApp, key: &str) {
    let ordinal = button(app, key);
    assert_eq!(
        app.modal_button_press(ordinal).as_deref(),
        Some(key),
        "the press answers with the button's key"
    );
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

/// The tunnel form's Add is disabled while a field is missing and the foot
/// says which one; typing updates both in the same frame.
#[test]
fn the_tunnel_form_disables_add_and_says_which_field_is_missing() {
    use emuterra_ui::modal::ModalRow;
    let dir = tempfile::tempdir().expect("a temporary directory");
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver), Some(a_store(&dir)));
    app.open_tunnel_form();
    let add_enabled = |app: &TerminalApp| -> bool {
        app.modal_rows()
            .iter()
            .find_map(|row| match row {
                ModalRow::Buttons { buttons, .. } => buttons
                    .iter()
                    .find(|b| b.key == emuterra_ui::tunnel_form::ADD)
                    .map(|b| b.enabled),
                _ => None,
            })
            .expect("the Add button")
    };
    assert!(!add_enabled(&app), "the empty form cannot add");
    assert_eq!(
        app.modal_footer_status(),
        Some(emuterra_session::tr!("tunnel-form.no-name").as_str()),
        "the foot names the missing name"
    );
    // The kind select is first; the name is the next row.
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    type_into(&mut app, "logs");
    assert_eq!(
        app.modal_footer_status(),
        Some(emuterra_session::tr!("tunnel-form.no-session").as_str()),
        "typing the name moves the note to the next missing field"
    );
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    type_into(&mut app, "web-1");
    assert_eq!(
        app.modal_footer_status(),
        Some(emuterra_session::tr!("tunnel-form.no-port").as_str()),
        "the next missing field is the port"
    );
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    type_into(&mut app, "8080");
    assert_eq!(
        app.modal_footer_status(),
        Some(emuterra_session::tr!("tunnel-form.no-target").as_str()),
        "the target host is still missing"
    );
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    type_into(&mut app, "127.0.0.1");
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    type_into(&mut app, "5432");
    assert!(add_enabled(&app), "a complete form enables Add");
    assert_eq!(app.modal_footer_status(), None, "nothing is missing");
}

/// A tunnel that listens **outside** the loopback.
fn exposed_spec(name: &str) -> TunnelSpec {
    TunnelSpec::new(name, TunnelKind::Local, "web-1")
        .with_bind("0.0.0.0")
        .with_port(8080)
        .with_target("127.0.0.1", 5432)
}

// ---------------------------------------------------------------------------
// The tests
// ---------------------------------------------------------------------------

/// **The menu row and the chord open the same panel.**
#[test]
fn the_menu_row_and_the_chord_open_the_same_panel() {
    // The row is in the `Tools` menu, and it is **built** — a row that is not
    // built is drawn disabled with the reason.
    let menu = emuterra_ui::menu_bar::menu("Tools").expect("the Tools menu");
    let row = menu
        .entries
        .iter()
        .find(|entry| entry.label_key == "menu-tools.port-forwarding")
        .expect("the menu has the row");
    assert!(row.disabled_reason().is_none(), "the row is built");
    assert_eq!(
        row.action,
        emuterra_ui::chrome::ChromeAction::OpenTunnels,
        "the row is the tunnels panel"
    );

    // The chord is `ui.tunnels_key`, and the row prints **this person's**
    // chord beside it.
    let settings = settings();
    let bindings = emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings");
    assert_eq!(
        emuterra_ui::menu_bar::Chord::Tunnels.text(&bindings),
        "Ctrl+Shift+U",
        "the row prints the chord the settings say"
    );
    assert!(
        bindings.tunnels.matches(&the_chord()),
        "and the window answers with it"
    );

    // The **menu row** opens the panel.
    let mut app = an_app(FakeDriver::new(), None);
    assert!(
        app.run_chrome_action_value("Tunnels…", row.action),
        "the row did not open the panel"
    );
    assert_eq!(
        app.side_tab(),
        SideTab::Tools,
        "the row opened the Tools tab"
    );

    // And the **chord** opens the **same** panel.
    let mut app = an_app(FakeDriver::new(), None);
    let action = app.press(the_chord()).expect("the chord means something");
    assert_eq!(
        action,
        Action::OpenTunnels,
        "the chord is the tunnels panel"
    );
    app.apply(action);
    assert_eq!(
        app.side_tab(),
        SideTab::Tools,
        "the chord opened the Tools tab"
    );
}

/// **The panel asks before a bind outside the loopback.**
#[test]
fn the_panel_asks_before_a_bind_outside_the_loopback() {
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver), None);
    assert!(
        app.add_tunnel(exposed_spec("logs")),
        "the tunnel is added to the runtime"
    );
    open_the_tools_tab(&mut app);
    pump_until(
        &mut app,
        |app| app.tunnel_rows().len() == 1,
        "the panel's one row",
    );

    // Press the row's *Start*.
    let map = app.refresh_hits(SIZE);
    let action = map.tunnel_rows[0].action.band;
    assert_eq!(
        map.tunnel_rows[0].action.hit,
        Hit::TunnelAction(0, emuterra_ui::chrome::TunnelAction::Start),
        "the button of a tunnel that is down starts it"
    );
    app.click_at(action.x + action.w / 2.0, action.y + action.h / 2.0);

    // The panel **asks**.
    let question = app
        .tunnel_question()
        .expect("the panel asks about the bind");
    assert!(
        matches!(
            question,
            emuterra_ui::tunnel_form::TunnelQuestion::Expose { .. }
        ),
        "the question is the exposure: {question:?}"
    );
    assert!(
        app.modal_is_open(),
        "the question is on screen — in a centred pop-up"
    );
    assert_eq!(
        app.modal_title(),
        emuterra_session::tr!(emuterra_ui::tunnel_form::EXPOSE_TITLE),
        "the panel is the expose question"
    );
    assert!(
        driver.starts().is_empty(),
        "the tunnel did not start before the answer: {:?}",
        driver.starts()
    );

    // And the answer starts it.
    press(&mut app, emuterra_ui::tunnel_form::CONFIRM);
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
}

/// **A taken port asks, and *change port* retries.**
#[test]
fn a_taken_port_asks_and_change_port_retries() {
    // A port that is **taken**: the test's own listener holds it.
    let taken = TcpListener::bind(("127.0.0.1", 0)).expect("a loopback listener");
    let port = taken.local_addr().expect("the address").port();

    let dir = tempfile::tempdir().expect("a temporary directory");
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver), Some(a_store(&dir)));

    // The form, filled in. The **kind** is the first row and it is a
    // `Select`, so the name is the second one.
    app.open_tunnel_form();
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    type_into(&mut app, "logs");
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    type_into(&mut app, "web-1");
    // The bind is the schema's own default, and the port is the taken one.
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    type_into(&mut app, &port.to_string());
    // The **target**: the address and the port the traffic goes to.
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    type_into(&mut app, "127.0.0.1");
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    type_into(&mut app, "5432");

    // *Add* — and the panel **asks**, because the port is taken.
    press(&mut app, emuterra_ui::tunnel_form::ADD);
    let question = app
        .tunnel_question()
        .expect("the panel asks about the port");
    match question {
        emuterra_ui::tunnel_form::TunnelQuestion::PortTaken { conflict } => {
            assert_eq!(conflict.port, port, "the question names the port");
        }
        other => panic!("the question is the port conflict: {other:?}"),
    }
    assert!(
        !dir.path().join("tunnels.toml").exists(),
        "nothing is written before the question is answered"
    );

    // *Use this port* — the port changes and the add is tried again. The
    // tunnel is written with the **free** port, and the form goes away with
    // the tunnel it made.
    press(&mut app, emuterra_ui::tunnel_form::CHANGE_PORT_KEY);
    let store = emuterra_session::tunnels_file::TunnelStore::with_settings(
        dir.path().join("tunnels.toml"),
        dir.path().join("settings.toml"),
    );
    let written = store.tunnels().expect("the tunnels file is readable");
    assert_eq!(written.len(), 1, "the tunnel is written: {written:?}");
    assert_ne!(
        written[0].local_port, port,
        "the tunnel has another port: {written:?}"
    );
    pump_until(
        &mut app,
        |app| app.tunnel_rows().len() == 1,
        "the tunnel being added",
    );
    assert_eq!(
        app.tunnel_rows().len(),
        1,
        "the tunnel is on the panel: {:?}",
        app.tunnel_rows()
    );
    assert!(
        dir.path().join("tunnels.toml").exists(),
        "the tunnel is written to the file"
    );
}

/// **A new tunnel is written to the file.**
#[test]
fn a_new_tunnel_is_written_to_the_file() {
    // A port of this test's own, not a fixed `8080`: *Add* probes the port with a
    // short bind, and a fixed number is probed by every other test (and every other
    // test process) at the same moment — a probe that meets another probe reads as
    // "the port is taken", the panel asks instead of writing, and the file is empty.
    let port = emuterra_ui::tunnel_form::a_free_port().expect("a free loopback port");
    let dir = tempfile::tempdir().expect("a temporary directory");
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver), Some(a_store(&dir)));

    app.open_tunnel_form();
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    type_into(&mut app, "logs");
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    type_into(&mut app, "web-1");
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    type_into(&mut app, &port.to_string());
    // The **target**: the address and the port the traffic goes to.
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    type_into(&mut app, "127.0.0.1");
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    type_into(&mut app, "5432");
    press(&mut app, emuterra_ui::tunnel_form::ADD);

    // The **file** holds the tunnel, in the shape the command line writes.
    let store = emuterra_session::tunnels_file::TunnelStore::with_settings(
        dir.path().join("tunnels.toml"),
        dir.path().join("settings.toml"),
    );
    let tunnels = store.tunnels().expect("the tunnels file is readable");
    assert_eq!(tunnels.len(), 1, "the file holds the tunnel: {tunnels:?}");
    let stored = &tunnels[0];
    assert_eq!(stored.name, "logs", "the name is the person's own");
    assert_eq!(stored.kind, "local", "the kind is the model's own word");
    assert_eq!(stored.bind, "127.0.0.1", "the bind is the schema's default");
    assert_eq!(
        stored.local_port, port,
        "the port is the one that was typed"
    );
    assert_eq!(
        stored
            .passthrough
            .get("host")
            .and_then(|value| value.as_str()),
        Some("web-1"),
        "the host the tunnel rides is written down: {:?}",
        stored.passthrough
    );

    // And the **runtime** has it too — the panel lists the tunnel the file
    // holds.
    pump_until(
        &mut app,
        |app| app.tunnel_rows().len() == 1,
        "the tunnel being added",
    );
    assert!(
        app.tunnel_rows()[0].contains("logs"),
        "the panel lists it: {:?}",
        app.tunnel_rows()
    );
}

/// **The help window names the tunnels' chord as bound.**
#[test]
fn the_help_window_names_the_tunnels_chord_as_bound() {
    let settings = settings();
    let bindings = emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings");
    let lines = emuterra_ui::help_page::binding_lines(&bindings);
    let line = lines
        .iter()
        .find(|line| line.contains("Tunnels panel"))
        .expect("the help names the tunnels panel");
    assert!(
        line.contains("Ctrl+Shift+U"),
        "the help prints this person's chord: {line}"
    );
    assert!(
        !line.contains("not built"),
        "the help does not promise a panel that is not there: {line}"
    );
}

/// An answer of the runtime that arrives while the window sits still
/// asks for a **whole frame** (`tick` answers `true`), so the sidebar row shows
/// *running* and not the stale *pending* over a hit map that already means
/// *Stop*.
#[test]
fn a_runtime_answer_while_idle_asks_for_a_frame() {
    let mut app = an_app(FakeDriver::new(), None);
    assert!(app.add_tunnel(
        TunnelSpec::new("t1", TunnelKind::Local, "web-1")
            .with_port(42555)
            .with_target("127.0.0.1", 42221)
    ));
    open_the_tools_tab(&mut app);
    // The row arrives, and the tick says so.
    let mut asked = false;
    for _ in 0..200 {
        asked |= app.tick();
        if !app.tunnel_rows().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(asked, "the new row asked for a frame");
    assert!(app.tunnel_rows()[0].contains("pending"));

    // Start: the runtime answers *running* later, while nothing else happens.
    let map = app.refresh_hits(SIZE);
    let start = map
        .tunnel_rows
        .first()
        .expect("the row has its action")
        .action
        .band;
    app.click_at(start.x + start.w / 2.0, start.y + start.h / 2.0);
    let mut asked = false;
    for _ in 0..400 {
        asked |= app.tick();
        if app.tunnel_rows()[0].contains("running") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(app.tunnel_rows()[0].contains("running"), "it is running");
    assert!(asked, "the change to running asked for a frame");
}

// ---------------------------------------------------------------------------
// Edit… and Delete… in the tunnel row's menu
// ---------------------------------------------------------------------------

/// A stored loopback tunnel on `port`, written to the app's file the way
/// `emt tunnel add` writes it, and added to the app's runtime.
fn a_stored_tunnel(
    app: &mut TerminalApp,
    dir: &tempfile::TempDir,
    name: &str,
    port: u16,
) -> emuterra_session::tunnels_file::TunnelStore {
    let store = emuterra_session::tunnels_file::TunnelStore::with_settings(
        dir.path().join("tunnels.toml"),
        dir.path().join("settings.toml"),
    );
    let mut passthrough = std::collections::BTreeMap::new();
    passthrough.insert("host".to_string(), toml::Value::String("web-1".to_string()));
    store
        .save_tunnel(emuterra_session::bookmarks::TunnelSpec {
            name: name.to_string(),
            kind: "local".to_string(),
            bind: "127.0.0.1".to_string(),
            local_port: port,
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
    assert!(app.add_tunnel(
        TunnelSpec::new(name, TunnelKind::Local, "web-1")
            .with_bind("127.0.0.1")
            .with_port(port)
            .with_target("127.0.0.1", 5432)
    ));
    open_the_tools_tab(app);
    pump_until(
        app,
        |app| app.tunnel_rows().len() == 1,
        "the panel's one row",
    );
    store
}

/// Starts the tunnel of row 0 through its *Start* button.
fn start_row_zero(app: &mut TerminalApp, driver: &FakeDriver) {
    let map = app.refresh_hits(SIZE);
    let action = map.tunnel_rows[0].action.band;
    app.click_at(action.x + action.w / 2.0, action.y + action.h / 2.0);
    pump_until(
        app,
        |app| {
            !driver.starts().is_empty()
                && app
                    .tunnel_state(TunnelId(1))
                    .is_some_and(|s| s == emuterra_tunnels::TunnelState::Running)
        },
        "the tunnel running",
    );
}

/// *Edit…* opens the add form **prefilled** with the stored entry; *Save* replaces
/// the entry (a rename removes the old name) and the runtime lists the new one.
#[test]
fn edit_opens_the_prefilled_form_and_save_replaces_the_entry() {
    let port = emuterra_ui::tunnel_form::a_free_port().expect("a free loopback port");
    let dir = tempfile::tempdir().expect("a temporary directory");
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver), Some(a_store(&dir)));
    let store = a_stored_tunnel(&mut app, &dir, "logs", port);

    assert!(app.open_tunnel_edit(0), "the edit form opened");
    let form = app.tunnel_form().expect("the form is there");
    assert!(form.is_editing());
    assert_eq!(form.name(), "logs");
    assert_eq!(form.session(), "web-1");
    assert_eq!(form.port(), Some(port));
    assert_eq!(
        app.modal_title(),
        emuterra_session::tr!(emuterra_ui::tunnel_form::EDIT_TITLE),
        "the page says it edits"
    );

    // Rename: focus the name row (one down from the kind row) and type.
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    type_into(&mut app, "2");
    press(&mut app, emuterra_ui::tunnel_form::ADD);

    let names: Vec<String> = store
        .tunnels()
        .expect("the file is readable")
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert_eq!(names, ["logs2"], "the entry was replaced: {names:?}");
    pump_until(
        &mut app,
        |app| {
            let rows = app.tunnel_rows();
            rows.len() == 1 && rows[0].contains("logs2")
        },
        "the renamed tunnel in the panel",
    );
}

/// Saving an edit of a **running** tunnel asks first, and the answer restarts it
/// with the new spec: the old listener is stopped and a new one is opened.
#[test]
fn saving_the_edit_of_a_running_tunnel_asks_and_restarts_it() {
    let port = emuterra_ui::tunnel_form::a_free_port().expect("a free loopback port");
    let dir = tempfile::tempdir().expect("a temporary directory");
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver), Some(a_store(&dir)));
    let store = a_stored_tunnel(&mut app, &dir, "logs", port);
    start_row_zero(&mut app, &driver);
    assert_eq!(driver.starts().len(), 1);

    assert!(app.open_tunnel_edit(0));
    press(&mut app, emuterra_ui::tunnel_form::ADD);
    assert!(
        matches!(
            app.tunnel_question(),
            Some(emuterra_ui::tunnel_form::TunnelQuestion::Restart { .. })
        ),
        "the save of a running tunnel asks: {:?}",
        app.tunnel_question()
    );
    assert_eq!(
        driver.starts().len(),
        1,
        "nothing restarted before the answer"
    );

    press(&mut app, emuterra_ui::tunnel_form::RESTART_CONFIRM_KEY);
    pump_until(
        &mut app,
        |_| driver.starts().len() == 2,
        "the tunnel being opened again",
    );
    assert_eq!(
        driver.stops(),
        [TunnelId(1)],
        "the old listener was stopped"
    );
    assert_eq!(store.tunnels().expect("readable").len(), 1);
}

/// *Delete…* removes the entry and its Undo notice restores the file and row.
#[test]
fn delete_removes_and_undo_restores_the_entry_and_the_row() {
    let port = emuterra_ui::tunnel_form::a_free_port().expect("a free loopback port");
    let dir = tempfile::tempdir().expect("a temporary directory");
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver), Some(a_store(&dir)));
    let store = a_stored_tunnel(&mut app, &dir, "logs", port);

    assert!(app.ask_delete_tunnel(0));
    assert!(store.tunnels().expect("readable").is_empty());
    pump_until(
        &mut app,
        |app| app.tunnel_rows().is_empty(),
        "the row leaving the panel",
    );
    assert!(app.undo_last_delete());
    assert_eq!(store.tunnels().expect("readable").len(), 1);
    pump_until(
        &mut app,
        |app| app.tunnel_rows().len() == 1,
        "Undo restores the row",
    );
}

/// Deleting a **running** tunnel stops it; Undo restores it as pending.
#[test]
fn delete_stops_a_running_tunnel_first() {
    let port = emuterra_ui::tunnel_form::a_free_port().expect("a free loopback port");
    let dir = tempfile::tempdir().expect("a temporary directory");
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver), Some(a_store(&dir)));
    let _store = a_stored_tunnel(&mut app, &dir, "logs", port);
    start_row_zero(&mut app, &driver);

    assert!(app.ask_delete_tunnel(0));
    pump_until(
        &mut app,
        |app| app.tunnel_rows().is_empty(),
        "the row leaving the panel",
    );
    assert_eq!(
        driver.stops(),
        [TunnelId(1)],
        "the running tunnel is stopped on removal"
    );
    assert!(app.undo_last_delete());
    pump_until(
        &mut app,
        |app| app.tunnel_rows().len() == 1,
        "Undo restores a pending tunnel",
    );
}

/// A tunnel that is **not** in the tunnels file (one that rides a bookmark) is
/// refused with the reason: Edit and Delete work on the file's entries.
#[test]
fn a_tunnel_that_is_not_in_the_file_cannot_be_edited_or_deleted_here() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver), Some(a_store(&dir)));
    assert!(app.add_tunnel(exposed_spec("ghost")));
    open_the_tools_tab(&mut app);
    pump_until(&mut app, |app| app.tunnel_rows().len() == 1, "the row");
    assert!(!app.open_tunnel_edit(0));
    assert!(!app.ask_delete_tunnel(0));
    assert!(app.note().contains("ghost"), "{}", app.note());
}

/// The indices of *Start* and *Stop* in the tunnel row's menu.
fn start_and_stop_rows() -> (usize, usize) {
    use emuterra_ui::context_menu::{ContextAction, Rows};
    let items = Rows::Tunnel.items();
    let at = |action| {
        items
            .iter()
            .position(|i| i.action == action)
            .expect("the row is in the menu")
    };
    (
        at(ContextAction::TunnelStart),
        at(ContextAction::TunnelStop),
    )
}

/// The row that would do nothing is greyed. *Start* on a running
/// tunnel and *Stop* on a stopped one were both enabled.
#[test]
fn the_tunnel_row_menu_greys_the_start_or_stop_that_does_nothing() {
    let port = emuterra_ui::tunnel_form::a_free_port().expect("a free loopback port");
    let dir = tempfile::tempdir().expect("a temporary directory");
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver), Some(a_store(&dir)));
    let _store = a_stored_tunnel(&mut app, &dir, "logs", port);
    let (start, stop) = start_and_stop_rows();
    let open_menu = |app: &mut TerminalApp| {
        let map = app.refresh_hits(SIZE);
        let band = map.tunnel_rows[0].text.band;
        assert!(app.on_button(
            emuterra_ui::mouse::Button::Right,
            (band.x + 4.0, band.y + band.h / 2.0)
        ));
        let disabled = app.context_disabled_rows().to_vec();
        assert!(app.menu_key(named(winit::keyboard::NamedKey::Escape)));
        disabled
    };
    // Stopped: Stop does nothing, Start does.
    let stopped = open_menu(&mut app);
    assert!(
        stopped.contains(&stop),
        "Stop is enabled on a stopped tunnel"
    );
    assert!(
        !stopped.contains(&start),
        "Start is disabled on a stopped tunnel"
    );
    // Running: the other way round.
    start_row_zero(&mut app, &driver);
    let running = open_menu(&mut app);
    assert!(
        running.contains(&start),
        "Start is enabled on a running tunnel"
    );
    assert!(
        !running.contains(&stop),
        "Stop is disabled on a running tunnel"
    );
}

/// A click on the Edit page's *Cancel* closes the page.
#[test]
fn a_click_on_the_edit_pages_cancel_closes_it() {
    let port = emuterra_ui::tunnel_form::a_free_port().expect("a free loopback port");
    let dir = tempfile::tempdir().expect("a temporary directory");
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver), Some(a_store(&dir)));
    let store = a_stored_tunnel(&mut app, &dir, "logs", port);
    start_row_zero(&mut app, &driver);
    assert!(app.open_tunnel_edit(0), "the edit form opened");
    let cancel = app
        .modal_buttons()
        .iter()
        .find(|(_, _, key)| key == "cancel")
        .map(|(ordinal, _, _)| *ordinal)
        .expect("Cancel is on the page");
    let map = app.refresh_hits(SIZE);
    let spot = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalButton(cancel))
        .expect("Cancel is a target");
    let hit = app.click_at(
        spot.band.x + spot.band.w / 2.0,
        spot.band.y + spot.band.h / 2.0,
    );
    assert_eq!(hit, Hit::ModalButton(cancel));
    assert!(
        !app.modal_is_open() && app.tunnel_form().is_none(),
        "the Edit pop-up is still open after a click on Cancel"
    );
    assert_eq!(
        store.tunnels().expect("readable").len(),
        1,
        "nothing changed"
    );
}

// ── The session's own forwards ──────────────────────────────

/// The **forwards of a configuration**, as the connect hands them over: the
/// directives, each with the place it was written.
fn a_forward_directive(value: &str) -> emuterra_sshconf::forwards::ForwardDirective {
    emuterra_sshconf::forwards::ForwardDirective::in_file(
        emuterra_sshconf::forwards::ForwardKind::Local,
        value,
        std::path::PathBuf::from("config"),
        7,
    )
}

/// A window whose connector opens a session that carries the given forwards.
fn an_app_with_forwards(
    driver: Arc<FakeDriver>,
    forwards: Vec<emuterra_sshconf::forwards::ForwardDirective>,
) -> TerminalApp {
    an_app(driver, None).on_open_session(move |_target, _bridge| {
        let mut session =
            emuterra_ui::session::Session::spawn_local(80, 24).map_err(|e| e.to_string())?;
        session.set_config_forwards(forwards.clone());
        Ok(session)
    })
}

/// Pumps the frames until the answer is what the test is waiting for.
fn wait_for(app: &mut TerminalApp, what: impl Fn(&TerminalApp) -> bool, wanted: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        app.tick();
        if what(app) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the window did not reach {wanted}");
}

/// **The session starts the forwards of its own configuration**.
///
/// The window used to **refuse** a host whose `ssh_config` named a forward: the
/// build honours the directives, and a door that starts none of them opens a
/// session **around** a directive the person wrote. The forward is now a tunnel
/// of the *Tools* tab — the window's own runtime, the same engine the command
/// line's `emt ssh` runs.
#[test]
fn the_session_starts_the_forwards_of_its_configuration() {
    let driver = FakeDriver::new();
    let mut app = an_app_with_forwards(
        Arc::clone(&driver),
        vec![a_forward_directive("8080 127.0.0.1:80")],
    );
    app.open_host_by_name("web-1").expect("the connect starts");
    wait_for(&mut app, |app| app.pane_count() == 2, "the session's pane");
    wait_for(
        &mut app,
        |app| !app.tunnel_rows().is_empty(),
        "the forward in the tunnel panel",
    );
    let rows = app.tunnel_rows();
    assert!(
        rows.iter().any(|row| row.contains("L-8080")),
        "the forward is named in the panel: {rows:?}"
    );
    assert_eq!(driver.starts().len(), 1, "the forward was opened");
}

/// **The forwards of a session stop with it.**
///
/// A forward that outlived the session that asked for it would be a service
/// nobody owns.
#[test]
fn the_forwards_of_a_session_stop_with_it() {
    let driver = FakeDriver::new();
    let mut app = an_app_with_forwards(
        Arc::clone(&driver),
        vec![a_forward_directive("8080 127.0.0.1:80")],
    );
    app.open_host_by_name("web-1").expect("the connect starts");
    wait_for(&mut app, |app| app.pane_count() == 2, "the session's pane");
    wait_for(
        &mut app,
        |app| !app.tunnel_rows().is_empty(),
        "the forward in the tunnel panel",
    );
    assert!(app.close_pane(1), "the pane closed");
    wait_for(
        &mut app,
        |_| !driver.stops().is_empty(),
        "the forward stopped with the session",
    );
}

/// **A forward outside the loopback is not started, and the window says so.**
///
/// The bind rule is the panel's own: a bind outside the loopback is a service
/// on the network, and the person's answer to it is asked when a person starts
/// a tunnel by hand. A configuration file is not that answer.
#[test]
fn a_forward_outside_the_loopback_is_not_started_and_is_said() {
    let driver = FakeDriver::new();
    let mut app = an_app_with_forwards(
        Arc::clone(&driver),
        vec![a_forward_directive("0.0.0.0:8080 127.0.0.1:80")],
    );
    app.open_host_by_name("web-1").expect("the connect starts");
    wait_for(&mut app, |app| app.pane_count() == 2, "the session's pane");
    wait_for(
        &mut app,
        |app| app.note().contains("not started"),
        "the strip says the forward is not up",
    );
    assert!(
        app.tunnel_rows().is_empty(),
        "no forward was started: {:?}",
        app.tunnel_rows()
    );
    assert!(driver.starts().is_empty(), "and nothing was opened");
}

/// The same, reached the way a person reaches it: the row's right-click menu, its *Edit…*
/// row chosen with a **click**, then a click on *Cancel*.
#[test]
fn a_click_on_cancel_closes_the_edit_page_opened_from_the_row_menu() {
    use emuterra_ui::context_menu::{ContextAction, Rows};
    let port = emuterra_ui::tunnel_form::a_free_port().expect("a free loopback port");
    let dir = tempfile::tempdir().expect("a temporary directory");
    let driver = FakeDriver::new();
    let mut app = an_app(Arc::clone(&driver), Some(a_store(&dir)));
    let _store = a_stored_tunnel(&mut app, &dir, "logs", port);
    let map = app.refresh_hits(SIZE);
    let band = map.tunnel_rows[0].text.band;
    assert!(app.on_button(
        emuterra_ui::mouse::Button::Right,
        (band.x + 4.0, band.y + band.h / 2.0)
    ));
    let edit = Rows::Tunnel
        .items()
        .iter()
        .position(|i| i.action == ContextAction::TunnelEdit)
        .expect("Edit is in the menu");
    let map = app.refresh_hits(SIZE);
    let row = map
        .context_rows
        .iter()
        .find(|s| s.hit == Hit::ContextItem(edit))
        .expect("the row is a target")
        .band;
    assert!(app.menu_click((row.x + row.w * 0.5, row.y + row.h * 0.5)));
    assert!(app.tunnel_form().is_some(), "Edit did not open the page");
    assert!(app.context_menu().is_none(), "the menu is still open");
    let cancel = app
        .modal_buttons()
        .iter()
        .find(|(_, _, key)| key == "cancel")
        .map(|(ordinal, _, _)| *ordinal)
        .expect("Cancel is on the page");
    let map = app.refresh_hits(SIZE);
    let spot = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalButton(cancel))
        .expect("Cancel is a target");
    app.click_at(
        spot.band.x + spot.band.w / 2.0,
        spot.band.y + spot.band.h / 2.0,
    );
    assert!(app.tunnel_form().is_none(), "Cancel did not close the form");
}

/// Cancel or Esc on the port question gives the filled form back.
#[test]
fn leaving_the_port_question_returns_to_the_filled_form() {
    for esc in [false, true] {
        // A port that is **taken**: the test's own listener holds it.
        let taken = TcpListener::bind(("127.0.0.1", 0)).expect("a loopback listener");
        let port = taken.local_addr().expect("the address").port();

        let dir = tempfile::tempdir().expect("a temporary directory");
        let driver = FakeDriver::new();
        let mut app = an_app(Arc::clone(&driver), Some(a_store(&dir)));

        // The form, filled in. The **kind** is the first row and it is a
        // `Select`, so the name is the second one.
        app.open_tunnel_form();
        assert!(app
            .press(named(winit::keyboard::NamedKey::ArrowDown))
            .is_none());
        type_into(&mut app, "logs");
        assert!(app
            .press(named(winit::keyboard::NamedKey::ArrowDown))
            .is_none());
        type_into(&mut app, "web-1");
        // The bind is the schema's own default, and the port is the taken one.
        assert!(app
            .press(named(winit::keyboard::NamedKey::ArrowDown))
            .is_none());
        assert!(app
            .press(named(winit::keyboard::NamedKey::ArrowDown))
            .is_none());
        type_into(&mut app, &port.to_string());
        // The **target**: the address and the port the traffic goes to.
        assert!(app
            .press(named(winit::keyboard::NamedKey::ArrowDown))
            .is_none());
        type_into(&mut app, "127.0.0.1");
        assert!(app
            .press(named(winit::keyboard::NamedKey::ArrowDown))
            .is_none());
        type_into(&mut app, "5432");

        // *Add* — and the panel **asks**, because the port is taken.
        press(&mut app, emuterra_ui::tunnel_form::ADD);
        let question = app
            .tunnel_question()
            .expect("the panel asks about the port");
        match question {
            emuterra_ui::tunnel_form::TunnelQuestion::PortTaken { conflict } => {
                assert_eq!(conflict.port, port, "the question names the port");
            }
            other => panic!("the question is the port conflict: {other:?}"),
        }
        assert!(
            !dir.path().join("tunnels.toml").exists(),
            "nothing is written before the question is answered"
        );

        if esc {
            app.press(named(winit::keyboard::NamedKey::Escape));
        } else {
            press(&mut app, emuterra_ui::tunnel_form::CANCEL);
        }
        assert!(app.tunnel_question().is_none());
        let text = app.modal_lines().join("\n");
        assert!(
            text.contains("logs") && text.contains("5432"),
            "esc={esc}: {text}"
        );
    }
}
