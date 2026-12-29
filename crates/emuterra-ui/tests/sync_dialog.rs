//! The **sync panel** and the **text diff**.
//!
//! ## What these tests prove
//!
//! * the **plan is shown before anything is written** — a panel that has not
//!   compared the two folders writes nothing, and the destination is byte for
//!   byte what it was;
//! * ***Delete extras* is unticked by default**, and the removals are in the
//!   plan only when it is ticked;
//! * the **panel and `emt sync`** produce the **same plan** — one
//!   comparison for both;
//! * a **missing source is a fault** and the destination is untouched;
//! * a file that is **too large** is refused with a sentence, and two
//!   **dissimilar files at the bound** do not abort the process.
//!
//! ## Where the folders are
//!
//! Every test writes into a `tempfile` directory of its own: no test touches
//! a file of the developer's, and no test opens a connection.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use emuterra_cli::cmd_sync::SyncArgs;
use emuterra_cli::cmd_transfer::{Progress, TransferProgress};
use emuterra_cli::Ctx;
use emuterra_secrets::{MemoryStore, SecretStore};
use emuterra_session::Settings;
use emuterra_transfer::textdiff::{DiffOutcome, DiffSettings};
use emuterra_ui::diff_view::{compare_text, diff_panel};
use emuterra_ui::modal::{Modal, ModalRow};
use emuterra_ui::sync_dialog::{SyncPanel, DELETE_EXTRAS, DESTINATION, PLAN, SOURCE};
use tempfile::TempDir;

// ── the panel's own helpers ────────────────────────────────────────────────

/// The value of an input row.
fn field_value(panel: &Modal, key: &str) -> String {
    panel
        .rows
        .iter()
        .find_map(|row| match row {
            ModalRow::Input { key: k, field, .. } if k == key => Some(field.value().to_string()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The value of a choice row.
fn choice(panel: &Modal, key: &str) -> Option<bool> {
    panel.rows.iter().find_map(|row| match row {
        ModalRow::Choice {
            key: k, selected, ..
        } if k == key => Some(*selected),
        _ => None,
    })
}

/// The items of the panel's **plan** — the labels of its list.
fn plan_items(panel: &Modal) -> Vec<String> {
    panel
        .rows
        .iter()
        .find_map(|row| match row {
            ModalRow::List { key, items, .. } if key == PLAN => {
                Some(items.iter().map(|item| item.label.clone()).collect())
            }
            _ => None,
        })
        .unwrap_or_default()
}

/// Every line of text the panel shows.
fn rows_text(panel: &Modal) -> String {
    panel
        .rows
        .iter()
        .filter_map(|row| match row {
            ModalRow::Text(text) | ModalRow::InfoBar { text, .. } => Some(text.clone()),
            ModalRow::Heading(text) => Some(text.clone()),
            _ => None,
        })
        .collect::<Vec<String>>()
        .join(" ")
}

/// The algorithm the checksums are taken with — the settings' own.
fn algo() -> emuterra_transfer::verify::ChecksumAlgo {
    emuterra_transfer::verify::Verifier::from_settings(&Settings::default()).algo()
}

// ── the fixture ────────────────────────────────────────────────────────────

/// Two folders of this machine, inside the test's own directory.
struct Fixture {
    /// The test's own directory.
    dir: TempDir,
}

impl Fixture {
    /// A fixture with nothing in it.
    fn new() -> Fixture {
        Fixture {
            dir: tempfile::tempdir().expect("a temporary directory"),
        }
    }

    /// A folder of this machine, inside the test's own directory.
    fn folder(&self, name: &str) -> PathBuf {
        let path = self.dir.path().join(name);
        std::fs::create_dir_all(&path).expect("the folder");
        path
    }

    /// A file with bytes in it.
    fn write(&self, folder: &Path, name: &str, bytes: &[u8]) {
        std::fs::write(folder.join(name), bytes).expect("the file");
    }

    /// The names a folder holds.
    fn names(&self, folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .expect("the folder")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

/// The command line's context — its own settings file and nothing else.
fn ctx(fixture: &Fixture) -> Ctx {
    let settings = fixture.dir.path().join("settings.toml");
    std::fs::write(
        &settings,
        format!(
            "transfer.journal_path = \"{}\"\n",
            fixture
                .dir
                .path()
                .join("transfers.json")
                .to_string_lossy()
                .replace('\\', "/")
        ),
    )
    .expect("the settings");
    Ctx {
        json: false,
        settings_path: Some(settings),
        bookmarks_path: Some(fixture.dir.path().join("bookmarks.toml")),
        vault_path: Some(fixture.dir.path().join("vault.dat")),
        ..Default::default()
    }
}

/// The store the command is handed — never the OS keyring.
fn store() -> Arc<dyn SecretStore> {
    Arc::new(MemoryStore::new())
}

/// A sink that keeps nothing.
fn sink() -> Progress {
    Arc::new(Mutex::new(|_: TransferProgress| {}))
}

// ── the tests ──────────────────────────────────────────────────────────────

/// The plan is shown before anything is written.
#[test]
fn the_plan_is_shown_before_anything_is_written() {
    let fixture = Fixture::new();
    let source = fixture.folder("source");
    let destination = fixture.folder("destination");
    fixture.write(&source, "new.txt", b"new");
    fixture.write(&destination, "old.txt", b"old");

    let mut panel = SyncPanel::new(
        source.to_string_lossy().into_owned(),
        destination.to_string_lossy().into_owned(),
        algo(),
        false,
    );

    // **Before** the comparison: no plan, and nothing may be written.
    assert!(!panel.shown(), "the plan has not been shown yet");
    let refused = panel
        .run()
        .expect_err("nothing may be written before the plan is shown")
        .to_string();
    assert!(
        refused.contains("plan"),
        "the refusal says the plan was not shown: {refused}"
    );
    assert_eq!(
        fixture.names(&destination),
        vec!["old.txt".to_string()],
        "a refused run must not write a thing"
    );

    // The comparison shows the plan.
    panel.compare().expect("the comparison");
    assert!(panel.shown(), "the plan is shown now");
    let items = plan_items(panel.modal());
    assert!(
        items.iter().any(|item| item.contains("new.txt")),
        "the plan names the file it would copy: {items:?}"
    );

    // And the run writes — the plan that was shown.
    panel.run().expect("the run");
    assert_eq!(
        fixture.names(&destination),
        vec!["new.txt".to_string(), "old.txt".to_string()],
        "the file was copied — and the extra one is still there, because the \
         removals were not asked for"
    );
}

/// *Delete extras* is unticked by default.
#[test]
fn delete_extras_is_unticked_by_default() {
    let fixture = Fixture::new();
    let source = fixture.folder("source");
    let destination = fixture.folder("destination");
    fixture.write(&source, "new.txt", b"new");
    fixture.write(&destination, "old.txt", b"old");

    let mut panel = SyncPanel::new(
        source.to_string_lossy().into_owned(),
        destination.to_string_lossy().into_owned(),
        algo(),
        false,
    );
    panel.compare().expect("the comparison");

    // The **box** is unticked, and the plan has no removal in it.
    assert!(
        !panel.delete_extras(),
        "the removals are asked for every time — and not by default"
    );
    assert_eq!(
        choice(panel.modal(), DELETE_EXTRAS),
        Some(false),
        "the panel's own row is unticked"
    );
    let items = plan_items(panel.modal());
    assert!(
        !items.iter().any(|item| item.starts_with('-')),
        "the plan has no removal in it: {items:?}"
    );

    // **Ticked**: the plan says what will be removed, and the run removes it.
    panel.set_delete_extras(true).expect("the tick");
    assert!(panel.delete_extras());
    let items = plan_items(panel.modal());
    assert!(
        items.iter().any(|item| item.contains("old.txt")),
        "the plan names the file that will be removed: {items:?}"
    );
    panel.run().expect("the run");
    assert_eq!(
        fixture.names(&destination),
        vec!["new.txt".to_string()],
        "the extra file is gone — the box was ticked"
    );
}

/// The panel and `emt sync` produce the same plan.
#[test]
fn the_panel_and_emuterra_sync_produce_the_same_plan() {
    let fixture = Fixture::new();
    let source = fixture.folder("source");
    let destination = fixture.folder("destination");
    fixture.write(&source, "new.txt", b"new");
    fixture.write(&destination, "old.txt", b"old");

    // The **panel**: the comparison of the two folders.
    let mut panel = SyncPanel::new(
        source.to_string_lossy().into_owned(),
        destination.to_string_lossy().into_owned(),
        algo(),
        false,
    );
    panel.compare().expect("the comparison");
    let panel_copies: Vec<String> = plan_items(panel.modal())
        .into_iter()
        .filter(|item| item.starts_with('+'))
        .map(|item| item.trim_start_matches('+').trim().to_string())
        .collect();

    // The **command line**: the same comparison, printed as a dry run.
    let args = SyncArgs {
        source: source.to_string_lossy().into_owned(),
        destination: destination.to_string_lossy().into_owned(),
        delete: false,
        dry_run: true,
        checksum: false,
        stdin: false,
    };
    let out = emuterra_cli::cmd_sync::sync_output(&ctx(&fixture), &args, store(), sink());
    let cli_copies: Vec<String> = out
        .stdout
        .lines()
        .filter_map(|line| line.trim().strip_prefix('+'))
        .map(|line| line.trim().to_string())
        .collect();

    assert!(
        !cli_copies.is_empty(),
        "the command line's plan names the file: {:?}",
        out.stdout
    );
    assert_eq!(
        panel_copies, cli_copies,
        "the panel and the command line must produce the same plan"
    );
}

/// A file that is too large is refused — with a sentence.
#[test]
fn a_large_file_says_it_is_too_large_to_compare_as_text() {
    let fixture = Fixture::new();
    let folder = fixture.folder("files");
    let small = folder.join("small.txt");
    let large = folder.join("large.txt");
    std::fs::write(&small, b"a\n").expect("the file");
    std::fs::write(&large, vec![b'a'; 4096]).expect("the file");

    // The bound is the schema's own: `sftp.diff_text_max_kb` — a kibibyte
    // here, so the file of four kibibytes is above it.
    let diff_settings = DiffSettings {
        max_text_bytes: 1024,
    };

    let refused = compare_text(&small, &large, &diff_settings)
        .expect_err("the file is above the bound")
        .to_string();
    assert!(
        refused.contains("too large to compare as text"),
        "the refusal says what is wrong: {refused}"
    );

    // And the **panel** says the same thing.
    let outcome = DiffOutcome::TooLarge {
        side: emuterra_transfer::textdiff::DiffSide::Right,
        size: 4096,
        limit: diff_settings.max_text_bytes,
    };
    let text = rows_text(&diff_panel("small.txt", "large.txt", &outcome));
    assert!(
        text.contains("too large to compare as text"),
        "the panel says it too: {text}"
    );
}

/// A missing source is a fault, and the destination is untouched.
#[test]
fn a_missing_source_is_a_fault_and_the_destination_is_untouched() {
    let fixture = Fixture::new();
    let destination = fixture.folder("destination");
    fixture.write(&destination, "old.txt", b"old");
    let before = std::fs::read(destination.join("old.txt")).expect("the file");

    // The source is **not there** — a typo in the path.
    let missing = fixture.dir.path().join("no-such-folder");
    let mut panel = SyncPanel::new(
        missing.to_string_lossy().into_owned(),
        destination.to_string_lossy().into_owned(),
        algo(),
        false,
    );

    let refused = panel
        .compare()
        .expect_err("the source is not there")
        .to_string();
    assert!(
        refused.contains("source is not there"),
        "the refusal names the fault: {refused}"
    );
    assert!(!panel.shown(), "a comparison that failed shows no plan");

    // The destination is byte for byte what it was.
    assert_eq!(
        fixture.names(&destination),
        vec!["old.txt".to_string()],
        "the destination must not change"
    );
    assert_eq!(
        std::fs::read(destination.join("old.txt")).expect("the file"),
        before,
        "the destination's bytes must not change"
    );
}

/// Two dissimilar files at the bound do not abort the process.
#[test]
fn two_dissimilar_files_at_the_bound_do_not_abort_the_process() {
    let fixture = Fixture::new();
    let folder = fixture.folder("files");
    let left = folder.join("left.txt");
    let right = folder.join("right.txt");

    // Two files of **exactly** the bound — `sftp.diff_text_max_kb` is 1024,
    // so the bound is a mebibyte — that share no line at all.
    let settings = Settings::default();
    let diff_settings = DiffSettings::from_settings(&settings);
    let bound = diff_settings.max_text_bytes as usize;
    let line = "x".repeat(79);
    let mut left_text = String::new();
    while left_text.len() + line.len() < bound {
        left_text.push_str(&line);
        left_text.push('\n');
    }
    let mut right_text = String::new();
    while right_text.len() + line.len() < bound {
        right_text.push_str(&"y".repeat(79));
        right_text.push('\n');
    }
    std::fs::write(&left, left_text.as_bytes()).expect("the file");
    std::fs::write(&right, right_text.as_bytes()).expect("the file");

    // The comparison **gives up** — with a sentence — and the process lives.
    let outcome = compare_text(&left, &right, &diff_settings).expect("the comparison answers");
    match &outcome {
        DiffOutcome::TooDifferent { cap } => {
            assert!(*cap > 0, "the refusal says what it gave up at: {cap}");
        }
        other => panic!("two files at the bound must be refused: {other:?}"),
    }

    // The panel says it too.
    let text = rows_text(&diff_panel("left.txt", "right.txt", &outcome));
    assert!(
        text.contains("too different to compare"),
        "the panel says what happened: {text}"
    );
}

/// A row of the plan names the **pair** the text diff compares.
#[test]
fn a_row_of_the_plan_names_the_pair_of_files() {
    let fixture = Fixture::new();
    let source = fixture.folder("source");
    let destination = fixture.folder("destination");
    fixture.write(&source, "new.txt", b"new");

    let mut panel = SyncPanel::new(
        source.to_string_lossy().into_owned(),
        destination.to_string_lossy().into_owned(),
        algo(),
        false,
    );
    panel.compare().expect("the comparison");

    // The **first** row is the copy of `new.txt`, and the pair is the file of
    // the source and the file of the destination.
    let (left, right) = panel.text_pair(0).expect("the pair");
    assert_eq!(left, source.join("new.txt"));
    assert_eq!(right, destination.join("new.txt"));

    // A row that is not there has no pair.
    assert!(panel.text_pair(99).is_none());
}

/// The panel's own fields are the panel's own.
#[test]
fn the_panels_fields_are_the_panels_own() {
    let panel = SyncPanel::new("/tmp/source", "/tmp/destination", algo(), false);
    assert_eq!(field_value(panel.modal(), SOURCE), "/tmp/source");
    assert_eq!(field_value(panel.modal(), DESTINATION), "/tmp/destination");
    assert_eq!(panel.source(), "/tmp/source");
    assert_eq!(panel.destination(), "/tmp/destination");
}

/// *Run* wears the danger look exactly when the shown plan removes files, and
/// *Compare* stays the answer of `Enter`.
#[test]
fn run_is_marked_as_dangerous_when_the_plan_removes_files() {
    use emuterra_ui::modal::{ButtonRole, ModalRow};
    use emuterra_ui::sync_dialog::RUN;

    let run = |panel: &SyncPanel| -> (ButtonRole, String) {
        panel
            .modal()
            .rows
            .iter()
            .find_map(|row| match row {
                ModalRow::Buttons { buttons, selected } => Some((
                    buttons.iter().find(|button| button.key == RUN)?.role,
                    buttons[*selected].key.clone(),
                )),
                _ => None,
            })
            .expect("the panel's buttons")
    };
    let fixture = Fixture::new();
    let source = fixture.folder("source");
    let destination = fixture.folder("destination");
    fixture.write(&source, "new.txt", b"new");
    fixture.write(&destination, "old.txt", b"old");
    let mut panel = SyncPanel::new(
        source.to_string_lossy().into_owned(),
        destination.to_string_lossy().into_owned(),
        algo(),
        false,
    );
    panel.compare().expect("the comparison");
    assert_eq!(run(&panel).0, ButtonRole::Primary);
    panel.set_delete_extras(true).expect("the tick");
    let (role, default) = run(&panel);
    assert_eq!(role, ButtonRole::Danger);
    assert_eq!(default, emuterra_ui::sync_dialog::COMPARE);
}
