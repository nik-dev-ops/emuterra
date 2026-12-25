//! A config file that cannot be read is **kept**, named
//! with its error, and never silently overwritten or rotated out of the backups.

use emuterra_session::bookmarks::BookmarkStore;
use emuterra_session::{ConfigError, Settings};
use std::path::{Path, PathBuf};

/// A bookmarks file the store itself wrote.
fn good() -> String {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    s.upsert(emuterra_session::bookmarks::Bookmark {
        name: "web-1".into(),
        hostname: "192.0.2.10".into(),
        ..Default::default()
    })
    .unwrap();
    std::fs::read_to_string(&s.path).unwrap()
}

fn broken_copies(dir: &Path, base: &str) -> Vec<PathBuf> {
    let prefix = format!("{base}.broken-");
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&prefix))
        })
        .collect();
    found.sort();
    found
}

#[test]
fn a_parse_error_summary_keeps_the_line_and_the_column() {
    let error = toml::from_str::<toml::Table>("schema = 1\n[ui\ntheme = 3\n")
        .unwrap_err()
        .to_string();
    let one_line = emuterra_session::broken::summarise(&error);
    assert!(!one_line.contains('\n'), "{one_line}");
    assert!(one_line.contains("line 2"), "{one_line}");
    assert!(one_line.contains("column"), "{one_line}");
}

#[test]
fn a_truncated_settings_file_is_copied_aside_before_the_page_overwrites_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let broken = "schema = 1\n[ui\ntheme = \"sol";
    std::fs::write(&path, broken).unwrap();
    let pairs = vec![("terminal.font_size".to_string(), "15".to_string())];

    // The command line's write refuses and leaves the file as it is.
    let refused = Settings::update_many(&path, &pairs).unwrap_err();
    assert!(matches!(refused, ConfigError::Parse { .. }), "{refused}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
    assert!(broken_copies(dir.path(), "settings.toml").is_empty());

    // The window's write keeps a copy first.
    let (_, kept) = Settings::update_many_recovering(&path, &pairs).expect("the write succeeds");
    let kept = kept.expect("a copy was kept");
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), broken);
    assert_eq!(broken_copies(dir.path(), "settings.toml"), vec![kept]);
    let after = Settings::load(&path).expect("the new file loads");
    assert_eq!(after.get_num("terminal.font_size"), Some(15.0));
}

#[test]
fn a_file_with_a_rejected_value_is_copied_aside_too_and_a_good_file_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let wrong = "schema = 1\n\n[terminal]\nfont_size = \"big\"\n";
    std::fs::write(&path, wrong).unwrap();
    let pairs = vec![("ui.animations".to_string(), "true".to_string())];
    let (_, kept) = Settings::update_many_recovering(&path, &pairs).unwrap();
    assert_eq!(std::fs::read_to_string(kept.expect("copy")).unwrap(), wrong);
    // The file is now whole: the next write keeps no copy.
    let (_, kept) = Settings::update_many_recovering(&path, &pairs).unwrap();
    assert!(kept.is_none());
    assert_eq!(broken_copies(dir.path(), "settings.toml").len(), 1);
}

fn store(dir: &Path) -> BookmarkStore {
    BookmarkStore::with_settings(dir.join("bookmarks.toml"), dir.join("settings.toml"))
}

#[test]
fn a_damaged_bookmarks_file_is_diagnosed_with_the_newest_good_backup() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    assert_eq!(s.damage(), None, "a missing file is not damage");
    std::fs::write(&s.path, good()).unwrap();
    assert_eq!(s.damage(), None, "a readable file is not damage");

    std::fs::write(&s.path, "schema = 1\n[[bookmark\nname = ").unwrap();
    std::fs::write(dir.path().join("bookmarks.toml.1"), "not [ toml").unwrap();
    std::fs::write(dir.path().join("bookmarks.toml.2"), good()).unwrap();
    let damage = s.damage().expect("the file is damaged");
    assert_eq!(damage.path, s.path);
    assert!(damage.why.contains("line"), "{}", damage.why);
    let (slot, backup) = damage.newest_backup.expect("a good backup exists");
    assert_eq!(
        slot, 2,
        "slot 1 does not parse, so the newest good one is 2"
    );
    assert_eq!(backup, dir.path().join("bookmarks.toml.2"));
}

#[test]
fn restore_puts_the_backup_back_and_keeps_the_damaged_file_and_every_slot() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let damaged = "schema = 1\n[[bookmark\n";
    std::fs::write(&s.path, damaged).unwrap();
    std::fs::write(dir.path().join("bookmarks.toml.1"), good()).unwrap();
    std::fs::write(
        dir.path().join("bookmarks.toml.2"),
        good().replace("web-1", "old"),
    )
    .unwrap();

    let report = s.restore_backup(None).expect("the restore works");
    assert_eq!(report.slot, 1);
    assert_eq!(
        std::fs::read_to_string(report.kept.as_ref().expect("kept")).unwrap(),
        damaged
    );
    assert_eq!(s.load().unwrap()[0].name, "web-1");
    assert_eq!(s.damage(), None);
    // Nothing was rotated: slot 2 still holds what it held.
    assert!(std::fs::read_to_string(dir.path().join("bookmarks.toml.2"))
        .unwrap()
        .contains("old"));
}

#[test]
fn restore_without_a_good_backup_says_so_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    std::fs::write(&s.path, "[[bookmark").unwrap();
    let error = s.restore_backup(None).unwrap_err().to_string();
    assert!(error.contains("no backup"), "{error}");
    assert_eq!(std::fs::read_to_string(&s.path).unwrap(), "[[bookmark");
}

#[test]
fn a_save_never_rotates_a_good_backup_out_while_the_file_is_unreadable() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = store(dir.path());
    s.backups = Some(2);
    let damaged = "schema = 1\n[[bookmark\n";
    std::fs::write(&s.path, damaged).unwrap();
    std::fs::write(dir.path().join("bookmarks.toml.1"), good()).unwrap();
    s.rotate_backups().expect("rotation does not fail");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("bookmarks.toml.1")).unwrap(),
        good(),
        "the good backup stayed in slot 1"
    );
    assert!(!dir.path().join("bookmarks.toml.2").exists());
    let kept = broken_copies(dir.path(), "bookmarks.toml");
    assert_eq!(kept.len(), 1, "the damaged file was kept aside");
    assert_eq!(std::fs::read_to_string(&kept[0]).unwrap(), damaged);
    // And a real save over the damaged file is refused, the file untouched.
    assert!(s
        .upsert(emuterra_session::bookmarks::Bookmark::default())
        .is_err());
    assert_eq!(std::fs::read_to_string(&s.path).unwrap(), damaged);
}
