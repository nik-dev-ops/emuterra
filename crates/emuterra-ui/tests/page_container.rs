//! The **page container**'s own rules — `Esc`, the focus and the close.
//!
//! Ten migrations share **one** set of rules, and the rules are decided
//! **once** here — before the first migration — so that the ten pages behave
//! alike.
//!
//! ## What is under test
//!
//! * **`Esc` gives the keyboard back** and does **not** close the page: a
//!   modal's `Esc` cancels, and a page has nothing to cancel;
//! * the **close control** — the `✕` in the page's own header — closes the
//!   page, and the terminal's tab is **untouched**;
//! * a page **never takes the keyboard away**: a key the page's focused
//!   control does not want reaches the terminal behind it;
//! * and the page's **own tab** in the strip **is** the page: closing the tab
//!   closes the page, and the two are the same thing.
//!
//! ## Why every page, and not one
//!
//! Because the rules are the rules **for every page** — the five there are
//! today and the ten the F7b slice migrates. A rule proved for one page is a
//! rule proved for one page, and the ten that come after are built on these
//! five. So every test below walks **all five**.
//!
//! ## What is **not** proved here
//!
//! That the `✕` is **drawn** — the icons are not resolvable in a window-less
//! test, and the mark is the window's own icon. The **picture** in the gallery
//! is where the mark is looked at; this file proves the **target**, and a
//! click on it.

use std::path::PathBuf;
use std::sync::Arc;

use emuterra_ui::app::{Action, Bindings, Focus, TerminalApp};
use emuterra_ui::chrome::{self, ChromeConfig, Hit};

/// The window's size.
const SIZE: (u32, u32) = (1200, 800);

/// The face the chrome's labels are measured with.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The window's configuration.
fn a_config() -> ChromeConfig {
    ChromeConfig::from_settings(&emuterra_session::Settings::default())
}

/// The **escape**, as the window's own key table says it.
fn escape() -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Escape,
        shift: false,
        ctrl: false,
        alt: false,
    }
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

/// The **config** the Diagnostics page reads, and the path it is at.
///
/// The page needs a config to have findings **or** to say the config is
/// clean — and it needs one to open at all, because a page with no config has
/// nothing to show.
fn a_config_file() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("config");
    std::fs::write(&path, "Host web-1\n  HostName 192.0.2.10\n  User tester\n")
        .expect("the config is written");
    (dir, path)
}

/// A window with **one live session**, the schema's own settings and a config
/// the Diagnostics page can read.
///
/// The same shape `tests/help_page.rs` uses: a window whose copy has no
/// session is a different window, and a claim about the *window* would then be
/// measuring a refusal instead of the rule.
fn an_app() -> (TerminalApp, tempfile::TempDir) {
    let settings = emuterra_session::Settings::default();
    let (dir, config) = a_config_file();
    let app = TerminalApp::with_session(
        "page container",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        a_config(),
    )
    .with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: config,
        bookmarks: PathBuf::from("/nonexistent/bookmarks.toml"),
        settings_path: None,
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 5,
        clipboard_clear_s: 5,
        clock: Arc::new(emuterra_ui::host_details_dialog::SystemClock::new()),
    });
    (app, dir)
}

/// One of the **five pages** there are today.
///
/// The table and not five copies of the same test: the rules are the rules
/// for every page, and a table says so in one place.
struct Page {
    /// The page's name — for the messages.
    name: &'static str,
    /// Opens the page.
    open: fn(&mut TerminalApp) -> bool,
    /// Whether the page is showing.
    shown: fn(&TerminalApp) -> bool,
    /// How many `Esc` presses it takes to leave the page's **own** focused
    /// control before the keyboard is the terminal's.
    ///
    /// Zero for the Files page: it never takes the window's keyboard, so there
    /// is nothing to leave.
    escapes: usize,
    /// How many `Esc` presses leave the page's focused control **and leave the
    /// page holding the keyboard**.
    ///
    /// This is the state the keyboard rule is proved in: the page has the
    /// keyboard, its focused control does not want a letter, and the letter
    /// must reach the terminal behind it. The Help page needs one (`Esc` leaves
    /// the search); the others need none.
    settled: usize,
}

/// Opens the **Files page** — the tab is built first, and then the page is
/// shown.
///
/// The Files page's door is [`TerminalApp::open_files_tab`], and it is **not**
/// a toggle: it builds the tab the page draws and shows it.
fn open_files(app: &mut TerminalApp) -> bool {
    app.open_files_tab();
    app.files_page_is_shown()
}

/// The **five pages**, in the strip's order.
fn the_pages() -> Vec<Page> {
    vec![
        Page {
            name: "Settings",
            open: TerminalApp::show_settings_page,
            shown: TerminalApp::settings_page_is_shown,
            escapes: 1,
            settled: 0,
        },
        Page {
            name: "Files",
            open: open_files,
            shown: TerminalApp::files_page_is_shown,
            escapes: 0,
            settled: 0,
        },
        Page {
            name: "Help",
            open: TerminalApp::show_help_page,
            shown: TerminalApp::help_page_is_shown,
            // The search has the caret when the page opens, and `Esc` leaves it.
            escapes: 2,
            settled: 1,
        },
        Page {
            name: "Diagnostics",
            open: TerminalApp::open_diagnostics_page,
            shown: TerminalApp::diagnostics_page_is_shown,
            escapes: 1,
            settled: 0,
        },
        Page {
            name: "Commands",
            open: TerminalApp::open_commands_page,
            shown: TerminalApp::commands_page_is_shown,
            escapes: 1,
            settled: 0,
        },
    ]
}

/// The pages with a cross of their own in the header: all but Settings, whose
/// foot has *Cancel* and whose tab has the cross.
fn the_pages_with_a_close_control() -> Vec<Page> {
    the_pages()
        .into_iter()
        .filter(|page| page.name != "Settings")
        .collect()
}

/// The Settings page draws no second cross beside its tab's.
#[test]
fn the_settings_page_has_no_close_control_of_its_own() {
    let (mut app, _dir) = an_app();
    assert!(app.show_settings_page(), "the page opened");
    app.refresh_hits(SIZE);
    assert!(app.hit_map().page_close.is_none());
}

/// **`Esc` gives the keyboard back — and the page stays open.**
///
/// A modal's `Esc` cancels; a page has nothing to cancel. So `Esc` leaves the
/// page's focused control, then the **terminal**, and the page is **still
/// showing** — it is a tab, and the tab behind it is still running.
#[test]
fn esc_gives_the_keyboard_back_and_the_page_stays_open() {
    for page in the_pages() {
        let (mut app, _dir) = an_app();
        assert!(
            (page.open)(&mut app),
            "{}: the page did not open",
            page.name
        );
        assert!((page.shown)(&app), "{}: the page is showing", page.name);

        // The page's **own** focused control comes first: the search's caret,
        // the row being edited.
        for press in 0..page.escapes {
            app.press(escape());
            assert!(
                (page.shown)(&app),
                "{}: the page is still showing after Esc #{}",
                page.name,
                press + 1
            );
        }

        // And the last step: the keyboard is the terminal's.
        app.press(escape());
        assert_eq!(
            app.focus(),
            Focus::Terminal,
            "{}: the keyboard is the terminal's",
            page.name
        );
        assert!(
            (page.shown)(&app),
            "{}: and the page is STILL showing — `Esc` does not close it",
            page.name
        );
    }
}

/// **The close control closes the page — and nothing else.**
///
/// The `✕` in the page's own header is the page's own way out, and the same
/// one the window's tab carries. The terminal's tab is **untouched**: a page
/// owns no session, so there is no session to close.
#[test]
fn the_close_control_closes_the_page_and_nothing_else() {
    for page in the_pages_with_a_close_control() {
        let (mut app, _dir) = an_app();
        assert!(
            (page.open)(&mut app),
            "{}: the page did not open",
            page.name
        );
        let panes = app.pane_count();
        let tabs = app.tab_count();

        // The **target**: the `✕` is in the window's own hit map, so a click
        // on it reaches the control and not the shell behind it.
        app.refresh_hits(SIZE);
        let spot = app.hit_map().page_close.unwrap_or_else(|| {
            panic!(
                "{}: the page's close control is a target of its own",
                page.name
            )
        });
        assert_eq!(spot.hit, Hit::PageClose, "{}: it is the close", page.name);
        assert!(!spot.band.is_empty(), "{}: it has a place", page.name);

        // The **click**: the person's own way out.
        let at = (
            spot.band.x + spot.band.w / 2.0,
            spot.band.y + spot.band.h / 2.0,
        );
        assert_eq!(
            app.click_at(at.0, at.1),
            Hit::PageClose,
            "{}: the click landed on the cross",
            page.name
        );
        assert!(!(page.shown)(&app), "{}: the page is closed", page.name);
        assert_eq!(
            app.pane_count(),
            panes,
            "{}: the terminal's pane is untouched",
            page.name
        );
        assert_eq!(
            app.tab_count(),
            tabs - 1,
            "{}: and only the page's own tab is gone",
            page.name
        );
    }
}

/// **The close control is in the page's own header.**
///
/// The `✕` belongs to the page and not to the window: it is **inside** the
/// page's area, and it is the **page's** control — the one the hit map names
/// when the page is showing.
#[test]
fn the_close_control_is_in_the_pages_own_area() {
    let layout = chrome::layout(SIZE, &a_config());
    for page in the_pages_with_a_close_control() {
        let (mut app, _dir) = an_app();
        assert!(
            (page.open)(&mut app),
            "{}: the page did not open",
            page.name
        );
        app.refresh_hits(SIZE);
        let spot = app.hit_map().page_close.unwrap_or_else(|| {
            panic!(
                "{}: the page's close control is a target of its own",
                page.name
            )
        });
        let centre = (
            spot.band.x + spot.band.w / 2.0,
            spot.band.y + spot.band.h / 2.0,
        );
        assert!(
            layout.terminal.contains(centre),
            "{}: the cross is inside the page's own area",
            page.name
        );
    }
}

/// **A page never takes the keyboard away.**
///
/// A page is not a keyboard trap, and the terminal behind it is still
/// running.
///
/// And the page **has** the keyboard while the letter is typed: the letter is
/// typed after the page's own focused control has been left, and not after
/// the keyboard has gone back to the terminal. A test that typed the letter
/// after the keyboard was gone would pass for the wrong reason — and it did,
/// until the mutation caught it.
#[test]
fn a_page_never_takes_the_keyboard_away() {
    for page in the_pages() {
        let (mut app, _dir) = an_app();
        assert!(
            (page.open)(&mut app),
            "{}: the page did not open",
            page.name
        );

        // The page's own focused control comes first: the Help page's search
        // has the caret when the page opens, and a letter is **its**.
        for _ in 0..page.settled {
            app.press(escape());
        }

        // And now a letter is nobody's: it reaches the shell.
        assert!(
            matches!(app.press(typed('l')), Some(Action::Write(_))),
            "{}: the letter reached the shell behind the page",
            page.name
        );
    }
}

/// **The page's own tab in the strip is the page.**
///
/// Closing the tab closes the page, and the two are the same thing — the
/// page's `✕` and the tab's own cross are one door.
#[test]
fn the_pages_own_tab_in_the_strip_is_the_page() {
    for page in the_pages() {
        let (mut app, _dir) = an_app();
        assert!(
            (page.open)(&mut app),
            "{}: the page did not open",
            page.name
        );
        let panes = app.pane_count();

        // The page's tab is **after** the session tabs (the strip's order), and
        // only one page is open — so it is the last one.
        let page_tab = app.tab_count() - 1;
        app.refresh_hits(SIZE);
        let cross = app
            .hit_map()
            .tab_closes
            .iter()
            .find(|spot| spot.hit == Hit::TabClose(page_tab))
            .cloned()
            .expect("the page's tab carries a cross of its own");
        let at = (
            cross.band.x + cross.band.w / 2.0,
            cross.band.y + cross.band.h / 2.0,
        );
        assert_eq!(
            app.click_at(at.0, at.1),
            Hit::TabClose(page_tab),
            "{}: the click landed on the tab's cross",
            page.name
        );
        assert!(
            !(page.shown)(&app),
            "{}: closing the tab closed the page",
            page.name
        );
        assert_eq!(
            app.pane_count(),
            panes,
            "{}: and the terminal's pane is untouched",
            page.name
        );
    }
}
