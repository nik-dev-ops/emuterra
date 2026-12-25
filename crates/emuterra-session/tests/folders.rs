//! Folders as **paths**: a bookmark's `group` is the folder's full path,
//! the sidebar nests it, the import writes the whole path, and a folder's
//! chosen key lives in `bookmarks.toml` beside the bookmarks.

use emuterra_session::bookmarks::{normalise_folder, Bookmark, BookmarkStore, FolderKey};
use emuterra_session::hosts::{host_browser, SidebarSource};

fn dir(tag: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(&format!("emuterra-folders-{tag}-"))
        .tempdir()
        .expect("a directory")
}

fn store(dir: &std::path::Path) -> BookmarkStore {
    BookmarkStore::with_settings(dir.join("bookmarks.toml"), dir.join("settings.toml"))
}

fn bookmark(name: &str, group: &str) -> Bookmark {
    Bookmark {
        name: name.to_string(),
        hostname: "192.0.2.10".to_string(),
        group: Some(group.to_string()),
        ..Default::default()
    }
}

#[test]
fn a_path_is_one_folder_however_it_is_spelled() {
    assert_eq!(normalise_folder(" B / C "), "B/C");
    assert_eq!(normalise_folder("/B/C/"), "B/C");
    assert_eq!(normalise_folder("B"), "B");
}

#[test]
fn a_folders_key_is_recorded_beside_the_bookmarks_and_cleared_without_a_trace() {
    let d = dir("key");
    let s = store(d.path());
    s.upsert(bookmark("web-1", "WEB")).expect("a bookmark");
    let before = s.load().expect("load");

    s.set_folder_key("WEB", Some(FolderKey::File("~/.ssh/team".to_string())))
        .expect("set");
    assert_eq!(
        s.folder_key(" WEB ").expect("read"),
        Some(FolderKey::File("~/.ssh/team".to_string()))
    );
    s.set_folder_key("WEB", Some(FolderKey::Generate))
        .expect("generate");
    assert_eq!(
        s.folder_key("WEB").expect("read"),
        Some(FolderKey::Generate)
    );
    assert_eq!(
        s.load().expect("load"),
        before,
        "the bookmarks are untouched"
    );

    s.set_folder_key("WEB", None).expect("clear");
    assert_eq!(s.folder_key("WEB").expect("read"), None);
    let text = std::fs::read_to_string(d.path().join("bookmarks.toml")).expect("the file");
    assert!(!text.contains("[[folder]]"), "nothing left behind:\n{text}");
}

#[test]
fn two_subfolders_with_one_name_are_two_folders_in_the_sidebar() {
    let d = dir("sidebar");
    let s = store(d.path());
    s.upsert(bookmark("app-1", "A/C")).expect("a");
    s.upsert(bookmark("app-2", "B/C")).expect("b");
    s.upsert(bookmark("app-3", "B")).expect("c");
    let config = d.path().join("config");
    std::fs::write(&config, "").expect("an empty config");

    let browser = host_browser(
        &config,
        &d.path().join("bookmarks.toml"),
        SidebarSource::Bookmarks,
    );
    let folders: Vec<(String, u8, String, Vec<String>)> = browser
        .groups
        .iter()
        .map(|g| {
            (
                g.label.clone(),
                g.depth,
                g.path.clone(),
                g.hosts.iter().map(|h| h.alias.clone()).collect(),
            )
        })
        .collect();
    assert_eq!(
        folders,
        vec![
            ("A".to_string(), 0, "A".to_string(), vec![]),
            (
                "C".to_string(),
                1,
                "A/C".to_string(),
                vec!["app-1".to_string()]
            ),
            (
                "B".to_string(),
                0,
                "B".to_string(),
                vec!["app-3".to_string()]
            ),
            (
                "C".to_string(),
                1,
                "B/C".to_string(),
                vec!["app-2".to_string()]
            ),
        ],
        "each C under its own parent, and a parent's own hosts in the parent"
    );
}

#[test]
fn the_import_keeps_the_whole_path_of_a_subgroup() {
    let d = dir("import");
    let config = d.path().join("config");
    std::fs::write(
        &config,
        "# INFRA\n## STORAGE\nHost nas-1\n    HostName 192.0.2.20\n",
    )
    .expect("the config");
    let candidates =
        emuterra_session::import::import_candidates(&config, &d.path().join("bookmarks.toml"));
    let nas = candidates
        .iter()
        .find(|c| c.alias == "nas-1")
        .expect("the host");
    assert_eq!(nas.group.as_deref(), Some("INFRA/STORAGE"));
}
