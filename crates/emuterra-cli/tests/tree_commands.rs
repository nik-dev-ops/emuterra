//! The **tree's own commands**: `emt folder add|rm|rename|ls` and
//! `emt bookmark mv|rename|cp`.
//!
//! ## What this file is for
//!
//! The window's tree menu can create a folder, rename one, remove one, rename
//! a host, move a host and copy one; the shell has to be able to do the same,
//! over the same store and with the same refusals.
//!
//! ## The refusals, and they are the **store's**
//!
//! * A folder that holds hosts is **not** removed — the refusal says how many
//!   hosts are in it, and the file is **byte for byte** what it was.
//! * A name that is **taken** is not renamed over.
//! * A bookmark that is not there is **not found** (exit `5`).
//!
//! ## No real file
//!
//! Every test writes its own `bookmarks.toml` in a temporary directory.

use std::path::PathBuf;
use std::process::Output;

/// The paths every test passes in: `bookmarks.toml` and `settings.toml` in the
/// same temporary directory.
struct Store {
    _d: tempfile::TempDir,
    bookmarks: PathBuf,
    settings: PathBuf,
}

impl Store {
    fn new() -> Store {
        let d = tempfile::tempdir().unwrap();
        Store {
            bookmarks: d.path().join("bookmarks.toml"),
            settings: d.path().join("settings.toml"),
            _d: d,
        }
    }

    fn run(&self, rest: &[&str]) -> Output {
        let mut v: Vec<String> = rest.iter().map(|s| (*s).to_string()).collect();
        v.push("--bookmarks".into());
        v.push(self.bookmarks.display().to_string());
        v.push("--config".into());
        v.push(self.settings.display().to_string());
        let r: Vec<&str> = v.iter().map(String::as_str).collect();
        run(&r)
    }

    /// The **bytes** of the bookmarks file.
    fn bytes(&self) -> Vec<u8> {
        std::fs::read(&self.bookmarks).unwrap_or_default()
    }

    /// The bookmarks, as the store reads them.
    fn bookmarks(&self) -> Vec<emuterra_session::bookmarks::Bookmark> {
        emuterra_session::bookmarks::BookmarkStore::with_settings(
            self.bookmarks.clone(),
            self.settings.clone(),
        )
        .load()
        .expect("the bookmarks")
    }

    /// Writes a bookmark, so a test has something to move.
    fn with_a_host(&self, name: &str, group: &str) -> &Self {
        emuterra_session::bookmarks::BookmarkStore::with_settings(
            self.bookmarks.clone(),
            self.settings.clone(),
        )
        .upsert(emuterra_session::bookmarks::Bookmark {
            name: name.to_string(),
            hostname: "192.0.2.10".to_string(),
            user: "deploy".to_string(),
            port: 2222,
            group: (!group.is_empty()).then(|| group.to_string()),
            ..Default::default()
        })
        .expect("a bookmark");
        self
    }
}

fn run(args: &[&str]) -> Output {
    crate::test_profile::cli()
        .args(args)
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap_or(-1)
}

// ---------------------------------------------------------------------------
// The folders
// ---------------------------------------------------------------------------

/// A folder is created — even one that holds no host — and it is listed.
#[test]
fn a_folder_is_created_and_listed() {
    let s = Store::new();
    let o = s.run(&["folder", "add", "PROD"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    assert!(stdout(&o).contains("PROD"), "{}", stdout(&o));

    let o = s.run(&["folder", "ls"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    assert!(stdout(&o).contains("PROD"), "{}", stdout(&o));
}

/// A folder that holds hosts is **not** removed, and the refusal says how
/// many — and the file is **byte for byte** what it was.
#[test]
fn a_folder_that_holds_hosts_is_not_removed() {
    let s = Store::new();
    s.with_a_host("web-1", "PROD");
    let before = s.bytes();

    let o = s.run(&["folder", "rm", "PROD"]);
    assert_ne!(code(&o), 0, "the removal was refused");
    let err = stderr(&o);
    assert!(err.contains("1 host"), "the refusal says how many: {err}");
    assert_eq!(s.bytes(), before, "and nothing was written");
}

/// An **empty** folder is removed.
#[test]
fn an_empty_folder_is_removed() {
    let s = Store::new();
    let o = s.run(&["folder", "add", "PROD"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));

    let o = s.run(&["folder", "rm", "PROD"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let o = s.run(&["folder", "ls"]);
    assert!(
        !stdout(&o).contains("PROD"),
        "the folder is gone: {}",
        stdout(&o)
    );
}

/// Removing a folder that is not there is a fault (exit 5), and
/// adding one that is there says so instead of "created" twice.
#[test]
fn a_missing_folder_is_not_found_and_an_existing_one_is_not_created_twice() {
    let s = Store::new();
    let o = s.run(&["folder", "rm", "ghost"]);
    assert_eq!(code(&o), 5, "stderr: {}", stderr(&o));
    assert!(stderr(&o).contains("no such folder"), "{}", stderr(&o));

    let o = s.run(&["folder", "add", "prod"]);
    assert!(stdout(&o).contains("created"), "{}", stdout(&o));
    let o = s.run(&["folder", "add", "prod"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    assert!(stdout(&o).contains("already exists"), "{}", stdout(&o));
    assert!(!stdout(&o).contains("created"), "{}", stdout(&o));
}

/// A renamed folder takes its **hosts** with it.
#[test]
fn a_renamed_folder_takes_its_hosts_with_it() {
    let s = Store::new();
    s.with_a_host("web-1", "PROD");

    let o = s.run(&["folder", "rename", "PROD", "STAGING"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let bookmarks = s.bookmarks();
    assert_eq!(
        bookmarks[0].group.as_deref(),
        Some("STAGING"),
        "the host moved with the folder: {bookmarks:?}"
    );
}

// ---------------------------------------------------------------------------
// The bookmarks
// ---------------------------------------------------------------------------

/// A bookmark is **moved** into a folder, and out of every folder.
#[test]
fn a_bookmark_is_moved_into_a_folder_and_out_of_it() {
    let s = Store::new();
    s.with_a_host("web-1", "PROD");

    let o = s.run(&["bookmark", "mv", "web-1", "--to", "STAGING"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    assert_eq!(
        s.bookmarks()[0].group.as_deref(),
        Some("STAGING"),
        "the folder is written down"
    );

    let o = s.run(&["bookmark", "mv", "web-1", "--to", ""]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    assert_eq!(
        s.bookmarks()[0].group,
        None,
        "and an empty folder takes the host to the top of the tree"
    );
}

/// A bookmark is **renamed**, and a name that is taken is refused.
#[test]
fn a_bookmark_is_renamed_and_a_taken_name_is_refused() {
    let s = Store::new();
    s.with_a_host("web-1", "PROD");
    s.with_a_host("db-1", "PROD");

    let o = s.run(&["bookmark", "rename", "web-1", "web-2"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let names: Vec<String> = s.bookmarks().iter().map(|b| b.name.clone()).collect();
    assert!(names.contains(&"web-2".to_string()), "{names:?}");

    let before = s.bytes();
    let o = s.run(&["bookmark", "rename", "web-2", "db-1"]);
    assert_ne!(code(&o), 0, "the rename was refused");
    assert_eq!(s.bytes(), before, "and nothing was written");
}

/// A bookmark is **copied**, and the copy keeps the host, the user and the
/// folder.
#[test]
fn a_bookmark_is_copied() {
    let s = Store::new();
    s.with_a_host("web-1", "PROD");

    let o = s.run(&["bookmark", "cp", "web-1", "web-1-copy"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let copy = s
        .bookmarks()
        .into_iter()
        .find(|b| b.name == "web-1-copy")
        .expect("the copy is there");
    assert_eq!(copy.hostname, "192.0.2.10", "the host");
    assert_eq!(copy.user, "deploy", "the user");
    assert_eq!(copy.port, 2222, "the port");
    assert_eq!(copy.group.as_deref(), Some("PROD"), "the folder");
}

/// A bookmark that is not there is **not found** — exit `5`, the same code
/// `bookmark rm` gives.
#[test]
fn a_bookmark_that_is_not_there_is_not_found() {
    let s = Store::new();
    let o = s.run(&["bookmark", "mv", "web-1", "--to", "PROD"]);
    assert_eq!(code(&o), 5, "stderr: {}", stderr(&o));
}

// ---------------------------------------------------------------------------
// The drop in the sidebar, from the shell
// ---------------------------------------------------------------------------

/// A bookmark is put **beside** another one — the reorder of a drop — and it
/// takes that bookmark's folder.
#[test]
fn a_bookmark_is_moved_beside_another_in_its_folder() {
    let s = Store::new();
    s.with_a_host("web-1", "PROD")
        .with_a_host("web-2", "PROD")
        .with_a_host("lab-1", "STAGING");

    let o = s.run(&["bookmark", "mv", "lab-1", "--before", "web-2"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let all = s.bookmarks();
    let order: Vec<_> = all.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(order, ["web-1", "lab-1", "web-2"]);
    assert_eq!(all[1].group.as_deref(), Some("PROD"));

    let o = s.run(&["bookmark", "mv", "web-1", "--after", "web-2"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let order: Vec<_> = s.bookmarks().iter().map(|b| b.name.clone()).collect();
    assert_eq!(order, ["lab-1", "web-2", "web-1"]);
}

/// `--to`, `--before` and `--after` are three ways to say one thing: asking
/// for two, or none, is a usage error and writes nothing.
#[test]
fn a_move_needs_exactly_one_destination() {
    let s = Store::new();
    s.with_a_host("web-1", "PROD").with_a_host("web-2", "PROD");
    let before = s.bytes();
    for args in [
        &["bookmark", "mv", "web-1"][..],
        &["bookmark", "mv", "web-1", "--to", "X", "--before", "web-2"][..],
        &[
            "bookmark", "mv", "web-1", "--before", "web-2", "--after", "web-2",
        ][..],
    ] {
        let o = s.run(args);
        assert_ne!(code(&o), 0, "{args:?} must be refused");
    }
    assert_eq!(s.bytes(), before);
}

/// A bookmark that is not there is **not found** (exit 5), on either side.
#[test]
fn a_move_beside_a_missing_bookmark_is_not_found() {
    let s = Store::new();
    s.with_a_host("web-1", "PROD");
    let before = s.bytes();
    let o = s.run(&["bookmark", "mv", "web-1", "--after", "ghost"]);
    assert_eq!(code(&o), 5, "stderr: {}", stderr(&o));
    assert_eq!(s.bytes(), before);
}

/// A folder goes into another folder with its hosts, and **never** into
/// itself or one of its own sub-folders.
#[test]
fn a_folder_is_moved_into_a_folder_and_never_into_itself() {
    let s = Store::new();
    s.with_a_host("web-1", "PROD")
        .with_a_host("db-1", "PROD/db")
        .with_a_host("lab-1", "STAGING");

    let before = s.bytes();
    for target in ["PROD", "PROD/db"] {
        let o = s.run(&["folder", "mv", "PROD", "--to", target]);
        assert_ne!(code(&o), 0, "PROD into {target} is a cycle");
        assert!(
            stderr(&o).contains("inside it") || stderr(&o).contains("cannot go"),
            "{}",
            stderr(&o)
        );
    }
    assert_eq!(s.bytes(), before, "a refusal writes nothing");

    let o = s.run(&["folder", "mv", "PROD", "--to", "STAGING"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let groups: Vec<_> = s
        .bookmarks()
        .iter()
        .map(|b| b.group.clone().unwrap_or_default())
        .collect();
    assert_eq!(groups, ["STAGING/PROD", "STAGING/PROD/db", "STAGING"]);

    let o = s.run(&["folder", "mv", "STAGING/PROD", "--to", ""]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    assert_eq!(s.bookmarks()[0].group.as_deref(), Some("PROD"));
}

/// A folder is put **beside** another one (`folder mv --before/--after`), and
/// the order is what `folder ls`-independent readers of the tree see: the
/// `[[folder]]` entries in the new order.
#[test]
fn a_folder_is_moved_beside_another_folder() {
    let s = Store::new();
    s.with_a_host("web-1", "PROD")
        .with_a_host("lab-1", "STAGING")
        .with_a_host("db-1", "PROD/db");
    let order = |s: &Store| {
        let store = emuterra_session::bookmarks::BookmarkStore::with_settings(
            s.bookmarks.clone(),
            s.settings.clone(),
        );
        emuterra_session::bookmarks::folder_children(
            &store.load().unwrap(),
            &store.folders().unwrap(),
            None,
        )
    };
    assert_eq!(order(&s), ["PROD", "STAGING"]);
    let o = s.run(&["folder", "mv", "STAGING", "--before", "PROD"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    assert_eq!(order(&s), ["STAGING", "PROD"]);
    // A sub-folder placed after a root folder becomes a root, with its host.
    let o = s.run(&["folder", "mv", "PROD/db", "--after", "PROD"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    assert_eq!(order(&s), ["STAGING", "PROD", "db"]);
    assert!(s
        .bookmarks()
        .iter()
        .any(|b| b.name == "db-1" && b.group.as_deref() == Some("db")));
    // Two destinations are a usage error and write nothing.
    let before = s.bytes();
    let o = s.run(&["folder", "mv", "db", "--to", "PROD", "--before", "STAGING"]);
    assert_ne!(code(&o), 0);
    assert_eq!(s.bytes(), before);
}
