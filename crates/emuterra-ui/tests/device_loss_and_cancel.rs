//! ## What is being claimed
//!
//! 1. **The serial device that went away** — the pane says it, the status
//!    strip says it, the session stops reading and the *Reconnect* opens the
//!    device again.
//! 2. **The macro that is played while a recording runs** — the *Play* is
//!    refused with a sentence, the *Play* button is drawn **disabled** while
//!    the recording runs, and the recording holds **no** played bytes.
//! 3. **The parallel run** — a running run has a *Cancel run* that stops
//!    **every** target, and a target's own output opens with the **mouse**.
//! 4. **The key generation** — it runs off the event-loop thread, the window
//!    stays responsive, the *Cancel* stops it and **nothing** is written.
//!
//! ## No host, no network, no device
//!
//! The serial device is a **fake** behind the window's own transport seam, the
//! parallel hosts are a **fake** runner behind the window's own runner seam,
//! and the key is written into a **temporary directory** of the test's own.
//! Nothing of anybody's is read or written.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_serial::SerialPort;
use emuterra_session::macros::{Macro, MacroStore, Step};
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{ChromeConfig, Hit};

/// The number of columns the pane has.
const COLUMNS: u16 = 80;

/// The number of rows the pane has.
const ROWS: u16 = 24;

/// The window size the tests give the app a frame at.
const SIZE: (u32, u32) = (1200, 800);

/// **How many frames** the pane may take to say that the device is gone.
///
/// The claim is about the **program**: the notice belongs in the frame that
/// learns the hangup, and a frame is the window's own unit of work. A
/// **wall-clock** bound would be a claim about the machine the test runs on —
/// a loaded machine's frame is slower than an idle one's, and the failure it
/// produces ("the pane said it too late: 1.02 s") says nothing about the
/// product. The wall clock is still here, as the [`HANG_GUARD`] below: a
/// window that never says it at all must fail rather than hang.
const FRAMES: usize = 2;

/// The **hang guard** — how long the test may wait for the notice before it
/// says that the window never said it. It is a guard against a hang and not
/// the claim; it is generous on purpose, because a slow machine is not a
/// defect.
const HANG_GUARD: Duration = Duration::from_secs(30);

/// Whether two colours are the same, to the precision the window draws them.
fn same(a: [f32; 4], b: [f32; 4]) -> bool {
    (0..4).all(|i| (a[i] - b[i]).abs() < 0.002)
}

/// The bundled test face.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The settings the tests run with.
fn settings() -> emuterra_session::Settings {
    emuterra_session::Settings::default()
}

/// An application with one local pane.
fn an_app() -> TerminalApp {
    let settings = settings();
    let session = emuterra_ui::session::Session::spawn_local(COLUMNS, ROWS).expect("a local shell");
    TerminalApp::with_session(
        "text",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    )
}

/// A typed character, as the window's own key map builds it.
fn typed(character: char) -> Key {
    Key {
        code: KeyCode::Char(character),
        shift: false,
        ctrl: false,
        alt: false,
    }
}

// ---------------------------------------------------------------------------
// 1. the serial device that went away
// ---------------------------------------------------------------------------

/// A **device** of the test's own: it holds bytes until it is told that it is
/// gone, and then it answers every read with the hangup.
struct FakePort {
    /// The path the device was opened by.
    name: String,
    /// The line the device is in.
    line: emuterra_serial::LineSettings,
    /// Whether the device went away.
    gone: Arc<AtomicBool>,
}

impl FakePort {
    /// A device at `name`, in `line`.
    fn new(name: &str, line: emuterra_serial::LineSettings, gone: Arc<AtomicBool>) -> FakePort {
        FakePort {
            name: name.to_string(),
            line,
            gone,
        }
    }

    /// The error a **gone** device answers with.
    fn hangup() -> std::io::Error {
        std::io::Error::new(
            std::io::ErrorKind::BrokenPipe,
            "the device hung up: it is not there any more",
        )
    }
}

impl Read for FakePort {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.try_read(buf)
    }
}

impl Write for FakePort {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.gone.load(Ordering::Relaxed) {
            return Err(Self::hangup());
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl emuterra_serial::SerialPort for FakePort {
    fn settings(&self) -> emuterra_serial::LineSettings {
        self.line
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn set_settings(
        &mut self,
        settings: &emuterra_serial::LineSettings,
    ) -> Result<(), emuterra_serial::PortError> {
        self.line = *settings;
        Ok(())
    }

    fn try_read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        if self.gone.load(Ordering::Relaxed) {
            return Err(Self::hangup());
        }
        // A quiet device: nothing right now.
        Ok(0)
    }
}

/// An application whose pane is a **serial device**.
fn an_app_with_a_device(gone: Arc<AtomicBool>) -> TerminalApp {
    let settings = settings();
    let line = emuterra_serial::LineSettings::from_settings(&settings);
    let name = "/dev/ttyQA5C";
    let port = FakePort::new(name, line, Arc::clone(&gone));
    // The **opener** is the session's own: a device that is not there is
    // refused with the system's reason, exactly as the platform's `open`
    // would.
    let opener = {
        let gone = Arc::clone(&gone);
        move |name: &str, line: &emuterra_serial::LineSettings| {
            if gone.load(Ordering::Relaxed) {
                return Err(emuterra_serial::PortError::Open {
                    name: name.to_string(),
                    reason: "No such file or directory".to_string(),
                });
            }
            Ok(FakePort::new(name, *line, Arc::clone(&gone)))
        }
    };
    // The **auto-reconnect is off**: the test is about what the *person* is
    // told and what the *Reconnect* does, and a session that reopened the
    // device by itself would hide both.
    let rules = emuterra_serial::SessionSettings {
        auto_reconnect: false,
        ..emuterra_serial::SessionSettings::from_settings(&settings)
    };
    let session = emuterra_serial::SerialSession::new(port, rules, opener);
    let transport = emuterra_ui::serial_transport::SerialTransport::new(session);
    let session = emuterra_ui::session::Session::from_transport_with_config(
        Box::new(transport),
        COLUMNS,
        ROWS,
        emuterra_termcore::TerminalConfig::default(),
    );
    TerminalApp::with_session(
        "serial",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    )
}

/// **A device that went away is said in the pane and in the strip, and the
/// *Reconnect* opens it again.**
#[test]
fn a_device_that_went_away_is_said_and_can_be_reconnected() {
    let gone = Arc::new(AtomicBool::new(false));
    let mut app = an_app_with_a_device(Arc::clone(&gone));
    assert_eq!(app.pane_count(), 1, "the window has the device's pane");

    // The window is **running** before the cable is pulled: the first frame
    // of a window carries its one-time start-up work, and the claim is about
    // what the window does when a device goes away — not about how long a
    // window takes to start.
    app.refresh_hits(SIZE);
    app.tick();

    // The device goes away while the window holds it.
    gone.store(true, Ordering::Relaxed);

    // The window must **say** it — and it must say it in the **frame** that
    // learns it: a person who unplugged a cable is not helped by a green dot.
    //
    // The wait is a **condition** (the sentence is in the pane) and the bound
    // is the window's own **frames** ([`FRAMES`]) with a wall-clock hang
    // guard ([`HANG_GUARD`]) beside it. A fixed wall-clock bound is what
    // made this test red on a loaded machine: the notice was written in the
    // frame that learned the hangup, and the frame took a second and a bit —
    // a fact about the machine, not about the window.
    let started = Instant::now();
    let mut frames = 0usize;
    loop {
        app.refresh_hits(SIZE);
        app.tick();
        frames += 1;
        if app.pane_contains(0, "disconnected") {
            break;
        }
        assert!(
            frames < FRAMES,
            "the pane never said that the device was gone, in {frames} frames"
        );
        assert!(
            started.elapsed() < HANG_GUARD,
            "the pane never said that the device was gone, in {frames} frames and {:?}",
            started.elapsed()
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    // The **strip** says it too, and the dot is red.
    let strip = app.status_strip("");
    assert!(
        strip.note.contains("disconnected"),
        "the strip says the device is gone: {}",
        strip.note
    );
    assert_eq!(
        strip.connected,
        Some(false),
        "the dot is red: a device that is gone is not connected"
    );

    // The pane says it **once** — a pane that wrote the sentence every frame
    // would fill its own scrollback with it.
    let before = app.pane_snapshot(0).expect("the pane's screen");
    app.refresh_hits(SIZE);
    app.tick();
    let after = app.pane_snapshot(0).expect("the pane's screen");
    assert_eq!(
        before.lines.len(),
        after.lines.len(),
        "the pane did not grow: the sentence is written once"
    );

    // And the **Reconnect**: the device is back and `R` opens it.
    gone.store(false, Ordering::Relaxed);
    app.press(typed('R'));
    assert!(
        app.pane_contains(0, "is back"),
        "the pane says that the device is back"
    );
    let strip = app.status_strip("");
    assert_eq!(
        strip.connected,
        Some(true),
        "the dot is green again: the device is open"
    );
}

// ---------------------------------------------------------------------------
// 2. the macro that is played while a recording runs
// ---------------------------------------------------------------------------

/// The bytes the macro on the disk would type.
const PLAYED: &str = "echo QA5C-PLAYED";

/// **The *Play* is refused while a recording runs, and the recording holds no
/// played bytes.**
#[test]
fn play_is_refused_while_a_recording_runs() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    MacroStore::new(dir.path())
        .save(&Macro::with_steps(
            "one",
            vec![Step::Keys(format!("{PLAYED}\r").into_bytes())],
        ))
        .expect("the macro is written");

    let mut app = an_app().with_macro_dir(dir.path());
    app.refresh_macros();
    assert_eq!(
        app.macro_names(),
        ["one".to_string()],
        "the window knows it"
    );
    app.select_macro(0);

    // A **second** recording starts.
    assert!(app.start_recording("two"), "the recording started");

    // The *Play* is refused — and it says **which door** has to be opened
    // first.
    assert!(!app.play_selected_macro(), "the play was refused");
    assert_eq!(
        app.note(),
        emuterra_session::tr!("status.play-while-recording"),
        "the strip says why: {}",
        app.note()
    );

    // The macro's bytes did **not** reach the pane.
    assert!(
        !app.pane_contains(0, "QA5C-PLAYED"),
        "the macro was not played into the pane"
    );

    // And the recording holds **only** what was typed by hand: a recording
    // never captures its own playback.
    app.apply(emuterra_ui::app::Action::Write(
        b"echo QA5C-TYPED-BY-HAND\r".to_vec(),
    ));
    assert!(app.stop_recording(), "the recording stopped");
    let store = MacroStore::new(dir.path());
    let recorded = store.load("two").expect("the recording was saved");
    let bytes = match recorded.steps.first() {
        Some(Step::Keys(bytes)) => bytes.clone(),
        other => panic!("the recording holds a step of bytes: {other:?}"),
    };
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains("QA5C-TYPED-BY-HAND"),
        "the recording holds what was typed: {text}"
    );
    assert!(
        !text.contains("QA5C-PLAYED"),
        "the recording holds no played byte: {text}"
    );
}

/// **The *Play* button is drawn disabled while a recording runs.**
///
/// The **disabled look** of P4: the disabled fill, a one
/// pixel `divider` rim and the disabled text — and **never** a hover look.
///
/// The test paints the **window's own** chrome with the panel's own view, so
/// the picture it checks is the picture a person sees.
#[test]
fn the_play_button_is_disabled_while_a_recording_runs() {
    let cfg = ChromeConfig::from_settings(&settings());
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let layout = emuterra_ui::chrome::layout(SIZE, &cfg);

    /// The chrome of the **Macros** panel with `recording` as the test says.
    fn painted(
        recording: bool,
    ) -> (
        emuterra_termgpu::pipeline::Chrome,
        emuterra_ui::chrome::HitMap,
    ) {
        let cfg = ChromeConfig::from_settings(&settings());
        let layout = emuterra_ui::chrome::layout(SIZE, &cfg);
        let view = emuterra_ui::chrome::MacroPaneView {
            rows: vec!["one".to_string()],
            selected: Some(0),
            recording,
            scroll: 0,
            keyboard: None,
        };
        let state = emuterra_ui::chrome::ChromeState {
            // The **Hosts page** and the **Keybindings page**: no page is
            // showing in a state that is built by hand.
            hosts_page: None,
            keybindings_page: None,
            menu: &[],
            toolbar: &[],
            tabs: &[],

            shell_choice_labels: &[],
            shell_choice_selected: 0,
            shell_choice_open: false,
            tree: &[],
            uncollapsed: &[],
            dividers: &[],
            pane_bands: &[],
            notices: &[],
            overlay: &[],
            help_page: None,
            diagnostics_page: None,
            commands_page: None,
            form_page: None,
            sftp: None,
            tunnels: None,
            macros: Some(&view),
            menu_bar: None,
            tooltip: None,
            alt_held: false,
            tree_has_keyboard: false,
            focused_tab: None,
            focused_side_tab: None,
            tab_scroll: 0,
            tiles: None,
            status: emuterra_ui::chrome::StatusStrip {
                has_details: false,
                latency_ms: None,
                legacy: None,
                tunnels: 0,
                recording: None,
                focused: false,
                serial: None,
                path: None,
                hover_url: None,
                connected: None,
                endpoint: String::new(),
                user: String::new(),
                history: None,
                note: String::new(),
                broadcast: None,
                mcp_call: None,
                time: String::new(),
            },
            sidebar_search: None,
            side_tab: emuterra_ui::chrome::SideTab::Macros,
            sessions_empty: None,
            selected_row: None,
            context: None,
            hovered: None,
            pressed: None,
            scrollbar: emuterra_ui::chrome::Scrollbar {
                history: 0,
                rows: 0,
                viewport_top: 0,
                unseen: 0,
                visible: false,
            },
            home: None,
            search: None,
            modal: None,
            settings_page: None,
            files_page: None,
            sidebar_filter: None,
            transfer_line: None,
        };
        let map = emuterra_ui::chrome::hit_map(&a_font(), &layout, &cfg, &state, 0.0);
        let mut no_icons = emuterra_ui::icons::no_icons();
        let chrome =
            emuterra_ui::chrome::paint(&a_font(), &mut no_icons, &layout, &cfg, &state, &map);
        (chrome, map)
    }

    /// The plate the *Play* button is drawn as.
    fn the_play_plate(
        chrome: &emuterra_termgpu::pipeline::Chrome,
        map: &emuterra_ui::chrome::HitMap,
    ) -> (f32, f32, f32, f32, [f32; 4], f32, [f32; 4]) {
        let band = map
            .macro_actions
            .iter()
            .find(|spot| spot.hit == Hit::MacroAction(emuterra_ui::chrome::MacroAction::Play))
            .expect("the Play button is a target")
            .band;
        let plate = chrome
            .rects
            .iter()
            .find(|r| {
                (r.x - band.x).abs() < 0.6
                    && (r.y - band.y).abs() < 0.6
                    && (r.w - band.w).abs() < 0.6
                    && (r.h - band.h).abs() < 0.6
            })
            .unwrap_or_else(|| panic!("the Play button is drawn"));
        (
            plate.x,
            plate.y,
            plate.w,
            plate.h,
            plate.color,
            plate.border,
            plate.border_color,
        )
    }

    // At rest the *Play* button is a **Secondary** — its own fill and the
    // token's divider rim.
    let (chrome, map) = painted(false);
    let (_, _, _, _, rest_fill, rest_border, _rest_rim) = the_play_plate(&chrome, &map);
    assert!(
        same(rest_fill, tokens.btn2_fill),
        "the Play button at rest is not the Secondary's fill: {rest_fill:?}"
    );
    assert!(rest_border > 0.0, "and it has a rim: {rest_border}");

    // While a recording runs it is **disabled**: the disabled fill and the
    // same one-pixel rim — and never a hover look.
    let (chrome, map) = painted(true);
    let (_, _, _, _, disabled_fill, disabled_border, disabled_rim) = the_play_plate(&chrome, &map);
    assert!(
        same(disabled_fill, tokens.disabled_fill),
        "the Play button is not drawn disabled: {disabled_fill:?}"
    );
    assert!(disabled_border > 0.0, "the disabled button has no rim");
    assert!(
        same(disabled_rim, tokens.divider),
        "the disabled button's rim is not the token's divider: {disabled_rim:?}"
    );
    assert_ne!(
        rest_fill, disabled_fill,
        "the disabled button and the enabled one are the same picture"
    );
    let _ = (layout, cfg);
}

// ---------------------------------------------------------------------------
// 3. the parallel run
// ---------------------------------------------------------------------------

/// A runner that **waits** for its host and gives up when it is cancelled.
struct WaitingRunner {
    /// How long one task takes.
    delay: Duration,
    /// What the host says when it answers.
    output: String,
}

impl emuterra_ui::parallel_dialog::HostRunner for WaitingRunner {
    fn run(
        &self,
        _request: emuterra_parallel::TaskRequest,
        sink: &mut dyn emuterra_parallel::OutputSink,
        cancel: &dyn emuterra_parallel::CancelSignal,
    ) -> Result<u32, emuterra_parallel::RunError> {
        let deadline = Instant::now() + self.delay;
        while Instant::now() < deadline {
            if cancel.is_cancelled() {
                return Err(emuterra_parallel::RunError::new(
                    emuterra_parallel::RunErrorKind::Other,
                    "the task was cancelled",
                ));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        sink.stdout(self.output.as_bytes());
        Ok(0)
    }
}

/// The hosts the fake fleet holds.
fn facts() -> Vec<emuterra_session::filter::HostFacts> {
    ["web-1", "db-1"]
        .into_iter()
        .map(|alias| emuterra_session::filter::HostFacts {
            alias: alias.to_string(),
            user: "deploy".to_string(),
            group: "PROD".to_string(),
            port: "22".to_string(),
            hostname: format!("{alias}.example.com"),
            tags: Vec::new(),
        })
        .collect()
}

/// An application with the fake fleet and a runner that waits.
fn an_app_with_a_waiting_runner() -> TerminalApp {
    let settings = settings();
    let session = emuterra_ui::session::Session::spawn_local(COLUMNS, ROWS).expect("a local shell");
    TerminalApp::with_session(
        "parallel",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    )
    .with_host_facts(facts())
    .on_parallel_runner(Arc::new(WaitingRunner {
        delay: Duration::from_secs(30),
        output: "the host said this".to_string(),
    }))
}

/// The **ordinal** of the button with that **key** in the panel the window has
/// open.
fn the_ordinal_of(app: &TerminalApp, key: &str) -> usize {
    let mut ordinal = 0usize;
    for row in app.modal_rows() {
        let emuterra_ui::modal::ModalRow::Buttons { buttons, .. } = row else {
            continue;
        };
        for button in buttons {
            if button.key == key {
                return ordinal;
            }
            ordinal += 1;
        }
    }
    panic!("the panel has no `{key}` button")
}

/// Types a word into the focused field of the open panel.
fn type_into(app: &mut TerminalApp, word: &str) {
    for character in word.chars() {
        app.press(typed(character));
    }
}

/// **A running run has a *Cancel run*, and it stops every target.**
#[test]
fn a_running_run_can_be_cancelled_and_every_target_stops() {
    let mut app = an_app_with_a_waiting_runner();
    assert!(app.open_parallel_dialog(), "the dialog did not open");
    type_into(&mut app, "web-1 db-1");
    // The command is the **second** field of the form — the *Choose…* button
    // stands between them, so the walk is two steps down.
    for _ in 0..2 {
        app.press(Key {
            code: KeyCode::Down,
            shift: false,
            ctrl: false,
            alt: false,
        });
    }
    type_into(&mut app, "echo hello");

    // The run starts, and the press returns **at once**.
    let started = Instant::now();
    app.modal_button_press(the_ordinal_of(&app, emuterra_ui::parallel_dialog::RUN));
    assert!(
        started.elapsed() < Duration::from_millis(300),
        "the window waited for the hosts: {:?}",
        started.elapsed()
    );

    // The panel that is on the screen **while the run goes on** offers the
    // *Cancel run* — and nothing else.
    let keys: Vec<String> = app
        .modal_rows()
        .iter()
        .flat_map(|row| match row {
            emuterra_ui::modal::ModalRow::Buttons { buttons, .. } => {
                buttons.iter().map(|b| b.key.clone()).collect::<Vec<_>>()
            }
            _ => Vec::new(),
        })
        .collect();
    assert_eq!(
        keys,
        vec![emuterra_ui::parallel_dialog::CANCEL_RUN.to_string()],
        "the running panel offers the cancel and nothing else: {keys:?}"
    );

    // The cancel stops **every** target.
    app.modal_button_press(the_ordinal_of(
        &app,
        emuterra_ui::parallel_dialog::CANCEL_RUN,
    ));
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut states: Vec<String>;
    loop {
        app.drain_parallel();
        states = app
            .parallel_results()
            .map(|results| {
                results
                    .results()
                    .iter()
                    .map(|row| row.state.label().to_string())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if states.len() == 2 && states.iter().all(|state| state == "cancelled") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the targets did not stop: {states:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        states,
        vec!["cancelled".to_string(), "cancelled".to_string()],
        "every target was stopped: {states:?}"
    );

    // And the panel is the one of a run that is **over**.
    let keys: Vec<String> = app
        .modal_rows()
        .iter()
        .flat_map(|row| match row {
            emuterra_ui::modal::ModalRow::Buttons { buttons, .. } => {
                buttons.iter().map(|b| b.key.clone()).collect::<Vec<_>>()
            }
            _ => Vec::new(),
        })
        .collect();
    assert!(
        keys.contains(&emuterra_ui::parallel_dialog::CLOSE.to_string()),
        "the panel of a run that is over offers the close: {keys:?}"
    );
}

/// **A target's own output opens with the mouse.**
#[test]
fn a_target_row_opens_its_output_with_the_mouse() {
    let settings = settings();
    let session = emuterra_ui::session::Session::spawn_local(COLUMNS, ROWS).expect("a local shell");
    let mut app = TerminalApp::with_session(
        "parallel",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    )
    .with_host_facts(facts())
    .on_parallel_runner(Arc::new(WaitingRunner {
        delay: Duration::ZERO,
        output: "first line\nsecond line\n".to_string(),
    }));
    assert!(app.open_parallel_dialog(), "the dialog did not open");
    type_into(&mut app, "web-1");
    for _ in 0..2 {
        app.press(Key {
            code: KeyCode::Down,
            shift: false,
            ctrl: false,
            alt: false,
        });
    }
    type_into(&mut app, "cat /etc/motd");
    app.modal_button_press(the_ordinal_of(&app, emuterra_ui::parallel_dialog::RUN));

    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.drain_parallel();
        let rows = app
            .parallel_results()
            .map(|results| results.results().len())
            .unwrap_or(0);
        if rows == 1 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the row did not arrive: {rows} of 1"
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    // The row is a **target of its own**: the hit map says where it is drawn.
    let map = app.refresh_hits(SIZE);
    let spot = map
        .modal_buttons
        .iter()
        .find(|spot| matches!(spot.hit, Hit::ModalListItem { row: _, index: 0 }))
        .expect("the row is on the screen")
        .band;
    // **Two** clicks: the first chooses the row and the second opens it —
    // the panel's own rule, and the window's own double-click reader.
    app.click_at(spot.x + spot.w / 2.0, spot.y + spot.h / 2.0);
    app.click_at(spot.x + spot.w / 2.0, spot.y + spot.h / 2.0);

    // The **whole** output — both lines, and not the table's five facts.
    let text = app.modal_lines().join("\n");
    assert!(
        text.contains("first line") && text.contains("second line"),
        "the detail shows the whole output: {text}"
    );
    assert_eq!(
        app.modal_title(),
        emuterra_session::tr!(emuterra_ui::parallel_dialog::DETAIL_TITLE),
        "the panel is the detail"
    );
}

// ---------------------------------------------------------------------------
// 4. the key generation
// ---------------------------------------------------------------------------

/// **The key generation runs off the event-loop thread, and the *Cancel*
/// stops it and writes nothing.**
#[test]
fn the_key_generation_runs_off_the_event_loop_and_can_be_cancelled() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("id_rsa");
    let mut app = an_app().with_keygen_defaults(emuterra_ui::keygen_dialog::Defaults {
        key_type: "rsa-4096".to_string(),
        comment: "qa5c@web-1".to_string(),
        path: path.display().to_string(),
    });
    assert!(app.open_keygen_dialog(), "the panel did not open");
    let hold = emuterra_ui::keygen_dialog::hold_the_generation_of(&path);

    // The *Generate* button: the press returns **at once**, because the
    // generation is on a worker thread.
    let started = Instant::now();
    app.modal_button_press(the_ordinal_of(&app, emuterra_ui::keygen_dialog::GENERATE));
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_millis(300),
        "the window waited for the key: {elapsed:?}"
    );

    // The window is **alive** while the key is being made. The generation is
    // **held** at its first look at the cancel flag, so it is running — and
    // stays running — however slow the machine or lucky the key; no count of
    // ticks decides it (PG-1).
    hold.started
        .recv_timeout(Duration::from_secs(30))
        .expect("the generation began");
    for _ in 0..3 {
        app.refresh_hits(SIZE);
        app.tick();
        assert!(
            app.keygen_is_running(),
            "the generation is running while it is held"
        );
        std::thread::sleep(Duration::from_millis(5));
    }

    // The *Cancel* stops it — and **nothing** is written. The hold is let go
    // after the press, so the generation sees the flag on a running key.
    app.modal_button_press(the_ordinal_of(&app, emuterra_ui::keygen_dialog::CANCEL));
    hold.release.send(()).expect("the worker is still waiting");
    assert_eq!(
        app.note(),
        emuterra_session::tr!("status.keygen-cancelled"),
        "the strip says the generation was cancelled: {}",
        app.note()
    );

    // The worker finishes and reports the cancellation: no file is written.
    let deadline = Instant::now() + Duration::from_secs(30);
    while app.keygen_is_running() {
        app.refresh_hits(SIZE);
        app.tick();
        assert!(Instant::now() < deadline, "the generation never ended");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        !path.exists(),
        "the cancelled generation wrote nothing: {}",
        path.display()
    );
    assert!(
        !emuterra_core::keygen_file::public_path_of(&path).exists(),
        "and no public half either: {}",
        emuterra_core::keygen_file::public_path_of(&path).display()
    );
    assert_eq!(
        app.note(),
        emuterra_session::tr!("status.keygen-cancelled"),
        "the strip still says the generation was cancelled: {}",
        app.note()
    );
}

// ---------------------------------------------------------------------------
// 5. the local move (CODE-A-9)
// ---------------------------------------------------------------------------

/// A file system whose move is **held** until the test lets it go, the way a
/// folder copied across devices is long.
struct HeldMove {
    started: std::sync::mpsc::Sender<()>,
    release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl emuterra_ui::local_files::LocalFs for HeldMove {
    fn move_path(&self, from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
        let _ = self.started.send(());
        // A bound so a window that waited for it fails the test and does not
        // hang it.
        let _ = self
            .release
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(5));
        std::fs::rename(from, to)
    }
}

/// **Moving a folder across devices does not block the UI thread**: the press
/// returns at once, the window ticks while the move runs, and the answer
/// arrives as an event.
#[test]
fn moving_a_folder_across_devices_does_not_block_the_ui_thread() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    std::fs::create_dir(dir.path().join("album")).expect("the folder");
    std::fs::write(dir.path().join("album").join("a.txt"), b"x").expect("a file");
    std::fs::create_dir(dir.path().join("elsewhere")).expect("the target");

    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let mut app = an_app().with_local_fs(std::sync::Arc::new(HeldMove {
        started: started_tx,
        release: std::sync::Mutex::new(release_rx),
    }));
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local_path = dir.path().to_path_buf();
        tab.local.set_entries(vec![
            emuterra_ui::file_pane::Entry::dir("album"),
            emuterra_ui::file_pane::Entry::dir("elsewhere"),
        ]);
        tab.local.move_cursor(0);
        tab.focus = emuterra_ui::transfer_queue::PaneSide::Local;
    }
    app.files_move();
    assert!(app.file_ops_is_open(), "the move panel is up");

    let target = dir.path().join("elsewhere").join("album");
    let begun = Instant::now();
    app.file_ops_button(
        emuterra_ui::file_ops_dialog::MOVE,
        &[(
            emuterra_ui::file_ops_dialog::MOVE_PATH.to_string(),
            target.display().to_string(),
        )],
    );
    assert!(
        begun.elapsed() < Duration::from_millis(500),
        "the press waited for the move: {:?}",
        begun.elapsed()
    );
    started_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the worker began the move");

    // The window ticks while the move is held, and nothing has moved yet.
    for _ in 0..3 {
        app.refresh_hits(SIZE);
        app.tick();
    }
    assert!(
        dir.path().join("album").exists() && !target.exists(),
        "the move is still running"
    );

    release_tx.send(()).expect("the worker waits");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !target.exists()
        || app.note()
            != emuterra_session::tr!("status.moved", "to" => &target.display().to_string())
    {
        app.refresh_hits(SIZE);
        app.tick();
        assert!(
            Instant::now() < deadline,
            "the answer never arrived: {}",
            app.note()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!dir.path().join("album").exists(), "the source is gone");
}

/// A file system whose **rename** is held until the test lets it go, the way
/// a rename on an unreachable share is long.
struct HeldRename {
    started: std::sync::mpsc::Sender<()>,
    release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl emuterra_ui::local_files::LocalFs for HeldRename {
    fn rename(&self, from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
        let _ = self.started.send(());
        let _ = self
            .release
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(5));
        std::fs::rename(from, to)
    }
}

/// **Renaming a local file does not block the UI thread**: the press returns
/// at once, the window ticks while the rename runs, and the answer arrives as
/// an event that closes the panel and refreshes the listing.
#[test]
fn renaming_a_local_file_does_not_block_the_ui_thread() {
    let initial = tempfile::tempdir().expect("the starting folder");
    let dir = tempfile::tempdir().expect("a directory");
    std::fs::write(dir.path().join("before.txt"), b"x").expect("the file");

    let mut settings = emuterra_session::Settings::default();
    settings
        .set(
            "sftp.local_start_dir",
            initial.path().to_string_lossy().as_ref(),
        )
        .expect("the key takes the folder");
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let mut app = an_app()
        .with_settings(&settings)
        .with_local_fs(std::sync::Arc::new(HeldRename {
            started: started_tx,
            release: std::sync::Mutex::new(release_rx),
        }));
    app.open_files_tab();
    // Let the page's own starting listing finish before the test takes over.
    let deadline = Instant::now() + Duration::from_secs(5);
    while app
        .files_tab()
        .is_none_or(|tab| tab.local_state != emuterra_ui::file_pane::ListingState::Ready)
        && Instant::now() < deadline
    {
        app.refresh_hits(SIZE);
        app.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local_path = dir.path().to_path_buf();
        tab.local
            .set_entries(vec![emuterra_ui::file_pane::Entry::file("before.txt")]);
        tab.local.move_cursor(0);
        tab.focus = emuterra_ui::transfer_queue::PaneSide::Local;
    }

    app.press(Key {
        code: KeyCode::F(2),
        shift: false,
        ctrl: false,
        alt: false,
    });
    assert!(app.file_ops_is_open(), "the rename panel is up");

    let begun = Instant::now();
    app.file_ops_button(
        emuterra_ui::file_ops_dialog::RENAME,
        &[(
            emuterra_ui::file_ops_dialog::NAME.to_string(),
            "after.txt".to_string(),
        )],
    );
    assert!(
        begun.elapsed() < Duration::from_millis(500),
        "the press waited for the rename: {:?}",
        begun.elapsed()
    );
    started_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the worker began the rename");

    // The window ticks while the rename is held, and nothing has moved yet.
    for _ in 0..3 {
        app.refresh_hits(SIZE);
        app.tick();
    }
    assert!(
        dir.path().join("before.txt").exists() && !dir.path().join("after.txt").exists(),
        "the rename is still running"
    );

    release_tx.send(()).expect("the worker waits");
    let target = dir.path().join("after.txt");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !target.exists()
        || app.note()
            != emuterra_session::tr!("status.renamed", "to" => &target.display().to_string())
    {
        app.refresh_hits(SIZE);
        app.tick();
        assert!(
            Instant::now() < deadline,
            "the answer never arrived: {}",
            app.note()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        !dir.path().join("before.txt").exists(),
        "the old name is gone"
    );
    assert!(!app.file_ops_is_open(), "the panel closed on success");
}

/// A file system whose **listing** is held until the test lets it go, the way
/// an unreachable network share is long.
struct HeldListing {
    started: std::sync::mpsc::Sender<()>,
    release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl emuterra_ui::local_files::LocalFs for HeldListing {
    fn list(&self, path: &std::path::Path) -> std::io::Result<Vec<emuterra_ui::file_pane::Entry>> {
        let _ = self.started.send(());
        let _ = self
            .release
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(5));
        emuterra_ui::transfer_queue::local_listing(path)
    }
}

/// **Listing a slow local folder does not block the UI thread**: the request
/// returns at once, the pane shows the loading state while the worker reads,
/// and the rows arrive as an event.
#[test]
fn listing_a_slow_local_folder_does_not_block_the_ui_thread() {
    let initial = tempfile::tempdir().expect("the starting folder");
    let dir = tempfile::tempdir().expect("a directory");
    std::fs::write(dir.path().join("slow.txt"), b"x").expect("the file");

    let mut settings = emuterra_session::Settings::default();
    settings
        .set(
            "sftp.local_start_dir",
            initial.path().to_string_lossy().as_ref(),
        )
        .expect("the key takes the folder");
    let mut app = an_app().with_settings(&settings);
    app.open_files_tab();
    let deadline = Instant::now() + Duration::from_secs(5);
    while app
        .files_tab()
        .is_none_or(|tab| tab.local_state != emuterra_ui::file_pane::ListingState::Ready)
        && Instant::now() < deadline
    {
        app.refresh_hits(SIZE);
        app.tick();
        std::thread::sleep(Duration::from_millis(5));
    }

    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let mut app = app.with_local_fs(std::sync::Arc::new(HeldListing {
        started: started_tx,
        release: std::sync::Mutex::new(release_rx),
    }));

    let begun = Instant::now();
    app.files_read_local(dir.path().to_path_buf());
    assert!(
        begun.elapsed() < Duration::from_millis(500),
        "the call waited for the listing: {:?}",
        begun.elapsed()
    );
    started_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the worker began the listing");

    for _ in 0..3 {
        app.refresh_hits(SIZE);
        app.tick();
    }
    {
        let tab = app.files_tab().expect("the tab");
        assert_eq!(
            tab.local_state,
            emuterra_ui::file_pane::ListingState::Loading,
            "the pane says it is loading"
        );
        let page = tab.page(Duration::from_secs(0), emuterra_ui::clock::offset_at(0));
        assert!(
            page.local_load.dims_rows(),
            "the existing loading state is drawn: {:?}",
            page.local_load
        );
        assert!(
            !tab.local
                .rows()
                .iter()
                .any(|row| row.entry.name == "slow.txt"),
            "the rows have not arrived yet"
        );
    }

    release_tx.send(()).expect("the worker waits");
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.files_tab().is_none_or(|tab| {
        !tab.local
            .rows()
            .iter()
            .any(|row| row.entry.name == "slow.txt")
    }) {
        app.refresh_hits(SIZE);
        app.tick();
        assert!(
            Instant::now() < deadline,
            "the listing never arrived: {:?}",
            app.files_tab().map(|tab| tab.local.rows().len())
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        app.files_tab().expect("the tab").local_state,
        emuterra_ui::file_pane::ListingState::Ready,
        "the loading state ends"
    );
}

/// A file system whose **two named folders** answer only when the test lets
/// each answer go.
struct HeldPair {
    first: std::path::PathBuf,
    second: std::path::PathBuf,
    first_started: std::sync::mpsc::Sender<()>,
    second_started: std::sync::mpsc::Sender<()>,
    release_first: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
    release_second: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl emuterra_ui::local_files::LocalFs for HeldPair {
    fn list(&self, path: &std::path::Path) -> std::io::Result<Vec<emuterra_ui::file_pane::Entry>> {
        if path == self.first {
            let _ = self.first_started.send(());
            let _ = self
                .release_first
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5));
            return Ok(vec![emuterra_ui::file_pane::Entry::file("from-first.txt")]);
        }
        if path == self.second {
            let _ = self.second_started.send(());
            let _ = self
                .release_second
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5));
            return Ok(vec![emuterra_ui::file_pane::Entry::file("from-second.txt")]);
        }
        emuterra_ui::transfer_queue::local_listing(path)
    }
}

/// **A stale listing answer is dropped**: the person asked for one folder,
/// then another before the first answered; the first answer must not land in
/// the second folder's pane.
#[test]
fn a_stale_listing_answer_is_dropped() {
    let initial = tempfile::tempdir().expect("the starting folder");
    let first = tempfile::tempdir().expect("the first folder");
    let second = tempfile::tempdir().expect("the second folder");

    let mut settings = emuterra_session::Settings::default();
    settings
        .set(
            "sftp.local_start_dir",
            initial.path().to_string_lossy().as_ref(),
        )
        .expect("the key takes the folder");
    let mut app = an_app().with_settings(&settings);
    app.open_files_tab();
    let deadline = Instant::now() + Duration::from_secs(5);
    while app
        .files_tab()
        .is_none_or(|tab| tab.local_state != emuterra_ui::file_pane::ListingState::Ready)
        && Instant::now() < deadline
    {
        app.refresh_hits(SIZE);
        app.tick();
        std::thread::sleep(Duration::from_millis(5));
    }

    let (first_started, first_started_rx) = std::sync::mpsc::channel();
    let (second_started, second_started_rx) = std::sync::mpsc::channel();
    let (release_first, release_first_rx) = std::sync::mpsc::channel();
    let (release_second, release_second_rx) = std::sync::mpsc::channel();
    let mut app = app.with_local_fs(std::sync::Arc::new(HeldPair {
        first: first.path().to_path_buf(),
        second: second.path().to_path_buf(),
        first_started,
        second_started,
        release_first: std::sync::Mutex::new(release_first_rx),
        release_second: std::sync::Mutex::new(release_second_rx),
    }));

    app.files_read_local(first.path().to_path_buf());
    first_started_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the worker began the first listing");
    app.files_read_local(second.path().to_path_buf());
    release_first.send(()).expect("the first listing waits");
    second_started_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the worker began the second listing");

    // The first answer is stale: it is drained and dropped while the second
    // one still runs, so the pane stays loading and holds none of its rows.
    for _ in 0..3 {
        app.refresh_hits(SIZE);
        app.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    {
        let tab = app.files_tab().expect("the tab");
        assert_eq!(
            tab.local_path,
            second.path(),
            "the pane is still on the second folder"
        );
        assert_eq!(
            tab.local_state,
            emuterra_ui::file_pane::ListingState::Loading,
            "the stale answer did not finish the second listing"
        );
        assert!(
            !tab.local
                .rows()
                .iter()
                .any(|row| row.entry.name == "from-first.txt"),
            "the stale answer is not in the pane: {:?}",
            tab.local.rows()
        );
    }

    release_second.send(()).expect("the second listing waits");
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.files_tab().is_none_or(|tab| {
        !tab.local
            .rows()
            .iter()
            .any(|row| row.entry.name == "from-second.txt")
    }) {
        app.refresh_hits(SIZE);
        app.tick();
        assert!(
            Instant::now() < deadline,
            "the second listing never arrived"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let tab = app.files_tab().expect("the tab");
    assert_eq!(tab.local_state, emuterra_ui::file_pane::ListingState::Ready);
    assert!(
        !tab.local
            .rows()
            .iter()
            .any(|row| row.entry.name == "from-first.txt"),
        "the stale answer is still dropped"
    );
}

/// A file system whose **removal** is held until the test lets it go, and then
/// refused.
struct HeldRemove {
    started: std::sync::mpsc::Sender<()>,
    release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl emuterra_ui::local_files::LocalFs for HeldRemove {
    fn remove(&self, _path: &std::path::Path) -> std::io::Result<()> {
        let _ = self.started.send(());
        let _ = self
            .release
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(5));
        Err(std::io::Error::other("the share refused it"))
    }
}

/// **Deleting a local folder does not block the UI thread**, and a failure is
/// said whole.
#[test]
fn deleting_a_local_folder_does_not_block_the_ui_thread() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    std::fs::create_dir(dir.path().join("album")).expect("the folder");

    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let mut app = an_app().with_local_fs(std::sync::Arc::new(HeldRemove {
        started: started_tx,
        release: std::sync::Mutex::new(release_rx),
    }));
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local_path = dir.path().to_path_buf();
        tab.local
            .set_entries(vec![emuterra_ui::file_pane::Entry::dir("album")]);
        tab.local.move_cursor(0);
        tab.focus = emuterra_ui::transfer_queue::PaneSide::Local;
    }
    app.files_delete();
    assert!(app.file_ops_is_open(), "the delete panel is up");

    let begun = Instant::now();
    app.file_ops_button(emuterra_ui::file_ops_dialog::DELETE, &[]);
    assert!(
        begun.elapsed() < Duration::from_millis(500),
        "the press waited for the removal: {:?}",
        begun.elapsed()
    );
    started_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the worker began the removal");
    release_tx.send(()).expect("the worker waits");

    let path = dir.path().join("album").display().to_string();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !app.note().contains("the share refused it") {
        app.tick();
        assert!(Instant::now() < deadline, "no answer: {}", app.note());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.note().contains(&path), "{}", app.note());
}

/// Removing a link removes the link and leaves its target.
#[test]
fn removing_a_link_leaves_its_target() {
    use emuterra_ui::local_files::{LocalFs, RealFs};

    let dir = tempfile::tempdir().expect("a temporary directory");
    let target = dir.path().join("target");
    std::fs::create_dir(&target).expect("the target");
    std::fs::write(target.join("kept.txt"), b"x").expect("a file");
    let link = dir.path().join("link");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &link).expect("a link");
    #[cfg(windows)]
    {
        // A junction needs no privilege, unlike a symbolic link.
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&target)
            .output()
            .expect("mklink");
        assert!(made.status.success(), "{made:?}");
    }
    RealFs.remove(&link).expect("the link goes");
    assert!(
        std::fs::symlink_metadata(&link).is_err(),
        "the link is gone"
    );
    assert!(target.join("kept.txt").exists(), "the target stays");
}
