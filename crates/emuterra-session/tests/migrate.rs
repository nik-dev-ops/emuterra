//! The config migrations — the chain from a file's own schema to this build's.
//!
//! The tests here are five:
//!
//! | Test | What it holds |
//! |---|---|
//! | `a_file_without_schema_is_v0_and_moves_to_v1` | a file without a version mark is the oldest format, and the chain brings it forward |
//! | `unknown_keys_survive_a_migration` | a key the schema does not describe is **not** lost — in the chain and in the program |
//! | `a_backup_is_written_before_the_first_write` | the bytes of the old file are kept as `<file>.v<N>.bak` |
//! | `a_newer_layout_is_still_refused` | a file of a future schema is refused, not migrated |
//! | `every_file_with_a_schema_has_a_chain` | every file that carries a schema has a chain that reaches this build's |

use std::path::{Path, PathBuf};

use emuterra_session::migrate::{self, Declared, MigrateError, Migration};
use emuterra_session::settings::Settings;

/// A committed fixture, by its path under `tests/fixtures`.
fn fixture(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(rel)
}

/// A copy of a committed fixture in a temporary directory.
///
/// **The committed fixture is never written to.** A test that migrated the
/// file in the tree would leave the next run with a fixture that is not the
/// one the test expects — and the failure would look like a broken migration
/// instead of a broken test.
fn copy_of(dir: &Path, rel: &str, name: &str) -> PathBuf {
    let bytes = std::fs::read(fixture(rel))
        .unwrap_or_else(|e| panic!("cannot read the fixture {rel}: {e}"));
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// A committed fixture, parsed as a document.
fn document(rel: &str) -> toml::Table {
    let text = std::fs::read_to_string(fixture(rel))
        .unwrap_or_else(|e| panic!("cannot read the fixture {rel}: {e}"));
    text.parse()
        .unwrap_or_else(|e| panic!("the fixture {rel} is not TOML: {e}"))
}

/// A file without a version mark is the **oldest** format, and the chain
/// brings it through both settings migrations to the version this build writes.
#[test]
fn a_file_without_schema_is_v0_and_moves_to_v3() {
    let doc = document("migrate/settings/v0.toml");

    // The file carries **no** mark at all: it is the oldest format.
    assert_eq!(
        migrate::declared(&doc),
        Declared::None,
        "a file without a `schema` line declares no version"
    );

    match migrate::migrate(&migrate::SETTINGS, &doc).expect("a v0 file migrates") {
        Migration::Changed { from, to, doc } => {
            assert_eq!(from, 0, "a file without a mark is v0");
            assert_eq!(to, 3, "and it moves to v3");
            assert_eq!(
                doc.get("schema").and_then(|v| v.as_integer()),
                Some(3),
                "the migrated document carries this build's version mark"
            );
            assert_eq!(
                doc,
                document("migrate/settings/v3.toml"),
                "the retired setting is removed and other data is unchanged"
            );
        }
        Migration::Already { .. } => panic!("a file without a mark is not at the current schema"),
    }
}

/// A file at the settings schema this build writes runs no step.
#[test]
fn a_file_at_the_current_schema_is_left_alone() {
    let doc = document("migrate/settings/v3.toml");
    assert_eq!(
        migrate::declared(&doc),
        Declared::Number(3),
        "the file declares the version this build writes"
    );
    match migrate::migrate(&migrate::SETTINGS, &doc).expect("a current file is not a fault") {
        Migration::Already { from, to } => {
            assert_eq!(from, 3);
            assert_eq!(to, 3);
        }
        Migration::Changed { .. } => panic!("a file at the current schema is not migrated"),
    }
}

/// The settings migrations remove retired values while keeping unrelated
/// settings intact.
#[test]
fn v1_settings_migration_removes_retired_settings() {
    let doc = document("migrate/settings/v1.toml");
    match migrate::migrate(&migrate::SETTINGS, &doc).expect("v1 settings migrate") {
        Migration::Changed { from, to, doc } => {
            assert_eq!((from, to), (1, 3));
            assert_eq!(doc, document("migrate/settings/v3.toml"));
        }
        Migration::Already { .. } => panic!("the v1 settings need migration"),
    }
}

/// A key the schema does not describe **survives** the migration — in the
/// chain and in the program that writes the file back.
///
/// A migration that drops it is a **reset**, not a migration.
#[test]
fn unknown_keys_survive_a_migration() {
    let doc = document("migrate/settings/v0.toml");
    let migrated = match migrate::migrate(&migrate::SETTINGS, &doc).expect("a v0 file migrates") {
        Migration::Changed { doc, .. } => doc,
        Migration::Already { .. } => panic!("a file without a mark is not at the current schema"),
    };

    // A whole name the schema does not describe.
    assert_eq!(
        migrated
            .get("links")
            .and_then(|v| v.get("host"))
            .and_then(|v| v.as_str()),
        Some("192.0.2.10"),
        "a table the schema does not describe is carried over whole"
    );
    // A key inside a section the schema **does** describe.
    assert_eq!(
        migrated
            .get("transfer")
            .and_then(|v| v.get("my_unknown"))
            .and_then(|v| v.as_integer()),
        Some(1),
        "a key the schema does not describe survives with its section"
    );

    // The **program** keeps them too: a `config set` on a file of the oldest
    // format writes the file back, and the keys the schema does not describe
    // are in it afterwards.
    let dir = tempfile::tempdir().unwrap();
    let path = copy_of(dir.path(), "migrate/settings/v0.toml", "settings.toml");
    Settings::update(&path, "transfer.max_files", "16").expect("the file is written");
    let written = std::fs::read_to_string(&path).unwrap();
    assert!(
        written.contains("my_unknown = 1"),
        "the unknown key inside the section is still in the file: {written}"
    );
    assert!(
        written.contains("[links]") && written.contains("192.0.2.10"),
        "the unknown table is still in the file: {written}"
    );
    assert!(
        written.contains("schema = 3"),
        "the file is at this build's schema afterwards: {written}"
    );
}

/// The bytes of the old file are kept as `<file>.v<N>.bak` **before** the
/// first write — the bytes on disk may be the only copy of a configuration
/// nobody wrote down.
#[test]
fn a_backup_is_written_before_the_first_write() {
    let dir = tempfile::tempdir().unwrap();
    let path = copy_of(dir.path(), "migrate/settings/v1.toml", "settings.toml");
    let original = std::fs::read(&path).unwrap();

    let migration = migrate::migrate_file(&migrate::SETTINGS, &path).expect("the file migrates");
    match migration {
        Some(Migration::Changed { from, to, .. }) => {
            assert_eq!(from, 1, "the file was at v1");
            assert_eq!(to, 3, "and it is at v3 now");
        }
        Some(Migration::Already { .. }) => {
            panic!("a file without a mark is not at the current schema")
        }
        None => panic!("the file was migrated"),
    }

    // The backup is named after the version it holds.
    let backup = migrate::backup_path(&path, 1);
    assert_eq!(
        backup.file_name().and_then(|n| n.to_str()),
        Some("settings.toml.v1.bak"),
        "the backup is named `<file>.v<N>.bak`, N being the version it holds"
    );
    assert_eq!(
        std::fs::read(&backup).unwrap(),
        original,
        "the backup holds the bytes of the file as it was"
    );

    // The file itself now carries the mark.
    let written: toml::Table = std::fs::read_to_string(&path).unwrap().parse().unwrap();
    assert_eq!(
        written.get("schema").and_then(|v| v.as_integer()),
        Some(3),
        "the file is at this build's schema"
    );

    // A second migration finds the file at the current schema and writes
    // nothing — and the backup is **not** overwritten: the first backup is the
    // one that holds the original.
    assert!(
        migrate::migrate_file(&migrate::SETTINGS, &path)
            .expect("a current file is not a fault")
            .is_none(),
        "a file at the current schema is not written again"
    );
    assert_eq!(
        std::fs::read(&backup).unwrap(),
        original,
        "the backup still holds the original bytes"
    );
}

/// The **bookmarks'** reader runs the chain too: a file of the oldest format
/// is read as this build's format, and the keys the format does not describe
/// are still in the document.
#[test]
fn a_bookmarks_file_of_the_oldest_format_is_read_as_this_builds() {
    let doc = document("migrate/bookmarks/v0.toml");
    let migrated = match migrate::migrate(&migrate::BOOKMARKS, &doc).expect("a v0 file migrates") {
        Migration::Changed { doc, .. } => doc,
        Migration::Already { .. } => panic!("a file without a mark is not at the current schema"),
    };
    assert_eq!(
        migrated
            .get("meta")
            .and_then(|v| v.get("source"))
            .and_then(|v| v.as_str()),
        Some("import"),
        "a table the format does not describe is carried over whole"
    );

    // And the **reader** reads the file of the oldest format: the store hands
    // over the bookmark, and the chain is what made the file readable.
    let dir = tempfile::tempdir().unwrap();
    let path = copy_of(dir.path(), "migrate/bookmarks/v0.toml", "bookmarks.toml");
    let store = emuterra_session::bookmarks::BookmarkStore::with_settings(
        path,
        dir.path().join("settings.toml"),
    );
    let bookmarks = store.load().expect("the bookmarks are read");
    assert_eq!(bookmarks.len(), 1, "the one bookmark of the file is there");
    assert_eq!(bookmarks[0].name, "web-1");
    assert_eq!(bookmarks[0].hostname, "192.0.2.10");
}

/// A file of a **newer** schema is refused, not migrated — and the layout's
/// own rule is still the one that decides what happens to it.
#[test]
fn a_newer_layout_is_still_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("layout.toml");
    std::fs::write(&path, "schema = 2\n\n[[windows]]\n").unwrap();

    // The layout's rule: the schema is read **before** the file is parsed, and
    // a file of a newer schema is refused **with its number** — it is not set
    // aside and not guessed at.
    match emuterra_session::layout::load(&path) {
        Err(emuterra_session::layout::LayoutError::Schema { found, .. }) => {
            assert_eq!(found, 2, "the refusal names the version the file carries");
        }
        other => panic!("a layout of a newer schema is refused: {other:?}"),
    }

    // And the chain refuses it too: a file of a future format is not this
    // build's to rewrite, and a migration never downgrades a file.
    let doc: toml::Table = "schema = 2\n".parse().unwrap();
    match migrate::migrate(&migrate::LAYOUT, &doc) {
        Err(MigrateError::Newer { found, current, .. }) => {
            assert_eq!(found, 2, "the file carries a newer version");
            assert_eq!(current, 1, "and this build writes an older one");
        }
        other => panic!("a newer file is not migrated: {other:?}"),
    }
}

/// Every file that carries a schema has a chain, and the chain is **complete**:
/// it leads from the file's own oldest version to the version this build
/// writes, with no gap in between.
#[test]
fn every_file_with_a_schema_has_a_chain() {
    // The files of this crate that carry a version mark, found by reading the
    // sources: a file that has a schema and **no** chain is a file that cannot
    // be upgraded, and the person finds out when it stops being read.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut carriers: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(&src).expect("the crate's sources are there") {
        let path = entry.expect("the entry is readable").path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let name = path
            .file_name()
            .expect("the file has a name")
            .to_string_lossy()
            .into_owned();
        // `migrate.rs` **is** the registry: it names the files, it does not
        // carry a mark of its own.
        if name == "migrate.rs" {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("the source is readable");
        let carries = text.lines().any(|line| {
            let line = line.trim_start();
            if line.starts_with("//") {
                // A comment is prose, not a marker.
                return false;
            }
            line.starts_with("schema:")
                || line.starts_with("pub schema:")
                || line.contains("\"schema\"")
        });
        if carries {
            carriers.push(name);
        }
    }
    carriers.sort();

    let mut registered: Vec<String> = migrate::FORMATS
        .iter()
        .map(|f| f.owner.to_string())
        .collect();
    registered.sort();
    assert_eq!(
        carriers, registered,
        "every file that carries a schema has a chain — a file without one \
         cannot be upgraded"
    );

    // And every chain is complete: one step per version, from the file's own
    // oldest version to the version this build writes.
    for format in migrate::FORMATS {
        assert_eq!(
            format.steps.len() as u32,
            format.current - format.base,
            "{}: the chain has one step per version it has to bridge",
            format.name
        );
        // A file at the oldest version reaches the current one.
        let mut doc = toml::Table::new();
        if format.base > 0 {
            doc.insert(
                "schema".to_string(),
                toml::Value::Integer(i64::from(format.base)),
            );
        }
        match migrate::migrate(format, &doc).expect("the oldest version migrates") {
            Migration::Already { to, .. } => assert_eq!(to, format.current),
            Migration::Changed { to, .. } => assert_eq!(to, format.current),
        }
    }
}
