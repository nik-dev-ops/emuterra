//! A damaged config file is **said**, not hidden behind an
//! empty list or the defaults; and a bookmarks file changed by the command line is picked up.

use std::sync::Arc;

use emuterra_ui::app::TerminalApp;

fn an_app() -> TerminalApp {
    let s = emuterra_session::Settings::default();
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
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    )
}

fn source(dir: &std::path::Path) -> emuterra_ui::host_details_dialog::HostSource {
    std::fs::write(dir.join("ssh_config"), "").unwrap();
    emuterra_ui::host_details_dialog::HostSource {
        ssh_config: dir.join("ssh_config"),
        bookmarks: dir.join("bookmarks.toml"),
        settings_path: Some(dir.join("settings.toml")),
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 30,
        clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
    }
}

fn good_bookmarks(dir: &std::path::Path) -> String {
    let store = emuterra_session::bookmarks::BookmarkStore::with_settings(
        dir.join("scratch.toml"),
        dir.join("settings.toml"),
    );
    store
        .upsert(emuterra_session::bookmarks::Bookmark {
            name: "web-1".into(),
            hostname: "192.0.2.10".into(),
            ..Default::default()
        })
        .unwrap();
    std::fs::read_to_string(dir.join("scratch.toml")).unwrap()
}

#[test]
fn a_damaged_bookmarks_file_is_named_in_the_sidebar_with_its_backup_and_one_click_restore() {
    let dir = tempfile::tempdir().unwrap();
    let good = good_bookmarks(dir.path());
    std::fs::write(
        dir.path().join("bookmarks.toml"),
        "schema = 1\n[[bookmark\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("bookmarks.toml.1"), "not [ toml").unwrap();
    std::fs::write(dir.path().join("bookmarks.toml.2"), &good).unwrap();
    let app = an_app();
    let mut app = app.with_host_source(source(dir.path()));

    let damage = app.bookmarks_damage().expect("the damage is noticed");
    assert!(damage.why.contains("line"), "{}", damage.why);
    let empty = app.bookmarks_empty_state().expect("the sidebar's sentence");
    assert!(
        empty.sentence.contains("bookmarks.toml"),
        "{}",
        empty.sentence
    );
    assert!(empty.sentence.contains("line"), "{}", empty.sentence);
    assert!(
        empty.sentence.contains("bookmarks.toml.2"),
        "the newest GOOD backup (slot 1 does not parse): {}",
        empty.sentence
    );
    assert_eq!(
        empty.action.as_deref(),
        Some(emuterra_session::tr!("empty-states.action.restore-bookmarks").as_str())
    );
    assert!(
        !empty.sentence.contains("No hosts yet"),
        "not the empty-list sentence"
    );
    assert!(
        app.notices()
            .iter()
            .any(|n| n.text.contains("bookmarks.toml")),
        "a notice says it too"
    );

    // The one click.
    assert!(app.restore_bookmarks_from_backup());
    assert_eq!(app.bookmarks_damage(), None);
    assert!(app.bookmarks_empty_state().is_none());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("bookmarks.toml")).unwrap(),
        good
    );
    assert!(app.note().contains("restored"), "{}", app.note());
}

#[test]
fn startup_notices_carry_the_settings_problem_and_the_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "schema = 1\n[ui\ntheme = \"sol").unwrap();
    let error = emuterra_session::Settings::load(&path).unwrap_err();
    let note = emuterra_ui::config_notes::settings_problem(&path, &error);
    assert!(note.contains("settings.toml"), "{note}");
    assert!(note.contains("line 2"), "{note}");
    assert!(note.contains("defaults"), "{note}");
    let app = an_app().with_startup_notices(vec![note.clone()]);
    assert!(app.notices().iter().any(|n| n.text == note));
}

#[test]
fn the_other_files_that_do_not_parse_are_set_aside_and_named() {
    let dir = tempfile::tempdir().unwrap();
    let paths = emuterra_session::paths::Paths {
        config: dir.path().join("config"),
        data: dir.path().join("data"),
        cache: dir.path().join("cache"),
        portable_base: None,
    };
    for file in [paths.window_geometry_file(), paths.tunnels_file()] {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    }
    std::fs::write(paths.window_geometry_file(), "width = [").unwrap();
    std::fs::write(paths.tunnels_file(), "schema = [").unwrap();
    let notes =
        emuterra_ui::config_notes::file_notes(&paths, &emuterra_session::Settings::default());
    assert!(notes.iter().any(|n| n.contains("window.toml")), "{notes:?}");
    assert!(
        notes.iter().any(|n| n.contains("tunnels.toml")),
        "{notes:?}"
    );
    assert!(notes.iter().all(|n| n.contains(".bad-")), "{notes:?}");
    // Read again, the files are gone (set aside) and nothing is said.
    assert!(
        emuterra_ui::config_notes::file_notes(&paths, &emuterra_session::Settings::default())
            .is_empty()
    );
}

fn hosts_in(path: &std::path::Path, settings: &std::path::Path) -> Vec<String> {
    emuterra_session::bookmarks::BookmarkStore::with_settings(
        path.to_path_buf(),
        settings.to_path_buf(),
    )
    .load()
    .map(|all| all.into_iter().map(|b| b.name).collect())
    .unwrap_or_default()
}

/// A bookmark added by the command line while the window runs
/// shows up in the sidebar without Ctrl+Shift+R.
#[test]
fn a_bookmark_added_by_the_cli_appears_in_the_running_window() {
    let dir = tempfile::tempdir().unwrap();
    let src = source(dir.path());
    let (bookmarks, settings) = (src.bookmarks.clone(), src.settings_path.clone().unwrap());
    let reload = {
        let (b, s) = (bookmarks.clone(), settings.clone());
        move || {
            let names = hosts_in(&b, &s);
            (
                emuterra_ui::chrome::session_tree(&names, None),
                Vec::new(),
                Vec::new(),
            )
        }
    };
    let mut app = an_app().with_host_source(src).with_tree_reload(reload);
    // The first tick is the baseline.
    app.tick();
    assert!(app.tree().iter().all(|r| r.label != "web-9"));

    std::thread::sleep(std::time::Duration::from_millis(30));
    let store = emuterra_session::bookmarks::BookmarkStore::with_settings(
        bookmarks.clone(),
        settings.clone(),
    );
    store
        .upsert(emuterra_session::bookmarks::Bookmark {
            name: "web-9".into(),
            hostname: "192.0.2.9".into(),
            ..Default::default()
        })
        .unwrap();
    std::thread::sleep(
        emuterra_ui::app::FileChangeWatch::EVERY + std::time::Duration::from_millis(100),
    );
    app.tick();
    assert!(
        app.tree().iter().any(|r| r.label == "web-9"),
        "the sidebar follows the file: {:?}",
        app.tree().iter().map(|r| &r.label).collect::<Vec<_>>()
    );
}
