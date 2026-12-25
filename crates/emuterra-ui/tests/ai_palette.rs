//! The **AI palette** in the window.
//!
//! ## The four claims this file is for
//!
//! 1. **The palette opens with the actions.**
//! 2. **The palette's chord is the binding.** The chord is the schema's
//!    `ai.palette_key`, the table's row is `global`, and the window's own
//!    binding table reads the same key.
//! 3. **With `ai.enabled = false` the palette is not built**, and the window
//!    says why — the same rule the context menu's *Ask AI…* row follows.
//! 4. **The binding row is in the table** — the schema's key and
//!    `emuterra_session::keybinds::KEYBINDINGS` are one fact, and the window
//!    reads the schema.
//!
//! ## Nothing is sent
//!
//! Opening the palette writes **zero** bytes into the session, and choosing an
//! action sends nothing either: the model call is the AI crate's, and this
//! crate does not depend on it (see `emuterra_ui::ai_panel`'s module
//! comment). The transport here is a **recording** one, so "nothing was sent"
//! is a measurement and not a promise.

use std::io;
use std::sync::{Arc, Mutex};

use emuterra_session::keybinds::{Context, KEYBINDINGS};
use emuterra_session::Settings;
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::ai_palette::{self, Action};
use emuterra_ui::app::{Action as WindowAction, Bindings};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::modal::ModalRow;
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

/// `Ctrl+Shift+I` — the palette's chord.
fn palette_chord() -> Key {
    Key {
        code: KeyCode::Char('i'),
        ctrl: true,
        shift: true,
        alt: false,
    }
}

/// A window over a recording transport, with the given settings.
fn a_window(settings: &Settings) -> (emuterra_ui::TerminalApp, Arc<Mutex<Vec<u8>>>) {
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
        "ai-palette",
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
        MouseConfig::from_settings(settings),
        Box::new(emuterra_ui::clipboard::MemoryClipboard::new()),
        None,
    )
    .with_settings(settings);
    (app, written)
}

/// The list the open panel draws.
fn the_list(app: &emuterra_ui::TerminalApp) -> Vec<(String, String)> {
    app.modal_rows()
        .iter()
        .filter_map(|row| match row {
            ModalRow::List { key, items, .. } if key == ai_palette::LIST_KEY => Some(
                items
                    .iter()
                    .map(|item| (item.label.clone(), item.detail.clone()))
                    .collect(),
            ),
            _ => None,
        })
        .next()
        .expect("the palette draws its list")
}

#[test]
fn the_palette_opens_with_the_actions() {
    let settings = Settings::default();
    let (mut app, written) = a_window(&settings);

    let action = app
        .press(palette_chord())
        .expect("the chord means something");
    assert_eq!(
        action,
        WindowAction::AiPalette,
        "the chord opens the palette"
    );
    app.apply(action);

    let rows = the_list(&app);
    assert_eq!(rows.len(), 7, "the table has seven rows");
    for (index, (label, detail)) in rows.iter().enumerate() {
        let expected = Action::from_index(index).expect("seven actions");
        assert_eq!(
            *detail,
            expected.number().to_string(),
            "row {} carries its action number",
            index + 1
        );
        assert_eq!(
            *label,
            expected.label(),
            "row {} carries its label",
            index + 1
        );
    }

    // Opening the palette sends **nothing**.
    assert!(
        written.lock().expect("the recorder's lock").is_empty(),
        "the palette wrote into the session: {:?}",
        written.lock().expect("the recorder's lock")
    );
}

#[test]
fn the_palette_chord_is_the_binding() {
    let settings = Settings::default();

    // The schema's own default, and the table's row that names it.
    let spec = emuterra_session::defaults::SPECS
        .iter()
        .find(|s| s.key == "ai.palette_key")
        .expect("the schema has the palette's key");
    assert_eq!(spec.default, "ctrl+shift+i", "the default chord");

    let row = KEYBINDINGS
        .iter()
        .find(|row| row.key == "ai.palette_key")
        .expect("the table has the palette's row");
    assert_eq!(row.context, Context::Global, "the palette is the window's");

    // The window's own binding table reads the same key.
    let bindings = Bindings::from_settings(&settings).expect("the bindings parse");
    assert!(
        bindings.ai_palette.matches(&palette_chord()),
        "the window's binding is the chord the schema holds"
    );
}

#[test]
fn with_ai_disabled_the_palette_is_not_built() {
    let mut settings = Settings::default();
    settings
        .set("ai.enabled", "false")
        .expect("the schema holds the key");
    let (mut app, written) = a_window(&settings);

    let action = app
        .press(palette_chord())
        .expect("the chord means something");
    assert_eq!(
        action,
        WindowAction::AiPalette,
        "the chord is still the chord"
    );
    app.apply(action);

    assert!(
        app.modal_rows().is_empty(),
        "the palette is not built: {:?}",
        app.modal_rows()
    );
    assert!(
        !app.note().is_empty(),
        "the window says why the palette is not there"
    );
    assert!(
        written.lock().expect("the recorder's lock").is_empty(),
        "nothing was sent"
    );
}

#[test]
fn the_binding_row_is_in_the_table() {
    let row = KEYBINDINGS
        .iter()
        .find(|row| row.key == "ai.palette_key")
        .expect("the table has the palette's row");
    assert_eq!(row.action, "ai_palette", "the row names the action");
    assert_eq!(row.context, Context::Global, "the palette is the window's");
    assert_eq!(
        row.plan_row, None,
        "the keybindings table has no row for the palette"
    );
}

/// A digit selects the item it numbers, and Enter with no AI profile
/// shows the reason and a button to Settings → AI instead of closing silently.
#[test]
fn a_digit_selects_and_no_profile_says_so() {
    let settings = Settings::default();
    let (mut app, _written) = a_window(&settings);
    let action = app.press(palette_chord()).expect("the chord");
    app.apply(action);

    let digit = |c: char| Key {
        code: KeyCode::Char(c),
        ctrl: false,
        shift: false,
        alt: false,
    };
    app.press(digit('2'));
    let selected = app
        .modal_rows()
        .iter()
        .find_map(|row| match row {
            ModalRow::List { selected, .. } => Some(*selected),
            _ => None,
        })
        .expect("the list");
    assert_eq!(selected, 1, "the digit 2 selects the second action");

    app.press(Key {
        code: KeyCode::Enter,
        ctrl: false,
        shift: false,
        alt: false,
    });
    assert!(
        app.modal_rows().iter().any(|row| matches!(
            row,
            ModalRow::Text(t) if t.contains("No AI profile")
        )),
        "the panel stays and says there is no profile: {:?}",
        app.modal_rows()
    );
    let buttons = app.modal_buttons();
    let open = buttons
        .iter()
        .position(|(_, _, key)| key == ai_palette::NO_PROFILE_SETTINGS)
        .expect("a button that opens Settings");
    app.modal_button_press(buttons[open].0);
    assert!(
        app.modal_rows().is_empty(),
        "the panel is closed after the button"
    );
}

/// The real provider answers "no profile" with the sentinel, and the
/// window turns it into the panel with the button to Settings → AI.
#[test]
fn a_provider_without_a_profile_opens_the_no_profile_panel() {
    let settings = Settings::default();
    let (app, _written) = a_window(&settings);
    let mut app = app.with_ai_provider(std::sync::Arc::new(|_request| {
        Err(emuterra_ui::ai_request::NO_PROFILE.to_string())
    }));
    let action = app.press(palette_chord()).expect("the chord");
    app.apply(action);
    app.press(Key {
        code: KeyCode::Enter,
        ctrl: false,
        shift: false,
        alt: false,
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app
        .modal_rows()
        .iter()
        .all(|row| !matches!(row, ModalRow::Text(t) if t.contains("No AI profile")))
    {
        app.tick();
        assert!(
            std::time::Instant::now() < deadline,
            "the panel never opened"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(app
        .modal_buttons()
        .iter()
        .any(|(_, _, key)| key == ai_palette::NO_PROFILE_SETTINGS));
}

#[test]
fn the_shortcut_digits_clear_the_lists_right_edge() {
    let settings = Settings::default();
    let (mut app, _written) = a_window(&settings);
    let action = app
        .press(palette_chord())
        .expect("the chord means something");
    app.apply(action);
    let size = (1200u32, 800u32);
    let chrome = app.paint_frame(size);
    let map = app.refresh_hits(size);
    let band = map
        .modal_buttons
        .iter()
        .find(|s| {
            matches!(
                s.hit,
                emuterra_ui::chrome::Hit::ModalListItem { index: 0, .. }
            )
        })
        .expect("the first item is a target")
        .band;
    let cfg = ChromeConfig::from_settings(&settings);
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font).expect("the font loads");
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
    let digit = Action::from_index(0)
        .expect("seven actions")
        .number()
        .to_string();
    let label = chrome
        .labels
        .iter()
        .filter(|l| l.text == digit)
        .max_by(|a, b| a.x.total_cmp(&b.x))
        .expect("the digit is drawn");
    assert!(
        label.x + m.width(&digit) <= band.x + band.w - 4.0,
        "the digit touches the list's edge"
    );
}
