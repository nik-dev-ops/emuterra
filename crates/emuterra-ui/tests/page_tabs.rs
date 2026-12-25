//! The **pages' tabs** in the strip — their titles and their places.
//!
//! ## What is under test
//!
//! The strip's **order** and the pages' **indices** are the same thing, and
//! the test says so:
//!
//! * every page's tab carries **its own** title — the title at a page's index
//!   is that page's title, and not another page's;
//! * and the page that is **showing** is the one the strip marks **active**.
//!
//! ## Why the test exists
//!
//! The Help page's title was pushed where the **Files** page's tab is, so the
//! strip drew *Help* over the Files page and clicking it opened the Files
//! page. The **titles** and the **indices** were two lists that had to agree,
//! and nothing said they did.
//!
//! A page's tab is a **place**, and a title is a **name**: the name has to be
//! on the place it names.

use emuterra_ui::app::TerminalApp;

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

/// An application with one local pane and a **config** the Diagnostics page
/// can read.
fn an_app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let session = emuterra_ui::session::Session::spawn_local(COLUMNS, ROWS).expect("a local shell");
    let dir = tempfile::tempdir().expect("a temporary directory");
    let config = dir.path().join("config");
    std::fs::write(&config, "Host web-1\n  HostName 192.0.2.10\n").expect("the config");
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

/// **Every page's tab carries its own title**, and the pages are in the order
/// their indices say.
#[test]
fn every_pages_tab_carries_its_own_title() {
    let mut app = an_app();
    app.show_settings_page();
    app.show_files_page();
    app.show_help_page();
    app.open_diagnostics_page();
    app.open_commands_page();

    let titles = app.tab_titles();
    let pages = [
        (app.settings_tab_index(), "settings-page.tab-title"),
        (app.files_tab_index(), "transfer-queue.files"),
        (app.help_tab_index(), "help-page.tab-title"),
        (app.diagnostics_tab_index(), "diagnostics-page.tab-title"),
        (app.commands_tab_index(), "commands-page.tab-title"),
    ];
    for (index, key) in pages {
        let index = index.unwrap_or_else(|| panic!("the page {key} is open"));
        assert!(
            index < titles.len(),
            "the page's index {index} is past the strip's {len} tabs",
            len = titles.len()
        );
        assert_eq!(
            titles[index].title,
            emuterra_session::tr!(key),
            "the title at the page's own index {index} is the page's title"
        );
    }
}

/// **The page that is showing is the one the strip marks active.**
#[test]
fn the_page_that_is_showing_is_the_one_marked_active() {
    let mut app = an_app();
    app.show_settings_page();
    app.show_files_page();
    app.show_help_page();
    app.open_diagnostics_page();
    app.open_commands_page();

    // The **Commands page** is the last one opened, and it is the one showing.
    let index = app.commands_tab_index().expect("the page is open");
    assert!(app.commands_page_is_shown(), "the page is showing");
    let titles = app.tab_titles();
    assert!(
        titles[index].active,
        "the page's own tab is the one the strip marks active"
    );
    let others = titles
        .iter()
        .enumerate()
        .filter(|(other, tab)| *other != index && tab.active)
        .count();
    assert_eq!(others, 0, "and no other tab is marked active");
}
