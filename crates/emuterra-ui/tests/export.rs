//! The **Export sessions** panel in the window.
//!
//! The claims are about a **person** using it:
//!
//! * *Sessions → Export sessions…* opens the panel;
//! * the panel says what it will write — the **counts** and what the format
//!   does with the tree — **before** the file is written;
//! * the passwords are **off** until they are asked for, and a plain-text
//!   format with the passwords needs the **second confirmation**;
//! * the export writes the file.

use std::path::PathBuf;
use std::sync::Arc;

use emuterra_secrets::SecretStore;
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::export_dialog as panel;
use emuterra_ui::modal::ModalRow;

/// The password every test uses.
const MARKER: &str = "MARKER-SECRET-123";

/// A directory the test owns.
struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("the temporary directory is made"),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn config(&self) -> PathBuf {
        let path = self.path("config");
        std::fs::write(
            &path,
            "Host web-1\n  HostName 192.0.2.10\n  User root\n  Port 22\n",
        )
        .expect("the config is written");
        path
    }
}

/// An application with the real settings.
fn an_app() -> emuterra_ui::app::TerminalApp {
    let s = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_ui::app::TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    )
    .with_tree(Vec::new(), "hosts".to_string())
}

/// An application that knows where the files are, with a **memory** store.
fn an_app_with(fixture: &Fixture) -> emuterra_ui::app::TerminalApp {
    let store = emuterra_secrets::MemoryStore::new();
    store
        .set(
            &emuterra_secrets::SecretKey::ssh("192.0.2.10", 22, "root"),
            &emuterra_secrets::Secret::new(MARKER),
        )
        .expect("the password is stored");
    an_app().with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: fixture.config(),
        bookmarks: fixture.path("bookmarks.toml"),
        settings_path: Some(fixture.path("settings.toml")),
        store: Arc::new(store),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
    })
}

/// A key press.
fn key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// Whether a row can take the focus — **the panel's own answer**, not a copy of
/// it.
///
/// This test used to carry its own three-arm `matches!` over `Input`, `Choice`
/// and `Buttons`. The day the export panel's **Format** row became a `Select` the
/// copy went stale, the walk under-counted one stop, and the typed path landed in
/// the wrong row: the test failed with *"the export needs a file to write"*. A
/// second answer to *"can this row be focused"* is the defect this repository
/// keeps finding — `ModalRow::focusable()` is what the window's own hit map asks,
/// so the test asks it too.
fn focusable(row: &ModalRow) -> bool {
    row.focusable()
}

/// Moves the focus to the panel's **buttons** row.
///
/// The count is the number of **focusable** rows between the top and the
/// buttons, because the panel's focus starts on its first row — which is a
/// line of text and cannot take the focus — and `Down` skips what cannot.
fn focus_the_buttons(app: &mut emuterra_ui::app::TerminalApp) {
    let rows = app.modal_rows().to_vec();
    let buttons = rows
        .iter()
        .position(|r| matches!(r, ModalRow::Buttons { .. }))
        .expect("the panel has a buttons row");
    for _ in 0..downs_to(&rows, buttons) {
        app.press(key(KeyCode::Down));
    }
}

/// How many `Down` presses it takes to reach the row, from the top.
///
/// The panel's focus starts on row **0** — a line of text, which cannot take
/// the focus — and every `Down` moves to the next row that can. So the count
/// is the number of focusable rows up to and including the one wanted.
fn downs_to(rows: &[ModalRow], target: usize) -> usize {
    rows.iter()
        .take(target + 1)
        .skip(1)
        .filter(|r| focusable(r))
        .count()
}

/// The value of the row with the key.
fn value_of(rows: &[ModalRow], key: &str) -> String {
    for row in rows {
        match row {
            ModalRow::Input { key: k, field, .. } if k == key => return field.value().to_string(),
            ModalRow::Choice {
                key: k, selected, ..
            } if k == key => return selected.to_string(),
            _ => {}
        }
    }
    String::new()
}

// ---------------------------------------------------------------------------
// The panel
// ---------------------------------------------------------------------------

/// *Sessions → Export sessions…* opens the panel.
#[test]
fn the_sessions_menu_opens_the_export_panel() {
    let fixture = Fixture::new();
    let mut app = an_app_with(&fixture);

    assert!(!app.export_dialog_is_open(), "it is not open to begin with");
    app.run_chrome_action_value(
        "Export sessions…",
        emuterra_ui::chrome::ChromeAction::ExportSessions,
    );
    assert!(app.export_dialog_is_open(), "the panel is open");
    let text = app.modal_lines().join("\n");
    assert!(text.contains("Format"), "the format row is there: {text}");
    assert!(text.contains("File"), "the file row is there: {text}");
}

/// The passwords are **off** until they are asked for.
#[test]
fn the_passwords_are_off_until_they_are_asked_for() {
    let fixture = Fixture::new();
    let mut app = an_app_with(&fixture);
    app.run_chrome_action_value(
        "Export sessions…",
        emuterra_ui::chrome::ChromeAction::ExportSessions,
    );
    let rows = app.modal_rows().to_vec();
    assert_eq!(
        value_of(&rows, panel::WITH_PASSWORDS),
        "false",
        "the passwords are not included by default"
    );
}

/// The panel says what it will write **before** the file is written.
#[test]
fn the_panel_shows_the_summary_before_the_file_is_written() {
    let fixture = Fixture::new();
    let mut app = an_app_with(&fixture);
    app.run_chrome_action_value(
        "Export sessions…",
        emuterra_ui::chrome::ChromeAction::ExportSessions,
    );
    let text = app.modal_lines().join("\n");
    assert!(text.contains("format:"), "the summary is drawn: {text}");
    assert!(text.contains("hosts"), "the count is drawn: {text}");
}

/// A plain-text export with the passwords needs the **second confirmation**.
#[test]
fn a_plain_text_export_with_passwords_needs_the_confirmation() {
    let mut dialog = panel::ExportDialog::new("json");
    dialog.with_passwords = true;
    assert!(dialog.needs_confirmation());
    assert!(!dialog.may_export(), "the export may not go ahead");
    let warning = dialog.warning().expect("the warning");
    assert!(warning.contains("plain text"), "{warning}");

    dialog.plaintext = true;
    assert!(dialog.may_export(), "with the confirmation it may");
}

/// The **native** format is encrypted, so it does **not** ask for the
/// confirmation — and the panel asks for the passphrase instead.
#[test]
fn the_native_format_asks_for_a_passphrase_and_not_for_a_confirmation() {
    let mut dialog = panel::ExportDialog::new("emuterra");
    dialog.with_passwords = true;
    assert!(!dialog.needs_confirmation());
    let modal = dialog.modal();
    let has_passphrase = modal
        .rows
        .iter()
        .any(|r| matches!(r, ModalRow::Input { key, .. } if key == panel::PASSPHRASE));
    assert!(has_passphrase, "the passphrase row is there");
}

/// The panel's **projection** never carries a secret.
#[test]
fn the_panel_never_prints_the_passphrase() {
    let mut dialog = panel::ExportDialog::new("emuterra");
    dialog.passphrase = MARKER.to_string();
    let text = dialog
        .modal()
        .rows
        .iter()
        .map(|r| r.text())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !text.contains(MARKER),
        "the passphrase is not in the panel: {text}"
    );
    let debug = format!("{dialog:?}");
    assert!(!debug.contains(MARKER), "nor in the Debug: {debug}");
}

/// The export writes the file, and the file is **not** in the panel.
#[test]
fn the_export_writes_the_file() {
    let fixture = Fixture::new();
    let mut app = an_app_with(&fixture);
    // A bookmark to export.
    let store = emuterra_session::bookmarks::BookmarkStore::with_settings(
        fixture.path("bookmarks.toml"),
        fixture.path("settings.toml"),
    );
    store
        .upsert(emuterra_session::bookmarks::Bookmark {
            name: "web-1".to_string(),
            hostname: "192.0.2.10".to_string(),
            user: "root".to_string(),
            port: 22,
            ..Default::default()
        })
        .expect("a bookmark");

    let out = fixture.path("sessions.emtexport");
    app.open_export_dialog();
    // The file's name, and the passphrase — the native format is **always**
    // encrypted, so the passphrase is asked for in the panel's own masked
    // field.
    focus_row_by_key(&mut app, panel::PATH);
    for c in out.to_string_lossy().chars() {
        app.press(key(KeyCode::Char(c)));
    }
    focus_row_by_key(&mut app, panel::PASSPHRASE);
    for c in "export passphrase".chars() {
        app.press(key(KeyCode::Char(c)));
    }
    focus_the_buttons(&mut app);
    // The **Export** button is the **last** one — the foot's order puts the
    // primary last — and the default is *Cancel*, so the button bar is moved
    // to the right before the press.
    app.press(key(KeyCode::Right));
    app.press(key(KeyCode::Enter));

    assert!(out.exists(), "the file is written: {}", app.note());
    let bytes = std::fs::read(&out).expect("the file");
    assert_eq!(&bytes[..4], b"SEXP", "the file is an Emuterra export");
    assert!(
        !String::from_utf8_lossy(&bytes).contains(MARKER),
        "the password is not in the file"
    );
}

/// Moves the focus to the row with the **key**, wherever it is.
///
/// The way up is pressed first, so the helper is **absolute**: it does not
/// matter where the keyboard was.
fn focus_row_by_key(app: &mut emuterra_ui::app::TerminalApp, wanted: &str) {
    let rows = app.modal_rows().to_vec();
    let target = rows
        .iter()
        .position(|r| match r {
            ModalRow::Input { key, .. } | ModalRow::Choice { key, .. } => key == wanted,
            _ => false,
        })
        .unwrap_or_else(|| panic!("the panel has a `{wanted}` row"));
    for _ in 0..12 {
        app.press(key(KeyCode::Up));
    }
    for _ in 0..downs_to(&rows, target) {
        app.press(key(KeyCode::Down));
    }
}

/// An existing file is replaced only after the panel has asked.
#[test]
fn an_existing_file_is_asked_about_before_it_is_replaced() {
    let fixture = Fixture::new();
    std::fs::write(fixture.path("settings.toml"), "").expect("the settings");
    let out = fixture.path("old.backup");
    std::fs::write(&out, "last month").expect("the old file");
    let mut app = an_app_with(&fixture);
    assert!(app.open_export_dialog());
    let rows = app.modal_rows().to_vec();
    let row = rows
        .iter()
        .position(|r| matches!(r, ModalRow::Input { key, .. } if key == panel::PATH))
        .expect("the file row");
    for _ in 0..downs_to(&rows, row) {
        app.press(key(KeyCode::Down));
    }
    for c in out.to_str().expect("a path").chars() {
        app.press(key(KeyCode::Char(c)));
    }
    // The native format needs a passphrase.
    let rows = app.modal_rows().to_vec();
    let phrase = rows
        .iter()
        .position(|r| matches!(r, ModalRow::Input { key, .. } if key == panel::PASSPHRASE))
        .expect("the passphrase row");
    while app.modal_focus() != phrase {
        app.press(key(KeyCode::Down));
    }
    for c in "a long export passphrase".chars() {
        app.press(key(KeyCode::Char(c)));
    }
    let press_export = |app: &mut emuterra_ui::app::TerminalApp| {
        let ordinal = app
            .modal_buttons()
            .into_iter()
            .find(|(_, _, key)| key == panel::EXPORT)
            .map(|(n, _, _)| n)
            .expect("the button");
        app.modal_button_press(ordinal);
    };

    press_export(&mut app);
    assert_eq!(std::fs::read(&out).unwrap(), b"last month");
    assert!(app.export_dialog_is_open(), "the panel asks");
    let text = app.modal_lines().join("\n");
    assert!(text.contains("already there"), "{text}");

    press_export(&mut app);
    assert!(!app.export_dialog_is_open(), "{}", app.note());
    assert_ne!(std::fs::read(&out).unwrap(), b"last month");
}
