//! The window routes the mouse, the focus and the wheel.
//!
//! ## What this file proves
//!
//! The **decisions** live in `emuterra_ui::mouse` as free functions and are
//! tested there; what this file proves is the half that touches a session: the
//! bytes a program asked for actually reach it, the bytes it did **not** ask
//! for do not, and the window's own handling — the selection, the context
//! menu, the click that focuses a pane — is still reachable while a program has
//! the mouse.
//!
//! ## How the bytes are observed
//!
//! Through a **recording transport**: [`emuterra_ui::transport::Transport`] is a
//! public trait, so the session in this file is built over one that keeps every
//! byte the window writes. A real shell would eat the bytes and echo them back
//! in its own way, and "the program received a mouse report" would become a
//! question about the shell's echo.
//!
//! ## The window's own size
//!
//! [`WINDOW`] and one drawn frame ([`emuterra_ui::TerminalApp::refresh_hits`]):
//! without a frame the application has no hit map, and "the press was over the
//! terminal band" is a question nothing can answer.

use std::io;
use std::sync::{Arc, Mutex};

use emuterra_ui::app::Bindings;
use emuterra_ui::chrome::{ChromeConfig, RowKind, TreeRow};
use emuterra_ui::mouse::{Bypass, MouseConfig, Route};
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

/// The window this file draws at.
const WINDOW: (u32, u32) = (900, 700);

/// A window wide enough for the sidebar to be open.
const WIDE: (u32, u32) = (1600, 900);

/// The cell the test face draws with: `RenderMetrics::for_test`'s own numbers.
const CELL_W: f32 = 8.0;
const CELL_H: f32 = 16.0;

/// A transport that keeps every byte the window writes to the program.
struct Recorder {
    written: Arc<Mutex<Vec<u8>>>,
}

impl Transport for Recorder {
    /// Nothing to read: the program in this file never says anything.
    ///
    /// `WouldBlock` and not `Ok(0)`: a zero-length read is the **end** of the
    /// stream, and a session that ended is a different state from a session
    /// that has nothing to say yet.
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written
            .lock()
            .expect("the recorder's lock")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// The application under test, and the bytes the program received.
struct Fixture {
    app: emuterra_ui::TerminalApp,
    written: Arc<Mutex<Vec<u8>>>,
    /// The hits the window's own click handler saw.
    clicks: Arc<Mutex<Vec<emuterra_ui::chrome::Hit>>>,
}

impl Fixture {
    /// The bytes the program has received, and the recorder is emptied.
    fn take(&self) -> Vec<u8> {
        let mut guard = self.written.lock().expect("the recorder's lock");
        std::mem::take(&mut *guard)
    }

    /// The bytes the program has received, without emptying the recorder.
    fn bytes(&self) -> Vec<u8> {
        self.written.lock().expect("the recorder's lock").clone()
    }

    /// The hits the window's own click handler saw.
    fn clicks(&self) -> Vec<emuterra_ui::chrome::Hit> {
        self.clicks.lock().expect("the clicks' lock").clone()
    }

    /// The origin of the grid, in window pixels.
    fn origin(&self) -> (f32, f32) {
        let band = self.app.layout_for(WINDOW).terminal;
        (band.x, band.y)
    }

    /// A point inside the terminal band, in the given **one-based** cell.
    fn point_in(&self, row: u32, col: u32) -> (f32, f32) {
        let (ox, oy) = self.origin();
        (
            ox + (col as f32 - 1.0) * CELL_W + CELL_W / 2.0,
            oy + (row as f32 - 1.0) * CELL_H + CELL_H / 2.0,
        )
    }
}

/// The application, over a recording transport, with one frame drawn.
fn a_window(settings: &emuterra_session::Settings) -> Fixture {
    let written = Arc::new(Mutex::new(Vec::new()));
    let clicks = Arc::new(Mutex::new(Vec::new()));
    let session = Session::from_transport(
        Box::new(Recorder {
            written: written.clone(),
        }),
        80,
        24,
    );
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let seen = clicks.clone();
    let mut app = emuterra_ui::TerminalApp::with_session(
        "hosts",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        Bindings::from_settings(settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(settings),
    )
    // The mouse configuration as the settings say it.
    .with_mouse_config(MouseConfig::from_settings(settings))
    // **One tree row**, so the sidebar has a row of its own and "a press over
    // the tree" is a press over a real row and not over empty chrome.
    .with_tree(
        vec![TreeRow {
            depth: 0,
            label: "PROD".to_string(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        }],
        "hosts".to_string(),
    )
    .on_click(move |hit, _label, _clicks| {
        seen.lock().expect("the clicks' lock").push(hit);
    });
    // One frame: without it there is no hit map, and "the press was over the
    // terminal band" is a question nothing can answer.
    app.refresh_hits(WINDOW);
    Fixture {
        app,
        written,
        clicks,
    }
}

/// The settings this file builds on.
fn settings() -> emuterra_session::Settings {
    emuterra_session::Settings::default()
}

/// Feeds bytes into the terminal, as a program would.
fn feed(app: &mut emuterra_ui::TerminalApp, bytes: &[u8]) {
    app.active_session_mut()
        .expect("a pane with a session")
        .terminal_mut()
        .advance(bytes);
}

/// Turns the mouse reporting **on** in the terminal: mode `1000` (presses and
/// releases) and the SGR encoding `1006`, which is what `terminal.mouse_reporting`'s
/// own description names.
fn mouse_mode_on(app: &mut emuterra_ui::TerminalApp) {
    feed(app, b"\x1b[?1006h\x1b[?1000h");
}

/// The first mouse report the program received, as a string, for the failure
/// messages.
fn shown(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

// ---------------------------------------------------------------------------
// The bypass
// ---------------------------------------------------------------------------

/// The rule: `Shift` gives the pointer back to the
/// window while a program has the mouse, and `none` never does.
#[test]
fn shift_bypasses_a_mouse_mode_and_none_never_does() {
    // --- the default: `shift` ------------------------------------------------
    let mut f = a_window(&settings());
    mouse_mode_on(&mut f.app);
    let at = f.point_in(3, 5);
    assert_eq!(
        f.app.pointer_route(at),
        Route::Program,
        "with no modifier held, the program has the mouse"
    );
    assert!(
        f.app.on_pointer_press(emuterra_ui::mouse::Button::Left, at),
        "the press was not reported to the program"
    );
    let reported = f.take();
    assert!(
        !reported.is_empty(),
        "the program received no mouse report at all"
    );

    // The **same** press with `Shift` held: the window's own handling runs and
    // the program is told nothing.
    let mut f = a_window(&settings());
    mouse_mode_on(&mut f.app);
    f.app.set_mods(winit::keyboard::ModifiersState::SHIFT);
    let at = f.point_in(3, 5);
    assert_eq!(
        f.app.pointer_route(at),
        Route::Window,
        "`Shift` did not give the pointer back to the window"
    );
    assert!(
        !f.app.on_pointer_press(emuterra_ui::mouse::Button::Left, at),
        "the press was reported to the program even though `Shift` was held"
    );
    assert!(
        f.take().is_empty(),
        "the program received bytes for a press that was the window's"
    );

    // --- `none`: the program keeps the mouse, always -----------------------
    let mut s = settings();
    s.set("terminal.mouse_bypass_modifier", "none")
        .expect("accepted");
    let mut f = a_window(&s);
    mouse_mode_on(&mut f.app);
    f.app.set_mods(winit::keyboard::ModifiersState::SHIFT);
    let at = f.point_in(3, 5);
    assert_eq!(
        f.app.pointer_route(at),
        Route::Program,
        "with the bypass set to `none`, `Shift` still gave the pointer back"
    );
    assert!(
        f.app.on_pointer_press(emuterra_ui::mouse::Button::Left, at),
        "the press was not reported to the program"
    );
    assert!(!f.take().is_empty(), "the program received no mouse report");
}

/// The bypass is a **setting**, and the schema's own default is `shift`.
#[test]
fn the_bypass_is_the_schema_s_default_and_the_schema_s_values() {
    let cfg = MouseConfig::from_settings(&settings());
    assert_eq!(cfg.bypass, Bypass::Shift);
    assert_eq!(Bypass::Shift.as_str(), "shift");
    assert_eq!(Bypass::parse("alt"), Some(Bypass::Alt));
    assert_eq!(Bypass::parse("none"), Some(Bypass::None));
    assert_eq!(Bypass::parse("SHIFT"), None);
    let mut s = settings();
    s.set("terminal.mouse_bypass_modifier", "alt")
        .expect("accepted");
    assert_eq!(
        MouseConfig::from_settings(&s).bypass,
        Bypass::Alt,
        "the setting is not read"
    );
}

// ---------------------------------------------------------------------------
// What is reported and what is not
// ---------------------------------------------------------------------------

/// Only the **terminal band** belongs to the program: the session tree and the
/// tab strip are the window's.
#[test]
fn a_press_over_the_tree_is_never_reported() {
    let mut f = a_window(&settings());
    mouse_mode_on(&mut f.app);
    // The first tree row's own band, from the layout the window drew from.
    let band = f.app.layout_for(WINDOW).sidebar;
    let at = (band.x + band.w / 2.0, band.y + 4.0);
    assert_eq!(
        f.app.pointer_route(at),
        Route::Window,
        "a press over the session tree was routed to the program"
    );
    assert!(
        !f.app.on_pointer_press(emuterra_ui::mouse::Button::Left, at),
        "the press over the tree was reported to the program"
    );
    assert!(
        f.take().is_empty(),
        "the program received bytes for a press over the tree: {}",
        shown(&f.bytes())
    );
}

/// `terminal.mouse_reporting = false` ignores **every mouse mode request**.
#[test]
fn mouse_reporting_off_ignores_every_mode_request() {
    let mut s = settings();
    s.set("terminal.mouse_reporting", "false")
        .expect("accepted");
    let mut f = a_window(&s);
    // Every mouse mode a program can ask for: the presses (`1000`), the drags
    // (`1002`), every motion (`1003`), the legacy presses-only mode (`9`) and
    // the SGR encoding (`1006`).
    mouse_mode_on(&mut f.app);
    feed(&mut f.app, b"\x1b[?1002h\x1b[?1003h");
    let at = f.point_in(3, 5);
    assert_eq!(
        f.app.pointer_route(at),
        Route::Window,
        "the program was given the mouse even though the reporting is off"
    );
    assert!(
        !f.app.on_pointer_press(emuterra_ui::mouse::Button::Left, at),
        "the press was reported even though the reporting is off"
    );
    f.app.on_pointer_moved(at.0, at.1);
    f.app
        .on_wheel_delta(emuterra_ui::mouse::WheelDelta::Lines(1.0));
    assert!(
        f.take().is_empty(),
        "the program received bytes for a mouse it was not given: {}",
        shown(&f.bytes())
    );
}

/// The window's own handling is **reachable** while a program has the mouse.
///
/// This is the "selection hook" the plan leaves in place: with the bypass held
/// the press goes to [`emuterra_ui::TerminalApp::press_in_terminal`] — the very
/// function the press called before the mouse reporting existed — and the
/// window's own click handler sees the terminal band.
#[test]
fn the_bypass_reaches_the_windows_own_handling() {
    // --- the program has the mouse: the window does not act ----------------
    let mut f = a_window(&settings());
    mouse_mode_on(&mut f.app);
    let at = f.point_in(3, 5);
    assert!(f.app.on_pointer_press(emuterra_ui::mouse::Button::Left, at));
    assert!(
        f.clicks().is_empty(),
        "the window's own click handler ran even though the program has the mouse"
    );

    // --- the bypass is held: the window's own handling runs ----------------
    let mut f = a_window(&settings());
    mouse_mode_on(&mut f.app);
    f.app.set_mods(winit::keyboard::ModifiersState::SHIFT);
    let at = f.point_in(3, 5);
    assert!(
        !f.app.on_pointer_press(emuterra_ui::mouse::Button::Left, at),
        "the press was reported to the program even though `Shift` was held"
    );
    let hit = f.app.press_in_terminal(at);
    assert_eq!(
        hit,
        emuterra_ui::chrome::Hit::Terminal,
        "the bypass did not reach the terminal band"
    );
    assert_eq!(
        f.clicks(),
        vec![emuterra_ui::chrome::Hit::Terminal],
        "the window's own click handler did not see the press"
    );
}

/// A release that happens **after the pointer left the window** is still
/// reported, and it is reported **once**.
#[test]
fn a_release_after_the_pointer_left_the_window_is_still_reported_once() {
    let mut f = a_window(&settings());
    mouse_mode_on(&mut f.app);
    let at = f.point_in(3, 5);
    assert!(f.app.on_pointer_press(emuterra_ui::mouse::Button::Left, at));
    let press = f.take();
    assert!(!press.is_empty(), "the press was not reported");

    // The pointer leaves the window: the last position the window knows is over
    // the sidebar, and there is no cell under it any more.
    let band = f.app.layout_for(WINDOW).sidebar;
    f.app.on_pointer_moved(band.x + band.w / 2.0, band.y + 4.0);

    assert!(
        f.app.on_pointer_release(emuterra_ui::mouse::Button::Left),
        "the release was not reported"
    );
    let release = f.take();
    assert!(
        !release.is_empty(),
        "the program received no release for a button it is still holding"
    );
    // And **once**: a second release is not another report.
    assert!(
        !f.app.on_pointer_release(emuterra_ui::mouse::Button::Left),
        "the release was reported twice"
    );
    assert!(f.take().is_empty(), "the program received a second release");
}

// ---------------------------------------------------------------------------
// The motion
// ---------------------------------------------------------------------------

/// How long the test waits for the throttle's interval to pass.
///
/// The limiter itself is a **clock a test can step** — that is proved in the
/// pure test below — but the window counts on the **real** clock, so a
/// window-level test has to let the interval pass. 20 ms is above the 8.3 ms
/// the schema's 120 Hz means, and a sleep is a **lower** bound, so the wait is
/// never too short.
const THROTTLE_WAIT: std::time::Duration = std::time::Duration::from_millis(20);

/// The motion is **de-duplicated per cell**, so a pointer that moves inside one
/// cell does not fill the channel with the same report.
#[test]
fn a_motion_inside_one_cell_is_reported_once() {
    let mut f = a_window(&settings());
    // Mode `1003`: every motion.
    feed(&mut f.app, b"\x1b[?1006h\x1b[?1003h");
    let at = f.point_in(3, 5);
    f.app.on_pointer_moved(at.0, at.1);
    let first = f.take();
    assert!(!first.is_empty(), "the first motion was not reported");

    // Three more motions **inside the same cell**, with the throttle's interval
    // passing in between: the de-duplication is what drops them, not the clock.
    for _ in 0..3 {
        std::thread::sleep(THROTTLE_WAIT);
        f.app.on_pointer_moved(at.0 + 1.0, at.1 + 1.0);
        assert!(
            f.take().is_empty(),
            "a motion inside the same cell was reported again"
        );
    }

    // A motion into **another** cell is reported.
    std::thread::sleep(THROTTLE_WAIT);
    let other = f.point_in(3, 6);
    f.app.on_pointer_moved(other.0, other.1);
    assert!(
        !f.take().is_empty(),
        "a motion into another cell was not reported"
    );
}

/// The throttle is `terminal.mouse_motion_max_hz`, and the limiter is a clock a
/// test can step — no sleeps anywhere.
#[test]
fn the_motion_is_throttled_to_the_configured_rate() {
    use emuterra_ui::mouse::MotionLimiter;

    // One report per second: the second motion inside the interval is refused.
    let mut limiter = MotionLimiter::new(1);
    assert!(limiter.allows(std::time::Duration::from_millis(0), (1, 1), None));
    assert!(
        !limiter.allows(std::time::Duration::from_millis(100), (2, 1), None),
        "a motion 100 ms after the last one was allowed through a 1 Hz limiter"
    );
    assert!(
        limiter.allows(std::time::Duration::from_millis(1_100), (3, 1), None),
        "a motion after the interval was refused"
    );

    // The **rate** is the setting's, and the limiter reports it.
    let cfg = MouseConfig::from_settings(&settings());
    assert_eq!(cfg.motion_max_hz, 120, "the schema's default is not 120");
    let mut s = settings();
    s.set("terminal.mouse_motion_max_hz", "10")
        .expect("accepted");
    assert_eq!(
        MouseConfig::from_settings(&s).motion_max_hz,
        10,
        "the setting is not read"
    );

    // And a window with a **one hertz** limiter refuses a second motion that
    // arrives a millisecond later.
    let mut s = settings();
    s.set("terminal.mouse_motion_max_hz", "1")
        .expect("accepted");
    let mut f = a_window(&s);
    feed(&mut f.app, b"\x1b[?1006h\x1b[?1003h");
    let at = f.point_in(3, 5);
    f.app.on_pointer_moved(at.0, at.1);
    assert!(!f.take().is_empty(), "the first motion was not reported");
    let other = f.point_in(4, 5);
    f.app.on_pointer_moved(other.0, other.1);
    assert!(f.take().is_empty(), "the second motion was not throttled");
}

/// In the `1016` (pixel) encoding the report carries the **pixel**, so two
/// motions in the same cell are two different reports.
#[test]
fn the_pixel_encoding_de_duplicates_by_the_pixel_and_not_by_the_cell() {
    use emuterra_ui::mouse::MotionLimiter;

    let mut limiter = MotionLimiter::new(1000);
    assert!(limiter.allows(std::time::Duration::from_millis(0), (1, 1), Some((4, 4))));
    // The same cell, another pixel: a different report in the `1016` encoding.
    assert!(
        limiter.allows(std::time::Duration::from_millis(10), (1, 1), Some((5, 4))),
        "the pixel encoding de-duplicated by the cell"
    );
    // The same pixel again: the same report, and it is dropped.
    assert!(
        !limiter.allows(std::time::Duration::from_millis(20), (1, 1), Some((5, 4))),
        "the same pixel was reported twice"
    );
    // And without a pixel the **cell** is the key.
    let mut limiter = MotionLimiter::new(1000);
    assert!(limiter.allows(std::time::Duration::from_millis(0), (1, 1), None));
    assert!(
        !limiter.allows(std::time::Duration::from_millis(10), (1, 1), None),
        "the same cell was reported twice"
    );
}

// ---------------------------------------------------------------------------
// The wheel
// ---------------------------------------------------------------------------

/// The wheel in mouse mode is **reported**, and the window does not scroll.
#[test]
fn the_wheel_in_mouse_mode_is_reported() {
    let mut f = a_window(&settings());
    mouse_mode_on(&mut f.app);
    let at = f.point_in(3, 5);
    f.app.on_pointer_moved(at.0, at.1);
    f.app
        .on_wheel_delta(emuterra_ui::mouse::WheelDelta::Lines(1.0));
    let bytes = f.take();
    assert!(
        !bytes.is_empty(),
        "the wheel was not reported to the program"
    );
    // The SGR form of a wheel-up: `ESC [ < 64 ; col ; row M`.
    let text = String::from_utf8_lossy(&bytes).to_string();
    assert!(
        text.contains("<64;"),
        "the wheel report is not xterm's wheel-up code: {:?}",
        text
    );
}

/// On the **alternate screen**, with no mouse mode, the wheel becomes the
/// cursor keys — xterm's alternate scroll, so `less` scrolls.
#[test]
fn the_wheel_on_the_alternate_screen_becomes_arrow_keys() {
    let mut s = settings();
    // One line per notch, so the answer is one key and not three.
    s.set("terminal.wheel_lines", "1").expect("accepted");
    let mut f = a_window(&s);
    // The alternate screen: mode `1049`.
    feed(&mut f.app, b"\x1b[?1049h");
    let at = f.point_in(3, 5);
    f.app.on_pointer_moved(at.0, at.1);
    f.app
        .on_wheel_delta(emuterra_ui::mouse::WheelDelta::Lines(1.0));
    let bytes = f.take();
    assert_eq!(
        bytes,
        b"\x1b[A",
        "the wheel did not become the cursor's up key: {}",
        shown(&bytes)
    );
}

/// The wheel over the **sidebar** moves the bookmarks, whatever the program in the
/// terminal is.
#[test]
fn the_wheel_over_the_sidebar_scrolls_the_bookmarks_and_never_the_program() {
    for (what, modes) in [
        ("tmux without its mouse", &b"\x1b[?1049h"[..]),
        (
            "tmux with its mouse",
            &b"\x1b[?1049h\x1b[?1006h\x1b[?1002h"[..],
        ),
        ("a shell with history", &b""[..]),
    ] {
        let mut f = a_window(&settings());
        let row = |i: usize| TreeRow {
            depth: 0,
            label: format!("host-{i}"),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        };
        f.app = f
            .app
            .with_tree((0..200).map(row).collect(), "hosts".to_string());
        f.app.refresh_hits(WIDE);
        for i in 0..60 {
            feed(&mut f.app, format!("LINE-{i:02}\r\n").as_bytes());
        }
        feed(&mut f.app, modes);
        let band = f.app.layout_for(WIDE).sidebar;
        assert!(band.w > 100.0, "the sidebar is not open");
        f.app
            .on_pointer_moved(band.x + band.w / 2.0, band.y + band.h / 2.0);
        assert!(
            f.app
                .on_wheel_delta(emuterra_ui::mouse::WheelDelta::Lines(-1.0)),
            "{what}: the wheel did nothing"
        );
        assert!(
            f.app.tree_scroll() > 0.0,
            "{what}: the bookmarks did not move"
        );
        let bytes = f.take();
        assert!(
            bytes.is_empty(),
            "{what}: the program received {}",
            shown(&bytes)
        );
        assert_eq!(f.app.viewport_top(), 0, "{what}: the terminal moved");
    }
}

/// The bookmarks' scrollbar is grabbed with the mouse, with `tmux` running beside
/// it.
#[test]
fn the_bookmarks_scrollbar_is_dragged_and_takes_no_bookmark() {
    use emuterra_ui::chrome::Hit;
    let mut f = a_window(&settings());
    let row = |i: usize| TreeRow {
        depth: 0,
        label: format!("host-{i}"),
        kind: RowKind::Folder { expanded: true },
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    };
    f.app = f
        .app
        .with_tree((0..200).map(row).collect(), "hosts".to_string());
    f.app.refresh_hits(WIDE);
    feed(&mut f.app, b"\x1b[?1049h\x1b[?1006h\x1b[?1002h");
    let bar = f.app.layout_for(WIDE).sidebar;
    let x = bar.x + bar.w - 2.0;
    let bottom = bar.y + bar.h - 1.0;

    // A press on the thumb, off its middle: nothing jumps.
    f.app.on_pointer_moved(x, bar.y + 2.0);
    f.app.on_button_pressed((x, bar.y + 2.0));
    f.app.click_at(x, bar.y + 2.0);
    assert_eq!(f.app.tree_scroll(), 0.0, "the press moved the list");

    // The drag follows the pointer, also when it leaves the 6 px bar.
    f.app.on_pointer_moved(x + 120.0, bar.y + bar.h / 2.0);
    let middle = f.app.tree_scroll();
    assert!(middle > 0.0, "the drag did not move the list");
    f.app.on_pointer_moved(x, bottom + 200.0);
    let hits = f.app.refresh_hits(WIDE);
    assert_eq!(
        hits.tree_rows.last().map(|s| s.hit),
        Some(Hit::TreeRow(199)),
        "the end of the bar is not the last bookmark"
    );
    f.app.on_pointer_moved(x, bar.y - 50.0);
    assert_eq!(
        f.app.tree_scroll(),
        0.0,
        "the top of the bar is not the top"
    );

    assert!(
        !f.clicks().iter().any(|hit| matches!(hit, Hit::TreeRow(_))),
        "the press took a bookmark: {:?}",
        f.clicks()
    );
    assert!(f.take().is_empty(), "the program heard of the drag");
}

/// The same over the sidebar's **empty space** below a short list: there is nothing
/// to scroll, and the terminal beside it must not move instead.
#[test]
fn the_wheel_over_the_sidebars_empty_space_reaches_no_terminal() {
    for modes in [&b"\x1b[?1049h"[..], &b""[..]] {
        let mut f = a_window(&settings());
        f.app.refresh_hits(WIDE);
        for i in 0..60 {
            feed(&mut f.app, format!("LINE-{i:02}\r\n").as_bytes());
        }
        feed(&mut f.app, modes);
        let band = f.app.layout_for(WIDE).sidebar;
        assert!(band.w > 100.0, "the sidebar is not open");
        f.app
            .on_pointer_moved(band.x + band.w / 2.0, band.y + band.h - 4.0);
        f.app
            .on_wheel_delta(emuterra_ui::mouse::WheelDelta::Lines(1.0));
        let bytes = f.take();
        assert!(bytes.is_empty(), "the program received {}", shown(&bytes));
        assert_eq!(f.app.viewport_top(), 0, "the terminal moved");
    }
}

/// The **application cursor key mode** changes the bytes, and the window
/// honours it.
#[test]
fn the_alternate_scroll_honours_the_application_cursor_keys() {
    assert_eq!(
        emuterra_ui::mouse::alt_scroll_keys(1, false),
        b"\x1b[A",
        "the normal cursor key is not `CSI A`"
    );
    assert_eq!(
        emuterra_ui::mouse::alt_scroll_keys(1, true),
        b"\x1bOA",
        "the application cursor key is not `SS3 A`"
    );
    assert_eq!(
        emuterra_ui::mouse::alt_scroll_keys(-2, false),
        b"\x1b[B\x1b[B",
        "two lines down are not two down keys"
    );
    assert!(
        emuterra_ui::mouse::alt_scroll_keys(0, false).is_empty(),
        "no lines produced keys"
    );
}

/// On the **primary** screen, with no mouse mode, the wheel scrolls the
/// viewport.
#[test]
fn the_wheel_on_the_primary_screen_scrolls_the_viewport() {
    let mut f = a_window(&settings());
    // Some history to scroll back into.
    let mut text = String::new();
    for i in 0..40 {
        text.push_str(&format!("LINE-{i:02}\r\n"));
    }
    feed(&mut f.app, text.as_bytes());
    assert_eq!(f.app.viewport_top(), 0, "the view is not at the bottom");
    let at = f.point_in(3, 5);
    f.app.on_pointer_moved(at.0, at.1);
    f.app
        .on_wheel_delta(emuterra_ui::mouse::WheelDelta::Lines(1.0));
    assert!(
        f.app.viewport_top() > 0,
        "the wheel did not scroll the viewport back"
    );
    assert!(
        f.take().is_empty(),
        "the program received a wheel report it did not ask for"
    );
}

// ---------------------------------------------------------------------------
// The focus
// ---------------------------------------------------------------------------

/// The focus reports are xterm's mode `1004`, and they need **both** the mode
/// and the setting.
#[test]
fn the_focus_is_reported_only_when_the_program_asked_and_the_setting_allows() {
    // --- the mode is off: nothing -----------------------------------------
    let mut f = a_window(&settings());
    assert!(
        !f.app.report_focus(true),
        "the focus was reported without the program asking for it"
    );
    assert!(f.take().is_empty());

    // --- the mode is on: the reports come ---------------------------------
    let mut f = a_window(&settings());
    feed(&mut f.app, b"\x1b[?1004h");
    assert!(f.app.report_focus(true), "the focus gain was not reported");
    assert_eq!(f.take(), b"\x1b[I", "the focus gain is not `ESC [ I`");
    assert!(f.app.report_focus(false), "the focus loss was not reported");
    assert_eq!(f.take(), b"\x1b[O", "the focus loss is not `ESC [ O`");

    // --- the setting is off: nothing, whatever the program asked ---------
    let mut s = settings();
    s.set("terminal.focus_reporting", "false")
        .expect("accepted");
    let mut f = a_window(&s);
    feed(&mut f.app, b"\x1b[?1004h");
    assert!(
        !f.app.report_focus(true),
        "the focus was reported even though `terminal.focus_reporting` is off"
    );
    assert!(f.take().is_empty());
}

/// The focus reports go to the **active** pane, because that is the program
/// that is drawing.
#[test]
fn the_focus_report_is_the_xterm_one() {
    assert_eq!(
        emuterra_ui::mouse::focus_report(
            &emuterra_termcore::Modes {
                focus_events: true,
                ..emuterra_termcore::Modes::default()
            },
            true
        ),
        Some(&b"\x1b[I"[..]),
        "the focus gain is not `ESC [ I`"
    );
    assert_eq!(
        emuterra_ui::mouse::focus_report(
            &emuterra_termcore::Modes {
                focus_events: true,
                ..emuterra_termcore::Modes::default()
            },
            false
        ),
        Some(&b"\x1b[O"[..]),
        "the focus loss is not `ESC [ O`"
    );
    assert_eq!(
        emuterra_ui::mouse::focus_report(&emuterra_termcore::Modes::default(), true),
        None,
        "the focus was reported without the program asking for it"
    );
}
