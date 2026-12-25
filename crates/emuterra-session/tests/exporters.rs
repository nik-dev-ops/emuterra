//! The **exporters** — the seven formats, the folder tree and the round
//! trips.
//!
//! ## What this file is
//!
//! The **model**'s own tests: every format is fed the **same** set and the
//! test says what that format carries. The round trips are here too, because
//! "a file we can import again" is a claim about the **file** and not about a
//! function:
//!
//! * the **native** format → [`emuterra_session::exporters::native`] → the
//!   **same** bookmarks and the **same** tree, empty folders included;
//!
//! ## The fixtures are written by hand
//!
//! RFC 5737's addresses (`192.0.2.0/24`) and example names (`web-1`,
//! `db-1`). No real host is in this repository — and the marker
//! `MARKER-SECRET-123` is the password every test uses, so a leak of a
//! password into a file that is not supposed to hold one is visible.

use emuterra_session::bookmarks::{Bookmark, BookmarkStore};
use emuterra_session::exporters::native;
use emuterra_session::exporters::{
    csv, export_set, json, mremoteng, mxtsessions, putty, xlsx, ExportFormat, ExportPassword,
    ExportScope, ExportSet, RenderOptions,
};
use emuterra_session::importers::csv::{csv_imported, CsvMapping};
use emuterra_session::importers::putty::{putty_candidates, RegFileSessions};

/// The password every test uses.
const MARKER: &str = "MARKER-SECRET-123";

fn dir(tag: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(&format!("emuterra-export-{tag}-"))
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
        user: "root".to_string(),
        port: 22,
        group: Some(group.to_string()),
        ..Default::default()
    }
}

/// The set: two folders (one **empty**), two hosts and one host in no folder.
fn the_set() -> ExportSet {
    let mut set = ExportSet::default();
    set.push_folder(emuterra_session::exporters::ExportFolder {
        path: "PROD".to_string(),
        identity_file: Some("~/.ssh/team".to_string()),
        generate: false,
    });
    set.push_folder(emuterra_session::exporters::ExportFolder::plain("PROD/db"));
    set.push_folder(emuterra_session::exporters::ExportFolder::plain("EMPTY"));
    set.hosts.push(emuterra_session::exporters::ExportHost {
        bookmark: bookmark("web-1", "PROD"),
        hostname: "192.0.2.10".to_string(),
        port: 22,
        user: "root".to_string(),
        password_key: Some("v1/root@192.0.2.10:22".to_string()),
        password: Some(ExportPassword::new(MARKER)),
    });
    set.hosts.push(emuterra_session::exporters::ExportHost {
        bookmark: bookmark("db-1", "PROD/db"),
        hostname: "192.0.2.11".to_string(),
        port: 2222,
        user: "admin".to_string(),
        password_key: None,
        password: None,
    });
    set.hosts.push(emuterra_session::exporters::ExportHost {
        bookmark: bookmark("local-1", ""),
        hostname: "192.0.2.12".to_string(),
        port: 22,
        user: "root".to_string(),
        password_key: None,
        password: None,
    });
    set
}

// ── the formats ─────────────────────────────────────────────────────────────

#[test]
fn every_format_is_named_and_parsed() {
    for f in ExportFormat::ALL {
        assert_eq!(ExportFormat::parse(f.name()), Some(*f));
    }
    assert_eq!(ExportFormat::parse("JSON"), Some(ExportFormat::Json));
    assert_eq!(ExportFormat::parse("nope"), None);
}

#[test]
fn the_json_carries_the_tree_nested_and_the_hosts_in_it() {
    let set = the_set();
    let text = String::from_utf8(json::render(&set, false)).expect("utf-8");
    let doc: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(doc["format"], "emuterra-sessions");
    let prod = &doc["folders"][0];
    assert_eq!(prod["name"], "PROD");
    assert_eq!(prod["identity_file"], "~/.ssh/team");
    assert_eq!(prod["folders"][0]["name"], "db");
    assert_eq!(prod["hosts"][0]["name"], "web-1");
    assert_eq!(prod["folders"][0]["hosts"][0]["name"], "db-1");
    // The **empty** folder is here too — the tree is the whole tree.
    let empty: Vec<&serde_json::Value> = doc["folders"]
        .as_array()
        .expect("folders")
        .iter()
        .filter(|f| f["name"] == "EMPTY")
        .collect();
    assert_eq!(empty.len(), 1, "the empty folder is in the file: {text}");
}

#[test]
fn the_json_has_no_password_unless_it_was_asked_for() {
    let set = the_set();
    let without = String::from_utf8(json::render(&set, false)).expect("utf-8");
    assert!(!without.contains(MARKER), "the password is not in the file");
    let with = String::from_utf8(json::render(&set, true)).expect("utf-8");
    assert!(with.contains(MARKER), "the password is in the file");
}

#[test]
fn the_csv_carries_the_folder_as_a_column_with_the_full_path() {
    let set = the_set();
    let text = csv::render(&set, false);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "name,host,port,user,folder,identity_file,note");
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("db-1,192.0.2.11,2222,admin,PROD/db,")),
        "the nested folder is the whole path: {text}"
    );
    assert!(!text.contains(MARKER), "the password is not in the file");
    let with = csv::render(&set, true);
    assert!(with.contains("password"), "the column is there");
    assert!(with.contains(MARKER));
}

#[test]
fn the_csv_reads_back_as_the_same_candidates() {
    let set = the_set();
    let text = csv::render(&set, false);
    let mapping = CsvMapping::guess(&emuterra_session::importers::csv::csv_header(&text));
    let imported = csv_imported(&text, &mapping).expect("the csv is read");
    let names: Vec<&str> = imported
        .candidates
        .iter()
        .map(|c| c.alias.as_str())
        .collect();
    assert_eq!(names, ["web-1", "db-1", "local-1"]);
    let db = imported
        .candidates
        .iter()
        .find(|c| c.alias == "db-1")
        .expect("db-1");
    assert_eq!(db.group.as_deref(), Some("PROD/db"));
    assert_eq!(db.hostname, "192.0.2.11");
    assert_eq!(db.port, 2222);
}

#[test]
fn the_excel_file_is_a_zip_with_the_sheet_in_it() {
    let set = the_set();
    let bytes = xlsx::render(&set, false);
    assert_eq!(&bytes[..4], b"PK\x03\x04", "it is a zip");
    // The five parts are in the archive, by name.
    for part in xlsx::PARTS {
        let needle = part.as_bytes();
        assert!(
            bytes.windows(needle.len()).any(|w| w == needle),
            "the archive holds {part}"
        );
    }
    let sheet = xlsx::sheet_xml(&set, false);
    assert!(sheet.contains("<sheetData>"), "{sheet}");
    assert!(sheet.contains("PROD/db"), "the folder is in the sheet");
    assert!(!sheet.contains(MARKER), "the password is not in the file");
}

#[test]
fn the_mxtsessions_file_has_a_section_per_folder_and_no_password() {
    let set = the_set();
    let text = mxtsessions::render(&set);
    assert!(text.contains("[Bookmarks]"), "{text}");
    assert!(text.contains("SubRep=PROD"), "{text}");
    assert!(
        text.contains("SubRep=PROD\\db"),
        "the folder is nested: {text}"
    );
    assert!(!text.contains(MARKER), "no password field is exported");
}

#[test]
fn the_putty_file_is_a_registry_file_and_reads_back() {
    let set = the_set();
    let bytes = putty::render(&set);
    assert_eq!(&bytes[..2], &[0xFF, 0xFE], "UTF-16LE with a mark");
    let (units, _) = bytes[2..].as_chunks::<2>();
    let text = String::from_utf16_lossy(
        &units
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect::<Vec<u16>>(),
    );
    assert!(text.contains("SimonTatham\\PuTTY\\Sessions"), "{text}");
    assert!(!text.contains(MARKER), "PuTTY stores no passwords");

    let d = dir("putty");
    let path = d.path().join("sessions.reg");
    std::fs::write(&path, &bytes).expect("write");
    let imported = putty_candidates(&RegFileSessions::new(path)).expect("the sessions are read");
    let names: Vec<&str> = imported
        .candidates
        .iter()
        .map(|c| c.alias.as_str())
        .collect();
    assert_eq!(names, ["web-1", "db-1", "local-1"], "the same hosts");
    let db = imported
        .candidates
        .iter()
        .find(|c| c.alias == "db-1")
        .expect("db-1");
    assert_eq!(
        db.group.as_deref(),
        Some("PROD/db"),
        "the folder is the prefix of the name, read back as the folder"
    );
    assert_eq!(db.port, 2222);
}

#[test]
fn the_mremoteng_file_is_xml_with_a_container_per_folder() {
    let set = the_set();
    // The **cipher** is not in this crate — it is `emuterra-core`'s, because
    // an AEAD in the crate the fast CLI reads its settings with would put it
    // into every consumer's closure. The test uses a stand-in that says what
    // it encrypted, and the **real** cipher is proved in
    // `crates/emuterra-core/tests/export.rs`.
    let encrypt = |value: &str| Ok(format!("enc:{value}"));
    let text = mremoteng::render(
        &set,
        &RenderOptions {
            with_passwords: false,
            mremoteng_cipher: Some(&encrypt),
            mremoteng_protected: true,
            mremoteng_kdf_iterations: 1000,
        },
    )
    .expect("the file");
    assert!(text.contains("ConfVersion=\"2.6\""), "{text}");
    assert!(text.contains("Type=\"Container\""), "{text}");
    assert!(text.contains("Name=\"PROD\""), "{text}");
    assert!(!text.contains(MARKER), "the password is not in the file");
}

#[test]
fn the_mremoteng_file_carries_the_password_when_it_was_asked_for() {
    let set = the_set();
    let encrypt = |value: &str| Ok(format!("enc:{value}"));
    let text = mremoteng::render(
        &set,
        &RenderOptions {
            with_passwords: true,
            mremoteng_cipher: Some(&encrypt),
            mremoteng_protected: true,
            mremoteng_kdf_iterations: 1000,
        },
    )
    .expect("the file");
    assert!(text.contains("enc:MARKER-SECRET-123"), "{text}");
}

// ── the native format ───────────────────────────────────────────────────────

#[test]
fn the_native_payload_carries_the_whole_tree() {
    let set = the_set();
    let payload = native::payload(&set, true).expect("the payload");
    let back = native::parse_payload(&payload).expect("the payload is read");
    let paths: Vec<&str> = back.folders.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["PROD", "PROD/db", "EMPTY"]);
    assert_eq!(
        back.folders[0].identity_file.as_deref(),
        Some("~/.ssh/team")
    );
    assert_eq!(back.hosts.len(), 3);
    assert_eq!(
        back.hosts[0].password.as_ref().map(|p| p.expose()),
        Some(MARKER)
    );
    assert_eq!(back.hosts[1].password, None, "a host without one");
}

#[test]
fn the_native_import_rebuilds_the_very_same_tree() {
    let d = dir("native");
    let s = store(d.path());
    s.upsert(bookmark("web-1", "PROD")).expect("a bookmark");
    s.set_folder_key(
        "PROD",
        Some(emuterra_session::bookmarks::FolderKey::File(
            "~/.ssh/team".to_string(),
        )),
    )
    .expect("a folder key");

    let set = the_set();
    let payload = native::payload(&set, false).expect("the payload");
    let back = native::parse_payload(&payload).expect("read");
    let report = native::apply_tree(&s, &back, false).expect("the tree is rebuilt");
    assert_eq!(report.imported, ["db-1", "local-1"]);
    assert_eq!(
        report.skipped,
        ["web-1"],
        "a bookmark that is there is kept"
    );
    assert_eq!(report.folders_added, ["PROD/db", "EMPTY"]);

    // The tree is the same: the folder, its key and the empty folder.
    assert_eq!(
        s.folder_key("PROD").expect("read"),
        Some(emuterra_session::bookmarks::FolderKey::File(
            "~/.ssh/team".to_string()
        ))
    );
    let text = std::fs::read_to_string(&s.path).expect("the file");
    assert!(text.contains("path = \"EMPTY\""), "{text}");
    assert!(text.contains("path = \"PROD/db\""), "{text}");
    let bookmarks = s.load().expect("load");
    let names: Vec<&str> = bookmarks.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["web-1", "db-1", "local-1"]);
}

#[test]
fn a_dry_run_writes_nothing() {
    let d = dir("dry");
    let s = store(d.path());
    let set = the_set();
    let report = native::apply_tree(&s, &set, true).expect("the report");
    assert_eq!(report.imported.len(), 3);
    assert!(!s.path.exists(), "the file was not written");
}

// ── the set and the scope ───────────────────────────────────────────────────

#[test]
fn the_set_is_built_from_the_bookmarks_and_the_folders() {
    let d = dir("set");
    let s = store(d.path());
    s.upsert(bookmark("web-1", "PROD")).expect("a bookmark");
    s.upsert(bookmark("db-1", "PROD/db")).expect("a bookmark");
    let ssh_config = d.path().join("config");
    std::fs::write(&ssh_config, "").expect("a config");
    let set = export_set(&s, &ssh_config, &ExportScope::All).expect("the set");
    let names: Vec<&str> = set.hosts.iter().map(|h| h.name()).collect();
    assert_eq!(names, ["web-1", "db-1"]);
    let paths: Vec<&str> = set.folders.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["PROD", "PROD/db"]);
}

#[test]
fn a_folder_scope_narrows_the_set_to_that_folder_and_below() {
    let d = dir("scope");
    let s = store(d.path());
    s.upsert(bookmark("web-1", "PROD")).expect("a bookmark");
    s.upsert(bookmark("db-1", "PROD/db")).expect("a bookmark");
    s.upsert(bookmark("other-1", "STAGING"))
        .expect("a bookmark");
    let ssh_config = d.path().join("config");
    std::fs::write(&ssh_config, "").expect("a config");
    let set =
        export_set(&s, &ssh_config, &ExportScope::Folder("PROD".to_string())).expect("the set");
    let names: Vec<&str> = set.hosts.iter().map(|h| h.name()).collect();
    assert_eq!(
        names,
        ["web-1", "db-1"],
        "the folder and everything below it"
    );
}

#[test]
fn a_folder_that_is_not_there_is_refused_by_name() {
    let d = dir("nofolder");
    let s = store(d.path());
    let ssh_config = d.path().join("config");
    std::fs::write(&ssh_config, "").expect("a config");
    let e = export_set(&s, &ssh_config, &ExportScope::Folder("NOPE".to_string()))
        .expect_err("the folder is not there");
    let text = e.to_string();
    assert!(text.contains("NOPE"), "{text}");
}

// ── the summary ─────────────────────────────────────────────────────────────

#[test]
fn the_summary_counts_the_passwords_and_says_what_the_format_does_with_the_tree() {
    let set = the_set();
    let summary = emuterra_session::exporters::summary(ExportFormat::Csv, &set, true);
    assert_eq!(
        summary.english_counts(),
        "3 hosts, 1 with a password, 2 without"
    );
    assert!(
        summary.english_tree().contains("`folder` column"),
        "{}",
        summary.english_tree()
    );
    let notes = summary.english_notes().join(" ");
    assert!(notes.contains("plain text"), "{notes}");

    let without = emuterra_session::exporters::summary(ExportFormat::Csv, &set, false);
    assert_eq!(without.english_counts(), "3 hosts, without passwords");
}

#[test]
fn a_format_without_a_password_field_says_so() {
    let set = the_set();
    let summary = emuterra_session::exporters::summary(ExportFormat::Mxtsessions, &set, false);
    let notes = summary.english_notes().join(" ");
    assert!(notes.contains("no passwords"), "{notes}");
}
