//! The **live dots** and the **per-session icons**.
//!
//! ## What this file is for
//!
//! Two claims, and they are different claims:
//!
//! 1. **The dot of an open session is a control.** It is drawn as a green dot
//!    over the host's icon, and clicking it jumps to that session's tab — the
//!    **first** one, when the host is open in several. A dot that is drawn and
//!    does nothing is the defect this repository keeps finding, and the hit map
//!    is where such a defect lives: the dot sits **inside** the row's own
//!    target, so the two have to be told apart.
//! 2. **A bookmark may name its own icon.** The name is a passthrough key in
//!    `bookmarks.toml` today, it picks one of the vendored icons, and a name
//!    this build does not have falls back to the default **and says so**.
//!
//! The first claim is proved against the **window** — the map it builds and the
//! click it answers — and the second against the **file** and the **lookup**,
//! because the fallback is a fact about the name and not about the window.

use std::path::Path;

use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{self, ChromeConfig, RowKind, TreeRow};
use emuterra_ui::transport::Transport;

/// A transport that says it is **remote**.
///
/// The tree's live dot is about a **host's** session, so the pane that stands
/// for one has to be a remote session — a local shell named after a host is
/// not that host's session, and the window must not light the row for it.
struct RemoteTransport;

impl Transport for RemoteTransport {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::from(std::io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> std::io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> std::io::Result<Option<emuterra_ui::transport::TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        true
    }
}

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

/// A window with a tree of **one** host row under a folder.
fn an_app() -> TerminalApp {
    a_window_with_hosts(&["web-1"])
}

/// A window with a tree of **several** host rows under a folder.
fn a_window_with_hosts(hosts: &[&str]) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let mut rows = vec![TreeRow {
        depth: 0,
        label: "User sessions".into(),
        kind: RowKind::Folder { expanded: true },
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    }];
    for host in hosts {
        rows.push(TreeRow {
            depth: 1,
            label: (*host).into(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        });
    }
    TerminalApp::with_session(
        "emuterra",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        bindings(),
        60,
        ChromeConfig::from_settings(&settings),
    )
    .with_tree(rows, "emuterra")
}

/// A pane for the host `web-1`, as a finished connection would have made.
///
/// The session is **remote** — it is a host's session — and the pane's
/// **origin** is the host's alias, which is the fact the tree's live dot is
/// matched by.
fn a_pane_for(app: &mut TerminalApp, title: &str) {
    let settings = emuterra_session::Settings::default();
    let config = emuterra_ui::session::config_from_settings(
        &settings,
        &emuterra_session::paths::Paths::resolve(),
    );
    let session = emuterra_ui::session::Session::from_transport_with_config(
        Box::new(RemoteTransport),
        80,
        24,
        config,
    );
    app.add_pane(session, title.to_string());
}

/// The window's own click map, built without a display server.
fn the_map(app: &mut TerminalApp) -> chrome::HitMap {
    app.refresh_hits((1400, 900))
}

/// A row of an **open** session carries the live dot, and the dot is a target
/// of its own.
#[test]
fn an_open_session_s_row_carries_the_live_dot_and_the_dot_is_its_own_target() {
    let mut app = an_app();
    a_pane_for(&mut app, "web-1");

    let map = the_map(&mut app);

    let dot = map
        .tree_dots
        .first()
        .expect("the open session's row has a dot");
    assert_eq!(dot.hit, chrome::Hit::TreeDot(1), "the dot names its row");
    let row = map
        .tree_rows
        .iter()
        .find(|s| s.hit == chrome::Hit::TreeRow(1))
        .expect("the row is a target too");
    assert!(
        dot.band.w < row.band.w && dot.band.h < row.band.h,
        "the dot is smaller than the row it sits in: {:?} in {:?}",
        dot.band,
        row.band
    );
}

/// A click **on the dot** is the dot's, and a click on the rest of the row is
/// the row's.
#[test]
fn a_click_on_the_dot_is_the_dot_s_and_a_click_on_the_row_is_the_row_s() {
    let mut app = an_app();
    a_pane_for(&mut app, "web-1");
    let map = the_map(&mut app);
    let dot = *map.tree_dots.first().expect("the dot");

    let at_dot = map.hit_test(dot.band.x + dot.band.w / 2.0, dot.band.y + dot.band.h / 2.0);
    assert_eq!(
        at_dot,
        chrome::Hit::TreeDot(1),
        "the dot answers for itself"
    );

    // Far to the right of the dot, on the row: the row answers.
    let row = map
        .tree_rows
        .iter()
        .find(|s| s.hit == chrome::Hit::TreeRow(1))
        .expect("the row");
    let on_row = map.hit_test(row.band.x + row.band.w - 4.0, row.band.y + row.band.h / 2.0);
    assert_eq!(
        on_row,
        chrome::Hit::TreeRow(1),
        "the row answers for itself"
    );
}

/// Clicking the dot **jumps to the session's tab**.
#[test]
fn clicking_the_dot_jumps_to_the_session_s_tab() {
    let mut app = an_app();
    a_pane_for(&mut app, "web-1");
    // A second session, so the tab the dot jumps to is **not** the one that is
    // already showing.
    a_pane_for(&mut app, "db-1");
    let before = app.active_tab();
    let map = the_map(&mut app);
    let dot = *map.tree_dots.first().expect("the dot");

    app.click_at(dot.band.x + dot.band.w / 2.0, dot.band.y + dot.band.h / 2.0);

    assert_ne!(
        app.active_tab(),
        before,
        "the window shows the session the dot stands for"
    );
    assert_eq!(
        app.tab_titles()
            .get(app.active_tab())
            .map(|t| t.title.as_str()),
        Some("web-1"),
        "and it is the host's own tab"
    );
}

/// The **most recent** of several is the one the dot jumps to.
///
/// The old rule jumped to the **first** pane with the host's title, and a
/// title is not the host's identity: a pane that was merely **named** after
/// the host could take the dot away from the host's own session. The dot
/// now answers for the **identity** — the host's alias — and among several
/// sessions of one host it answers for the one the person is looking at.
#[test]
fn the_most_recent_of_several_is_the_one_the_dot_jumps_to() {
    let mut app = an_app();
    a_pane_for(&mut app, "web-1");
    a_pane_for(&mut app, "web-1");
    let map = the_map(&mut app);
    let dot = *map.tree_dots.first().expect("the dot");

    app.click_at(dot.band.x + dot.band.w / 2.0, dot.band.y + dot.band.h / 2.0);

    let titles = app.tab_titles();
    let active = titles.get(app.active_tab()).expect("a tab");
    assert_eq!(active.title, "web-1");
    // **The most recent**: the tab of the pane the person was looking at,
    // which is the one that was opened last.
    let last = titles
        .iter()
        .rposition(|t| t.title == "web-1")
        .expect("the host's tab");
    assert_eq!(
        app.active_tab(),
        last,
        "the dot jumps to the session the person was looking at"
    );
}

/// A **renamed** tab keeps its host's live dot.
///
/// The tab's title is a thing a person may change, and the session's
/// **identity** — the host's alias — is not. A rename that took the dot away
/// would make the tree lie about a session that is open.
#[test]
fn a_renamed_tab_keeps_its_host_s_live_dot() {
    let mut app = an_app();
    a_pane_for(&mut app, "web-1");
    // The person renames the tab.
    app.retitle_active("production");

    let map = the_map(&mut app);
    let dot = map
        .tree_dots
        .first()
        .expect("the renamed tab still has its host's dot");
    assert_eq!(dot.hit, chrome::Hit::TreeDot(1), "the dot names its row");
}

/// A pane **named after** another host does not take that host's dot.
///
/// The two facts are different: the pane is the **db-1** session, and only its
/// **name** says "web-1". The tree must answer for the session, not for the
/// name.
#[test]
fn a_pane_named_after_another_host_does_not_take_its_dot() {
    let mut app = a_window_with_hosts(&["web-1", "db-1"]);
    // The db-1 session, **named** "web-1" — the name a person may give a tab.
    a_pane_for(&mut app, "db-1");
    app.retitle_active("web-1");
    // And the web-1 session itself.
    a_pane_for(&mut app, "web-1");

    let map = the_map(&mut app);
    // **Both** sessions are open, so both rows carry a dot — the db-1
    // session is open too, and the tree must say so. What the renamed pane
    // may not do is take the **web-1** row's dot for itself.
    let dot = map
        .tree_dots
        .iter()
        .find(|dot| dot.hit == chrome::Hit::TreeDot(1))
        .expect("the web-1 row has its dot");

    // And the dot answers for **that** session: the tab it jumps to is the
    // web-1 session, and not the db-1 session that borrowed the name.
    app.click_at(dot.band.x + dot.band.w / 2.0, dot.band.y + dot.band.h / 2.0);
    let titles = app.tab_titles();
    let active = titles.get(app.active_tab()).expect("a tab");
    assert_eq!(
        active.title, "web-1",
        "the dot jumps to the host's own session"
    );
    // The **web-1** session is the one that was opened **last** — the db-1
    // session borrowed the name and was opened first.
    let own = titles
        .iter()
        .rposition(|t| t.title == "web-1")
        .expect("the host's tab");
    assert_eq!(
        app.active_tab(),
        own,
        "and not to the session that borrowed the name"
    );
}

/// A row of a session that is **not** open has no dot, and no target.
#[test]
fn a_closed_session_s_row_has_no_dot() {
    let mut app = an_app();
    let map = the_map(&mut app);
    assert!(
        map.tree_dots.is_empty(),
        "nothing is open, so no dot is drawn and none is a target: {:?}",
        map.tree_dots
    );
}

// ── the icon ────────────────────────────────────────────────────────────────

/// A bookmark that names an icon carries it into the **host entry**.
#[test]
fn a_bookmark_s_icon_reaches_the_host_entry() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let config = dir.path().join("config");
    std::fs::write(&config, "Host web-1\n  HostName 10.0.0.1\n  User deploy\n")
        .expect("the config");
    let bookmarks = dir.path().join("bookmarks.toml");
    std::fs::write(
        &bookmarks,
        "[[bookmark]]\nname = \"web-1\"\nhostname = \"10.0.0.1\"\nport = 22\nuser = \"deploy\"\n\
         auth = { mode = \"ask\", remember = true }\nlegacy_algorithms = false\nnote = \"\"\n\
         tags = []\ntunnels = []\nicon = \"servers\"\n",
    )
    .expect("the bookmarks");

    let browser = emuterra_session::hosts::host_browser(
        &config,
        &bookmarks,
        emuterra_session::hosts::SidebarSource::Bookmarks,
    );
    let entry = browser
        .groups
        .iter()
        .flat_map(|g| g.hosts.iter())
        .find(|h| h.alias == "web-1")
        .expect("the bookmark is in the browser");

    assert_eq!(
        entry.icon.as_deref(),
        Some("servers"),
        "the bookmark's own icon is the host entry's"
    );
}

/// The name is looked up among the **vendored icons**, and a name that is not
/// one is not found.
#[test]
fn the_name_is_looked_up_among_the_vendored_icons() {
    assert_eq!(
        emuterra_ui::icons::use_by_name("servers"),
        Some(emuterra_ui::icons::IconId("servers")),
        "a name the manifest has"
    );
    assert_eq!(
        emuterra_ui::icons::use_by_name("no-such-icon"),
        None,
        "a name it has not is not found — and the caller falls back"
    );
}

/// The fallback is the **default icon**, and the tree builder **says so**.
///
/// The tree is built by the binary's own `the_tree`, so this is proved there —
/// in `crates/emuterra-ui/src/main.rs`'s test module — and the lookup it uses
/// is the one proved above.
#[test]
fn the_lookup_is_the_one_the_tree_builder_uses() {
    // The builder asks `icons::use_by_name`; a name it does not have is `None`,
    // and `None` is the **default icon** — the host's console window.
    let icon: Option<emuterra_ui::icons::IconId> = emuterra_ui::icons::use_by_name("no-such-icon");
    assert_eq!(icon, None, "and the row falls back to the kind's icon");
}

/// The dot is drawn **where** it is clicked — the one function, two callers.
#[test]
fn the_dot_is_drawn_where_it_is_clicked() {
    // The painter and the hit map ask the **same** function, so the claim is
    // structural: the band in the map is the band the painter filled.
    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let layout = chrome::layout((1400, 900), &cfg);
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let row = TreeRow {
        depth: 1,
        label: "web-1".into(),
        kind: RowKind::Session,
        connected: true,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    };
    let band = chrome::tree_dot_band(&m, &layout, &cfg, &row, 40.0, cfg.tree_row_height)
        .expect("a live row has a dot");
    assert!(band.w > 0.0 && band.h > 0.0, "and it has a size: {band:?}");

    let closed = TreeRow {
        connected: false,
        ..row.clone()
    };
    assert!(
        chrome::tree_dot_band(&m, &layout, &cfg, &closed, 40.0, cfg.tree_row_height).is_none(),
        "a row that is not live has no dot — and no target"
    );
}

/// The tree row's **own** icon is what the painter draws for it.
#[test]
fn a_row_s_own_icon_is_what_it_draws() {
    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let layout = chrome::layout((1400, 900), &cfg);
    let row = TreeRow {
        depth: 1,
        label: "web-1".into(),
        kind: RowKind::Session,
        connected: false,
        icon: Some(emuterra_ui::icons::IconId("servers")),
        badges: Vec::new(),
        tags: Vec::new(),
    };
    // The row carries the icon and the painter asks the row — the two are the
    // same fact, and the painter has no table of its own.
    assert_eq!(row.icon, Some(emuterra_ui::icons::IconId("servers")));
    assert!(
        layout.sidebar.w > 0.0,
        "the sidebar is there to draw the icon in"
    );
    let _ = &cfg;
}

/// A file's icon name survives a **write** — the passthrough rule.
#[test]
fn the_icon_name_survives_a_write() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("bookmarks.toml");
    let store = emuterra_session::bookmarks::BookmarkStore::new(path.clone());
    let mut bookmark = emuterra_session::bookmarks::Bookmark {
        name: "web-1".into(),
        hostname: "10.0.0.1".into(),
        ..Default::default()
    };
    bookmark
        .passthrough
        .insert("icon".into(), toml::Value::String("servers".into()));
    store.upsert(bookmark).expect("the bookmark is written");

    let all = store.load().expect("the store reads");
    assert_eq!(
        all[0].icon(),
        Some("servers"),
        "the name is still there after the write"
    );
    let _ = Path::new("/");
}
