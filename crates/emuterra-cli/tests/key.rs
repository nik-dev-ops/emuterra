//! `emt key rotate` — the shell's half of the rotation.
//!
//! ## What is under test
//!
//! The **CLI's** side of the five steps: the exit codes, the progress that is
//! printed as the steps happen, the JSON contract, and the rule that a failure
//! at the verification leaves the old key working.
//!
//! The **core's** side is `crates/emuterra-core/tests/rotate.rs`, and this file
//! does not repeat it: it drives the **command** and asks what a person would
//! see.
//!
//! ## The fixture
//!
//! `emuterra_sshcore`'s `test-support` server in its **shell mode**, exactly as
//! the core's own test uses it: an `exec` request runs the command with
//! `/bin/sh` under a `HOME` of the fixture's own, so the server's
//! `~/.ssh/authorized_keys` is a real file and the script that replaces it is a
//! real script run by a real shell.
//!
//! ## Windows
//!
//! The whole file is skipped there, and it says why: the **server-side
//! shell** is what is under test, and Windows has no `/bin/sh`.
//!
//! ## No real server
//!
//! The address is `127.0.0.1` and the port is one the test opened itself. No
//! host name from anybody's `~/.ssh/config` appears anywhere in this file.

// The `trust` feature is in the gate because the file drives the **rotation**,
// and the rotation needs `emuterra-core` (the `known_hosts` store and the
// window's size) — which is behind that feature. The gate is the same one
// the sibling files use (`key_install.rs`, `secret.rs`, `password.rs`).
#![cfg(all(unix, feature = "trust"))]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use emuterra_cli::{cmd_key, Ctx, KeyAction, EXIT_AUTH, EXIT_NOT_FOUND, EXIT_OK, EXIT_USAGE};
use emuterra_core::known_hosts::KnownHosts;
use emuterra_core::WindowSize;
use emuterra_session::bookmarks::BookmarkStore;
use emuterra_sshcore::test_support::{ed25519_key, public_key_line, spawn, ServerOptions};
use emuterra_sshcore::HostKeyEntry;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The alias the config and the bookmark use.
const ALIAS: &str = "loopback";

/// The user the fixture authenticates as.
const USER: &str = "tester";

// ---------------------------------------------------------------------------
// The fixture
// ---------------------------------------------------------------------------

/// A directory the test may write in, removed when it goes out of scope.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-cli-key-{tag}-{}-{:?}",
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

/// `/` instead of `\`, so the path written into `ssh/config` is one Windows
/// accepts too.
fn config_value(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// An ephemeral port that is then given up.
fn a_free_port() -> u16 {
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a probe listener");
    let port = probe.local_addr().expect("the probe address").port();
    drop(probe);
    port
}

/// Binds `port`, retrying while the previous socket is still being closed.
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

/// The fixture: a server whose `authorized_keys` is a real file, a config that
/// names the client's key, a `known_hosts` that already knows the server, and a
/// bookmark that points at the key being replaced.
struct Fixture {
    /// Kept alive: the runtime owns the server's task and the directory owns
    /// the files.
    dir: TempDir,
    _runtime: Runtime,
    config: PathBuf,
    /// The server's `HOME`: its `~/.ssh/authorized_keys` is the file the
    /// rotation edits.
    home: PathBuf,
    /// The client's `~/.ssh`.
    ///
    /// It is **not** where the new key goes: the key directory is the ssh
    /// config's own directory, and the config lives in the fixture's root.
    #[allow(dead_code)]
    client_ssh: PathBuf,
    /// The key the client offers today — the one the rotation replaces.
    old_identity: PathBuf,
    /// The old key's `authorized_keys` line.
    old_line: String,
    /// The bookmarks file the command writes into.
    bookmarks: PathBuf,
    /// Kept alive: the server exists only while the handle does.
    _server: emuterra_sshcore::test_support::TestServerHandle,
}

impl Fixture {
    /// A fixture whose server reads the accepted keys from the file **on every
    /// attempt** — the world a rotation lives in.
    fn new(tag: &str) -> Self {
        Self::with(tag, true)
    }

    /// The same, but the server keeps the list it was given and never looks at
    /// the file again.
    ///
    /// That is the **injection** of the failure case: the file on disk changes
    /// and the server goes on accepting exactly what it accepted before, so the
    /// new key is refused — and the rotation has to stop where it must.
    fn with_snapshot(tag: &str) -> Self {
        Self::with(tag, false)
    }

    fn with(tag: &str, live: bool) -> Self {
        let dir = TempDir::new(tag);
        let runtime = Runtime::new().expect("a runtime");
        let port = a_free_port();

        let host_key = ed25519_key();
        let client_key = ed25519_key();
        let old_line = public_key_line(&client_key).expect("the old key's line");

        // The server's `HOME`, and the file the rotation will edit.
        let home = dir.path("server-home");
        std::fs::create_dir_all(home.join(".ssh")).expect("the server's .ssh");
        let authorized = home.join(".ssh").join("authorized_keys");
        std::fs::write(&authorized, format!("{old_line}\n")).expect("the authorized_keys file");

        let listener = bind(&runtime, port);
        let server = runtime.block_on(spawn(
            ServerOptions {
                host_key: host_key.clone(),
                shell_home: Some(home.clone()),
                authorized_keys_live: live,
                // The snapshot: what the server accepts when it does not read
                // the file.
                authorized_keys: vec![client_key.public_key().clone()],
                ..Default::default()
            },
            listener,
        ));

        // The client's `~/.ssh` and its key.
        let client_ssh = dir.path("client-ssh");
        std::fs::create_dir_all(&client_ssh).expect("the client's .ssh");
        let old_identity = client_ssh.join("id_ed25519");
        emuterra_sshcore::test_support::write_private_key(&old_identity, &client_key)
            .expect("the client's key is written");
        std::fs::write(client_ssh.join("id_ed25519.pub"), format!("{old_line}\n"))
            .expect("the client's public key");

        // The `known_hosts` that already knows the server's key: the rotation
        // is for a host the person has connected to before. **The CLI has no
        // panel to ask in**, so it refuses every question — and a rotation of a
        // host whose key is not recorded cannot start at all.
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
            .expect("the host key is written");

        let config = dir.path("config");
        std::fs::write(
            &config,
            format!(
                "Host {ALIAS}\n    HostName 127.0.0.1\n    Port {port}\n    User {USER}\n    \
                 IdentityFile {identity}\n    IdentitiesOnly yes\n    \
                 PreferredAuthentications publickey\n    PubkeyAuthentication yes\n    \
                 UserKnownHostsFile {known_hosts}\n    StrictHostKeyChecking ask\n",
                identity = config_value(&old_identity),
                known_hosts = config_value(&known_hosts),
            ),
        )
        .expect("the config is written");

        // The **bookmark**: the rotation records the new key here, and the
        // bookmark's own `IdentityFile` override is the key that is really in
        // use.
        let bookmarks = dir.path("bookmarks.toml");
        let bookmark_store =
            BookmarkStore::with_settings(bookmarks.clone(), dir.path("settings.toml"));
        bookmark_store
            .upsert(emuterra_session::bookmarks::Bookmark {
                name: ALIAS.to_string(),
                alias: Some(ALIAS.to_string()),
                identity_file: Some(config_value(&old_identity)),
                ..Default::default()
            })
            .expect("the bookmark is written");

        Self {
            dir,
            _runtime: runtime,
            config,
            home,
            client_ssh,
            old_identity,
            old_line,
            bookmarks,
            _server: server,
        }
    }

    /// The server's `authorized_keys`, as it is on disk.
    fn authorized_keys(&self) -> String {
        std::fs::read_to_string(self.home.join(".ssh").join("authorized_keys"))
            .expect("the authorized_keys file")
    }

    /// The context the command is given.
    fn ctx(&self) -> Ctx {
        Ctx {
            json: false,
            ssh_config: Some(self.config.clone()),
            settings_path: Some(self.dir.path("settings.toml")),
            bookmarks_path: Some(self.bookmarks.clone()),
            vault_path: Some(self.dir.path("vault.dat")),
            ..Default::default()
        }
    }

    /// The bookmark's own `IdentityFile` override, read back from the store.
    fn bookmark_identity(&self) -> Option<String> {
        BookmarkStore::with_settings(self.bookmarks.clone(), self.dir.path("settings.toml"))
            .load()
            .expect("the bookmarks")
            .into_iter()
            .find(|b| b.name == ALIAS)
            .and_then(|b| b.identity_file)
    }

    /// Whether the old key still authenticates.
    fn old_key_works(&self) -> bool {
        let resolved = emuterra_core::resolve_alias(ALIAS, &self.config);
        let verifier: Arc<dyn emuterra_sshcore::HostKeyVerifier> =
            Arc::new(emuterra_core::host_key::KnownHostsVerifier::new(
                &resolved,
                true,
                Arc::new(emuterra_core::host_key::NoDecider),
            ));
        match emuterra_core::connect(
            &resolved,
            WindowSize::default(),
            Box::new(emuterra_sshcore::NoPassword),
            verifier,
            None,
            emuterra_core::connect::ConnectOptions::default(),
        ) {
            Ok(session) => {
                drop(session);
                true
            }
            Err(_) => false,
        }
    }
}

/// The command's answer, with the progress collected.
fn rotate(ctx: &Ctx, keep_old: bool) -> emuterra_cli::Output {
    cmd_key::output(
        ctx,
        KeyAction::Rotate {
            alias: ALIAS.to_string(),
            keep_old,
            key_type: None,
            key: None,
            remember: false,
            stdin: false,
        },
    )
}

// ---------------------------------------------------------------------------
// The tests
// ---------------------------------------------------------------------------

/// The happy path: the five steps happen, the new key is on the server, the
/// bookmark points at it, and the person's `ssh/config` is **byte for byte**
/// what it was.
#[test]
fn the_rotation_runs_the_five_steps_and_records_the_new_key() {
    let fixture = Fixture::new("ok");
    let config_before = std::fs::read(&fixture.config).expect("the config");

    let out = rotate(&fixture.ctx(), false);

    assert_eq!(out.code, EXIT_OK, "the rotation finished: {}", out.stderr);
    // The **progress**: every step, in order, on stderr.
    for step in ["generate", "append", "verify", "remove-old", "point-at"] {
        assert!(
            out.stderr.contains(step),
            "the progress names the `{step}` step: {}",
            out.stderr
        );
    }
    // The **result**: on stdout, because stdout is data.
    assert!(
        out.stdout.contains("the key of loopback was rotated"),
        "the summary is on stdout: {}",
        out.stdout
    );
    assert!(
        out.stdout.contains("SHA256:"),
        "the summary carries the new key's fingerprint: {}",
        out.stdout
    );

    // The server holds **only** the new key: the old one was removed.
    let file = fixture.authorized_keys();
    assert!(
        !file.contains(&fixture.old_line),
        "the old key's line is gone from the server: {file}"
    );
    assert_eq!(
        file.lines().filter(|l| l.contains("ssh-ed25519")).count(),
        1,
        "the server holds one key: {file}"
    );

    // The bookmark points at the new key, and the **config** is untouched.
    let bookmark = fixture
        .bookmark_identity()
        .expect("the bookmark's identity");
    assert_ne!(
        bookmark,
        config_value(&fixture.old_identity),
        "the bookmark points at a new file"
    );
    assert!(
        Path::new(&bookmark).exists(),
        "and that file is there: {bookmark}"
    );
    assert_eq!(
        std::fs::read(&fixture.config).expect("the config"),
        config_before,
        "the person's ssh/config is byte for byte what it was"
    );
}

/// A host that **only a bookmark** defines — no `Host` block in the config —
/// is rotated at the bookmark's address, the one the terminal dials. It used to
/// be looked up as a DNS name ("No such host is known").
#[test]
fn a_bookmark_only_host_is_rotated_at_its_bookmarks_address() {
    let fixture = Fixture::new("bookmark-only");
    let config = std::fs::read_to_string(&fixture.config).expect("the config");
    // Everything the `Host loopback` block said moves into the bookmark and a
    // catch-all; the block itself is gone.
    let port: u16 = config
        .lines()
        .find_map(|l| l.trim().strip_prefix("Port ").and_then(|p| p.parse().ok()))
        .expect("the port");
    let known_hosts = config
        .lines()
        .find_map(|l| {
            l.trim()
                .strip_prefix("UserKnownHostsFile ")
                .map(str::to_owned)
        })
        .expect("the known hosts");
    std::fs::write(
        &fixture.config,
        format!(
            "Host *
    PreferredAuthentications publickey
    IdentitiesOnly yes
                 UserKnownHostsFile {known_hosts}
    StrictHostKeyChecking ask
"
        ),
    )
    .expect("the config is rewritten");
    let store =
        BookmarkStore::with_settings(fixture.bookmarks.clone(), fixture.dir.path("settings.toml"));
    store
        .upsert(emuterra_session::bookmarks::Bookmark {
            name: "bookmark-only".to_string(),
            hostname: "127.0.0.1".to_string(),
            port,
            user: USER.to_string(),
            identity_file: Some(config_value(&fixture.old_identity)),
            ..Default::default()
        })
        .expect("the bookmark is written");

    let out = cmd_key::output(
        &fixture.ctx(),
        KeyAction::Rotate {
            alias: "bookmark-only".to_string(),
            keep_old: false,
            key_type: None,
            key: None,
            remember: false,
            stdin: false,
        },
    );

    assert_eq!(out.code, EXIT_OK, "the rotation finished: {}", out.stderr);
    assert!(
        !fixture.authorized_keys().contains(&fixture.old_line),
        "the old key is gone from the server"
    );
}

/// `--keep-old` leaves the old key **working** on the server.
#[test]
fn keeping_the_old_key_leaves_it_working() {
    let fixture = Fixture::new("keep");

    let out = rotate(&fixture.ctx(), true);

    assert_eq!(out.code, EXIT_OK, "the rotation finished: {}", out.stderr);
    let file = fixture.authorized_keys();
    assert!(
        file.contains(&fixture.old_line),
        "the old key is still on the server: {file}"
    );
    assert!(
        fixture.old_key_works(),
        "and the old key still authenticates"
    );
    assert!(
        fixture.old_identity.exists(),
        "the old private key was not renamed"
    );
}

/// **The failure case**: the new key does not authenticate, so the rotation
/// stops at step 3 — and the old key still works and the server still holds
/// both lines. This is the rule the whole feature exists for.
#[test]
fn a_rotation_that_cannot_verify_leaves_the_old_key_working() {
    let fixture = Fixture::with_snapshot("verify-fails");

    let out = rotate(&fixture.ctx(), false);

    assert_eq!(
        out.code, EXIT_AUTH,
        "the exit code says the server refused the new key: {}",
        out.stderr
    );
    // The message names the **step** and **both** states.
    assert!(
        out.stderr.contains("verify"),
        "the message names the step: {}",
        out.stderr
    );
    assert!(
        out.stderr.contains("holds both the old and the new key"),
        "the message names the state of the server: {}",
        out.stderr
    );
    assert!(
        out.stderr.contains("the new private key was written"),
        "the message names the state of the files: {}",
        out.stderr
    );
    // And the person is **not** locked out.
    assert!(
        fixture.old_key_works(),
        "the old key still authenticates — the person is not locked out"
    );
    let file = fixture.authorized_keys();
    assert!(
        file.contains(&fixture.old_line),
        "the old key's line is still on the server: {file}"
    );
    assert_eq!(
        file.lines().filter(|l| l.contains("ssh-ed25519")).count(),
        2,
        "the server holds both lines: {file}"
    );
    assert!(
        fixture.bookmark_identity().is_none()
            || fixture.bookmark_identity().as_deref()
                == Some(config_value(&fixture.old_identity).as_str()),
        "the host was not pointed at a new key: the rotation did not finish"
    );
}

/// A host that is not in the config is **not found** — and nothing is written.
#[test]
fn an_unknown_alias_is_not_found() {
    let fixture = Fixture::new("unknown");
    let out = cmd_key::output(
        &fixture.ctx(),
        KeyAction::Rotate {
            alias: "no-such-host".to_string(),
            keep_old: false,
            key_type: None,
            key: None,
            remember: false,
            stdin: false,
        },
    );
    assert_eq!(out.code, EXIT_NOT_FOUND, "{}", out.stderr);
    assert!(
        out.stderr.contains("no host named `no-such-host`"),
        "the message names the host: {}",
        out.stderr
    );
}

/// A kind of key the program does not have is a **usage** fault, and it is
/// refused **before** anything is written.
#[test]
fn an_unknown_key_type_is_a_usage_fault() {
    let fixture = Fixture::new("bad-type");
    let out = cmd_key::output(
        &fixture.ctx(),
        KeyAction::Rotate {
            alias: ALIAS.to_string(),
            keep_old: false,
            key_type: Some("dsa".to_string()),
            key: None,
            remember: false,
            stdin: false,
        },
    );
    assert_eq!(out.code, EXIT_USAGE, "{}", out.stderr);
    assert!(
        out.stderr.contains("`dsa` is not a kind of key"),
        "the message names the value: {}",
        out.stderr
    );
}

/// The JSON form is a **contract**: the steps are in it, and the result is
/// machine-readable.
#[test]
fn the_json_form_carries_the_steps() {
    let fixture = Fixture::new("json");
    let mut ctx = fixture.ctx();
    ctx.json = true;

    let out = cmd_key::output(
        &ctx,
        KeyAction::Rotate {
            alias: ALIAS.to_string(),
            keep_old: false,
            key_type: None,
            key: None,
            remember: false,
            stdin: false,
        },
    );

    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    let value: serde_json::Value = serde_json::from_str(&out.stdout).expect("the output is JSON");
    assert_eq!(value["alias"], "loopback");
    let steps = value["steps"].as_array().expect("the steps are an array");
    assert_eq!(steps.len(), 5, "the five steps: {value}");
    assert_eq!(steps[0]["name"], "generate");
    assert_eq!(steps[2]["name"], "verify");
    assert_eq!(steps[2]["outcome"], "done");
    assert!(
        value["fingerprint_sha256"]
            .as_str()
            .is_some_and(|f| f.starts_with("SHA256:")),
        "the fingerprint is in it: {value}"
    );
}

/// The **key directory** is the ssh config's own directory and not a constant:
/// the new key is written beside the config's directory.
#[test]
fn the_new_key_is_written_beside_the_config() {
    let fixture = Fixture::new("keydir");

    let out = rotate(&fixture.ctx(), false);

    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    // The config's own directory: `…/config` and `…/<alias>_ed25519_<date>`
    // are neighbours.
    let config_dir = fixture
        .config
        .parent()
        .expect("the config has a directory")
        .to_path_buf();
    let written: Vec<PathBuf> = std::fs::read_dir(&config_dir)
        .expect("the config's directory")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("loopback_ed25519_") && !n.ends_with(".pub"))
        })
        .collect();
    assert_eq!(
        written.len(),
        1,
        "exactly one new key was written beside the config: {written:?}"
    );
}
