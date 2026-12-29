//! The key rotation, end to end, against the in-process `russh::server`.
//!
//! ## What is under test
//!
//! **No step can lock the person out of their own server.** The rotation
//! edits a file on the server (`authorized_keys`), so the instrument has to
//! be a server that **really** has that file — a mock would prove that the
//! rotation calls the right functions and nothing about what happens to the
//! file.
//!
//! ## The fixture
//!
//! `emuterra_sshcore`'s `test-support` server, in its **shell mode**: an
//! `exec` request runs the command with `/bin/sh` under a `HOME` of the
//! fixture's own, so `~/.ssh/authorized_keys` is a real file on disk and the
//! script that replaces it is a real script run by a real shell. The server
//! reads the accepted keys **from that file on every attempt**, so the
//! rotation's step 2 is visible to its step 3.
//!
//! ## Windows
//!
//! The whole file is skipped there, and it says why: the **server-side
//! shell** is what is under test, and Windows has no `/bin/sh`.
//!
//! ## No real server
//!
//! The address is `127.0.0.1` and the port is one the test opened itself.
//! No host name from anybody's `~/.ssh/config` appears anywhere in this file.

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emuterra_core::host_key::{
    ChangedDecision, ChangedRequest, HostKeyDecider, KnownHostsVerifier, UnknownDecision,
    UnknownRequest,
};
use emuterra_core::known_hosts::KnownHosts;
use emuterra_core::rotate::{
    rotate, FilesState, IdentityTarget, KeyTarget, RotationContext, RotationError, RotationPlan,
    RotationReport, ServerState, Step, StepResult,
};
use emuterra_core::WindowSize;
use emuterra_session::bookmarks::BookmarkStore;
use emuterra_sshcore::keygen::KeyType;
use emuterra_sshcore::test_support::{ed25519_key, public_key_line, spawn, ServerOptions};
use emuterra_sshcore::{HostKeyEntry, HostKeyVerifier};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The alias the config and the bookmark use.
const ALIAS: &str = "loopback";

/// The user the fixture authenticates as.
const USER: &str = "tester";

/// The name the bookmark has.
const BOOKMARK: &str = "loopback";

// ---------------------------------------------------------------------------
// The fixture
// ---------------------------------------------------------------------------

/// A directory the test may write in, removed when it goes out of scope.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-rotate-{tag}-{}-{:?}",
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
/// names the client's key, and a `known_hosts` that already knows the server.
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
    client_ssh: PathBuf,
    /// The key the client offers today — the one the rotation replaces.
    old_identity: PathBuf,
    /// The old key's `authorized_keys` line.
    old_line: String,
    /// Kept alive: the server exists only while the handle does.
    _server: emuterra_sshcore::test_support::TestServerHandle,
}

impl Fixture {
    /// A fixture whose server reads the accepted keys from the file **on every
    /// attempt** — the world a rotation lives in.
    fn new(tag: &str) -> Self {
        Self::with(tag, true, None)
    }

    /// The same, but the server keeps the list it was given and never looks at
    /// the file again.
    fn with_snapshot(tag: &str) -> Self {
        Self::with(tag, false, None)
    }

    /// A fixture whose `authorized_keys` holds `content` instead of the one
    /// line the old key needs.
    fn with(tag: &str, live: bool, content: Option<String>) -> Self {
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
        std::fs::write(
            &authorized,
            content.unwrap_or_else(|| format!("{old_line}\n")),
        )
        .expect("the authorized_keys file");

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
        let old_identity = client_ssh.join("work_key");
        emuterra_sshcore::test_support::write_private_key(&old_identity, &client_key)
            .expect("the client's key is written");
        std::fs::write(client_ssh.join("work_key.pub"), format!("{old_line}\n"))
            .expect("the client's public key");

        // The `known_hosts` that already knows the server's key: the rotation
        // is for a host the person has connected to before.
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

        Self {
            dir,
            _runtime: runtime,
            config,
            home,
            client_ssh,
            old_identity,
            old_line,
            _server: server,
        }
    }

    /// The server's `authorized_keys`, as it is on disk.
    fn authorized_keys(&self) -> String {
        std::fs::read_to_string(self.home.join(".ssh").join("authorized_keys"))
            .expect("the authorized_keys file")
    }

    /// The resolution of the host, with `identity` as its only key.
    fn resolved_with(&self, identity: &Path) -> emuterra_sshconf::ResolvedHost {
        let mut resolved = emuterra_core::resolve_alias(ALIAS, &self.config);
        resolved.identity_files = vec![identity.to_string_lossy().into_owned()];
        resolved.identities_only = true;
        resolved
    }

    /// Whether a connect with `identity` as the only key succeeds.
    fn can_connect(&self, identity: &Path) -> bool {
        let resolved = self.resolved_with(identity);
        let verifier: Arc<dyn HostKeyVerifier> = Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NeverAsked),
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

/// A decider that refuses every question — the fixture's host is already known,
/// so it is never asked anything, and a decider that answered would hide that.
struct NeverAsked;

impl HostKeyDecider for NeverAsked {
    fn unknown(&self, _request: &UnknownRequest) -> UnknownDecision {
        UnknownDecision::Cancel
    }

    fn changed(&self, _request: &ChangedRequest) -> ChangedDecision {
        ChangedDecision::Cancel
    }
}

// ---------------------------------------------------------------------------
// The bookmark
// ---------------------------------------------------------------------------

/// The bookmark store of the fixture.
fn store_of(dir: &Path) -> BookmarkStore {
    BookmarkStore::with_settings(dir.join("bookmarks.toml"), dir.join("settings.toml"))
}

/// The bookmark, written through the **real** store.
struct BookmarkTarget {
    store: BookmarkStore,
    name: String,
}

impl BookmarkTarget {
    /// A bookmark that is already there, so the rotation has something to
    /// point at.
    fn with_the_bookmark(dir: &Path) -> Self {
        let store = store_of(dir);
        store
            .upsert(emuterra_session::bookmarks::Bookmark {
                name: BOOKMARK.to_string(),
                alias: Some(ALIAS.to_string()),
                ..Default::default()
            })
            .expect("the bookmark is written");
        Self {
            store,
            name: BOOKMARK.to_string(),
        }
    }

    /// The bookmark that is **already** there — the second rotation of a host
    /// finds the first rotation's key in it, and it must not be written over.
    fn existing(dir: &Path) -> Self {
        Self {
            store: store_of(dir),
            name: BOOKMARK.to_string(),
        }
    }
}

impl IdentityTarget for BookmarkTarget {
    fn point_at(&mut self, identity: &Path) -> Result<(), String> {
        let mut all = self.store.load().map_err(|e| e.to_string())?;
        let Some(bookmark) = all.iter_mut().find(|b| b.name == self.name) else {
            return Err(format!("there is no bookmark named `{}`", self.name));
        };
        bookmark.identity_file = Some(identity.to_string_lossy().into_owned());
        self.store
            .upsert(bookmark.clone())
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// The bookmark's own `IdentityFile` override, read back from the store.
fn bookmark_identity(dir: &Path) -> Option<String> {
    store_of(dir)
        .load()
        .expect("the bookmarks")
        .into_iter()
        .find(|b| b.name == BOOKMARK)
        .and_then(|b| b.identity_file)
}

// ---------------------------------------------------------------------------
// Running the rotation
// ---------------------------------------------------------------------------

/// The steps the observer saw.
fn observer() -> Arc<Mutex<Vec<(Step, StepResult)>>> {
    Arc::new(Mutex::new(Vec::new()))
}

/// Runs the rotation against the fixture.
fn run(
    fixture: &Fixture,
    plan: RotationPlan,
    old_identity: Option<&Path>,
    target: Option<Box<dyn IdentityTarget>>,
    seen: &Arc<Mutex<Vec<(Step, StepResult)>>>,
) -> Result<RotationReport, RotationError> {
    let resolved = emuterra_core::resolve_alias(ALIAS, &fixture.config);
    let recorder = Arc::clone(seen);
    // A **closure** and not a function item: the context holds a reference to
    // it, and a reference to a temporary would not live long enough.
    let verifier = |resolved: &emuterra_sshconf::ResolvedHost| -> Arc<dyn HostKeyVerifier> {
        Arc::new(KnownHostsVerifier::new(
            resolved,
            true,
            Arc::new(NeverAsked),
        ))
    };
    let context = RotationContext {
        legacy_algorithms: false,
        resolved: &resolved,
        passwords: Box::new(emuterra_sshcore::NoPassword),
        passphrases: None,
        verifier: &verifier,
        key_dir: fixture.client_ssh.clone(),
        old_identity: old_identity.map(|p| p.to_path_buf()),
        target,
    };
    rotate(ALIAS, &plan, context, &move |step, result| {
        recorder
            .lock()
            .expect("the steps lock")
            .push((step, result));
    })
}

/// The plan of a rotation that keeps the old key.
fn keeping_plan() -> RotationPlan {
    RotationPlan {
        key_type: KeyType::Ed25519,
        passphrase: None,
        remove_old: false,
        key: KeyTarget::Own,
    }
}

/// The plan of a rotation that removes the old key.
fn removing_plan() -> RotationPlan {
    RotationPlan {
        key_type: KeyType::Ed25519,
        passphrase: None,
        remove_old: true,
        key: KeyTarget::Own,
    }
}

// ---------------------------------------------------------------------------
// The tests
// ---------------------------------------------------------------------------

/// The design's step 3: the new key authenticates **and** the old one still
/// does.
///
/// The rotation is asked to **keep** the old key, so the state the server is
/// left in is the state after step 3 — and both keys have to work in it.
#[test]
fn after_the_verification_both_keys_work() {
    let fixture = Fixture::new("both");
    let seen = observer();
    let target = BookmarkTarget::with_the_bookmark(&fixture.dir.path("bookmarks"));

    let report = run(
        &fixture,
        keeping_plan(),
        Some(&fixture.old_identity),
        Some(Box::new(target)),
        &seen,
    )
    .expect("the rotation finishes");

    assert_eq!(
        report.server_state,
        ServerState::BothKeys,
        "the server holds both keys after the verification"
    );
    assert!(
        fixture.can_connect(&report.new_identity),
        "the new key authenticates"
    );
    assert!(
        fixture.can_connect(&fixture.old_identity),
        "the old key still authenticates — the rotation has not removed it"
    );
    let file = fixture.authorized_keys();
    assert!(
        file.contains(&report.public_line),
        "the new key's line is on the server: {file}"
    );
    assert!(
        file.contains(&fixture.old_line),
        "the old key's line is still on the server: {file}"
    );
}

/// The design's step 4: after the old key's line is gone, **only** the new
/// key works.
#[test]
fn after_the_removal_only_the_new_key_works() {
    let fixture = Fixture::new("removal");
    let seen = observer();
    let target = BookmarkTarget::with_the_bookmark(&fixture.dir.path("bookmarks"));

    let report = run(
        &fixture,
        removing_plan(),
        Some(&fixture.old_identity),
        Some(Box::new(target)),
        &seen,
    )
    .expect("the rotation finishes");

    assert_eq!(
        report.server_state,
        ServerState::NewKeyOnly,
        "the server holds only the new key"
    );
    assert!(
        fixture.can_connect(&report.new_identity),
        "the new key authenticates"
    );
    assert!(
        !fixture.can_connect(&fixture.old_identity),
        "the old key does **not** authenticate any more"
    );
    let file = fixture.authorized_keys();
    assert!(
        !file.contains(&fixture.old_line),
        "the old key's line is gone from the server: {file}"
    );
}

/// The injection is the server: it keeps the list of keys it was given and
/// never looks at the file again, so the new key is refused exactly as a
/// server that had not been updated would refuse it.
#[test]
fn a_rotation_that_cannot_verify_leaves_the_old_key_working() {
    let fixture = Fixture::with_snapshot("verify-fails");
    let seen = observer();
    let target = BookmarkTarget::with_the_bookmark(&fixture.dir.path("bookmarks"));

    let error = run(
        &fixture,
        removing_plan(),
        Some(&fixture.old_identity),
        Some(Box::new(target)),
        &seen,
    )
    .expect_err("the rotation stops at the verification");

    assert_eq!(
        error.step,
        Step::Verify,
        "the rotation stopped at the verification — and nowhere else"
    );
    assert_eq!(
        error.server_state,
        ServerState::BothKeys,
        "the server holds both keys: the new one was added and the old one is still there"
    );
    assert_eq!(
        error.files_state,
        FilesState::NewKeyWritten,
        "the new private key was written and the old one was left where it was"
    );

    let file = fixture.authorized_keys();
    assert!(
        file.contains(&fixture.old_line),
        "the old key's line is still on the server: {file}"
    );
    assert_eq!(
        file.lines().filter(|l| l.contains("ssh-ed25519")).count(),
        2,
        "the server's file holds both lines: {file}"
    );
    assert!(
        fixture.can_connect(&fixture.old_identity),
        "the old key still authenticates — the person is not locked out"
    );
    assert!(
        fixture.old_identity.exists(),
        "the old private key was not touched"
    );
    assert!(
        bookmark_identity(&fixture.dir.path("bookmarks")).is_none(),
        "the host was not pointed at the new key: the rotation did not finish"
    );
}

/// The file holds every case at once: a comment that mentions the key, a line
/// with options (`from=…`), the old key's line, a **duplicate** of it, a line
/// whose body **starts with** the old key's body, and another key.
#[test]
fn the_removal_takes_the_old_key_and_nothing_else() {
    let fixture = Fixture::new("exact");
    let other = ed25519_key();
    let other_line = public_key_line(&other).expect("the other key's line");
    let old_identity = fixture
        .old_line
        .split_whitespace()
        .nth(1)
        .expect("the body");
    let comment = format!("# the old key: {}\n", fixture.old_line);
    let with_options = format!("from=\"192.0.2.0/24\" {}\n", fixture.old_line);
    let duplicate = format!("{}\n", fixture.old_line);
    // A line whose body **starts with** the old key's body: a different key,
    // and one that a prefix comparison would take.
    let prefix = format!("ssh-ed25519-cert-v01@openssh.com {old_identity}\n");
    let content =
        format!("{comment}{with_options}{duplicate}{prefix}{other_line} someone@example\n");
    std::fs::write(fixture.home.join(".ssh").join("authorized_keys"), &content)
        .expect("the authorized_keys file");

    let seen = observer();
    let target = BookmarkTarget::with_the_bookmark(&fixture.dir.path("bookmarks"));
    let report = run(
        &fixture,
        removing_plan(),
        Some(&fixture.old_identity),
        Some(Box::new(target)),
        &seen,
    )
    .expect("the rotation finishes");

    let file = fixture.authorized_keys();
    // The **entries** of the file, and not the file itself: the comment
    // mentions the old key, and a comment is not an entry.
    let old_entry =
        emuterra_sshcore::authorized_keys::parse_line(&fixture.old_line).expect("the old key");
    let entries: Vec<_> = file
        .lines()
        .filter_map(emuterra_sshcore::authorized_keys::parse_line)
        .collect();
    assert!(
        !entries.contains(&old_entry),
        "the old key's lines are gone — the plain one, the duplicate and the one with \
         options alike: {file}"
    );
    assert!(
        file.contains(&comment),
        "the comment is still there: {file}"
    );
    assert!(
        file.contains(&prefix),
        "the line whose body starts with the old key's body is still there: {file}"
    );
    assert!(
        file.contains(&other_line),
        "the other key is still there: {file}"
    );
    assert!(
        file.contains(&report.public_line),
        "the new key's line is there: {file}"
    );
    assert_eq!(
        entries.len(),
        2,
        "the file holds the other key and the new one: {file}"
    );
}

/// The steps are **idempotent**: a second rotation does not duplicate
/// anything, and nothing that worked stops working.
#[test]
fn running_the_rotation_twice_duplicates_nothing() {
    let fixture = Fixture::new("twice");
    let seen = observer();
    let bookmarks = fixture.dir.path("bookmarks");

    let first = run(
        &fixture,
        keeping_plan(),
        Some(&fixture.old_identity),
        Some(Box::new(BookmarkTarget::with_the_bookmark(&bookmarks))),
        &seen,
    )
    .expect("the first rotation finishes");

    // The second rotation is the realistic one: the bookmark points at the
    // first rotation's key, so **that** is the key this one replaces.
    let second = run(
        &fixture,
        keeping_plan(),
        Some(&first.new_identity),
        Some(Box::new(BookmarkTarget::existing(&bookmarks))),
        &seen,
    )
    .expect("the second rotation finishes");

    let file = fixture.authorized_keys();
    let lines: Vec<&str> = file.lines().filter(|l| !l.trim().is_empty()).collect();
    let mut unique = lines.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(
        lines.len(),
        unique.len(),
        "no line is in the file twice: {file}"
    );
    assert!(
        fixture.can_connect(&first.new_identity),
        "the first rotation's key still works"
    );
    assert!(
        fixture.can_connect(&second.new_identity),
        "the second rotation's key works"
    );
    assert!(
        fixture.can_connect(&fixture.old_identity),
        "the old key was not removed — both rotations kept it"
    );
}

/// The new private key is the owner's alone, and the old one is **renamed**,
/// never deleted.
#[test]
fn the_new_key_is_private_and_the_old_one_is_renamed() {
    use std::os::unix::fs::PermissionsExt as _;

    let fixture = Fixture::new("files");
    let seen = observer();
    let target = BookmarkTarget::with_the_bookmark(&fixture.dir.path("bookmarks"));
    let old_content = std::fs::read(&fixture.old_identity).expect("the old key");

    let report = run(
        &fixture,
        removing_plan(),
        Some(&fixture.old_identity),
        Some(Box::new(target)),
        &seen,
    )
    .expect("the rotation finishes");

    let mode = std::fs::metadata(&report.new_identity)
        .expect("the new key")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(
        mode, 0o600,
        "the new private key is the owner's alone: {mode:o}"
    );

    let retired = report.retired_identity.expect("the old key was retired");
    assert!(
        retired.exists(),
        "the old key is still there, under its new name: {}",
        retired.display()
    );
    assert!(
        retired
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .contains(".retired-"),
        "the new name says when it was retired: {}",
        retired.display()
    );
    assert_eq!(
        std::fs::read(&retired).expect("the retired key"),
        old_content,
        "the old key was **renamed**, not deleted and not rewritten"
    );
    assert!(
        !fixture.old_identity.exists(),
        "the old key is not under its old name any more"
    );
}

/// The bookmark carries the new key and the person's `~/.ssh/config` is
/// **byte for byte** what it was.
#[test]
fn the_bookmark_points_at_the_new_key_and_the_config_is_untouched() {
    let fixture = Fixture::new("bookmark");
    let seen = observer();
    let target = BookmarkTarget::with_the_bookmark(&fixture.dir.path("bookmarks"));
    let config_before = std::fs::read(&fixture.config).expect("the config");

    let report = run(
        &fixture,
        removing_plan(),
        Some(&fixture.old_identity),
        Some(Box::new(target)),
        &seen,
    )
    .expect("the rotation finishes");

    assert_eq!(
        bookmark_identity(&fixture.dir.path("bookmarks")).as_deref(),
        Some(report.new_identity.to_string_lossy().as_ref()),
        "the bookmark's IdentityFile override points at the new key"
    );
    assert_eq!(
        std::fs::read(&fixture.config).expect("the config"),
        config_before,
        "the person's ssh/config is byte for byte what it was"
    );
}

/// The error names the step and **both** states.
#[test]
fn the_error_names_the_step_and_the_two_states() {
    let fixture = Fixture::with_snapshot("error");
    let seen = observer();
    let target = BookmarkTarget::with_the_bookmark(&fixture.dir.path("bookmarks"));

    let error = run(
        &fixture,
        removing_plan(),
        Some(&fixture.old_identity),
        Some(Box::new(target)),
        &seen,
    )
    .expect_err("the rotation stops at the verification");

    let text = error.to_string();
    assert!(
        text.contains("verify"),
        "the message names the step: {text}"
    );
    assert!(
        text.contains(error.server_state.as_str()),
        "the message names the state of the server: {text}"
    );
    assert!(
        text.contains(error.files_state.as_str()),
        "the message names the state of the files: {text}"
    );
}

/// The observer is told about every step, in order — the window shows them one
/// by one.
#[test]
fn the_observer_sees_the_five_steps_in_order() {
    let fixture = Fixture::new("steps");
    let seen = observer();
    let target = BookmarkTarget::with_the_bookmark(&fixture.dir.path("bookmarks"));

    run(
        &fixture,
        removing_plan(),
        Some(&fixture.old_identity),
        Some(Box::new(target)),
        &seen,
    )
    .expect("the rotation finishes");

    let steps: Vec<Step> = seen
        .lock()
        .expect("the steps lock")
        .iter()
        .map(|(step, _)| *step)
        .collect();
    assert_eq!(
        steps,
        vec![
            Step::Generate,
            Step::Append,
            Step::Verify,
            Step::RemoveOld,
            Step::PointAt
        ],
        "the five steps, in order"
    );
}

/// **The rule the module exists for, reached by a different road.**
///
/// A rotation with **no target** — no bookmark to point the host at the new
/// key — must not remove the old key from the server. Without the guard, the
/// host would be left with a key on the server that it does not use and a
/// private key on disk that has been renamed: locked out, with nothing to
/// show for it.
///
/// The new key **is** still added — that is useful on its own — and the old
/// key still works.
#[test]
fn a_rotation_without_a_bookmark_keeps_the_old_key() {
    let fixture = Fixture::new("no-target");
    let seen = observer();

    let report = run(
        &fixture,
        removing_plan(),
        Some(&fixture.old_identity),
        // **No target**: nothing to point the host at.
        None,
        &seen,
    )
    .expect("the rotation finishes");

    assert_eq!(
        report.server_state,
        ServerState::BothKeys,
        "the server still holds the old key: the rotation had nowhere to point at"
    );
    let file = fixture.authorized_keys();
    assert!(
        file.contains(&fixture.old_line),
        "the old key's line is still on the server: {file}"
    );
    assert!(
        fixture.can_connect(&fixture.old_identity),
        "the old key still authenticates — the person is not locked out"
    );
    assert!(
        fixture.old_identity.exists(),
        "the old private key was not renamed"
    );
    assert!(report.retired_identity.is_none(), "and nothing was retired");
}

/// The step that was skipped says **why**, in words a person reads.
#[test]
fn the_skipped_removal_says_why() {
    let fixture = Fixture::new("no-target-reason");
    let seen = observer();

    let report = run(
        &fixture,
        removing_plan(),
        Some(&fixture.old_identity),
        None,
        &seen,
    )
    .expect("the rotation finishes");

    let reason = report
        .steps
        .iter()
        .find(|(s, _)| *s == Step::RemoveOld)
        .map(|(_, r)| r.clone())
        .expect("the removal step is in the report");
    let StepResult::Skipped { reason } = reason else {
        panic!("the removal was skipped, not done: {reason:?}");
    };
    assert!(
        reason.to_string().contains("cannot be pointed at"),
        "the reason names the cause: {reason}"
    );
}

/// Two rotations on the **same day** must not write the same file: the second
/// would overwrite the key the host is using.
#[test]
fn two_rotations_on_the_same_day_do_not_overwrite_the_first_key() {
    let fixture = Fixture::new("same-day");
    let seen = observer();
    let bookmarks = fixture.dir.path("bookmarks");

    let first = run(
        &fixture,
        keeping_plan(),
        Some(&fixture.old_identity),
        Some(Box::new(BookmarkTarget::with_the_bookmark(&bookmarks))),
        &seen,
    )
    .expect("the first rotation finishes");

    let second = run(
        &fixture,
        keeping_plan(),
        Some(&first.new_identity),
        Some(Box::new(BookmarkTarget::existing(&bookmarks))),
        &seen,
    )
    .expect("the second rotation finishes");

    assert_ne!(
        first.new_identity, second.new_identity,
        "the two rotations wrote two different files"
    );
    assert!(
        first.new_identity.exists(),
        "the first rotation's key is still there: {}",
        first.new_identity.display()
    );
    assert!(
        fixture.can_connect(&first.new_identity),
        "and it still authenticates"
    );
}
