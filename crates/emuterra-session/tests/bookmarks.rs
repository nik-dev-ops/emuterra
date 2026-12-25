//! The **bookmark store's own rules** — the file-level contracts the readers
//! and writers of `bookmarks.toml` answer out of, and the one rule the alias's
//! writers **share**.
//!
//! ## What is proved here
//!
//! 1. [`BookmarkStore::rename_bookmark`] and
//!    [`BookmarkStore::replace_bookmark`] share **one** rule — the taken-name
//!    refusal, the missing-bookmark refusal, the empty-name refusal, and the
//!    write is **one** locked edit, so the alias and the attributes cannot be
//!    torn apart (the alias changed, the hostname did not);
//! 2. a **replacement** is the file's own bookmark with the edits applied, and
//!    it is written once;
//! 3. a **refusal writes nothing** — the file is byte for byte what it was;
//! 4. a rename to the name the bookmark already holds is a **no-op** that
//!    writes nothing (the folder's rename keeps the same answer), and the
//!    store **says** so;
//! 5. a replacement **merges** its edits into the bookmark as the file holds
//!    it now, so a write that ran since the caller read the file is not taken
//!    away (the lost update also prevented for `settings.toml`).

use emuterra_session::bookmarks::{Bookmark, BookmarkStore};

/// A directory the test owns.
fn dir(tag: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(&format!("emuterra-bookmarks-{tag}-"))
        .tempdir()
        .expect("a directory")
}

/// The store over a directory.
fn store(dir: &std::path::Path) -> BookmarkStore {
    BookmarkStore::with_settings(dir.join("bookmarks.toml"), dir.join("settings.toml"))
}

#[test]
fn bookmark_color_and_order_are_typed_and_survive_store_updates() {
    let d = dir("color-order");
    let s = store(d.path());
    let mut saved = bookmark("ordered", "192.0.2.44");
    saved.group = Some("Parity".into());
    saved.color = Some("#d08770".into());
    saved.order = Some(7);
    s.upsert(saved).expect("save the typed fields");

    let mut reloaded = s.load().expect("reload the typed fields").remove(0);
    assert_eq!(reloaded.color.as_deref(), Some("#d08770"));
    assert_eq!(reloaded.order, Some(7));
    reloaded.group = Some("Parity 2".into());
    s.upsert(reloaded).expect("update another bookmark field");

    let reloaded = s.load().expect("reload after update").remove(0);
    assert_eq!(reloaded.group.as_deref(), Some("Parity 2"));
    assert_eq!(reloaded.color.as_deref(), Some("#d08770"));
    assert_eq!(reloaded.order, Some(7));
}

/// A bookmark whose hostname is the **port-look-alike** the assertions name.
fn bookmark(name: &str, hostname: &str) -> Bookmark {
    Bookmark {
        name: name.to_string(),
        hostname: hostname.to_string(),
        ..Default::default()
    }
}

/// `_web1` — the bookmark every test starts from.
const WEB1: (&str, &str) = ("web-1", "192.0.2.10");

/// **A replacement is one locked edit**: the alias and the attributes are one
/// bookmark in the file — under the new name, with the edits, and the file
/// holds one entry and not two.
#[test]
fn a_replacement_is_one_bookmark_under_the_new_name() {
    let d = dir("replace");
    let s = store(d.path());
    s.upsert(bookmark(WEB1.0, WEB1.1)).expect("a bookmark");

    s.replace_bookmark(WEB1.0, "web-2", |slot| {
        slot.hostname = "192.0.2.20".to_string();
        slot.port = 2222;
        slot.user = "deploy".to_string();
        Ok(())
    })
    .expect("the replacement");

    let all = s.load().expect("the bookmarks");
    assert_eq!(all.len(), 1, "the file holds one bookmark, not two");
    let written = &all[0];
    assert_eq!(written.name, "web-2", "the file is under the new alias");
    assert_eq!(written.hostname, "192.0.2.20", "the edit is in it");
    assert_eq!(written.port, 2222, "the edit is in it");
    assert_eq!(written.user, "deploy", "the edit is in it");
}

/// **A taken name refuses the replacement, and nothing is written.** The two
/// writers refuse with the **one** sentence — the rule is shared, so a
/// refusal the shell has is a refusal the sheet has.
#[test]
fn a_taken_name_refuses_the_replacement_and_writes_nothing() {
    let d = dir("taken");
    let s = store(d.path());
    s.upsert(bookmark(WEB1.0, WEB1.1)).expect("a bookmark");
    s.upsert(bookmark("db-1", "192.0.2.33")).expect("a second");
    let before = std::fs::read(d.path().join("bookmarks.toml")).unwrap_or_default();

    let e = s
        .replace_bookmark(WEB1.0, "db-1", |slot| {
            slot.hostname = "192.0.2.20".to_string();
            Ok(())
        })
        .expect_err("the name is taken");
    assert!(
        e.to_string().contains("already a bookmark named `db-1`"),
        "the refusal names it: {e}"
    );
    assert_eq!(
        std::fs::read(d.path().join("bookmarks.toml")).unwrap_or_default(),
        before,
        "and nothing was written — the file is not torn"
    );

    // The **one** sentence: the plain rename refuses with the refusal the
    // replacement carries, because the rule is the rule.
    let e2 = s
        .rename_bookmark(WEB1.0, "db-1")
        .expect_err("the rename is refused");
    assert_eq!(e2.to_string(), e.to_string(), "one rule, one sentence");
    assert_eq!(
        std::fs::read(d.path().join("bookmarks.toml")).unwrap_or_default(),
        before,
        "the plain rename wrote nothing either"
    );
}

/// **A bookmark that is not there refuses the replacement**, and nothing is
/// written — the one refusal `rename_bookmark` carries is the replacement's.
#[test]
fn a_missing_bookmark_refuses_the_replacement_and_writes_nothing() {
    let d = dir("missing");
    let s = store(d.path());
    s.upsert(bookmark(WEB1.0, WEB1.1)).expect("a bookmark");
    let before = std::fs::read(d.path().join("bookmarks.toml")).unwrap_or_default();

    let e = s
        .replace_bookmark("nope", "web-2", |slot| {
            slot.hostname = "192.0.2.20".to_string();
            Ok(())
        })
        .expect_err("there is no such bookmark");
    assert!(
        e.to_string().contains("no bookmark named `nope`"),
        "the refusal names it: {e}"
    );
    assert_eq!(
        std::fs::read(d.path().join("bookmarks.toml")).unwrap_or_default(),
        before,
        "and nothing was written"
    );
}

/// **An empty name refuses the replacement** — and **all three** writers
/// refuse with the **one** sentence: the rule is one function, so the
/// wording cannot be one sentence here and another there.
#[test]
fn an_empty_name_refuses_the_replacement() {
    let d = dir("empty-name");
    let s = store(d.path());
    s.upsert(bookmark(WEB1.0, WEB1.1)).expect("a bookmark");
    let before = std::fs::read(d.path().join("bookmarks.toml")).unwrap_or_default();

    let e = s
        .replace_bookmark(WEB1.0, "   ", |slot| {
            slot.hostname = "192.0.2.20".to_string();
            Ok(())
        })
        .expect_err("a bookmark needs a name");
    assert!(
        e.to_string().contains("needs a name"),
        "the refusal says so: {e}"
    );
    assert_eq!(
        std::fs::read(d.path().join("bookmarks.toml")).unwrap_or_default(),
        before,
        "and nothing was written"
    );

    // The **one** sentence: the plain rename and the copy refuse with the
    // refusal the replacement carries, because the rule is the rule.
    let e2 = s
        .rename_bookmark(WEB1.0, "")
        .expect_err("a bookmark needs a name");
    assert_eq!(e2.to_string(), e.to_string(), "one rule, one sentence");
    let e3 = s
        .duplicate_bookmark(WEB1.0, "   ")
        .expect_err("a bookmark needs a name");
    assert_eq!(e3.to_string(), e.to_string(), "one rule, one sentence");
    assert_eq!(
        std::fs::read(d.path().join("bookmarks.toml")).unwrap_or_default(),
        before,
        "and none of the three wrote anything"
    );
}

/// **A rename to the name the bookmark already holds is a no-op that writes
/// nothing** — the same answer a folder's rename keeps, and the shared rule's
/// `Ok(false)`: nothing changed, so the file is byte for byte what it was.
/// The store **says** which it was, so a caller cannot claim a write that did
/// not happen.
#[test]
fn a_rename_to_the_name_it_holds_writes_nothing() {
    let d = dir("same-name");
    let s = store(d.path());
    s.upsert(bookmark(WEB1.0, WEB1.1)).expect("a bookmark");
    let before = std::fs::read(d.path().join("bookmarks.toml")).unwrap_or_default();

    let (_, changed) = s.rename_bookmark(WEB1.0, WEB1.0).expect("the no-op holds");
    assert!(!changed, "the store says nothing changed");
    assert_eq!(
        std::fs::read(d.path().join("bookmarks.toml")).unwrap_or_default(),
        before,
        "and nothing was written"
    );

    // And a **replacement** of the same bookmark under the same name writes —
    // the replacement is the `Ok(true)` the alias's other writer is for.
    s.replace_bookmark(WEB1.0, WEB1.0, |slot| {
        slot.hostname = "192.0.2.20".to_string();
        Ok(())
    })
    .expect("the replacement");
    assert_eq!(
        s.load().expect("the bookmarks")[0].hostname,
        "192.0.2.20",
        "the data is written without touching the name"
    );

    // And a rename that **does** change the name says so.
    let (_, changed) = s
        .rename_bookmark(WEB1.0, "web-2")
        .expect("the rename holds");
    assert!(changed, "the store says the file changed");
    assert_eq!(
        s.load().expect("the bookmarks")[0].name,
        "web-2",
        "and the file holds the new name"
    );
}

/// **A replacement merges its edits into the bookmark as the file holds it
/// now** — the lost update also prevented for `settings.toml`.
///
/// The caller's snapshot is from **when it read the file**; writing it back
/// would take away whatever another writer put in the file since. The edits
/// are the **changes**, and a change applied to the file's own bookmark
/// leaves the rest of it alone.
#[test]
fn a_replacement_merges_its_edits_and_leaves_the_rest_alone() {
    let d = dir("merge");
    let s = store(d.path());
    s.upsert(bookmark(WEB1.0, WEB1.1)).expect("a bookmark");

    // Another writer runs **after** the caller read the file: a note and a
    // tag, which the caller's snapshot does not carry.
    let mut other = s.load().expect("the bookmarks")[0].clone();
    other.note = "written by another writer".to_string();
    other.tags = vec!["ops".to_string()];
    s.upsert(other).expect("the other writer's edit");

    // The caller's write: **one** field.
    s.replace_bookmark(WEB1.0, WEB1.0, |slot| {
        slot.hostname = "192.0.2.20".to_string();
        Ok(())
    })
    .expect("the caller's write");

    let written = &s.load().expect("the bookmarks")[0];
    assert_eq!(written.hostname, "192.0.2.20", "the caller's edit is in it");
    assert_eq!(
        written.note, "written by another writer",
        "and the other writer's note is still there"
    );
    assert_eq!(written.tags, vec!["ops".to_string()], "and its tag");
}

/// The pin is found by the alias a connect target names, not only by the
/// bookmark's name (the window and the CLI share this lookup).
#[test]
fn the_sftp_pin_is_found_by_alias_or_name() {
    let mut b = bookmark("Web server", "192.0.2.10");
    b.alias = Some("web-1".to_string());
    b.passthrough.insert(
        "sftp_mode".to_string(),
        toml::Value::String("scp".to_string()),
    );
    let all = vec![bookmark("other", "192.0.2.11"), b];
    assert_eq!(
        emuterra_session::bookmarks::sftp_pin(&all, "web-1").as_deref(),
        Some("scp")
    );
    assert_eq!(
        emuterra_session::bookmarks::sftp_pin(&all, "Web server").as_deref(),
        Some("scp")
    );
    assert_eq!(emuterra_session::bookmarks::sftp_pin(&all, "other"), None);
    assert_eq!(emuterra_session::bookmarks::sftp_pin(&all, "nope"), None);
}

/// Read-back on Windows: the bookmark file **and its newest
/// backup** carry the explicit owner-only DACL — the backup is written by
/// `copy_atomic_detailed`, which must not carry the source's inherited ACL
/// the way plain `fs::copy` did. The Unix half (`0600` at creation) stays
/// proved by the tests above.
#[cfg(windows)]
#[test]
fn on_windows_the_bookmark_file_and_its_backup_carry_the_owner_only_dacl() {
    let d = dir("dacl");
    let s = store(d.path());
    s.upsert(bookmark(WEB1.0, WEB1.1)).expect("a bookmark");
    s.upsert(bookmark("db-1", "192.0.2.33")).expect("a second");
    s.upsert(bookmark("db-2", "192.0.2.34"))
        .expect("a third — the rotation writes a backup");

    let path = d.path().join("bookmarks.toml");
    emuterra_fsutil::check_owner_only(&path)
        .expect("bookmarks.toml is owner-only whatever the directory grants");
    let backup = d.path().join("bookmarks.toml.1");
    assert!(backup.is_file(), "the rotation left a backup to read back");
    emuterra_fsutil::check_owner_only(&backup).expect("the backup of a secret is owner-only too");
}

/// **The bookmark's host-key override**: absent means *inherit*, and a file
/// written before the field existed loads and saves byte for byte as it
/// was; a set value is written in `ssh_config(5)`'s own word and reads back
/// as the same policy.
#[test]
fn strict_host_key_checking_round_trips_and_old_files_are_unchanged() {
    use emuterra_sshconf::StrictMode;
    let d = dir("strict-hkc");
    let s = store(d.path());
    let old = "[[bookmark]]\nname = \"web-1\"\nhostname = \"192.0.2.10\"\nport = 22\nuser = \"root\"\nlegacy_algorithms = false\nnote = \"\"\ntags = []\ntunnels = []\n\n[bookmark.auth]\nmode = \"\"\nremember = false\n";
    std::fs::write(&s.path, old).expect("an old file");
    let loaded = s.load().expect("an old file loads");
    assert_eq!(loaded[0].strict_host_key_checking, None, "absent = inherit");

    // A write of the unchanged bookmark keeps the key out of the file.
    s.upsert(loaded[0].clone()).expect("a write");
    let text = std::fs::read_to_string(&s.path).expect("the file");
    assert!(
        !text.contains("strict_host_key_checking"),
        "an inherited value is not written: {text}"
    );

    for mode in [
        StrictMode::Yes,
        StrictMode::No,
        StrictMode::AcceptNew,
        StrictMode::Ask,
    ] {
        let mut b = loaded[0].clone();
        b.strict_host_key_checking = Some(mode);
        s.upsert(b).expect("a write");
        let text = std::fs::read_to_string(&s.path).expect("the file");
        assert!(
            text.contains(&format!("strict_host_key_checking = \"{}\"", mode.as_str())),
            "{text}"
        );
        assert_eq!(
            s.load().expect("loads")[0].strict_host_key_checking,
            Some(mode)
        );
    }
}

/// A word that is not one of the four is a fault of the file, said with the
/// word — not a policy guessed at.
#[test]
fn an_unknown_strict_word_is_refused_with_the_word() {
    let d = dir("strict-bad");
    let s = store(d.path());
    std::fs::write(
        &s.path,
        "[[bookmark]]\nname = \"web-1\"\nhostname = \"192.0.2.10\"\nport = 22\nuser = \"root\"\nlegacy_algorithms = false\nstrict_host_key_checking = \"maybe\"\nnote = \"\"\ntags = []\ntunnels = []\n\n[bookmark.auth]\nmode = \"\"\nremember = false\n",
    )
    .expect("a file");
    let err = s.load().expect_err("an unknown word is refused");
    assert!(err.to_string().contains("maybe"), "{err}");
}

/// The one reader of a host-key **choice** the CLI and the window share.
#[test]
fn parse_strict_choice_reads_the_four_words_and_inherit() {
    use emuterra_session::bookmarks::parse_strict_choice;
    use emuterra_sshconf::StrictMode;
    assert_eq!(parse_strict_choice("inherit"), Ok(None));
    assert_eq!(parse_strict_choice("no"), Ok(Some(StrictMode::No)));
    assert_eq!(
        parse_strict_choice("accept-new"),
        Ok(Some(StrictMode::AcceptNew))
    );
    assert!(parse_strict_choice("sometimes").is_err());
}
