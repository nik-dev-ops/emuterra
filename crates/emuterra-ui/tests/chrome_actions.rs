//! Every menu item and every toolbar button **does something, or says why not**.
//!
//! ## What was broken
//!
//! Twenty-one buttons — 8 in the menu bar, 11 on the toolbar, 2 at its right-hand
//! end — were drawn, had click targets, reported the click to the application, and
//! then did nothing at all. Not "not much": nothing, with no message, and a status
//! strip that said nothing either.
//!
//! A button that does nothing is worse than no button. A person clicks `View` and
//! concludes the application is broken; there is no way to tell from the window
//! whether a feature is missing, unfinished, or refusing to work.
//!
//! ## The two properties pinned here
//!
//!  1. **Every button has an entry** in one table, so a button added to `MENU_ITEMS`
//!     or `TOOLBAR_ITEMS` without an action is a **test failure**, not a mystery.
//!  2. **Every click does something observable**: the state changes, or the status
//!     strip says what is missing. The check is on the *observable* effect, not on the
//!     return value, so a test cannot pass by returning `true` and doing nothing.

use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{self, ChromeAction, ChromeConfig, ChromeState, Hit, Tab};

/// How long a test waits for something another thread does (a shell starting, a session
/// opening). A **condition** wait, so a quick machine never waits it out; the bound is
/// generous because a loaded one (a full test run beside other builds) can take tens of
/// seconds to start a console host, and a bound that is the typical time is a flake.
const EVENT_DEADLINE: std::time::Duration = std::time::Duration::from_secs(120);

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn bindings() -> emuterra_ui::app::Bindings {
    emuterra_ui::app::Bindings::from_settings(&emuterra_session::Settings::default())
        .expect("the default bindings parse")
}

fn cfg() -> ChromeConfig {
    ChromeConfig::from_settings(&emuterra_session::Settings::default())
}

const SIZE: (u32, u32) = (1400, 900);

/// The button labels, in a `OnceLock`.
///
/// The helper cannot return the state **and** the lists it borrows: the compiler
/// refuses that, because a function cannot hand out a borrow of its
/// own locals. A `OnceLock` is the honest answer here because the labels are
/// constants: one copy, built once, alive for the whole run, and no `Box::leak`.
static BUTTONS: std::sync::OnceLock<(Vec<String>, Vec<chrome::ToolbarButton>)> =
    std::sync::OnceLock::new();

fn buttons() -> &'static (Vec<String>, Vec<chrome::ToolbarButton>) {
    BUTTONS.get_or_init(|| {
        let menu: Vec<String> = chrome::MENU_ITEMS
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        let toolbar: Vec<chrome::ToolbarButton> = chrome::toolbar_buttons();
        (menu, toolbar)
    })
}

/// A state with real buttons in it, borrowing the labels from [`buttons`].
///
/// `'static` on the return type and not on the argument: the **labels** are static and
/// the **tree** borrows the application, which is what the caller has to keep alive.
fn build_state<'a>(app: &'a TerminalApp) -> ChromeState<'a> {
    let (menu, toolbar) = buttons();
    ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        alt_held: false,
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        hovered: None,
        pressed: None,
        context: None,
        // The menu bar's open drop-down and the tooltip.
        menu_bar: None,
        tooltip: None,
        overlay: &[],
        menu,
        toolbar,
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: app.tree(),
        // The same rows before the collapse — what a folder's count is
        // counted over — and the selected row.
        uncollapsed: app.tree(),
        sessions_empty: None,
        selected_row: None,
        status: Default::default(),
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        // No history and no unseen output, so the bar and the pill are not
        // drawn. This fixture is about something else, and a bar here would be
        // a second thing in it to read past.
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    }
}

/// Opens one more tab **the way a person does**: by clicking a session row, then
/// waiting for the connector's worker thread.
///
/// Two mistakes are easy here and both produce a failure that reads
/// like a defect in the button under test:
///
/// * it only installed a connector and then counted panes. `collect_opened` takes
///   connections that were **started**; installing a connector starts nothing, so the
///   wait ran out and the test said "the button did not open a tab".
/// * it then "fixed" that by clicking nothing at all and calling `collect_opened` in a
///   loop, which is the same mistake with a longer timeout.
fn open_one_more_tab(app: &mut TerminalApp) {
    let before = app.pane_count();
    app.refresh_hits(SIZE);

    let row = app
        .tree()
        .iter()
        .position(|r| matches!(r.kind, chrome::RowKind::Session))
        .expect("the tree has a session to click");
    let map = app.hit_map();
    let hit = map
        .tree_rows
        .iter()
        .find(|spot| matches!(spot.hit, Hit::TreeRow(index) if index == row))
        .expect("the session row is visible");
    let (x, y) = (hit.band.x + 40.0, hit.band.y + hit.band.h * 0.5);
    // This helper's whole job is "a second tab appears", so a single click here is
    // the test expressing the old rule — and it reported "the second tab never
    // arrived" for that reason, not because connecting had broken.
    app.double_click_at(x, y);

    let deadline = std::time::Instant::now() + EVENT_DEADLINE;
    while std::time::Instant::now() < deadline && app.pane_count() == before {
        app.collect_opened();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(app.pane_count(), before + 1, "the second tab never arrived");
}

/// The labels of every menu item, then every toolbar button, in the order the hit map
/// numbers them.
fn every_button() -> Vec<(Hit, &'static str)> {
    let mut out: Vec<(Hit, &'static str)> = chrome::MENU_ITEMS
        .iter()
        .enumerate()
        .map(|(i, n)| (Hit::MenuItem(i), *n))
        .collect();
    out.extend(
        chrome::TOOLBAR_ITEMS
            .iter()
            .enumerate()
            .map(|(i, n)| (Hit::ToolbarButton(i), *n)),
    );
    out.extend(
        chrome::TOOLBAR_RIGHT
            .iter()
            .enumerate()
            .map(|(i, n)| (Hit::ToolbarButton(chrome::TOOLBAR_ITEMS.len() + i), *n)),
    );
    out
}

fn an_app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    TerminalApp::with_session(
        "emuterra",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        bindings(),
        60,
        cfg(),
    )
    .with_tree(
        chrome::session_tree(&["gitlab-1".to_string()], None),
        "emuterra",
    )
}

/// A snapshot of everything a click could change, so "did something happen" is a
/// comparison rather than a reading.
#[derive(Debug, Clone, PartialEq)]
struct Observable {
    panes: usize,
    /// `None` when the Home tab is showing: it owns no pane, and a snapshot that
    /// reported `0` would say "pane 0 is showing" about a window showing a start page.
    active: Option<usize>,
    note: String,
    scrollback: usize,
    should_close: bool,
    /// Which menu bar's drop-down is open, if any.
    ///
    /// **Part of the snapshot**, because opening a panel **is** an observable effect:
    /// a menu-bar label that opens a drop-down changes nothing else, and a check
    /// that did not count it would report the button as having done nothing.
    menu: Option<&'static str>,
    /// Which side tab is shown.
    ///
    /// **Part of the snapshot** for the same reason as `menu`: the toolbar's
    /// *Tools* and *Tunneling* buttons open the tunnels panel by selecting the
    /// *Tools* side tab, and set no note — the panel appearing is the effect. A
    /// snapshot without this field reported the two working buttons as silent.
    side: chrome::SideTab,
    /// Which **context menu** is open, if any.
    ///
    /// Part of the snapshot for the reason `menu` is: the toolbar's *Split* opens the
    /// four-mode menu and sets no note — the panel appearing **is** the effect.
    context: Option<emuterra_ui::context_menu::Rows>,
    /// The **tab showing** — the strip's selection.
    ///
    /// Without it the button was reported as having done nothing.
    ///
    /// ## Why the **tab** and not the Settings page's index
    ///
    /// The field used to be `settings_tab_index().map(|index| (index,
    /// active_tab()))`, and it carried the active tab **only while the
    /// Settings page was open**. Every other page's button therefore changed
    /// nothing in the snapshot — and the *Help* button passed for the **wrong
    /// reason**: opening the Help page made the window's *active pane* go from
    /// `Some` to `None`, and that was read as "something changed".
    ///
    /// The **tab** is the effect every page has: the page takes the strip, and
    /// the strip's selection is what a person sees.
    tab: usize,
}

fn snapshot(app: &mut TerminalApp) -> Observable {
    Observable {
        panes: app.pane_count(),
        active: app.active_index(),
        note: app.note().to_string(),
        scrollback: app.active_scrollback_len(),
        should_close: app.window_should_close(),
        menu: app.open_menu_label(),
        side: app.side_tab(),
        context: app.context.as_ref().map(|open| open.rows),
        tab: app.active_tab(),
    }
}

/// Every menu item and toolbar button has an entry.
///
/// The failure this catches is the ordinary one: a button added to a list and never
/// given an action. The entry has to exist **and** be for the right item — a table
/// with one entry would satisfy a count.
///
/// ## The two bars and the two tables
///
/// The **toolbar**'s buttons are in `TOOLBAR_ACTIONS` and the **menu bar**'s labels
/// in `MENU_ACTIONS`, because five labels are on both bars and they are different
/// controls: the menu bar's `View` opens a menu and the toolbar's `View` clears the
/// scrollback. One table keyed by the label could hold only one of the two, and
/// whichever it held would be a lie about the other.
#[test]
fn every_button_in_the_window_has_an_entry() {
    let mut missing: Vec<&str> = Vec::new();
    for name in chrome::TOOLBAR_ITEMS
        .iter()
        .chain(chrome::TOOLBAR_RIGHT.iter())
    {
        if chrome::chrome_action(chrome::ChromeSource::Toolbar, name).is_none() {
            missing.push(name);
        }
    }
    for name in chrome::MENU_ITEMS.iter() {
        if chrome::chrome_action(chrome::ChromeSource::Menu, name).is_none() {
            missing.push(name);
        }
    }
    assert!(
        missing.is_empty(),
        "{} button(s) have no entry in the action tables: {missing:?}. A button with no \
         action is a button that silently does nothing.",
        missing.len()
    );
}

/// And the table has no **stale** entries either: an entry for a button that is not
/// on screen is a second list that has drifted from the first.
#[test]
fn the_action_table_has_no_entry_for_a_button_that_is_not_drawn() {
    let drawn: Vec<&str> = chrome::TOOLBAR_ITEMS
        .iter()
        .chain(chrome::TOOLBAR_RIGHT.iter())
        .copied()
        .collect();
    let stale: Vec<&str> = chrome::TOOLBAR_ACTIONS
        .iter()
        .map(|(n, _, _)| *n)
        .filter(|n| !drawn.contains(n))
        .collect();
    assert!(
        stale.is_empty(),
        "TOOLBAR_ACTIONS has {stale:?}, which is not a button this window draws"
    );
    // And the menu bar's own table, against the bar's labels.
    let labels: Vec<&str> = chrome::MENU_ITEMS.to_vec();
    let stale: Vec<&str> = chrome::MENU_ACTIONS
        .iter()
        .map(|(n, _)| *n)
        .filter(|n| !labels.contains(n))
        .collect();
    assert!(
        stale.is_empty(),
        "MENU_ACTIONS has {stale:?}, which is not a label this window draws"
    );
}

/// Clicking any button either changes something or says why not.
///
/// Every button in the window, one at a time, with the **observable** state compared
/// before and after. The note counts as an observable effect, which is the whole
/// design: "not built, and here is why" is a legitimate answer and silence is not.
#[test]
fn clicking_any_button_changes_something_or_says_why_not() {
    let mut silent: Vec<String> = Vec::new();
    let buttons = every_button();
    assert_eq!(
        buttons.len(),
        chrome::MENU_ITEMS.len() + chrome::TOOLBAR_ITEMS.len() + chrome::TOOLBAR_RIGHT.len(),
        "every button in the window is walked, once"
    );

    for (hit, name) in buttons {
        let app = an_app();
        // A second tab, so "close the tab" has something to close and the close is
        // not also a close-window.
        let mut app = app.on_open_session(|_, _bridge| {
            emuterra_ui::session::Session::spawn_local(80, 24).map_err(|e| e.to_string())
        });
        open_one_more_tab(&mut app);
        let before_click = snapshot(&mut app);

        app.click_menu_or_toolbar(hit);
        let after = snapshot(&mut app);

        // Nothing changed **and** nothing was said: that is the defect.
        if before_click.note == after.note && before_click == after {
            silent.push(format!("{name} ({hit:?})"));
        }
        // `before_click` is read above; keep it used so a change of the struct is a
        // compile error rather than a silent difference.
        let _ = &before_click;
    }
    assert!(
        silent.is_empty(),
        "{} button(s) did nothing and said nothing: {silent:?}",
        silent.len()
    );
}

/// A `NotBuilt` entry puts the **reason** in the status strip, with the button's name.
///
/// The list is the table's own, so it is read from [`chrome::CHROME_ACTIONS`] rather than written
/// out: a button that stops being built has to be **removed** here, and the way to be reminded is
/// that this test fails.
#[test]
fn a_button_that_is_not_built_says_which_one_and_why() {
    let not_built: Vec<&str> = emuterra_ui::chrome::TOOLBAR_ACTIONS
        .iter()
        .filter(|(_, a, _)| matches!(a, emuterra_ui::chrome::ChromeAction::NotBuilt(_)))
        .map(|(n, _, _)| *n)
        .collect();
    for name in &not_built {
        let mut app = an_app();
        assert!(
            !app.run_chrome_action(emuterra_ui::chrome::ChromeSource::Toolbar, name),
            "{name} is NotBuilt, so it reports rather than claims to have acted"
        );
        assert!(
            app.note().starts_with(name),
            "the note names the button: {:?}",
            app.note()
        );
        assert!(
            app.note().len() > name.len() + 2,
            "and gives a reason, not just the name: {:?}",
            app.note()
        );
    }
    assert!(
        !not_built.contains(&"toolbar.settings"),
        "…and Settings opens the Settings page now: {not_built:?}"
    );
    assert!(
        !not_built.contains(&"Help"),
        "…and Help opens the help panel: {not_built:?}"
    );
}

/// A button with **no entry at all** is a defect in the table, and it is reported
/// rather than swallowed — this is the one case that must never be silent, because it
/// means somebody added a button and forgot.
#[test]
fn a_button_with_no_entry_says_so_rather_than_doing_nothing() {
    let mut app = an_app();
    let before = snapshot(&mut app);
    assert!(!app.run_chrome_action(
        emuterra_ui::chrome::ChromeSource::Toolbar,
        "A Button That Does Not Exist"
    ));
    assert!(
        app.note().contains("no action is defined"),
        "the note says the table is missing an entry, not that the feature is \
         missing: {:?}",
        app.note()
    );
    assert_ne!(
        snapshot(&mut app).panes,
        0,
        "sanity: the application is still usable"
    );
    let _ = before;
}

/// `Session` opens a local shell, which is the `+` button's job under another name.
#[test]
fn the_session_button_opens_a_local_shell() {
    let mut app = an_app();
    let before = app.pane_count();
    assert!(app.run_chrome_action(
        emuterra_ui::chrome::ChromeSource::Toolbar,
        "toolbar.session"
    ));
    assert_eq!(app.pane_count(), before + 1, "a tab was added");
    assert_eq!(
        app.active_index(),
        Some(before),
        "and it is the one being shown"
    );
}

/// The menu bar's `Terminal` menu holds *Close tab*, and the row closes the tab.
///
/// The row is found by its label rather than by its position, because the
/// table may grow a row above it and a hard-coded index would then point at
/// something else.
#[test]
fn the_terminal_menu_closes_the_active_tab() {
    let app = an_app();
    let mut app = app.on_open_session(|_, _bridge| {
        emuterra_ui::session::Session::spawn_local(80, 24).map_err(|e| e.to_string())
    });
    open_one_more_tab(&mut app);
    assert_eq!(app.pane_count(), 2);
    assert!(app.run_chrome_action(chrome::ChromeSource::Menu, "Terminal"));
    assert_eq!(app.open_menu_label(), Some("Terminal"), "the menu opened");
    let row = app
        .open_menu_rows()
        .iter()
        .position(|r| r.label == "Close tab")
        .expect("the Terminal menu holds a Close tab row");
    assert!(app.choose_menu_bar_row(row));
    assert_eq!(app.pane_count(), 1, "the active tab went");
    assert!(
        !app.window_should_close(),
        "one tab is left, so the window stays"
    );
}

/// `Exit` lives in the Terminal menu, not the toolbar.
#[test]
fn terminal_menu_exit_closes_the_window() {
    let mut app = an_app();
    assert!(app.run_chrome_action(chrome::ChromeSource::Menu, "Terminal"));
    let row = app
        .open_menu_rows()
        .iter()
        .position(|row| row.label == "Exit")
        .expect("the Terminal menu has Exit");
    assert!(app.choose_menu_bar_row(row));
    assert!(app.window_should_close());
}

/// `View` opens the **View menu** and does **not** clear the scrollback.
///
/// The button used to carry the menu's *Clear scrollback* action, so a
/// person who clicked *View* expecting the screen to split lost their history
/// instead. The clear is still a row of the menu, and it still says how much it
/// cleared — proved below through the menu row itself.
#[test]
fn the_view_button_opens_the_view_menu_and_does_not_clear_the_scrollback() {
    let mut app = an_app();
    // Put something in the scrollback: more lines than the screen holds.
    crate::shell_ready::wait_for_shell_ready("the active local shell", || {
        app.tick();
        app.pane_has_output(app.active_index().expect("the active pane"))
    });
    let before = app.active_scrollback_len();
    for i in 0..120 {
        app.write_to_pane(0, format!("echo scrollback-line-{i}\r").as_bytes());
    }
    let deadline = std::time::Instant::now() + EVENT_DEADLINE;
    while std::time::Instant::now() < deadline && app.active_scrollback_len() == before {
        app.tick();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let history = app.active_scrollback_len();
    assert!(
        history > 0,
        "there is something to keep; the count was {history}"
    );

    assert!(app.run_chrome_action(emuterra_ui::chrome::ChromeSource::Toolbar, "toolbar.view"));
    let rows = app.open_menu_rows();
    assert!(
        rows.iter().any(|r| r.label == "Show sidebar"),
        "the toolbar View opened the View menu: {rows:?}"
    );
    assert!(
        rows.iter().any(|r| r.label == "Split vertically")
            && rows.iter().any(|r| r.label == "Split horizontally")
            && rows.iter().any(|r| r.label == "Split into four"),
        "the View menu carries the cuts: {rows:?}"
    );
    assert_eq!(
        app.active_scrollback_len(),
        history,
        "opening the menu cleared the history"
    );

    // The clear is the menu's row, and it still reports the count.
    let rows = app.open_menu_rows();
    let clear = rows
        .iter()
        .position(|r| r.label == "Clear scrollback")
        .expect("the View menu holds the clear row");
    assert!(app.choose_menu_bar_row(clear));
    assert_eq!(app.active_scrollback_len(), 0, "the history is gone");
    assert!(
        app.note().contains(&history.to_string()),
        "the note says how many lines went, so the effect is visible: {:?}",
        app.note()
    );
}

/// `clear_scrollback` leaves the **screen** alone.
///
/// A "clear" that also wipes what is on screen is a second unasked-for effect, and a
/// person who pressed "clear scrollback" is looking at the screen and expecting it to
/// stay.
#[test]
fn clearing_the_scrollback_leaves_the_screen_alone() {
    let app = an_app();
    let mut app = app.on_open_session(|_, _bridge| {
        emuterra_ui::session::Session::spawn_local(80, 24).map_err(|e| e.to_string())
    });
    open_one_more_tab(&mut app);
    crate::shell_ready::wait_for_shell_ready("the two local tab shells", || {
        app.tick();
        (0..app.pane_count()).all(|pane| app.pane_has_output(pane))
    });
    app.write_to_pane(0, b"echo ON-THE-SCREEN-KEEPS\r");
    let deadline = std::time::Instant::now() + EVENT_DEADLINE;
    while std::time::Instant::now() < deadline && !app.pane_contains(0, "ON-THE-SCREEN-KEEPS") {
        app.tick();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(
        app.pane_contains(0, "ON-THE-SCREEN-KEEPS"),
        "the shell said it, so there is something on the screen to keep"
    );

    assert!(app.run_chrome_action(chrome::ChromeSource::Menu, "View"));
    let rows = app.open_menu_rows();
    let clear = rows
        .iter()
        .position(|r| r.label == "Clear scrollback")
        .expect("the View menu holds the clear row");
    assert!(app.choose_menu_bar_row(clear));
    assert_eq!(app.active_scrollback_len(), 0, "the history is gone");
    assert!(
        app.pane_contains(0, "ON-THE-SCREEN-KEEPS"),
        "and what was on the screen is still there: clearing the scrollback also \\
         wiped the view"
    );
}

/// The table is keyed by the **label**, so the two lists cannot be off by one.
///
/// The index in the map and the label in the table are two different things, and the
/// only thing that connects them is that both name the same string.
#[test]
fn the_index_the_map_reports_names_the_button_the_table_has() {
    let mut app = an_app();
    let state = build_state(&app);
    let map = chrome::hit_map(
        &a_font(),
        &chrome::layout(SIZE, &cfg()),
        &cfg(),
        &state,
        0.0,
    );
    app.install_map(map.clone());

    for spot in &map.menu {
        let chrome::Hit::MenuItem(i) = spot.hit else {
            continue;
        };
        let label = app
            .menu_or_toolbar_label(emuterra_ui::chrome::ChromeSource::Menu, i)
            .unwrap_or_else(|| panic!("menu item {i} has no label"));
        assert!(
            chrome::chrome_action(chrome::ChromeSource::Menu, &label).is_some(),
            "menu item {i} is {label:?}, which has no entry"
        );
    }
    for spot in &map.toolbar {
        let chrome::Hit::ToolbarButton(i) = spot.hit else {
            continue;
        };
        let key = app
            .menu_or_toolbar_key(emuterra_ui::chrome::ChromeSource::Toolbar, i)
            .unwrap_or_else(|| panic!("toolbar button {i} has no key"));
        assert!(
            chrome::chrome_action(chrome::ChromeSource::Toolbar, &key).is_some(),
            "toolbar button {i} is {key:?}, which has no entry"
        );
    }
}

/// And the same label really does produce the same action when clicked through the
/// window, not only when the table is called directly.
#[test]
fn clicking_a_menu_item_opens_its_menu() {
    let mut app = an_app();
    app.refresh_hits(SIZE);
    // It used to open the filter, and the test asserted the note began with the
    // button's name; now it asserts the menu **opened**, which is the same rule
    // one step stronger.
    app.click_menu_or_toolbar(Hit::MenuItem(1));
    assert_eq!(
        app.open_menu_label(),
        Some("Sessions"),
        "menu item 1 is Sessions, and it opened its drop-down"
    );
    assert!(
        !chrome::toolbar_keys().any(|key| key == "toolbar.exit"),
        "the toolbar has no Exit button"
    );
    assert!(
        !app.window_should_close(),
        "opening a menu does not close the window"
    );
}

/// The helper that builds the state agrees with the constants.
#[test]
fn the_state_helper_and_the_button_lists_agree() {
    let app = an_app();
    let a = build_state(&app);
    assert_eq!(a.menu.len(), chrome::MENU_ITEMS.len());
    assert_eq!(
        a.toolbar.len(),
        chrome::TOOLBAR_ITEMS.len() + chrome::TOOLBAR_RIGHT.len()
    );
    assert_eq!(
        chrome::chrome_action(chrome::ChromeSource::Toolbar, "toolbar.exit"),
        None,
        "Exit is not a toolbar action"
    );
    let terminal = emuterra_ui::menu_bar::MENUS
        .iter()
        .find(|menu| menu.label == "Terminal")
        .expect("Terminal menu");
    assert!(terminal.entries.iter().any(|entry| {
        entry.label_key == "menu-terminal.exit" && entry.action == ChromeAction::Quit
    }));
    // `Sessions` was `NotBuilt`. The assertion moved rather than being deleted,
    // so a reversion would be caught: if it is `NotBuilt` again, the filter is
    // gone and nobody is told.
    assert!(matches!(
        chrome::chrome_action(chrome::ChromeSource::Toolbar, "toolbar.sessions"),
        Some(ChromeAction::ToggleFilter)
    ));
    // And the **menu bar**'s `Sessions` opens its drop-down instead — the two are
    // different controls, and a table that said otherwise would be a lie about one
    // of them.
    assert!(matches!(
        chrome::chrome_action(chrome::ChromeSource::Menu, "Sessions"),
        Some(ChromeAction::OpenMenu)
    ));
    let _ = Tab {
        title: "x".into(),
        color: None,
        active: true,
        kind: emuterra_ui::chrome::SessionKind::Local,
        connected: true,
        home: false,
        broadcast: false,
        agent: false,
    };
}

/// **The X server is nowhere in the window.**
///
/// ## What this holds, and why it needs holding
///
/// A button that does nothing is a promise, and a promise the product cannot keep
/// is worse than an absent feature: a person clicks it, reads the excuse, and
/// concludes that the rest of the toolbar is in the same state. So the entries
/// are **gone**, not greyed out — and this test is what says so.
///
/// ## What it checks, and why each part
///
/// * **No label** in the menu bar or on the toolbar. The lists are the window's
///   chrome, and a name in either is a name a person sees.
/// * **No action entry**: `CHROME_ACTIONS` is keyed by the drawn label, so an
///   entry for a label nobody draws is a second list that has drifted — the very
///   thing `the_action_table_has_no_entry_for_a_button_that_is_not_drawn` checks
///   for every other label, and this names the one that must not come back.
/// * **No hit-map target**: the targets are indices, so the test resolves each
///   one back to its label and asks the question of the label.
/// * **No help or About row**: those two panels are read by a person looking for
///   what the program can do, and a row that names a feature the window does not
///   have is the same promise in a different place.
///
/// The spelling is matched **case-insensitively and with the space removed**, so
/// `X server`, `x-server` and `XSERVER` are all caught: the point is the
/// *feature*, not one label's spelling.
#[test]
fn the_x_server_is_not_offered_anywhere_in_the_window() {
    /// The name, in the two shapes a label can take.
    fn names_x_server(text: &str) -> bool {
        let squashed: String = text
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .flat_map(char::to_lowercase)
            .collect();
        squashed.contains("xserver")
    }

    let labels: Vec<&str> = chrome::MENU_ITEMS
        .iter()
        .chain(chrome::TOOLBAR_ITEMS.iter())
        .chain(chrome::TOOLBAR_RIGHT.iter())
        .copied()
        .collect();
    let offending: Vec<&&str> = labels.iter().filter(|l| names_x_server(l)).collect();
    assert!(
        offending.is_empty(),
        "{offending:?} names the X server. The X server is deferred by the owner \
         and the window must not offer it: a button that does nothing \
         is a promise. The way back is one entry in `MENU_ITEMS` or `TOOLBAR_RIGHT` \
         and one in `CHROME_ACTIONS`."
    );

    // The action table: no entry may name it either, and the entry is the thing
    // that would make a *drawn* button do nothing.
    let actions: Vec<&&str> = chrome::TOOLBAR_ACTIONS
        .iter()
        .map(|(n, _, _)| n)
        .chain(chrome::MENU_ACTIONS.iter().map(|(n, _)| n))
        .filter(|n| names_x_server(n))
        .collect();
    assert!(
        actions.is_empty(),
        "the action tables have {actions:?}, which names the X server. An action for a \
         label the window does not draw is a second list that has drifted from the \
         first."
    );

    // The hit map: every target is resolved back to its label, and the label is
    // what the test asks about.
    let app = an_app();
    let state = build_state(&app);
    let font = a_font();
    let cfg = cfg();
    let l = chrome::layout(SIZE, &cfg);
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut targets = 0usize;
    for spot in map.menu.iter().chain(map.toolbar.iter()) {
        let label = match spot.hit {
            Hit::MenuItem(i) => state.menu.get(i).map(String::as_str),
            // The toolbar is `TOOLBAR_ITEMS` then `TOOLBAR_RIGHT`, in that order,
            // and the index is into that whole list. The button's **label** is
            // the catalogue's, and the catalogue's English row is what a tool
            // names the control by.
            Hit::ToolbarButton(i) => state
                .toolbar
                .get(i)
                .and_then(|button| emuterra_session::i18n::english_text(button.key))
                .map(|text| Box::leak(text.into_boxed_str()) as &str),
            _ => None,
        };
        let label = label.unwrap_or("");
        assert!(
            !names_x_server(label),
            "the hit map has a target for {label:?}, which names the X server"
        );
        targets += 1;
    }
    assert!(
        targets
            == chrome::MENU_ITEMS.len() + chrome::TOOLBAR_ITEMS.len() + chrome::TOOLBAR_RIGHT.len(),
        "the walk covered {targets} targets, so it did not ask about every button"
    );

    // And the two panels a person reads to find out what the program does.
    let help = emuterra_ui::help_page::binding_lines(&bindings());
    let about = emuterra_ui::help::about_lines(
        &emuterra_session::Settings::default(),
        &emuterra_session::paths::Paths::resolve(),
    );
    for (what, lines) in [("help", &help), ("about", &about)] {
        let offending: Vec<&String> = lines.iter().filter(|l| names_x_server(l)).collect();
        assert!(
            offending.is_empty(),
            "the {what} panel names the X server: {offending:?}. The window does not \
             offer it, so the panel must not either."
        );
    }
}

// ---------------------------------------------------------------------------
// The three doors that were stale `NotBuilt` buttons
// ---------------------------------------------------------------------------
//
// Both sentences were true when they were written and neither named
// the panels. Each of the tests below asks the button's **own**
// door and the menu row's or chord's door for the same result.

/// The tunnels panel, opened from the toolbar's `Tunneling` button and from the
/// *Tools → Port forwarding…* row, is the **same** panel.
#[test]
fn the_tunneling_button_opens_the_tunnels_panel_the_menu_row_opens() {
    let row = emuterra_ui::menu_bar::menu("Tools")
        .expect("the Tools menu")
        .entries
        .iter()
        .find(|entry| entry.action == ChromeAction::OpenTunnels)
        .expect("the Tools menu has the Port forwarding row");
    let mut via_menu = an_app();
    assert!(
        via_menu.run_chrome_action_value(&emuterra_session::tr!(row.label_key), row.action),
        "the menu row opens the panel"
    );
    let mut via_button = an_app();
    assert!(
        via_button.run_chrome_action(chrome::ChromeSource::Toolbar, "toolbar.tunneling"),
        "the toolbar's Tunneling button does something"
    );
    assert_eq!(
        via_button.side_tab(),
        chrome::SideTab::Tools,
        "the toolbar's Tunneling button shows the Tools side tab"
    );
    assert_eq!(
        via_button.side_tab(),
        via_menu.side_tab(),
        "the button and the menu row are two doors onto one panel"
    );
}

/// The toolbar's `Tunneling` button opens the tunnels panel, and the three buttons that
/// duplicated or mislabelled others — *Servers*, *Tools*, *Packages* — are **gone**.
#[test]
fn the_tunneling_button_opens_the_tools_tab_and_the_three_duplicates_are_gone() {
    assert_eq!(
        chrome::chrome_action(chrome::ChromeSource::Toolbar, "toolbar.tunneling"),
        Some(ChromeAction::OpenTunnels),
    );
    let mut tunneling = an_app();
    assert!(tunneling.run_chrome_action(chrome::ChromeSource::Toolbar, "toolbar.tunneling"));
    assert_eq!(tunneling.side_tab(), chrome::SideTab::Tools);
    for gone in ["toolbar.servers", "toolbar.tools", "toolbar.packages"] {
        assert!(
            !chrome::TOOLBAR_ITEMS.contains(&gone),
            "{gone} is still drawn"
        );
        assert_eq!(
            chrome::chrome_action(chrome::ChromeSource::Toolbar, gone),
            None,
            "{gone} still has an action"
        );
    }
}

/// The toolbar's `MultiExec` opens the **grid**, and the chord keeps the **broadcast
/// alone**.
///
/// One action each, so the two cannot become two halves of one mode.
#[test]
fn the_multi_exec_button_opens_the_grid_and_the_chord_keeps_the_broadcast() {
    assert_eq!(
        chrome::chrome_action(chrome::ChromeSource::Toolbar, "toolbar.multi-exec"),
        Some(ChromeAction::ToggleMultiExec),
        "the toolbar's MultiExec opens the grid, not a `NotBuilt` reason"
    );
    let mut via_button = an_app();
    assert!(!via_button.in_tiles(), "a fresh window shows the tabs");
    assert!(
        !via_button.broadcast_is_on(),
        "a fresh window is not broadcasting before anybody asked"
    );
    assert!(via_button.run_chrome_action(chrome::ChromeSource::Toolbar, "toolbar.multi-exec"));
    assert!(via_button.in_tiles(), "the button opened the grid");
    assert!(via_button.multi_exec(), "and it is MultiExec's grid");
    assert!(
        via_button.broadcast_is_on(),
        "MultiExec types to every selected tile"
    );

    // The chord's door: the **broadcast alone**, and the view does not move.
    let mut via_chord = an_app();
    via_chord.apply(emuterra_ui::app::Action::ToggleBroadcast);
    assert!(via_chord.broadcast_is_on(), "the chord turned it on too");
    assert!(
        !via_chord.in_tiles(),
        "the chord is the broadcast alone, not the grid"
    );

    // And the button is a **toggle**: a second press leaves the grid and ends
    // MultiExec's own broadcast.
    assert!(via_button.run_chrome_action(chrome::ChromeSource::Toolbar, "toolbar.multi-exec"));
    assert!(!via_button.in_tiles(), "the second press left the grid");
    assert!(!via_button.broadcast_is_on());
}

/// **No toolbar button is `NotBuilt` any more**, so the table's reasons are a
/// closed chapter rather than a second list that could grow quietly.
#[test]
fn no_toolbar_button_is_not_built() {
    let not_built: Vec<&str> = chrome::TOOLBAR_ACTIONS
        .iter()
        .filter(|(_, action, _)| matches!(action, ChromeAction::NotBuilt(_)))
        .map(|(label, _, _)| *label)
        .collect();
    assert!(
        not_built.is_empty(),
        "these toolbar buttons still answer with a reason instead of acting: {not_built:?}"
    );
}
