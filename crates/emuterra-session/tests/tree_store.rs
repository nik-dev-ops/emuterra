//! The **tree's own store operations**.
//!
//! ## What this file is for
//!
//! Six claims about `bookmarks.toml`:
//!
//! * a folder that holds **no** host is written down, and it **shows in the
//!   tree** — a folder a person created before it had a host must not vanish
//!   the moment it was created;
//! * a folder that holds hosts is **not** removed, and the refusal says how
//!   many;
//! * a renamed folder takes its **hosts** and its **sub-folders** with it;
//! * a host is **moved** into a folder and out of every folder;
//! * a host is **renamed**, and a name that is taken is refused;
//! * a **refusal writes nothing**: the file is byte for byte what it was.

use emuterra_session::bookmarks::{normalise_folder, Bookmark, BookmarkStore};
use emuterra_session::hosts::{host_browser, SidebarSource};

/// A directory the test owns.
fn dir(tag: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(&format!("emuterra-tree-store-{tag}-"))
        .tempdir()
        .expect("a directory")
}

/// The store over a directory.
fn store(dir: &std::path::Path) -> BookmarkStore {
    BookmarkStore::with_settings(dir.join("bookmarks.toml"), dir.join("settings.toml"))
}

/// A bookmark in a folder.
fn bookmark(name: &str, group: &str) -> Bookmark {
    Bookmark {
        name: name.to_string(),
        hostname: "192.0.2.10".to_string(),
        group: (!group.is_empty()).then(|| group.to_string()),
        ..Default::default()
    }
}

/// An **empty folder** is written down, and it shows in the tree.
#[test]
fn an_empty_folder_is_written_down_and_shows_in_the_tree() {
    let d = dir("empty");
    let s = store(d.path());
    s.ensure_folder("PROD").expect("a folder");

    let folders = s.folders().expect("the folders");
    assert_eq!(folders.len(), 1, "the folder is written down: {folders:?}");
    assert_eq!(normalise_folder(&folders[0].path), "PROD");

    // The **tree** shows it — the sidebar is the visible proof.
    let config = d.path().join("config");
    std::fs::write(&config, "").expect("an empty config");
    let browser = host_browser(
        &config,
        &d.path().join("bookmarks.toml"),
        SidebarSource::Bookmarks,
    );
    assert!(
        browser.groups.iter().any(|g| g.path == "PROD"),
        "the folder is in the tree: {:?}",
        browser.groups
    );
    assert!(
        browser.groups.iter().all(|g| g.hosts.is_empty()),
        "and it holds no host"
    );
}

/// A folder that holds hosts is **not** removed, and nothing is written.
#[test]
fn a_folder_that_holds_hosts_is_not_removed() {
    let d = dir("full");
    let s = store(d.path());
    s.upsert(bookmark("web-1", "PROD")).expect("a bookmark");
    let before = std::fs::read(d.path().join("bookmarks.toml")).unwrap_or_default();

    let e = s.remove_folder("PROD").expect_err("the removal is refused");
    assert!(
        e.to_string().contains("1 host"),
        "the refusal says how many: {e}"
    );
    assert_eq!(
        std::fs::read(d.path().join("bookmarks.toml")).unwrap_or_default(),
        before,
        "and nothing was written"
    );
}

/// A renamed folder takes its **hosts** and its **sub-folders** with it.
#[test]
fn a_renamed_folder_takes_its_hosts_with_it() {
    let d = dir("rename");
    let s = store(d.path());
    s.upsert(bookmark("web-1", "PROD")).expect("a bookmark");
    s.upsert(bookmark("db-1", "PROD/db")).expect("a bookmark");
    s.ensure_folder("PROD/old").expect("a folder");

    s.rename_folder("PROD", "STAGING").expect("the rename");

    let all = s.load().expect("the bookmarks");
    assert_eq!(
        all.iter()
            .find(|b| b.name == "web-1")
            .and_then(|b| b.group.clone()),
        Some("STAGING".to_string()),
        "the host moved with the folder"
    );
    assert_eq!(
        all.iter()
            .find(|b| b.name == "db-1")
            .and_then(|b| b.group.clone()),
        Some("STAGING/db".to_string()),
        "and the host in the sub-folder moved with it"
    );
    let folders = s.folders().expect("the folders");
    assert!(
        folders.iter().any(|f| f.path == "STAGING/old"),
        "the sub-folder moved too: {folders:?}"
    );
}

/// A host is **moved** into a folder and out of every folder.
#[test]
fn a_host_is_moved_into_a_folder_and_out_of_it() {
    let d = dir("move");
    let s = store(d.path());
    s.upsert(bookmark("web-1", "PROD")).expect("a bookmark");

    s.move_bookmark("web-1", Some("STAGING")).expect("the move");
    assert_eq!(
        s.load().expect("the bookmarks")[0].group.as_deref(),
        Some("STAGING")
    );

    s.move_bookmark("web-1", None).expect("the move out");
    assert_eq!(s.load().expect("the bookmarks")[0].group, None);
}

/// A host is **renamed**, and a name that is taken is refused.
#[test]
fn a_host_is_renamed_and_a_taken_name_is_refused() {
    let d = dir("rename-host");
    let s = store(d.path());
    s.upsert(bookmark("web-1", "PROD")).expect("a bookmark");
    s.upsert(bookmark("db-1", "PROD")).expect("a bookmark");

    s.rename_bookmark("web-1", "web-2").expect("the rename");
    let names: Vec<String> = s
        .load()
        .expect("the bookmarks")
        .iter()
        .map(|b| b.name.clone())
        .collect();
    assert!(names.contains(&"web-2".to_string()), "{names:?}");

    let before = std::fs::read(d.path().join("bookmarks.toml")).unwrap_or_default();
    let e = s
        .rename_bookmark("web-2", "db-1")
        .expect_err("the rename is refused");
    assert!(e.to_string().contains("db-1"), "the refusal names it: {e}");
    assert_eq!(
        std::fs::read(d.path().join("bookmarks.toml")).unwrap_or_default(),
        before,
        "and nothing was written"
    );
}

/// A **copy** keeps everything the original carries.
#[test]
fn a_copy_keeps_everything_the_original_carries() {
    let d = dir("copy");
    let s = store(d.path());
    let mut b = bookmark("web-1", "PROD");
    b.user = "deploy".to_string();
    b.port = 2222;
    b.note = "the lab machine".to_string();
    s.upsert(b).expect("a bookmark");

    s.duplicate_bookmark("web-1", "web-1-copy")
        .expect("the copy");
    let all = s.load().expect("the bookmarks");
    let copy = all
        .iter()
        .find(|b| b.name == "web-1-copy")
        .expect("the copy");
    assert_eq!(copy.hostname, "192.0.2.10", "the host");
    assert_eq!(copy.user, "deploy", "the user");
    assert_eq!(copy.port, 2222, "the port");
    assert_eq!(copy.group.as_deref(), Some("PROD"), "the folder");
    assert_eq!(copy.note, "the lab machine", "and the note");
}
