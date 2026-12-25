//! **Dragging in the sessions tree**.
//!
//! ## What this file is for
//!
//! * a press that does not travel is a click, never a drag;
//! * a bookmark dropped on a folder moves into it, and the file holds it;
//! * a bookmark dropped on the upper or lower half of another reorders, and
//!   takes that bookmark's folder;
//! * a folder goes into another folder with what is in it, and **never** into
//!   itself or one of its own folders — the plan says *refused* before the
//!   button comes up and the file is byte for byte what it was after;
//! * `Esc` cancels; a closed folder the pointer rests on opens after the
//!   delay, on the window's own clock; a pressed folder opens on the release.
//!
//! ## No real host, and no real file
//!
//! Every test writes its own `bookmarks.toml` in a temporary directory; the
//! names are the repository's examples and the addresses RFC 5737's.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use emuterra_session::bookmarks::BookmarkStore;
use emuterra_session::hosts::SidebarSource;
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{RowKind, TreeRow};
use emuterra_ui::tree_drag::DropMark;

/// The size the window is at in these tests.
const SIZE: (u32, u32) = (816, 639);

// ---------------------------------------------------------------------------
// The fixture
// ---------------------------------------------------------------------------

/// A directory the test owns, with a config and a bookmarks file in it.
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

    /// The ssh config — two hosts, in the repository's own example names.
    fn config(&self) -> PathBuf {
        let path = self.path("config");
        std::fs::write(
            &path,
            "Host web-1\n  HostName 192.0.2.10\n  User deploy\n  Port 2222\n\
             Host db-1\n  HostName 192.0.2.11\n  User root\n  Port 22\n",
        )
        .expect("the config is written");
        path
    }

    /// The bookmarks file.
    fn bookmarks(&self) -> PathBuf {
        self.path("bookmarks.toml")
    }

    /// The **bytes** of the bookmarks file.
    fn bytes(&self) -> Vec<u8> {
        std::fs::read(self.bookmarks()).unwrap_or_default()
    }

    /// The **store** the test writes through — the program's own.
    fn store(&self) -> BookmarkStore {
        BookmarkStore::with_settings(self.bookmarks(), self.path("settings.toml"))
    }

    /// Writes the bookmarks the tests drag: two in PROD, one in STAGING, one in
    /// no folder, and a folder with nothing in it.
    fn with_hosts(&self) -> &Self {
        let store = self.store();
        for (name, group) in [
            ("web-1", "PROD"),
            ("web-2", "PROD"),
            ("db-1", "PROD/db"),
            ("lab-1", "STAGING"),
            ("loose", ""),
        ] {
            store
                .upsert(emuterra_session::bookmarks::Bookmark {
                    name: name.to_string(),
                    hostname: "192.0.2.10".to_string(),
                    user: "deploy".to_string(),
                    port: 22,
                    group: (!group.is_empty()).then(|| group.to_string()),
                    ..Default::default()
                })
                .expect("a bookmark");
        }
        store.ensure_folder("EMPTY").expect("a folder");
        self
    }
}

/// The tree of the sidebar, built the way the program builds it.
fn the_tree(config: &Path, bookmarks: &Path) -> Vec<TreeRow> {
    let browser =
        emuterra_session::hosts::host_browser(config, bookmarks, SidebarSource::Bookmarks);
    let mut rows = Vec::new();
    for g in &browser.groups {
        rows.push(TreeRow {
            depth: g.depth,
            label: g.label.clone(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        });
        for h in &g.hosts {
            rows.push(TreeRow {
                depth: g.depth + 1,
                label: h.alias.clone(),
                kind: RowKind::Session,
                connected: false,
                icon: None,
                badges: Vec::new(),
                tags: Vec::new(),
            });
        }
    }
    rows
}

/// A window with the tree of the fixture and the fixture's files.
fn an_app(fixture: &Fixture) -> TerminalApp {
    let mut settings = emuterra_session::Settings::default();
    // The sidebar's narrow-window auto-collapse is not what these tests exercise;
    // they refresh at the narrow size, so it is off here.
    settings
        .set("ui.sidebar_auto_collapse", "false")
        .expect("the schema takes the key");
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let config = fixture.config();
    let bookmarks = fixture.bookmarks();
    let rows = the_tree(&config, &bookmarks);
    let app = TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_tree(rows, "hosts".to_string())
    .with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: config.clone(),
        bookmarks: bookmarks.clone(),
        settings_path: Some(fixture.path("settings.toml")),
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 5,
        clipboard_clear_s: 5,
        clock: Arc::new(emuterra_ui::host_details_dialog::SystemClock::new()),
    });
    // The tree is re-read after every write, and the **reload** is the
    // program's own: the window does not keep a second list of hosts.
    let (c, b) = (config, bookmarks);
    app.with_tree_reload(move || {
        let rows = the_tree(&c, &b);
        let facts = rows
            .iter()
            .filter(|r| matches!(r.kind, RowKind::Session))
            .map(|r| emuterra_session::filter::HostFacts {
                alias: r.label.clone(),
                user: String::new(),
                group: String::new(),
                port: String::new(),
                hostname: String::new(),
                tags: Vec::new(),
            })
            .collect();
        (rows, facts, Vec::new())
    })
}

/// The **point** of a tree row, at `frac` of its height (0 = top, 1 = bottom).
fn point_of(app: &mut TerminalApp, label: &str, frac: f32) -> (f32, f32) {
    let index = app
        .visible_tree()
        .iter()
        .position(|r| r.label == label)
        .unwrap_or_else(|| panic!("the row `{label}` is in the tree"));
    let map = app.refresh_hits(SIZE);
    let spot = map
        .tree_rows
        .iter()
        .find(|s| s.hit == emuterra_ui::chrome::Hit::TreeRow(index))
        .unwrap_or_else(|| panic!("the row `{label}` is on screen"));
    (spot.band.x + 40.0, spot.band.y + spot.band.h * frac)
}

/// The names of the bookmarks, in the file's order, with their folders.
fn order(f: &Fixture) -> Vec<String> {
    f.store()
        .load()
        .expect("the bookmarks")
        .iter()
        .map(|b| format!("{}@{}", b.name, b.group.as_deref().unwrap_or("-")))
        .collect()
}

/// Presses on `from`, moves to `to` in two steps (so the threshold is crossed
/// and the plan is read) and leaves the button down.
fn carry(app: &mut TerminalApp, from: (f32, f32), to: (f32, f32)) {
    app.refresh_hits(SIZE);
    app.click_at(from.0, from.1);
    app.on_pointer_moved(from.0 + 6.0, from.1 + 6.0);
    app.refresh_hits(SIZE);
    app.on_pointer_moved(to.0, to.1);
}

fn window(
    f: &Fixture,
    clock: Option<Arc<dyn emuterra_ui::host_details_dialog::Clock>>,
) -> TerminalApp {
    let app = an_app(f);
    match clock {
        Some(c) => app.with_clock(c),
        None => app,
    }
}

#[test]
fn a_press_that_does_not_travel_is_a_click_and_not_a_drag() {
    let f = Fixture::new();
    f.with_hosts();
    let before = f.bytes();
    let mut app = window(&f, None);
    let at = point_of(&mut app, "web-1", 0.5);
    app.click_at(at.0, at.1);
    app.on_pointer_moved(at.0 + 2.0, at.1 + 1.0);
    assert!(!app.tree_drag_active(), "two pixels is not a drag");
    app.on_button_released();
    assert_eq!(f.bytes(), before);
}

#[test]
fn a_bookmark_dropped_on_a_folder_moves_into_it() {
    let f = Fixture::new();
    f.with_hosts();
    let mut app = window(&f, None);
    let (from, to) = (
        point_of(&mut app, "lab-1", 0.5),
        point_of(&mut app, "EMPTY", 0.5),
    );
    carry(&mut app, from, to);
    assert!(app.tree_drag_active());
    let plan = app.tree_drag_plan().expect("over a folder");
    assert!(plan.accepted());
    assert!(
        matches!(plan.mark, DropMark::Folder(_)),
        "the folder is lit"
    );
    app.on_button_released();
    assert!(
        order(&f).contains(&"lab-1@EMPTY".to_string()),
        "{:?}",
        order(&f)
    );
    assert!(
        app.note().contains("lab-1") && app.note().contains("EMPTY"),
        "{}",
        app.note()
    );
    assert!(!app.tree_drag_active());
}

#[test]
fn a_bookmark_dropped_on_the_upper_half_of_another_goes_before_it_and_takes_its_folder() {
    let f = Fixture::new();
    f.with_hosts();
    let mut app = window(&f, None);
    let (from, to) = (
        point_of(&mut app, "lab-1", 0.5),
        point_of(&mut app, "web-2", 0.2),
    );
    carry(&mut app, from, to);
    let plan = app.tree_drag_plan().expect("over a bookmark");
    assert!(
        matches!(plan.mark, DropMark::Line { below: false, .. }),
        "{:?}",
        plan.mark
    );
    app.on_button_released();
    let order = order(&f);
    let at = |n: &str| order.iter().position(|x| x.starts_with(n)).unwrap();
    assert_eq!(order[at("lab-1")], "lab-1@PROD");
    assert_eq!(at("lab-1") + 1, at("web-2"));
}

#[test]
fn a_bookmark_dropped_on_the_lower_half_goes_after() {
    let f = Fixture::new();
    f.with_hosts();
    let mut app = window(&f, None);
    let (from, to) = (
        point_of(&mut app, "web-1", 0.5),
        point_of(&mut app, "web-2", 0.9),
    );
    carry(&mut app, from, to);
    assert!(matches!(
        app.tree_drag_plan().expect("a plan").mark,
        DropMark::Line { below: true, .. }
    ));
    app.on_button_released();
    let order = order(&f);
    assert!(
        order.iter().position(|x| x.starts_with("web-2"))
            < order.iter().position(|x| x.starts_with("web-1")),
        "{order:?}"
    );
}

#[test]
fn a_folder_goes_into_another_with_what_is_in_it() {
    let f = Fixture::new();
    f.with_hosts();
    let mut app = window(&f, None);
    let (from, to) = (
        point_of(&mut app, "PROD", 0.5),
        point_of(&mut app, "STAGING", 0.5),
    );
    carry(&mut app, from, to);
    assert!(app.tree_drag_plan().expect("a plan").accepted());
    app.on_button_released();
    let order = order(&f);
    assert!(
        order.contains(&"web-1@STAGING/PROD".to_string()),
        "{order:?}"
    );
    assert!(
        order.contains(&"db-1@STAGING/PROD/db".to_string()),
        "{order:?}"
    );
}

#[test]
fn a_folder_over_itself_or_its_own_folder_is_refused_and_writes_nothing() {
    let f = Fixture::new();
    f.with_hosts();
    let before = f.bytes();
    let mut app = window(&f, None);
    // `db` is PROD's own sub-folder.
    let (from, to) = (
        point_of(&mut app, "PROD", 0.5),
        point_of(&mut app, "db", 0.5),
    );
    carry(&mut app, from, to);
    assert!(app.tree_drag_plan().expect("a plan").refused());
    assert_eq!(
        app.pointer_shape(),
        emuterra_ui::splitter::PointerIcon::NotAllowed,
        "the pointer says not allowed before the button comes up"
    );
    app.on_button_released();
    assert_eq!(f.bytes(), before, "a refusal writes nothing");
    assert!(app.note().contains("PROD"), "{}", app.note());
}

#[test]
fn escape_cancels_the_drag() {
    let f = Fixture::new();
    f.with_hosts();
    let before = f.bytes();
    let mut app = window(&f, None);
    let (from, to) = (
        point_of(&mut app, "lab-1", 0.5),
        point_of(&mut app, "EMPTY", 0.5),
    );
    carry(&mut app, from, to);
    assert!(app.tree_drag_active());
    app.press(Key {
        code: KeyCode::Escape,
        shift: false,
        ctrl: false,
        alt: false,
    });
    assert!(!app.tree_drag_active());
    app.on_button_released();
    assert_eq!(f.bytes(), before);
}

#[test]
fn a_closed_folder_the_pointer_rests_on_opens_after_the_delay() {
    let f = Fixture::new();
    f.with_hosts();
    let clock = Arc::new(emuterra_ui::host_details_dialog::TestClock::new());
    let mut app = window(&f, Some(clock.clone()));
    app.toggle_folder("STAGING");
    assert!(app.is_collapsed("STAGING"));
    let (from, to) = (
        point_of(&mut app, "web-1", 0.5),
        point_of(&mut app, "STAGING", 0.5),
    );
    carry(&mut app, from, to);
    assert!(app.tree_drag_plan().is_some());
    clock.advance(emuterra_ui::tree_drag::EXPAND_AFTER_MS - 50);
    app.tick();
    assert!(app.is_collapsed("STAGING"), "not yet");
    clock.advance(100);
    app.tick();
    assert!(!app.is_collapsed("STAGING"), "after the delay it is open");
}

#[test]
fn a_pressed_folder_opens_and_closes_on_the_release_and_not_the_press() {
    let f = Fixture::new();
    f.with_hosts();
    let mut app = window(&f, None);
    let at = point_of(&mut app, "STAGING", 0.5);
    app.click_at(at.0, at.1);
    assert!(
        !app.is_collapsed("STAGING"),
        "the press leaves the folder as it is"
    );
    app.on_button_released();
    assert!(app.is_collapsed("STAGING"), "the release closes it");
}

#[test]
fn a_bookmark_in_no_folder_can_be_dropped_into_one() {
    let f = Fixture::new();
    f.with_hosts();
    let mut app = window(&f, None);
    let (from, to) = (
        point_of(&mut app, "loose", 0.5),
        point_of(&mut app, "EMPTY", 0.5),
    );
    carry(&mut app, from, to);
    app.on_button_released();
    assert!(
        order(&f).contains(&"loose@EMPTY".to_string()),
        "{:?}",
        order(&f)
    );
}

#[test]
fn the_frame_draws_the_ghost_the_lit_folder_and_the_insertion_line() {
    let f = Fixture::new();
    f.with_hosts();
    let mut app = window(&f, None);
    let count = |chrome: &emuterra_termgpu::pipeline::Chrome, text: &str| {
        chrome.labels.iter().filter(|l| l.text == text).count()
    };
    let (from, to) = (
        point_of(&mut app, "lab-1", 0.5),
        point_of(&mut app, "EMPTY", 0.5),
    );
    let idle = app.paint_frame(SIZE);
    carry(&mut app, from, to);
    let dragging = app.paint_frame(SIZE);
    assert_eq!(
        count(&dragging, "lab-1"),
        count(&idle, "lab-1") + 1,
        "the ghost carries the dragged name"
    );
    assert!(
        dragging.rects.len() > idle.rects.len(),
        "the target folder is outlined and the ghost has a plate"
    );
    // Over the lower half of a bookmark: a line instead of an outline.
    let over = point_of(&mut app, "web-2", 0.9);
    app.on_pointer_moved(over.0, over.1);
    let between = app.paint_frame(SIZE);
    assert!(matches!(
        app.tree_drag_plan().expect("a plan").mark,
        DropMark::Line { below: true, .. }
    ));
    assert!(between.rects.len() > idle.rects.len());
}

// --------------------------------------------------------------------------:
// folders among folders, the sorted tree, the keyboard's move, the remembered
// folders and the host tooltip
// ---------------------------------------------------------------------------

fn root_folders(f: &Fixture) -> Vec<String> {
    let s = f.store();
    emuterra_session::bookmarks::folder_children(
        &s.load().expect("the bookmarks"),
        &s.folders().expect("the folders"),
        None,
    )
}

#[test]
fn a_folder_dropped_on_the_top_edge_of_a_folder_is_placed_before_it() {
    let f = Fixture::new();
    f.with_hosts();
    assert_eq!(root_folders(&f), ["PROD", "STAGING", "EMPTY"]);
    let mut app = window(&f, None);
    let from = point_of(&mut app, "STAGING", 0.5);
    let to = point_of(&mut app, "PROD", 0.1);
    carry(&mut app, from, to);
    let plan = app.tree_drag_plan().expect("a plan").clone();
    assert!(matches!(plan.mark, DropMark::Line { below: false, .. }));
    assert!(plan.accepted());
    app.on_button_released();
    assert_eq!(root_folders(&f), ["STAGING", "PROD", "EMPTY"]);
}

#[test]
fn a_sorted_tree_refuses_a_reorder_and_says_how_to_place_by_hand() {
    let f = Fixture::new();
    f.with_hosts();
    let before = f.bytes();
    let mut app = window(&f, None).with_tree_sort(emuterra_session::tree_order::TreeSort::Name);
    let from = point_of(&mut app, "web-2", 0.5);
    let to = point_of(&mut app, "web-1", 0.2);
    carry(&mut app, from, to);
    assert!(app.tree_drag_plan().expect("a plan").refused());
    app.on_button_released();
    assert_eq!(f.bytes(), before, "nothing is written");
    assert_eq!(
        app.note(),
        emuterra_session::tr!("tree-drag.refused-sorted")
    );
}

#[test]
fn alt_down_moves_the_selected_bookmark_below_its_sibling() {
    let f = Fixture::new();
    f.with_hosts();
    let mut app = window(&f, None);
    let i = app
        .visible_tree()
        .iter()
        .position(|r| r.label == "web-1")
        .expect("web-1");
    app.select_row(i);
    assert!(app.tree_press(Key {
        code: KeyCode::Down,
        shift: false,
        ctrl: false,
        alt: true,
    }));
    assert_eq!(&order(&f)[..2], ["web-2@PROD", "web-1@PROD"]);
    // And back up, with the row still selected.
    assert!(app.tree_press(Key {
        code: KeyCode::Up,
        shift: false,
        ctrl: false,
        alt: true,
    }));
    assert_eq!(&order(&f)[..2], ["web-1@PROD", "web-2@PROD"]);
}

#[test]
fn a_closed_folder_is_remembered_across_starts() {
    let f = Fixture::new();
    f.with_hosts();
    let state = f.path("tree_state.toml");
    let mut app = window(&f, None).with_tree_state_path(&state);
    assert!(!app.is_collapsed("db"), "a folder is open by default");
    app.toggle_folder("db");
    let text = std::fs::read_to_string(&state).expect("the state is written");
    assert!(text.contains("PROD/db"), "remembered by its path: {text}");
    let again = window(&f, None).with_tree_state_path(&state);
    assert!(again.is_collapsed("db"));
    assert!(!again.is_collapsed("PROD"));
    assert!(!again.visible_tree().iter().any(|r| r.label == "db-1"));
}

#[test]
fn a_host_row_shows_its_facts_beside_the_row() {
    let f = Fixture::new();
    f.with_hosts();
    let (c, b) = (f.config(), f.bookmarks());
    let mut app = window(&f, None)
        .with_tooltip_delay_ms(0)
        .with_host_summary_source(move |name| {
            emuterra_session::host_summary::summary_for(&c, &b, SidebarSource::Bookmarks, name)
        });
    let at = point_of(&mut app, "web-1", 0.5);
    app.on_pointer_moved(at.0, at.1);
    let tip = app.host_row_tooltip(at).expect("the host's tooltip");
    for want in ["web-1", "192.0.2.10", "22", "deploy"] {
        assert!(tip.text.contains(want), "{want} in {}", tip.text);
    }
    assert!(tip
        .text
        .contains(&emuterra_session::tr!("host-tooltip.hostname")));
    // Placed to the right of the row, top aligned: never over its icon.
    let map = app.refresh_hits(SIZE);
    let i = app
        .visible_tree()
        .iter()
        .position(|r| r.label == "web-1")
        .unwrap();
    let band = map
        .tree_rows
        .iter()
        .find(|s| s.hit == emuterra_ui::chrome::Hit::TreeRow(i))
        .unwrap()
        .band;
    let (x, y) = emuterra_ui::chrome::tooltip_origin(
        tip.at,
        tip.anchor,
        (200.0, 100.0),
        (SIZE.0 as f32, SIZE.1 as f32),
        4.0,
    );
    assert!(x >= band.x + band.w, "the plate starts right of the row");
    assert!((y - band.y).abs() <= 8.0, "and at the row's height");
    // A folder row has no host tooltip.
    let at = point_of(&mut app, "PROD", 0.5);
    app.on_pointer_moved(at.0, at.1);
    assert!(app.host_row_tooltip(at).is_none());
}

#[test]
fn a_long_value_wraps_at_a_path_boundary() {
    let w = |s: &str| s.chars().count() as f32;
    let rows = emuterra_ui::chrome::tooltip_table_rows(
        "Name\tweb-1\nAuthentication\tKey: ~/.ssh/keys/example_long_key_name",
        20.0,
        w,
    );
    assert_eq!(rows[0], ("Name".to_string(), "web-1".to_string()));
    assert!(rows.iter().all(|(_, v)| w(v) <= 20.0));
    assert!(rows.len() > 2);
    assert_eq!(rows[1].0, "Authentication");
    assert!(rows[2].0.is_empty(), "the label is said once");
    assert!(
        rows[1].1.ends_with('/') || rows[1].1.ends_with(' '),
        "{:?}",
        rows
    );
}
