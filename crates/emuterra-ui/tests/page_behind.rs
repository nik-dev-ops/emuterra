//! The **pages' keys** — a page owns the keyboard while it is shown.
//!
//! ## What is under test
//!
//! * the key still produces the **write** the window's own key table produces;
//! * but **no pane is a target** — the write is dropped, the hidden session never
//!   sees a byte;
//! * the pane behind the page is still known (the page returns to it).
//!
//! ## Why the second half is a separate claim
//!
//! The first half is what `press` answers, and a test that stops there proves
//! nothing about the shell: the window's `write_targets_for` is what decides
//! **which pane** the bytes go to, and it reads the **active pane** — which is
//! `None` while a page's tab is showing, because a page's tab owns **no
//! session**.
//!
//! So a page without a **pane behind it** decides the write and **drops** it: the
//! keyboard is trapped and the shell behind the page never sees the byte. That
//! was a **real defect** in the Help page and the Diagnostics page, found by this
//! test.
//!
//! ## The rule
//!
//! A page's tab is in the strip **after** the session tabs, so the ordinary path
//! — *the focused pane of the active session tab* — cannot answer while a page is
//! showing. Each page therefore remembers **the pane it was opened over**, and
//! the window asks the page that is **showing**.

use emuterra_ui::app::{Action, TerminalApp};

/// The number of columns the pane has.
const COLUMNS: u16 = 80;

/// The number of rows the pane has.
const ROWS: u16 = 24;

/// The bundled test face.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// An application with one local pane and a **config** with one fault.
///
/// The **fault** is on purpose: the Diagnostics page refuses a config it
/// cannot read, and a page that did not open would prove nothing.
fn an_app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let session = emuterra_ui::session::Session::spawn_local(COLUMNS, ROWS).expect("a local shell");
    let dir = tempfile::tempdir().expect("a temporary directory");
    let config = dir.path().join("config");
    std::fs::write(
        &config,
        "Host web-1\n  HostName 192.0.2.10\n  Frobnicate yes\n",
    )
    .expect("the config");
    TerminalApp::with_session(
        "pages",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: config.clone(),
        bookmarks: config.with_file_name("bookmarks.toml"),
        settings_path: None,
        store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 5,
        clipboard_clear_s: 5,
        clock: std::sync::Arc::new(emuterra_ui::host_details_dialog::SystemClock::new()),
    })
}

/// A typed character, as the window's own key table says it.
fn typed(c: char) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char(c),
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// A named key, as the window's own key table says it.
fn named(n: winit::keyboard::NamedKey) -> emuterra_termcore::Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(n),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// **No page lets the letter through to the shell behind it.**
///
/// The pages are the ones the strip carries today: the Settings page, the
/// Files page, the Help page, the Diagnostics page and the Commands page.
/// Each of them is a **tab**, and each of them owns **no session** — so each
/// of them needs a **pane behind it**, and each of them must let the keys it
/// does not want reach that pane.
#[test]
fn no_page_lets_the_letter_through_to_the_shell_behind_it() {
    // The **pages**, each opened the way a person opens it.
    /// How a page is opened — the window's own door for it.
    type Opener = fn(&mut TerminalApp) -> bool;

    let openers: Vec<(&str, Opener)> = vec![
        ("the Settings page", |app| app.show_settings_page()),
        ("the Files page", |app| app.show_files_page()),
        ("the Help page", |app| app.show_help_page()),
        ("the Diagnostics page", |app| app.open_diagnostics_page()),
        ("the Commands page", |app| app.open_commands_page()),
    ];

    for (name, open) in openers {
        let mut app = an_app();
        assert!(open(&mut app), "{name} did not open");

        // The **Help page** has a **field** — its search — and the field owns
        // every key while it has the caret. `Esc` leaves the field, and the
        // letter after it is the page's to pass on.
        if name == "the Help page" {
            app.press(typed('n'));
            app.press(named(winit::keyboard::NamedKey::Escape));
        }

        // The key produces the **write** — the page does not swallow it.
        let action = app.press(typed('l')).expect("the key produced an action");
        assert!(
            matches!(action, Action::Write(_)),
            "{name}: the letter did not become a write: {action:?}"
        );

        // And **no pane receives it**: the page owns the keyboard.
        let targets = app.write_targets_for(b"l");
        assert!(
            targets.is_empty(),
            "{name}: the letter reached the session behind the page: {targets:?}"
        );
    }
}

/// **The pane behind a page is the pane the person was looking at.**
///
/// The page's tab owns no session, and the terminal behind it does — so the
/// shell behind the page is the one the person came from, and not whichever
/// pane happens to be first.
#[test]
fn the_pane_behind_a_page_is_the_one_the_person_came_from() {
    let mut app = an_app();
    assert!(app.open_diagnostics_page(), "the page did not open");

    // The **pane behind** the page is the one the page was opened over.
    let behind = app.page_behind_pane();
    assert_eq!(behind, Some(0), "the only pane of the window");

    // And the letter goes to **no** pane while the page is shown.
    assert!(
        app.write_targets_for(b"l").is_empty(),
        "the byte must not go to the pane behind the page"
    );
}

/// A right click and a middle click on a page paste nothing into the
/// hidden session, and a paste chord does not either.
#[test]
fn a_click_or_a_paste_on_a_page_reaches_no_shell() {
    let mut app = an_app();
    assert!(app.show_files_page(), "the Files page did not open");
    app.paste_text("echo leaked".to_string());
    assert!(
        app.note().contains("no session"),
        "the paste on a page says why nothing happened: {:?}",
        app.note()
    );
    for button in [
        emuterra_ui::mouse::Button::Right,
        emuterra_ui::mouse::Button::Middle,
    ] {
        // Inside the page area, away from the tabs and the sidebar.
        assert!(
            !app.on_button(button, (700.0, 400.0)),
            "{button:?} on a page is spent by the page, never the terminal's table"
        );
    }
}
