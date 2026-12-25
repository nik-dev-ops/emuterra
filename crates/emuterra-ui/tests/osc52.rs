//! **`OSC 52` in the window**.
//!
//! ## What is proved here
//!
//! * a program that asks to change the clipboard **opens a panel** — the
//!   clipboard is not changed before the person says yes;
//! * **Cancel is the default**, and a cancelled request leaves the clipboard
//!   **exactly** as it was;
//! * accepting the panel puts the payload on the clipboard;
//! * a **read** is refused unless the person allowed reads, and even then it
//!   is answered only on a **focused** window;
//! * an over-cap payload is refused **with its size** on the status strip;
//! * every outcome says what happened.
//!
//! ## The clipboard is a **test double**
//!
//! The system's clipboard is never touched: the window is built over
//! [`MemoryClipboard`], which holds the text in this process. A test that
//! changed the person's real clipboard would be a test that changes the world.

use std::io;
use std::sync::{Arc, Mutex};

use emuterra_session::Settings;
use emuterra_termcore::osc52::{Osc52Request, Osc52Selection};
use emuterra_ui::app::Bindings;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::clipboard::{Clipboard, MemoryClipboard};
use emuterra_ui::osc52::{Osc52Outcome, Osc52Policy};
use emuterra_ui::session::Session;
use emuterra_ui::transport::Transport;

/// A transport that keeps every byte the window writes to the program.
struct Recorder {
    written: Arc<Mutex<Vec<u8>>>,
    /// The bytes the program sent, which the test pushes into the session.
    incoming: Arc<Mutex<Vec<u8>>>,
}

impl Transport for Recorder {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut incoming = self.incoming.lock().expect("the recorder's lock");
        if incoming.is_empty() {
            return Err(io::Error::from(io::ErrorKind::WouldBlock));
        }
        let n = incoming.len().min(buf.len());
        buf[..n].copy_from_slice(&incoming[..n]);
        incoming.drain(..n);
        Ok(n)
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

    fn child_status(&mut self) -> io::Result<Option<emuterra_ui::transport::TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// The window, over a recording transport, with a clipboard of our own.
struct Fixture {
    app: emuterra_ui::TerminalApp,
    written: Arc<Mutex<Vec<u8>>>,
    incoming: Arc<Mutex<Vec<u8>>>,
    clipboard: Arc<Mutex<MemoryClipboard>>,
}

impl Fixture {
    /// The bytes the program has received.
    fn bytes(&self) -> Vec<u8> {
        self.written.lock().expect("the recorder's lock").clone()
    }

    /// The program sends `bytes` to the terminal.
    fn send(&self, bytes: &[u8]) {
        self.incoming
            .lock()
            .expect("the recorder's lock")
            .extend_from_slice(bytes);
    }
}

/// A window with the given settings and a clipboard holding `text`.
fn a_window(settings: &Settings, text: &str) -> Fixture {
    let written = Arc::new(Mutex::new(Vec::new()));
    let incoming = Arc::new(Mutex::new(Vec::new()));
    // The session is built with the **settings' own** configuration — the
    // same call the shipped binary makes — so the cap the engine applies and
    // the cap the window's policy knows are the same number. A test that
    // built the two separately would be testing two configurations.
    let config = emuterra_ui::session::config_from_settings(
        settings,
        &emuterra_session::paths::Paths::resolve(),
    );
    let session = Session::from_transport_with_config(
        Box::new(Recorder {
            written: written.clone(),
            incoming: incoming.clone(),
        }),
        80,
        24,
        config,
    );
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    // The clipboard is behind an `Arc` so the test can read what it holds
    // after the window has taken it — `MemoryClipboard` is behind a `Box` in
    // the window, and the window owns that box.
    let clipboard = Arc::new(Mutex::new(MemoryClipboard::holding(text)));
    let app = emuterra_ui::TerminalApp::with_session(
        "osc52",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        Bindings::from_settings(settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(settings),
    )
    .with_mouse(
        emuterra_ui::mouse::MouseConfig::from_settings(settings),
        Box::new(ClipboardInAnArc(clipboard.clone())),
        None,
    )
    .with_osc52_policy(Osc52Policy::from_settings(settings));
    Fixture {
        app,
        written,
        incoming,
        clipboard,
    }
}

/// A clipboard that shares its text with the test.
///
/// The window owns a `Box<dyn Clipboard>` and the test wants to read what is
/// on it afterwards, so the text lives behind an `Arc` and this is the
/// `Clipboard` that reads and writes it.
struct ClipboardInAnArc(Arc<Mutex<MemoryClipboard>>);

impl Clipboard for ClipboardInAnArc {
    fn set_text(&mut self, text: &str) -> Result<(), emuterra_ui::clipboard::ClipError> {
        self.0.lock().expect("the clipboard's lock").set_text(text)
    }

    fn get_text(&self) -> Result<String, emuterra_ui::clipboard::ClipError> {
        self.0.lock().expect("the clipboard's lock").get_text()
    }

    fn has_text(&self) -> bool {
        self.0.lock().expect("the clipboard's lock").has_text()
    }

    fn is_available(&self) -> bool {
        self.0.lock().expect("the clipboard's lock").is_available()
    }
}

/// The text on the clipboard.
fn clipboard_text(fixture: &Fixture) -> String {
    fixture
        .clipboard
        .lock()
        .expect("the clipboard's lock")
        .get_text()
        .unwrap_or_default()
}

/// The base64 of `text`.
fn b64(text: &str) -> String {
    emuterra_termcore::osc52::encode_base64(text.as_bytes())
}

/// The `OSC 52` sequence that writes to the clipboard.
fn write(text: &str) -> Vec<u8> {
    format!("\x1b]52;c;{}\x1b\\", b64(text)).into_bytes()
}

/// The window's frame — the pump, the drain and the drawing.
///
/// **Twice**, because the pump reads the transport's bytes and the drain
/// acts on what the pump read: one frame is enough for the bytes to arrive
/// and one for the request to be handled, and a test that only did one
/// would be testing the schedule rather than the feature.
fn tick(app: &mut emuterra_ui::TerminalApp) {
    app.tick();
    app.tick();
}

#[test]
fn a_write_from_the_server_opens_a_panel_and_changes_nothing_yet() {
    let settings = Settings::default();
    let mut fixture = a_window(&settings, "before");
    fixture.send(&write("after"));
    tick(&mut fixture.app);
    assert!(
        fixture.app.osc52_dialog_is_open(),
        "the server's request was not asked about"
    );
    assert_eq!(
        clipboard_text(&fixture),
        "before",
        "the clipboard was changed before the person said yes"
    );
}

#[test]
fn cancelling_leaves_the_clipboard_exactly_as_it_was() {
    let settings = Settings::default();
    let mut fixture = a_window(&settings, "before");
    fixture.send(&write("after"));
    tick(&mut fixture.app);
    assert!(fixture.app.osc52_dialog_is_open());
    fixture.app.osc52_button(emuterra_ui::osc52::CANCEL);
    assert_eq!(
        clipboard_text(&fixture),
        "before",
        "a cancelled request changed the clipboard"
    );
    assert!(
        fixture.app.note().contains("cancelled"),
        "the status strip does not say the request was cancelled: {}",
        fixture.app.note()
    );
}

#[test]
fn accepting_the_panel_puts_the_payload_on_the_clipboard() {
    let settings = Settings::default();
    let mut fixture = a_window(&settings, "before");
    fixture.send(&write("after"));
    tick(&mut fixture.app);
    assert!(fixture.app.osc52_dialog_is_open());
    fixture.app.osc52_button(emuterra_ui::osc52::ACCEPT);
    assert_eq!(
        clipboard_text(&fixture),
        "after",
        "the accepted request did not reach the clipboard"
    );
    assert!(
        fixture.app.note().contains("clipboard"),
        "the status strip does not say what happened: {}",
        fixture.app.note()
    );
}

#[test]
fn a_write_without_the_confirmation_goes_straight_to_the_clipboard() {
    let mut settings = Settings::default();
    settings
        .set("terminal.osc52_require_confirm", "false")
        .expect("the setting is written");
    let mut fixture = a_window(&settings, "before");
    fixture.send(&write("after"));
    tick(&mut fixture.app);
    assert!(
        !fixture.app.osc52_dialog_is_open(),
        "the request was asked about although the confirmation is off"
    );
    assert_eq!(
        clipboard_text(&fixture),
        "after",
        "the request did not reach the clipboard"
    );
}

#[test]
fn a_read_is_refused_and_the_server_is_told_nothing() {
    let settings = Settings::default();
    let mut fixture = a_window(&settings, "secret");
    fixture.send(b"\x1b]52;?\x1b\\");
    tick(&mut fixture.app);
    assert_eq!(
        fixture.bytes(),
        Vec::<u8>::new(),
        "the server was given the clipboard although reads are not allowed"
    );
    assert!(
        fixture.app.note().contains("refused"),
        "the status strip does not say the read was refused: {}",
        fixture.app.note()
    );
}

#[test]
fn an_allowed_read_is_refused_on_a_window_that_does_not_have_the_focus() {
    let mut settings = Settings::default();
    settings
        .set("terminal.osc52_allow_read", "true")
        .expect("the setting is written");
    let mut fixture = a_window(&settings, "secret");
    // The window does **not** have the keyboard: its person is looking
    // somewhere else, and the clipboard must not leave this machine.
    fixture.app.set_focused(false);
    fixture.send(b"\x1b]52;?\x1b\\");
    tick(&mut fixture.app);
    assert_eq!(
        fixture.bytes(),
        Vec::<u8>::new(),
        "the server was given the clipboard although the window is not focused"
    );
    assert!(
        fixture.app.note().contains("refused"),
        "the status strip does not say the read was refused: {}",
        fixture.app.note()
    );
}

#[test]
fn an_allowed_read_on_a_focused_window_is_answered() {
    let mut settings = Settings::default();
    settings
        .set("terminal.osc52_allow_read", "true")
        .expect("the setting is written");
    let mut fixture = a_window(&settings, "secret");
    fixture.app.set_focused(true);
    fixture.send(b"\x1b]52;?\x1b\\");
    tick(&mut fixture.app);
    let answer = fixture.bytes();
    assert!(
        answer.starts_with(b"\x1b]52;c;"),
        "the server was not answered with the clipboard: {answer:?}"
    );
    // The answer carries the clipboard's text **base64-encoded** — the same
    // encoding a write arrives in.
    assert!(
        answer
            .windows(8)
            .any(|w| w == emuterra_termcore::osc52::encode_base64(b"secret").as_bytes()),
        "the answer does not carry the clipboard's text: {answer:?}"
    );
}

#[test]
fn an_over_cap_payload_is_refused_with_its_size() {
    let mut settings = Settings::default();
    // The cap is the **encoded** length, so sixteen bytes of cap and a
    // thirty-two byte payload is over it.
    settings
        .set("terminal.osc52_max_bytes", "16")
        .expect("the key is a number");
    let mut fixture = a_window(&settings, "before");
    let huge = "A".repeat(32);
    fixture.send(&write(&huge));
    tick(&mut fixture.app);
    assert!(
        !fixture.app.osc52_dialog_is_open(),
        "an over-cap payload was asked about"
    );
    assert_eq!(
        clipboard_text(&fixture),
        "before",
        "an over-cap payload reached the clipboard"
    );
    let note = fixture.app.note();
    assert!(note.contains("over the limit"), "{note}");
    // The size that is named is the **encoded** one — the cap is applied to
    // the encoded length, and the sentence quotes the same number.
    let encoded_len = b64(&huge).len();
    assert!(
        note.contains(&encoded_len.to_string()),
        "the refusal does not name the size ({encoded_len}): {note}"
    );
}

#[test]
fn every_outcome_has_a_sentence_on_the_status_strip() {
    // The refusals are the ones that matter: a clipboard request that
    // vanished without a word is the outcome this feature exists to prevent.
    let settings = Settings::default();
    let mut fixture = a_window(&settings, "before");
    fixture.send(b"\x1b]52;?\x1b\\");
    tick(&mut fixture.app);
    assert!(!fixture.app.note().is_empty(), "the refusal said nothing");
}

#[test]
fn a_dismissed_panel_leaves_no_request_behind() {
    // A panel that is dismissed is a request that was **not** answered, and
    // the request must go **with** the panel: a clipboard the server asked
    // for and that the person dismissed must not be set later by a button
    // press meant for another panel.
    let settings = Settings::default();
    let mut fixture = a_window(&settings, "before");
    fixture.send(&write("after"));
    tick(&mut fixture.app);
    assert!(fixture.app.osc52_dialog_is_open());
    fixture.app.close_modal();
    assert!(
        !fixture.app.osc52_dialog_is_open(),
        "the dismissed request is still waiting for an answer"
    );
    assert_eq!(
        clipboard_text(&fixture),
        "before",
        "a dismissed request changed the clipboard"
    );
}

#[test]
fn the_decision_function_answers_each_question() {
    // The unit-level claims, so that a defect in the wiring cannot hide a
    // defect in the rule.
    let policy = Osc52Policy {
        max_bytes: 16,
        require_confirm: true,
        allow_read: false,
    };
    let write = Osc52Request {
        selection: Osc52Selection::Clipboard,
        payload_len: 8,
        data: Some(b"hello".to_vec()),
    };
    assert_eq!(
        emuterra_ui::osc52::osc52_decision(&write, &policy, true),
        Osc52Outcome::Ask
    );
    let too_large = Osc52Request {
        selection: Osc52Selection::Clipboard,
        payload_len: 32,
        data: None,
    };
    assert_eq!(
        emuterra_ui::osc52::osc52_decision(&too_large, &policy, true),
        Osc52Outcome::RefuseTooLarge
    );
    assert_eq!(
        emuterra_ui::osc52::osc52_decision(&Osc52Request::read(), &policy, true),
        Osc52Outcome::RefuseRead
    );
}
