//! The importers of the other programs, against the **committed fixtures**.
//!
//! The unit tests inside the modules use hand-written strings; this file uses
//! the **files**, because a file is what the person has: a file with a name, a
//! path and bytes that somebody else wrote. The two are kept apart for the
//! same reason the repository keeps its fixture apart from its example — the
//! unit test says "the parser reads this", and this file says "the importer
//! reads a file like this".
//!
//! The fixtures are **written by hand**: the addresses are RFC 5737's
//! documentation range (`192.0.2.0/24`) and the names are examples (`web-1`,
//! `db-1`). No real export file and no real host is in this repository.

use emuterra_session::bookmarks::BookmarkStore;
use emuterra_session::importers::csv::{csv_header, csv_imported, CsvMapping};
use emuterra_session::importers::putty::{putty_candidates, FileSessions, PuttyStore};
use emuterra_session::importers::{rdm::rdm_candidates, securecrt::securecrt_candidates};
use std::path::{Path, PathBuf};

/// The directory the fixtures are in.
fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("importers")
}

fn read(relative: &str) -> String {
    let path = fixtures().join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{} is there: {e}", path.display()))
}

// ── PuTTY ────────────────────────────────────────────────────────────────────

/// The sessions of the fixture directory, through the **file** store.
fn putty_fixture() -> emuterra_session::importers::Imported {
    let store = FileSessions::new(fixtures().join("putty"));
    putty_candidates(&store).expect("the sessions are read")
}

#[test]
fn the_putty_sessions_become_candidates() {
    let imported = putty_fixture();
    assert_eq!(imported.candidates.len(), 2, "{:?}", imported.candidates);
    let web = imported
        .candidates
        .iter()
        .find(|c| c.alias == "web 1")
        .expect("the session whose name is percent-encoded");
    assert_eq!(web.hostname, "192.0.2.10");
    assert_eq!(web.port, 2222);
    assert_eq!(web.user, "root");
    assert_eq!(
        web.identity_file.as_deref(),
        Some("/home/you/.ssh/id_ed25519"),
        "the private key is the bookmark's own `IdentityFile`"
    );
    assert!(
        web.note.contains("proxy 192.0.2.1:3022"),
        "the proxy is a note: {}",
        web.note
    );
}

#[test]
fn a_putty_session_that_is_not_ssh_is_skipped_with_the_reason() {
    let imported = putty_fixture();
    assert_eq!(imported.skipped.len(), 1, "{:?}", imported.skipped);
    assert_eq!(imported.skipped[0].name, "telnet-1");
    assert!(
        imported.skipped[0].reason.contains("telnet"),
        "{}",
        imported.skipped[0].reason
    );
}

#[test]
fn the_putty_store_reports_a_missing_directory_as_a_typed_fault() {
    let store = FileSessions::new(fixtures().join("nowhere"));
    let e = store.sessions().unwrap_err();
    assert!(e.to_string().contains("nowhere"), "{e}");
}

// ── RDM ──────────────────────────────────────────────────────────────────────

#[test]
fn the_rdm_file_becomes_candidates() {
    let path = fixtures().join("rdm").join("hosts.rdm");
    let imported = rdm_candidates(&read("rdm/hosts.rdm"), &path).unwrap();
    assert_eq!(imported.candidates.len(), 1, "{:?}", imported.candidates);
    let c = &imported.candidates[0];
    assert_eq!(c.alias, "web-1");
    assert_eq!(c.hostname, "192.0.2.10");
    assert_eq!(c.port, 2222);
    assert_eq!(c.user, "root");
    assert_eq!(
        c.group.as_deref(),
        Some("PROD/web"),
        "the **whole** folder path, not only its leaf"
    );
    assert_eq!(
        c.identity_file.as_deref(),
        Some("/home/you/.ssh/id_ed25519")
    );
    assert_eq!(c.note, "the web server");
    assert_eq!(
        c.origin(),
        path.display().to_string(),
        "a format with no lines gives the file and no line number"
    );
}

#[test]
fn an_rdm_connection_that_is_not_ssh_is_skipped_with_the_reason() {
    let path = fixtures().join("rdm").join("hosts.rdm");
    let imported = rdm_candidates(&read("rdm/hosts.rdm"), &path).unwrap();
    assert_eq!(imported.skipped.len(), 1);
    assert_eq!(imported.skipped[0].name, "rdp-1");
    assert!(imported.skipped[0].reason.contains("RDP"));
}

#[test]
fn the_rdm_json_export_becomes_candidates() {
    let path = fixtures().join("rdm").join("hosts.json");
    let imported = rdm_candidates(&read("rdm/hosts.json"), &path).unwrap();
    assert_eq!(imported.candidates.len(), 1, "{:?}", imported.candidates);
    assert_eq!(imported.candidates[0].alias, "db-1");
    assert_eq!(imported.candidates[0].hostname, "192.0.2.11");
    assert_eq!(imported.candidates[0].port, 22);
    assert_eq!(imported.candidates[0].user, "admin");
    assert_eq!(imported.candidates[0].group.as_deref(), Some("STAGING"));
    assert_eq!(imported.skipped.len(), 1, "the VNC connection is skipped");
    assert!(imported.skipped[0].reason.contains("VNC"));
}

#[test]
fn an_rdm_file_that_is_broken_names_the_file_and_the_line() {
    let path = fixtures().join("rdm").join("broken.rdm");
    let e = rdm_candidates(&read("rdm/broken.rdm"), &path).unwrap_err();
    let text = e.to_string();
    assert!(text.contains("broken.rdm"), "{text}");
    assert!(
        text.contains("not an XML document"),
        "the message says what happened: {text}"
    );
    // The line is **a** line: the reader says where it gave up, and an XML
    // reader gives up where the document ends, not where the tag was opened.
    let line = text
        .split("broken.rdm:")
        .nth(1)
        .and_then(|rest| rest.split(':').next())
        .and_then(|n| n.parse::<u32>().ok())
        .unwrap_or(0);
    assert!(line >= 1, "the message names a line: {text}");
}

// ── SecureCRT ───────────────────────────────────────────────────────────────

#[test]
fn the_securecrt_session_becomes_a_candidate() {
    let path = fixtures().join("securecrt").join("web-1.ini");
    let imported = securecrt_candidates(&read("securecrt/web-1.ini"), &path).unwrap();
    assert_eq!(imported.candidates.len(), 1, "{:?}", imported.candidates);
    let c = &imported.candidates[0];
    assert_eq!(c.alias, "web-1");
    assert_eq!(c.hostname, "192.0.2.10");
    assert_eq!(c.port, 2222);
    assert_eq!(c.user, "root");
    assert_eq!(c.group.as_deref(), Some("PROD"));
    assert_eq!(c.note, "the web server");
}

#[test]
fn the_securecrt_xml_export_becomes_candidates() {
    let path = fixtures().join("securecrt").join("sessions.xml");
    let imported = securecrt_candidates(&read("securecrt/sessions.xml"), &path).unwrap();
    assert_eq!(imported.candidates.len(), 1, "{:?}", imported.candidates);
    assert_eq!(imported.candidates[0].alias, "db-1");
    assert_eq!(imported.candidates[0].hostname, "192.0.2.11");
    assert_eq!(imported.candidates[0].user, "admin");
    assert_eq!(imported.candidates[0].group.as_deref(), Some("STAGING"));
    assert_eq!(imported.skipped.len(), 1);
    assert!(imported.skipped[0].reason.contains("RDP"));
}

// ── the CSV ──────────────────────────────────────────────────────────────────

#[test]
fn the_csv_becomes_candidates_under_the_guessed_mapping() {
    let text = read("csv/hosts.csv");
    let mapping = CsvMapping::guess(&csv_header(&text));
    let imported = csv_imported(&text, &mapping).unwrap();
    assert_eq!(imported.candidates.len(), 2, "{:?}", imported.candidates);
    assert_eq!(imported.candidates[0].alias, "web-1");
    assert_eq!(imported.candidates[0].hostname, "192.0.2.10");
    assert_eq!(imported.candidates[0].port, 2222);
    assert_eq!(imported.candidates[0].user, "root");
    assert_eq!(imported.candidates[0].group.as_deref(), Some("PROD"));
}

#[test]
fn the_csv_mapping_is_read_out_of_a_specification() {
    let text = read("csv/hosts.csv");
    let mapping = CsvMapping::parse("host=2,port=3", &csv_header(&text)).unwrap();
    let imported = csv_imported(&text, &mapping).unwrap();
    assert_eq!(imported.candidates.len(), 2);
    assert_eq!(imported.candidates[0].hostname, "192.0.2.10");
    assert_eq!(imported.candidates[0].port, 2222);
    assert_eq!(imported.candidates[0].user, "", "the user is not mapped");
}

// ── the import itself ───────────────────────────────────────────────────────

/// A host from another program becomes a bookmark that carries the **values**.
///
/// The difference from the config's import is the whole point: a config
/// import writes a **pointer** and copies nothing, and a host that lives in
/// PuTTY has no config to point at.
#[test]
fn an_imported_host_carries_the_values_and_not_a_pointer() {
    let d = tempfile::tempdir().unwrap();
    let store = BookmarkStore::with_settings(
        d.path().join("bookmarks.toml"),
        d.path().join("settings.toml"),
    );
    let imported = putty_fixture();
    let aliases = vec!["web 1".to_string()];

    let created =
        emuterra_session::import::import_external(&store, &imported.candidates, &aliases, None)
            .expect("the import passes");

    assert_eq!(created.len(), 1);
    let b = &created[0];
    assert_eq!(b.name, "web 1");
    assert_eq!(b.hostname, "192.0.2.10");
    assert_eq!(b.port, 2222);
    assert_eq!(b.user, "root");
    assert_eq!(
        b.identity_file.as_deref(),
        Some("/home/you/.ssh/id_ed25519")
    );
    assert!(b.note.contains("proxy"), "{}", b.note);
    assert_eq!(b.alias, None, "there is no config alias behind this host");
    assert!(
        !b.is_alias_only(),
        "a bookmark that carries values is not a pointer"
    );
}

/// The same import twice changes nothing the second time.
#[test]
fn importing_the_same_host_twice_changes_nothing() {
    let d = tempfile::tempdir().unwrap();
    let store = BookmarkStore::with_settings(
        d.path().join("bookmarks.toml"),
        d.path().join("settings.toml"),
    );
    let imported = putty_fixture();
    let aliases = vec!["web 1".to_string()];
    emuterra_session::import::import_external(&store, &imported.candidates, &aliases, None)
        .unwrap();
    let after_first = std::fs::read_to_string(&store.path).unwrap();

    // The second import has to see that the host is already there — the flag
    // is what the importer sets, and this is the rule that reads it.
    let existing = store.load().unwrap();
    let mut candidates = imported.candidates.clone();
    emuterra_session::import::mark_imported(&mut candidates, &existing);
    let created =
        emuterra_session::import::import_external(&store, &candidates, &aliases, None).unwrap();

    assert!(created.is_empty(), "nothing is created the second time");
    assert_eq!(
        std::fs::read_to_string(&store.path).unwrap(),
        after_first,
        "the file is byte for byte what it was"
    );
}

// PuTTY sessions from the real Windows registry ──────
//
// The `#[cfg(windows)]` registry reader (`RegistrySessions`) is the half the
// file/round-trip tests never exercise. This test writes three **test-only**
// sessions under `HKCU\Software\SimonTatham\PuTTY\Sessions\emuterra-test-*`,
// imports them through the product's own reader and the shared import path,
// verifies the bookmarks, and removes the test keys again — a person's own
// sessions are read but never written, renamed or deleted.
//
// Ignored by default because it touches the real registry (the same reason the
// keychain probe is ignored); run it with:
//   cargo test -p emuterra-session --test integration the_putty_registry -- --ignored
#[cfg(windows)]
mod the_putty_registry_import_on_windows {
    use emuterra_session::bookmarks::BookmarkStore;
    use emuterra_session::importers::putty::{putty_candidates, RegistrySessions};
    use std::path::PathBuf;
    use winreg::enums::{HKEY_CURRENT_USER, REG_CREATED_NEW_KEY};
    use winreg::RegKey;

    const SESSIONS: &str = r"Software\SimonTatham\PuTTY\Sessions";

    // (registry key name, hostname, port, user). All namespaced emuterra-test-*
    // so they cannot collide with a person's own session. The third name carries
    // a percent-encoded slash (%2F) the way PuTTY writes a '/' in a session name.
    const TEST_KEYS: &[(&str, &str, u32, &str)] = &[
        ("emuterra-test-alpha", "203.0.113.50", 22, "alice"),
        ("emuterra-test with space", "203.0.113.51", 2222, "bob"),
        ("emuterra-test%2Fslash", "203.0.113.52", 22, "carol"),
    ];

    // Removes the test keys even if an assertion panics, so a red run never
    // leaves a test session behind in the person's registry.
    struct Cleanup {
        created_parent: bool,
    }
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            if let Ok(sessions) = hkcu.open_subkey(SESSIONS) {
                for (name, _, _, _) in TEST_KEYS {
                    let _ = sessions.delete_subkey_all(name);
                }
                // If this test created the Sessions key and nothing else lives
                // in it now, take it away again — leave no trace.
                if self.created_parent && sessions.enum_keys().count() == 0 {
                    let _ = hkcu.delete_subkey(SESSIONS);
                }
            }
        }
    }

    #[test]
    #[ignore = "writes emuterra-test-* keys to the real HKCU PuTTY Sessions and removes them"]
    fn the_registry_sessions_import_as_bookmarks_and_the_test_keys_are_removed() {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (sessions, disposition) = hkcu
            .create_subkey(SESSIONS)
            .expect("the Sessions key opens");
        let _cleanup = Cleanup {
            created_parent: disposition == REG_CREATED_NEW_KEY,
        };

        // Write the three test sessions — and only these keys.
        for (name, host, port, user) in TEST_KEYS {
            let (sub, _) = sessions.create_subkey(name).expect("a test session key");
            sub.set_value("HostName", &host.to_string()).unwrap();
            sub.set_value("PortNumber", port).unwrap();
            sub.set_value("UserName", &user.to_string()).unwrap();
            sub.set_value("Protocol", &"ssh".to_string()).unwrap();
        }

        // The product's own registry reader over the real Sessions key.
        let store = RegistrySessions {
            key: PathBuf::from(SESSIONS),
        };
        let imported = putty_candidates(&store).expect("the registry import runs");

        // Only the test candidates are asserted on; any of the person's own
        // sessions are read but never touched.
        let mine: Vec<_> = imported
            .candidates
            .iter()
            .filter(|c| {
                c.alias.starts_with("emuterra-test") || c.group.as_deref() == Some("emuterra-test")
            })
            .cloned()
            .collect();
        assert_eq!(
            mine.len(),
            3,
            "the three test sessions import; got {:?}",
            mine.iter().map(|c| c.alias.clone()).collect::<Vec<_>>()
        );

        let alpha = mine
            .iter()
            .find(|c| c.alias == "emuterra-test-alpha")
            .expect("alpha imports");
        assert_eq!(alpha.hostname, "203.0.113.50");
        assert_eq!(alpha.port, 22);
        assert_eq!(alpha.user, "alice");

        let spaced = mine
            .iter()
            .find(|c| c.alias == "emuterra-test with space")
            .expect("the space in the name survives");
        assert_eq!(spaced.hostname, "203.0.113.51");
        assert_eq!(spaced.port, 2222);
        assert_eq!(spaced.user, "bob");

        // %2F decodes to '/', which the importer reads as the folder prefix.
        let slashed = mine
            .iter()
            .find(|c| c.alias == "slash" && c.group.as_deref() == Some("emuterra-test"))
            .expect("the slash decodes and becomes the folder");
        assert_eq!(slashed.hostname, "203.0.113.52");
        assert_eq!(slashed.user, "carol");

        // The candidates become real bookmarks through the shared import path.
        let dir = tempfile::tempdir().unwrap();
        let bstore = BookmarkStore::new(dir.path().join("bookmarks.toml"));
        let aliases: Vec<String> = mine.iter().map(|c| c.alias.clone()).collect();
        let created = emuterra_session::import::import_external(&bstore, &mine, &aliases, None)
            .expect("the import writes bookmarks");
        assert_eq!(created.len(), 3, "three bookmarks are created");
        let saved = bstore.load().expect("the bookmarks read back");
        let saved_alpha = saved
            .iter()
            .find(|b| b.hostname == "203.0.113.50")
            .expect("alpha is a saved bookmark");
        assert_eq!(saved_alpha.port, 22);
        assert_eq!(saved_alpha.user, "alice");
        assert!(
            saved
                .iter()
                .any(|b| b.hostname == "203.0.113.51" && b.port == 2222),
            "the spaced session is a saved bookmark"
        );
        assert!(
            saved.iter().any(|b| b.hostname == "203.0.113.52"),
            "the slashed session is a saved bookmark"
        );

        // Drop the cleanup guard, then prove the test keys are gone.
        drop(_cleanup);
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok(sessions) = hkcu.open_subkey(SESSIONS) {
            for (name, _, _, _) in TEST_KEYS {
                assert!(
                    sessions.open_subkey(name).is_err(),
                    "the test key {name} was not removed"
                );
            }
        }
    }
}
