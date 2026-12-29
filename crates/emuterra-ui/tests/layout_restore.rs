//! **The layout is saved on every change and restored at the start**.
//!
//! ## What these tests hold down
//!
//! The window writes the layout file after every **structural** change — a cut,
//! a close, a swap, a quad, a divider that was dragged — and reads it back at
//! the start. The rules that matter are the ones a person would be hurt by:
//!
//! * **A restored host pane never connects by itself**. It comes back as a
//!   placeholder, and an `Enter` is what asks for the connect — **once**.
//! * **A restored local pane runs the configured shell**, never a program named
//!   in the file: a hand-edited `layout.toml` must not be able to make the
//!   window run a program at every start.
//! * **The save is debounced**: ten changes are **one** write.
//! * **A file that does not parse is set aside, never deleted**, and the
//!   status strip says where the bytes went.
//! * **The setting is the switch**: with the restore off, nothing is restored
//!   and the file is **not touched**.
//!
//! ## What is not here
//!
//! **No host is dialled.** The connector of these tests is a **counting** one
//! that answers "this test does not dial a host", so the count is the claim
//! and no host is ever reached.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_session::layout::{LayoutAxis, LayoutFile, NodeLayout, PaneOrigin, TabLayout};
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::layout::{LayoutConfig, RestoreConnect, StartTab};
use emuterra_ui::split::SplitAxis;

/// A directory of this test's own, under the system's temporary directory.
///
/// The **same shape** as `crates/emuterra-session/tests/layout.rs`'s: the
/// layout file is local state, and a test must not read or write the
/// person's own.
fn temp_dir(name: &str) -> PathBuf {
    kept_temp_dir(&format!("emuterra-layout-restore-{name}-"))
}

thread_local! {
    /// Temporary directories that live as long as the test's own thread and are
    /// removed when it ends (so a run leaves nothing in the temp dir).
    static TEMP_KEEP: std::cell::RefCell<Vec<tempfile::TempDir>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// A temporary directory removed when the calling test's thread ends.
fn kept_temp_dir(prefix: &str) -> PathBuf {
    let dir = tempfile::Builder::new()
        .prefix(prefix)
        .tempdir()
        .expect("the temporary directory");
    let path = dir.path().to_path_buf();
    TEMP_KEEP.with(|k| k.borrow_mut().push(dir));
    path
}

/// The settings of a window: the schema's own.
fn settings() -> emuterra_session::Settings {
    emuterra_session::Settings::default()
}

/// An application with **one** session in **one** tab.
///
/// The session is a local shell of the test's own: no host is touched.
fn an_app() -> TerminalApp {
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings()).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings()),
    )
}

/// The layout's facts, with the path of the file and the quiet time the tests
/// need.
fn config(path: Option<PathBuf>, debounce_ms: u64) -> LayoutConfig {
    LayoutConfig {
        path,
        debounce_ms,
        restore_on_start: true,
        restore_connect: RestoreConnect::Placeholder,
        // The **last** tab, so that the restored pane is the one the keyboard
        // goes to — the Home tab owns no pane, and an `Enter` on the Home tab
        // asks for nothing.
        start_tab: StartTab::Last,
    }
}

/// The **writes** the window made, and a sink that records them.
fn a_sink() -> (Arc<Mutex<Vec<LayoutFile>>>, emuterra_ui::layout::LayoutSink) {
    let writes: Arc<Mutex<Vec<LayoutFile>>> = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&writes);
    let sink: emuterra_ui::layout::LayoutSink = Box::new(move |file: &LayoutFile| {
        recorded
            .lock()
            .expect("the writes' lock")
            .push(file.clone());
        Ok(())
    });
    (writes, sink)
}

/// The **connector** of these tests: the window's own shape, without the
/// window's own plumbing.
type TestConnector = Box<
    dyn Fn(
            &emuterra_ui::connect::ConnectTarget,
            emuterra_ui::prompt::PromptBridge,
        ) -> Result<emuterra_ui::session::Session, String>
        + Send
        + Sync,
>;

/// The **connects** that were asked for, and a connector that records them.
///
/// The connector **never dials a host**: it answers with the reason a test
/// would give, and the count is the claim.
fn a_connector() -> (Arc<Mutex<Vec<String>>>, TestConnector) {
    let calls: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&calls);
    let connector: TestConnector = Box::new(
        move |target: &emuterra_ui::connect::ConnectTarget,
              _bridge: emuterra_ui::prompt::PromptBridge| {
            recorded
                .lock()
                .expect("the calls' lock")
                .push(target.name.clone());
            Err("this test does not dial a host".to_string())
        },
    );
    (calls, connector)
}

/// Waits for `count` to be true, up to two seconds.
///
/// A connect runs on a **worker thread** (the window's own path), so the
/// count is not there the moment the call returns — and a test that did not
/// wait would be a test that measured nothing.
fn wait_for(mut count: impl FnMut() -> usize, wanted: usize) -> bool {
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if count() >= wanted {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    count() >= wanted
}

/// A file with one **host** pane.
fn a_file_with_hosts(names: &[&str]) -> LayoutFile {
    let mut tree = NodeLayout::leaf(names[0], PaneOrigin::host(names[0]));
    for name in &names[1..] {
        tree = NodeLayout::split(
            LayoutAxis::Vertical,
            0.5,
            tree,
            NodeLayout::leaf(*name, PaneOrigin::host(*name)),
        );
    }
    LayoutFile::new(vec![emuterra_session::layout::WindowLayout {
        tabs: vec![TabLayout {
            focused: 0,
            tree,
            custom_title: None,
            color: None,
        }],
    }])
}

/// A file with one **local** pane that names a program.
fn a_file_with_a_local(program: Option<&str>) -> LayoutFile {
    let origin = PaneOrigin::Local {
        program: program.map(|p| p.to_string()),
    };
    LayoutFile::new(vec![emuterra_session::layout::WindowLayout {
        tabs: vec![TabLayout {
            focused: 0,
            custom_title: None,
            color: None,
            tree: NodeLayout::leaf("Local", origin),
        }],
    }])
}

#[test]
fn a_tab_title_and_colour_are_visible_and_survive_layout_restore() {
    let mut app = an_app();
    assert!(app.rename_tab(0, Some("Production shell".into())));
    assert!(app.set_tab_color(0, Some("teal")));
    let tab = app.tab_titles().into_iter().find(|tab| !tab.home).unwrap();
    assert_eq!(tab.title, "Production shell");
    assert_eq!(tab.color.as_deref(), Some("teal"));

    let snapshot = app.layout_snapshot();
    assert_eq!(
        snapshot.windows[0].tabs[0].custom_title.as_deref(),
        Some("Production shell")
    );
    assert_eq!(snapshot.windows[0].tabs[0].color.as_deref(), Some("teal"));
    let mut restored = an_app();
    restored.restore_layout(&snapshot, RestoreConnect::Placeholder);
    let tab = restored
        .tab_titles()
        .into_iter()
        .find(|tab| !tab.home)
        .unwrap();
    assert_eq!(tab.title, "Production shell");
    assert_eq!(tab.color.as_deref(), Some("teal"));
}

#[test]
fn a_custom_tab_title_tooltip_keeps_the_host_destination_visible() {
    let mut app = an_app();
    app.restore_layout(&a_file_with_hosts(&["web-1"]), RestoreConnect::Placeholder);
    assert!(app.rename_tab(0, Some("Production".into())));
    let strip_index = app
        .tab_titles()
        .iter()
        .position(|tab| tab.title == "Production")
        .unwrap();
    let map = app.refresh_hits((800, 600));
    let tab = map
        .tabs
        .iter()
        .find(|spot| spot.hit == emuterra_ui::chrome::Hit::Tab(strip_index))
        .unwrap();
    app.on_pointer_moved(tab.band.x + 1.0, tab.band.y + 1.0);
    assert!(app.tooltip().unwrap().text.contains("web-1"));
}

/// The text of the pane's grid, as one string.
fn pane_text(app: &TerminalApp) -> String {
    let Some(session) = app.session() else {
        return String::new();
    };
    let grid = session.terminal().grid();
    let mut out = String::new();
    for row in 0..grid.rows() {
        out.push_str(&grid.viewport_row_text(row));
        out.push('\n');
    }
    out
}

// ── The tests ─────────────────────────────────────────────────────────────────

#[test]
fn a_split_and_its_ratio_come_back() {
    let mut app = an_app();
    // A cut: the pane is cut in two.
    assert!(app.split_pane(SplitAxis::Vertical), "the pane is cut");
    let snapshot = app.layout_snapshot();

    // The file holds the cut — and the **ratio** is part of the shape.
    let tree = &snapshot.windows[0].tabs[0].tree;
    let NodeLayout::Split { ratio, .. } = tree else {
        panic!("the file holds a cut: {tree:?}");
    };
    assert!(
        *ratio > 0.0 && *ratio < 1.0,
        "the ratio is a share: {ratio}"
    );

    // And it comes back: a second window restores the file, and the tree it
    // holds is the tree the first window had.
    let mut other = an_app();
    let report = other.restore_layout(&snapshot, RestoreConnect::Placeholder);
    assert_eq!(report.tabs, 1);
    assert_eq!(report.panes, 2);
    let back = other.layout_snapshot();
    match &back.windows[0].tabs[0].tree {
        NodeLayout::Split { ratio: back, .. } => {
            assert!(
                (back - ratio).abs() < 1e-6,
                "the ratio comes back: {back} against {ratio}"
            );
        }
        other => panic!("the cut comes back: {other:?}"),
    }
}

#[test]
fn a_restored_host_pane_does_not_connect() {
    let (calls, connector) = a_connector();
    let mut app = an_app()
        .with_layout(config(None, 1000))
        .on_open_session(connector);
    let file = a_file_with_hosts(&["web-1"]);

    let report = app.restore_layout(&file, RestoreConnect::Placeholder);
    assert_eq!(report.panes, 1);
    assert_eq!(report.connected, 0);

    // **Nothing was dialled**: a start that dials a host is not what a person
    // who closed the window expects.
    assert_eq!(calls.lock().expect("the calls' lock").len(), 0);

    // The pane is a **placeholder**, and it says so.
    assert!(
        app.is_placeholder(0),
        "the restored pane waits to be connected"
    );

    // `Enter` asks for the connect — **once**.
    app.press(Key {
        code: KeyCode::Enter,
        shift: false,
        ctrl: false,
        alt: false,
    });
    assert!(
        wait_for(|| calls.lock().expect("the calls' lock").len(), 1),
        "the Enter asks for the connect"
    );
    let calls = calls.lock().expect("the calls' lock").clone();
    assert_eq!(calls, vec!["web-1".to_string()]);
}

#[test]
fn restore_connect_connects_each_host_once() {
    let (calls, connector) = a_connector();
    let mut app = an_app()
        .with_layout(config(None, 1000))
        .on_open_session(connector);
    let file = a_file_with_hosts(&["web-1", "db-1"]);

    // `general.restore_connect = connect`: the panes connect **by themselves**.
    let report = app.restore_layout(&file, RestoreConnect::Connect);
    assert_eq!(report.panes, 2);
    assert_eq!(report.connected, 2);

    assert!(
        wait_for(|| calls.lock().expect("the calls' lock").len(), 2),
        "each host was asked for"
    );
    let mut asked = calls.lock().expect("the calls' lock").clone();
    asked.sort();
    assert_eq!(asked, vec!["db-1".to_string(), "web-1".to_string()]);

    // And **once**: a tick does not ask again.
    app.tick();
    std::thread::sleep(Duration::from_millis(50));
    app.tick();
    assert_eq!(
        calls.lock().expect("the calls' lock").len(),
        2,
        "a host is asked for once"
    );
}

#[test]
fn nothing_is_restored_when_the_setting_is_off_and_the_file_is_untouched() {
    let dir = temp_dir("off");
    let path = dir.join("layout.toml");
    let file = a_file_with_hosts(&["web-1"]);
    emuterra_session::layout::save(&path, &file).expect("the file is written");
    let before = std::fs::read(&path).expect("the file is read");

    let mut off = config(Some(path.clone()), 1000);
    off.restore_on_start = false;
    let mut app = an_app().with_layout(off);

    let report = app.restore_layout_at_start();
    assert_eq!(report.tabs, 0, "nothing is restored");
    assert_eq!(report.panes, 0);
    assert_eq!(
        std::fs::read(&path).expect("the file is read"),
        before,
        "the file is not touched"
    );
}

#[test]
fn the_save_is_debounced() {
    let (writes, sink) = a_sink();
    let mut app = an_app()
        .with_layout(config(None, 60))
        .with_layout_sink(sink);

    // Ten changes, as fast as the window can make them.
    for _ in 0..10 {
        app.note_layout_change();
    }

    // **Before** the quiet time, nothing is written: a file written a hundred
    // times a second is a file that wears the disk down for nothing.
    app.tick_layout();
    assert_eq!(writes.lock().expect("the writes' lock").len(), 0);

    // **After** it, **one** write — and not ten.
    std::thread::sleep(Duration::from_millis(120));
    assert!(app.tick_layout(), "the write happens");
    assert_eq!(
        writes.lock().expect("the writes' lock").len(),
        1,
        "ten changes are one write"
    );

    // And a tick without a change writes nothing more.
    app.tick_layout();
    assert_eq!(writes.lock().expect("the writes' lock").len(), 1);
}

#[test]
fn a_broken_layout_file_is_set_aside_and_the_strip_says_where() {
    let dir = temp_dir("broken");
    let path = dir.join("layout.toml");
    std::fs::write(&path, "this is not a layout file at all {{{").expect("the file is written");

    let mut app = an_app().with_layout(config(Some(path.clone()), 1000));
    app.restore_layout_at_start();

    // The **strip** says where the bytes went.
    let note = app.shown_note().to_string();
    assert!(
        note.contains("set aside"),
        "the strip says the file was set aside: {note}"
    );
    assert!(
        note.contains("layout.toml.bad-"),
        "the strip names the new name: {note}"
    );

    // And the bytes are **there**, under the new name — set aside, never
    // deleted.
    let set_aside: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("the directory is read")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().contains(".bad-"))
                .unwrap_or(false)
        })
        .collect();
    assert_eq!(set_aside.len(), 1, "the file is set aside, once");
    assert!(!path.exists(), "the broken file is not where it was");
}

/// The binary's source: `main.rs` and, after it, the files of `main/` in name
/// order.
fn binary_source(src: &std::path::Path) -> String {
    let mut text = std::fs::read_to_string(src.join("main.rs")).expect("main.rs is readable");
    let mut parts: Vec<_> = std::fs::read_dir(src.join("main"))
        .expect("the binary's modules are readable")
        .map(|entry| entry.expect("a directory entry").path())
        .collect();
    parts.sort();
    for part in parts {
        text.push('\n');
        text.push_str(&std::fs::read_to_string(part).expect("a module is readable"));
    }
    text
}

#[test]
fn the_window_takes_profile_too() {
    // A settings file with a **profile** that connects the restored hosts.
    let dir = temp_dir("profile");
    let settings_path = dir.join("settings.toml");
    std::fs::write(
        &settings_path,
        "[profiles.wan]\ngeneral.restore_connect = \"connect\"\n",
    )
    .expect("the settings are written");

    let mut settings = emuterra_session::Settings::load(&settings_path).expect("the settings load");

    // **Without** the profile, the schema's own default: a placeholder.
    let plain = LayoutConfig::from_settings(&settings, None);
    assert_eq!(plain.restore_connect, RestoreConnect::Placeholder);

    // **With** it, the profile's answer — the same window, the same file, and
    // the layout this profile asks for.
    settings
        .activate_profile("wan")
        .expect("the profile applies");
    let profiled = LayoutConfig::from_settings(&settings, None);
    assert_eq!(profiled.restore_connect, RestoreConnect::Connect);

    // And the **binary** applies the profile before it resolves the layout's
    // settings: a window started with `--profile NAME` must restore the layout
    // that profile asks for and not the one the base settings ask for.
    let main = binary_source(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    let profile = main
        .find("activate_profile")
        .expect("the binary applies a profile");
    let layout = main
        .find("LayoutConfig::from_settings")
        .expect("the binary resolves the layout's settings");
    assert!(
        profile < layout,
        "the profile is applied before the layout's settings are read"
    );
}

#[test]
fn a_restored_local_pane_runs_the_configured_shell() {
    let dir = temp_dir("shell");

    // The **configured** shell: the program the window runs.
    let configured = dir.join("configured-shell");
    // The **named** program: what the file says the pane was.
    let named = dir.join("named-program");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(&configured, "#!/bin/sh\necho CONFIGURED-SHELL\n")
            .expect("the shell is written");
        std::fs::write(&named, "#!/bin/sh\necho NAMED-PROGRAM\n").expect("the program is written");
        for path in [&configured, &named] {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
                .expect("the program is executable");
        }
    }
    #[cfg(not(unix))]
    {
        // On Windows there is no `sh` to write, so the **named** program is the
        // test binary itself: a program that exists and would show its own
        // output if the window ran it.
        std::fs::write(&configured, "not a program\n").expect("the shell is written");
        std::fs::copy(std::env::current_exe().expect("the test binary"), &named)
            .expect("the program is copied");
    }

    let mut app = an_app()
        .with_local_shell(configured.clone().into_os_string())
        .with_layout(config(None, 1000));

    // The file names a program — and the file's program is **not**
    // executed.
    let file = a_file_with_a_local(Some(named.to_string_lossy().as_ref()));
    let report = app.restore_layout(&file, RestoreConnect::Placeholder);
    assert_eq!(report.panes, 1);

    // Let the pane say what it says.
    app.tick();
    std::thread::sleep(Duration::from_millis(100));
    app.tick();
    let text = pane_text(&app);

    assert!(
        !text.contains("NAMED-PROGRAM"),
        "the program the file names is not run: {text}"
    );
    #[cfg(unix)]
    assert!(
        text.contains("CONFIGURED-SHELL"),
        "the pane runs the configured shell: {text}"
    );
}

/// A restored pane whose name is a **renamed bookmark** dials the
/// bookmark's connect target (its alias), never the literal display name; a
/// pane opened from the renamed bookmark is titled by the bookmark and keeps the
/// alias as its origin.
#[test]
fn a_renamed_bookmark_dials_its_alias_and_titles_by_its_name() {
    let dir = temp_dir("renamed-bookmark");
    let ssh_config = dir.join("config");
    std::fs::write(&ssh_config, "Host loop\n  HostName 192.0.2.10\n").expect("config");
    let bookmarks = dir.join("bookmarks.toml");
    emuterra_session::bookmarks::BookmarkStore::new(bookmarks.clone())
        .upsert(emuterra_session::bookmarks::Bookmark {
            name: "web-1".into(),
            alias: Some("loop".into()),
            ..Default::default()
        })
        .expect("the bookmark is written");
    let source = emuterra_ui::host_details_dialog::HostSource {
        ssh_config,
        bookmarks,
        settings_path: None,
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 5,
        clipboard_clear_s: 5,
        clock: Arc::new(emuterra_ui::host_details_dialog::SystemClock::new()),
    };
    let (calls, connector) = a_connector();
    let mut app = an_app()
        .with_layout(config(None, 1000))
        .with_host_source(source)
        .on_open_session(connector);

    // The restored pane is named by the renamed bookmark.
    app.restore_layout(&a_file_with_hosts(&["web-1"]), RestoreConnect::Placeholder);
    app.press(Key {
        code: KeyCode::Enter,
        shift: false,
        ctrl: false,
        alt: false,
    });
    assert!(wait_for(|| calls.lock().unwrap().len(), 1), "it dialled");
    assert_eq!(
        calls.lock().unwrap().clone(),
        vec!["loop".to_string()],
        "the connect target is the bookmark's alias, not the literal name"
    );

    // A tab opened from the renamed bookmark: titled by the bookmark.
    let (calls2, connector2) = a_connector();
    let mut app = an_app().with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: dir.join("config"),
        bookmarks: dir.join("bookmarks.toml"),
        settings_path: None,
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 5,
        clipboard_clear_s: 5,
        clock: Arc::new(emuterra_ui::host_details_dialog::SystemClock::new()),
    });
    app = app.on_open_session(connector2);
    assert!(app.open_host_by_name("web-1").is_ok());
    assert!(wait_for(|| calls2.lock().unwrap().len(), 1));
    assert_eq!(calls2.lock().unwrap().clone(), vec!["loop".to_string()]);
    // The connector refuses (a test never dials), so the failed tab is what opened:
    // it is titled by the bookmark.
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline && app.tab_titles().len() < 3 {
        app.collect_opened();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        app.tab_titles().iter().any(|t| t.title == "web-1"),
        "the tab follows the bookmark's name: {:?}",
        app.tab_titles()
    );
}

/// A **chord** split and a **chord** new tab are shape changes too: they go
/// through `split_pane` / `open_local_tab` directly, not through the View
/// menu that marked the file due, and a window killed a moment after one came
/// back without it.
#[test]
fn a_chord_split_and_a_chord_new_tab_mark_the_layout_due() {
    let (writes, sink) = a_sink();
    let mut app = an_app().with_layout(config(None, 0)).with_layout_sink(sink);
    app.tick_layout();
    let before = writes.lock().expect("the writes' lock").len();

    assert!(app.split_pane(SplitAxis::Vertical), "the pane is cut");
    std::thread::sleep(Duration::from_millis(20));
    assert!(app.tick_layout(), "a split alone makes the layout due");
    let after_split = writes.lock().expect("the writes' lock").len();
    assert_eq!(after_split, before + 1, "the split is written");

    assert!(app.open_local_tab(), "a new tab opens");
    std::thread::sleep(Duration::from_millis(20));
    assert!(app.tick_layout(), "a new tab alone makes the layout due");
    assert_eq!(
        writes.lock().expect("the writes' lock").len(),
        after_split + 1,
        "the new tab is written"
    );
}

/// Whether every pane's terminal knows that the host repaints after a resize,
/// as the Windows console behind each local shell does.
fn assert_local_panes_know_their_host(app: &mut TerminalApp, how: &str) {
    for index in 0..app.pane_count() {
        app.focus_pane(index);
        let Some(session) = app.active_session() else {
            continue;
        };
        assert_eq!(
            session.terminal().grid().host_repaints(),
            cfg!(windows),
            "{how}: pane {index}"
        );
    }
}

#[test]
fn every_local_shell_of_the_window_knows_what_repaints_its_screen() {
    let mut app = an_app();
    assert!(app.open_local_tab(), "{}", app.note());
    assert!(app.split_pane(SplitAxis::Vertical), "{}", app.note());
    assert!(app.pane_count() >= 3);
    assert_local_panes_know_their_host(&mut app, "first pane, new tab and split");

    let snapshot = app.layout_snapshot();
    let mut restored = an_app();
    let report = restored.restore_layout(&snapshot, RestoreConnect::Placeholder);
    assert_eq!(report.panes, 3);
    assert_local_panes_know_their_host(&mut restored, "restored layout");
}

#[test]
fn a_session_without_a_console_behind_it_keeps_the_terminals_own_resize() {
    let other = emuterra_ui::session::Session::placeholder(80, 24);
    assert!(!other.terminal().grid().host_repaints());

    let mut session = emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell");
    session.replace_connection(other).expect("replaced");
    assert!(!session.terminal().grid().host_repaints());

    let local = emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell");
    session.replace_connection(local).expect("replaced");
    assert_eq!(session.terminal().grid().host_repaints(), cfg!(windows));
}
