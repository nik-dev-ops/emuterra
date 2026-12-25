//! Two-step chords: the window fires them.
//!
//! `ui.help_key = "ctrl+k h"` is the chord used throughout; its action is `ShowHelp`.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Action, Bindings};
use emuterra_ui::chrome::{ChromeConfig, RowKind, TreeRow};
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

const WINDOW: (u32, u32) = (1200, 800);

/// A transport that keeps every byte the window writes to the program.
struct Recorder {
    written: Arc<Mutex<Vec<u8>>>,
}

impl Transport for Recorder {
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

struct Fixture {
    app: emuterra_ui::TerminalApp,
    written: Arc<Mutex<Vec<u8>>>,
}

impl Fixture {
    fn sent(&self) -> Vec<u8> {
        self.written.lock().expect("the recorder's lock").clone()
    }
}

/// The window over a recording transport, with three hosts in the tree.
fn a_window() -> Fixture {
    let written = Arc::new(Mutex::new(Vec::new()));
    let session = Session::from_transport(
        Box::new(Recorder {
            written: written.clone(),
        }),
        80,
        24,
    );
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("settings.toml");
    emuterra_session::Settings::update(&path, "ui.help_key", "ctrl+k h")
        .expect("a chord is written");
    let settings = emuterra_session::Settings::load(&path).expect("the file loads");
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let rows = ["web-1", "db-1", "cache-1"]
        .into_iter()
        .map(|label| TreeRow {
            depth: 0,
            label: label.to_string(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        })
        .collect();
    let mut app = emuterra_ui::TerminalApp::with_session(
        "hosts",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        Bindings::from_settings_lenient(&settings),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_settings(&settings)
    .with_tree(rows, "hosts".to_string());
    app.refresh_hits(WINDOW);
    Fixture { app, written }
}

fn ctrl_k() -> Key {
    Key {
        code: KeyCode::Char('k'),
        ctrl: true,
        shift: false,
        alt: false,
    }
}

fn plain(c: char) -> Key {
    Key {
        code: KeyCode::Char(c),
        ctrl: false,
        shift: false,
        alt: false,
    }
}

#[test]
fn a_chord_fires_on_its_second_press() {
    let mut f = a_window();
    let t = Instant::now();
    assert_eq!(f.app.press_at(ctrl_k(), t), None, "the prefix is swallowed");
    assert!(f.app.chord_is_pending());
    assert_eq!(f.app.press_at(plain('h'), t), Some(Action::ShowHelp));
    assert!(!f.app.chord_is_pending(), "the prefix is spent");
}

#[test]
fn a_chord_prefix_never_reaches_the_shell() {
    let mut f = a_window();
    let t = Instant::now();
    f.app.press_at(ctrl_k(), t);
    f.app.press_at(plain('h'), t);
    assert!(
        f.sent().is_empty(),
        "neither press reached the shell: {:?}",
        f.sent()
    );
    // Positive control: a plain key does reach the shell through the same path.
    if let Some(Action::Write(bytes)) = f.app.press_at(plain('x'), t) {
        f.app.apply(Action::Write(bytes));
    }
    assert_eq!(f.sent(), b"x", "the recorder records what is written");
}

#[test]
fn a_second_press_that_completes_nothing_is_handled_as_itself() {
    let mut f = a_window();
    let t = Instant::now();
    f.app.press_at(ctrl_k(), t);
    let got = f.app.press_at(plain('z'), t);
    assert!(
        matches!(got, Some(Action::Write(ref b)) if b == b"z"),
        "{got:?}"
    );
    assert!(!f.app.chord_is_pending(), "the prefix is cleared");
}

#[test]
fn a_pending_prefix_expires_after_the_timeout() {
    let mut f = a_window();
    let t = Instant::now();
    f.app.press_at(ctrl_k(), t);
    // The default is 1000 ms; a press 5 s later is not the chord's second press.
    let got = f.app.press_at(plain('h'), t + Duration::from_secs(5));
    assert!(
        matches!(got, Some(Action::Write(ref b)) if b == b"h"),
        "{got:?}"
    );
    assert!(!f.app.chord_is_pending());
}

#[test]
fn a_pending_prefix_is_shown_on_the_status_strip_and_cleared() {
    let mut f = a_window();
    let t = Instant::now();
    assert!(!f.app.status_strip("12:00").note.contains("Ctrl+K"));
    f.app.press_at(ctrl_k(), t);
    let note = f.app.status_strip("12:00").note;
    assert!(note.contains("Ctrl+K"), "{note}");
    f.app.expire_chord(t + Duration::from_secs(5));
    assert!(!f.app.status_strip("12:00").note.contains("Ctrl+K"));
}

#[test]
fn a_chord_whose_prefix_is_a_whole_binding_is_refused() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("settings.toml");
    emuterra_session::Settings::update(&path, "ui.help_key", "ctrl+k h").expect("written");
    emuterra_session::Settings::update(&path, "terminal.close_tab_key", "ctrl+k").expect("written");
    let settings = emuterra_session::Settings::load(&path).expect("loads");
    let bindings = Bindings::from_settings_lenient(&settings);
    assert!(
        bindings.refused.contains(&"ui.help_key"),
        "{:?}",
        bindings.refused
    );
}

/// `press_at` takes the instant the press happened at and uses it for the caret's
/// blink restart, instead of reading the clock again.
#[test]
fn press_at_stamps_the_caret_with_the_instant_it_was_given() {
    let mut f = a_window();
    let earlier = Instant::now()
        .checked_sub(Duration::from_secs(5))
        .expect("the clock is more than five seconds old");
    f.app.press_at(plain('x'), earlier);
    assert!(
        f.app.cursor_elapsed_ms() >= 5_000,
        "the keystroke happened five seconds ago, not now: {} ms",
        f.app.cursor_elapsed_ms()
    );
}
