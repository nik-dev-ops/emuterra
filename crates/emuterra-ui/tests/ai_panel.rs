//! The **suggestion panel** in the window.
//!
//! ## The seven claims this file is for
//!
//! 1. **The panel shows the exact command.** The row's text is the model's
//!    string, byte for byte — a panel that showed a paraphrase would be a
//!    panel whose *Run here* runs something the person did not read.
//! 2. **Run here types the exact text.** The recording transport receives the
//!    model's string and nothing else.
//! 3. **Nothing runs without a click**: the transport holds **zero** bytes
//!    while the panel is open, and still zero after *Reject*.
//! 4. **The default button is Reject**, and `Enter` on it runs nothing.
//! 5. **The reason is shown next to the command.**
//! 6. **A system-changing command carries the sentence**, drawn **above** the
//!    command.
//! 7. **The answer arrives on a worker, not the event loop** — the model call
//!    runs on a thread and reaches the window through a channel.
//!
//! ## The bytes are observed through a recording transport
//!
//! [`emuterra_ui::transport::Transport`] is a public trait, so the session in
//! this file is built over one that keeps every byte the window writes — the
//! same instrument `tests/paste_dialog.rs` uses. A real shell would echo the
//! bytes back and "the session was typed into" would become a question about
//! the shell.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_session::Settings;
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::ai_panel::{self, Answer, Suggestion, COPY, EDIT, REJECT, RUN_HERE};
use emuterra_ui::app::Bindings;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::clipboard::{ClipError, Clipboard};
use emuterra_ui::modal::{Modal, ModalRow};
use emuterra_ui::mouse::MouseConfig;
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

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

/// A clipboard a test can read back.
struct RecordingClipboard {
    text: Arc<Mutex<Option<String>>>,
}

impl Clipboard for RecordingClipboard {
    fn set_text(&mut self, text: &str) -> Result<(), ClipError> {
        *self.text.lock().expect("the clipboard's lock") = Some(text.to_string());
        Ok(())
    }

    fn get_text(&self) -> Result<String, ClipError> {
        Ok(self
            .text
            .lock()
            .expect("the clipboard's lock")
            .clone()
            .unwrap_or_default())
    }

    fn has_text(&self) -> bool {
        self.text.lock().expect("the clipboard's lock").is_some()
    }

    fn is_available(&self) -> bool {
        true
    }
}

/// The application, over a recording transport and a recording clipboard.
struct Fixture {
    app: emuterra_ui::TerminalApp,
    written: Arc<Mutex<Vec<u8>>>,
    clipboard: Arc<Mutex<Option<String>>>,
}

impl Fixture {
    fn bytes(&self) -> Vec<u8> {
        self.written.lock().expect("the recorder's lock").clone()
    }

    fn clipboard(&self) -> Option<String> {
        self.clipboard.lock().expect("the clipboard's lock").clone()
    }

    /// The ordinal of a button of the open panel, by its key.
    fn button(&self, key: &str) -> usize {
        self.app
            .modal_buttons()
            .into_iter()
            .find(|(_, _, k)| k == key)
            .unwrap_or_else(|| panic!("the panel draws a `{key}` button"))
            .0
    }

    fn press(&mut self, key: &str) {
        let ordinal = self.button(key);
        assert_eq!(
            self.app.modal_button_press(ordinal).as_deref(),
            Some(key),
            "the press answers with the button's key"
        );
    }

    fn rows(&self) -> Vec<ModalRow> {
        self.app.modal_rows().to_vec()
    }
}

/// A window with a recording transport and a recording clipboard.
fn a_window() -> Fixture {
    let settings = Settings::default();
    let written = Arc::new(Mutex::new(Vec::new()));
    let clipboard = Arc::new(Mutex::new(None));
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
    let app = emuterra_ui::TerminalApp::with_session(
        "ai-panel",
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
        Box::new(RecordingClipboard {
            text: clipboard.clone(),
        }),
        None,
    );
    Fixture {
        app,
        written,
        clipboard,
    }
}

/// The command of the fixture, with characters a paraphrase would lose: a
/// `&&`, a quoted name and a non-ASCII letter.
const COMMAND: &str = "rm -rf ./old && echo \"done — čisto\"";

fn a_suggestion() -> Suggestion {
    Suggestion::new(COMMAND, "it removes the old folder and says so", true)
}

fn enter() -> Key {
    Key {
        code: KeyCode::Enter,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// The panel's rows of text, in order.
fn texts(panel: &Modal) -> Vec<&str> {
    panel
        .rows
        .iter()
        .filter_map(|row| match row {
            ModalRow::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn the_panel_shows_the_exact_command() {
    let panel = ai_panel::modal(&a_suggestion());
    let command = panel
        .rows
        .iter()
        .find_map(|row| match row {
            ModalRow::Code(t) if t == COMMAND => Some(t.clone()),
            _ => None,
        })
        .expect("a row whose text is the command, byte for byte");
    assert_eq!(
        command, COMMAND,
        "no prefix, no ellipsis and no trimming: the text that runs is the text \
         that is shown"
    );
}

#[test]
fn the_reason_is_shown_next_to_the_command() {
    let suggestion = a_suggestion();
    let panel = ai_panel::modal(&suggestion);
    let command = panel
        .rows
        .iter()
        .position(|row| matches!(row, ModalRow::Code(t) if t == COMMAND))
        .expect("the command's row");
    let ModalRow::Help(reason) = &panel.rows[command + 1] else {
        panic!("the reason is help text right under the command");
    };
    assert!(
        reason.contains(&suggestion.reason),
        "the reason is drawn beside the command it explains: {reason:?}"
    );
}

#[test]
fn the_ai_panels_are_small_forms_and_only_the_one_with_a_field_grows() {
    let suggestion = a_suggestion();
    for (name, panel) in [
        ("suggest", ai_panel::modal(&suggestion)),
        ("edit", ai_panel::edit_modal(&suggestion)),
    ] {
        assert_eq!(
            panel.kind(),
            emuterra_ui::modal::PanelKind::SmallForm,
            "{name}: a one-field panel is a small form, not an editor"
        );
    }
    // A window is
    // resizable only where more room helps — a table, a list or a multi-line
    // field. The suggestion panel's command is a read-only `Code` row, so the
    // window is fixed; the edit form's command is a multi-line field, so it
    // may be resized.
    assert!(
        !ai_panel::modal(&suggestion).is_resizable(),
        "suggest: nothing in the panel grows"
    );
    assert!(
        ai_panel::edit_modal(&suggestion).is_resizable(),
        "edit: a long command needs room"
    );
    let edit = ai_panel::edit_modal(&suggestion);
    let field = edit
        .rows
        .iter()
        .position(|row| matches!(row, ModalRow::Input { key, .. } if key == ai_panel::COMMAND_KEY))
        .expect("the edit form holds the command in a field");
    let ModalRow::Input { field: command, .. } = &edit.rows[field] else {
        unreachable!()
    };
    assert!(
        command.is_multiline(),
        "the command field wraps long commands"
    );
    assert_eq!(command.rows(), 3, "three visible rows");
    let ModalRow::Help(reason) = &edit.rows[field + 1] else {
        panic!("the reason is help text under the command field");
    };
    assert!(reason.contains(&suggestion.reason), "{reason:?}");
    let warning = edit
        .rows
        .iter()
        .position(|row| {
            matches!(row, ModalRow::InfoBar { tone, .. } if *tone == emuterra_ui::modal::Tone::Warning)
        })
        .expect("the system change is a warning info bar");
    assert!(warning < field, "the warning stands on top");
}

#[test]
fn a_system_changing_command_carries_the_sentence() {
    let sentence = emuterra_session::i18n::english_text(ai_panel::CHANGES_SYSTEM_NOTE_KEY)
        .expect("the catalogue holds the sentence a system-changing command carries");
    let panel = ai_panel::modal(&a_suggestion());
    let note = panel
        .rows
        .iter()
        .position(|row| {
            matches!(row, ModalRow::InfoBar { text, tone }
                if *text == sentence && *tone == emuterra_ui::modal::Tone::Warning)
        })
        .expect("the mark is drawn, as a warning info bar, for a command that changes the system");
    let command = panel
        .rows
        .iter()
        .position(|row| matches!(row, ModalRow::Code(t) if t == COMMAND))
        .expect("the command's row");
    assert!(
        note < command,
        "the sentence is **above** the command: it is read before \
         the thing it warns about"
    );

    // A command that changes nothing carries no sentence: the mark is about
    // the command and not a line the panel always draws.
    let panel = ai_panel::modal(&Suggestion::new("ls -la", "lists the files", false));
    assert!(
        !texts(&panel).contains(&sentence.as_str())
            && !panel
                .rows
                .iter()
                .any(|row| matches!(row, ModalRow::InfoBar { .. })),
        "no mark for a command that changes nothing"
    );
}

#[test]
fn the_default_button_is_reject() {
    let mut fixture = a_window();
    fixture.app.open_ai_suggestion(a_suggestion());
    let rows = fixture.rows();
    let Some(ModalRow::Buttons { buttons, selected }) = rows.last() else {
        panic!("the panel ends with its buttons");
    };
    assert_eq!(
        buttons[*selected].key, REJECT,
        "a panel whose default is Run here is a panel whose Enter runs a \
         command the person did not read"
    );

    // And the claim is not only the index: `Enter` answers with **Reject** and
    // types nothing.
    assert!(fixture.app.modal_press(enter()), "the panel took the key");
    assert!(!fixture.app.ai_panel_is_open(), "the panel closed");
    assert_eq!(
        fixture.bytes(),
        Vec::<u8>::new(),
        "the default answer runs nothing"
    );
}

#[test]
fn run_here_types_the_exact_text() {
    let mut fixture = a_window();
    fixture.app.open_ai_suggestion(a_suggestion());
    fixture.press(RUN_HERE);
    assert_eq!(
        fixture.bytes(),
        COMMAND.as_bytes(),
        "the recording transport receives the model's string byte for byte, \
         and no newline the model did not write"
    );
    assert!(!fixture.app.ai_panel_is_open(), "the panel is answered");
}

#[test]
fn no_command_is_executed_without_a_click() {
    let mut fixture = a_window();
    fixture.app.open_ai_suggestion(a_suggestion());
    assert!(fixture.app.ai_panel_is_open());
    // Looking is not answering: moving the focus and reading the rows sends
    // nothing.
    fixture.app.focus_modal_row(1);
    fixture.app.focus_modal_row(2);
    assert_eq!(
        fixture.bytes(),
        Vec::<u8>::new(),
        "the transport holds zero bytes until Run here"
    );

    // Reject sends nothing either, and it is the answer that leaves the
    // command unrun.
    fixture.press(REJECT);
    assert_eq!(
        fixture.bytes(),
        Vec::<u8>::new(),
        "a rejected command is never typed"
    );
}

#[test]
fn copy_puts_the_exact_text_on_the_clipboard_and_edits_it() {
    let mut fixture = a_window();
    fixture.app.open_ai_suggestion(a_suggestion());
    fixture.press(COPY);
    assert_eq!(
        fixture.clipboard().as_deref(),
        Some(COMMAND),
        "Copy puts the model's own bytes on the clipboard"
    );
    assert_eq!(fixture.bytes(), Vec::<u8>::new(), "Copy types nothing");

    // **Edit…** opens the command in a field and keeps the panel open, and
    // what *Run here* then types is what the person typed.
    let mut fixture = a_window();
    fixture.app.open_ai_suggestion(a_suggestion());
    fixture.press(EDIT);
    assert!(fixture.app.ai_panel_is_open(), "the edit form stays open");
    let row = fixture
        .rows()
        .iter()
        .position(|row| matches!(row, ModalRow::Input { key, .. } if key == ai_panel::COMMAND_KEY))
        .expect("the edit form has the command in a field");
    fixture.app.focus_modal_row(row);
    // The field is cleared and retyped, so the test does not depend on the
    // caret's position.
    fixture.app.modal_press(Key {
        code: KeyCode::End,
        shift: false,
        ctrl: false,
        alt: false,
    });
    for ch in " echo changed".chars() {
        fixture.app.modal_press(Key {
            code: KeyCode::Char(ch),
            shift: false,
            ctrl: false,
            alt: false,
        });
    }
    fixture.press(RUN_HERE);
    assert_eq!(
        String::from_utf8(fixture.bytes()).expect("the edit was text"),
        format!("{COMMAND} echo changed"),
        "Run here types the text the person edited, and only it"
    );
}

#[test]
fn the_answer_arrives_on_a_worker_not_the_event_loop() {
    let here = std::thread::current().id();
    let (release, wait) = mpsc::channel::<()>();
    let ran_on = Arc::new(Mutex::new(None));
    let started = Arc::new(AtomicBool::new(false));
    let started_in_worker = started.clone();
    let ran_on_in_worker = ran_on.clone();

    // The work cannot finish until this test says so. If `ask_on_a_worker`
    // ran it on the caller's thread the next line would never be reached.
    let began = Instant::now();
    let answers = ai_panel::ask_on_a_worker(move || {
        started_in_worker.store(true, Ordering::SeqCst);
        *ran_on_in_worker.lock().expect("the marker's lock") = Some(std::thread::current().id());
        let _ = wait.recv_timeout(Duration::from_secs(5));
        Ok(Suggestion::new(COMMAND, "because", true))
    });
    assert!(
        began.elapsed() < Duration::from_secs(1),
        "the call returned while the work was still running, so the event loop \
         is not blocked"
    );
    assert_eq!(
        answers.try_recv(),
        None,
        "the answer is not there before the work is done"
    );
    release.send(()).expect("the worker is waiting");
    let answer = answers
        .recv_timeout(Duration::from_secs(5))
        .expect("the worker's answer arrives through the channel");
    assert_eq!(
        answer,
        Answer::Suggestion(Suggestion::new(COMMAND, "because", true))
    );
    let worker = ran_on.lock().expect("the marker's lock").expect("it ran");
    assert_ne!(
        worker, here,
        "the model call runs on a worker and not on the event loop's thread"
    );
    assert!(started.load(Ordering::SeqCst));
}

#[test]
fn a_failed_call_is_a_sentence_and_not_a_command() {
    let answers = ai_panel::ask_on_a_worker(|| Err("the endpoint did not answer".to_string()));
    let answer = answers
        .recv_timeout(Duration::from_secs(5))
        .expect("the failure arrives through the same channel");
    assert_eq!(
        answer,
        Answer::Failed("the endpoint did not answer".to_string()),
        "a failure is named, never turned into a command with no text"
    );
}
