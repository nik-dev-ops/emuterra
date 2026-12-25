//! A played macro **clicks**: the recorded cell is performed through the
//! window's own pointer path, so mouse reporting reaches the program.

use std::io;
use std::sync::{Arc, Mutex};

use emuterra_session::macros::{Gesture, GestureKind, Macro, MacroStore, Step};
use emuterra_ui::app::{Bindings, TerminalApp};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

const WINDOW: (u32, u32) = (900, 700);

/// A transport that keeps every byte the window writes to the program.
struct Recorder {
    written: Arc<Mutex<Vec<u8>>>,
}

impl Transport for Recorder {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    }
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written.lock().expect("lock").extend_from_slice(bytes);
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

/// An app whose program has mouse reporting on, and a macro that holds `steps`.
fn playing(steps: Vec<Step>) -> (TerminalApp, Arc<Mutex<Vec<u8>>>, tempfile::TempDir) {
    let settings = emuterra_session::Settings::default();
    let written = Arc::new(Mutex::new(Vec::new()));
    let session = Session::from_transport(
        Box::new(Recorder {
            written: written.clone(),
        }),
        80,
        24,
    );
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let dir = tempfile::tempdir().expect("a temporary directory");
    MacroStore::new(dir.path())
        .save(&Macro::with_steps("clicker", steps))
        .expect("the macro was written");
    let mut app = TerminalApp::with_session(
        "hosts",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font).expect("the font loads"),
        ),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_macro_dir(dir.path());
    app.active_session_mut()
        .expect("a session")
        .terminal_mut()
        .advance(b"\x1b[?1006h\x1b[?1000h");
    app.refresh_hits(WINDOW);
    (app, written, dir)
}

#[test]
fn a_played_click_reaches_a_program_that_asked_for_the_mouse() {
    let (mut app, written, _dir) =
        playing(vec![Step::Mouse(Gesture::new(GestureKind::Click, 1, 3, 5))]);
    assert!(app.play_macro("clicker"), "{}", app.note());
    app.tick();
    // SGR report: one-based column 6, row 4; press `M`, release `m`.
    let got = String::from_utf8(written.lock().expect("lock").clone()).expect("ascii");
    assert_eq!(got, "\x1b[<0;6;4M\x1b[<0;6;4m", "the click's reports");
}

#[test]
fn a_click_outside_the_pane_stops_the_macro_with_a_note() {
    let (mut app, written, _dir) = playing(vec![Step::Mouse(Gesture::new(
        GestureKind::Click,
        1,
        3,
        500,
    ))]);
    assert!(app.play_macro("clicker"), "{}", app.note());
    app.tick();
    assert!(app.playing_macro().is_none(), "the macro stopped");
    assert!(
        app.note().contains("falls outside the pane"),
        "note: {}",
        app.note()
    );
    assert!(written.lock().expect("lock").is_empty(), "nothing was sent");
}

fn played(g: Gesture) -> String {
    played_with(g, b"")
}

/// `played`, after the program sent `modes` (e.g. button-motion tracking).
fn played_with(g: Gesture, modes: &[u8]) -> String {
    let (mut app, written, _dir) = playing(vec![Step::Mouse(g)]);
    app.active_session_mut()
        .expect("a session")
        .terminal_mut()
        .advance(modes);
    assert!(app.play_macro("clicker"), "{}", app.note());
    app.tick();
    let got = String::from_utf8(written.lock().expect("lock").clone()).expect("ascii");
    got
}

#[test]
fn a_played_drag_is_press_motion_release() {
    let got = played_with(
        Gesture::new(GestureKind::Drag, 1, 3, 5).ending_at(3, 8),
        b"\x1b[?1002h",
    );
    assert!(got.starts_with("\x1b[<0;6;4M"), "press first: {got:?}");
    assert!(got.contains("\x1b[<32;"), "drag motion: {got:?}");
    assert!(
        got.ends_with("\x1b[<0;9;4m"),
        "release at the end cell: {got:?}"
    );
}

#[test]
fn a_played_wheel_goes_in_its_direction_and_count() {
    let down = played(Gesture::new(GestureKind::Wheel, 0, 3, 5).with_notches(-2));
    assert_eq!(down, "\x1b[<65;6;4M\x1b[<65;6;4M", "two notches down");
    let up = played(Gesture::new(GestureKind::Wheel, 0, 3, 5));
    assert_eq!(up, "\x1b[<64;6;4M", "one notch up");
}

#[test]
fn a_played_ctrl_click_carries_the_ctrl_bit() {
    let got = played(
        Gesture::new(GestureKind::Click, 1, 3, 5).with_mods(emuterra_session::macros::MOD_CTRL),
    );
    assert_eq!(got, "\x1b[<16;6;4M\x1b[<16;6;4m");
}
