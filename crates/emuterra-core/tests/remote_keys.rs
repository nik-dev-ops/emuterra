//! Remote authorized keys, end to end against the in-process `russh::server`
//! in its **shell mode**: `authorized_keys` is a real file, the scripts the
//! feature runs are real scripts run by a real `/bin/sh`, and the server reads
//! the accepted keys from that file on every attempt, so a removal is visible
//! to the second connection that proves it.
//!
//! Unix only: the server-side shell is what is under test. Addresses are
//! `127.0.0.1` and the port is one the test opened itself.

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use emuterra_core::host_key::{
    ChangedDecision, ChangedRequest, HostKeyDecider, KnownHostsVerifier, UnknownDecision,
    UnknownRequest,
};
use emuterra_core::known_hosts::KnownHosts;
use emuterra_core::remote_keys::accounts::{key_locations, who_am_i, Account};
use emuterra_core::remote_keys::edit::PublicKeyLine;
use emuterra_core::remote_keys::lockout::{
    LockoutContext, Refusal as LockRefusal, SecondConnection,
};
use emuterra_core::remote_keys::remote::{apply_edit, read_account_file, EditRequest, Operation};
use emuterra_core::remote_keys::{ErrorKind, ServerFileState};
use emuterra_core::WindowSize;
use emuterra_sshcore::test_support::{ed25519_key, public_key_line, spawn, ServerOptions};
use emuterra_sshcore::{HostKeyEntry, HostKeyVerifier};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

const ALIAS: &str = "loopback";

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-remote-keys-{tag}-{}-{:?}",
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

struct NeverAsked;

impl HostKeyDecider for NeverAsked {
    fn unknown(&self, _request: &UnknownRequest) -> UnknownDecision {
        UnknownDecision::Cancel
    }

    fn changed(&self, _request: &ChangedRequest) -> ChangedDecision {
        ChangedDecision::Cancel
    }
}

struct Fixture {
    dir: TempDir,
    _runtime: Runtime,
    config: PathBuf,
    home: PathBuf,
    /// The client's first key (the one the connection uses) and its line.
    first: PathBuf,
    first_line: String,
    /// A second key of this machine, accepted by the server.
    second: PathBuf,
    second_line: String,
    _server: emuterra_sshcore::test_support::TestServerHandle,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let dir = TempDir::new(tag);
        let runtime = Runtime::new().expect("a runtime");
        let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a probe listener");
        let port = probe.local_addr().expect("the probe address").port();
        drop(probe);

        let host_key = ed25519_key();
        let key_a = ed25519_key();
        let key_b = ed25519_key();
        let first_line = public_key_line(&key_a).expect("line a");
        let second_line = public_key_line(&key_b).expect("line b");

        let home = dir.path("server-home");
        std::fs::create_dir_all(home.join(".ssh")).expect("the server's .ssh");
        std::fs::write(
            home.join(".ssh/authorized_keys"),
            format!("# kept\r\n{first_line} laptop@example\r\n{second_line} backup@example\r\n"),
        )
        .expect("authorized_keys");

        let listener = runtime.block_on(async {
            for attempt in 0..100u32 {
                match TcpListener::bind(("127.0.0.1", port)).await {
                    Ok(l) => return l,
                    Err(e) if attempt == 99 => panic!("port never free: {e}"),
                    Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
                }
            }
            unreachable!()
        });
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

        let ssh = dir.path("client-ssh");
        std::fs::create_dir_all(&ssh).expect("client ssh");
        let first = ssh.join("id_a");
        let second = ssh.join("id_b");
        emuterra_sshcore::test_support::write_private_key(&first, &key_a).expect("key a");
        emuterra_sshcore::test_support::write_private_key(&second, &key_b).expect("key b");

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
        std::fs::write(
            &config,
            format!(
                "Host {ALIAS}\n    HostName 127.0.0.1\n    Port {port}\n    User tester\n    \
                 IdentityFile {}\n    IdentitiesOnly yes\n    PreferredAuthentications publickey\n    \
                 PubkeyAuthentication yes\n    UserKnownHostsFile {}\n    StrictHostKeyChecking ask\n",
                first.to_string_lossy(),
                known_hosts.to_string_lossy()
            ),
        )
        .expect("config");
        Self {
            dir,
            _runtime: runtime,
            config,
            home,
            first,
            first_line,
            second,
            second_line,
            _server: server,
        }
    }

    fn resolved_with(&self, identity: &Path) -> emuterra_sshconf::ResolvedHost {
        let mut resolved = emuterra_core::resolve_alias(ALIAS, &self.config);
        resolved.identity_files = vec![identity.to_string_lossy().into_owned()];
        resolved.identities_only = true;
        resolved
    }

    fn verifier(resolved: &emuterra_sshconf::ResolvedHost) -> Arc<dyn HostKeyVerifier> {
        Arc::new(KnownHostsVerifier::new(
            resolved,
            true,
            Arc::new(NeverAsked),
        ))
    }

    fn session(&self, identity: &Path) -> emuterra_sshcore::sync_session::SyncSession {
        let resolved = self.resolved_with(identity);
        emuterra_core::connect::connect_exec(
            &resolved,
            Box::new(emuterra_sshcore::NoPassword),
            Self::verifier(&resolved),
            None,
            emuterra_core::connect::ConnectOptions::default(),
        )
        .expect("the connection")
    }

    fn can_connect(&self, identity: &Path) -> bool {
        let resolved = self.resolved_with(identity);
        emuterra_core::connect(
            &resolved,
            WindowSize::default(),
            Box::new(emuterra_sshcore::NoPassword),
            Self::verifier(&resolved),
            None,
            emuterra_core::connect::ConnectOptions::default(),
        )
        .is_ok()
    }

    fn file(&self) -> Vec<u8> {
        std::fs::read(self.home.join(".ssh/authorized_keys")).expect("the file")
    }
}

/// A second connection through the fixture, with the key of a given line.
struct Proof<'a> {
    fixture: &'a Fixture,
    keys: Vec<(String, PathBuf)>,
}

impl SecondConnection for Proof<'_> {
    fn verify(&mut self, fingerprint: &str) -> Result<(), String> {
        let (_, path) = self
            .keys
            .iter()
            .find(|(fp, _)| fp == fingerprint)
            .ok_or("no such local key")?;
        if self.fixture.can_connect(path) {
            Ok(())
        } else {
            Err("the key did not authenticate".to_string())
        }
    }
}

fn request<'a>(
    account: &'a Account,
    file: &'a emuterra_core::remote_keys::accounts::KeyFileSpec,
    hash: Option<&'a str>,
    operation: Operation,
    lockout: &'a LockoutContext,
) -> EditRequest<'a> {
    EditRequest {
        account,
        file,
        expected_sha256: hash,
        operation,
        lockout,
        keep_backups: 5,
        now_unix: 1_800_000_000,
    }
}

fn fingerprint(line: &str) -> String {
    PublicKeyLine::parse(line)
        .expect("a key")
        .fingerprint()
        .to_string()
}

#[test]
fn lists_the_servers_keys_over_a_real_connection() {
    let fixture = Fixture::new("list");
    let mut session = fixture.session(&fixture.first);
    let me = who_am_i(&mut session).expect("who am i");
    assert_eq!(me.home, fixture.home.to_string_lossy());
    let account = Account::from_identity(&me, 0);
    let locations = key_locations(&mut session, &account).expect("locations");
    let spec = &locations.files[0];
    assert_eq!(spec.path, format!("{}/.ssh/authorized_keys", me.home));
    let file = read_account_file(&mut session, &account, spec).expect("read");
    let fingerprints = file.parsed.fingerprints();
    assert_eq!(
        fingerprints,
        vec![
            fingerprint(&fixture.first_line),
            fingerprint(&fixture.second_line)
        ]
    );
    assert_eq!(
        file.parsed.keys().next().expect("a key").1.comment,
        "laptop@example"
    );
}

#[test]
fn removing_the_session_key_needs_the_other_key_to_prove_itself_first() {
    let fixture = Fixture::new("lockout");
    let mut session = fixture.session(&fixture.first);
    let me = who_am_i(&mut session).expect("who am i");
    let account = Account::from_identity(&me, 0);
    let spec = key_locations(&mut session, &account)
        .expect("locations")
        .files[0]
        .clone();
    let file = read_account_file(&mut session, &account, &spec).expect("read");
    let (fp_a, fp_b) = (
        fingerprint(&fixture.first_line),
        fingerprint(&fixture.second_line),
    );
    let context = LockoutContext {
        connected_as_target: true,
        possible_session_keys: vec![fp_a.clone()],
        local_keys: vec![fp_a.clone(), fp_b.clone()],
        ..Default::default()
    };
    let mut proof = Proof {
        fixture: &fixture,
        keys: vec![
            (fp_a.clone(), fixture.first.clone()),
            (fp_b.clone(), fixture.second.clone()),
        ],
    };
    let before = fixture.file();
    // Only the unrelated key remains for the second connection to try: refused
    // if it cannot authenticate. Make it fail by asking for a proof that does
    // not exist: the local key list names a key the proof cannot find.
    let mut broken = Proof {
        fixture: &fixture,
        keys: vec![],
    };
    let err = apply_edit(
        &mut session,
        &me,
        request(
            &account,
            &spec,
            file.sha256.as_deref(),
            Operation::Remove(vec![fp_a.clone()]),
            &context,
        ),
        &mut broken,
    )
    .expect_err("refused without a working second connection");
    assert!(matches!(
        err.kind,
        ErrorKind::LockOut(LockRefusal::SecondConnectionFailed(_))
    ));
    assert_eq!(fixture.file(), before);

    // With the proof, the removal goes through, the session key is gone and
    // the other key still opens the server.
    let report = apply_edit(
        &mut session,
        &me,
        request(
            &account,
            &spec,
            file.sha256.as_deref(),
            Operation::Remove(vec![fp_a.clone()]),
            &context,
        ),
        &mut proof,
    )
    .expect("allowed");
    assert_eq!(report.server_state, ServerFileState::ChangedAndVerified);
    let expected = format!("# kept\r\n{} backup@example\r\n", fixture.second_line);
    assert_eq!(fixture.file(), expected.into_bytes());
    assert!(!fixture.can_connect(&fixture.first));
    assert!(fixture.can_connect(&fixture.second));
    // The backup holds the file as it was.
    let backup = report.backup.expect("a backup");
    assert_eq!(std::fs::read(&backup).expect("backup"), before);
    let _ = &fixture.dir;
}

#[test]
fn a_concurrent_change_is_refused_and_an_add_keeps_every_other_byte() {
    let fixture = Fixture::new("changed");
    let mut session = fixture.session(&fixture.first);
    let me = who_am_i(&mut session).expect("who am i");
    let account = Account::from_identity(&me, 0);
    let spec = key_locations(&mut session, &account)
        .expect("locations")
        .files[0]
        .clone();
    let file = read_account_file(&mut session, &account, &spec).expect("read");
    let context = LockoutContext {
        connected_as_target: true,
        ..Default::default()
    };
    let new_line = public_key_line(&ed25519_key()).expect("line");
    let key = PublicKeyLine::parse(&format!("{new_line} added@example")).expect("key");
    let seen = file.sha256.clone();
    let before = fixture.file();
    let mut theirs = before.clone();
    theirs.extend_from_slice(b"# a colleague was here\r\n");
    std::fs::write(fixture.home.join(".ssh/authorized_keys"), &theirs).expect("their edit");
    let err = apply_edit(
        &mut session,
        &me,
        request(
            &account,
            &spec,
            seen.as_deref(),
            Operation::Add(key.clone()),
            &context,
        ),
        &mut emuterra_core::remote_keys::lockout::NoSecondConnection,
    )
    .expect_err("refused");
    assert_eq!(err.kind, ErrorKind::Changed);
    assert_eq!(fixture.file(), theirs);

    let fresh = read_account_file(&mut session, &account, &spec).expect("reload");
    apply_edit(
        &mut session,
        &me,
        request(
            &account,
            &spec,
            fresh.sha256.as_deref(),
            Operation::Add(key.clone()),
            &context,
        ),
        &mut emuterra_core::remote_keys::lockout::NoSecondConnection,
    )
    .expect("added");
    let mut expected = theirs;
    expected.extend_from_slice(format!("{new_line} added@example\r\n").as_bytes());
    assert_eq!(fixture.file(), expected);
}

#[test]
fn the_session_key_is_the_one_that_authenticated_not_every_identity() {
    use emuterra_core::remote_keys::host::{scan_local_keys, session_key_candidates};
    let fixture = Fixture::new("session-key");
    let session = fixture.session(&fixture.first);
    // Both keys are identities of the host; only the first logged in.
    let identities = vec![
        fixture.first.to_string_lossy().into_owned(),
        fixture.second.to_string_lossy().into_owned(),
    ];
    let keys = scan_local_keys(fixture.first.parent().expect("the key dir"), &identities);
    assert_eq!(keys.len(), 2, "both keys of this machine are found");
    assert_eq!(
        session_key_candidates(&session, &keys, &identities),
        vec![fingerprint(&fixture.first_line)],
        "exactly the key that authenticated"
    );
}
