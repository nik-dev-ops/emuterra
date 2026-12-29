//! Installing a key on a host that uses a password, and one key per folder —
//! end to end, against the in-process `russh::server`.
//!
//! ## What is under test
//!
//! [`emuterra_core::rotate::install`] — the `ssh-copy-id` case — and the
//! **key's scope** ([`emuterra_core::key_scope`]): the hosts directly in one
//! sidebar folder share one key, a folder is named by its **full path**, a
//! folder may choose its key, and a run's explicit choice wins over all of it.
//!
//! ## The fixture
//!
//! One in-process server **per host**, each in its **shell mode** (`/bin/sh`
//! under a `HOME` of the fixture's own, the accepted keys read from that
//! `HOME`'s `~/.ssh/authorized_keys` on every attempt) and each accepting one
//! password, [`MARKER`]. The password comes from a `MemoryStore` — never the
//! OS keyring — through the product's own `KeyringPasswordSource`.
//!
//! ## Windows
//!
//! The whole file is skipped there: the **server-side shell** is what is
//! under test, and Windows has no `/bin/sh`.
//!
//! ## No real server
//!
//! Every address is `127.0.0.1` and every port one the test opened itself.

#![cfg(unix)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emuterra_core::host_key::{KnownHostsVerifier, NoDecider};
use emuterra_core::key_scope::{
    effective_key, folder_status, KeyChoice, KeyScope, KeyTarget, MemberState, Operation,
};
use emuterra_core::known_hosts::KnownHosts;
use emuterra_core::password::{
    KeyringPasswordSource, PasswordAnswer, PasswordAsker, PasswordPolicy, PasswordQuestion,
    SessionCache,
};
use emuterra_core::rotate::{
    install, rotate, BookmarkTarget, KeyOrigin, RotationContext, RotationError, RotationErrorKind,
    RotationPlan, RotationReport, ServerState, Step, StepResult, INSTALL_SKIPS_REMOVAL,
};
use emuterra_core::WindowSize;
use emuterra_secrets::{MemoryStore, Secret, SecretKey, SecretStore};
use emuterra_session::bookmarks::{Bookmark, BookmarkStore, FolderKey};
use emuterra_sshcore::keygen::KeyType;
use emuterra_sshcore::test_support::{ed25519_key, spawn, ServerOptions, TestServerHandle};
use emuterra_sshcore::{HostKeyEntry, HostKeyVerifier};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The password every fixture server accepts — and the marker that must
/// never reach a log, a report or a projection.
const MARKER: &str = "MARKER-SECRET-123";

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
            "emuterra-install-{tag}-{}-{:?}",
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

/// An ephemeral port, bound and handed to the server at once.
fn listener(runtime: &Runtime) -> (TcpListener, u16) {
    runtime.block_on(async {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("a listener on the loopback");
        let port = listener.local_addr().expect("the address").port();
        (listener, port)
    })
}

/// One host: its server, its `HOME` and its port.
struct Host {
    alias: String,
    home: PathBuf,
    server: TestServerHandle,
}

impl Host {
    /// The server's `authorized_keys`, as it is on disk.
    fn authorized_keys(&self) -> String {
        std::fs::read_to_string(self.home.join(".ssh").join("authorized_keys")).unwrap_or_default()
    }
}

/// Hosts, a config naming them all, a `known_hosts` that knows them all, a
/// key directory and a bookmark store.
struct Fixture {
    dir: TempDir,
    runtime: Runtime,
    config: PathBuf,
    known_hosts: PathBuf,
    key_dir: PathBuf,
    store: Arc<MemoryStore>,
    hosts: Vec<Host>,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let dir = TempDir::new(tag);
        let key_dir = dir.path("client-ssh");
        std::fs::create_dir_all(&key_dir).expect("the key directory");
        Self {
            // The config lives **in** the key directory, as `~/.ssh/config` lives
            // in `~/.ssh`: the product writes new keys beside the config.
            config: key_dir.join("config"),
            known_hosts: dir.path("known_hosts"),
            key_dir,
            dir,
            runtime: Runtime::new().expect("a runtime"),
            store: Arc::new(MemoryStore::new()),
            hosts: Vec::new(),
        }
    }

    /// Adds a host whose server accepts the password, reads the accepted keys
    /// from its file (`live`) or keeps the list it started with, and has a
    /// bookmark in `folder`.
    fn host(&mut self, alias: &str, folder: Option<&str>, live: bool) -> &mut Self {
        let home = self.dir.path(&format!("home-{alias}"));
        std::fs::create_dir_all(home.join(".ssh")).expect("the server's .ssh");
        std::fs::write(home.join(".ssh").join("authorized_keys"), "")
            .expect("an empty authorized_keys");
        let host_key = ed25519_key();
        let (listener, port) = listener(&self.runtime);
        let server = self.runtime.block_on(spawn(
            ServerOptions {
                host_key: host_key.clone(),
                password: Some(MARKER.to_string()),
                shell_home: Some(home.clone()),
                authorized_keys_live: live,
                ..Default::default()
            },
            listener,
        ));

        let mut known = KnownHosts::load(std::slice::from_ref(&self.known_hosts)).expect("store");
        known
            .append(
                &self.known_hosts,
                "127.0.0.1",
                port,
                &HostKeyEntry::new(host_key.public_key().clone()),
                false,
            )
            .expect("the host key is written");

        let mut config = std::fs::read_to_string(&self.config).unwrap_or_default();
        let _ = write!(
            config,
            "Host {alias}\n    HostName 127.0.0.1\n    Port {port}\n    User {USER}\n    \
             UserKnownHostsFile {}\n    StrictHostKeyChecking ask\n",
            self.known_hosts.display()
        );
        std::fs::write(&self.config, config).expect("the config is written");

        self.store
            .set(
                &SecretKey::ssh("127.0.0.1", port, USER),
                &Secret::new(MARKER),
            )
            .expect("the password is stored");

        self.bookmarks()
            .upsert(Bookmark {
                name: alias.to_string(),
                alias: Some(alias.to_string()),
                group: folder.map(str::to_string),
                ..Default::default()
            })
            .expect("the bookmark is written");

        self.hosts.push(Host {
            alias: alias.to_string(),
            home,
            server,
        });
        self
    }

    fn get(&self, alias: &str) -> &Host {
        self.hosts
            .iter()
            .find(|h| h.alias == alias)
            .expect("a host of the fixture")
    }

    fn bookmarks(&self) -> BookmarkStore {
        BookmarkStore::with_settings(
            self.dir.path("bookmarks.toml"),
            self.dir.path("settings.toml"),
        )
    }

    /// The bookmark's own `IdentityFile` override.
    fn bookmark_identity(&self, alias: &str) -> Option<String> {
        self.bookmarks()
            .load()
            .expect("the bookmarks")
            .into_iter()
            .find(|b| b.name == alias)
            .and_then(|b| b.identity_file)
    }

    /// Whether a connect with `identity` **only** succeeds — no password.
    fn key_works(&self, alias: &str, identity: &Path) -> bool {
        let mut resolved = emuterra_core::resolve_alias(alias, &self.config);
        resolved.identity_files = vec![identity.to_string_lossy().into_owned()];
        resolved.identities_only = true;
        resolved.auth = emuterra_sshconf::AuthPolicy::KeyOnly;
        connects(&resolved, Box::new(emuterra_sshcore::NoPassword))
    }

    /// Whether a connect with the **password** only succeeds — no key.
    fn password_works(&self, alias: &str) -> bool {
        let mut resolved = emuterra_core::resolve_alias(alias, &self.config);
        resolved.identity_files = Vec::new();
        resolved.identities_only = true;
        resolved.auth = emuterra_sshconf::AuthPolicy::PasswordOnly;
        let (source, _) = self.password_source(Arc::new(Silent::default()));
        connects(&resolved, Box::new(source))
    }

    /// The product's password source over the test's `MemoryStore`.
    fn password_source(
        &self,
        asker: Arc<dyn PasswordAsker>,
    ) -> (
        KeyringPasswordSource,
        emuterra_core::password::PasswordOutcome,
    ) {
        KeyringPasswordSource::new(
            Arc::clone(&self.store) as Arc<dyn SecretStore>,
            PasswordPolicy::Ask,
            Arc::new(SessionCache::new(Duration::from_secs(0))),
            asker,
            Arc::new(|| false),
        )
    }

    /// The key a run would use for `alias`, by the product's own precedence.
    fn target(&self, alias: &str, explicit: Option<KeyChoice>, scope: KeyScope) -> KeyTarget {
        let bookmark = self
            .bookmarks()
            .load()
            .expect("the bookmarks")
            .into_iter()
            .find(|b| b.name == alias)
            .expect("the bookmark");
        let folder = emuterra_core::key_scope::folder_of(&bookmark);
        let chosen = folder
            .as_deref()
            .and_then(|f| self.bookmarks().folder_key(f).expect("the folders"));
        effective_key(explicit.as_ref(), folder.as_deref(), chosen.as_ref(), scope)
    }

    /// Runs an install or a rotation of `alias` with `key`.
    fn run(&self, alias: &str, key: KeyTarget, rotation: bool) -> Outcome {
        let resolved = emuterra_core::resolve_alias(alias, &self.config);
        let seen: Arc<Mutex<Vec<(Step, StepResult)>>> = Arc::default();
        let recorder = Arc::clone(&seen);
        let verifier = |resolved: &emuterra_sshconf::ResolvedHost| -> Arc<dyn HostKeyVerifier> {
            Arc::new(KnownHostsVerifier::new(resolved, true, Arc::new(NoDecider)))
        };
        let asker = Arc::new(Silent::default());
        let (source, _outcome) = self.password_source(asker.clone());
        let old_identity = self
            .bookmark_identity(alias)
            .map(|f| emuterra_core::connect::expand_identity(&f));
        let context = RotationContext {
            legacy_algorithms: false,
            resolved: &resolved,
            passwords: Box::new(source),
            passphrases: None,
            verifier: &verifier,
            key_dir: self.key_dir.clone(),
            old_identity,
            target: Some(Box::new(BookmarkTarget::new(
                self.bookmarks(),
                alias,
                &self.config,
            ))),
        };
        let plan = RotationPlan {
            key_type: KeyType::Ed25519,
            passphrase: None,
            remove_old: true,
            key,
        };
        let observer = move |step, result| {
            recorder.lock().expect("the steps").push((step, result));
        };
        let result = if rotation {
            rotate(alias, &plan, context, &observer)
        } else {
            install(alias, &plan, context, &observer)
        };
        let steps = seen.lock().expect("the steps").clone();
        Outcome {
            result,
            steps,
            asked: asker.asked(),
        }
    }
}

/// Whether a connect succeeds.
fn connects(
    resolved: &emuterra_sshconf::ResolvedHost,
    passwords: Box<dyn emuterra_sshcore::PasswordSource>,
) -> bool {
    let verifier: Arc<dyn HostKeyVerifier> =
        Arc::new(KnownHostsVerifier::new(resolved, true, Arc::new(NoDecider)));
    emuterra_core::connect(
        resolved,
        WindowSize::default(),
        passwords,
        verifier,
        None,
        emuterra_core::connect::ConnectOptions::default(),
    )
    .is_ok()
}

/// What a run did.
struct Outcome {
    result: Result<RotationReport, RotationError>,
    steps: Vec<(Step, StepResult)>,
    /// How many times the person was asked for a password.
    asked: usize,
}

impl Outcome {
    fn report(self) -> RotationReport {
        match self.result {
            Ok(report) => report,
            Err(e) => panic!("the run finishes: {e}"),
        }
    }

    fn detail(&self, step: Step) -> String {
        self.steps
            .iter()
            .find(|(s, _)| *s == step)
            .map(|(_, r)| match r {
                StepResult::Done { detail } | StepResult::Failed { detail } => detail.to_string(),
                StepResult::Skipped { reason } => reason.to_string(),
            })
            .unwrap_or_default()
    }
}

/// An asker that answers nothing and counts the questions: the password is in
/// the store, so a question means the store was not asked first.
#[derive(Default)]
struct Silent(Mutex<usize>);

impl Silent {
    fn asked(&self) -> usize {
        *self.0.lock().expect("the count")
    }
}

impl PasswordAsker for Silent {
    fn ask(&self, _question: &PasswordQuestion) -> PasswordAnswer {
        *self.0.lock().expect("the count") += 1;
        PasswordAnswer::Cancelled
    }
}

// ---------------------------------------------------------------------------
// Install
// ---------------------------------------------------------------------------

/// The `ssh-copy-id` case: a password-only host ends with the new key working
/// **and** the password still working, and the five rows are there.
#[test]
fn a_password_only_host_ends_with_the_new_key_and_the_password_both_working() {
    let mut fixture = Fixture::new("password-host");
    fixture.host("web-1", None, true);

    let outcome = fixture.run("web-1", KeyTarget::Own, false);
    assert_eq!(
        outcome.asked, 0,
        "the store was asked first, not the person"
    );
    let steps: Vec<Step> = outcome.steps.iter().map(|(s, _)| *s).collect();
    assert_eq!(
        steps,
        vec![
            Step::Generate,
            Step::Append,
            Step::Verify,
            Step::RemoveOld,
            Step::PointAt
        ],
        "five rows, as a rotation has"
    );
    assert!(
        outcome
            .detail(Step::RemoveOld)
            .contains(INSTALL_SKIPS_REMOVAL),
        "step 4 is skipped and says why: {}",
        outcome.detail(Step::RemoveOld)
    );
    let report = outcome.report();
    assert_eq!(report.server_state, ServerState::NewKeyBesidePassword);
    assert!(
        fixture.key_works("web-1", &report.new_identity),
        "the new key works"
    );
    assert!(
        fixture.password_works("web-1"),
        "and the password still works"
    );
    assert_eq!(
        fixture.bookmark_identity("web-1").as_deref(),
        Some(report.new_identity.to_string_lossy().as_ref()),
        "the bookmark points at the new key"
    );
}

/// **The mutation's target.** Step 3 fails (the server never reads the file
/// again) and the bookmark is **unchanged** — a verification that could fall
/// back to the password would pass here, and this test is what says it must
/// not.
#[test]
fn a_failed_verification_leaves_the_bookmark_unchanged() {
    let mut fixture = Fixture::new("verify-fails");
    fixture.host("web-1", None, false);
    let bookmarks_before = std::fs::read(fixture.dir.path("bookmarks.toml")).expect("bookmarks");

    let outcome = fixture.run("web-1", KeyTarget::Own, false);
    let error = outcome.result.expect_err("the new key is refused");
    assert_eq!(error.step, Step::Verify, "it stopped at the verification");
    assert_eq!(error.kind, RotationErrorKind::Authentication);
    assert_eq!(
        std::fs::read(fixture.dir.path("bookmarks.toml")).expect("bookmarks"),
        bookmarks_before,
        "the bookmarks file is byte for byte what it was"
    );
    assert!(fixture.password_works("web-1"), "the password still works");
}

/// A second install with the folder's key is a **repeat**: nothing is
/// duplicated and everything still works.
#[test]
fn a_second_install_is_idempotent() {
    let mut fixture = Fixture::new("twice");
    fixture.host("web-1", Some("WEB"), true);
    let target = fixture.target("web-1", None, KeyScope::Group);

    let first = fixture.run("web-1", target.clone(), false).report();
    let second = fixture.run("web-1", target, false).report();
    assert_eq!(first.new_identity, second.new_identity, "the same key");
    assert_eq!(second.key_origin, KeyOrigin::Reused);
    let file = fixture.get("web-1").authorized_keys();
    assert_eq!(
        file.lines().filter(|l| !l.trim().is_empty()).count(),
        1,
        "one line, not two: {file}"
    );
    assert!(fixture.key_works("web-1", &second.new_identity));
}

/// An install on a host that **has** a key is refused, and the sentence
/// points at the rotation.
#[test]
fn an_install_on_a_host_with_a_key_is_refused_pointing_at_rotate() {
    let mut fixture = Fixture::new("has-key");
    fixture.host("web-1", None, true);
    let first = fixture.run("web-1", KeyTarget::Own, false).report();
    assert!(first.new_identity.exists());

    let connections = fixture.get("web-1").server.connections();
    let outcome = fixture.run("web-1", KeyTarget::Own, false);
    let error = outcome.result.expect_err("the second install is refused");
    assert_eq!(error.kind, RotationErrorKind::Refused);
    assert!(
        error.detail.to_string().contains("rotate"),
        "the sentence points at the rotation: {}",
        error.detail
    );
    assert_eq!(
        fixture.get("web-1").server.connections(),
        connections,
        "the refusal connects to nothing"
    );
}

/// A rotation of a host with **no** key is refused, pointing at the install.
#[test]
fn a_rotation_of_a_host_without_a_key_points_at_install() {
    let mut fixture = Fixture::new("no-key");
    fixture.host("web-1", None, true);
    let error = fixture
        .run("web-1", KeyTarget::Own, true)
        .result
        .expect_err("there is nothing to rotate");
    assert_eq!(error.kind, RotationErrorKind::Refused);
    assert!(
        error.detail.to_string().contains("install"),
        "{}",
        error.detail
    );
}

// ---------------------------------------------------------------------------
// One key per folder
// ---------------------------------------------------------------------------

/// Two hosts of one folder get the **same** key file, and the second run says
/// *reused*.
#[test]
fn two_hosts_of_one_folder_share_one_key_and_the_second_says_reused() {
    let mut fixture = Fixture::new("shared");
    fixture.host("web-1", Some("WEB"), true);
    fixture.host("web-2", Some("WEB"), true);

    let target = fixture.target("web-1", None, KeyScope::Group);
    assert_eq!(target, KeyTarget::Folder("WEB".to_string()));
    let first = fixture.run("web-1", target, false);
    assert!(first.detail(Step::Generate).contains("generated"));
    let first = first.report();

    let second = fixture.run(
        "web-2",
        fixture.target("web-2", None, KeyScope::Group),
        false,
    );
    assert!(
        second.detail(Step::Generate).contains("reused"),
        "{}",
        second.detail(Step::Generate)
    );
    let second = second.report();
    assert_eq!(first.new_identity, second.new_identity, "one key file");
    assert_eq!(second.key_origin, KeyOrigin::Reused);
    assert!(
        first
            .new_identity
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .starts_with("group-web_"),
        "the folder's key is named after the folder: {}",
        first.new_identity.display()
    );
    assert!(fixture.key_works("web-2", &second.new_identity));
}

/// `--key host` gives a host its **own** key inside a folder.
#[test]
fn key_host_gives_a_host_its_own_key_inside_a_folder() {
    let mut fixture = Fixture::new("own");
    fixture.host("web-1", Some("WEB"), true);
    fixture.host("web-2", Some("WEB"), true);
    let shared = fixture
        .run(
            "web-1",
            fixture.target("web-1", None, KeyScope::Group),
            false,
        )
        .report();
    let own = fixture
        .run(
            "web-2",
            fixture.target("web-2", Some(KeyChoice::Host), KeyScope::Group),
            false,
        )
        .report();
    assert_ne!(shared.new_identity, own.new_identity);
    assert!(own
        .new_identity
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .starts_with("web-2_"));
}

/// `--key <path>` uses that file — no key is generated.
#[test]
fn key_path_uses_that_file() {
    let mut fixture = Fixture::new("path");
    fixture.host("web-1", Some("WEB"), true);
    let chosen = fixture.key_dir.join("chosen_ed25519");
    emuterra_sshcore::test_support::write_private_key(&chosen, &ed25519_key()).expect("a key");

    let report = fixture
        .run(
            "web-1",
            fixture.target(
                "web-1",
                Some(KeyChoice::File(chosen.clone())),
                KeyScope::Group,
            ),
            false,
        )
        .report();
    assert_eq!(report.new_identity, chosen);
    assert_eq!(report.key_origin, KeyOrigin::Chosen);
    assert!(fixture.key_works("web-1", &chosen));
}

/// A shared key is **not** retired while a bookmark still points at it, and
/// it is retired when the last host has moved off it.
#[test]
fn a_shared_key_is_not_retired_while_a_bookmark_still_points_at_it() {
    let mut fixture = Fixture::new("retire");
    fixture.host("web-1", Some("WEB"), true);
    fixture.host("web-2", Some("WEB"), true);
    let old = fixture
        .run(
            "web-1",
            fixture.target("web-1", None, KeyScope::Group),
            false,
        )
        .report()
        .new_identity;
    fixture
        .run(
            "web-2",
            fixture.target("web-2", None, KeyScope::Group),
            false,
        )
        .report();

    // web-1 rotates the shared key: a new folder key, the old one kept.
    let first = fixture
        .run(
            "web-1",
            fixture.target("web-1", None, KeyScope::Group),
            true,
        )
        .report();
    assert_ne!(first.new_identity, old, "a new folder key");
    assert_eq!(first.key_origin, KeyOrigin::Generated);
    assert!(
        first.retired_identity.is_none(),
        "web-2 still uses the old key"
    );
    assert_eq!(first.old_key_still_used_by, vec!["web-2".to_string()]);
    assert!(old.exists(), "the old key is where it was");
    assert!(
        fixture.key_works("web-2", &old),
        "and still works for web-2"
    );

    // web-2 follows: the new folder key is **reused**, and the old one retired.
    let second = fixture
        .run(
            "web-2",
            fixture.target("web-2", None, KeyScope::Group),
            true,
        )
        .report();
    assert_eq!(second.new_identity, first.new_identity);
    assert_eq!(second.key_origin, KeyOrigin::Reused);
    assert!(second.old_key_still_used_by.is_empty());
    assert!(
        second.retired_identity.is_some(),
        "nobody uses the old key now"
    );
    assert!(!old.exists());
}

/// **Direct members only**: `B`'s key is not `B/C`'s.
#[test]
fn a_subfolders_hosts_do_not_use_the_parents_key() {
    let mut fixture = Fixture::new("nested");
    fixture.host("app-1", Some("B"), true);
    fixture.host("app-2", Some("B/C"), true);
    let parent = fixture
        .run(
            "app-1",
            fixture.target("app-1", None, KeyScope::Group),
            false,
        )
        .report();
    let child = fixture
        .run(
            "app-2",
            fixture.target("app-2", None, KeyScope::Group),
            false,
        )
        .report();
    assert_ne!(parent.new_identity, child.new_identity);
    assert_eq!(child.key_origin, KeyOrigin::Generated);
    assert!(!fixture.key_works("app-2", &parent.new_identity));

    let status = folder_status(
        "B",
        &fixture.config,
        &fixture.bookmarks(),
        KeyScope::Group,
        KeyType::Ed25519,
    )
    .expect("the folder");
    let members: Vec<&str> = status.members.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(members, vec!["app-1"], "the sub-folder's host is not B's");
}

/// Two sub-folders with **one name** under two parents are two folders.
#[test]
fn two_subfolders_with_one_name_under_two_parents_are_two_folders() {
    let mut fixture = Fixture::new("same-name");
    fixture.host("db-1", Some("A/C"), true);
    fixture.host("db-2", Some("B/C"), true);
    let a = fixture
        .run("db-1", fixture.target("db-1", None, KeyScope::Group), false)
        .report();
    let b = fixture
        .run("db-2", fixture.target("db-2", None, KeyScope::Group), false)
        .report();
    assert_ne!(a.new_identity, b.new_identity, "two folders, two keys");
    assert_eq!(b.key_origin, KeyOrigin::Generated);
}

/// The folder's **chosen** key wins over the generated one, `--key` wins over
/// the folder's choice, and `--clear` returns to the generated default.
#[test]
fn the_folder_choice_wins_over_the_scope_and_the_run_wins_over_the_folder() {
    let mut fixture = Fixture::new("choice");
    fixture.host("web-1", Some("WEB"), true);
    let chosen = fixture.key_dir.join("folder_choice");
    emuterra_sshcore::test_support::write_private_key(&chosen, &ed25519_key()).expect("a key");
    let store = fixture.bookmarks();

    store
        .set_folder_key("WEB", Some(FolderKey::File(chosen.display().to_string())))
        .expect("the choice is recorded");
    assert_eq!(
        fixture.target("web-1", None, KeyScope::Group),
        KeyTarget::File(chosen.clone()),
        "the folder's chosen key wins over the generated one"
    );
    assert_eq!(
        fixture.target("web-1", Some(KeyChoice::Host), KeyScope::Group),
        KeyTarget::Own,
        "--key wins over the folder's choice"
    );
    store
        .set_folder_key("WEB", Some(FolderKey::Generate))
        .expect("generate");
    assert_eq!(
        fixture.target("web-1", None, KeyScope::Host),
        KeyTarget::Folder("WEB".to_string()),
        "a folder that chose 'generate' shares a key even under ssh.key_scope = host"
    );
    store.set_folder_key("WEB", None).expect("cleared");
    assert_eq!(
        fixture.target("web-1", None, KeyScope::Group),
        KeyTarget::Folder("WEB".to_string()),
        "--clear returns to the generated default"
    );
    assert!(
        store.folders().expect("folders").is_empty(),
        "nothing left in the file"
    );

    // And the chosen key really is the one installed.
    store
        .set_folder_key("WEB", Some(FolderKey::File(chosen.display().to_string())))
        .expect("the choice again");
    let report = fixture
        .run(
            "web-1",
            fixture.target("web-1", None, KeyScope::Group),
            false,
        )
        .report();
    assert_eq!(report.new_identity, chosen);
}

/// The folder's facts: who is on the folder's key, recomputed from the files.
#[test]
fn the_folder_status_is_read_from_the_facts() {
    let mut fixture = Fixture::new("status");
    fixture.host("web-1", Some("WEB"), true);
    fixture.host("web-2", Some("WEB"), true);
    let read = || {
        folder_status(
            "WEB",
            &fixture.config,
            &fixture.bookmarks(),
            KeyScope::Group,
            KeyType::Ed25519,
        )
        .expect("the folder")
    };
    let before = read();
    assert!(before.key.is_none(), "no folder key yet");
    assert!(before
        .members
        .iter()
        .all(|m| m.state == MemberState::NotDone && m.operation == Operation::Install));

    fixture
        .run(
            "web-1",
            fixture.target("web-1", None, KeyScope::Group),
            false,
        )
        .report();
    let after = read();
    let states: Vec<(&str, MemberState)> = after
        .members
        .iter()
        .map(|m| (m.name.as_str(), m.state))
        .collect();
    assert_eq!(
        states,
        vec![
            ("web-1", MemberState::Done),
            ("web-2", MemberState::NotDone)
        ]
    );
    assert_eq!(after, read(), "the same facts give the same rows");
}

// ---------------------------------------------------------------------------
// The password never leaks
// ---------------------------------------------------------------------------

/// A subscriber that formats every field into a buffer — the same
/// `record_debug` the production formatter goes through.
struct Collector(Arc<Mutex<String>>);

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
        let mut out = self.0.lock().expect("the buffer");
        let _ = write!(out, "{} ", event.metadata().level());
        event.record(
            &mut |field: &tracing::field::Field, value: &dyn std::fmt::Debug| {
                let _ = write!(out, "{}={:?} ", field.name(), value);
            },
        );
        out.push('\n');
    }
    fn enter(&self, _span: &tracing::Id) {}
    fn exit(&self, _span: &tracing::Id) {}
}

/// A store whose `get` fails — so the password comes from the **person**
/// (the asker types [`MARKER`]) and the source writes a warning: the positive
/// control that the log was really caught.
struct Unreadable;

impl SecretStore for Unreadable {
    fn get(&self, _key: &SecretKey) -> Result<Option<Secret>, emuterra_secrets::SecretError> {
        Err(emuterra_secrets::SecretError::Backend(
            "the test's store cannot be read".to_string(),
        ))
    }
    fn set(&self, _key: &SecretKey, _secret: &Secret) -> Result<(), emuterra_secrets::SecretError> {
        Ok(())
    }
    fn delete(&self, _key: &SecretKey) -> Result<(), emuterra_secrets::SecretError> {
        Ok(())
    }
    fn list(&self) -> Result<Vec<SecretKey>, emuterra_secrets::SecretError> {
        Ok(Vec::new())
    }
    fn service(&self) -> &str {
        ""
    }
    fn display_name(&self) -> &str {
        "the test's unreadable store"
    }
}

/// The person types the marker.
struct Types;

impl PasswordAsker for Types {
    fn ask(&self, _question: &PasswordQuestion) -> PasswordAnswer {
        PasswordAnswer::Given {
            password: Secret::new(MARKER),
            remember: false,
        }
    }
}

/// `MARKER-SECRET-123` is in no log, no step, no report, no error.
#[test]
fn the_password_never_reaches_the_log_or_a_projection() {
    let buffer = Arc::new(Mutex::new(String::new()));
    tracing::subscriber::set_global_default(Collector(Arc::clone(&buffer)))
        .expect("the only test in this binary that sets the global subscriber");
    tracing::callsite::rebuild_interest_cache();

    let mut fixture = Fixture::new("marker");
    fixture.host("web-1", None, true);
    let resolved = emuterra_core::resolve_alias("web-1", &fixture.config);
    let verifier = |resolved: &emuterra_sshconf::ResolvedHost| -> Arc<dyn HostKeyVerifier> {
        Arc::new(KnownHostsVerifier::new(resolved, true, Arc::new(NoDecider)))
    };
    let (source, _) = KeyringPasswordSource::new(
        Arc::new(Unreadable),
        PasswordPolicy::Ask,
        Arc::new(SessionCache::new(Duration::from_secs(0))),
        Arc::new(Types),
        Arc::new(|| false),
    );
    let steps: Arc<Mutex<String>> = Arc::default();
    let sink = Arc::clone(&steps);
    let report = install(
        "web-1",
        &RotationPlan {
            key_type: KeyType::Ed25519,
            passphrase: None,
            remove_old: true,
            key: KeyTarget::Own,
        },
        RotationContext {
            legacy_algorithms: false,
            resolved: &resolved,
            passwords: Box::new(source),
            passphrases: None,
            verifier: &verifier,
            key_dir: fixture.key_dir.clone(),
            old_identity: None,
            target: Some(Box::new(BookmarkTarget::new(
                fixture.bookmarks(),
                "web-1",
                &fixture.config,
            ))),
        },
        &move |step, result| {
            let _ = writeln!(sink.lock().expect("steps"), "{step:?} {result:?}");
        },
    )
    .expect("the install finishes with the typed password");

    let log = buffer.lock().expect("the buffer").clone();
    for (what, text) in [
        ("the log", log.clone()),
        ("the steps", steps.lock().expect("steps").clone()),
        ("the report", format!("{report:?}")),
        (
            "the bookmarks",
            std::fs::read_to_string(fixture.dir.path("bookmarks.toml")).unwrap_or_default(),
        ),
        ("authorized_keys", fixture.get("web-1").authorized_keys()),
    ] {
        assert!(
            !text.contains(MARKER),
            "{what} carries the password:\n{text}"
        );
    }
    assert!(
        log.contains("could not be read"),
        "the positive control: the store's warning was caught, so the log was really read:\n{log}"
    );
    // A failure's text too.
    let error = fixture
        .run("web-1", KeyTarget::Own, false)
        .result
        .expect_err("refused: the host has a key now");
    assert!(!error.to_string().contains(MARKER));
}
