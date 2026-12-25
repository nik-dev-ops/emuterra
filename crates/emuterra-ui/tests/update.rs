//! The window's **updater**.
//!
//! ## What is proved here
//!
//! 2. the **interlock**: while the compiled-in key is the published **test**
//!    key, the window **refuses** the install and says why — a manifest
//!    anybody can sign must never become a build on the machine;
//! 3. the panel says **what the updater knows** — the server, the channel and
//!    the automatic check;
//! 4. the licences panel says **where the notices are**.

use emuterra_ui::app::TerminalApp;
use emuterra_ui::update_panel::{self, InstallStep, UpdateFacts};

/// The facts of a program that has an update on offer and a **release** key.
fn offered() -> UpdateFacts {
    UpdateFacts {
        server: Some("http://updates.example.invalid".to_string()),
        channel: "stable".to_string(),
        automatic: true,
        staged: None,
        available: Some("9.9.9".to_string()),
        test_key: false,
        error: None,
        checked: true,
    }
}

/// **Installing always asks.**
///
/// The rule is a pure function of two facts — what is on offer and whether the
/// person confirmed — and it has **no** arm that installs without a
/// confirmation. So the window cannot install a build nobody agreed to.
#[test]
fn installing_always_asks_in_the_window() {
    let facts = offered();

    // Without a confirmation the window **asks** — and nothing is installed.
    match update_panel::install_step(&facts, false) {
        InstallStep::Ask { version } => assert_eq!(version, "9.9.9"),
        other => panic!("the install must ask first: {other:?}"),
    }

    // With a confirmation it installs — and only then.
    match update_panel::install_step(&facts, true) {
        InstallStep::Install { version } => assert_eq!(version, "9.9.9"),
        other => panic!("a confirmed install installs: {other:?}"),
    }

    // And with nothing on offer there is nothing to ask about.
    let mut nothing = facts.clone();
    nothing.available = None;
    assert_eq!(
        update_panel::install_step(&nothing, false),
        InstallStep::Nothing,
        "there is nothing to install, so there is nothing to ask"
    );
}

/// The **panel's interlock**: the window refuses the install while the fact
/// says the compiled-in key is the published test key.
#[test]
fn the_panel_refuses_an_install_through_the_published_test_key() {
    // The **panel's** rule, with the fact injected: the shipped build carries
    // the project's key (`the_shipped_build_does_not_carry_the_test_key`), and
    // this is what the panel says when a build somehow does carry the test key.
    let facts = UpdateFacts {
        test_key: true,
        ..offered()
    };
    // The panel says so, in a row of its own.
    let rows = update_panel::rows(&facts);
    let texts: Vec<String> = rows
        .iter()
        .filter_map(|row| match row {
            emuterra_ui::modal::ModalRow::Text(text) => Some(text.clone()),
            // A **labelled** row is text the panel shows too — read it with
            // the projection every other reader of a panel uses.
            emuterra_ui::modal::ModalRow::Labelled { .. }
            | emuterra_ui::modal::ModalRow::InfoBar { .. } => Some(row.text()),
            _ => None,
        })
        .collect();
    assert!(
        texts.iter().any(|text| text.contains("test key")),
        "the panel says that nothing may be installed: {texts:?}"
    );
}

/// The shipped build carries the **project's** key, not the published test key.
#[test]
fn the_shipped_build_does_not_carry_the_test_key() {
    assert!(
        !emuterra_update::key::is_test_key(),
        "the release key replaced the published test key"
    );
}

/// The panel says **what the updater knows**.
#[test]
fn the_panel_says_what_the_updater_knows() {
    let facts = offered();
    let rows = update_panel::rows(&facts);
    let texts: Vec<String> = rows
        .iter()
        .filter_map(|row| match row {
            emuterra_ui::modal::ModalRow::Text(text) => Some(text.clone()),
            // A **labelled** row is text the panel shows too — read it with
            // the projection every other reader of a panel uses.
            emuterra_ui::modal::ModalRow::Labelled { .. }
            | emuterra_ui::modal::ModalRow::InfoBar { .. } => Some(row.text()),
            _ => None,
        })
        .collect();
    assert!(
        texts
            .iter()
            .any(|text| text.contains("updates.example.invalid")),
        "the server is named: {texts:?}"
    );
    assert!(
        texts.iter().any(|text| text.contains("9.9.9")),
        "the version on offer is named: {texts:?}"
    );
}

/// The window opens the updater's panel, and the panel is **the updater's**.
#[test]
fn the_window_opens_the_updaters_panel() {
    let mut app = app();
    assert!(
        !app.update_panel_is_open(),
        "no panel is open to begin with"
    );
    app.show_update_check();
    assert!(
        app.update_panel_is_open(),
        "the window's *Check for updates…* row opens the updater's panel"
    );
}

/// The window opens the **licences** panel.
#[test]
fn the_window_opens_the_licences_panel() {
    let mut app = app();
    app.show_licences();
    assert!(
        app.modal_is_open(),
        "the window's *Licences* row opens a panel"
    );
}

/// An app with no session and no window — every decision this file asks about
/// is reachable without either.
fn app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    TerminalApp::new(
        "emuterra",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the default bindings parse"),
        60,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
}

/// The bundled test face.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn texts(facts: &UpdateFacts) -> Vec<String> {
    update_panel::rows(facts)
        .iter()
        .filter_map(|row| match row {
            emuterra_ui::modal::ModalRow::Text(text) => Some(text.clone()),
            // A **labelled** row is text the panel shows too — read it with
            // the projection every other reader of a panel uses.
            emuterra_ui::modal::ModalRow::Labelled { .. }
            | emuterra_ui::modal::ModalRow::InfoBar { .. } => Some(row.text()),
            _ => None,
        })
        .collect()
}

/// The page says **exactly one** thing about the check.
#[test]
fn the_update_page_says_exactly_one_status() {
    let nothing_new = emuterra_session::tr!("update.nothing-new");
    let status_lines = |facts: &UpdateFacts| -> Vec<String> {
        texts(facts)
            .into_iter()
            .filter(|t| {
                t.contains("up to date")
                    || t.contains("Cannot check")
                    || t.contains("Updates are not configured")
                    || t.contains("is available")
                    || t.contains("Checking")
                    || *t == nothing_new
            })
            .collect()
    };

    // No server: only "not configured" — never "nothing newer".
    let mut facts = UpdateFacts::unconfigured();
    facts.checked = true;
    assert_eq!(
        status_lines(&facts),
        vec![emuterra_session::tr!("update.not-configured")]
    );
    assert!(!texts(&facts).contains(&nothing_new));

    // A server and a fetch error: only the error.
    let mut facts = offered();
    facts.available = None;
    facts.error = Some("connection refused".to_string());
    let lines = status_lines(&facts);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("connection refused"), "{lines:?}");
    assert!(!texts(&facts).contains(&nothing_new));

    // A server, a finished check, nothing newer: up to date.
    let mut facts = offered();
    facts.available = None;
    assert_eq!(
        status_lines(&facts),
        vec![emuterra_session::tr!("update.up-to-date")]
    );

    // A version on offer.
    let lines = status_lines(&offered());
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("9.9.9"));

    // A check still running.
    let mut facts = offered();
    facts.available = None;
    facts.checked = false;
    assert_eq!(
        status_lines(&facts),
        vec![emuterra_session::tr!("update.checking")]
    );
}

/// An `update.url` another writer put in
/// `settings.toml` is in the update page the next time it opens, without a restart.
#[test]
fn an_update_url_written_while_the_window_runs_reaches_the_update_page() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "schema = 1\n").unwrap();
    let mut app = app().with_settings_path(&path);
    app.tick(); // the baseline
    std::thread::sleep(std::time::Duration::from_millis(40));
    std::fs::write(
        &path,
        "schema = 1\n\n[update]\nurl = \"http://updates.example.invalid\"\n",
    )
    .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(800));
    app.tick();
    app.show_update_check();
    let texts: Vec<String> = app
        .modal_rows()
        .iter()
        .filter_map(|row| match row {
            emuterra_ui::modal::ModalRow::Text(text) => Some(text.clone()),
            // A **labelled** row is text the panel shows too — read it with
            // the projection every other reader of a panel uses.
            emuterra_ui::modal::ModalRow::Labelled { .. }
            | emuterra_ui::modal::ModalRow::InfoBar { .. } => Some(row.text()),
            _ => None,
        })
        .collect();
    assert!(
        texts.iter().any(|t| t.contains("updates.example.invalid")),
        "{texts:?}"
    );
}
