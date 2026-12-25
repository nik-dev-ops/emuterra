//! `terminal.syntax`, the per-bookmark override and the right-click submenu.
//!
//! ## What is proved here
//!
//! Four claims, each about a **person** rather than about a function:
//!
//! 1. the window's definition comes from **the setting**, and the setting's
//!    names are the ones the submenu offers;
//! 2. a **bookmark's** own `syntax` is the definition for the session it
//!    opens, and a session with no bookmark follows the global one;
//! 3. the **right-click submenu** offers the six names, ticks the one in
//!    force, and a choice changes **that pane only** and is never written down;
//! 4. the **Settings page** changes the definition **without a restart**,
//!    the way a theme change repaints without one.
//!
//! ## Why the last one is a claim about the *window* and not about the schema
//!
//! Because the schema validating a value is not the same as the window using
//! it. A window that stores the new name and keeps the old word lists passes
//! a test about the name — and a person sees a setting that says `cisco` and a
//! terminal that is still colouring the standard keywords.

use std::collections::BTreeMap;

use emuterra_termcore::KeyCode;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{ChromeConfig, RowKind, TreeRow};

const SIZE: (u32, u32) = (800, 600);

/// How long a test waits for something another thread does (a shell starting, a session
/// opening). A **condition** wait, so a quick machine never waits it out; the bound is
/// generous because a loaded one (a full test run beside other builds) can take tens of
/// seconds to start a console host, and a bound that is the typical time is a flake.
const EVENT_DEADLINE: std::time::Duration = std::time::Duration::from_secs(120);

/// The bundled test face.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// An application with **one** local pane and the given tree.
fn an_app(tree: Vec<TreeRow>) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let session = emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell");
    TerminalApp::with_session(
        "syntax",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    )
    .with_tree(tree, "syntax".to_string())
}

/// A tree with one session row called `web-1` — an **example** name, and the
/// rule that no real host name is committed.
fn a_tree() -> Vec<TreeRow> {
    vec![TreeRow {
        depth: 0,
        label: "web-1".into(),
        kind: RowKind::Session,
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    }]
}

/// The point that clicks the row called `label`.
fn row_point(app: &TerminalApp, label: &str) -> (f32, f32) {
    let i = app
        .tree()
        .iter()
        .position(|r| r.label == label)
        .unwrap_or_else(|| panic!("no row called {label:?}"));
    let map = app.hit_map();
    let row = map
        .tree_rows
        .iter()
        .find(|spot| matches!(spot.hit, emuterra_ui::chrome::Hit::TreeRow(index) if index == i))
        .unwrap_or_else(|| panic!("row {label:?} is not visible: {:?}", map.tree_rows));
    (row.band.x + 40.0, row.band.y + row.band.h * 0.5)
}

/// A directory that has **no** user definitions in it.
///
/// The window's syntax directory is beside the settings file, and a test that
/// used the machine's own would read whatever the person running it has —
/// which is a test that fails on one machine and passes on another.
///
/// The directory is **this process's own**, held in a [`OnceLock`] so it lives
/// as long as the tests do and goes with them. A **fixed** path would be a
/// **shared** one: a `custom-1.msyn` left behind by an earlier run — or
/// written by a test running beside this one — would make a test that expects
/// an empty directory see a definition that is not there.
fn syntax_dir() -> std::path::PathBuf {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().expect("a temp dir"))
        .path()
        .to_path_buf()
}

/// A bare key, with no modifier.
fn key(code: KeyCode) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

// ---------------------------------------------------------------------------
// 1. The setting names the definition
// ---------------------------------------------------------------------------

/// **The setting is what the window uses**, and the six names are the ones the
/// schema accepts.
#[test]
fn the_definition_comes_from_the_setting() {
    let mut settings = emuterra_session::Settings::default();
    assert_eq!(
        settings.str_or_default("terminal.syntax"),
        "standard",
        "the default is the Standard keywords"
    );
    let (def, note) = emuterra_ui::syntax::from_settings(&settings, &syntax_dir());
    assert_eq!(def.name(), "standard");
    assert!(note.is_none(), "{note:?}");
    assert!(
        def.highlighter().is_some(),
        "the default is a real definition"
    );

    settings
        .set("terminal.syntax", "cisco")
        .expect("`cisco` is one of the names");
    let (def, note) = emuterra_ui::syntax::from_settings(&settings, &syntax_dir());
    assert_eq!(def.name(), "cisco");
    assert!(note.is_none(), "{note:?}");

    settings
        .set("terminal.syntax", "none")
        .expect("`none` is one of the names");
    let (def, _) = emuterra_ui::syntax::from_settings(&settings, &syntax_dir());
    assert_eq!(def.name(), "none");
    assert!(
        def.highlighter().is_none(),
        "`none` means no highlighting, not a definition with no entries"
    );
}

/// **The submenu offers exactly the names the setting accepts.**
///
/// The two lists live in two crates — the schema's in `emuterra-session`, the
/// submenu's in `emuterra-ui` — and this is what keeps them the same list.
#[test]
fn the_submenu_offers_the_names_the_setting_accepts() {
    let allowed = emuterra_session::defaults::SYNTAX_NAMES;
    let offered: Vec<&str> = emuterra_ui::context_menu::built_in_items()
        .iter()
        .map(|i| i.name)
        .collect();
    // The schema's list is **longer**: the eight `custom-…` names are in it,
    // and they are **files** — a file that is not there is not a row.
    let expected: Vec<&str> = allowed
        .iter()
        .filter(|n| !n.starts_with("custom-"))
        .copied()
        .collect();
    assert_eq!(
        offered, expected,
        "the submenu and the schema list different names"
    );
}

// ---------------------------------------------------------------------------
// 2. The bookmark's own definition
// ---------------------------------------------------------------------------

/// **A bookmark's `syntax` is the definition for the session it opens.**
#[test]
fn a_bookmarks_own_syntax_is_the_definition_for_the_session_it_opens() {
    let mut app = an_app(a_tree())
        .on_open_session(|_, _bridge| {
            emuterra_ui::session::Session::spawn_local(80, 24).map_err(|e| e.to_string())
        })
        .with_bookmark_syntax(BTreeMap::from([("web-1".to_string(), "cisco".to_string())]));
    // The global is the standard one, and the pane that opens is the bookmark's.
    let (global, _) =
        emuterra_ui::syntax::from_settings(&emuterra_session::Settings::default(), &syntax_dir());
    app = app.set_syntax(
        global,
        emuterra_ui::syntax::options_from_settings(&emuterra_session::Settings::default()),
    );

    app.refresh_hits(SIZE);
    let (x, y) = row_point(&app, "web-1");
    app.double_click_at(x, y);
    let deadline = std::time::Instant::now() + EVENT_DEADLINE;
    while std::time::Instant::now() < deadline {
        if app.collect_opened() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(app.pane_count(), 2, "the session opened");
    assert_eq!(
        app.pane_syntax_name(1),
        "cisco",
        "the session the bookmark names is drawn with the bookmark's definition"
    );
}

/// **A session with no bookmark follows the global one.**
#[test]
fn a_session_with_no_bookmark_uses_the_global_definition() {
    let settings = emuterra_session::Settings::default();
    let (global, _) = emuterra_ui::syntax::from_settings(&settings, &syntax_dir());
    let mut app = an_app(a_tree())
        .on_open_session(|_, _bridge| {
            emuterra_ui::session::Session::spawn_local(80, 24).map_err(|e| e.to_string())
        })
        .set_syntax(
            global,
            emuterra_ui::syntax::options_from_settings(&settings),
        );

    app.refresh_hits(SIZE);
    let (x, y) = row_point(&app, "web-1");
    app.double_click_at(x, y);
    let deadline = std::time::Instant::now() + EVENT_DEADLINE;
    while std::time::Instant::now() < deadline {
        if app.collect_opened() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(app.pane_count(), 2, "the session opened");
    assert_eq!(
        app.pane_syntax_name(1),
        "standard",
        "no bookmark, so the global definition is in force"
    );
    // And the **first** pane — the local shell — is on the global one too.
    assert_eq!(app.pane_syntax_name(0), "standard");
}

// ---------------------------------------------------------------------------
// 3. The right-click submenu
// ---------------------------------------------------------------------------

/// **The submenu opens with the keyboard, ticks the name in force, and a
/// choice changes the pane.**
#[test]
fn the_submenu_opens_with_the_keyboard_and_ticks_the_name_in_force() {
    let settings = emuterra_session::Settings::default();
    let (global, _) = emuterra_ui::syntax::from_settings(&settings, &syntax_dir());
    let mut app = an_app(a_tree()).set_syntax(
        global,
        emuterra_ui::syntax::options_from_settings(&settings),
    );

    app.open_context_menu((300.0, 200.0));
    // Move the keyboard onto the *Syntax highlighting* row.
    let row = emuterra_ui::app::syntax_row();
    for _ in 0..=row {
        app.menu_key(key(KeyCode::Down));
    }
    app.menu_key(key(KeyCode::Right));
    assert!(
        app.syntax_submenu_is_open(),
        "`Right` on the submenu's row did not open the submenu"
    );
    // The **active** name is the one the pane is using.
    let active = app
        .context
        .as_ref()
        .and_then(|c| c.submenu.as_ref())
        .map(|s| s.active)
        .expect("the submenu is open");
    assert_eq!(
        emuterra_ui::context_menu::built_in_items()[active].name,
        "standard",
        "the submenu ticks the definition the pane is using"
    );
}

/// **A choice changes that pane only.**
#[test]
fn a_choice_in_the_submenu_changes_that_pane_only() {
    let settings = emuterra_session::Settings::default();
    let (global, _) = emuterra_ui::syntax::from_settings(&settings, &syntax_dir());
    let mut app = an_app(a_tree()).set_syntax(
        global,
        emuterra_ui::syntax::options_from_settings(&settings),
    );
    // Two panes, so "that pane only" is a claim about two.
    app.split_pane(emuterra_ui::split::SplitAxis::Vertical);
    assert_eq!(app.pane_count(), 2);

    // A frame first: the window's own size comes from it, and the pane under
    // the pointer is found with it. A menu opened before any frame has been
    // drawn belongs to the **active** pane, because the window does not know
    // where the pointer is.
    app.refresh_hits(SIZE);
    // The menu is opened **over the first pane**, and the point comes from the
    // window's own bands: a menu opened anywhere else would belong to the other
    // pane, and the test would be about the wrong one.
    let (x, y) = {
        let bands = app.pane_bands(SIZE);
        let band = bands
            .iter()
            .find(|(pane, _)| *pane == 0)
            .expect("the first pane has a band")
            .1;
        (band.x + band.w * 0.5, band.y + band.h * 0.5)
    };
    app.open_context_menu((x, y));
    let row = emuterra_ui::app::syntax_row();
    for _ in 0..=row {
        app.menu_key(key(KeyCode::Down));
    }
    app.menu_key(key(KeyCode::Right));
    assert!(app.syntax_submenu_is_open());
    // Move to "cisco" and choose it.
    for _ in 0..2 {
        app.menu_key(key(KeyCode::Down));
    }
    app.menu_key(key(KeyCode::Enter));

    assert!(
        !app.syntax_submenu_is_open(),
        "the submenu is still open after the choice"
    );
    assert_eq!(
        app.pane_syntax_name(0),
        "cisco",
        "the pane the menu was opened on uses the chosen definition"
    );
    assert_eq!(
        app.pane_syntax_name(1),
        "standard",
        "the other pane is untouched: the choice is for one pane"
    );
}

/// **The choice is not persisted.**
#[test]
fn the_choice_in_the_submenu_is_not_written_down() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let file = dir.path().join("settings.toml");
    let settings = emuterra_session::Settings::default();
    let (global, _) = emuterra_ui::syntax::from_settings(&settings, &syntax_dir());
    let mut app = an_app(a_tree())
        .with_settings_path(file.clone())
        .with_settings(&settings)
        .set_syntax(
            global,
            emuterra_ui::syntax::options_from_settings(&settings),
        );
    let before = std::fs::read_to_string(&file).unwrap_or_default();

    app.open_context_menu((300.0, 200.0));
    let row = emuterra_ui::app::syntax_row();
    for _ in 0..=row {
        app.menu_key(key(KeyCode::Down));
    }
    app.menu_key(key(KeyCode::Right));
    app.menu_key(key(KeyCode::Down));
    app.menu_key(key(KeyCode::Enter));
    assert_eq!(app.pane_syntax_name(0), "unix-shell");

    let after = std::fs::read_to_string(&file).unwrap_or_default();
    assert_eq!(
        before, after,
        "the submenu's choice was written to the settings file: it is a pane's own \
         definition and not a setting"
    );
}

/// **`Esc` leaves the submenu, and the menu is still there.**
#[test]
fn esc_leaves_the_submenu_and_leaves_the_menu_open() {
    let settings = emuterra_session::Settings::default();
    let (global, _) = emuterra_ui::syntax::from_settings(&settings, &syntax_dir());
    let mut app = an_app(a_tree()).set_syntax(
        global,
        emuterra_ui::syntax::options_from_settings(&settings),
    );
    app.open_context_menu((300.0, 200.0));
    let row = emuterra_ui::app::syntax_row();
    for _ in 0..=row {
        app.menu_key(key(KeyCode::Down));
    }
    app.menu_key(key(KeyCode::Right));
    assert!(app.syntax_submenu_is_open());
    app.menu_key(key(KeyCode::Escape));
    assert!(
        !app.syntax_submenu_is_open(),
        "`Esc` did not close the submenu"
    );
    assert!(
        app.context.is_some(),
        "`Esc` closed the whole menu: it is one level up, not out"
    );
}

/// **The submenu's rows are clickable**, and the click chooses.
#[test]
fn a_click_on_a_name_in_the_submenu_chooses_it() {
    let settings = emuterra_session::Settings::default();
    let (global, _) = emuterra_ui::syntax::from_settings(&settings, &syntax_dir());
    let mut app = an_app(a_tree()).set_syntax(
        global,
        emuterra_ui::syntax::options_from_settings(&settings),
    );
    app.open_context_menu((300.0, 200.0));
    let row = emuterra_ui::app::syntax_row();
    for _ in 0..=row {
        app.menu_key(key(KeyCode::Down));
    }
    app.menu_key(key(KeyCode::Right));
    // A frame, so the submenu's rows are in the hit map.
    app.refresh_hits(SIZE);
    let map = app.hit_map();
    let spot = map
        .context_rows
        .iter()
        .find(|s| s.hit == emuterra_ui::chrome::Hit::ContextSubItem(0))
        .copied()
        .expect("the submenu's first row is a target");
    let at = (
        spot.band.x + spot.band.w / 2.0,
        spot.band.y + spot.band.h / 2.0,
    );
    assert!(app.menu_click(at), "the click was not taken by the menu");
    assert_eq!(
        app.pane_syntax_name(0),
        "none",
        "the first row of the submenu is `none`"
    );
}

// ---------------------------------------------------------------------------
// 4. The Settings page
// ---------------------------------------------------------------------------

/// **The Settings page changes the definition without a restart.**
///
/// The claim is about the **window**, not about the file: the file is written
/// by `Settings::update` through the window's `apply_setting` door
/// (`crates/emuterra-ui/src/app.rs`), and the page's own batch writer is proved
/// in `tests/settings_page.rs`; what is proved here is that the window *uses*
/// the new one. It was the retired panel's test: the surface is the page, and
/// the claim is unchanged.
#[test]
fn the_settings_page_changes_the_definition_without_a_restart() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let file = dir.path().join("settings.toml");
    let settings = emuterra_session::Settings::default();
    let (global, _) = emuterra_ui::syntax::from_settings(&settings, &syntax_dir());
    let mut app = an_app(a_tree())
        .with_settings_path(file.clone())
        .with_settings(&settings)
        .set_syntax(
            global,
            emuterra_ui::syntax::options_from_settings(&settings),
        );
    assert_eq!(app.pane_syntax_name(0), "standard");

    // The page's path, through the window: the value is applied by
    // `apply_setting` — `Settings::update`, the CLI's own locked read-set-write —
    // and the window rebuilds its definition from the image it now holds.
    assert!(
        app.apply_setting("terminal.syntax", "cisco"),
        "the window refused a legal value: {}",
        app.note()
    );

    assert_eq!(
        app.pane_syntax_name(0),
        "cisco",
        "the window did not pick the new definition up"
    );
    assert!(app.has_syntax(), "and the window is highlighting with it");
    let on_disk = std::fs::read_to_string(&file).expect("the file was written");
    assert!(on_disk.contains("cisco"), "and the file says so: {on_disk}");
}

/// A definition that cannot be used is reported **on the status strip**.
///
/// The guide says the strip says what is wrong with a definition, and a
/// sentence printed to stderr is not the strip — and a fault that is not
/// where the person is looking is a fault nobody is told about.
#[test]
fn a_definition_that_cannot_be_used_is_reported_on_the_status_strip() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let file = dir.path().join("settings.toml");
    let syntax = emuterra_session::paths::syntax_dir_beside(&file);
    std::fs::create_dir_all(&syntax).expect("the syntax directory");
    std::fs::write(
        syntax.join("custom-1.msyn"),
        "Name=Broken\nUseRegex=maybe\n",
    )
    .expect("the file is written");

    let settings = emuterra_session::Settings::default();
    let mut app = an_app(a_tree())
        .with_settings_path(file.clone())
        .with_settings(&settings);
    assert!(
        app.apply_setting("terminal.syntax", "custom-1"),
        "the window refused a legal name: {}",
        app.note()
    );
    assert!(
        app.note().contains("custom-1") && app.note().contains("UseRegex"),
        "the strip does not say what is wrong with the definition: {}",
        app.note()
    );
}

/// The **opening note** puts the fault first, and joins the parts with a
/// separator — and never ends in one.
///
/// The order is a rule and not a taste: a **fault** is the one thing a
/// person has to act on, and the font fallbacks are there for ever.
///
/// There is more than one fault now — a syntax definition that cannot be
/// compiled and a shell this machine does not have — and the note takes the
/// whole list, so nobody has to pick a winner and drop the other.
#[test]
fn the_opening_note_puts_the_fault_first_and_joins_the_parts() {
    assert_eq!(
        emuterra_ui::app::opening_note(&["the definition is broken"], None, None, &[]),
        "the definition is broken"
    );
    assert_eq!(
        emuterra_ui::app::opening_note(&[], None, None, &["a fallback".to_string()]),
        "a fallback"
    );
    assert_eq!(
        emuterra_ui::app::opening_note(
            &["the definition is broken", "the shell is not a program"],
            Some("an offer"),
            None,
            &["a fallback".to_string()],
        ),
        "the definition is broken · the shell is not a program · an offer · a fallback",
        "the faults are first, the fallbacks last"
    );
    // The **first-run steps** sit between the offer and the fallbacks — the
    // strip is where a person learns there is something to go and do, because
    // the window opens on the local shell and the steps are on the Home tab.
    assert_eq!(
        emuterra_ui::app::opening_note(&[], None, Some("the steps are waiting"), &[]),
        "the steps are waiting",
        "the steps are said on their own"
    );
    assert_eq!(
        emuterra_ui::app::opening_note(&[], None, None, &[]),
        "",
        "no note at all is an empty note, not a dangling separator"
    );
}
