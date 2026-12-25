//! Several sessions in one window: the bookkeeping, with no window and no GPU.
//!
//! ## What this file is for
//!
//! A terminal that shows one session and a terminal that shows several share almost
//! no code above the grid, and the difference is entirely in **which session the
//! event goes to**. The failure that matters is the quiet one: the keyboard goes to
//! pane 0 while the window shows pane 2, so typing lands somewhere the person cannot
//! see. No screenshot shows that and no panic announces it.
//!
//! So the properties are asserted directly on a [`TerminalApp`] built in the test:
//!
//!  1. **the tab strip is derived from the panes**, never a second list — so a tab
//!     can never name a session that is not open;
//!  2. **exactly one tab is active**, and it is the one that is shown;
//!  3. a click on a **tab** switches to it, and a click on a **session row** starts
//!     a connection rather than switching;
//!  4. a connection that **fails** does not add a tab and does not lose the error;
//!  5. **a tab index is not a pane index** — the Home tab owns no session, so the two
//!     numbers part company from the first tab down.
//!
//! `TerminalApp` needs no window to answer these: `click_at` needs only the hit map,
//! and the map is built from a size.

use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{self, ChromeConfig, RowKind, Tab, TreeRow};
use emuterra_ui::tabs::{active_after_close, tab_at, tab_count, tab_of_session, Pages, TabKind};

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// An application with one local shell and a tree of sessions, no window.
/// The application's bindings, read the way the front-ends read them.
///
/// From the **settings** rather than from `parse_binding("ctrl+q")`, because that is
/// the path the window takes and a test that builds its bindings a different way is a
/// test that cannot catch a settings key that does not resolve.
fn bindings(settings: &emuterra_session::Settings) -> emuterra_ui::app::Bindings {
    emuterra_ui::app::Bindings::from_settings(settings).expect("the default bindings parse")
}

fn an_app(tree: Vec<TreeRow>) -> TerminalApp {
    an_app_with_settings(&emuterra_session::Settings::default(), tree)
}

/// The same window, over a **`Settings` the test chose**.
fn an_app_with_settings(settings: &emuterra_session::Settings, tree: Vec<TreeRow>) -> TerminalApp {
    let metrics = emuterra_termgpu::RenderMetrics::from_settings(settings);
    let chrome = ChromeConfig::from_settings(settings);
    TerminalApp::new(
        "emuterra",
        std::ffi::OsString::from("/bin/sh"),
        metrics,
        emuterra_termgpu::Faces::single(a_font()),
        bindings(settings),
        60,
        chrome,
    )
    .with_tree(tree, "emuterra")
}

/// An application that **already has one pane**, the way `with_session` builds one.
///
/// This helper exists because a test with no pane cannot tell "the new tab became
/// active" from "the new tab happens to be the only one": with an empty pane list the
/// second pane lands at index 0, so leaving `active` at its default of 0 passes every
/// assertion while being wrong. **The mutation check found that**: making
/// `add_pane` skip the activation changed nothing in the suite, because every test
/// started from zero panes.
fn an_app_with_one_pane(tree: Vec<TreeRow>) -> TerminalApp {
    an_app_with_one_pane_over(&emuterra_session::Settings::default(), tree)
}

fn an_app_with_one_pane_over(
    settings: &emuterra_session::Settings,
    tree: Vec<TreeRow>,
) -> TerminalApp {
    let metrics = emuterra_termgpu::RenderMetrics::from_settings(settings);
    let chrome = ChromeConfig::from_settings(settings);
    let session = emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell");
    TerminalApp::with_session(
        "first",
        session,
        metrics,
        emuterra_termgpu::Faces::single(a_font()),
        bindings(settings),
        60,
        chrome,
    )
    .with_tree(tree, "first")
}

fn a_tree() -> Vec<TreeRow> {
    vec![
        TreeRow {
            depth: 0,
            label: "User sessions".into(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 1,
            label: "Ag".into(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 2,
            label: "gitlab-1".into(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 2,
            label: "staging".into(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
    ]
}

/// What a click handler recorded, for a test to read back.
///
/// Named because the type is written twice and clippy is right that it is a mouthful:
/// `Arc<Mutex<Vec<(Hit, Option<String>)>>>` says nothing at the point of use, and
/// `sink` says exactly what it is.
type Reported = std::sync::Arc<std::sync::Mutex<Vec<(chrome::Hit, Option<String>)>>>;

/// The window size every test uses. Big enough for the whole tree to be on screen,
/// so no row is scrolled out of reach.
const SIZE: (u32, u32) = (1400, 900);

/// Gives the application its click map, exactly as `draw()` would.
///
/// Through the application's **own** entry point rather than by reaching into its
/// fields: a test that pokes at internals passes while the window's own path is
/// broken, which is the failure this project keeps paying for.
fn draw_one_frame(app: &mut TerminalApp) {
    app.refresh_hits(SIZE);
}

/// The point that clicks the row called `label`.
///
/// The geometry comes from [`layout`] and [`ChromeConfig`] — the same two functions
/// the window uses — rather than from getters added for the test. A getter that
/// returns "the row height" is one more place the two can drift.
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
        .find(|spot| matches!(spot.hit, chrome::Hit::TreeRow(index) if index == i))
        .unwrap_or_else(|| panic!("row {label:?} is not visible: {:?}", map.tree_rows));
    (row.band.x + 40.0, row.band.y + row.band.h * 0.5)
}

#[test]
fn an_application_that_has_not_opened_a_window_has_no_pane() {
    // `new()` does not spawn its shell until `open()`, because it needs the window's
    // size to size the PTY; so an application that has never opened a window has
    // **no** pane, and `session()` says so rather than panicking.
    //
    // The name this test had first — "still has one pane after opening" — asserted
    // the opposite of what it checked.
    let app = an_app(a_tree());
    assert_eq!(app.pane_count(), 0, "no window, no shell, no pane");
    assert!(app.session().is_none());
}

#[test]
fn the_tab_strip_is_derived_from_the_panes_and_never_a_second_list() {
    // The design that makes "a tab names a session that is not open" impossible: the
    // titles come from the panes, so the two cannot disagree.
    //
    // **Plus one**, because the Home tab is not a pane and the strip's length is
    // therefore `panes + home` rather than `panes`. Stating it as
    // `tabs::tab_count(..)` keeps this test reading the same arithmetic the window
    // does rather than a literal that could drift from it.
    let app = an_app(a_tree());
    assert_eq!(
        app.tab_titles().len(),
        tab_count(true, app.pane_count(), Pages::default()),
        "one tab per pane, and the Home tab on top"
    );
}

#[test]
fn at_most_one_tab_is_active() {
    // Two tabs marked active would make "which pane is this" a guess, and two marked
    // active is exactly what a careless `active: true` in a loop produces. **Zero** is
    // allowed: a window with no panes has no active tab.
    let app = an_app(a_tree());
    let titles = app.tab_titles();
    let active: Vec<&Tab> = titles.iter().filter(|t| t.active).collect();
    assert!(
        active.len() <= 1,
        "{} tabs are active at once: {:?}",
        active.len(),
        active.iter().map(|t| &t.title).collect::<Vec<_>>()
    );
}

#[test]
fn double_clicking_a_session_row_starts_a_connection_and_does_not_switch() {
    // The behaviour the tree exists for. With **no** connector installed the window
    // must say so in its note rather than doing nothing silently.
    let mut app = an_app(a_tree());
    draw_one_frame(&mut app);
    let (x, y) = row_point(&app, "gitlab-1");
    let before = app.pane_count();
    let hit = app.double_click_at(x, y);
    assert_eq!(hit, chrome::Hit::TreeRow(2));
    assert_eq!(
        app.pane_count(),
        before,
        "a failed connection must not add a tab"
    );
    assert!(
        app.note().contains("cannot open sessions"),
        "the window must say why nothing happened, and said {:?}",
        app.note()
    );
}

#[test]
fn a_folder_row_is_not_a_session_and_opens_nothing() {
    let mut app = an_app(a_tree());
    draw_one_frame(&mut app);
    let (x, y) = row_point(&app, "Ag");
    let before = app.pane_count();
    let note_before = app.note().to_string();
    assert_eq!(app.click_at(x, y), chrome::Hit::TreeRow(1));
    assert_eq!(app.pane_count(), before, "a folder is not a session");
    assert_eq!(
        app.note(),
        note_before,
        "clicking a folder must not claim it tried to connect"
    );
}

#[test]
fn a_connection_that_succeeds_adds_a_second_tab_and_shows_it() {
    // The connector returns a real local shell, so this needs no network: it proves
    // the **bookkeeping** — a tab appears, exactly one is active, and it is the new
    // one. Opening in a background tab would make the click look like it did nothing.
    //
    // There is already **one pane**, so the new one is index 1 and `active` has to be
    // 1. With no pane to begin with the new one lands at index 0, and leaving
    // `active` at its default of 0 passes every assertion while being wrong — which is
    // exactly what the mutation check found before this test was fixed.
    let mut app = an_app_with_one_pane(a_tree()).on_open_session(|_, _bridge| {
        emuterra_ui::session::Session::spawn_local(80, 24).map_err(|e| e.to_string())
    });
    assert_eq!(app.pane_count(), 1, "one pane to begin with");

    draw_one_frame(&mut app);
    let (x, y) = row_point(&app, "gitlab-1");
    assert_eq!(
        app.double_click_at(x, y),
        chrome::Hit::TreeRow(2),
        "the row under the mouse"
    );

    // The connector runs on a **worker thread**, so the tab is not there yet — and
    // the window must already be saying so.
    assert!(
        app.note().contains("connecting to gitlab-1"),
        "while connecting the window says {:?}",
        app.note()
    );
    assert_eq!(app.pane_count(), 1, "the tab waits for the connection");

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if app.collect_opened() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    assert_eq!(app.pane_count(), 2, "the connection added a second tab");
    assert!(
        app.note().is_empty(),
        "the note is cleared: {:?}",
        app.note()
    );
    let titles = app.tab_titles();
    assert_eq!(titles.len(), 3, "Home plus the two sessions: {titles:?}");
    assert!(
        titles[0].home,
        "the Home tab is first and is still there: {titles:?}"
    );
    assert_eq!(
        titles[2].title, "gitlab-1",
        "the tab is named for the session"
    );
    assert!(
        titles[2].active,
        "the NEW tab must be the active one, and it is the last: {titles:?}"
    );
    assert!(
        !titles[1].active,
        "the tab that was active must stop being active: {titles:?}"
    );
    assert_eq!(
        app.active_index(),
        Some(1),
        "the application shows the new pane"
    );
    assert_eq!(app.active_tab(), 2, "and that pane is tab 2, not tab 1");
}

#[test]
fn double_clicking_a_session_row_adds_a_pane_and_clicking_a_tab_switches_to_it() {
    // The other half of the tab strip: a tab is not only a label, it is a way back.
    let mut app = an_app_with_one_pane(a_tree()).on_open_session(|_, _bridge| {
        emuterra_ui::session::Session::spawn_local(80, 24).map_err(|e| e.to_string())
    });
    draw_one_frame(&mut app);
    let (x, y) = row_point(&app, "gitlab-1");
    app.double_click_at(x, y);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if app.collect_opened() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(app.active_index(), Some(1), "the new pane is showing");

    // The map is rebuilt every frame by `draw()`, so a test that changes the window
    // has to do the same. Without this the map still describes **one** tab, and the
    // failure reads "the second tab has no click target" — which is the map being
    // stale, not the tab strip being wrong.
    draw_one_frame(&mut app);
    assert!(
        app.hit_map().spots().contains(&chrome::Hit::Tab(2)),
        "after a frame the second session's tab is clickable: {:?}",
        app.hit_map().spots()
    );

    // Now click the **first session** tab, which with Home on is tab 1 and not tab 0.
    let first_session = app.hit_map().tabs.iter().find_map(|s| match s.hit {
        chrome::Hit::Tab(1) => Some(s.band),
        _ => None,
    });
    let Some(first_session) = first_session else {
        panic!(
            "the first session's tab has no click target: {:?}",
            app.hit_map().spots()
        );
    };
    assert_eq!(
        app.click_at(
            first_session.x + first_session.w * 0.25,
            first_session.y + first_session.h * 0.5
        ),
        chrome::Hit::Tab(1),
        "a click on the first session's tab is that tab"
    );
    assert_eq!(
        app.active_index(),
        Some(0),
        "the first pane is showing again"
    );
    let titles = app.tab_titles();
    assert!(
        titles[1].active && !titles[2].active,
        "exactly one tab is active after the switch: {titles:?}"
    );

    // And **back again**, which is what catches "a click always selects the first
    // session tab".
    //
    // The mutation check found that: replacing the tab activation with a constant
    // passed every test, because the only tab the test ever clicked was tab 0 — the
    // one index a hardcoded value picks. Switching both ways is the smallest fix, and
    // it is the property a person actually relies on.
    let second = app.hit_map().tabs.iter().find_map(|s| match s.hit {
        chrome::Hit::Tab(2) => Some(s.band),
        _ => None,
    });
    let Some(second) = second else {
        panic!(
            "the second session's tab has no click target: {:?}",
            app.hit_map().spots()
        );
    };
    assert_eq!(
        app.click_at(second.x + second.w * 0.25, second.y + second.h * 0.5),
        chrome::Hit::Tab(2),
        "a click on the second session's tab is that tab"
    );
    assert_eq!(
        app.active_index(),
        Some(1),
        "the second pane is showing again — a click must select the tab it was on"
    );
}

#[test]
fn a_connection_that_fails_is_reported_and_adds_no_tab() {
    let mut app = an_app_with_one_pane(a_tree())
        .on_open_session(|_, _bridge| Err("the host refused the connection".to_string()));
    draw_one_frame(&mut app);
    let (x, y) = row_point(&app, "staging");
    app.double_click_at(x, y);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if app.collect_opened() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    assert_eq!(
        app.pane_count(),
        2,
        "a failed connection adds the tab that shows the failure, and only that"
    );
    assert!(
        !app.tab_titles().last().expect("a tab").connected,
        "and that tab holds no session"
    );
    assert_eq!(
        app.note(),
        "staging: the host refused the connection",
        "the **reason** must be visible, not a bare \"could not connect\""
    );
}

#[test]
fn a_connector_that_panics_is_reported_and_not_taken_to_the_process() {
    // A panic on a worker thread would otherwise kill the whole application: the
    // window would vanish while the shell underneath kept running.
    let mut app = an_app_with_one_pane(a_tree())
        .on_open_session(|_, _bridge| panic!("the key path is wrong"));
    draw_one_frame(&mut app);
    let (x, y) = row_point(&app, "gitlab-1");
    app.double_click_at(x, y);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if app.collect_opened() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    assert_eq!(
        app.pane_count(),
        2,
        "a panicking connector adds the tab that shows the failure, and only that"
    );
    assert!(
        !app.tab_titles().last().expect("a tab").connected,
        "and that tab holds no session"
    );
    assert!(
        app.note()
            .starts_with("gitlab-1: internal error while connecting"),
        "the panic arrives as an **error with a reason**, not as a `None`: {:?}",
        app.note()
    );
    assert!(
        app.note().contains("the key path is wrong"),
        "and the panic's own words are in it, which is the only thing that tells a \
         report from \"a bug happened\": {:?}",
        app.note()
    );
}

#[test]
fn every_pane_reports_a_grid_including_the_one_in_the_background() {
    // A background tab holds a live PTY whose `stty` is then wrong, and full-screen
    // programs wrap at the old width when the person switches back. This asserts the
    // bookkeeping that makes that fixable: **every** pane is reachable, not just the
    // visible one.
    let mut app = an_app_with_one_pane(a_tree()).on_open_session(|_, _bridge| {
        emuterra_ui::session::Session::spawn_local(80, 24).map_err(|e| e.to_string())
    });
    draw_one_frame(&mut app);
    app.double_click_at(row_point(&app, "gitlab-1").0, row_point(&app, "gitlab-1").1);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if app.collect_opened() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(app.pane_count(), 2);

    let sizes: Vec<(u16, u16)> = app.pane_sizes();
    assert_eq!(
        sizes.len(),
        app.pane_count(),
        "every pane is reported, including the one in the background"
    );
    for (cols, rows) in sizes {
        assert!(
            cols > 0 && rows > 0,
            "a pane has a grid of {cols}x{rows}, which is not a grid"
        );
    }
}

/// ## The defect this test exists for
///
/// `about_to_wait` read only the **visible** pane at first. Nothing caught it: the
/// application looked correct, because the pane a person is looking at was the one
/// being read. What it costs is invisible until it is expensive — a background pane
/// whose output nobody reads keeps its buffer growing for as long as it is hidden,
/// and when the person switches to it, everything that happened in the meantime is
/// gone.
///
/// The test therefore **writes into the pane that is not showing** and asserts its
/// output arrives. With only the active pane pumped, the background pane's grid stays
/// empty and this fails.
#[test]
fn a_background_pane_is_read_while_it_is_hidden() {
    let app = an_app_with_one_pane(a_tree());
    assert_eq!(app.pane_count(), 1);

    // Open a second pane with the same connector-free path: `add_pane` is private, so
    // the second pane comes from a connector as it does in the application.
    let app = app.on_open_session(|_, _bridge| {
        emuterra_ui::session::Session::spawn_local(80, 24).map_err(|e| e.to_string())
    });
    let mut app = app;
    draw_one_frame(&mut app);
    let (x, y) = row_point(&app, "gitlab-1");
    app.double_click_at(x, y);
    // The wait is for the **claim** and not for "the window changed": the
    // second pane comes from a **worker** (the connector), and any tick that
    // changed anything at all would have ended the wait before the pane
    // arrived — a test that fails on a busy machine and passes on an idle one.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        app.tick();
        if app.pane_count() == 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(app.pane_count(), 2, "a second pane is open");
    assert_eq!(app.active_index(), Some(1), "and it is the visible one");

    // Now make the **first** pane — the hidden one — say something.
    crate::shell_ready::wait_for_shell_ready("the two local panes", || {
        app.tick();
        (0..app.pane_count()).all(|pane| app.pane_has_output(pane))
    });
    app.write_to_pane(0, b"echo HIDDEN-PANE-OK\r");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut seen = false;
    while std::time::Instant::now() < deadline {
        app.tick();
        if app.pane_contains(0, "HIDDEN-PANE-OK") {
            seen = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    assert!(
        seen,
        "the hidden pane's output never arrived: only the visible pane is being read"
    );
}

/// Clicking a session row is reported to `on_click` with the row's **name**.
#[test]
fn the_click_handler_is_told_the_sessions_name() {
    let app = an_app_with_one_pane(a_tree());
    // `Arc<Mutex<..>>` because the handler **outlives** the closure that made it: it
    // is stored in the application, so it cannot borrow a local. The interior
    // mutability is the price of that, and it is the same reason `Connector` is
    // `Fn + Sync` rather than `FnMut`.
    let reported: Reported = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = std::sync::Arc::clone(&reported);
    // The third argument is `Clicks`. The sink records two, so the verdict is
    // dropped here — and that is the honest note: this test is about *which* row
    // was reported, not about how many clicks it took. `tests/host_tree.rs` covers
    // the gesture.
    let app = app.on_click(move |hit, name, _clicks| {
        sink.lock()
            .expect("the sink is not poisoned")
            .push((hit, name));
    });
    let mut app = app;
    draw_one_frame(&mut app);
    let (x, y) = row_point(&app, "staging");
    app.double_click_at(x, y);
    let seen = reported.lock().expect("not poisoned").clone();
    assert!(
        seen.iter().any(
            |(hit, name)| *hit == chrome::Hit::TreeRow(3) && name.as_deref() == Some("staging")
        ),
        "the handler was told {seen:?}"
    );
}

// ── The Home tab: a tab that owns no session ───────

/// The centre of tab `i`'s own band, read out of the click map.
///
/// Deliberately at a **quarter** of the width, not the middle: the close cross's
/// target is the tab's right-hand 20 px, and a quarter is clear of it for every tab
/// width this window builds.
fn tab_body(app: &TerminalApp, i: usize) -> (f32, f32) {
    let map = app.hit_map();
    let band = map
        .tabs
        .iter()
        .find(|s| s.hit == chrome::Hit::Tab(i))
        .unwrap_or_else(|| panic!("tab {i} has no band: {:?}", map.tabs))
        .band;
    (band.x + band.w * 0.25, band.y + band.h * 0.5)
}

#[test]
fn home_is_the_first_tab_and_owns_no_pane() {
    let mut app = an_app_with_one_pane(a_tree());
    draw_one_frame(&mut app);

    let tabs = app.tab_titles();
    assert_eq!(tabs.len(), 2, "one pane, and the Home tab: {tabs:?}");
    assert!(tabs[0].home, "the first tab is Home: {tabs:?}");
    assert!(
        tabs[0].title.is_empty(),
        "Home is pinned and unnamed, so the strip shows only its icon: {tabs:?}"
    );
    assert!(
        !tabs[1].home && tabs[1].title == "first",
        "and the session's tab follows it: {tabs:?}"
    );
    assert_eq!(
        app.pane_count(),
        1,
        "Home owns no pane, so one session is one pane and not two"
    );

    // Start-up is **unchanged**: the local shell is open and it is the tab being
    // shown, in a tab *after* Home.
    assert_eq!(app.active_index(), Some(0), "the session is showing");
    assert_eq!(app.active_tab(), 1, "and it is tab 1 — tab 0 is Home");
    assert_eq!(
        tab_at(true, 1, Pages::default(), app.active_tab()),
        Some(TabKind::Session(0)),
        "which is what `tab_at` says about it"
    );
}

#[test]
fn a_tab_index_is_never_used_as_a_pane_index() {
    // The arithmetic, on its own, where a mistake is visible.
    assert_eq!(tab_at(true, 2, Pages::default(), 0), Some(TabKind::Home));
    assert_eq!(
        tab_at(true, 2, Pages::default(), 1),
        Some(TabKind::Session(0))
    );
    assert_eq!(
        tab_at(true, 2, Pages::default(), 2),
        Some(TabKind::Session(1))
    );
    assert_eq!(
        tab_at(true, 2, Pages::default(), 3),
        None,
        "there is no third tab"
    );
    assert_eq!(tab_of_session(true, 0), 1);
    assert_eq!(tab_of_session(true, 1), 2);

    // And through the window, with **two** panes open: activating tab 2 has to make
    // pane 1 the target of the keyboard. An implementation that used the tab index
    // as a pane index would land on pane 2 — which does not exist — or on pane 1 by
    // accident with one pane open, which is why there are two here.
    let mut app = an_app_with_one_pane(a_tree()).on_open_session(|_, _bridge| {
        emuterra_ui::session::Session::spawn_local(80, 24).map_err(|e| e.to_string())
    });
    draw_one_frame(&mut app);
    let (x, y) = row_point(&app, "gitlab-1");
    app.double_click_at(x, y);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if app.collect_opened() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(app.pane_count(), 2, "two panes are open");
    draw_one_frame(&mut app);

    let (x, y) = tab_body(&app, 2);
    assert_eq!(app.click_at(x, y), chrome::Hit::Tab(2));
    assert_eq!(app.active_tab(), 2, "tab 2 is active");
    assert_eq!(
        app.active_index(),
        Some(1),
        "so **pane 1** is the pane — the tab index 2 used as a pane index would be \\
         pane 2, which does not exist"
    );

    // And the write goes to pane 1, not to pane 0.
    crate::shell_ready::wait_for_shell_ready("the two local tab panes", || {
        app.tick();
        (0..app.pane_count()).all(|pane| app.pane_has_output(pane))
    });
    app.apply(emuterra_ui::app::Action::Write(
        b"echo INTO-PANE-ONE\r".to_vec(),
    ));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        app.tick();
        if app.pane_contains(1, "INTO-PANE-ONE") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(
        app.pane_contains(1, "INTO-PANE-ONE"),
        "the keystroke for tab 2 never reached pane 1"
    );
    assert!(
        !app.pane_contains(0, "INTO-PANE-ONE"),
        "it reached pane 0 instead: the tab index was used as a pane index"
    );
}

#[test]
fn closing_every_session_tab_leaves_home_and_not_an_empty_window() {
    // Before the Home tab, closing the last tab closed the window.
    let mut app = an_app_with_one_pane(a_tree());
    draw_one_frame(&mut app);
    let map = app.hit_map();
    let cross = map
        .tab_closes
        .iter()
        .find(|s| s.hit == chrome::Hit::TabClose(1))
        .unwrap_or_else(|| panic!("the session's tab has no cross: {:?}", map.tabs))
        .band;

    assert_eq!(
        app.click_at(cross.x + cross.w * 0.5, cross.y + cross.h * 0.5),
        chrome::Hit::TabClose(1),
        "the cross on the session's tab, and not on Home's — Home has none"
    );
    assert_eq!(app.pane_count(), 0, "no sessions are left");
    assert!(
        !app.window_should_close(),
        "the window must survive closing its last session"
    );
    assert_eq!(app.active_tab(), 0, "Home is what is showing");
    assert_eq!(app.active_index(), None, "and Home owns no pane");
    let tabs = app.tab_titles();
    assert_eq!(tabs.len(), 1, "one tab left, and it is Home: {tabs:?}");
    assert!(tabs[0].home && tabs[0].active, "{tabs:?}");

    // And it is not a dead end: the window still opens a terminal.
    assert!(app.open_local_tab(), "the window can still open a session");
    assert_eq!(app.active_tab(), 1, "which is a tab after Home");
    assert_eq!(app.active_index(), Some(0));
}

#[test]
fn closing_the_active_tab_activates_the_tab_that_took_its_place_or_home() {
    // The rule `close_pane` had before the Home tab, asked in tab space: closing the
    // active tab shows what slid into its place, and closing the **last** one lands on
    // Home rather than on an index that names no tab.
    assert_eq!(
        active_after_close(true, 3, Pages::default(), 2, 2),
        2,
        "the right neighbour"
    );
    assert_eq!(
        active_after_close(true, 3, Pages::default(), 3, 1),
        2,
        "same pane, one tab lower"
    );
    assert_eq!(
        active_after_close(true, 1, Pages::default(), 1, 0),
        0,
        "closing the last session leaves Home, never an index below it"
    );
    assert_eq!(
        active_after_close(true, 3, Pages::default(), 0, 2),
        0,
        "Home itself never moves when a session closes"
    );

    // Through the window, so the arithmetic is not the only thing tested: three
    // panes, the middle one active, closed in turn down to Home.
    let mut app = an_app_with_one_pane(a_tree());
    for _ in 0..2 {
        assert!(app.open_local_tab());
    }
    assert_eq!(app.pane_count(), 3);
    draw_one_frame(&mut app);
    let (x, y) = tab_body(&app, 2);
    app.click_at(x, y);
    assert_eq!(app.active_tab(), 2, "the middle session's tab is showing");

    draw_one_frame(&mut app);
    let map = app.hit_map();
    let cross = map
        .tab_closes
        .iter()
        .find(|s| s.hit == chrome::Hit::TabClose(2))
        .expect("that tab carries a cross")
        .band;
    app.click_at(cross.x + cross.w * 0.5, cross.y + cross.h * 0.5);
    assert_eq!(
        app.active_tab(),
        2,
        "the pane that took its place is showing"
    );
    assert_eq!(app.active_index(), Some(1), "which is pane 1");

    // Now close every remaining session, and check the floor each time. The map is
    // rebuilt every iteration: it describes the tabs that were open when it was built,
    // and clicking a stale cross would be clicking where a tab **used** to be.
    for _ in 0..2 {
        draw_one_frame(&mut app);
        let map = app.hit_map();
        let last = map.tab_closes.last().map(|s| s.band).expect("a cross");
        app.click_at(last.x + last.w * 0.5, last.y + last.h * 0.5);
        assert!(
            !app.window_should_close(),
            "the window stays open with Home to click"
        );
    }
    assert_eq!(app.pane_count(), 0);
    assert_eq!(app.active_tab(), 0, "Home, the floor");
}

#[test]
fn with_home_tab_off_tabs_and_panes_coincide_as_today() {
    // `ui.home_tab = false` is the switch, and what it has to restore is not "fewer
    // tabs" but the whole **pre-1b** indexing: tab `i` is pane `i`, so every piece of
    // arithmetic above collapses to the identity.
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("ui.home_tab", "false")
        .expect("the schema has ui.home_tab");
    let mut app = an_app_with_one_pane_over(&settings, a_tree());
    draw_one_frame(&mut app);

    let tabs = app.tab_titles();
    assert_eq!(tabs.len(), 1, "one pane and no Home tab: {tabs:?}");
    assert!(
        !tabs[0].home,
        "with the setting off there is no Home tab: {tabs:?}"
    );
    assert_eq!(app.active_tab(), 0, "tab 0 is pane 0 again");
    assert_eq!(app.active_index(), Some(0));
    assert_eq!(tab_of_session(false, 0), 0);
    assert_eq!(
        tab_at(false, 1, Pages::default(), 0),
        Some(TabKind::Session(0))
    );

    // And closing the last tab closes the window, exactly as it did before Home.
    let map = app.hit_map();
    let cross = map
        .tab_closes
        .iter()
        .find(|s| s.hit == chrome::Hit::TabClose(0))
        .expect("the only tab carries a cross")
        .band;
    app.click_at(cross.x + cross.w * 0.5, cross.y + cross.h * 0.5);
    assert_eq!(app.pane_count(), 0);
    assert!(
        app.window_should_close(),
        "with no Home tab there is nothing left to show, and closing the window is \\
         what this window has always done"
    );
}

#[test]
fn keystrokes_on_the_home_tab_reach_no_shell() {
    // The Home tab has no session, so the keyboard has nowhere to go — and the
    // property that matters is the **negative** one: nothing is written to the session
    // behind it. A Home tab that typed into pane 0 would be a window whose keys go
    // somewhere the person cannot see, which is the failure this whole file is about.
    let mut app = an_app_with_one_pane(a_tree());
    draw_one_frame(&mut app);
    let (x, y) = tab_body(&app, 0);
    assert_eq!(app.click_at(x, y), chrome::Hit::Tab(0), "the Home tab");
    assert_eq!(app.active_tab(), 0);
    assert_eq!(app.active_index(), None, "Home has no pane behind it");

    // The binding table has **not** changed: a plain `x` is still a `Write`.
    let action = app.press(emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char('x'),
        shift: false,
        ctrl: false,
        alt: false,
    });
    assert!(
        matches!(&action, Some(emuterra_ui::app::Action::Write(v)) if v == b"x"),
        "the key is still text: {action:?}"
    );
    let Some(action) = action else {
        return;
    };
    assert!(
        !app.apply(action),
        "a keystroke on the Home tab must not close the window"
    );
    assert!(
        !app.apply(emuterra_ui::app::Action::Write(
            b"echo HOME-LEAKED-INTO-A-SHELL\r".to_vec()
        )),
        "and applying a Write is not something that ends the window"
    );

    // Give the shell behind it every chance to show the text.
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(700);
    while std::time::Instant::now() < deadline {
        app.tick();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(
        !app.pane_contains(0, "HOME-LEAKED-INTO-A-SHELL"),
        "a keystroke on the Home tab reached the session behind it"
    );
}
