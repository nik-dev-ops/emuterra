//! `emt key remote list|add|remove` — the shell's half of the remote
//! authorized-keys feature.
//!
//! ## What is under test
//!
//! The **command**: the arguments, the exit codes, the JSON contract, the text
//! a person reads, `--dry-run`, `--group`. The core's own guarantees (byte
//! preservation, backup, restore, lock-out rules) are
//! `crates/emuterra-core/tests/remote_keys.rs` and the unit tests of
//! `emuterra_core::remote_keys`.
//!
//! ## The fixture
//!
//! `emuterra_sshcore`'s `test-support` server in its shell mode: the server's
//! `~/.ssh/authorized_keys` is a real file edited by real scripts run by a real
//! `/bin/sh`, and the server reads the accepted keys from it on every attempt.
//! Unix only, for that reason. The address is `127.0.0.1` and the port is one
//! the test opened itself; the names are fictional.

#![cfg(all(unix, feature = "trust"))]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use emuterra_cli::{
    cmd_key, Ctx, KeyAction, RemoteKeyAction, EXIT_GENERAL, EXIT_NOT_FOUND, EXIT_OK, EXIT_USAGE,
};
use emuterra_core::known_hosts::KnownHosts;
use emuterra_secrets::MemoryStore;
use emuterra_session::bookmarks::{Bookmark, BookmarkStore};
use emuterra_sshcore::test_support::{ed25519_key, public_key_line, spawn, ServerOptions};
use emuterra_sshcore::HostKeyEntry;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

const ALIAS: &str = "loopback";

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-cli-key-remote-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the directory of the test");
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn a_free_port() -> u16 {
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a probe listener");
    let port = probe.local_addr().expect("the probe address").port();
    drop(probe);
    port
}

fn bind(runtime: &Runtime, port: u16) -> TcpListener {
    runtime.block_on(async {
        for attempt in 0..100u32 {
            match TcpListener::bind(("127.0.0.1", port)).await {
                Ok(listener) => return listener,
                Err(e) if attempt == 99 => panic!("127.0.0.1:{port} never became free: {e}"),
                Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
        unreachable!("the loop returns or panics")
    })
}

struct Fixture {
    dir: TempDir,
    _runtime: Runtime,
    config: PathBuf,
    home: PathBuf,
    bookmarks: PathBuf,
    /// The line of the key the connection uses, and of the other local key.
    first_line: String,
    second_line: String,
    /// A key on the server that is not on this machine.
    foreign_line: String,
    _server: emuterra_sshcore::test_support::TestServerHandle,
}

impl Fixture {
    /// `with_second_local_key`: whether the second key's private half is on
    /// this machine (the second connection needs it to prove itself).
    fn new(tag: &str, with_second_local_key: bool) -> Self {
        let dir = TempDir::new(tag);
        let runtime = Runtime::new().expect("a runtime");
        let port = a_free_port();
        let dead_port = a_free_port();

        let host_key = ed25519_key();
        let key_a = ed25519_key();
        let key_b = ed25519_key();
        let key_c = ed25519_key();
        let first_line = public_key_line(&key_a).expect("line a");
        let second_line = public_key_line(&key_b).expect("line b");
        let foreign_line = public_key_line(&key_c).expect("line c");

        let home = dir.path("server-home");
        std::fs::create_dir_all(home.join(".ssh")).expect("the server's .ssh");
        std::fs::write(
            home.join(".ssh/authorized_keys"),
            format!(
                "# kept as it is\n{first_line} laptop@example\nfrom=\"192.0.2.0/24\" {second_line} backup@example\n{foreign_line} stranger@example\n"
            ),
        )
        .expect("authorized_keys");

        let listener = bind(&runtime, port);
        let server = runtime.block_on(spawn(
            ServerOptions {
                host_key: host_key.clone(),
                shell_home: Some(home.clone()),
                authorized_keys_live: true,
                authorized_keys: vec![key_a.public_key().clone(), key_b.public_key().clone()],
                ..Default::default()
            },
            listener,
        ));

        // The keys of this machine live beside the ssh config (the key
        // directory is the config's directory).
        let ssh = dir.path("client-ssh");
        std::fs::create_dir_all(&ssh).expect("client ssh");
        let identity = ssh.join("id_a");
        emuterra_sshcore::test_support::write_private_key(&identity, &key_a).expect("key a");
        std::fs::write(
            dir.path("id_b.pub"),
            format!("{second_line} backup@example\n"),
        )
        .expect("pub b");
        if with_second_local_key {
            emuterra_sshcore::test_support::write_private_key(&dir.path("id_b"), &key_b)
                .expect("key b");
        }

        let known_hosts = dir.path("known_hosts");
        let mut store = KnownHosts::load(std::slice::from_ref(&known_hosts)).expect("the store");
        store
            .append(
                &known_hosts,
                "127.0.0.1",
                port,
                &HostKeyEntry::new(host_key.public_key().clone()),
                false,
            )
            .expect("the host key");

        let config = dir.path("config");
        let common = format!(
            "    HostName 127.0.0.1\n    User tester\n    IdentityFile {}\n    IdentitiesOnly yes\n    \
             PreferredAuthentications publickey\n    PubkeyAuthentication yes\n    \
             UserKnownHostsFile {}\n    StrictHostKeyChecking ask\n    ConnectTimeout 2\n",
            identity.to_string_lossy(),
            known_hosts.to_string_lossy()
        );
        std::fs::write(
            &config,
            format!("Host {ALIAS}\n    Port {port}\n{common}\nHost dead\n    Port {dead_port}\n{common}"),
        )
        .expect("config");

        let bookmarks = dir.path("bookmarks.toml");
        let store = BookmarkStore::with_settings(bookmarks.clone(), dir.path("settings.toml"));
        for name in [ALIAS, "dead"] {
            store
                .upsert(Bookmark {
                    name: name.to_string(),
                    alias: Some(name.to_string()),
                    group: Some("web".to_string()),
                    ..Default::default()
                })
                .expect("bookmark");
        }

        Self {
            dir,
            _runtime: runtime,
            config,
            home,
            bookmarks,
            first_line,
            second_line,
            foreign_line,
            _server: server,
        }
    }

    fn ctx(&self, json: bool) -> Ctx {
        Ctx {
            json,
            ssh_config: Some(self.config.clone()),
            settings_path: Some(self.dir.path("settings.toml")),
            bookmarks_path: Some(self.bookmarks.clone()),
            vault_path: Some(self.dir.path("vault.dat")),
            ..Default::default()
        }
    }

    fn file(&self) -> String {
        std::fs::read_to_string(self.home.join(".ssh/authorized_keys")).expect("the file")
    }

    fn solo_folder(&self) -> String {
        let store =
            BookmarkStore::with_settings(self.bookmarks.clone(), self.dir.path("settings.toml"));
        store
            .upsert(Bookmark {
                name: ALIAS.to_string(),
                alias: Some(ALIAS.to_string()),
                group: Some("solo".to_string()),
                ..Default::default()
            })
            .expect("the solo bookmark");
        "solo".to_string()
    }
}

fn current_user() -> String {
    let out = std::process::Command::new("id")
        .arg("-un")
        .output()
        .expect("id runs");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn fingerprint(line: &str) -> String {
    emuterra_core::remote_keys::edit::PublicKeyLine::parse(line)
        .expect("a key")
        .fingerprint()
        .to_string()
}

fn run(ctx: &Ctx, action: RemoteKeyAction) -> emuterra_cli::Output {
    cmd_key::output_with_store(
        ctx,
        KeyAction::Remote { action },
        Arc::new(MemoryStore::new()),
    )
}

fn list(host: &str) -> RemoteKeyAction {
    RemoteKeyAction::List {
        host: Some(host.to_string()),
        group: None,
        user: None,
        all_users: false,
        stdin: false,
    }
}

fn add_line(host: &str, line: &str, dry_run: bool) -> RemoteKeyAction {
    RemoteKeyAction::Add {
        host: Some(host.to_string()),
        group: None,
        key: None,
        vault: None,
        line: Some(line.to_string()),
        options: None,
        user: None,
        dry_run,
        stdin: false,
    }
}

fn remove(
    host: &str,
    fingerprints: &[String],
    allow_empty: bool,
    dry_run: bool,
) -> RemoteKeyAction {
    RemoteKeyAction::Remove {
        host: Some(host.to_string()),
        group: None,
        fingerprint: fingerprints.to_vec(),
        user: None,
        allow_empty,
        dry_run,
        stdin: false,
    }
}

#[test]
fn list_shows_every_key_with_its_fingerprint_and_marks_the_unknown_one() {
    let fixture = Fixture::new("list", true);
    let out = run(&fixture.ctx(false), list(ALIAS));
    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    for line in [
        &fixture.first_line,
        &fixture.second_line,
        &fixture.foreign_line,
    ] {
        assert!(out.stdout.contains(&fingerprint(line)), "{}", out.stdout);
    }
    assert!(out.stdout.contains("laptop@example") && out.stdout.contains("stranger@example"));
    assert!(
        out.stdout.contains("unknown"),
        "the stranger is marked: {}",
        out.stdout
    );
    assert!(out.stdout.contains("this session's key"), "{}", out.stdout);

    let json = run(&fixture.ctx(true), list(ALIAS));
    assert_eq!(json.code, EXIT_OK, "{}", json.stderr);
    let value: serde_json::Value = serde_json::from_str(&json.stdout).expect("JSON");
    let keys = &value["hosts"][0]["accounts"][0]["files"][0]["keys"];
    assert_eq!(keys.as_array().expect("keys").len(), 3);
    assert_eq!(keys[0]["fingerprint"], fingerprint(&fixture.first_line));
    assert_eq!(keys[0]["comment"], "laptop@example");
    assert_eq!(keys[1]["options"], "from=\"192.0.2.0/24\"");
    assert_eq!(keys[2]["known_locally"], false);
    assert_eq!(keys[0]["session_key"], true);
}

#[test]
fn add_appends_one_line_and_dry_run_changes_nothing() {
    let fixture = Fixture::new("add", true);
    let before = fixture.file();
    let new_line = public_key_line(&ed25519_key()).expect("line");
    let line = format!("{new_line} added@example");

    let dry = run(&fixture.ctx(false), add_line(ALIAS, &line, true));
    assert_eq!(dry.code, EXIT_OK, "{}", dry.stderr);
    assert!(dry.stdout.contains("dry run"), "{}", dry.stdout);
    assert_eq!(fixture.file(), before);

    let out = run(&fixture.ctx(true), add_line(ALIAS, &line, false));
    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    let value: serde_json::Value = serde_json::from_str(&out.stdout).expect("JSON");
    assert_eq!(value["added"], fingerprint(&line));
    assert_eq!(value["server_state"], "changed-and-verified");
    assert_eq!(fixture.file(), format!("{before}{line}\n"));
    // Adding it again is refused, and nothing changes.
    let again = run(&fixture.ctx(false), add_line(ALIAS, &line, false));
    assert_eq!(again.code, EXIT_USAGE);
    assert_eq!(fixture.file(), format!("{before}{line}\n"));
}

#[test]
fn a_private_key_is_refused_and_so_is_garbage() {
    let fixture = Fixture::new("private", true);
    let before = fixture.file();
    let private = RemoteKeyAction::Add {
        host: Some(ALIAS.to_string()),
        group: None,
        key: Some(fixture.dir.path("client-ssh/id_a")),
        vault: None,
        line: None,
        options: None,
        user: None,
        dry_run: false,
        stdin: false,
    };
    let out = run(&fixture.ctx(false), private);
    assert_eq!(out.code, EXIT_USAGE, "{}", out.stderr);
    assert!(out.stderr.contains("private key"), "{}", out.stderr);
    let out = run(&fixture.ctx(false), add_line(ALIAS, "not a key", false));
    assert_eq!(out.code, EXIT_USAGE);
    assert_eq!(fixture.file(), before);
}

#[test]
fn remove_drops_only_the_chosen_key_and_keeps_every_other_line() {
    let fixture = Fixture::new("remove", true);
    let before = fixture.file();
    let stranger = fingerprint(&fixture.foreign_line);
    let out = run(
        &fixture.ctx(false),
        remove(ALIAS, std::slice::from_ref(&stranger), false, false),
    );
    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    let expected: String = before
        .lines()
        .filter(|l| !l.contains("stranger@example"))
        .map(|l| format!("{l}\n"))
        .collect();
    assert_eq!(fixture.file(), expected);
    // A key that is not there is refused.
    let out = run(
        &fixture.ctx(false),
        remove(ALIAS, &[stranger], false, false),
    );
    assert_ne!(out.code, EXIT_OK);
    assert_eq!(fixture.file(), expected);
}

#[test]
fn removing_the_session_key_is_refused_without_another_local_key_and_allowed_with_one() {
    // No private half of the second key on this machine: refused.
    let fixture = Fixture::new("session-refused", false);
    let before = fixture.file();
    let first = fingerprint(&fixture.first_line);
    let out = run(
        &fixture.ctx(false),
        remove(ALIAS, std::slice::from_ref(&first), false, false),
    );
    assert_eq!(out.code, EXIT_USAGE, "{}", out.stderr);
    assert!(out.stderr.contains("no other key"), "{}", out.stderr);
    assert_eq!(fixture.file(), before);

    // With the second key on this machine the second connection proves it.
    let fixture = Fixture::new("session-allowed", true);
    let out = run(
        &fixture.ctx(false),
        remove(ALIAS, &[first_of(&fixture)], false, false),
    );
    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    assert!(!fixture.file().contains("laptop@example"));
    assert!(fixture.file().contains("backup@example"));
}

fn first_of(fixture: &Fixture) -> String {
    fingerprint(&fixture.first_line)
}

#[test]
fn removing_every_key_is_refused_unless_confirmed() {
    let fixture = Fixture::new("last", true);
    let all: Vec<String> = [
        &fixture.first_line,
        &fixture.second_line,
        &fixture.foreign_line,
    ]
    .iter()
    .map(|l| fingerprint(l))
    .collect();
    let before = fixture.file();
    let out = run(&fixture.ctx(false), remove(ALIAS, &all, false, false));
    assert_eq!(out.code, EXIT_USAGE, "{}", out.stderr);
    assert!(out.stderr.contains("--allow-empty"), "{}", out.stderr);
    assert_eq!(fixture.file(), before);
    let out = run(&fixture.ctx(false), remove(ALIAS, &all, true, true));
    assert_eq!(out.code, EXIT_OK, "dry run: {}", out.stderr);
    assert_eq!(fixture.file(), before);
}

#[test]
fn an_unknown_host_and_root_only_options_are_refused() {
    let fixture = Fixture::new("usage", true);
    let out = run(&fixture.ctx(false), list("no-such-host"));
    assert_eq!(out.code, EXIT_NOT_FOUND, "{}", out.stderr);
    let mut action = list(ALIAS);
    if let RemoteKeyAction::List { all_users, .. } = &mut action {
        *all_users = true;
    }
    let out = run(&fixture.ctx(false), action);
    assert_eq!(out.code, EXIT_USAGE, "{}", out.stderr);
    let out = run(
        &fixture.ctx(false),
        remove(ALIAS, &["nope".to_string()], false, false),
    );
    assert_eq!(out.code, EXIT_USAGE);
}

#[test]
fn a_folder_with_another_account_as_an_ordinary_user_is_needs_root_and_no_failure() {
    let fixture = Fixture::new("group-other", true);
    let solo = fixture.solo_folder();
    let before = fixture.file();
    let new_line = public_key_line(&ed25519_key()).expect("line");
    let add_as_other = |dry_run| RemoteKeyAction::Add {
        host: None,
        group: Some(solo.clone()),
        key: None,
        vault: None,
        line: Some(new_line.clone()),
        options: None,
        user: Some("deploy".to_string()),
        dry_run,
        stdin: false,
    };
    for dry_run in [true, false] {
        let out = run(&fixture.ctx(true), add_as_other(dry_run));
        let value: serde_json::Value = serde_json::from_str(&out.stdout).expect("JSON");
        let host = &value["hosts"][0];
        assert_eq!(host["outcome"], "needs-root");
        assert_eq!(host["account"], "deploy");
        assert_eq!(host["warning"], serde_json::Value::Null);
        assert_eq!(
            out.code, EXIT_GENERAL,
            "no host could be acted on and one needs root"
        );
        assert_eq!(fixture.file(), before);
    }

    let remove_as_other = RemoteKeyAction::Remove {
        host: None,
        group: Some(solo.clone()),
        fingerprint: vec![fingerprint(&fixture.foreign_line)],
        user: Some("deploy".to_string()),
        allow_empty: false,
        dry_run: true,
        stdin: false,
    };
    let out = run(&fixture.ctx(true), remove_as_other);
    let value: serde_json::Value = serde_json::from_str(&out.stdout).expect("JSON");
    assert_eq!(value["hosts"][0]["outcome"], "needs-root");
    assert_eq!(value["hosts"][0]["account"], "deploy");
    assert_eq!(out.code, EXIT_GENERAL);
    assert_eq!(fixture.file(), before);
}

#[test]
fn a_folder_as_the_connected_account_named_in_user_does_the_same_as_the_default() {
    let fixture = Fixture::new("group-own-user", true);
    let solo = fixture.solo_folder();
    let before = fixture.file();
    let me = current_user();
    let list_group = RemoteKeyAction::List {
        host: None,
        group: Some(solo.clone()),
        user: Some(me.clone()),
        all_users: false,
        stdin: false,
    };
    let out = run(&fixture.ctx(true), list_group);
    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    let value: serde_json::Value = serde_json::from_str(&out.stdout).expect("JSON");
    assert_eq!(value["hosts"][0]["accounts"][0]["account"], me.as_str());
    let new_line = public_key_line(&ed25519_key()).expect("line");
    let add = RemoteKeyAction::Add {
        host: None,
        group: Some(solo),
        key: None,
        vault: None,
        line: Some(new_line.clone()),
        options: None,
        user: Some(me),
        dry_run: false,
        stdin: false,
    };
    let out = run(&fixture.ctx(true), add);
    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    let value: serde_json::Value = serde_json::from_str(&out.stdout).expect("JSON");
    assert_eq!(value["hosts"][0]["outcome"], "added");
    assert_eq!(fixture.file(), format!("{before}{new_line}\n"));
}

#[test]
fn an_invalid_account_name_never_reaches_a_connection() {
    let fixture = Fixture::new("bad-user", true);
    let solo = fixture.solo_folder();
    // `dead` has no listener: reaching it would be a connect failure, not usage.
    let out = run(
        &fixture.ctx(false),
        RemoteKeyAction::Add {
            host: Some("dead".to_string()),
            group: None,
            key: None,
            vault: None,
            line: Some(public_key_line(&ed25519_key()).expect("line")),
            options: None,
            user: Some("Bad Name".to_string()),
            dry_run: true,
            stdin: false,
        },
    );
    assert_eq!(out.code, EXIT_USAGE, "{}", out.stderr);
    assert!(
        out.stderr.contains("not a valid account name"),
        "{}",
        out.stderr
    );
    let out = run(
        &fixture.ctx(false),
        RemoteKeyAction::List {
            host: Some("dead".to_string()),
            group: None,
            user: Some("Bad Name".to_string()),
            all_users: false,
            stdin: false,
        },
    );
    assert_eq!(out.code, EXIT_USAGE, "{}", out.stderr);
    let out = run(
        &fixture.ctx(false),
        RemoteKeyAction::Add {
            host: None,
            group: Some(solo),
            key: None,
            vault: None,
            line: Some(public_key_line(&ed25519_key()).expect("line")),
            options: None,
            user: Some("x;rm -rf /tmp".to_string()),
            dry_run: true,
            stdin: false,
        },
    );
    assert_eq!(out.code, EXIT_USAGE, "{}", out.stderr);
}

#[test]
fn a_folder_run_reports_per_host_and_a_dead_host_stops_nobody() {
    let fixture = Fixture::new("group", true);
    let before = fixture.file();
    let new_line = public_key_line(&ed25519_key()).expect("line");
    let action = |dry_run| RemoteKeyAction::Add {
        host: None,
        group: Some("web".to_string()),
        key: None,
        vault: None,
        line: Some(new_line.clone()),
        options: None,
        user: None,
        dry_run,
        stdin: false,
    };
    let dry = run(&fixture.ctx(true), action(true));
    let value: serde_json::Value = serde_json::from_str(&dry.stdout).expect("JSON");
    assert_eq!(value["dry_run"], true);
    let outcomes: Vec<&str> = value["hosts"]
        .as_array()
        .expect("hosts")
        .iter()
        .map(|h| h["outcome"].as_str().expect("outcome"))
        .collect();
    assert_eq!(outcomes, ["will-add", "unreachable"]);
    assert_eq!(dry.code, EXIT_GENERAL);
    assert_eq!(fixture.file(), before);

    let out = run(&fixture.ctx(true), action(false));
    let value: serde_json::Value = serde_json::from_str(&out.stdout).expect("JSON");
    let outcomes: Vec<&str> = value["hosts"]
        .as_array()
        .expect("hosts")
        .iter()
        .map(|h| h["outcome"].as_str().expect("outcome"))
        .collect();
    assert_eq!(outcomes, ["added", "unreachable"]);
    assert_eq!(fixture.file(), format!("{before}{new_line}\n"));
    let _: &Path = fixture.home.as_path();
}
