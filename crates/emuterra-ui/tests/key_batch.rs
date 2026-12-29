//! The **folder checklist** and the window's *Install key…* / *Rotate key…*
//! choice.
//!
//! ## What is under test
//!
//! * the rows and their states come from the **facts** — the bookmarks and the
//!   key directory — and a sub-folder's hosts are not the folder's;
//! * **no row starts without a click**: opening the panel and letting the
//!   window tick connects to nothing (the fixture servers count connections);
//! * *Run* on one row runs **only** that host — the other server sees no
//!   connection and the other rows keep their state — and the panel **waits**
//!   afterwards: no next row starts;
//! * a failure colours **only** its row, with the step and both states;
//! * reopening the panel shows the same states;
//! * one row at a time;
//! * the rows' colours are audited pairs;
//! * the host panel and the host menu offer *Install key…* **or** *Rotate
//!   key…*, never both.
//!
//! ## The fixture
//!
//! In-process servers in **shell mode**, each accepting one password from a
//! `MemoryStore` — never the OS keyring. Every address is `127.0.0.1`.
//!
//! ## Windows
//!
//! The run tests need the server-side shell and are Unix-only; the rest is
//! not.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use emuterra_core::key_scope::Operation;
use emuterra_core::password::{PasswordPolicy, SessionCache};
use emuterra_secrets::{MemoryStore, SecretStore};
#[cfg(unix)]
use emuterra_secrets::{Secret, SecretKey};
use emuterra_session::bookmarks::{Bookmark, BookmarkStore};
use emuterra_ui::connect::PasswordSetup;
use emuterra_ui::context_menu::{ContextAction, Rows};
use emuterra_ui::key_batch_dialog::{KeyBatch, RowState};
#[cfg(unix)]
use emuterra_ui::modal::Tone;
use emuterra_ui::rotate_dialog::RotationSource;

/// The password every fixture server accepts.
#[cfg(unix)]
const MARKER: &str = "MARKER-SECRET-123";

const USER: &str = "tester";

/// A directory, a config, a bookmark store and the servers.
struct Fixture {
    dir: tempfile::TempDir,
    store: Arc<MemoryStore>,
    #[cfg(unix)]
    runtime: tokio::runtime::Runtime,
    #[cfg(unix)]
    servers: Vec<(String, emuterra_sshcore::test_support::TestServerHandle)>,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a directory");
        std::fs::create_dir_all(dir.path().join("ssh")).expect("the ssh directory");
        Self {
            dir,
            store: Arc::new(MemoryStore::new()),
            #[cfg(unix)]
            runtime: tokio::runtime::Runtime::new().expect("a runtime"),
            #[cfg(unix)]
            servers: Vec::new(),
        }
    }

    fn config(&self) -> PathBuf {
        self.dir.path().join("ssh").join("config")
    }

    fn bookmarks(&self) -> BookmarkStore {
        BookmarkStore::with_settings(
            self.dir.path().join("bookmarks.toml"),
            self.dir.path().join("settings.toml"),
        )
    }

    fn source(&self) -> RotationSource {
        RotationSource {
            ssh_config: self.config(),
            bookmarks: self.dir.path().join("bookmarks.toml"),
            settings_path: Some(self.dir.path().join("settings.toml")),
            key_type: "ed25519".to_string(),
            key_scope: "group".to_string(),
            store_known_hosts: true,
            changed_key_policy: emuterra_session::host_key_audit::ChangedKeyPolicy::Ask,
            passwords: PasswordSetup {
                store: Arc::clone(&self.store) as Arc<dyn SecretStore>,
                policy: PasswordPolicy::Ask,
                cache: Arc::new(SessionCache::new(Duration::from_secs(0))),
            },
        }
    }

    /// A bookmark in `folder` and a config block for `alias` at `port`.
    fn bookmark(&self, alias: &str, folder: &str, port: u16) {
        let mut config = std::fs::read_to_string(self.config()).unwrap_or_default();
        let _ = write!(
            config,
            "Host {alias}\n    HostName 127.0.0.1\n    Port {port}\n    User {USER}\n    \
             UserKnownHostsFile {}\n    StrictHostKeyChecking ask\n",
            self.dir.path().join("known_hosts").display()
        );
        std::fs::write(self.config(), config).expect("the config");
        self.bookmarks()
            .upsert(Bookmark {
                name: alias.to_string(),
                alias: Some(alias.to_string()),
                group: Some(folder.to_string()),
                ..Default::default()
            })
            .expect("the bookmark");
    }

    /// A host with a real server that accepts the password, and reads the
    /// accepted keys from its file (`live`) or keeps the list it started with.
    #[cfg(unix)]
    fn host(&mut self, alias: &str, folder: &str, live: bool) {
        use emuterra_sshcore::test_support::{ed25519_key, spawn, ServerOptions};
        let home = self.dir.path().join(format!("home-{alias}"));
        std::fs::create_dir_all(home.join(".ssh")).expect("the server's .ssh");
        std::fs::write(home.join(".ssh").join("authorized_keys"), "").expect("authorized_keys");
        let host_key = ed25519_key();
        let (listener, port) = self.runtime.block_on(async {
            let l = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                .await
                .expect("a listener");
            let port = l.local_addr().expect("the address").port();
            (l, port)
        });
        let server = self.runtime.block_on(spawn(
            ServerOptions {
                host_key: host_key.clone(),
                password: Some(MARKER.to_string()),
                shell_home: Some(home),
                authorized_keys_live: live,
                ..Default::default()
            },
            listener,
        ));
        let known_hosts = self.dir.path().join("known_hosts");
        let mut known =
            emuterra_core::known_hosts::KnownHosts::load(std::slice::from_ref(&known_hosts))
                .expect("the store");
        known
            .append(
                &known_hosts,
                "127.0.0.1",
                port,
                &emuterra_sshcore::HostKeyEntry::new(host_key.public_key().clone()),
                false,
            )
            .expect("the host key");
        self.store
            .set(
                &SecretKey::ssh("127.0.0.1", port, USER),
                &Secret::new(MARKER),
            )
            .expect("the password");
        self.bookmark(alias, folder, port);
        self.servers.push((alias.to_string(), server));
    }

    #[cfg(unix)]
    fn connections(&self, alias: &str) -> u32 {
        self.servers
            .iter()
            .find(|(a, _)| a == alias)
            .map(|(_, s)| s.connections())
            .expect("a server of the fixture")
    }
}

/// The real worker, with a bridge nobody answers: every host is already in
/// `known_hosts` and every password is in the store, so nothing is asked.
#[cfg(unix)]
fn real_start(
    source: RotationSource,
) -> impl FnOnce(&str, Operation) -> emuterra_ui::rotate_dialog::RotationWorker {
    move |name, operation| {
        let (bridge, inbox) = emuterra_ui::prompt::prompt_channel();
        // The inbox is kept alive by the worker's own thread: dropping it
        // would close the bridge, and a closed bridge answers "cancel".
        std::mem::forget(inbox);
        emuterra_ui::rotate_dialog::start(name, operation, None, source, bridge)
    }
}

#[cfg(unix)]
fn states(batch: &KeyBatch) -> Vec<RowState> {
    (0..batch.names().len())
        .map(|i| batch.state(i).expect("a row"))
        .collect()
}

#[cfg(unix)]
#[test]
fn the_rows_come_from_the_facts_and_a_subfolder_is_not_the_folder() {
    let mut fixture = Fixture::new();
    fixture.host("web-1", "WEB", true);
    fixture.host("web-2", "WEB", true);
    fixture.host("app-1", "WEB/EU", true);
    let batch = KeyBatch::open("WEB", &fixture.source()).expect("the folder");
    assert_eq!(
        batch.names(),
        vec!["web-1".to_string(), "web-2".to_string()]
    );
    assert_eq!(states(&batch), vec![RowState::NotDone, RowState::NotDone]);
    let text: Vec<String> = batch.modal().rows.iter().map(|r| r.text()).collect();
    assert!(
        text.iter()
            .any(|l| l.contains("web-1") && l.contains("not done") && l.contains("install")),
        "each row says its state in a word: {text:?}"
    );
}

#[cfg(unix)]
#[test]
fn no_row_starts_without_a_click() {
    let mut fixture = Fixture::new();
    fixture.host("web-1", "WEB", true);
    fixture.host("web-2", "WEB", true);
    let source = fixture.source();
    let mut batch = KeyBatch::open("WEB", &source).expect("the folder");
    for _ in 0..20 {
        assert!(!batch.tick(&source), "nothing to tick: nothing runs");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!batch.is_running());
    assert_eq!(
        fixture.connections("web-1"),
        0,
        "no connection without a click"
    );
    assert_eq!(
        fixture.connections("web-2"),
        0,
        "no connection without a click"
    );
}

#[cfg(unix)]
#[test]
fn run_on_one_row_runs_only_that_host_and_the_panel_waits() {
    let mut fixture = Fixture::new();
    fixture.host("web-1", "WEB", true);
    fixture.host("web-2", "WEB", true);
    let source = fixture.source();
    let mut batch = KeyBatch::open("WEB", &source).expect("the folder");

    assert!(batch.run_with(0, real_start(source.clone())));
    assert_eq!(batch.state(0), Some(RowState::Running));
    assert_eq!(batch.state(0).map(RowState::tone), Some(Tone::Warning));
    batch.wait(&source);

    assert_eq!(states(&batch), vec![RowState::Done, RowState::NotDone]);
    assert!(fixture.connections("web-1") >= 2, "web-1 was installed");
    assert_eq!(fixture.connections("web-2"), 0, "web-2 was not touched");
    assert!(!batch.is_running(), "no next row started by itself");
    for _ in 0..10 {
        batch.tick(&source);
    }
    assert_eq!(
        fixture.connections("web-2"),
        0,
        "and still not, after more frames"
    );

    // The second row reuses the folder's key the first one made.
    assert!(batch.run_with(1, real_start(source.clone())));
    batch.wait(&source);
    assert_eq!(states(&batch), vec![RowState::Done, RowState::Done]);
    let identities: Vec<Option<String>> = fixture
        .bookmarks()
        .load()
        .expect("bookmarks")
        .into_iter()
        .map(|b| b.identity_file)
        .collect();
    assert_eq!(identities[0], identities[1], "one key for the folder");
}

#[cfg(unix)]
#[test]
fn a_failure_colours_only_its_row_and_names_the_step() {
    let mut fixture = Fixture::new();
    fixture.host("web-1", "WEB", true);
    // This server never reads its file again, so the new key is refused.
    fixture.host("web-2", "WEB", false);
    let source = fixture.source();
    let mut batch = KeyBatch::open("WEB", &source).expect("the folder");

    assert!(batch.run_with(1, real_start(source.clone())));
    batch.wait(&source);
    assert_eq!(states(&batch), vec![RowState::NotDone, RowState::Failed]);
    let rows = batch.modal().rows;
    // The table's State cell carries the colour; the failing step is a bar.
    let cells: Vec<(String, Vec<(Tone, String)>)> = rows
        .iter()
        .filter_map(|r| match r {
            emuterra_ui::modal::ModalRow::Choice { label, .. } => {
                let mut cells = label.split(emuterra_ui::modal::CELL_SEPARATOR);
                let host = cells.next()?.to_string();
                Some((host, emuterra_ui::modal::cell_runs(cells.next()?)))
            }
            _ => None,
        })
        .collect();
    assert!(
        cells
            .iter()
            .any(|(host, runs)| host == "web-2" && runs == &[(Tone::Error, "failed".to_string())]),
        "the failed host's State cell is red: {cells:?}"
    );
    assert!(
        cells.iter().any(
            |(host, runs)| host == "web-1" && runs == &[(Tone::Plain, "not done".to_string())]
        ),
        "the other row keeps its state and its colour: {cells:?}"
    );
    assert!(
        rows.iter().any(|r| matches!(r, emuterra_ui::modal::ModalRow::InfoBar { tone: Tone::Error, text } if text.contains("step 3 (verify)"))),
        "the failing step and both states are in a bar"
    );
    assert_eq!(fixture.connections("web-1"), 0);
    assert!(
        !format!("{rows:?}").contains(MARKER),
        "no row carries the password"
    );

    // A failed row can be run again.
    assert!(batch.run_with(1, real_start(source.clone())));
    batch.wait(&source);
}

#[cfg(unix)]
#[test]
fn reopening_the_panel_shows_the_same_states() {
    let mut fixture = Fixture::new();
    fixture.host("web-1", "WEB", true);
    fixture.host("web-2", "WEB", true);
    let source = fixture.source();
    let mut batch = KeyBatch::open("WEB", &source).expect("the folder");
    assert!(batch.run_with(0, real_start(source.clone())));
    batch.wait(&source);
    let before = states(&batch);
    drop(batch);
    let again = KeyBatch::open("WEB", &source).expect("the folder again");
    assert_eq!(states(&again), before);
}

/// One row at a time: the folder's key is made by the first run that needs it.
#[test]
fn a_second_run_while_one_runs_is_refused() {
    let fixture = Fixture::new();
    fixture.bookmark("web-1", "WEB", 1);
    fixture.bookmark("web-2", "WEB", 2);
    let source = fixture.source();
    let mut batch = KeyBatch::open("WEB", &source).expect("the folder");
    // A worker that never finishes: the test's own, so nothing connects.
    let (_tx, rx) = std::sync::mpsc::channel();
    let handle = std::thread::spawn(|| {});
    assert!(batch.run_with(0, |_, _| {
        emuterra_ui::rotate_dialog::RotationWorker::new(rx, handle)
    }));
    assert!(!batch.run_with(1, |_, _| panic!("the second row must not start")));
    assert!(batch
        .note()
        .is_some_and(|n| n.contains("one host at a time")));
    assert_eq!(batch.state(1), Some(RowState::NotDone));
}

/// The note a run leaves is the **catalogue's**, and the English is the
/// sentence the panel drew before the catalogue held it.
///
/// The note used to be a `format!` of two words — the host's name and the
/// operation's word — and the operation's word was the English the CLI
/// prints. Both are the catalogue's now: the frame is a key and the
/// operation is a key of its own.
#[test]
fn the_note_a_run_leaves_names_the_host_and_the_operation() {
    let fixture = Fixture::new();
    fixture.bookmark("web-1", "WEB", 1);
    let source = fixture.source();
    let mut batch = KeyBatch::open("WEB", &source).expect("the folder");
    // A worker that never finishes: the test's own, so nothing connects.
    let (_tx, rx) = std::sync::mpsc::channel();
    let handle = std::thread::spawn(|| {});
    assert!(batch.run_with(0, |_, _| {
        emuterra_ui::rotate_dialog::RotationWorker::new(rx, handle)
    }));
    assert_eq!(
        batch.note(),
        Some("web-1 — install"),
        "the note is not the sentence the panel drew before the catalogue held it"
    );
}

/// The rows' colours are audited pairs: text level on the panel's surface.
#[test]
fn the_rows_colours_are_audited_text_pairs() {
    use emuterra_session::themes::{Level, Role, PAIRS};
    for role in [Role::Warning, Role::Success, Role::Danger] {
        assert!(
            PAIRS
                .iter()
                .any(|p| p.fg == role && p.bg == Role::Surface1 && p.level == Level::Text),
            "{role:?} on surface-1 is audited at text level"
        );
    }
    assert!(emuterra_session::themes::audit_all().is_empty());
}

/// The host menu offers *Install key…* **or** *Rotate key…* — never both.
#[test]
fn the_host_menu_offers_install_or_rotate_never_both() {
    let has = |rows: Rows, action: ContextAction| rows.items().iter().any(|i| i.action == action);
    assert!(has(Rows::Host, ContextAction::RotateKey));
    assert!(!has(Rows::Host, ContextAction::InstallKey));
    assert!(has(Rows::HostNoKey, ContextAction::InstallKey));
    assert!(!has(Rows::HostNoKey, ContextAction::RotateKey));
    assert!(has(Rows::FolderRotate, ContextAction::RotateFolder));
    assert!(has(Rows::FolderInstall, ContextAction::InstallFolder));
    for rows in [Rows::FolderRotate, Rows::FolderInstall] {
        assert!(has(rows, ContextAction::FolderKey));
    }
}

/// The facts decide which: no key → install, a key → rotate.
#[test]
fn the_operation_is_a_fact_about_the_host() {
    let fixture = Fixture::new();
    fixture.bookmark("web-1", "WEB", 1);
    let source = fixture.source();
    let facts = emuterra_ui::rotate_dialog::host_facts("web-1", &source).expect("the host");
    assert_eq!(facts.operation, Operation::Install);
    assert_eq!(
        facts.default_target,
        emuterra_core::key_scope::KeyTarget::Folder("WEB".to_string())
    );
    let modal = emuterra_ui::rotate_dialog::setup_modal(&facts);
    assert_eq!(modal.title, "Install a key on web-1");
    let form: Vec<String> = modal.rows.iter().map(|r| r.text()).collect();
    assert!(
        form.iter()
            .any(|l| l.contains("New key for this host (default)")),
        "{form:?}"
    );

    let key = fixture.dir.path().join("ssh").join("id_web");
    std::fs::write(&key, "a key file").expect("a key");
    let mut b = fixture.bookmarks().load().expect("bookmarks")[0].clone();
    b.identity_file = Some(key.display().to_string());
    fixture.bookmarks().upsert(b).expect("the bookmark");
    let facts = emuterra_ui::rotate_dialog::host_facts("web-1", &source).expect("the host");
    assert_eq!(facts.operation, Operation::Rotate);
}

/// The host panel's button follows the same fact.
#[test]
fn the_host_panel_offers_install_for_a_host_without_a_key() {
    let fixture = Fixture::new();
    fixture.bookmark("web-1", "WEB", 1);
    let source = emuterra_ui::host_details_dialog::HostSource {
        ssh_config: fixture.config(),
        bookmarks: fixture.dir.path().join("bookmarks.toml"),
        settings_path: Some(fixture.dir.path().join("settings.toml")),
        store: Arc::new(MemoryStore::new()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
    };
    let panel =
        emuterra_ui::host_details_dialog::HostPanel::open("web-1", &source).expect("the panel");
    let text = panel
        .modal()
        .rows
        .iter()
        .map(|r| r.text())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("Install key…"), "{text}");
    assert!(!text.contains("Rotate key…"), "{text}");
}

/// A folder row's path is its labels from the root down — `WEB/EU`.
#[test]
fn a_folder_row_is_named_by_its_whole_path() {
    use emuterra_ui::chrome::{RowKind, TreeRow};
    let s = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let folder = |depth, label: &str| TreeRow {
        depth,
        label: label.to_string(),
        kind: RowKind::Folder { expanded: true },
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    };
    let host = |depth, label: &str| TreeRow {
        depth,
        label: label.to_string(),
        kind: RowKind::Session,
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    };
    let app = emuterra_ui::app::TerminalApp::with_session(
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
    .with_tree(
        vec![
            folder(0, "A"),
            folder(1, "C"),
            host(2, "app-1"),
            folder(0, "B"),
            host(1, "app-3"),
            folder(1, "C"),
            host(2, "app-2"),
        ],
        "hosts".to_string(),
    );
    assert_eq!(app.folder_path_of_row(1).as_deref(), Some("A/C"));
    assert_eq!(app.folder_path_of_row(5).as_deref(), Some("B/C"));
    assert_eq!(app.folder_path_of_row(3).as_deref(), Some("B"));
    assert_eq!(app.folder_path_of_row(2), None, "a host is not a folder");
}

/// **The operation's word is derived from the operation itself**.
///
/// The panel does not carry a table of the operations: it reads the
/// operation's own word ([`Operation::as_str`]) and asks the catalogue for the
/// row named after it. This pins the **convention** — the key is the prefix
/// and the operation's own word — so a row renamed in the catalogue and not in
/// the operation fails the build, and so the English a person reads is the
/// operation's own word and not a second copy of it.
#[test]
fn the_operations_word_is_derived_from_the_operation() {
    let operations = [Operation::Install, Operation::Rotate];
    for operation in operations {
        let key = format!("key-batch-dialog.operation-{}", operation.as_str());
        let english = emuterra_session::i18n::english_text(&key)
            .unwrap_or_else(|| panic!("the catalogue has no row for `{key}`"));
        assert_eq!(
            english,
            operation.as_str(),
            "`{key}` does not carry the operation's own word"
        );
        // The **Serbian** row, read out of the Serbian catalogue itself: the
        // global translator of the test run speaks English.
        let serbian = emuterra_session::i18n::Translator::for_language("sr-Latn").t(&key);
        assert_ne!(
            serbian, english,
            "`{key}` is the English text in the Serbian catalogue: it is a copy"
        );
    }
}

/// A question asked by the work of an open panel is shown over that panel.
mod questions_over_panels {
    use super::*;
    use emuterra_sshcore::test_support::{ed25519_key, spawn, ServerOptions};
    use emuterra_termcore::{Key, KeyCode};
    use emuterra_ui::app::{Bindings, TerminalApp};
    use emuterra_ui::prompt::{prompt_channel, PromptRequest};
    use emuterra_ui::session::Session;
    use std::time::Instant;

    fn app(source: RotationSource) -> TerminalApp {
        let settings = emuterra_session::Settings::default();
        let font = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/mono-test.ttf"
        ))
        .expect("the bundled font");
        TerminalApp::with_session(
            "panels",
            Session::spawn_local(80, 24).expect("a local shell"),
            emuterra_termgpu::RenderMetrics::for_test(),
            emuterra_termgpu::Faces::single(
                emuterra_termgpu::atlas::load_font(&font).expect("the font loads"),
            ),
            Bindings::from_settings(&settings).expect("the bindings parse"),
            0,
            emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
        )
        .with_rotation_source(source)
        .with_prompt_channel(prompt_channel())
    }

    /// A host whose server nobody has seen: dialling it asks about its key.
    fn stranger(fixture: &Fixture) -> (tokio::runtime::Runtime, Box<dyn std::any::Any>) {
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let (listener, port) = runtime.block_on(async {
            let l = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                .await
                .expect("a listener");
            let port = l.local_addr().expect("the address").port();
            (l, port)
        });
        let server = runtime.block_on(spawn(
            ServerOptions {
                host_key: ed25519_key(),
                password: Some("MARKER-SECRET-123".to_string()),
                ..Default::default()
            },
            listener,
        ));
        fixture.bookmark("web-1", "WEB", port);
        (runtime, Box::new(server))
    }

    fn wait_for_question(app: &mut TerminalApp) {
        let until = Instant::now() + Duration::from_secs(20);
        while app.open_prompt_id().is_none() {
            assert!(Instant::now() < until, "no question was shown");
            app.tick();
            std::thread::yield_now();
        }
    }

    fn escape(app: &mut TerminalApp) {
        app.window_press(Key {
            code: KeyCode::Escape,
            shift: false,
            ctrl: false,
            alt: false,
        });
        app.tick();
    }

    fn press(app: &mut TerminalApp, button: &str) {
        let ordinal = app
            .modal_buttons()
            .into_iter()
            .find(|(_, _, key)| key == button)
            .map(|(n, _, _)| n)
            .expect("the button");
        app.modal_button_press(ordinal);
    }

    fn title(app: &TerminalApp) -> String {
        app.modal_title().to_string()
    }

    fn assert_question_over_and_back(app: &mut TerminalApp) {
        let panel = title(app);
        wait_for_question(app);
        assert_ne!(title(app), panel, "the question is the panel on screen");
        escape(app);
        assert_eq!(app.open_prompt_id(), None, "Esc answered the question");
        assert_eq!(title(app), panel, "the panel under it is back");
    }

    #[test]
    fn the_server_keys_of_a_host_ask_over_their_own_panel() {
        let fixture = Fixture::new();
        let _server = stranger(&fixture);
        let mut app = app(fixture.source());
        assert!(app.open_remote_keys("web-1"));
        assert_question_over_and_back(&mut app);
    }

    #[test]
    fn the_server_keys_of_a_folder_ask_over_their_own_panel() {
        let fixture = Fixture::new();
        let _server = stranger(&fixture);
        std::fs::write(
            fixture.dir.path().join("ssh").join("id_web.pub"),
            ed25519_key()
                .public_key()
                .to_openssh()
                .expect("a public key"),
        )
        .expect("a key to add");
        let mut app = app(fixture.source());
        assert!(app.open_remote_keys_folder("WEB"));
        press(&mut app, emuterra_ui::remote_keys_dialog::PREVIEW);
        assert_question_over_and_back(&mut app);
    }

    #[test]
    fn an_install_asks_over_its_run_panel() {
        let fixture = Fixture::new();
        let _server = stranger(&fixture);
        let mut app = app(fixture.source());
        assert!(app.open_rotation("web-1"));
        press(&mut app, emuterra_ui::rotate_dialog::START);
        assert!(app.rotation_is_open());
        assert_question_over_and_back(&mut app);
        assert!(app.rotation_is_open(), "the run's state is back");
    }

    #[test]
    fn a_checklist_row_asks_over_the_checklist() {
        let fixture = Fixture::new();
        let _server = stranger(&fixture);
        let mut app = app(fixture.source());
        assert!(app.open_key_batch("WEB"));
        press(&mut app, emuterra_ui::key_batch_dialog::RUN);
        assert!(app.key_batch().is_some_and(KeyBatch::is_running));
        assert_question_over_and_back(&mut app);
        assert!(app.key_batch().is_some(), "the checklist is back");
    }

    #[test]
    fn a_close_question_over_a_question_leaves_nothing_behind() {
        let fixture = Fixture::new();
        let _server = stranger(&fixture);
        let mut app = app(fixture.source()).with_confirm_close_with_sessions(true);
        assert!(app.open_remote_keys("web-1"));
        wait_for_question(&mut app);
        app.run_chrome_action_value("quit", emuterra_ui::chrome::ChromeAction::Quit);
        app.tick();
        assert_eq!(
            app.pending_prompt_count(),
            0,
            "the question was left waiting"
        );
    }

    #[test]
    fn a_question_from_elsewhere_waits_behind_an_unrelated_panel() {
        let fixture = Fixture::new();
        let mut app = app(fixture.source());
        assert!(app.open_keygen_dialog());
        let bridge = app.prompt_bridge().expect("a bridge");
        let worker = std::thread::spawn(move || {
            bridge.ask(PromptRequest::VaultUnlock {
                path: "vault".to_string(),
                create: false,
                last_error: None,
                reason: None,
            })
        });
        while app.pending_prompt_count() == 0 {
            std::thread::yield_now();
        }
        app.tick();
        assert_eq!(app.open_prompt_id(), None);
        app.cancel_pending_prompts();
        let _ = worker.join();
    }
}

/// Closing a key run's panel keeps the run, and its failure is said.
mod a_closed_key_run {
    use super::*;
    use emuterra_termcore::{Key, KeyCode};
    use emuterra_ui::app::{Bindings, TerminalApp};
    use emuterra_ui::session::Session;
    use std::time::Instant;

    #[test]
    fn is_shown_again_and_announces_its_end() {
        let fixture = Fixture::new();
        // Nobody listens there: the run fails on its own.
        fixture.bookmark("web-1", "WEB", 1);
        let settings = emuterra_session::Settings::default();
        let font = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/mono-test.ttf"
        ))
        .expect("the bundled font");
        let mut app = TerminalApp::with_session(
            "runs",
            Session::spawn_local(80, 24).expect("a local shell"),
            emuterra_termgpu::RenderMetrics::for_test(),
            emuterra_termgpu::Faces::single(
                emuterra_termgpu::atlas::load_font(&font).expect("the font loads"),
            ),
            Bindings::from_settings(&settings).expect("the bindings parse"),
            0,
            emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
        )
        .with_rotation_source(fixture.source())
        .with_prompt_channel(emuterra_ui::prompt::prompt_channel());

        assert!(app.open_rotation("web-1"));
        let start = app
            .modal_buttons()
            .into_iter()
            .find(|(_, _, key)| key == emuterra_ui::rotate_dialog::START)
            .map(|(n, _, _)| n)
            .expect("the button");
        app.modal_button_press(start);
        app.window_press(Key {
            code: KeyCode::Escape,
            shift: false,
            ctrl: false,
            alt: false,
        });
        assert!(!app.modal_is_open(), "Esc closed the panel");
        assert!(app.open_rotation("web-1"));
        assert!(app.rotation_is_open(), "the run is shown, not a new form");
        app.window_press(Key {
            code: KeyCode::Escape,
            shift: false,
            ctrl: false,
            alt: false,
        });

        let deadline = Instant::now() + Duration::from_secs(30);
        while !app.notices().iter().any(|n| n.text.contains("web-1")) {
            assert!(Instant::now() < deadline, "no notice said the outcome");
            app.tick();
            std::thread::yield_now();
        }
        assert!(app
            .status_log()
            .notes()
            .iter()
            .any(|n| n.text.contains("step")));
        assert!(app.open_rotation("web-1"));
        assert!(app.rotation_state().is_some_and(|s| s.finished()));
    }
}
