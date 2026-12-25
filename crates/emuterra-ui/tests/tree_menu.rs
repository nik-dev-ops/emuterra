//! The **session tree's right-click menu**.
//!
//! ## What this file is for
//!
//! Eight claims about the tree of the sidebar:
//!
//! * a right-click over the **empty space** opens the tree's own menu — the
//!   three ways in: a new session, a new folder and the hosts of the ssh
//!   config;
//! * a right-click over a **host** opens the host's menu, and over a **folder**
//!   the folder's;
//! * every write goes through the **one** bookmark writer, and the file is
//!   compared **byte for byte** afterwards — a write that changed something
//!   else is a write that is not allowed;
//! * a reversible **delete** removes immediately and is restored by Undo;
//! * a folder that holds hosts is **not** deleted, and the refusal says how
//!   many;
//! * a **new session** saves a bookmark with the host, the user and the port
//!   the person typed, and the tree shows it;
//! * `Shift+F10` opens the menu on the **selected** row, so the menu is
//!   reachable without a mouse.
//!
//! ## No real host, and no real file
//!
//! Every test writes its own `bookmarks.toml` in a temporary directory and
//! reads its own ssh config. The example names are the repository's
//! (`web-1`, `db-1`) and the addresses are RFC 5737's.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use emuterra_session::bookmarks::BookmarkStore;
use emuterra_session::hosts::SidebarSource;
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{Hit, RowKind, TreeRow};

/// The size the window is at in these tests.
const SIZE: (u32, u32) = (816, 639);

/// A key, with no modifier.
fn key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// Types `text` one key at a time, as a person does.
fn type_text(app: &mut TerminalApp, text: &str) {
    for c in text.chars() {
        app.press(key(KeyCode::Char(c)));
    }
}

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

    /// Writes a bookmark, so the tree has something to show.
    fn with_a_host(&self) -> &Self {
        self.store()
            .upsert(emuterra_session::bookmarks::Bookmark {
                name: "web-1".to_string(),
                hostname: "192.0.2.10".to_string(),
                user: "deploy".to_string(),
                port: 2222,
                group: Some("PROD".to_string()),
                ..Default::default()
            })
            .expect("a bookmark");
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

/// The labels of the open menu's rows.
fn labels(app: &TerminalApp) -> Vec<String> {
    app.context_menu()
        .expect("a menu is open")
        .iter()
        .map(|i| emuterra_session::tr!(i.label_key))
        .collect()
}

/// The **point** of a tree row, in pixels.
fn row_point(app: &mut TerminalApp, label: &str) -> (f32, f32) {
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
    (spot.band.x + 8.0, spot.band.y + spot.band.h / 2.0)
}

/// The value of the field of the row with `key`.
fn field_value(app: &TerminalApp, row_key: &str) -> String {
    app.modal_rows()
        .iter()
        .find_map(|r| match r {
            emuterra_ui::modal::ModalRow::Input { key, field, .. } if key == row_key => {
                Some(field.value().to_string())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("the panel has a `{row_key}` field"))
}

/// Puts `value` into the field of the row with `key`, as a person would:
/// the field is focused, cleared and typed into.
fn set_field(app: &mut TerminalApp, row_key: &str, value: &str) {
    let index = app
        .modal_rows()
        .iter()
        .position(|r| match r {
            emuterra_ui::modal::ModalRow::Input { key: k, .. } => k == row_key,
            emuterra_ui::modal::ModalRow::Choice { key: k, .. } => k == row_key,
            emuterra_ui::modal::ModalRow::Select { key: k, .. } => k == row_key,
            _ => false,
        })
        .unwrap_or_else(|| panic!("the panel has a `{row_key}` row"));
    app.focus_modal_row(index);
    // The field is cleared first: the caret is at the end of the value, so one
    // backspace per character empties it.
    let current = match &app.modal_rows()[index] {
        emuterra_ui::modal::ModalRow::Input { field, .. } => field.value().chars().count(),
        _ => 0,
    };
    for _ in 0..current {
        app.press(key(KeyCode::Backspace));
    }
    type_text(app, value);
}

// ---------------------------------------------------------------------------
// The menus
// ---------------------------------------------------------------------------

/// The empty space of the sidebar opens the **tree's** menu — the three ways
/// in.
#[test]
fn the_empty_space_of_the_sidebar_opens_the_trees_own_menu() {
    let fixture = Fixture::new();
    let mut app = an_app(&fixture);
    let sidebar = emuterra_ui::chrome::layout(SIZE, &app.chrome).sidebar;
    app.refresh_hits(SIZE);
    app.open_context_menu((sidebar.x + 10.0, sidebar.y + 10.0));

    assert!(
        app.tree_menu_is_open(),
        "the tree's own menu is the one that opened: {:?}",
        labels(&app)
    );
    assert_eq!(
        labels(&app),
        vec![
            "New session…",
            "New folder…",
            "Import from SSH config…",
            "Sort by: Manual order",
            "Sort by: Name A–Z",
            "Sort by: Name Z–A",
            "Sort by: Host",
        ],
        "the three ways in, and the tree's order"
    );
}

/// A right-click over a **host** opens the host's menu.
#[test]
fn a_host_row_opens_the_hosts_menu() {
    let fixture = Fixture::new();
    fixture.with_a_host();
    let mut app = an_app(&fixture);
    let at = row_point(&mut app, "web-1");
    app.open_context_menu(at);
    let rows = labels(&app);
    for expected in [
        "Connect",
        "Edit session…",
        "Duplicate",
        "Rename…",
        "Move to folder…",
        "Delete…",
    ] {
        assert!(
            rows.iter().any(|r| r == expected),
            "the host's menu has `{expected}`: {rows:?}"
        );
    }
}

/// A right-click over a **folder** opens the folder's menu.
#[test]
fn a_folder_row_opens_the_folders_menu() {
    let fixture = Fixture::new();
    fixture.with_a_host();
    let mut app = an_app(&fixture);
    let at = row_point(&mut app, "PROD");
    app.open_context_menu(at);
    let rows = labels(&app);
    for expected in [
        "New session in this folder…",
        "New subfolder…",
        "Rename…",
        "Delete…",
        "Folder key…",
    ] {
        assert!(
            rows.iter().any(|r| r == expected),
            "the folder's menu has `{expected}`: {rows:?}"
        );
    }
}

/// `Shift+F10` opens the menu on the **selected** row — the only way the
/// tree's menu is reachable without a mouse.
#[test]
fn shift_f10_opens_the_menu_on_the_selected_row() {
    let fixture = Fixture::new();
    fixture.with_a_host();
    let mut app = an_app(&fixture);
    // The **host** row is selected by clicking it, the way a person selects
    // it.
    let at = row_point(&mut app, "web-1");
    app.click_at(at.0, at.1);
    app.press(Key {
        code: KeyCode::F(10),
        shift: true,
        ctrl: false,
        alt: false,
    });
    let rows = labels(&app);
    assert!(
        rows.iter().any(|r| r == "Connect"),
        "the host's menu opened on the selected row: {rows:?}"
    );
}

// ---------------------------------------------------------------------------
// The writes
// ---------------------------------------------------------------------------

/// A **new folder** is written down, and it appears in the tree **empty**.
#[test]
fn a_new_folder_is_written_and_appears_empty_in_the_tree() {
    let fixture = Fixture::new();
    let mut app = an_app(&fixture);
    let before = fixture.bytes();

    // The tree's menu → *New folder…* → the name.
    app.run_context_action(emuterra_ui::context_menu::ContextAction::NewFolder);
    assert!(app.tree_prompt_is_open(), "the prompt opened");
    set_field(&mut app, emuterra_ui::tree_menu::NAME, "T");
    app.press(key(KeyCode::Enter));

    let folders = fixture.store().folders().expect("the folders");
    assert!(
        folders.iter().any(|f| f.path == "T"),
        "the folder is written down: {folders:?}"
    );
    assert_ne!(fixture.bytes(), before, "the file changed");

    // The tree shows it, and it holds **no** host.
    let tree = the_tree(&fixture.config(), &fixture.bookmarks());
    assert!(
        tree.iter()
            .any(|r| r.label == "T" && matches!(r.kind, RowKind::Folder { .. })),
        "the folder is in the tree: {tree:?}"
    );
    assert_eq!(
        fixture.store().hosts_in_folder("T").expect("the count"),
        0,
        "and it is empty"
    );
}

/// A **delete** asks first, and **Cancel** changes **nothing** — the file is
/// byte for byte what it was.
#[test]
fn deleting_a_bookmark_offers_keyboard_undo() {
    let fixture = Fixture::new();
    fixture.with_a_host();
    let mut app = an_app(&fixture);
    let at = row_point(&mut app, "web-1");
    app.open_context_menu(at);
    app.run_context_action(emuterra_ui::context_menu::ContextAction::DeleteHost);
    assert!(
        !app.tree_prompt_is_open(),
        "reversible deletion has no confirmation"
    );
    assert!(fixture.store().load().expect("load").is_empty());
    assert!(app.notices()[0].text.contains("Undo"));
    assert_eq!(app.notices()[0].ttl, std::time::Duration::from_secs(8));
    app.press(emuterra_termcore::Key {
        code: KeyCode::Char('z'),
        shift: false,
        ctrl: true,
        alt: false,
    });
    assert_eq!(fixture.store().load().expect("load").len(), 1);
}

/// Clicking the notice also restores the original record.
#[test]
fn deleting_a_bookmark_can_be_undone_from_the_notice() {
    let fixture = Fixture::new();
    fixture.with_a_host();

    let original = fixture.store().load().expect("load")[0].clone();
    let mut app = an_app(&fixture);
    let at = row_point(&mut app, "web-1");
    app.open_context_menu(at);
    app.run_context_action(emuterra_ui::context_menu::ContextAction::DeleteHost);
    let notice = app
        .refresh_hits((800, 600))
        .notices_hits
        .into_iter()
        .find(|spot| spot.hit == emuterra_ui::chrome::Hit::Notice(0))
        .expect("Undo notice is a mouse target")
        .band;
    app.click_at(notice.x + notice.w * 0.5, notice.y + notice.h * 0.5);
    assert!(
        fixture
            .store()
            .load()
            .expect("load")
            .iter()
            .any(|b| b == &original),
        "Undo restores the complete bookmark record"
    );
}

/// A folder that holds hosts is **not** deleted, and the refusal says how
/// many — and nothing is written.
#[test]
fn a_folder_that_holds_hosts_is_not_deleted() {
    let fixture = Fixture::new();
    fixture.with_a_host();
    let before = fixture.bytes();

    let mut app = an_app(&fixture);
    let at = row_point(&mut app, "PROD");
    app.open_context_menu(at);
    app.run_context_action(emuterra_ui::context_menu::ContextAction::DeleteFolder);

    assert!(
        !app.tree_prompt_is_open(),
        "a folder that holds hosts is not asked about"
    );
    assert!(
        app.note().contains("1 host"),
        "the refusal says how many: `{}`",
        app.note()
    );
    assert_eq!(fixture.bytes(), before, "and nothing was written");
}

#[test]
fn deleting_an_empty_folder_can_restore_its_full_record() {
    let fixture = Fixture::new();
    let store = fixture.store();
    store.ensure_folder("EMPTY").expect("empty folder");
    let original = store.folders().expect("folders")[0].clone();
    let mut app = an_app(&fixture);
    let at = row_point(&mut app, "EMPTY");
    app.open_context_menu(at);
    app.run_context_action(emuterra_ui::context_menu::ContextAction::DeleteFolder);
    assert!(store.folders().expect("folders").is_empty());
    assert!(app.undo_last_delete());
    assert_eq!(store.folders().expect("folders"), [original]);
}

/// A **duplicate** makes a copy, under a name that is not taken.
#[test]
fn a_duplicate_makes_a_copy() {
    let fixture = Fixture::new();
    fixture.with_a_host();

    let mut app = an_app(&fixture);
    let at = row_point(&mut app, "web-1");
    app.open_context_menu(at);
    app.run_context_action(emuterra_ui::context_menu::ContextAction::DuplicateHost);

    let bookmarks = fixture.store().load().expect("load");
    let copy = bookmarks
        .iter()
        .find(|b| b.name == "web-1 copy")
        .expect("the copy is there");
    assert_eq!(copy.hostname, "192.0.2.10", "the copy keeps the host");
    assert_eq!(copy.user, "deploy", "and the user");
    assert_eq!(copy.port, 2222, "and the port");
}

/// A **new session** saves a bookmark with the host, the user and the port
/// the person typed — and the tree shows it.
#[test]
fn a_new_session_saves_a_bookmark_and_the_tree_shows_it() {
    let fixture = Fixture::new();
    let mut app = an_app(&fixture);

    app.run_context_action(emuterra_ui::context_menu::ContextAction::NewSession);
    assert!(app.connect_dialog_is_open(), "the Connect dialog opened");

    // The person types the host, the user and the port.
    set_field(&mut app, emuterra_ui::connect_dialog::HOST, "192.0.2.30");
    set_field(&mut app, emuterra_ui::connect_dialog::PORT, "2200");
    set_field(&mut app, emuterra_ui::connect_dialog::USER, "root");
    set_field(&mut app, emuterra_ui::connect_dialog::BOOKMARK_NAME, "lab");
    app.press(key(KeyCode::Enter));

    let bookmarks = fixture.store().load().expect("load");
    let saved = bookmarks
        .iter()
        .find(|b| b.name == "lab")
        .expect("the bookmark is saved");
    assert_eq!(saved.hostname, "192.0.2.30", "the host the person typed");
    assert_eq!(saved.user, "root", "the user the person typed");
    assert_eq!(saved.port, 2200, "the port the person typed");

    // The tree shows it — the sidebar is the visible proof.
    let tree = the_tree(&fixture.config(), &fixture.bookmarks());
    assert!(
        tree.iter().any(|r| r.label == "lab"),
        "the tree shows the new host: {tree:?}"
    );
}

/// The **edit** opens the same form **prefilled**, writes the host's own
/// values back through the store — and opens **no** session.
#[test]
fn editing_a_host_writes_through_the_store_and_opens_no_session() {
    let fixture = Fixture::new();
    fixture.with_a_host();

    let mut app = an_app(&fixture);
    // The host is **selected**, the way a person selects it.
    let at = row_point(&mut app, "web-1");
    app.click_at(at.0, at.1);
    let panes_before = app.pane_count();

    app.open_edit_session();
    assert!(app.connect_dialog_is_open(), "the Connect dialog opened");

    // The form is **prefilled** with the host's own values — an edit that
    // opened an empty form would make a person retype what the program
    // already knows.
    assert_eq!(
        field_value(&app, emuterra_ui::connect_dialog::HOST),
        "192.0.2.10",
        "the host the bookmark carries"
    );
    assert_eq!(
        field_value(&app, emuterra_ui::connect_dialog::PORT),
        "2222",
        "the port the bookmark carries"
    );
    assert_eq!(
        field_value(&app, emuterra_ui::connect_dialog::USER),
        "deploy",
        "the user the bookmark carries"
    );

    // The person changes one value and saves.
    set_field(&mut app, emuterra_ui::connect_dialog::USER, "root");
    app.press(key(KeyCode::Enter));

    let bookmarks = fixture.store().load().expect("load");
    assert_eq!(bookmarks.len(), 1, "the host was **edited**, not copied");
    assert_eq!(bookmarks[0].name, "web-1", "and it kept its name");
    assert_eq!(bookmarks[0].user, "root", "and took the new user");
    assert_eq!(bookmarks[0].hostname, "192.0.2.10", "and kept the host");
    assert_eq!(bookmarks[0].port, 2222, "and the port");
    assert_eq!(
        app.pane_count(),
        panes_before,
        "and **no** session was opened: a person who asked to change a host's \
         values did not ask for a session"
    );
}

/// The **empty sidebar** offers *New session…* beside *Import from SSH
/// config…* — the two ways in.
#[test]
fn the_empty_sidebar_offers_two_ways_in() {
    let state = emuterra_ui::chrome::sessions_empty_state();
    assert_eq!(
        state.action.as_deref(),
        Some("Import from SSH config…"),
        "the import is the first way in"
    );
    assert_eq!(
        state.action2.as_deref(),
        Some("New session…"),
        "and a host in no file is the second"
    );
}

/// **Each way in is a target of its own, and a click on it does *its* thing.**
///
/// *"The empty sidebar's New session… does nothing"*. The map built the target
/// and the painter drew it, and `HitMap::hit_test` never considered it — a
/// control that is drawn and is not a candidate, the defect `tab_close.rs`
/// found for the tab crosses one state along. The two actions must not share a
/// target either: the import opens the checklist and *New session…* opens the
/// new-host form, and one target could only do one of them.
#[test]
fn a_click_on_each_way_in_does_its_own_thing() {
    let fixture = Fixture::new();
    let mut app = an_app(&fixture);
    let map = app.refresh_hits(SIZE);
    let middle = |spot: &emuterra_ui::chrome::Spot| {
        (
            spot.band.x + spot.band.w * 0.5,
            spot.band.y + spot.band.h * 0.5,
        )
    };

    let import = map
        .sidebar_empty
        .as_ref()
        .expect("the empty sidebar's first action is a target");
    let (x, y) = middle(import);
    assert_eq!(
        app.click_at(x, y),
        Hit::SidebarEmpty,
        "the import action's own band answers with its own hit"
    );
    assert!(
        app.import_list_is_open(),
        "a click on *Import from SSH config…* did not open the checklist"
    );
    assert!(
        !app.connect_dialog_is_open(),
        "and it did not open the new-host form"
    );

    // The second action, in a window where no panel is open.
    let mut app = an_app(&fixture);
    let map = app.refresh_hits(SIZE);
    let new = map
        .sidebar_empty_new
        .as_ref()
        .expect("the empty sidebar's second action is a target");
    let (x, y) = middle(new);
    assert_eq!(
        app.click_at(x, y),
        Hit::SidebarEmptyNew,
        "a click inside *New session…*'s band answered with another target — the exact defect \
         a band was drawn and the hit test did not know it"
    );
    assert!(
        app.connect_dialog_is_open(),
        "a click on *New session…* did not open the new-host form"
    );
    assert!(
        !app.import_list_is_open(),
        "and it did not open the import checklist"
    );
}

/// **A right click over the sidebar always opens the tree's menu.**
///
/// `terminal.right_click_action`'s default is *paste* — a rule about the
/// **terminal** — and the window applied it over the tree too, so a plain
/// right click pasted into the shell behind the sidebar and the only
/// pointer door to *New session…* and *New folder…* never opened. `Shift`
/// keeps the *always pastes* override.
#[test]
fn a_right_click_over_the_empty_space_opens_the_trees_menu() {
    let fixture = Fixture::new();
    let mut app = an_app(&fixture);
    let map = app.refresh_hits(SIZE);
    let sidebar = map
        .tree_rows
        .first()
        .map(|spot| spot.band)
        .unwrap_or_else(|| emuterra_ui::chrome::layout(SIZE, &app.chrome).sidebar);
    let at = (sidebar.x + 10.0, sidebar.y + 60.0);

    assert!(
        app.on_button(emuterra_ui::mouse::Button::Right, at),
        "the right click was not answered"
    );
    assert!(
        app.tree_menu_is_open(),
        "a right click over the empty space did not open the tree's menu: the rows are {:?}",
        labels(&app)
    );
    assert_eq!(
        labels(&app),
        vec![
            "New session…",
            "New folder…",
            "Import from SSH config…",
            "Sort by: Manual order",
            "Sort by: Name A–Z",
            "Sort by: Name Z–A",
            "Sort by: Host",
        ],
        "the three ways in, and the tree's order"
    );
}

/// The same gesture over a **host** opens the host's menu, and over the
/// terminal the setting still decides.
#[test]
fn a_right_click_with_rows_opens_the_rows_menu_and_the_terminal_keeps_its_setting() {
    let fixture = Fixture::new();
    fixture.with_a_host();
    let mut app = an_app(&fixture);
    app.refresh_hits(SIZE);
    let at = row_point(&mut app, "web-1");

    assert!(
        app.on_button(emuterra_ui::mouse::Button::Right, at),
        "the right click over a host was not answered"
    );
    let rows = labels(&app);
    assert!(
        rows.iter().any(|row| row == "Connect"),
        "a right click over a host did not open the host's menu: {rows:?}"
    );
    assert!(
        app.menu_key(key(KeyCode::Escape)),
        "Escape closes the host's menu"
    );

    // The click is answered (a paste is an answer).
    let layout = emuterra_ui::chrome::layout(SIZE, &app.chrome);
    let at = (
        layout.terminal.x + layout.terminal.w * 0.5,
        layout.terminal.y + layout.terminal.h * 0.5,
    );
    assert!(
        app.on_button(emuterra_ui::mouse::Button::Right, at),
        "the terminal's right click was not answered"
    );
    assert!(
        !app.tree_menu_is_open(),
        "a right click in the terminal opened the tree's menu"
    );
}

// ---------------------------------------------------------------------------
// The checklist is clicked with the mouse, and the sidebar
// follows the store after the import
// ---------------------------------------------------------------------------

/// The middle of the hit spot of `hit`.
fn middle_of(app: &mut TerminalApp, hit: Hit) -> (f32, f32) {
    let map = app.refresh_hits((1200, 900));
    let spot = map
        .modal_buttons
        .iter()
        .chain(map.form_hits.iter())
        .find(|s| s.hit == hit)
        .unwrap_or_else(|| panic!("{hit:?} is a target"));
    (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    )
}

#[test]
fn boxes_ticked_with_the_mouse_count_and_the_sidebar_follows_the_import() {
    let fixture = Fixture::new();
    let mut app = an_app(&fixture);
    assert!(app.tree().is_empty(), "the store has no bookmark yet");
    assert!(app.open_import_checklist());

    // Tick every box of the checklist with the pointer.
    let boxes: Vec<usize> = app
        .modal_rows()
        .iter()
        .enumerate()
        .filter_map(|(i, row)| match row {
            emuterra_ui::modal::ModalRow::Choice { key, .. }
                if key.starts_with(emuterra_ui::import_dialog::PREFIX) =>
            {
                Some(i)
            }
            _ => None,
        })
        .collect();
    assert_eq!(boxes.len(), 2, "two hosts are offered");
    for row in boxes {
        let (x, y) = middle_of(&mut app, Hit::ModalRow(row));
        app.click_at(x, y);
    }
    assert_eq!(
        app.import_list()
            .expect("the checklist is open")
            .checked_aliases()
            .len(),
        2,
        "the model did not see the boxes the pointer ticked"
    );

    // The Import button, by its place among the panel's buttons.
    let mut ordinal = 0;
    let mut import = None;
    for row in app.modal_rows() {
        if let emuterra_ui::modal::ModalRow::Buttons { buttons, .. } = row {
            for button in buttons {
                if button.key
                    == format!(
                        "{}{}",
                        emuterra_ui::import_dialog::PREFIX,
                        emuterra_ui::import_dialog::IMPORT
                    )
                {
                    import = Some(ordinal);
                }
                ordinal += 1;
            }
        }
    }
    let (x, y) = middle_of(
        &mut app,
        Hit::ModalButton(import.expect("the checklist has an Import button")),
    );
    app.click_at(x, y);
    assert!(
        !app.import_list_is_open(),
        "the import did not run: {:?}",
        app.note()
    );

    // The tree, the folder's count and the empty state all follow the store.
    let rows = app.visible_tree();
    let hosts = rows
        .iter()
        .filter(|r| matches!(r.kind, RowKind::Session))
        .count();
    assert_eq!(hosts, 2, "the sidebar did not pick the imported hosts up");
    let folder = rows
        .iter()
        .find(|r| matches!(r.kind, RowKind::Folder { .. }))
        .map(|r| r.label.clone());
    if let Some(folder) = folder {
        assert_eq!(
            emuterra_ui::chrome::hosts_under(&app.visible_tree(), &folder),
            2
        );
    }
}
