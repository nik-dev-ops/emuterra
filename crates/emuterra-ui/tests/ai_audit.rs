//! The **suggestion panel's audit seam**.
//!
//! ## The claims this file is for
//!
//! 1. **Every decision the panel makes is written.** *Run here*, *Reject* and
//!    a panel that is **closed without an answer** each write **exactly one**
//!    line, with the word that names the decision: `allowed`, `refused` and
//!    `dismissed`.
//! 2. **The line carries no content.** The command the model proposed, the
//!    prompt and the key are **not** in the log — only the facts: the time,
//!    the tool, the decision, the session and the byte count.
//! 3. **The line goes into the gate's own log**, in the gate's own format,
//!    with the tool field naming the palette (`palette:<action>`).
//!
//! ## The whole chain is exercised
//!
//! The auditor is the **real** one — `src/ai_provider.rs`'s `audit`, the
//! function the shipped binary installs — and the file is a real file in a
//! temporary directory. So the test proves the window's report, the seam and
//! the AI crate's writer at once, and not three halves of them.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emuterra_session::Settings;
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Action as WindowAction, Bindings, TerminalApp};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::mouse::MouseConfig;
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

// The **real** auditor — the file the binary installs. It is not a module of
// the library (the library does not depend on the AI crate), so the target's
// root includes it **once** (`tests/model/main.rs`) and it is named from here.
use crate::ai_provider;

/// The **command** the model proposes — the text that must **not** reach the
/// log.
const ANSWER: &str = "rm -rf /var/log/private";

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

/// A window, a **fake provider** and the **real** auditor.
struct Fixture {
    app: TerminalApp,
    written: Arc<Mutex<Vec<u8>>>,
    /// The audit log's own path.
    audit: std::path::PathBuf,
    /// The temporary directory the log lives in — kept so it outlives the
    /// window.
    _dir: tempfile::TempDir,
}

fn a_window() -> Fixture {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let written = Arc::new(Mutex::new(Vec::new()));
    let session = Session::from_transport(
        Box::new(Recorder {
            written: written.clone(),
        }),
        80,
        24,
    );
    let settings = Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = TerminalApp::with_session(
        "ai-audit",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_mouse(
        MouseConfig::from_settings(&settings),
        Box::new(emuterra_ui::clipboard::MemoryClipboard::new()),
        None,
    )
    .with_settings(&settings);
    // The **fake provider** — the model answers at once.
    app.set_ai_provider(std::sync::Arc::new(|_request| {
        Ok(emuterra_ui::ai_panel::Suggestion::new(ANSWER, "", false))
    }));
    // The **real** auditor, on a **real** file in the temporary directory.
    let mut paths = emuterra_session::paths::Paths::resolve();
    paths.config = dir.path().to_path_buf();
    paths.data = dir.path().to_path_buf();
    paths.cache = dir.path().to_path_buf();
    let audit = paths.ai_audit_file(&settings);
    app.set_ai_auditor(ai_provider::audit(&settings, &paths));
    Fixture {
        app,
        written,
        audit,
        _dir: dir,
    }
}

/// The lines of the audit log, oldest first.
fn lines(fixture: &Fixture) -> Vec<String> {
    match std::fs::read_to_string(&fixture.audit) {
        Ok(text) => text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(str::to_string)
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// `Ctrl+Shift+I` — the palette's chord.
fn palette_chord() -> Key {
    Key {
        code: KeyCode::Char('i'),
        ctrl: true,
        shift: true,
        alt: false,
    }
}

/// A named key with no modifiers.
fn named(code: KeyCode) -> Key {
    Key {
        code,
        ctrl: false,
        shift: false,
        alt: false,
    }
}

/// Opens the palette, chooses the first action — *Explain the last command*,
/// whose slug is `explain` — and waits for the panel the answer opens.
fn open_the_panel(fixture: &mut Fixture) {
    let action = fixture
        .app
        .press(palette_chord())
        .expect("the chord means something");
    assert_eq!(
        action,
        WindowAction::AiPalette,
        "the chord opens the palette"
    );
    fixture.app.apply(action);
    // `Enter` on the first row is *Explain the last command*.
    assert!(fixture.app.press(named(KeyCode::Enter)).is_none());
    for _ in 0..500 {
        fixture.app.poll_ai_answer();
        if fixture.app.ai_panel_is_open() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the suggestion panel never opened — the worker did not answer in 5 s");
}

/// The **one** line the decision wrote, with the facts it must carry.
fn the_one_line(fixture: &Fixture, decision: &str) -> String {
    let written = lines(fixture);
    assert_eq!(
        written.len(),
        1,
        "the decision wrote {} line(s), and one is one: {written:?}",
        written.len()
    );
    let line = &written[0];
    assert!(
        line.contains("\"tool\":\"palette:explain\""),
        "the line names the palette's action: {line}"
    );
    assert!(
        line.contains(&format!("\"decision\":\"{decision}\"")),
        "the line carries the word `{decision}`: {line}"
    );
    assert!(
        !line.contains(ANSWER),
        "the line carries the command the model proposed: {line}"
    );
    assert!(
        !line.contains("/var/log"),
        "the line carries a part of the command: {line}"
    );
    assert!(
        line.contains(&format!("{} bytes", ANSWER.len())),
        "the line carries the byte count and not the text: {line}"
    );
    line.clone()
}

#[test]
fn run_here_writes_one_allowed_line() {
    let mut fixture = a_window();
    open_the_panel(&mut fixture);
    // *Run here* is three steps to the left of the default, *Reject*.
    for _ in 0..3 {
        assert!(fixture.app.press(named(KeyCode::Left)).is_none());
    }
    assert!(fixture.app.press(named(KeyCode::Enter)).is_none());
    assert!(!fixture.app.ai_panel_is_open(), "the panel closed");
    assert_eq!(
        fixture.written.lock().expect("the recorder's lock").clone(),
        ANSWER.as_bytes(),
        "the command was typed as the panel showed it"
    );
    the_one_line(&fixture, "allowed");
}

#[test]
fn reject_writes_one_refused_line() {
    let mut fixture = a_window();
    open_the_panel(&mut fixture);
    // *Reject* is the **default** button, so `Enter` answers it.
    assert!(fixture.app.press(named(KeyCode::Enter)).is_none());
    assert!(!fixture.app.ai_panel_is_open(), "the panel closed");
    assert!(
        fixture
            .written
            .lock()
            .expect("the recorder's lock")
            .is_empty(),
        "the rejection typed into the session"
    );
    the_one_line(&fixture, "refused");
}

#[test]
fn a_closed_panel_writes_one_dismissed_line() {
    let mut fixture = a_window();
    open_the_panel(&mut fixture);
    // `Esc` closes the panel without an answer — a decision **not** to run.
    assert!(fixture.app.press(named(KeyCode::Escape)).is_none());
    assert!(!fixture.app.ai_panel_is_open(), "the panel closed");
    assert!(
        fixture
            .written
            .lock()
            .expect("the recorder's lock")
            .is_empty(),
        "the closed panel typed into the session"
    );
    the_one_line(&fixture, "dismissed");
}

#[test]
fn the_three_decisions_are_three_lines() {
    let mut fixture = a_window();
    // One window, three panels, three decisions — and three lines, in the
    // order they were made.
    open_the_panel(&mut fixture);
    assert!(fixture.app.press(named(KeyCode::Enter)).is_none());
    open_the_panel(&mut fixture);
    assert!(fixture.app.press(named(KeyCode::Escape)).is_none());
    open_the_panel(&mut fixture);
    for _ in 0..3 {
        assert!(fixture.app.press(named(KeyCode::Left)).is_none());
    }
    assert!(fixture.app.press(named(KeyCode::Enter)).is_none());

    let written = lines(&fixture);
    assert_eq!(
        written.len(),
        3,
        "three decisions, three lines: {written:?}"
    );
    assert!(
        written[0].contains("\"decision\":\"refused\""),
        "{}",
        written[0]
    );
    assert!(
        written[1].contains("\"decision\":\"dismissed\""),
        "{}",
        written[1]
    );
    assert!(
        written[2].contains("\"decision\":\"allowed\""),
        "{}",
        written[2]
    );
    for line in &written {
        assert!(
            !line.contains(ANSWER),
            "the line carries the command: {line}"
        );
    }
}
