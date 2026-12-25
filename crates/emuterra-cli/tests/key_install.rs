//! `emt key install`, `key status --group` and `key folder`.
//!
//! ## What is under test
//!
//! The **command's** side: the exit codes, the progress on stderr, the rows of
//! `status` against the core's own `folder_status` (the window's checklist is
//! built from the same function), and the folder's choice written into
//! `bookmarks.toml`. The core's side is `crates/emuterra-core/tests/install.rs`.
//!
//! ## The fixture
//!
//! In-process servers in **shell mode**, each accepting one password,
//! [`MARKER`], which the command finds in a `MemoryStore` handed to
//! `cmd_key::output_with_store` — never the OS keyring.
//!
//! ## Windows
//!
//! Skipped: the server-side shell is what is under test.

#![cfg(all(unix, feature = "trust"))]

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use emuterra_cli::{cmd_key, Ctx, KeyAction, EXIT_NOT_FOUND, EXIT_OK, EXIT_USAGE};
use emuterra_core::key_scope::{folder_status, KeyScope};
use emuterra_core::known_hosts::KnownHosts;
use emuterra_secrets::{MemoryStore, Secret, SecretKey, SecretStore};
use emuterra_session::bookmarks::{Bookmark, BookmarkStore};
use emuterra_sshcore::keygen::KeyType;
use emuterra_sshcore::test_support::{ed25519_key, spawn, ServerOptions, TestServerHandle};
use emuterra_sshcore::HostKeyEntry;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The password of every fixture server — and the marker no output carries.
const MARKER: &str = "MARKER-SECRET-123";

const USER: &str = "tester";

struct Fixture {
    root: PathBuf,
    runtime: Runtime,
    store: Arc<MemoryStore>,
    servers: Vec<TestServerHandle>,
    /// The port of each host, in the order the hosts were made — the store's
    /// key is `v1/{user}@{host}:{port}`, and a test that wants to ask whether
    /// the password was remembered has to know the key.
    ports: Vec<(String, u16)>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "emuterra-cli-key-install-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("ssh")).expect("the directory");
        Self {
            root,
            runtime: Runtime::new().expect("a runtime"),
            store: Arc::new(MemoryStore::new()),
            servers: Vec::new(),
            ports: Vec::new(),
        }
    }

    fn config(&self) -> PathBuf {
        self.root.join("ssh").join("config")
    }

    fn known_hosts(&self) -> PathBuf {
        self.root.join("known_hosts")
    }

    fn bookmarks(&self) -> BookmarkStore {
        BookmarkStore::with_settings(
            self.root.join("bookmarks.toml"),
            self.root.join("settings.toml"),
        )
    }

    /// A host whose server accepts the password, with its bookmark in `folder`
    /// and its password saved (or not).
    fn host(&mut self, alias: &str, folder: Option<&str>, saved: bool) {
        let home = self.root.join(format!("home-{alias}"));
        std::fs::create_dir_all(home.join(".ssh")).expect("the server's .ssh");
        std::fs::write(home.join(".ssh").join("authorized_keys"), "").expect("authorized_keys");
        let host_key = ed25519_key();
        let (listener, port) = self.runtime.block_on(async {
            let l = TcpListener::bind(("127.0.0.1", 0))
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
                authorized_keys_live: true,
                ..Default::default()
            },
            listener,
        ));
        self.servers.push(server);
        self.ports.push((alias.to_string(), port));
        let mut known = KnownHosts::load(&[self.known_hosts()]).expect("the store");
        known
            .append(
                &self.known_hosts(),
                "127.0.0.1",
                port,
                &HostKeyEntry::new(host_key.public_key().clone()),
                false,
            )
            .expect("the host key");
        let mut config = std::fs::read_to_string(self.config()).unwrap_or_default();
        let _ = write!(
            config,
            "Host {alias}\n    HostName 127.0.0.1\n    Port {port}\n    User {USER}\n    \
             UserKnownHostsFile {}\n    StrictHostKeyChecking ask\n",
            self.known_hosts().display()
        );
        std::fs::write(self.config(), config).expect("the config");
        if saved {
            self.store
                .set(
                    &SecretKey::ssh("127.0.0.1", port, USER),
                    &Secret::new(MARKER),
                )
                .expect("the password is saved");
        }
        self.bookmarks()
            .upsert(Bookmark {
                name: alias.to_string(),
                alias: Some(alias.to_string()),
                group: folder.map(str::to_string),
                ..Default::default()
            })
            .expect("the bookmark");
    }

    fn ctx(&self, json: bool) -> Ctx {
        Ctx {
            json,
            ssh_config: Some(self.config()),
            settings_path: Some(self.root.join("settings.toml")),
            bookmarks_path: Some(self.root.join("bookmarks.toml")),
            vault_path: Some(self.root.join("vault.dat")),
            ..Default::default()
        }
    }

    fn run(&self, json: bool, action: KeyAction) -> emuterra_cli::Output {
        let store: Arc<dyn SecretStore> = Arc::clone(&self.store) as Arc<dyn SecretStore>;
        let out = cmd_key::output_with_store(&self.ctx(json), action, store);
        assert!(
            !out.stdout.contains(MARKER) && !out.stderr.contains(MARKER),
            "no output carries the password:\n{}\n{}",
            out.stdout,
            out.stderr
        );
        out
    }

    /// The command with the **reader** and the answer to "is this a terminal"
    /// given — the seam the prompt is read through.
    ///
    /// A test cannot arrange the real standard input: the test process's
    /// standard input is not a terminal, and a test that only proved the
    /// refusal would never prove the reading.
    fn run_reading(
        &self,
        json: bool,
        action: KeyAction,
        input: &str,
        is_terminal: bool,
    ) -> emuterra_cli::Output {
        let store: Arc<dyn SecretStore> = Arc::clone(&self.store) as Arc<dyn SecretStore>;
        let out = cmd_key::output_with_store_reading(
            &self.ctx(json),
            action,
            store,
            Box::new(std::io::Cursor::new(input.as_bytes().to_vec())),
            is_terminal,
        );
        assert!(
            !out.stdout.contains(MARKER) && !out.stderr.contains(MARKER),
            "no output carries the password:\n{}\n{}",
            out.stdout,
            out.stderr
        );
        out
    }

    /// The store's key for a host — `v1/{user}@{host}:{port}`.
    fn password_key(&self, alias: &str) -> SecretKey {
        let port = self
            .ports
            .iter()
            .find(|(name, _)| name == alias)
            .map(|(_, port)| *port)
            .expect("the host has a server");
        SecretKey::ssh("127.0.0.1", port, USER)
    }

    /// Whether the password of a host is **remembered**.
    fn password_is_stored(&self, alias: &str) -> bool {
        self.store
            .get(&self.password_key(alias))
            .expect("the store answers")
            .is_some()
    }

    /// The server's `authorized_keys`, as it is on disk.
    fn authorized_keys(&self, alias: &str) -> String {
        std::fs::read_to_string(
            self.root
                .join(format!("home-{alias}"))
                .join(".ssh")
                .join("authorized_keys"),
        )
        .expect("the authorized_keys file")
    }

    /// Writes the settings the command reads.
    fn settings(&self, text: &str) {
        std::fs::write(self.root.join("settings.toml"), text).expect("the settings");
    }

    fn identity(&self, alias: &str) -> Option<String> {
        self.bookmarks()
            .load()
            .expect("bookmarks")
            .into_iter()
            .find(|b| b.name == alias)
            .and_then(|b| b.identity_file)
    }
}

fn install(alias: &str, key: Option<&str>) -> KeyAction {
    KeyAction::Install {
        alias: alias.to_string(),
        key_type: None,
        key: key.map(str::to_string),
        remember: false,
        stdin: false,
    }
}

#[test]
fn install_puts_a_key_on_a_password_host_and_says_the_password_still_works() {
    let mut fixture = Fixture::new("ok");
    fixture.host("web-1", None, true);
    let out = fixture.run(false, install("web-1", None));
    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    for step in [
        "1. generate",
        "2. append",
        "3. verify",
        "4. remove-old",
        "5. point-at",
    ] {
        assert!(
            out.stderr.contains(step),
            "the progress names {step}:\n{}",
            out.stderr
        );
    }
    assert!(out
        .stderr
        .contains("skipped: there is no old key to remove; the password stays valid"));
    assert!(
        out.stdout.contains("the password still works"),
        "{}",
        out.stdout
    );
    let identity = fixture
        .identity("web-1")
        .expect("the bookmark points at the key");
    assert!(std::path::Path::new(&identity).starts_with(fixture.root.join("ssh")));
}

#[test]
fn install_on_a_host_with_a_key_is_a_usage_fault_that_names_rotate() {
    let mut fixture = Fixture::new("has-key");
    fixture.host("web-1", None, true);
    assert_eq!(fixture.run(false, install("web-1", None)).code, EXIT_OK);
    let out = fixture.run(false, install("web-1", None));
    assert_eq!(out.code, EXIT_USAGE, "{}", out.stderr);
    assert!(
        out.stderr.contains("emt key rotate web-1"),
        "{}",
        out.stderr
    );
}

#[test]
fn install_without_a_saved_password_says_how_to_save_one() {
    let mut fixture = Fixture::new("unsaved");
    fixture.host("web-1", None, false);
    // **The reader is given** and it is **not** a terminal: the refusal is
    // what this test is about, and a test that used the real standard input
    // would block on a machine where the test run has a terminal.
    let out = fixture.run_reading(false, install("web-1", None), "", false);
    assert_ne!(out.code, EXIT_OK);
    assert!(
        out.stderr.contains("emt password set web-1"),
        "{}",
        out.stderr
    );
    assert!(fixture.identity("web-1").is_none(), "nothing was recorded");
}

#[test]
fn rotate_of_a_host_without_a_key_names_install() {
    let mut fixture = Fixture::new("rotate-none");
    fixture.host("web-1", None, true);
    let out = fixture.run(
        false,
        KeyAction::Rotate {
            alias: "web-1".to_string(),
            keep_old: false,
            key_type: None,
            key: None,
            remember: false,
            stdin: false,
        },
    );
    assert_eq!(out.code, EXIT_USAGE);
    assert!(
        out.stderr.contains("emt key install web-1"),
        "{}",
        out.stderr
    );
}

#[test]
fn key_host_inside_a_folder_gives_the_host_its_own_key() {
    let mut fixture = Fixture::new("own");
    fixture.host("web-1", Some("WEB"), true);
    fixture.host("web-2", Some("WEB"), true);
    assert_eq!(fixture.run(false, install("web-1", None)).code, EXIT_OK);
    assert_eq!(
        fixture.run(false, install("web-2", Some("host"))).code,
        EXIT_OK
    );
    let shared = fixture.identity("web-1").expect("web-1's key");
    let own = fixture.identity("web-2").expect("web-2's key");
    assert!(shared.contains("group-web_"), "{shared}");
    assert!(own.contains("web-2_"), "{own}");
}

#[test]
fn status_prints_the_same_rows_the_checklist_is_built_from() {
    let mut fixture = Fixture::new("status");
    fixture.host("web-1", Some("WEB"), true);
    fixture.host("web-2", Some("WEB"), true);
    fixture.host("app-1", Some("WEB/EU"), true);
    assert_eq!(fixture.run(false, install("web-1", None)).code, EXIT_OK);

    let out = fixture.run(
        true,
        KeyAction::Status {
            group: "WEB".to_string(),
            stdin: false,
        },
    );
    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    let json: serde_json::Value = serde_json::from_str(&out.stdout).expect("JSON");
    let status = folder_status(
        "WEB",
        &fixture.config(),
        &fixture.bookmarks(),
        KeyScope::Group,
        KeyType::Ed25519,
    )
    .expect("the facts");
    let rows: Vec<(String, String)> = json["members"]
        .as_array()
        .expect("members")
        .iter()
        .map(|m| {
            (
                m["name"].as_str().unwrap_or_default().to_string(),
                m["state"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    let expected: Vec<(String, String)> = status
        .members
        .iter()
        .map(|m| (m.name.clone(), m.state.as_str().to_string()))
        .collect();
    assert_eq!(rows, expected, "the CLI and the checklist agree");
    assert_eq!(
        expected,
        vec![
            ("web-1".to_string(), "done".to_string()),
            ("web-2".to_string(), "not done".to_string())
        ],
        "only the folder's direct hosts, the sub-folder's app-1 is not one"
    );

    let text = fixture.run(
        false,
        KeyAction::Status {
            group: "WEB".to_string(),
            stdin: false,
        },
    );
    assert!(text.stdout.contains("1 of 2 done"), "{}", text.stdout);

    let none = fixture.run(
        false,
        KeyAction::Status {
            group: "NOWHERE".to_string(),
            stdin: false,
        },
    );
    assert_eq!(none.code, EXIT_NOT_FOUND);
}

#[test]
fn folder_sets_shows_and_clears_the_folders_key() {
    let mut fixture = Fixture::new("folder");
    fixture.host("web-1", Some("WEB"), true);
    let chosen = fixture.root.join("ssh").join("team_ed25519");
    emuterra_sshcore::test_support::write_private_key(&chosen, &ed25519_key()).expect("a key");
    let folder = |set: Option<PathBuf>, generate: bool, clear: bool| KeyAction::Folder {
        path: "WEB".to_string(),
        set,
        generate,
        clear,
        stdin: false,
    };

    let shown = fixture.run(false, folder(None, false, false));
    assert!(shown.stdout.contains("no choice"), "{}", shown.stdout);

    let missing = fixture.run(false, folder(Some(fixture.root.join("nope")), false, false));
    assert_eq!(missing.code, EXIT_NOT_FOUND);

    let set = fixture.run(true, folder(Some(chosen.clone()), false, false));
    assert_eq!(set.code, EXIT_OK, "{}", set.stderr);
    let json: serde_json::Value = serde_json::from_str(&set.stdout).expect("JSON");
    assert_eq!(json["choice"], "file");

    // The folder's choice is what an install uses.
    assert_eq!(fixture.run(false, install("web-1", None)).code, EXIT_OK);
    assert_eq!(
        fixture.identity("web-1").as_deref(),
        Some(chosen.to_string_lossy().as_ref())
    );

    let generate = fixture.run(false, folder(None, true, false));
    assert!(
        generate.stdout.contains("generate one for this folder"),
        "{}",
        generate.stdout
    );
    let clear = fixture.run(false, folder(None, false, true));
    assert!(clear.stdout.contains("no choice"), "{}", clear.stdout);
    assert!(fixture.bookmarks().folders().expect("folders").is_empty());
}

// ---------------------------------------------------------------------------
// The password prompt
// ---------------------------------------------------------------------------

/// The install with the two flags the prompt needs.
fn install_asking(alias: &str, remember: bool) -> KeyAction {
    KeyAction::Install {
        alias: alias.to_string(),
        key_type: None,
        key: None,
        remember,
        stdin: false,
    }
}

/// **The CLI asks for the password**.
///
/// The store is asked **first**, so a host whose password is saved is never
/// asked about; this host's password is **not** saved, and the command
/// therefore reaches the terminal.
#[test]
fn a_terminal_is_asked_for_the_password_and_the_install_succeeds() {
    let mut fixture = Fixture::new("ask");
    fixture.host("web-1", None, false);

    let out = fixture.run_reading(
        false,
        install_asking("web-1", false),
        &format!("{MARKER}\n"),
        true,
    );

    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    // The prompt says **which host** is asking — the host, the port and the
    // user, so a person with three terminals open knows which one is wanted.
    assert!(
        out.stderr.contains("the password for tester@127.0.0.1:"),
        "the prompt names the host: {}",
        out.stderr
    );
    // And the run really finished: the key is on the server and the bookmark
    // points at it.
    assert!(
        fixture.authorized_keys("web-1").contains("ssh-ed25519"),
        "the new key is on the server"
    );
    assert!(
        fixture.identity("web-1").is_some(),
        "the bookmark points at the new key"
    );
}

/// **A pipe is not a terminal.** The command does not prompt, and it says the
/// two things that do work: save the password first, or say `--stdin`.
#[test]
fn a_pipe_is_not_a_terminal_and_the_command_says_what_to_do() {
    let mut fixture = Fixture::new("pipe");
    fixture.host("web-1", None, false);

    let out = fixture.run_reading(false, install_asking("web-1", false), "", false);

    assert_eq!(
        out.code, EXIT_USAGE,
        "the CLI could not ask — that is a usage fault, not an authentication \
         failure: {}",
        out.stderr
    );
    assert!(
        out.stderr.contains("emt password set web-1"),
        "the message says how to save the password: {}",
        out.stderr
    );
    assert!(
        out.stderr.contains("--stdin"),
        "the message says how to read a pipe: {}",
        out.stderr
    );
    // **Nothing was written**: not to the server, and not to the bookmark.
    assert_eq!(
        fixture.authorized_keys("web-1"),
        "",
        "the server holds no key"
    );
    assert!(
        fixture.identity("web-1").is_none(),
        "the bookmark was not pointed at a key"
    );
}

/// **A wrong password, and then the right one**.
///
/// The second question says *why* it is asking again and how many attempts are
/// left, and the **server** is the one that counts: it saw two password
/// attempts, and the second one was accepted.
#[test]
fn a_wrong_password_and_then_the_right_one_are_both_counted() {
    let mut fixture = Fixture::new("wrong");
    fixture.host("web-1", None, false);

    let input = format!("not-the-password\n{MARKER}\n");
    let out = fixture.run_reading(false, install_asking("web-1", false), &input, true);

    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    assert!(
        out.stderr.contains("wrong password"),
        "the second question says why it is asking again: {}",
        out.stderr
    );
    assert!(
        out.stderr.contains("2 attempt"),
        "and how many attempts are left: {}",
        out.stderr
    );
    assert!(
        fixture.authorized_keys("web-1").contains("ssh-ed25519"),
        "the key is on the server: the second password was accepted"
    );
}

/// **"Remember" is the person's decision** — the flag on the command line, or
/// the policy when the flag is not there.
///
/// The two hosts are separate because an install **refuses** a host that
/// already has a key: the second install would stop at the refusal and would
/// never reach the password.
#[test]
fn the_remember_flag_stores_the_password_and_the_policy_alone_does_not() {
    let mut fixture = Fixture::new("remember");
    // The policy is **`ask`**: the choice is offered, and it starts **off**.
    fixture.settings("[ssh]\npassword_policy = \"ask\"\n");
    fixture.host("web-1", None, false);
    fixture.host("web-2", None, false);

    let without = fixture.run_reading(
        false,
        install_asking("web-1", false),
        &format!("{MARKER}\n"),
        true,
    );
    assert_eq!(without.code, EXIT_OK, "{}", without.stderr);
    assert!(
        !fixture.password_is_stored("web-1"),
        "under `ask` without --remember the password is not stored"
    );

    let with = fixture.run_reading(
        false,
        install_asking("web-2", true),
        &format!("{MARKER}\n"),
        true,
    );
    assert_eq!(with.code, EXIT_OK, "{}", with.stderr);
    assert!(
        fixture.password_is_stored("web-2"),
        "--remember stores the password"
    );
}

/// The **log** must not carry the password either — and the check has to have
/// caught something, or it proves nothing.
///
/// The positive control is an event of the test's own: the collector has to
/// have seen it, or "the marker is not in the buffer" is a claim about an
/// empty buffer.
#[test]
fn the_password_is_not_in_the_log() {
    let buffer = log_buffer();
    buffer.lock().expect("the buffer").clear();

    let mut fixture = Fixture::new("log");
    fixture.host("web-1", None, false);
    let out = fixture.run_reading(
        false,
        install_asking("web-1", false),
        &format!("{MARKER}\n"),
        true,
    );
    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);

    // The positive control.
    tracing::warn!(
        probe = "PROBE-VALUE",
        "the positive control of the log test"
    );
    let text = buffer.lock().expect("the buffer").clone();
    assert!(
        text.contains("PROBE-VALUE"),
        "the collector has to have caught something, or the assertion below \
         proves nothing: {text}"
    );
    assert!(
        !text.contains(MARKER),
        "the password must not be in the log: {text}"
    );
}

// ---------------------------------------------------------------------------
// The log the test reads
// ---------------------------------------------------------------------------

/// The buffer the collector writes into — **once** for the whole binary.
static LOG: std::sync::OnceLock<Arc<Mutex<String>>> = std::sync::OnceLock::new();

/// The log the test reads, and the collector that fills it.
///
/// A **global** subscriber, and not a thread-local one: `tracing` decides once
/// per **callsite** whether anything is interested, and it caches that
/// decision. Another test in this binary reaches the same `warn!` — and it
/// reaches it with **no** subscriber installed, which caches "nobody is
/// interested" for the whole process. A thread-local subscriber cannot undo
/// that: the event is dropped before the dispatcher is asked.
fn log_buffer() -> Arc<Mutex<String>> {
    LOG.get_or_init(|| {
        let buffer = Arc::new(Mutex::new(String::new()));
        let collector = Collector {
            output: Arc::clone(&buffer),
        };
        tracing::subscriber::set_global_default(collector).expect(
            "the global subscriber is set once, and this file is the only one that sets it",
        );
        tracing::callsite::rebuild_interest_cache();
        buffer
    })
    .clone()
}

/// The subscriber: every event is written into the buffer as one line.
struct Collector {
    output: Arc<Mutex<String>>,
}

impl tracing::Subscriber for Collector {
    fn enabled(&self, _meta: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _attrs: &tracing::span::Attributes<'_>) -> tracing::Id {
        tracing::Id::from_u64(1)
    }

    fn record(&self, _span: &tracing::Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &tracing::Id, _follows: &tracing::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let meta = event.metadata();
        let mut line = format!("{} {}: ", meta.level(), meta.target());
        event.record(&mut visitor(&mut line));
        line.push('\n');
        let mut buffer = self.output.lock().unwrap_or_else(|p| p.into_inner());
        buffer.push_str(&line);
    }

    fn enter(&self, _span: &tracing::Id) {}

    fn exit(&self, _span: &tracing::Id) {}
}

/// The visitor of the fields: every field is written as `name=value`.
fn visitor(output: &mut String) -> impl tracing::field::Visit + '_ {
    move |field: &tracing::field::Field, value: &dyn std::fmt::Debug| {
        let _ = write!(output, "{}={:?} ", field.name(), value);
    }
}
