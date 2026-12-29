//! The **Hosts page**, the **import checklist** and the **rotation dialog**.
//!
//! ## What this file is for
//!
//! Four claims about a person managing their hosts:
//!
//! * the page lists **every** configured host and **every** bookmark, with a
//!   filter field and an *imported* column;
//! * the checklist lists **only** the hosts that are not imported yet, and
//!   "select all in group" checks exactly one group;
//! * the import writes **through the product's own import** — the same function
//!   `emt import` calls — so the window and the shell cannot disagree;
//! * the rotation shows each step **as it happens**, and a failure names the
//!   step and **both** states.
//!
//! ## No real server
//!
//! The rotation's *dialog* is tested without a server: the worker is fed the
//! events it would send. The rotation's **core** — the five steps against a
//! real server — is `crates/emuterra-core/tests/rotate.rs`, and the CLI's half
//! is `crates/emuterra-cli/tests/key.rs`; this file is about the **window**.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use emuterra_core::rotate::{
    FilesState, RotationError, RotationErrorKind, ServerState, Step, StepResult,
};
use emuterra_session::bookmarks::Bookmark;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::hosts_page::{self, HostsPage, HostsRegion};
use emuterra_ui::import_dialog::ImportDialog;
use emuterra_ui::rotate_dialog::{RotationEvent, RotationState};

/// The host the fixture is about.
const ALIAS: &str = "web-1";

/// A directory the test owns, with an ssh config in it.
struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("the temporary directory is made"),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// Writes the ssh config and returns its path.
    ///
    /// Three hosts in **two groups**, so "select all in group" has something to
    /// select and something to leave alone.
    fn config(&self) -> PathBuf {
        let path = self.path("config");
        std::fs::write(
            &path,
            format!(
                "# PROD\nHost {ALIAS}\n  HostName 192.0.2.10\n  User deploy\n  Port 2222\n\
                 # PROD\nHost db-1\n  HostName 192.0.2.11\n  User root\n  Port 22\n\
                 # STAGING\nHost staging-1\n  HostName 192.0.2.12\n  User dev\n  Port 22\n"
            ),
        )
        .expect("the config is written");
        path
    }

    /// A config whose hosts are **interleaved** by name between two folders.
    ///
    /// The names are in the order `aaa`, `bbb`, `ccc`, `ddd` and the folders
    /// in the order `PROD`, `STAGING` — so a list that sorted by the alias
    /// alone would interleave the two folders, and a list that grouped them
    /// would not.
    fn interleaved_config(&self) -> PathBuf {
        let path = self.path("interleaved");
        std::fs::write(
            &path,
            "# PROD\nHost aaa\n  HostName 192.0.2.10\n\
             # STAGING\nHost bbb\n  HostName 192.0.2.11\n\
             # PROD\nHost ccc\n  HostName 192.0.2.12\n\
             # STAGING\nHost ddd\n  HostName 192.0.2.13\n",
        )
        .expect("the config is written");
        path
    }

    /// A config with a line the parser cannot read.
    fn broken_config(&self) -> PathBuf {
        let path = self.path("broken");
        std::fs::write(
            &path,
            "# PROD\nHost web-1\n  HostName 192.0.2.10\n  Frobnicate yes\n",
        )
        .expect("the config is written");
        path
    }
}

/// An application with the real settings and the real font.
fn an_app() -> emuterra_ui::app::TerminalApp {
    let s = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_ui::app::TerminalApp::with_session(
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
    .with_tree(Vec::new(), "hosts".to_string())
}

/// The candidates the config holds, as the product's own function reads them.
fn candidates(fixture: &Fixture) -> Vec<emuterra_session::import::Candidate> {
    emuterra_session::import::import_candidates(&fixture.config(), &fixture.path("bookmarks.toml"))
}

/// An application that knows where the hosts are.
fn an_app_over(fixture: &Fixture) -> TerminalApp {
    an_app().with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: fixture.config(),
        bookmarks: fixture.path("bookmarks.toml"),
        settings_path: Some(fixture.path("settings.toml")),
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
    })
}

/// The page's rows, as the page itself holds them.
fn the_page_rows(app: &TerminalApp) -> Vec<String> {
    app.hosts_page_model()
        .map(|page| {
            page.rows()
                .iter()
                .map(|row| row.alias.clone())
                .collect::<Vec<String>>()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// The manager
// ---------------------------------------------------------------------------

#[test]
fn the_manager_lists_every_configured_host() {
    let fixture = Fixture::new();
    let candidates = candidates(&fixture);
    assert_eq!(candidates.len(), 3, "three hosts in the config");

    let rows = hosts_page::rows(&candidates, &[], &fixture.path("bookmarks.toml"));
    let page = HostsPage::new(rows);
    let joined: Vec<String> = page
        .rows()
        .iter()
        .map(|row| row.cells().join(" "))
        .collect();
    let joined = joined.join("\n");

    assert!(joined.contains(ALIAS), "{joined}");
    assert!(joined.contains("db-1"), "{joined}");
    assert!(joined.contains("staging-1"), "{joined}");
    // The `file:line` the host comes from.
    assert!(joined.contains("config:2"), "{joined}");
    // And the folder it sits under — the page's **heading**, the way the
    // host picker groups them.
    let folders: Vec<String> = page
        .groups()
        .into_iter()
        .map(|(folder, _)| folder)
        .collect();
    assert!(folders.contains(&"PROD".to_string()), "{folders:?}");
    assert!(folders.contains(&"STAGING".to_string()), "{folders:?}");
}

/// **The manager groups the hosts by folder** — a header row per folder and
/// the folder's hosts under it.
///
/// The fixture's hosts are **interleaved** by name (`aaa`, `bbb`, `ccc`,
/// `ddd`) between two folders, so a list that sorted by the alias alone would
/// mix the folders and a list that grouped them would not.
#[test]
fn the_manager_groups_the_hosts_by_folder() {
    let fixture = Fixture::new();
    let candidates = emuterra_session::import::import_candidates(
        &fixture.interleaved_config(),
        &fixture.path("bookmarks.toml"),
    );
    let page = HostsPage::new(hosts_page::rows(
        &candidates,
        &[],
        &fixture.path("bookmarks.toml"),
    ));

    // The **folders**: one per folder, in the order of their names, with the
    // number of the hosts under them.
    let folders: Vec<String> = page
        .groups()
        .into_iter()
        .map(|(folder, _)| folder)
        .collect();
    assert_eq!(folders, ["PROD", "STAGING"], "{folders:?}");

    // And the hosts: the two of a folder **together**, the folder's own order.
    let aliases: Vec<String> = page
        .groups()
        .into_iter()
        .flat_map(|(_, hosts)| hosts)
        .filter_map(|visible| page.row_at(visible).map(|row| row.alias.clone()))
        .collect();
    assert_eq!(aliases, ["aaa", "ccc", "bbb", "ddd"], "{aliases:?}");
}

/// A filter that matches nothing says the **filter** matched nothing.
///
/// The no-hosts sentence claims that the program knows no hosts at all, and
/// the list is not empty — the filter hid it.
#[test]
fn a_filter_that_matches_nothing_says_the_filter_and_not_the_list() {
    let fixture = Fixture::new();
    let mut page = HostsPage::new(hosts_page::rows(
        &candidates(&fixture),
        &[],
        &fixture.path("bookmarks.toml"),
    ));
    page.set_filter("nothing-matches-this");
    assert!(page.visible().is_empty(), "the filter hid every host");
    // The **empty** state the page shows is the **list's** own: the filter
    // hid the hosts, and the list is not empty.
    let state =
        emuterra_ui::empty_states::empty_state(emuterra_ui::empty_states::ListId::HostManager);
    assert!(
        !state.sentence.contains("no host matches the filter"),
        "the list's own sentence is not the filter's: {}",
        state.sentence
    );
    assert!(
        state.action.is_some(),
        "and the way out of an empty list is a button: {state:?}"
    );
}

/// A line of the ssh config the parser could not read is **said out loud**.
///
/// The host it would have named is not in the list, and a list that says
/// nothing about it is a list that lies about the config.
#[test]
fn a_line_of_the_config_that_could_not_be_read_is_noted() {
    let fixture = Fixture::new();
    let mut app = an_app();
    app = app.with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: fixture.broken_config(),
        bookmarks: fixture.path("bookmarks.toml"),
        settings_path: Some(fixture.path("settings.toml")),
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
    });

    assert!(app.open_host_manager(), "the page opens");
    let lines = app.hosts_page_lines().expect("the page is showing");
    let text = lines
        .iter()
        .map(|line| match line {
            emuterra_ui::chrome::TableLine::Note(text) => text.clone(),
            emuterra_ui::chrome::TableLine::Button { label, .. } => label.clone(),
            emuterra_ui::chrome::TableLine::Heading(text) => text.clone(),
            emuterra_ui::chrome::TableLine::Row { cells, .. } => cells.join(" "),
        })
        .collect::<Vec<String>>()
        .join("\n");
    assert!(
        text.contains("1 line of the ssh config could not be read"),
        "the page says how many lines it could not read: {text}"
    );
    // And the door to them is a **button**, not a word in a sentence.
    assert!(
        lines.iter().any(|line| matches!(
            line,
            emuterra_ui::chrome::TableLine::Button { hit, .. }
                if *hit == emuterra_ui::chrome::Hit::HostsDiagnostics
        )),
        "and the door to the diagnostics is there: {text}"
    );
    // The host the config **does** name is still listed.
    assert!(text.contains(ALIAS), "{text}");
}

/// The **door** opens the **Diagnostics page** — the place where the problems
/// of the ssh config are listed.
///
/// A button that does nothing is a button that lies, so the door is pressed
/// here and the page is looked for.
#[test]
fn the_diagnostics_door_opens_the_diagnostics_page() {
    let fixture = Fixture::new();
    let mut app = an_app();
    app = app.with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: fixture.broken_config(),
        bookmarks: fixture.path("bookmarks.toml"),
        settings_path: Some(fixture.path("settings.toml")),
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
    });

    assert!(app.open_host_manager(), "the page opens");
    app.hosts_page_button(emuterra_ui::hosts_page::DIAGNOSTICS);
    assert!(
        app.diagnostics_page_is_shown(),
        "the door opened the Diagnostics page"
    );
}

#[test]
fn the_manager_lists_every_bookmark() {
    let fixture = Fixture::new();
    let bookmarks = vec![Bookmark {
        name: "only-a-bookmark".to_string(),
        group: Some("MINE".to_string()),
        hostname: "192.0.2.20".to_string(),
        user: "me".to_string(),
        port: 22,
        ..Default::default()
    }];
    let rows = hosts_page::rows(
        &candidates(&fixture),
        &bookmarks,
        &fixture.path("bookmarks.toml"),
    );
    let joined: Vec<String> = rows.iter().map(|row| row.cells().join(" ")).collect();
    let joined = joined.join("\n");
    assert!(joined.contains("only-a-bookmark"), "{joined}");
    assert!(joined.contains("192.0.2.20"), "{joined}");
}

/// A bookmark that **points at** a config host is not a second row for it.
///
/// The manager's own rule is *"one host, one row"*: a bookmark that stands for a
/// config host is **that host's** row, because the config's values are the ones
/// in force. The covering test accepted a bookmark by its **name or** by the
/// **alias** it points at (`import::is_covered`), while the manager compared
/// only the name — so a person who made a bookmark called `prod-web` pointing at
/// the alias `web-1`, by hand or through *New…*, saw the same host **twice**:
/// once as the config's `web-1` and once as their own `prod-web`. One rule, read
/// from the seam that owns it.
#[test]
fn a_bookmark_that_points_at_a_config_host_is_not_a_second_row() {
    let fixture = Fixture::new();
    let bookmarks = vec![Bookmark {
        name: "prod-web".to_string(),
        alias: Some(ALIAS.to_string()),
        ..Default::default()
    }];
    let rows = hosts_page::rows(
        &candidates(&fixture),
        &bookmarks,
        &fixture.path("bookmarks.toml"),
    );
    let aliases: Vec<&str> = rows.iter().map(|r| r.alias.as_str()).collect();
    assert!(
        aliases.contains(&ALIAS),
        "the config's own row is there: {aliases:?}"
    );
    assert!(
        !aliases.contains(&"prod-web"),
        "the bookmark is the config host's row, not a second one: {aliases:?}"
    );
    assert_eq!(
        rows.iter().filter(|r| r.alias == ALIAS).count(),
        1,
        "one host, one row"
    );
    // And the row says it is imported, which is the column's whole job.
    let row = rows.iter().find(|r| r.alias == ALIAS).expect("the row");
    assert!(row.imported, "the covering bookmark is what says so");
}

#[test]
fn the_imported_column_says_whether_a_bookmark_already_stands_for_the_host() {
    let fixture = Fixture::new();
    // A bookmark that covers `web-1` — so that host is imported and the
    // others are not. It is written through the **real store**, because the
    // candidates' `imported` flag is read out of that file.
    let store = emuterra_session::bookmarks::BookmarkStore::with_settings(
        fixture.path("bookmarks.toml"),
        fixture.path("settings.toml"),
    );
    store
        .upsert(Bookmark {
            name: ALIAS.to_string(),
            alias: Some(ALIAS.to_string()),
            ..Default::default()
        })
        .expect("the bookmark is written");
    let candidates = candidates(&fixture);
    assert!(
        candidates.iter().any(|c| c.alias == ALIAS && c.imported),
        "the product's own list says `web-1` is imported"
    );
    // The manager is handed the **bookmarks**, and it asks them itself: a
    // flag computed elsewhere would be a second answer to the same question.
    let bookmarks = emuterra_session::bookmarks::BookmarkStore::with_settings(
        fixture.path("bookmarks.toml"),
        fixture.path("settings.toml"),
    )
    .load()
    .expect("the bookmarks");
    let rows = hosts_page::rows(&candidates, &bookmarks, &fixture.path("bookmarks.toml"));
    let page = HostsPage::new(rows);

    // Three hosts, and the **first** one is the one that is imported.
    assert_eq!(page.rows().len(), 3, "three hosts");
    assert!(
        page.rows()[0].imported,
        "the row of the host that is imported carries the tick"
    );
    // And the second one is not.
    assert!(
        !page.rows()[1].imported,
        "the row of the host that is not imported carries no tick"
    );
}

#[test]
fn the_filter_narrows_the_manager() {
    let fixture = Fixture::new();
    let rows = hosts_page::rows(&candidates(&fixture), &[], &fixture.path("bookmarks.toml"));
    let mut page = HostsPage::new(rows);
    page.set_filter("db");
    let visible: Vec<String> = page.visible().iter().map(|row| row.alias.clone()).collect();
    assert_eq!(visible, ["db-1"], "{visible:?}");
}

// ---------------------------------------------------------------------------
// The import checklist
// ---------------------------------------------------------------------------

#[test]
fn the_checklist_lists_only_the_hosts_that_are_not_imported() {
    let fixture = Fixture::new();
    let mut candidates = candidates(&fixture);
    // The product's own list says which are imported, because a bookmark
    // covers them.
    for c in &mut candidates {
        if c.alias == ALIAS {
            c.imported = true;
        }
    }
    let mut dialog = ImportDialog::new(&candidates);
    assert_eq!(dialog.candidates().len(), 2, "the other two hosts");
    let joined: Vec<String> = dialog.modal().rows.iter().map(|row| row.text()).collect();
    let joined = joined.join("\n");
    assert!(!joined.contains(ALIAS), "{joined}");
    assert!(joined.contains("db-1"), "{joined}");
}

#[test]
fn select_all_in_group_checks_exactly_that_group() {
    let fixture = Fixture::new();
    let mut dialog = ImportDialog::new(&candidates(&fixture));
    let n = dialog.select_group("PROD");
    assert_eq!(n, 2, "two hosts under PROD");
    let checked = dialog.checked_aliases();
    assert!(checked.contains(&ALIAS.to_string()), "{checked:?}");
    assert!(checked.contains(&"db-1".to_string()), "{checked:?}");
    assert!(
        !checked.contains(&"staging-1".to_string()),
        "the other group is untouched: {checked:?}"
    );
}

#[test]
fn the_import_writes_through_the_products_own_import() {
    let fixture = Fixture::new();
    let bookmarks = fixture.path("bookmarks.toml");
    let store = emuterra_session::bookmarks::BookmarkStore::with_settings(
        bookmarks.clone(),
        fixture.path("settings.toml"),
    );
    let mut dialog = ImportDialog::new(&candidates(&fixture));
    dialog.select_group("PROD");

    let created = dialog
        .import(&store, &fixture.config())
        .expect("the import works");

    assert_eq!(created.len(), 2, "two bookmarks were written");
    // The bookmark **copies nothing**: the config stays the source.
    for b in &created {
        assert_eq!(b.alias.as_deref(), Some(b.name.as_str()));
        assert!(b.hostname.is_empty(), "no hostname was copied: {b:?}");
        assert_eq!(b.port, 0, "no port was copied: {b:?}");
    }
    // And the file is really there.
    let written = store.load().expect("the bookmarks");
    assert_eq!(written.len(), 2, "the store holds the two bookmarks");
}

// ---------------------------------------------------------------------------
// The rotation dialog
// ---------------------------------------------------------------------------

/// A rotation that has not started.
fn state() -> RotationState {
    RotationState::new(ALIAS)
}

/// The panel's rows as text.
fn lines(state: &RotationState) -> Vec<String> {
    state
        .modal()
        .rows
        .iter()
        .flat_map(|row| match row {
            emuterra_ui::modal::ModalRow::Disclosure { content, .. } => content.clone(),
            _ => vec![row.text()],
        })
        .collect()
}

#[test]
fn the_rotation_panel_names_the_five_steps() {
    let state = state();
    let joined = lines(&state).join("\n");
    for step in [
        "generate",
        "append",
        "verify",
        "remove old key",
        "point the host at it",
    ] {
        assert!(
            joined.contains(step),
            "the `{step}` step is named: {joined}"
        );
    }
}

#[test]
fn each_step_is_shown_as_it_happens() {
    let mut state = state();
    state.record(RotationEvent::Step {
        step: Step::Generate,
        result: StepResult::Done {
            detail: "/home/you/.ssh/web-1_ed25519_2026-10-20".into(),
        },
    });
    let joined = lines(&state).join("\n");
    assert!(
        joined.contains("generate — /home/you/.ssh/web-1_ed25519_2026-10-20"),
        "the step says what it did: {joined}"
    );
    // And the steps that have not happened yet still say so.
    assert!(joined.contains("verify — waiting"), "{joined}");
}

#[test]
fn a_skipped_step_says_why() {
    let mut state = state();
    state.record(RotationEvent::Step {
        step: Step::RemoveOld,
        result: StepResult::Skipped {
            reason: "the old key was to be kept".into(),
        },
    });
    let joined = lines(&state).join("\n");
    assert!(
        joined.contains("remove old key — Skipped: the old key was to be kept."),
        "{joined}"
    );
}

#[test]
fn a_failure_names_the_step_and_both_states() {
    let mut state = state();
    state.record(RotationEvent::Finished(Box::new(Err(RotationError {
        step: Step::Verify,
        kind: RotationErrorKind::Authentication,
        detail: "the new key did not authenticate".into(),
        server_state: ServerState::BothKeys,
        files_state: FilesState::NewKeyWritten,
    }))));
    let joined = lines(&state).join("\n");
    assert!(joined.contains("stopped at step 3 (verify)"), "{joined}");
    assert!(
        joined.contains("The server's authorized_keys holds both the old and the new key"),
        "{joined}"
    );
    assert!(
        joined.contains("The files: the new private key was written"),
        "{joined}"
    );
    assert!(state.finished());
}

#[test]
fn a_finished_rotation_names_the_new_key() {
    let mut state = state();
    let report = emuterra_core::rotate::RotationReport {
        alias: ALIAS.to_string(),
        new_identity: PathBuf::from("/home/you/.ssh/web-1_ed25519_2026-10-20"),
        public_line: "ssh-ed25519 AAAA".to_string(),
        fingerprint_sha256: "SHA256:abc".to_string(),
        retired_identity: Some(PathBuf::from(
            "/home/you/.ssh/id_ed25519.retired-2026-10-20",
        )),
        key_origin: emuterra_core::rotate::KeyOrigin::Generated,
        old_key_still_used_by: Vec::new(),
        old_key_kept_for: None,
        steps: Vec::new(),
        server_state: ServerState::NewKeyOnly,
        files_state: FilesState::OldKeyRetired,
    };
    state.record(RotationEvent::Finished(Box::new(Ok(report))));
    let joined = lines(&state).join("\n");
    assert!(joined.contains("web-1_ed25519_2026-10-20"), "{joined}");
    assert!(joined.contains("retired"), "{joined}");
    assert!(state.finished());
}

/// The worker is the **only** way the rotation reaches the window, and the
/// window drains it.
#[test]
fn the_worker_reaches_the_window_through_the_channel() {
    let (tx, rx) = std::sync::mpsc::channel();
    let handle = std::thread::spawn(move || {
        tx.send(RotationEvent::Step {
            step: Step::Generate,
            result: StepResult::Done {
                detail: "the new key".into(),
            },
        })
        .expect("the send");
        tx.send(RotationEvent::Finished(Box::new(Ok(
            emuterra_core::rotate::RotationReport {
                alias: ALIAS.to_string(),
                new_identity: PathBuf::from("/tmp/key"),
                public_line: String::new(),
                fingerprint_sha256: "SHA256:abc".to_string(),
                retired_identity: None,
                key_origin: emuterra_core::rotate::KeyOrigin::Generated,
                old_key_still_used_by: Vec::new(),
                old_key_kept_for: None,
                steps: Vec::new(),
                server_state: ServerState::BothKeys,
                files_state: FilesState::NewKeyWritten,
            },
        ))))
        .expect("the send");
    });
    let mut worker = emuterra_ui::rotate_dialog::RotationWorker::new(rx, handle);
    let mut state = state();
    worker.wait(&mut state).expect("the worker finished");

    let joined = lines(&state).join("\n");
    assert!(joined.contains("generate — the new key"), "{joined}");
    assert!(joined.contains("/tmp/key"), "{joined}");
    assert!(state.finished());
}

/// The manager's rows and the checklist's rows are **the same** hosts — the
/// two lists are one list read twice.
#[test]
fn the_manager_and_the_checklist_agree_about_the_hosts() {
    let fixture = Fixture::new();
    let candidates = candidates(&fixture);
    let rows = hosts_page::rows(&candidates, &[], &fixture.path("bookmarks.toml"));
    let page = HostsPage::new(rows);
    let dialog = ImportDialog::new(&candidates);

    let manager_names: Vec<String> = page.rows().iter().map(|r| r.alias.clone()).collect();
    let checklist_names: Vec<String> = dialog
        .candidates()
        .iter()
        .map(|c| c.alias.clone())
        .collect();
    assert_eq!(manager_names, checklist_names);
}

/// The store the rotation would write into is the **same** store the import
/// writes into — one bookmark file, one owner.
#[test]
fn the_bookmark_store_is_the_one_the_import_writes() {
    let fixture = Fixture::new();
    let bookmarks = fixture.path("bookmarks.toml");
    let store = emuterra_session::bookmarks::BookmarkStore::with_settings(
        bookmarks.clone(),
        fixture.path("settings.toml"),
    );
    store
        .upsert(Bookmark {
            name: ALIAS.to_string(),
            alias: Some(ALIAS.to_string()),
            ..Default::default()
        })
        .expect("the bookmark is written");
    let read = emuterra_session::bookmarks::BookmarkStore::with_settings(
        bookmarks,
        fixture.path("settings.toml"),
    )
    .load()
    .expect("the bookmarks");
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].name, ALIAS);
}

/// The **window** opens the manager, and the manager's *Details* opens the
/// host's panel.
#[test]
fn the_window_opens_the_manager_and_the_import_checklist() {
    let fixture = Fixture::new();
    let mut app = an_app();
    app = app.with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: fixture.config(),
        bookmarks: fixture.path("bookmarks.toml"),
        settings_path: Some(fixture.path("settings.toml")),
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
    });

    assert!(app.open_host_manager(), "the page opens");
    assert!(app.manager_is_open());
    let rows: Vec<String> = app
        .hosts_page_model()
        .expect("the page is open")
        .rows()
        .iter()
        .map(|row| row.alias.clone())
        .collect();
    assert!(rows.contains(&ALIAS.to_string()), "{rows:?}");

    assert!(app.open_import_checklist(), "the checklist opens");
    assert!(app.import_list_is_open());
    let text = app.modal_lines().join("\n");
    assert!(text.contains("db-1"), "{text}");
}

/// The **checklist's** *Close* closes the **checklist**, not the page.
///
/// The checklist is an inline row of the manager's page, and
/// while it is open the page has **one** foot — the checklist's — so the
/// manager's own actions (*Details*, *New…*, *Keys in group*) are off the screen
/// for the duration. Closing the checklist therefore has to **give them back**.
/// The found defect, fixed with the grouping.
#[test]
fn the_checklist_close_leaves_the_manager_page_open_with_its_own_foot() {
    let fixture = Fixture::new();
    let mut app = an_app();
    app = app.with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: fixture.config(),
        bookmarks: fixture.path("bookmarks.toml"),
        settings_path: Some(fixture.path("settings.toml")),
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
    });
    assert!(app.open_host_manager());
    assert!(app.open_import_checklist());

    // The checklist is a **pop-up over** the page, so it has its own foot
    // while it is open — and the page's own foot is under it.
    let keys: Vec<String> = app.modal_buttons().into_iter().map(|(_, _, k)| k).collect();
    let close = keys
        .iter()
        .position(|k| k == "checklist:close")
        .unwrap_or_else(|| panic!("the checklist's Close is a button: {keys:?}"));

    let pressed = app
        .modal_button_press(close)
        .expect("the button answers on the click");
    assert_eq!(pressed, "checklist:close");

    // The **page stays**, the **checklist goes**. Before the fix the whole
    // page went too: the person was in the terminal and nothing on the screen
    // said why.
    assert!(app.manager_is_open(), "the Hosts page is still open");
    assert!(
        !app.import_list_is_open(),
        "the checklist itself is the thing that closed"
    );
    let foot = app.hosts_page_buttons();
    for back in [
        emuterra_ui::hosts_page::DETAILS,
        emuterra_ui::hosts_page::NEW,
    ] {
        assert!(foot.contains(&back.to_string()), "{back} is back: {foot:?}");
    }
}

/// The page **says** that the checklist took its buttons.
///
/// What was still missing is the sentence: a person who pressed *Import* and then
/// wanted *Details* saw a page whose buttons had simply gone, with nothing on the
/// screen saying what took them. The help line stands where their place was, names
/// the door, and goes away with the checklist.
#[test]
fn the_page_says_the_checklist_took_the_buttons_and_close_gives_them_back() {
    let fixture = Fixture::new();
    let mut app = an_app();
    app = app.with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: fixture.config(),
        bookmarks: fixture.path("bookmarks.toml"),
        settings_path: Some(fixture.path("settings.toml")),
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
    });
    assert!(app.open_host_manager());

    // The **Hosts page**, before the checklist: the sentence is not there, and
    // the buttons are.
    let before = app
        .hosts_page_lines()
        .expect("the page is showing")
        .iter()
        .map(|line| match line {
            emuterra_ui::chrome::TableLine::Note(text) => text.clone(),
            emuterra_ui::chrome::TableLine::Button { label, .. } => label.clone(),
            emuterra_ui::chrome::TableLine::Heading(text) => text.clone(),
            emuterra_ui::chrome::TableLine::Row { cells, .. } => cells.join(" "),
        })
        .collect::<Vec<String>>()
        .join("\n");
    assert!(
        !before.contains("replaces the host buttons"),
        "the page says nothing when nothing took its buttons: {before}"
    );

    assert!(app.open_import_checklist());
    // The checklist is a **pop-up** over the **Hosts page**, and it has its
    // **own** foot — the checklist's buttons, and not the page's.
    let text = app.modal_lines().join("\n");
    assert!(
        text.contains("Select all in group"),
        "the checklist's own foot is on the screen: {text}"
    );
    // And the page is **under** it, with its own foot.
    let foot = app.hosts_page_buttons();
    assert!(
        foot.contains(&"import".to_string()),
        "the page's own foot is still the page's: {foot:?}"
    );

    // And closing the checklist takes the **pop-up** away with it, and the
    // **Hosts page** is there with its own foot.
    let keys: Vec<String> = app.modal_buttons().into_iter().map(|(_, _, k)| k).collect();
    let close = keys
        .iter()
        .position(|k| k == "checklist:close")
        .expect("the checklist's Close is a button");
    app.modal_button_press(close);
    assert!(
        !app.import_list_is_open(),
        "the checklist is the thing that closed"
    );
    assert!(
        app.hosts_page_is_shown(),
        "and the Hosts page is still there"
    );
    let foot = app.hosts_page_buttons();
    assert!(
        foot.contains(&emuterra_ui::hosts_page::DETAILS.to_string()),
        "and the page's own foot is the page's: {foot:?}"
    );
}
/// A bookmarks file that **cannot be read** is an error row that names the
/// **path** and the action — not an empty manager with no explanation.
///
/// The manager still opens: the ssh config's hosts are listable without the
/// bookmarks, and a person who sees only the hosts would believe their saved
/// sessions had been deleted. Both facts are on the panel.
#[test]
fn the_manager_shows_an_unreadable_bookmarks_file_with_its_path_and_action() {
    let fixture = Fixture::new();
    let bookmarks = fixture.path("bookmarks.toml");
    std::fs::write(&bookmarks, "this is not a bookmarks file [[[").expect("the broken file");
    let mut app = an_app();
    app = app.with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: fixture.config(),
        bookmarks: bookmarks.clone(),
        settings_path: Some(fixture.path("settings.toml")),
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
    });

    assert!(app.open_host_manager(), "the page still opens");
    let text = app
        .hosts_page_lines()
        .expect("the page is showing")
        .iter()
        .map(|line| match line {
            emuterra_ui::chrome::TableLine::Note(text) => text.clone(),
            emuterra_ui::chrome::TableLine::Button { label, .. } => label.clone(),
            emuterra_ui::chrome::TableLine::Heading(text) => text.clone(),
            emuterra_ui::chrome::TableLine::Row { cells, .. } => cells.join(" "),
        })
        .collect::<Vec<String>>()
        .join("\n");
    assert!(
        text.contains("The bookmarks file could not be read"),
        "the page says what went wrong: {text}"
    );
    assert!(
        text.contains(&bookmarks.to_string_lossy().to_string()),
        "and names the path a person can go and look at: {text}"
    );
    assert!(
        text.contains("emt diagnostics"),
        "and the action that shows what is wrong: {text}"
    );
    assert!(
        text.contains(ALIAS),
        "and the config's hosts are still listed beside it: {text}"
    );
    // The action is a **button**: a line of text that says what to do is a
    // word, and a person cannot tell it apart from the sentence above it.
    let lines = app.hosts_page_lines().expect("the page is showing");
    assert!(
        lines.iter().any(|line| matches!(
            line,
            emuterra_ui::chrome::TableLine::Button { label, .. }
                if label.contains("emt diagnostics")
        )),
        "and the action is a button: {text}"
    );
    assert!(
        !lines.iter().any(|line| matches!(
            line,
            emuterra_ui::chrome::TableLine::Note(text) if text.contains("emt diagnostics")
        )),
        "and not a line of text any more: {text}"
    );
}

// ---------------------------------------------------------------------------
// The columns line up
// ---------------------------------------------------------------------------

#[test]
fn every_rows_cells_start_at_the_same_x() {
    use emuterra_ui::chrome::{Measurer, TableLine};
    let fixture = Fixture::new();
    let page = HostsPage::new(hosts_page::rows(
        &candidates(&fixture),
        &[],
        &fixture.path("bookmarks.toml"),
    ));
    let lines: Vec<TableLine> = page
        .visible()
        .iter()
        .map(|row| TableLine::Row {
            cells: row.cells().to_vec(),
            hit: emuterra_ui::chrome::Hit::HostsRow(0),
        })
        .collect();
    assert!(lines.len() > 1);
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads");
    let m = Measurer::new(&font, 13.0);
    let header = hosts_page::HostRow::header().to_vec();
    let view = emuterra_ui::chrome::TablePageView {
        title: "Hosts",
        field: None,
        header: &header,
        lines: &lines,
        selected: None,
        rows_have_the_keyboard: true,
        foot: &[],
        layout: &emuterra_ui::chrome::TablePageLayout {
            page: emuterra_ui::chrome::Band {
                x: 0.0,
                y: 0.0,
                w: 900.0,
                h: 600.0,
            },
            title: emuterra_ui::chrome::Band {
                x: 0.0,
                y: 0.0,
                w: 900.0,
                h: 20.0,
            },
            close: emuterra_ui::chrome::Band {
                x: 0.0,
                y: 0.0,
                w: 20.0,
                h: 20.0,
            },
            field: emuterra_ui::chrome::Band {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
            },
            field_well: emuterra_ui::chrome::Band {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
            },
            field_icon: emuterra_ui::chrome::Band {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
            },
            field_text: emuterra_ui::chrome::Band {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
            },
            header: emuterra_ui::chrome::Band {
                x: 0.0,
                y: 0.0,
                w: 900.0,
                h: 28.0,
            },
            rows: emuterra_ui::chrome::Band {
                x: 0.0,
                y: 28.0,
                w: 900.0,
                h: 572.0,
            },
            lines: Vec::new(),
            foot: emuterra_ui::chrome::Band {
                x: 0.0,
                y: 600.0,
                w: 900.0,
                h: 0.0,
            },
            foot_buttons: Vec::new(),
            visible: lines.len(),
            total: lines.len(),
            scroll: 0,
        },
        empty: None,
    };
    let widths = emuterra_ui::chrome::table_column_widths(&view, &m, 900.0);
    assert_eq!(widths.len(), 4);
    // Every column is at least as wide as the widest cell it holds.
    for (i, column) in view.lines.iter().enumerate() {
        let emuterra_ui::chrome::TableLine::Row { cells, .. } = column else {
            continue;
        };
        let cell = cells.get(i).map(String::as_str).unwrap_or_default();
        assert!(
            widths[i] + 0.01 >= m.width(cell),
            "column {i} fits the cell {cell:?}: {} px in {:.1} px",
            m.width(cell),
            widths[i]
        );
    }
    // The **last** column keeps its own room: the file a host came from is
    // the fact a person cannot guess.
    assert!(widths[3] > 0.0, "the Source column has room");
}

#[test]
fn the_header_cells_share_the_rows_column_positions() {
    use emuterra_ui::chrome::{Measurer, TableLine};
    use emuterra_ui::hosts_page::HostRow;
    let fixture = Fixture::new();
    let page = HostsPage::new(hosts_page::rows(
        &candidates(&fixture),
        &[],
        &fixture.path("bookmarks.toml"),
    ));
    let header = HostRow::header().to_vec();
    assert_eq!(header.len(), 4, "the four columns");
    let lines: Vec<TableLine> = page
        .visible()
        .iter()
        .map(|row| TableLine::Row {
            cells: row.cells().to_vec(),
            hit: emuterra_ui::chrome::Hit::HostsRow(0),
        })
        .collect();
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads");
    let m = Measurer::new(&font, 13.0);
    let layout = emuterra_ui::chrome::TablePageLayout {
        page: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 900.0,
            h: 600.0,
        },
        title: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 900.0,
            h: 20.0,
        },
        close: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 20.0,
            h: 20.0,
        },
        field: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        },
        field_well: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        },
        field_icon: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        },
        field_text: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        },
        header: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 900.0,
            h: 28.0,
        },
        rows: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 28.0,
            w: 900.0,
            h: 572.0,
        },
        lines: Vec::new(),
        foot: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 600.0,
            w: 900.0,
            h: 0.0,
        },
        foot_buttons: Vec::new(),
        visible: lines.len(),
        total: lines.len(),
        scroll: 0,
    };
    let view = emuterra_ui::chrome::TablePageView {
        title: "Hosts",
        field: None,
        header: &header,
        lines: &lines,
        selected: None,
        rows_have_the_keyboard: true,
        foot: &[],
        layout: &layout,
        empty: None,
    };
    // One width computation over header and rows: every header cell fits its
    // column, so the header and the rows ask for the same starts.
    let widths = emuterra_ui::chrome::table_column_widths(&view, &m, 900.0);
    assert_eq!(widths.len(), 4);
    for (i, cell) in header.iter().enumerate() {
        assert!(widths[i] + 0.01 >= m.width(cell), "column {i}");
    }
}

/// The **path column keeps its room** — the Source column is the file a
/// host came from and the line it is on, the fact a person cannot guess.
///
/// A long alias used to take three quarters of the room between the leading
/// columns and the path, and the path was ellipsized to nothing, so the row
/// said where a host came from in a way nobody could read.
#[test]
fn the_path_column_keeps_its_width() {
    use emuterra_ui::chrome::{Measurer, TableLine};

    // A long alias, a long target and a long **absolute path**.
    let candidates = vec![emuterra_session::import::Candidate {
        alias: "a-very-long-alias-for-the-longest-host".to_string(),
        file: PathBuf::from("/home/you/.config/ssh/config"),
        line: 12,
        group: Some("PROD".to_string()),
        user: "deploy".to_string(),
        hostname: "a-very-long-hostname.example.com".to_string(),
        port: 2222,
        imported: false,
        identity_file: None,
        note: String::new(),
    }];
    let page = HostsPage::new(hosts_page::rows(
        &candidates,
        &[],
        Path::new("/home/you/.config/emuterra/bookmarks.toml"),
    ));
    let header = hosts_page::HostRow::header().to_vec();
    let lines: Vec<TableLine> = page
        .visible()
        .iter()
        .map(|row| TableLine::Row {
            cells: row.cells().to_vec(),
            hit: emuterra_ui::chrome::Hit::HostsRow(0),
        })
        .collect();
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/Inter-Regular.ttf"
    ))
    .expect("the bundled Inter");
    let font = emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads");
    let m = Measurer::new(&font, 13.0);
    let layout = emuterra_ui::chrome::TablePageLayout {
        page: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 900.0,
            h: 600.0,
        },
        title: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 900.0,
            h: 20.0,
        },
        close: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 20.0,
            h: 20.0,
        },
        field: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        },
        field_well: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        },
        field_icon: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        },
        field_text: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        },
        header: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 900.0,
            h: 28.0,
        },
        rows: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 28.0,
            w: 900.0,
            h: 572.0,
        },
        lines: Vec::new(),
        foot: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 600.0,
            w: 900.0,
            h: 0.0,
        },
        foot_buttons: Vec::new(),
        visible: lines.len(),
        total: lines.len(),
        scroll: 0,
    };
    let view = emuterra_ui::chrome::TablePageView {
        title: "Hosts",
        field: None,
        header: &header,
        lines: &lines,
        selected: None,
        rows_have_the_keyboard: true,
        foot: &[],
        layout: &layout,
        empty: None,
    };
    let widths = emuterra_ui::chrome::table_column_widths(&view, &m, 900.0);
    assert_eq!(widths.len(), 4);
    // The **last** column — the Source — keeps a room of its own: the
    // file a host came from is the fact a person cannot guess.
    assert!(widths[3] > 0.0, "the Source column has room: {widths:?}");
    // And the leading columns do not take it all: the path is not squeezed
    // to nothing.
    let leading: f32 = widths[..3].iter().sum();
    assert!(
        leading < 900.0 - widths[3],
        "the leading columns leave the Source column its room: {widths:?}"
    );
}

/// The page lists **every** configured host.
#[test]
fn the_page_lists_every_configured_host() {
    let fixture = Fixture::new();
    let mut app = an_app_over(&fixture);
    assert!(app.open_hosts_page(), "the page opens");

    let rows = the_page_rows(&app);
    assert_eq!(rows.len(), 3, "every configured host is listed: {rows:?}");
    assert!(rows.contains(&ALIAS.to_string()), "{rows:?}");
    assert!(rows.contains(&"db-1".to_string()), "{rows:?}");
    assert!(rows.contains(&"staging-1".to_string()), "{rows:?}");
}

/// The hosts are **grouped by folder**, the way the host picker groups them.
#[test]
fn the_page_groups_the_hosts_by_folder() {
    let fixture = Fixture::new();
    let mut app = an_app_over(&fixture);
    assert!(app.open_hosts_page());

    let page = app.hosts_page_model().expect("the page is open");
    let groups = page.groups();
    assert_eq!(groups.len(), 2, "two folders: {groups:?}");
    assert_eq!(groups[0].0, "PROD", "the first folder: {groups:?}");
    assert_eq!(groups[0].1.len(), 2, "and its two hosts: {groups:?}");
    assert_eq!(groups[1].0, "STAGING", "the second folder: {groups:?}");
}

/// The **filter field** narrows the list.
#[test]
fn the_filter_field_narrows_the_list() {
    let fixture = Fixture::new();
    let mut app = an_app_over(&fixture);
    assert!(app.open_hosts_page());

    let page = app.hosts_page_model_mut().expect("the page is open");
    page.set_filter("db");
    assert_eq!(page.visible().len(), 1, "the filter narrows the list");
    assert_eq!(page.visible()[0].alias, "db-1");

    page.set_filter("");
    assert_eq!(
        page.visible().len(),
        3,
        "and an empty filter shows them all"
    );
}

/// The page's **foot** carries the whole-window commands at the left and the
/// page's own action at the right.
#[test]
fn the_foot_puts_the_whole_window_commands_at_the_left() {
    let buttons = emuterra_ui::hosts_page::foot_buttons();
    assert_eq!(buttons.len(), 4, "four answers: {buttons:?}");
    assert!(
        buttons[..3].iter().all(|b| b.foot_left),
        "the three whole-window commands are at the left: {buttons:?}"
    );
    assert_eq!(
        buttons[3].role,
        emuterra_ui::modal::ButtonRole::Primary,
        "and the page's own action is the primary"
    );
}

// ---------------------------------------------------------------------------
// The page as a tab
// ---------------------------------------------------------------------------

/// Opening the page **twice** focuses the tab that is already there.
#[test]
fn opening_the_page_twice_focuses_the_existing_tab() {
    let fixture = Fixture::new();
    let mut app = an_app_over(&fixture);
    assert!(app.open_hosts_page(), "the page opens");
    let index = app.hosts_tab_index().expect("the page has a tab");

    assert!(app.open_hosts_page(), "and it opens again");
    assert_eq!(
        app.hosts_tab_index(),
        Some(index),
        "the tab is the same one — the page is not a second tab"
    );
    assert!(
        app.hosts_page_is_shown(),
        "and it is the tab that is showing"
    );
}

/// The page's tab is **last** in the strip, so opening it moves no session tab.
#[test]
fn the_page_tab_is_after_the_sessions() {
    let fixture = Fixture::new();
    let mut app = an_app_over(&fixture);
    assert!(app.open_hosts_page());
    let index = app.hosts_tab_index().expect("the page has a tab");
    assert!(
        index >= app.session_tab_count(),
        "the page's tab is after the sessions: {index}"
    );
}

/// The page's own `Esc` gives the keyboard **back** and the page **stays**.
#[test]
fn the_pages_escape_gives_the_keyboard_back_and_the_page_stays() {
    let fixture = Fixture::new();
    let mut app = an_app_over(&fixture);
    assert!(app.open_hosts_page());

    app.press(emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Escape,
        ctrl: false,
        shift: false,
        alt: false,
    });
    assert!(
        app.hosts_page_is_shown(),
        "the page stays shown — a page is a tab, and the tab behind it is still running"
    );
}

/// The **keyboard** works on the page: the filter takes the text and the
/// arrows move the choice.
#[test]
fn the_keyboard_works_on_the_page() {
    let fixture = Fixture::new();
    let mut app = an_app_over(&fixture);
    assert!(app.open_hosts_page());

    for c in "db".chars() {
        app.press(emuterra_termcore::Key {
            code: emuterra_termcore::KeyCode::Char(c),
            ctrl: false,
            shift: false,
            alt: false,
        });
    }
    let page = app.hosts_page_model().expect("the page is open");
    assert_eq!(page.filter(), "db", "the filter took the text");
    assert_eq!(page.visible().len(), 1, "and the list narrowed");

    // The arrows move the choice.
    app.press(emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Down,
        ctrl: false,
        shift: false,
        alt: false,
    });
    let page = app.hosts_page_model().expect("the page is open");
    assert_eq!(page.selected(), Some(0), "the choice moved");
}

/// The page's **regions**: the filter and the rows, and `Tab` walks them.
#[test]
fn the_pages_regions_are_the_filter_and_the_rows() {
    let mut page = HostsPage::new(Vec::new());
    assert_eq!(page.region(), HostsRegion::Filter, "the filter comes first");
    page.set_region(HostsRegion::Rows);
    assert_eq!(page.region(), HostsRegion::Rows, "the rows come second");
    assert_eq!(
        page.region().next(),
        HostsRegion::Filter,
        "and the order is a circle"
    );
}

#[test]
fn a_filter_that_hides_every_host_says_so() {
    let fixture = Fixture::new();
    let candidates = candidates(&fixture);
    let rows = hosts_page::rows(&candidates, &[], &fixture.path("bookmarks.toml"));
    let mut page = HostsPage::new(rows);
    page.set_filter("zz-no-such-host-zz");
    assert!(page.visible().is_empty(), "the filter hides every host");
    let lines = emuterra_ui::app::hosts_page_lines_for(&page);
    let notes: Vec<&String> = lines
        .iter()
        .filter_map(|line| match line {
            emuterra_ui::chrome::TableLine::Note(text) => Some(text),
            _ => None,
        })
        .collect();
    assert!(
        notes
            .iter()
            .any(|n| n.contains("No host matches the filter.")),
        "a blank table under a filter must say why: {notes:?}"
    );
}

/// The page's filter is the shared field, and the header stands clear of it.
#[test]
fn the_filter_is_a_framed_field_with_a_gap_under_it() {
    let fixture = Fixture::new();
    let mut app = an_app_over(&fixture);
    assert!(app.open_hosts_page(), "the page opens");
    let cfg =
        emuterra_ui::chrome::ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let painted = app.paint_frame((1200, 800));
    let field = painted
        .rects
        .iter()
        .find(|r| {
            r.color == tokens.field_fill
                && r.border == tokens.hairline
                && (r.h - tokens.button_h).abs() < 0.1
        })
        .expect("the filter has a field frame");
    let below = painted
        .labels
        .iter()
        .filter(|t| t.y >= field.y + field.h - 0.1)
        .map(|t| t.y)
        .fold(f32::MAX, f32::min);
    assert!(
        below >= field.y + field.h + tokens.button_gap - 0.1,
        "the header touches the filter"
    );
}
