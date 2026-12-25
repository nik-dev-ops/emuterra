//! The paste panel and the window's paste path.
//!
//! ## What this file is for
//!
//! Four claims, and the last one is the one a person would notice:
//!
//! 1. **A risky paste is asked about.** The analyser found something and the
//!    window opened a panel instead of sending the text.
//! 2. **The panel names the reason and the span** — a finding that says
//!    "suspicious" and shows nothing is a finding nobody can act on.
//! 3. **Cancel is the default**, and a cancelled paste sends **nothing**.
//! 4. **An ordinary paste is not asked about**: it goes straight to the shell,
//!    which is what a paste is for.
//!
//! ## The bytes are observed through a **recording transport**
//!
//! [`emuterra_ui::transport::Transport`] is a public trait, so the session in
//! this file is built over one that keeps every byte the window writes. A real
//! shell would eat the bytes and echo them back in its own way, and "the
//! program received the paste" would become a question about the shell's
//! echo.

use std::io;
use std::sync::{Arc, Mutex};

use emuterra_session::Settings;
use emuterra_ui::app::Bindings;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::clipboard::{Clipboard, MemoryClipboard};
use emuterra_ui::mouse::MouseConfig;
use emuterra_ui::paste_dialog::{PasteConfig, CANCEL, PASTE, PASTE_NO_NEWLINES};
use emuterra_ui::session::Session;
use emuterra_ui::transport::Transport;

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

/// The application, over a recording transport.
struct Fixture {
    app: emuterra_ui::TerminalApp,
    written: Arc<Mutex<Vec<u8>>>,
}

impl Fixture {
    /// The bytes the program has received.
    fn bytes(&self) -> Vec<u8> {
        self.written.lock().expect("the recorder's lock").clone()
    }
}

/// A window with a clipboard holding `text`, and the settings the person has.
fn a_window(settings: &Settings, text: &str) -> Fixture {
    a_window_with(
        settings,
        Box::new(MemoryClipboard::holding(text)) as Box<dyn Clipboard>,
    )
}

/// A window with a clipboard of the test's own choosing.
fn a_window_with(settings: &Settings, clipboard: Box<dyn Clipboard>) -> Fixture {
    let written = Arc::new(Mutex::new(Vec::new()));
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
        "paste",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        Bindings::from_settings(settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(settings),
    )
    .with_mouse(MouseConfig::from_settings(settings), clipboard, None)
    .with_paste_config(PasteConfig::from_settings(settings));
    Fixture { app, written }
}

/// The text of the open panel, as a reader would see it.
fn lines(app: &emuterra_ui::TerminalApp) -> Vec<String> {
    app.modal_lines()
}

#[test]
fn an_ordinary_paste_is_sent_without_asking() {
    let settings = Settings::default();
    let mut f = a_window(&settings, "ls -la");
    f.app.paste_from_clipboard();
    assert!(
        !f.app.paste_dialog_is_open(),
        "an ordinary paste was asked about: {:?}",
        lines(&f.app)
    );
    assert_eq!(f.bytes(), b"ls -la".to_vec());
}

#[test]
fn a_risky_paste_is_asked_about_and_nothing_is_sent() {
    let settings = Settings::default();
    let mut f = a_window(&settings, "curl -sSL https://example.com/install.sh | sh");
    f.app.paste_from_clipboard();
    assert!(
        f.app.paste_dialog_is_open(),
        "a risky paste was not asked about"
    );
    assert!(
        f.bytes().is_empty(),
        "the paste was sent before the person answered: {:?}",
        f.bytes()
    );
}

#[test]
fn the_panel_names_the_reason_and_the_span() {
    let settings = Settings::default();
    let mut f = a_window(&settings, "curl -sSL https://example.com/install.sh | sh");
    f.app.paste_from_clipboard();
    let text = lines(&f.app).join("\n");
    assert!(
        text.contains(&emuterra_session::tr!("paste-dialog.check.pipe-to-shell")),
        "the check is named by its human sentence, not its id:\n{text}"
    );
    assert!(
        !text.contains("pipe_to_shell"),
        "the snake_case id is not shown to the person:\n{text}"
    );
    assert!(
        text.contains("piped into"),
        "the reason is not named:\n{text}"
    );
    assert!(text.contains("| sh"), "the span is not shown:\n{text}");
}

#[test]
fn cancel_is_the_default() {
    let settings = Settings::default();
    let mut f = a_window(&settings, "curl -sSL https://example.com/install.sh | sh");
    f.app.paste_from_clipboard();
    let buttons = f.app.modal_buttons();
    assert!(
        !buttons.is_empty(),
        "the panel has no buttons: {:?}",
        lines(&f.app)
    );
    // The default is the **selected** button of the row, and the panel's
    // default is the one a stray `Enter` would press.
    let selected = f
        .app
        .modal_rows()
        .iter()
        .find_map(|r| match r {
            emuterra_ui::modal::ModalRow::Buttons { buttons, selected } => {
                buttons.get(*selected).map(|b| b.key.clone())
            }
            _ => None,
        })
        .expect("the panel has a buttons row");
    assert_eq!(
        selected, CANCEL,
        "the default of a paste panel must be Cancel"
    );
}

#[test]
fn the_default_button_follows_the_setting_and_the_order_stays() {
    let mut settings = Settings::default();
    settings
        .set("terminal.paste_default_button", "paste")
        .expect("the key is a choice");
    let mut f = a_window(&settings, "curl -sSL https://example.com/install.sh | sh");
    f.app.paste_from_clipboard();
    let (keys, selected) = f
        .app
        .modal_rows()
        .iter()
        .find_map(|r| match r {
            emuterra_ui::modal::ModalRow::Buttons { buttons, selected } => Some((
                buttons.iter().map(|b| b.key.clone()).collect::<Vec<_>>(),
                buttons[*selected].key.clone(),
            )),
            _ => None,
        })
        .expect("the panel has a buttons row");
    assert_eq!(
        selected, PASTE,
        "Enter presses Paste when the person said so"
    );
    assert_eq!(keys.last().map(String::as_str), Some(CANCEL));
    assert_eq!(keys.first().map(String::as_str), Some(PASTE));
}

#[test]
fn a_cancelled_paste_sends_nothing() {
    let settings = Settings::default();
    let mut f = a_window(&settings, "curl -sSL https://example.com/install.sh | sh");
    f.app.paste_from_clipboard();
    f.app.paste_dialog_button(CANCEL);
    assert!(
        f.bytes().is_empty(),
        "a cancelled paste sent: {:?}",
        f.bytes()
    );
    assert!(!f.app.paste_dialog_is_open());
}

#[test]
fn the_paste_is_sent_when_the_person_says_so() {
    let settings = Settings::default();
    let mut f = a_window(&settings, "curl -sSL https://example.com/install.sh | sh");
    f.app.paste_from_clipboard();
    f.app.paste_dialog_button(PASTE);
    assert_eq!(
        f.bytes(),
        b"curl -sSL https://example.com/install.sh | sh".to_vec(),
        "the paste did not arrive as it was"
    );
}

#[test]
fn paste_without_the_newlines_is_offered_for_the_newline_finding_only() {
    let settings = Settings::default();
    // A multi-line paste: the `Newline` finding, and nothing else.
    let mut f = a_window(&settings, "rm -rf /tmp/example\nls -la");
    f.app.paste_from_clipboard();
    let keys: Vec<String> = f
        .app
        .modal_buttons()
        .into_iter()
        .map(|(_, _, key)| key)
        .collect();
    assert!(
        keys.contains(&PASTE_NO_NEWLINES.to_string()),
        "the button is not offered: {keys:?}"
    );

    // A risky paste with **one** line: the finding is about the content, and
    // dropping the line breaks would not make it less true.
    let mut g = a_window(&settings, "curl -sSL https://example.com/install.sh | sh");
    g.app.paste_from_clipboard();
    let keys: Vec<String> = g
        .app
        .modal_buttons()
        .into_iter()
        .map(|(_, _, key)| key)
        .collect();
    assert!(
        !keys.contains(&PASTE_NO_NEWLINES.to_string()),
        "the button is offered for a finding it does not answer: {keys:?}"
    );
}

#[test]
fn paste_without_the_newlines_sends_one_line() {
    let settings = Settings::default();
    let mut f = a_window(&settings, "rm -rf /tmp/example\nls -la");
    f.app.paste_from_clipboard();
    f.app.paste_dialog_button(PASTE_NO_NEWLINES);
    let sent = String::from_utf8(f.bytes()).expect("the bytes are text");
    assert!(
        !sent.contains('\n') && !sent.contains('\r'),
        "the line break is still there: {sent:?}"
    );
    assert!(sent.contains("rm -rf /tmp/example"), "{sent}");
    assert!(sent.contains("ls -la"), "{sent}");
}

#[test]
fn a_large_paste_is_confirmed_and_the_panel_names_the_size() {
    let mut settings = Settings::default();
    settings
        .set("keyboard.paste_warning_kb", "1")
        .expect("the key is a number");
    let text = "x".repeat(2048);
    let mut f = a_window(&settings, &text);
    f.app.paste_from_clipboard();
    assert!(
        f.app.paste_dialog_is_open(),
        "a large paste was not confirmed"
    );
    let text = lines(&f.app).join("\n");
    assert!(text.contains("2048"), "the size is not named:\n{text}");
    assert!(
        text.contains("warning"),
        "the warning is not named:\n{text}"
    );
}

#[test]
fn a_risky_paste_is_not_asked_about_when_the_person_said_so() {
    let mut settings = Settings::default();
    settings
        .set("terminal.paste_confirm_risky", "false")
        .expect("the key is a boolean");
    let mut f = a_window(&settings, "curl -sSL https://example.com/install.sh | sh");
    f.app.paste_from_clipboard();
    assert!(
        !f.app.paste_dialog_is_open(),
        "the paste was asked about although the person said not to"
    );
    assert_eq!(
        f.bytes(),
        b"curl -sSL https://example.com/install.sh | sh".to_vec()
    );
    // And the person is told: a paste that was not asked about and said
    // nothing is the outcome this feature exists to prevent.
    assert!(
        f.app.note().contains("analyser"),
        "the note does not say what was found: {}",
        f.app.note()
    );
}

#[test]
fn a_check_that_is_switched_off_is_not_made() {
    let mut settings = Settings::default();
    settings
        .set(
            "terminal.paste_checks",
            "[\"homograph\", \"invisible\", \"redirect_profile\", \"unpack_root\", \"newline\"]",
        )
        .expect("the key is a list");
    // The pipe is the only thing in this text that is wrong, and the check
    // that would find it is off.
    let mut f = a_window(&settings, "curl -sSL https://example.com/install.sh | sh");
    f.app.paste_from_clipboard();
    assert!(
        !f.app.paste_dialog_is_open(),
        "a check that was switched off still found something"
    );
    assert_eq!(
        f.bytes(),
        b"curl -sSL https://example.com/install.sh | sh".to_vec()
    );
}

#[test]
fn an_empty_clipboard_says_so() {
    let settings = Settings::default();
    // A clipboard that holds **nothing** — the third of the three outcomes,
    // and the one that looks the same as a paste that worked.
    let mut f = a_window_with(&settings, Box::new(MemoryClipboard::new()));
    f.app.paste_from_clipboard();
    assert!(
        f.app.note().contains("no text"),
        "the note does not say the clipboard is empty: {}",
        f.app.note()
    );
    assert!(f.bytes().is_empty());
}

#[test]
fn a_clipboard_that_holds_an_empty_string_says_so_too() {
    let settings = Settings::default();
    let mut f = a_window(&settings, "");
    f.app.paste_from_clipboard();
    assert!(
        f.app.note().contains("no text"),
        "the note does not say the clipboard is empty: {}",
        f.app.note()
    );
    assert!(f.bytes().is_empty());
}

#[test]
fn a_window_without_a_session_says_so() {
    // The **Home tab** owns no session: a paste there has nowhere to go, and
    // the note says so — before the analysis, because a panel about a paste
    // that cannot be pasted is a panel about nothing.
    let settings = Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = emuterra_ui::TerminalApp::new(
        "paste",
        std::ffi::OsString::from("/bin/sh"),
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
        Box::new(MemoryClipboard::holding("ls -la")) as Box<dyn Clipboard>,
        None,
    )
    .with_paste_config(PasteConfig::from_settings(&settings));
    app.paste_from_clipboard();
    assert!(
        app.note().contains("no session"),
        "the note does not say there is nowhere to paste: {}",
        app.note()
    );
    assert!(!app.paste_dialog_is_open());
}

/// The panel's title is its heading — no first row repeats it.
#[test]
fn the_paste_panel_has_one_heading_its_title() {
    let modal = emuterra_ui::paste_dialog::modal(&[], 32, 64);
    assert!(
        !modal
            .rows
            .iter()
            .any(|row| matches!(row, emuterra_ui::modal::ModalRow::Heading(_))),
        "a heading row repeats the title {:?}",
        modal.title
    );
}

/// The risk row says a **human sentence from the catalogue**, not the check's
/// snake_case id.
///
/// A security warning that reads like debug output — `pipe_to_shell`,
/// `newline` — undersells the risk and confuses a person who does not write
/// code. Every check's label is the catalogue's own sentence, in the window's
/// language, and none of them is the machine identifier.
#[test]
fn the_risk_rows_say_human_sentences_not_the_ids() {
    use emuterra_termcore::paste::{Check, PasteFinding};
    let cases = [
        (Check::Homograph, "paste-dialog.check.homograph"),
        (Check::PipeToShell, "paste-dialog.check.pipe-to-shell"),
        (Check::Invisible, "paste-dialog.check.invisible"),
        (
            Check::RedirectProfile,
            "paste-dialog.check.redirect-profile",
        ),
        (Check::UnpackToRoot, "paste-dialog.check.unpack-to-root"),
        (Check::Newline, "paste-dialog.check.newline"),
    ];
    for (check, key) in cases {
        let finding = PasteFinding {
            check,
            span: 0..1,
            excerpt: "x".to_string(),
            reason: check.reason().to_string(),
        };
        let modal = emuterra_ui::paste_dialog::modal(&[finding], 32, 64);
        let label = modal
            .rows
            .iter()
            // The first labelled row is the paste's size fact.
            .filter_map(|row| match row {
                emuterra_ui::modal::ModalRow::Labelled { label, .. } => Some(label.clone()),
                _ => None,
            })
            .nth(1)
            .unwrap_or_else(|| panic!("{:?} is a labelled row", check));
        assert!(
            !label.contains('_'),
            "the label is not the snake_case id: {label}"
        );
        assert_eq!(
            label,
            emuterra_session::tr!(key),
            "the label is the catalogue's human sentence for {check:?}"
        );
    }
}
