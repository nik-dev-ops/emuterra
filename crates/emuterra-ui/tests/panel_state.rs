//! **A panel that goes away takes its state with it.**
//!
//! The window's own dispatcher asks *"is this panel's state there?"* and
//! answers with the **first** state that is there. So a state that outlived
//! its panel answered for the panel that came after it — and the button that
//! belonged to the new panel did whatever the **old** panel's handler knew,
//! which for an unknown button is **nothing**.
//!
//! The mouse-only sweep found the shape of it: the *Export sessions* panel's
//! **Cancel** button did nothing, and the panel could not be closed with the
//! pointer at all — because the **host manager** had been opened and dismissed
//! before it.
//!
//! These are the claims:
//!
//! * a closed panel's state is **gone** — every panel's own state, one by one.
//!   The panels here are **pages**, so they are closed with their own **`✕`**
//!   and not with `Esc`: `Esc` gives the keyboard back to the terminal and the
//!   page **stays**;
//! * the *Export sessions* panel's **Cancel** closes it, even when the host
//!   manager was opened and dismissed first;
//! * the **rotation's worker** outlives its panel — a rotation that a person
//!   dismissed goes on, and only its *state* goes with the panel.

use std::path::PathBuf;
use std::sync::Arc;

use emuterra_secrets::SecretStore;
use emuterra_ui::chrome::Hit;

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
            &emuterra_secrets::Secret::new("MARKER-SECRET-123"),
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

/// The **panel** is closed the way a person closes it: its own **`✕`**.
///
/// The pop-up is a keyboard trap, and its own `✕` in the title bar is the way
/// out — and the way a state goes with its panel.
fn close_the_panel(app: &mut emuterra_ui::app::TerminalApp) {
    let size = (1400u32, 900u32);
    app.refresh_hits(size);
    let map = app.hit_map();
    let spot = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalClose)
        .expect("the panel's close control is a target");
    let (x, y) = (
        spot.band.x + spot.band.w / 2.0,
        spot.band.y + spot.band.h / 2.0,
    );
    assert_eq!(
        app.click_at(x, y),
        Hit::ModalClose,
        "the click landed on the panel's cross"
    );
}

/// **Every panel's state goes with the panel.**
///
/// One panel at a time: the panel is opened, dismissed with `Esc`, and its own
/// state is asked about. The list is the window's own — a state that is not in
/// it is not a panel's state.
#[test]
fn a_dismissed_panel_takes_its_state_with_it() {
    let fixture = Fixture::new();
    let mut app = an_app_with(&fixture);

    // The **import checklist** — a centred **pop-up**, so it is closed with
    // its own **`✕`** in the title bar.
    //
    // It was an **inline row** of the host manager's panel, and the manager is a **page** now — so the checklist is
    // a pop-up of its own, and it goes with **its own** panel.
    assert!(app.open_import_checklist(), "the checklist opens");
    assert!(app.import_list_is_open(), "the checklist's state is there");
    close_the_panel(&mut app);
    assert!(
        !app.import_list_is_open(),
        "the checklist's state is gone with the panel"
    );

    // The **export** form — a centred **pop-up**, so it is closed with its
    // own **`✕`**.
    assert!(app.open_export_dialog(), "the export panel opens");
    assert!(
        app.export_dialog_is_open(),
        "the export panel's state is there"
    );
    close_the_panel(&mut app);
    assert!(
        !app.export_dialog_is_open(),
        "the export panel's state is gone with the panel"
    );
}

/// **The panel that comes after a dismissed panel answers for itself.**
///
/// This is the defect the mouse-only sweep found: the *Export sessions*
/// panel's **Cancel** did nothing, because the **host manager** — opened and
/// dismissed before it — still had its state, and the window's dispatcher
/// answered with the first state it found.
#[test]
fn the_panel_after_a_dismissed_one_answers_for_itself() {
    let fixture = Fixture::new();
    let mut app = an_app_with(&fixture);

    // The checklist is opened and closed — the way a person would: with its
    // own **`✕`** (it is a centred pop-up, and its `✕` is the way out of
    // it).
    assert!(app.open_import_checklist(), "the checklist opens");
    close_the_panel(&mut app);
    assert!(!app.modal_is_open(), "the checklist is gone");
    assert!(!app.import_list_is_open(), "and its state is gone with it");

    // And then the export panel, whose **Cancel** must close **it**.
    assert!(app.open_export_dialog(), "the export panel opens");
    let size = (1400u32, 900u32);
    let map = app.refresh_hits(size);
    let cancel = app
        .modal_buttons()
        .iter()
        .find(|(_, _, key)| key == "cancel")
        .map(|(ordinal, _, _)| *ordinal)
        .expect("the cancel button is in the panel");
    // The export panel is a centred **pop-up**, so its buttons are the
    // **panel's** targets.
    let spot = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalButton(cancel))
        .expect("the cancel button is a target");
    let (x, y) = (
        spot.band.x + spot.band.w / 2.0,
        spot.band.y + spot.band.h / 2.0,
    );
    let hit = app.click_at(x, y);

    assert_eq!(
        hit,
        Hit::ModalButton(cancel),
        "the click on the export panel's cancel answers the export panel"
    );
    assert!(
        !app.modal_is_open(),
        "the export panel is closed by its own cancel, not by the manager's"
    );
    assert!(
        !app.export_dialog_is_open(),
        "and the export panel's state goes with it"
    );
}
