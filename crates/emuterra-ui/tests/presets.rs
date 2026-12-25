//! The **session presets** in the window: the host panel's *Save as preset…*
//! button, the form it opens, and the new-host form with its **Preset** row.
//!
//! ## What this file is for
//!
//! Three claims about a person using presets:
//!
//! * the host panel has the **Save as preset…** button, and pressing it opens
//!   the form that asks for the name;
//! * saving from the window writes the **presets file** — beside the
//!   bookmarks file — and the **bookmarks file is not touched**;
//! * the new-host form has a **Preset** row, and a bookmark created through it
//!   starts from the preset that was named.

use std::path::PathBuf;
use std::sync::Arc;

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::modal::ModalRow;

/// The host the fixture is about.
const ALIAS: &str = "web-1";

/// A directory the test owns, with an ssh config in it.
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
            format!(
                "# PROD\nHost {ALIAS}\n  HostName 192.0.2.10\n  User deploy\n  Port 2222\n\
                 IdentityFile ~/.ssh/id_web\n"
            ),
        )
        .expect("the config is written");
        path
    }
}

/// An application with the real settings and the real font.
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

/// An application that knows where the files are.
fn an_app_with(fixture: &Fixture) -> emuterra_ui::app::TerminalApp {
    an_app().with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: fixture.config(),
        bookmarks: fixture.path("bookmarks.toml"),
        settings_path: Some(fixture.path("settings.toml")),
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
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

/// Moves the focus to the panel's **buttons** row.
///
/// The walk is the panel's own: `Down` moves the focus from row to row, and
/// the helper asks the panel **where** the row is instead of counting from a
/// row the sheet may move (the sheet opens with the focus on its **strip**,
/// which is a focusable row of its own).
fn focus_the_buttons(app: &mut emuterra_ui::app::TerminalApp) {
    for _ in 0..app.modal_rows().len() + 2 {
        // The row that holds *Save as preset…* — the host's own actions, at
        // the end of Basic, after the password's and the key's.
        if matches!(
            app.modal_rows().get(app.modal_focus()),
            Some(ModalRow::Buttons { buttons, .. })
                if buttons.iter().any(|button| button.key == "save-as-preset")
        ) {
            return;
        }
        app.press(key(KeyCode::Down));
    }
    panic!("the panel has no buttons row");
}

/// How many `Right` presses walk the focused **buttons row** from its default
/// to the button `key` names.
///
/// The row is asked **which** button it has and where the chosen one stands,
/// so the test does not count from a default that the sheet may move: the
/// sheet's actions row answers `Enter` with its **first** button (a stray
/// `Enter` must not close the sheet and throw the work away), and a test
/// that counted from the old default would walk to the wrong button.
fn steps_to_the_button(app: &mut emuterra_ui::app::TerminalApp, key: &str) -> usize {
    let rows = app.modal_rows().to_vec();
    let ModalRow::Buttons { buttons, selected } = &rows[app.modal_focus()] else {
        panic!("the focused row is not a buttons row");
    };
    let index = buttons
        .iter()
        .position(|button| button.key == key)
        .unwrap_or_else(|| panic!("the row has no button `{key}`: {buttons:?}"));
    index.saturating_sub(*selected)
}

/// Types a word into the focused field.
fn type_word(app: &mut emuterra_ui::app::TerminalApp, word: &str) {
    for c in word.chars() {
        app.press(key(KeyCode::Char(c)));
    }
}

// ---------------------------------------------------------------------------
// The host panel's button
// ---------------------------------------------------------------------------

/// The host panel has the **Save as preset…** button, and it is **drawn**.
#[test]
fn the_host_panel_has_a_save_as_preset_button() {
    let fixture = Fixture::new();
    let mut app = an_app_with(&fixture);

    assert!(app.open_host_details(ALIAS), "the panel opens");

    let text = app.modal_lines().join("\n");
    assert!(
        text.contains("Save as preset"),
        "the button is drawn in the panel: {text}"
    );
}

/// Pressing the button opens the form that asks for the name — and saving
/// from there writes the **presets file**, not the bookmarks file.
#[test]
fn saving_a_preset_from_the_window_writes_the_presets_file() {
    let fixture = Fixture::new();
    let mut app = an_app_with(&fixture);
    app.open_host_details(ALIAS);

    // The **button** is *Save as preset…*: the row's own arrows walk it, and
    // the walk is counted from the row's **own** default.
    focus_the_buttons(&mut app);
    let steps = steps_to_the_button(&mut app, "save-as-preset");
    for _ in 0..steps {
        app.press(key(KeyCode::Right));
    }
    app.press(key(KeyCode::Enter));

    assert!(
        app.preset_save_is_open(),
        "the form is open: {}",
        app.modal_lines().join("\n")
    );

    type_word(&mut app, "web");
    app.press(key(KeyCode::Enter));

    assert!(
        !app.preset_save_is_open(),
        "the form is closed after the save"
    );
    assert!(
        fixture.path("presets.toml").exists(),
        "the presets file is written: {}",
        app.note()
    );
    assert!(
        !fixture.path("bookmarks.toml").exists(),
        "the **bookmarks** file is not touched: a preset changes new bookmarks \
         only"
    );

    let doc: toml::Table = toml::from_str(
        &std::fs::read_to_string(fixture.path("presets.toml")).expect("the file is there"),
    )
    .expect("the file is TOML");
    assert_eq!(
        doc["preset"][0]["name"].as_str(),
        Some("web"),
        "the preset is named what the person typed: {doc:?}"
    );
    assert_eq!(
        doc["preset"][0]["identity_file"].as_str(),
        Some("~/.ssh/id_web"),
        "the key of the session is in the preset: {doc:?}"
    );
}

// ---------------------------------------------------------------------------
// The new host's form
// ---------------------------------------------------------------------------

/// The host manager has a **New…** button, and the form it opens has the
/// **Preset** row.
#[test]
fn the_new_host_form_has_a_preset_row() {
    let fixture = Fixture::new();
    let mut app = an_app_with(&fixture);

    assert!(app.open_host_manager(), "the Hosts page opens");
    // The **New…** button is the page's own foot.
    let foot = app.hosts_page_buttons();
    assert!(
        foot.contains(&"new".to_string()),
        "the page has the button: {foot:?}"
    );

    assert!(app.open_new_host(), "the form opens");
    let text = app.modal_lines().join("\n");
    assert!(
        text.contains("Preset"),
        "the form has the preset row: {text}"
    );
}

/// A bookmark created through the form starts from the **preset** that was
/// named — and the preset's settings are the ones the new bookmark gets.
#[test]
fn a_new_bookmark_starts_from_the_preset_the_form_names() {
    let fixture = Fixture::new();
    let mut app = an_app_with(&fixture);
    // A preset, saved through the product's own store.
    let presets = emuterra_session::presets::PresetStore::with_settings(
        fixture.path("presets.toml"),
        fixture.path("settings.toml"),
    );
    presets
        .save_preset(emuterra_session::presets::Preset {
            name: "web".to_string(),
            auth_mode: Some("password".to_string()),
            identity_file: Some("~/.ssh/id_web".to_string()),
            ..Default::default()
        })
        .expect("the preset is saved");

    assert!(app.open_new_host(), "the form opens");
    // The name, the host and the preset — typed into the form's fields. The
    // focus starts on the **name** row, and `Down` moves it on.
    type_word(&mut app, "new-host");
    app.press(key(KeyCode::Down));
    type_word(&mut app, "192.0.2.50");
    app.press(key(KeyCode::Down));
    app.press(key(KeyCode::Down));
    app.press(key(KeyCode::Down));
    type_word(&mut app, "web");
    app.press(key(KeyCode::Enter));

    let bookmarks: toml::Table = toml::from_str(
        &std::fs::read_to_string(fixture.path("bookmarks.toml")).expect("the file is there"),
    )
    .expect("the file is TOML");
    assert_eq!(
        bookmarks["bookmark"][0]["name"].as_str(),
        Some("new-host"),
        "{bookmarks:?}"
    );
    assert_eq!(
        bookmarks["bookmark"][0]["identity_file"].as_str(),
        Some("~/.ssh/id_web"),
        "the preset's key is the new bookmark's key: {bookmarks:?}"
    );
    assert_eq!(
        bookmarks["bookmark"][0]["auth"]["mode"].as_str(),
        Some("password"),
        "the preset's mode is the new bookmark's mode: {bookmarks:?}"
    );
}

/// A host that already has the name is kept: the form refuses and says why.
#[test]
fn a_new_host_never_replaces_a_bookmark_of_the_same_name() {
    let fixture = Fixture::new();
    let mut app = an_app_with(&fixture);
    emuterra_session::bookmarks::BookmarkStore::with_settings(
        fixture.path("bookmarks.toml"),
        fixture.path("settings.toml"),
    )
    .upsert(emuterra_session::bookmarks::Bookmark {
        name: "web-1".to_string(),
        hostname: "192.0.2.10".to_string(),
        ..Default::default()
    })
    .expect("the bookmark is saved");

    assert!(app.open_new_host(), "the form opens");
    type_word(&mut app, "web-1");
    app.press(key(KeyCode::Down));
    type_word(&mut app, "192.0.2.50");
    app.press(key(KeyCode::Enter));

    let text = std::fs::read_to_string(fixture.path("bookmarks.toml")).expect("the file is there");
    assert!(text.contains("192.0.2.10"), "{text}");
    assert!(!text.contains("192.0.2.50"), "{text}");
    assert_eq!(
        app.note,
        emuterra_session::tr!("connect-dialog.bookmark-exists", "name" => "web-1")
    );
}
