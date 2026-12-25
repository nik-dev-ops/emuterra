//! **The keyboard-only walk** of the AI assistant.
//!
//! ## What this file proves
//!
//! This walk starts with a person's hands on the
//! keyboard and is written as steps and outcomes:
//!
//! 2. `Enter` on *Explain the last command* **asks the model** — through the
//!    window's own seam and a **fake provider**, so no socket and no key is
//!    involved — and the session's transport holds **zero** bytes while the
//!    question is out;
//! 3. the answer opens the **suggestion panel**, and the command row is the
//!    provider's string **byte for byte**;
//! 4. `Enter` on the panel's default (*Reject*) closes it and still types
//!    **nothing**;
//! 5. a second action, with the arrow keys moved to *Run here* and `Enter`
//!    pressed, types the command into the session — **exactly** the bytes the
//!    panel showed, no newline added.
//!
//! The keys go through [`TerminalApp::press`] and [`TerminalApp::apply`],
//! which is the window's own path: a modal's keys are decided by
//! [`emuterra_ui::modal::Modal::key`] and the palette's activation by the same
//! handler an `Enter` from a person reaches (`modal_press`), not by a test
//! calling the action directly. The only thing this walk installs is the
//! **provider** — the seam that stands where the binary's AI crate call
//! stands.
//!
//! The request the window gathers is checked too: the last command's text is
//! the one the shell's `OSC 133` marks recorded, and the lines are the pane's
//! own. A call that sent an empty context would still open a panel and would
//! prove nothing about *explain the last command*.
//!
//! ## The AI boundary
//!
//! The provider here is a **fake**: it opens no socket, reads no store and
//! holds no key. The real endpoint is `ci/win-gui-capture.sh`'s fake HTTP
//! server, and the product's call is `main.rs`'s. This file's job is the
//! **window's** half.

use std::io;
use std::sync::{Arc, Mutex};

use emuterra_session::Settings;
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::ai_palette::{self, Action};
use emuterra_ui::ai_panel::RUN_HERE;
use emuterra_ui::ai_request::{Provider, Request};
use emuterra_ui::app::{Action as WindowAction, Bindings, TerminalApp};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::modal::ModalRow;
use emuterra_ui::mouse::MouseConfig;
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

/// The string the provider answers with. Two spaces and a trailing space:
/// anything a normalising panel would quietly change.
const ANSWER: &str = "  echo 'two  spaces'  ";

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
    app: TerminalApp,
    written: Arc<Mutex<Vec<u8>>>,
    seen: Arc<Mutex<Vec<Request>>>,
}

impl Fixture {
    fn sent(&self) -> Vec<u8> {
        self.written.lock().expect("the recorder's lock").clone()
    }

    fn provider_requests(&self) -> Vec<Request> {
        self.seen
            .lock()
            .expect("the request recorder's lock")
            .clone()
    }
}

/// The window over a recording transport, with the **fake provider**
/// installed.
fn a_window() -> Fixture {
    a_window_with(true)
}

/// A window with or without the provider seam.
fn a_window_with(with_provider: bool) -> Fixture {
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
        "ai-walk",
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
    // The **fake provider** — the seam where the binary puts the AI crate's
    // call. It answers with [`ANSWER`] and records the request, so the walk
    // can prove *what* was asked and not only *that* something was asked.
    let seen: Arc<Mutex<Vec<Request>>> = Arc::new(Mutex::new(Vec::new()));
    let recorder = seen.clone();
    let provider: Provider = Arc::new(move |request| {
        recorder
            .lock()
            .expect("the request recorder's lock")
            .push(request);
        Ok(emuterra_ui::ai_panel::Suggestion::new(ANSWER, "", false))
    });
    if with_provider {
        app.set_ai_provider(provider);
    }
    Fixture { app, written, seen }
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

/// Writes bytes into the pane's terminal, the way a program writes them.
fn write(app: &mut TerminalApp, bytes: &[u8]) {
    app.active_session_mut()
        .expect("a pane with a session")
        .terminal_mut()
        .advance(bytes);
}

/// Plants **one finished command** in the pane, with the `OSC 133` marks the
/// shell integration emits.
fn command(app: &mut TerminalApp, text: &str, output: &str, exit: i32) {
    let mut bytes: Vec<u8> = Vec::new();
    bytes.extend_from_slice(b"\x1b]133;A\x1b\\");
    bytes.extend_from_slice(b"$ ");
    bytes.extend_from_slice(b"\x1b]133;B\x1b\\");
    bytes.extend_from_slice(text.as_bytes());
    bytes.extend_from_slice(b"\r\n");
    bytes.extend_from_slice(b"\x1b]133;C\x1b\\");
    bytes.extend_from_slice(output.as_bytes());
    bytes.extend_from_slice(b"\r\n");
    bytes.extend_from_slice(format!("\x1b]133;D;{exit}\x1b\\").as_bytes());
    bytes.extend_from_slice(b"\r\n");
    write(app, &bytes);
}

/// The rows the open panel draws, as text.
fn panel_text(app: &TerminalApp) -> Vec<String> {
    app.modal_rows()
        .iter()
        .filter_map(|row| match row {
            ModalRow::Text(text) | ModalRow::Heading(text) | ModalRow::Code(text) => {
                Some(text.clone())
            }
            _ => None,
        })
        .collect()
}

/// Opens the palette **through the chord** and chooses the first row through
/// `Enter` — the window's own keys, not a direct call.
fn ask_to_explain(app: &mut TerminalApp) {
    let action = app
        .press(palette_chord())
        .expect("the chord means something");
    assert_eq!(
        action,
        WindowAction::AiPalette,
        "the chord opens the palette"
    );
    app.apply(action);
    assert!(
        app.modal_rows()
            .iter()
            .any(|row| matches!(row, ModalRow::List { key, .. } if key == ai_palette::LIST_KEY)),
        "the palette draws its list"
    );
    // `Enter` on the first row is *Explain the last command*.
    assert!(app.press(named(KeyCode::Enter)).is_none());
    assert!(
        app.ai_palette_choice() == Some(Action::ExplainLastCommand),
        "the first row chose *Explain the last command*"
    );
}

/// Waits for the worker's answer, bounded. The window's own poll is the one
/// that opens the panel; the test only gives it time.
fn wait_for_the_panel(app: &mut TerminalApp) {
    for _ in 0..500 {
        app.poll_ai_answer();
        if app.ai_panel_is_open() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the suggestion panel never opened — the worker did not answer in 5 s");
}

#[test]
fn the_keyboard_walk_rejects_one_suggestion_and_runs_another() {
    let mut fixture = a_window();
    command(&mut fixture.app, "ls -la", "total 0", 0);

    // ── 1. the palette, and the question ───────────────────────────────────
    ask_to_explain(&mut fixture.app);
    assert!(
        fixture.sent().is_empty(),
        "choosing an action typed into the session: {:?}",
        fixture.sent()
    );
    assert!(
        !fixture.app.note().is_empty(),
        "the window says what it is doing while the model is asked"
    );

    // ── 2. the answer, and the panel ───────────────────────────────────────
    wait_for_the_panel(&mut fixture.app);
    assert!(
        panel_text(&fixture.app).iter().any(|row| row == ANSWER),
        "the panel's command row is the provider's string byte for byte: {:?}",
        panel_text(&fixture.app)
    );
    assert!(
        fixture.sent().is_empty(),
        "opening the panel typed into the session: {:?}",
        fixture.sent()
    );
    // The mark row is **not** drawn for a plain command, and the empty reason
    // draws no row either (the row is drawn only when there is one).
    assert!(
        !panel_text(&fixture.app)
            .iter()
            .any(|row| row.starts_with("Why:")),
        "an empty reason draws no row: {:?}",
        panel_text(&fixture.app)
    );

    // ── 3. Reject is the default, and `Enter` on it types nothing ─────────
    assert!(fixture.app.press(named(KeyCode::Enter)).is_none());
    assert!(
        !fixture.app.ai_panel_is_open(),
        "the rejection closed the panel"
    );
    assert!(
        fixture.sent().is_empty(),
        "*Reject* typed into the session: {:?}",
        fixture.sent()
    );

    // ── 4. a second suggestion, and *Run here* ─────────────────────────────
    ask_to_explain(&mut fixture.app);
    wait_for_the_panel(&mut fixture.app);
    // The panel opens on its **default**, *Reject*, which is the last of the
    // four buttons. `Left` walks to *Run here* and stops at the first.
    for _ in 0..3 {
        assert!(fixture.app.press(named(KeyCode::Left)).is_none());
    }
    assert_eq!(
        selected_button(&fixture.app).as_deref(),
        Some(RUN_HERE),
        "three steps left of *Reject* is *Run here*"
    );
    assert!(fixture.app.press(named(KeyCode::Enter)).is_none());
    assert!(
        !fixture.app.ai_panel_is_open(),
        "the panel closed after the click"
    );
    assert_eq!(
        fixture.sent(),
        ANSWER.as_bytes(),
        "the session received exactly the panel's text, and no newline"
    );
}

/// **The provider is asked with the window's facts** — the last command and
/// the pane's lines — and not with a guess.
#[test]
fn the_request_carries_the_last_command_and_the_panes_lines() {
    let mut fixture = a_window();
    let app = &mut fixture.app;
    command(app, "systemctl status web-1", "web-1: active (running)", 0);

    ask_to_explain(app);
    wait_for_the_panel(app);

    let seen = fixture.provider_requests();
    let request = seen.last().expect("the provider was asked");
    assert_eq!(request.action, Action::ExplainLastCommand);
    assert_eq!(
        request.last_command.as_deref(),
        Some("systemctl status web-1"),
        "the request carries the command the marks recorded"
    );
    assert!(
        request
            .lines
            .iter()
            .any(|line| line.contains("web-1: active (running)")),
        "the request carries the pane's own output: {:?}",
        request.lines
    );
}

/// **A provider's failure is a sentence**, and the panel does not open with an
/// empty command.
#[test]
fn a_failed_call_is_a_sentence_and_no_panel() {
    let mut fixture = a_window();
    fixture
        .app
        .set_ai_provider(Arc::new(|_| Err("the endpoint did not answer".to_string())));
    command(&mut fixture.app, "ls -la", "total 0", 0);

    ask_to_explain(&mut fixture.app);
    let mut handled = false;
    for _ in 0..500 {
        if fixture.app.poll_ai_answer() {
            handled = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(handled, "the failure arrived in 5 s");
    assert!(!fixture.app.ai_panel_is_open(), "no panel for a failure");
    assert!(
        fixture.app.note().contains("the endpoint did not answer"),
        "the failure is the note: {}",
        fixture.app.note()
    );
    assert!(fixture.sent().is_empty(), "a failure types nothing");
}

/// **A palette with no provider says so** — a control that answers nothing
/// without saying why is the defect the palette's own rule names.
#[test]
fn a_palette_without_a_provider_says_so() {
    let mut fixture = a_window_with(false);
    let app = &mut fixture.app;
    let action = app
        .press(palette_chord())
        .expect("the chord means something");
    app.apply(action);
    assert!(app.press(named(KeyCode::Enter)).is_none());
    assert!(!app.ai_panel_is_open(), "no panel without a provider");
    assert!(
        app.note().contains("No AI provider"),
        "the window says why: {}",
        app.note()
    );
    assert!(fixture.sent().is_empty(), "nothing was typed");
}

/// The key of the button the open panel's row is on.
fn selected_button(app: &TerminalApp) -> Option<String> {
    app.modal_rows().iter().find_map(|row| match row {
        ModalRow::Buttons { buttons, selected } => {
            buttons.get(*selected).map(|button| button.key.clone())
        }
        _ => None,
    })
}

// ── the **real** provider against the **fake endpoint** ────────────────────
//
// The walk above installs a fake provider: it proves the window's half. The
// product's half — the profile, the redaction, the provider and the request —
// is `src/ai_provider.rs`, and this is it run against a loopback fake, the
// same rule. No key is read (the profile is a **local** one), and the
// endpoint is a `TcpListener` on `127.0.0.1:0`.

// The **provider** is `src/ai_provider.rs`, included **once** by the target's
// root (`tests/model/main.rs`) — the same file may not be loaded as a module
// twice in one crate — and named from here.
use crate::ai_provider;

/// The answer the fake endpoint writes.
const FAKE_ANSWER: &str = "ls -la /tmp";

/// A loopback endpoint that answers one request and records its bytes.
fn fake_endpoint() -> (std::net::SocketAddr, Arc<Mutex<Vec<u8>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the loopback binds");
    let address = listener.local_addr().expect("the endpoint has an address");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let recorder = seen.clone();
    std::thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 4096];
        let mut body_at = None;
        let mut content_length = 0usize;
        loop {
            let read = match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => n,
                Err(_) => break,
            };
            bytes.extend_from_slice(&chunk[..read]);
            if body_at.is_none() {
                if let Some(at) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                    body_at = Some(at + 4);
                    let head = String::from_utf8_lossy(&bytes[..at]).to_string();
                    for line in head.lines() {
                        if let Some(value) = line
                            .to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(str::trim)
                            .and_then(|v| v.parse::<usize>().ok())
                        {
                            content_length = value;
                        }
                    }
                }
            }
            if let Some(at) = body_at {
                if bytes.len() >= at + content_length {
                    break;
                }
            }
        }
        recorder
            .lock()
            .expect("the endpoint's lock")
            .extend_from_slice(&bytes);
        let answer = format!(
            "{{\"id\":\"chatcmpl-fake\",\"object\":\"chat.completion\",\"created\":0,\
             \"model\":\"fake-model\",\"choices\":[{{\"index\":0,\"message\":{{\"role\":\
             \"assistant\",\"content\":{FAKE_ANSWER:?}}},\"finish_reason\":\"stop\"}}],\
             \"usage\":{{\"prompt_tokens\":12,\"completion_tokens\":5,\"total_tokens\":17}}}}"
        );
        let _ = stream.write_all(
            format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{}",
                answer.len(),
                answer
            )
            .as_bytes(),
        );
        let _ = stream.flush();
    });
    (address, seen)
}

/// **The real provider asks the profile's own endpoint, with redacted text.**
#[test]
fn the_real_provider_uses_the_fake_endpoint_and_redacts_the_text() {
    use emuterra_session::{Paths, Settings};

    let (address, seen) = fake_endpoint();
    let dir = std::env::temp_dir().join(format!("emuterra-ai-walk-{}", std::process::id()));
    let config = dir.join("emuterra");
    std::fs::create_dir_all(&config).expect("the temp config directory");
    std::fs::write(
        config.join("ai.toml"),
        format!(
            "[[profiles.local]]\nprovider = \"openai\"\nmodel = \"fake-model\"\n\
             endpoint = \"http://{address}/v1\"\napi_key_ref = \"\"\nmax_tokens = 128\n\
             temperature = 0.0\nstream = false\n"
        ),
    )
    .expect("the profile file");
    let paths = Paths {
        config: config.clone(),
        data: dir.join("data"),
        cache: dir.join("cache"),
        portable_base: None,
    };
    let mut settings = Settings::default();
    settings
        .set("ai.profile", "local")
        .expect("the enum holds local");
    let provider = ai_provider::build(
        &settings,
        &paths,
        Arc::new(emuterra_secrets::MemoryStore::new()),
    );

    let suggestion = provider(Request {
        action: Action::MakeCommand,
        selection: Some("list the files, the password=hunter2 and sk-abcdefghijklmnopqrstuvwxyz0123456789 are not real".into()),
        last_command: None,
        lines: Vec::new(),
    })
    .expect("the fake endpoint answers");
    assert_eq!(
        suggestion.command, FAKE_ANSWER,
        "the model's own text is the suggestion"
    );
    let bytes = seen.lock().expect("the endpoint's lock").clone();
    let body = String::from_utf8_lossy(&bytes);
    assert!(
        body.contains("fake-model"),
        "the request carries the profile's model: {body}"
    );
    assert!(
        !body.contains("hunter2") && !body.contains("sk-abcdefghijklmnopqrstuvwxyz0123456789"),
        "the credentials were redacted before the request: {body}"
    );
    assert!(
        body.contains("«redacted»"),
        "the redaction marker is in the request: {body}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
