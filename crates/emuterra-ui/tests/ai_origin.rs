//! The **origin** of an AI suggestion.
//!
//! ## What was wrong
//!
//! The suggestion panel typed its command into the **focused** pane, and the
//! audit line named the focused pane's session. The request was made in one
//! session and answered in another — the person focused another pane while
//! the model was thinking — so *Run here* typed the command into a session the
//! model never saw, and the audit line attributed the decision to a session
//! that was never asked about it.
//!
//! ## The three claims this file is for
//!
//! 1. **The command follows the request.** A request made in pane **A** and
//!    answered after the focus moved to pane **B** types the command into
//!    **A**.
//! 2. **The line follows the request.** The audit line names **A**'s
//!    session, and not the focused one.
//! 3. **A request whose session is gone is refused.** The suggestion is
//!    refused with a sentence, and nothing is typed anywhere.
//!
//! ## The two panes are real sessions
//!
//! Both panes are over a **recording** transport, so "the command was typed
//! into A" is a measurement and not a claim: the bytes of pane **A** and the
//! bytes of pane **B** are two different recorders.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emuterra_session::Settings;
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::ai_panel::{Suggestion, RUN_HERE};
use emuterra_ui::app::{Action as WindowAction, Bindings, TerminalApp};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::mouse::MouseConfig;
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

/// The command the model proposes.
const COMMAND: &str = "ls -la /var/log";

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

/// A session over a recording transport of its own.
fn a_session(written: &Arc<Mutex<Vec<u8>>>) -> Session {
    Session::from_transport(
        Box::new(Recorder {
            written: written.clone(),
        }),
        80,
        24,
    )
}

/// The window, its **two** panes and the facts the auditor heard.
struct Fixture {
    app: TerminalApp,
    /// The bytes typed into pane **A** — the pane the request was made in.
    a: Arc<Mutex<Vec<u8>>>,
    /// The bytes typed into pane **B** — the pane the focus moved to.
    b: Arc<Mutex<Vec<u8>>>,
    /// The facts the auditor was told, in order.
    facts: Arc<Mutex<Vec<emuterra_ui::ai_audit::Facts>>>,
}

impl Fixture {
    fn bytes(&self, which: &str) -> Vec<u8> {
        let recorder = if which == "a" { &self.a } else { &self.b };
        recorder.lock().expect("the recorder's lock").clone()
    }

    /// The facts the auditor heard.
    fn facts(&self) -> Vec<emuterra_ui::ai_audit::Facts> {
        self.facts.lock().expect("the facts' lock").clone()
    }

    /// The identity of the pane at `index`.
    fn identity(&self, index: usize) -> u64 {
        self.app
            .pane_id(index)
            .expect("the pane has an identity")
            .get()
    }
}

/// A window with **two** panes, a provider that answers at once and an
/// auditor that keeps the facts.
fn a_window() -> Fixture {
    let settings = Settings::default();
    let a = Arc::new(Mutex::new(Vec::new()));
    let b = Arc::new(Mutex::new(Vec::new()));
    let facts = Arc::new(Mutex::new(Vec::new()));
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = TerminalApp::with_session(
        "ai-origin",
        a_session(&a),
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
    // The **second** pane — its own session, its own recorder. It opens in a
    // tab of its own and is the active one when it arrives.
    app.add_pane(a_session(&b), "Second".to_string());
    // The **first** pane is the one the request is made in.
    focus_pane(&mut app, 0);
    app.set_ai_provider(std::sync::Arc::new(|_request| {
        Ok(Suggestion::new(COMMAND, "lists the log directory", false))
    }));
    let heard = facts.clone();
    app.set_ai_auditor(std::sync::Arc::new(
        move |fact: emuterra_ui::ai_audit::Facts| {
            heard.lock().expect("the facts' lock").push(fact);
        },
    ));
    Fixture { app, a, b, facts }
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

/// Focuses the tab that shows the pane at `wanted`.
///
/// The strip's own numbers are not the panes' numbers — the strip counts the
/// Home tab too — so the tab is **found**, not guessed.
fn focus_pane(app: &mut TerminalApp, wanted: usize) {
    for index in 0..app.tab_count() {
        app.select_tab(index);
        if app.active_pane_index() == Some(wanted) {
            return;
        }
    }
    panic!("no tab shows the pane {wanted}");
}

/// Asks the model — in the **active** pane — and waits for the panel.
fn ask(fixture: &mut Fixture) {
    let action = fixture
        .app
        .press(palette_chord())
        .expect("the chord means something");
    assert_eq!(action, WindowAction::AiPalette);
    fixture.app.apply(action);
    // `Enter` on the first row is *Explain the last command*.
    assert!(fixture.app.press(named(KeyCode::Enter)).is_none());
}

/// Waits for the answer to arrive and the panel to open.
fn wait_for_the_panel(fixture: &mut Fixture) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !fixture.app.ai_panel_is_open() {
        fixture.app.poll_ai_answer();
        assert!(
            std::time::Instant::now() < deadline,
            "the suggestion panel never opened"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Presses *Run here* on the open panel.
fn run_here(fixture: &mut Fixture) {
    let ordinal = fixture
        .app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, key)| key == RUN_HERE)
        .expect("the panel draws a Run here button")
        .0;
    assert_eq!(
        fixture.app.modal_button_press(ordinal).as_deref(),
        Some(RUN_HERE)
    );
}

#[test]
fn the_command_and_the_line_follow_the_request_and_not_the_focus() {
    let mut fixture = a_window();
    let a_identity = fixture.identity(0);

    // The request is made in pane **A**…
    ask(&mut fixture);
    // …and the focus moves to pane **B** while the model is answering.
    focus_pane(&mut fixture.app, 1);
    wait_for_the_panel(&mut fixture);

    run_here(&mut fixture);

    assert_eq!(
        fixture.bytes("a"),
        COMMAND.as_bytes(),
        "the command goes to the session the request was made for, and not to \
         the pane that is focused now"
    );
    assert_eq!(
        fixture.bytes("b"),
        Vec::<u8>::new(),
        "the focused pane is not the request's session"
    );

    let facts = fixture.facts();
    assert_eq!(facts.len(), 1, "one decision, one line: {facts:?}");
    assert_eq!(
        facts[0].session,
        Some(a_identity),
        "the line names the session the request was made for"
    );
    assert_eq!(
        facts[0].outcome,
        emuterra_ui::ai_audit::Outcome::Allowed,
        "the command ran, so the line says so"
    );
}

#[test]
fn a_request_whose_session_is_gone_is_refused_with_a_sentence() {
    let mut fixture = a_window();

    // The request is made in pane **A**…
    ask(&mut fixture);
    // …and pane **A** is closed before the answer arrives.
    focus_pane(&mut fixture.app, 0);
    fixture.app.apply(WindowAction::CloseTab);
    wait_for_the_panel(&mut fixture);

    run_here(&mut fixture);

    assert_eq!(
        fixture.bytes("a"),
        Vec::<u8>::new(),
        "the session is gone, so there is nowhere the command may be typed"
    );
    assert_eq!(
        fixture.bytes("b"),
        Vec::<u8>::new(),
        "the command did not go to another session either"
    );
    let sentence = emuterra_session::i18n::english_text(emuterra_ui::ai_panel::ORIGIN_GONE_KEY)
        .expect("the catalogue holds the sentence for a gone session");
    assert!(
        fixture.app.note().contains(&sentence),
        "the window says why: {:?}",
        fixture.app.note()
    );
    let facts = fixture.facts();
    assert_eq!(facts.len(), 1, "one decision, one line: {facts:?}");
    assert_eq!(
        facts[0].outcome,
        emuterra_ui::ai_audit::Outcome::Refused,
        "nothing was run, so the line says so"
    );
}
