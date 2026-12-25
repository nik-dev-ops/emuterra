//! `ScpFiles` against the in-process SSH server in its shell mode: exec
//! commands run with `/bin/sh` on real files in a temp sandbox.

#![cfg(unix)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use emuterra_core::host_key::{
    ChangedDecision, ChangedRequest, HostKeyDecider, KnownHostsVerifier, UnknownDecision,
    UnknownRequest,
};
use emuterra_core::known_hosts::KnownHosts;
use emuterra_core::scp::ScpFiles;
use emuterra_core::sftp::{CopyWay, DirectoryLister, RemoteEntryKind, RemoteFiles, SftpFault};
use emuterra_sshcore::sync_session::{SessionChannels, SyncSession};
use emuterra_sshcore::test_support::{ed25519_key, public_key_line, spawn, ServerOptions};
use emuterra_sshcore::{HostKeyEntry, HostKeyVerifier};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

struct NeverAsked;

impl HostKeyDecider for NeverAsked {
    fn unknown(&self, _r: &UnknownRequest) -> UnknownDecision {
        UnknownDecision::Cancel
    }
    fn changed(&self, _r: &ChangedRequest) -> ChangedDecision {
        ChangedDecision::Cancel
    }
}

struct Fixture {
    root: PathBuf,
    files: ScpFiles,
    // Kept alive: the session, the server and its runtime.
    _session: SyncSession,
    _server: emuterra_sshcore::test_support::TestServerHandle,
    _runtime: Runtime,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.root.parent().unwrap());
    }
}

fn fixture(tag: &str) -> Fixture {
    let base = std::env::temp_dir().join(format!("emuterra-scpfiles-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let home = base.join("home");
    let root = base.join("sandbox");
    std::fs::create_dir_all(home.join(".ssh")).unwrap();
    std::fs::create_dir_all(&root).unwrap();

    let runtime = Runtime::new().unwrap();
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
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
    let host_key = ed25519_key();
    let client_key = ed25519_key();
    let line = public_key_line(&client_key).unwrap();
    std::fs::write(
        home.join(".ssh").join("authorized_keys"),
        format!("{line}\n"),
    )
    .unwrap();
    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key: host_key.clone(),
            shell_home: Some(home),
            authorized_keys_live: true,
            authorized_keys: vec![client_key.public_key().clone()],
            ..Default::default()
        },
        listener,
    ));
    let identity = base.join("id_ed25519");
    emuterra_sshcore::test_support::write_private_key(&identity, &client_key).unwrap();
    let known_hosts = base.join("known_hosts");
    let mut store = KnownHosts::load(std::slice::from_ref(&known_hosts)).unwrap();
    store
        .append(
            &known_hosts,
            "127.0.0.1",
            port,
            &HostKeyEntry::new(host_key.public_key().clone()),
            false,
        )
        .unwrap();
    let config = base.join("config");
    std::fs::write(
        &config,
        format!(
            "Host loopback\n    HostName 127.0.0.1\n    Port {port}\n    User tester\n    \
             IdentityFile {}\n    IdentitiesOnly yes\n    PreferredAuthentications publickey\n    \
             UserKnownHostsFile {}\n    StrictHostKeyChecking ask\n",
            identity.display(),
            known_hosts.display()
        ),
    )
    .unwrap();
    let resolved = emuterra_core::resolve_alias("loopback", &config);
    let verifier: Arc<dyn HostKeyVerifier> = Arc::new(KnownHostsVerifier::new(
        &resolved,
        true,
        Arc::new(NeverAsked),
    ));
    let session = emuterra_core::connect::connect_exec(
        &resolved,
        Box::new(emuterra_sshcore::NoPassword),
        verifier,
        None,
        emuterra_core::connect::ConnectOptions::default(),
    )
    .expect("connect");
    let files = ScpFiles::over(SessionChannels::of(&session));
    Fixture {
        root,
        files,
        _session: session,
        _server: server,
        _runtime: runtime,
    }
}

fn p(f: &Fixture, name: &str) -> String {
    f.root.join(name).to_string_lossy().into_owned()
}

#[test]
fn list_shows_files_dirs_links_and_hostile_names() {
    let mut f = fixture("list");
    std::fs::write(f.root.join("plain.txt"), b"hello").unwrap();
    std::fs::create_dir(f.root.join("sub")).unwrap();
    std::os::unix::fs::symlink("plain.txt", f.root.join("link")).unwrap();
    std::fs::write(f.root.join("it's  a name"), b"x").unwrap();
    let listing = f.files.list(&p(&f, "")).unwrap();
    let find = |n: &str| listing.entries.iter().find(|e| e.name == n).cloned();
    let plain = find("plain.txt").expect("plain");
    assert_eq!(plain.kind, RemoteEntryKind::File);
    assert_eq!(plain.size, 5);
    assert_eq!(plain.permissions.unwrap() & 0o170_000, 0o100_000);
    assert_eq!(find("sub").unwrap().kind, RemoteEntryKind::Directory);
    let link = find("link").unwrap();
    assert_eq!(link.kind, RemoteEntryKind::Symlink);
    assert_eq!(link.target.as_deref(), Some("plain.txt"));
    assert!(find("it's  a name").is_some());
    assert!(!listing.truncated);
}

#[test]
fn mkdir_rename_remove_chmod_stat_duplicate() {
    let mut f = fixture("ops");
    f.files.mkdir(&p(&f, "d")).unwrap();
    assert!(f.root.join("d").is_dir());
    std::fs::write(f.root.join("a"), b"data").unwrap();
    f.files.rename(&p(&f, "a"), &p(&f, "b")).unwrap();
    assert!(f.root.join("b").is_file() && !f.root.join("a").exists());
    // The rename overwrites.
    std::fs::write(f.root.join("c"), b"other").unwrap();
    f.files.rename(&p(&f, "c"), &p(&f, "b")).unwrap();
    assert_eq!(std::fs::read(f.root.join("b")).unwrap(), b"other");

    f.files.set_permissions(&p(&f, "b"), 0o100_640).unwrap();
    let st = f.files.stat(&p(&f, "b")).unwrap();
    assert_eq!(st.name, "b");
    assert_eq!(st.permissions.unwrap() & 0o7777, 0o640);
    assert_eq!(st.size, 5);

    assert_eq!(
        f.files.copy_file(&p(&f, "b"), &p(&f, "b2")).unwrap(),
        CopyWay::OnServer
    );
    assert_eq!(std::fs::read(f.root.join("b2")).unwrap(), b"other");

    f.files.remove(&p(&f, "b2"), false).unwrap();
    assert!(!f.root.join("b2").exists());
    f.files.remove(&p(&f, "d"), true).unwrap();
    assert!(!f.root.join("d").exists());
}

#[test]
fn a_refused_command_carries_stderr() {
    let mut f = fixture("refused");
    std::fs::create_dir(f.root.join("full")).unwrap();
    std::fs::write(f.root.join("full").join("x"), b"1").unwrap();
    match f.files.remove(&p(&f, "full"), true) {
        Err(SftpFault::Refused(text)) => assert!(!text.is_empty(), "stderr expected"),
        other => panic!("expected Refused, got {other:?}"),
    }
}

#[test]
fn a_hostile_name_round_trips_through_the_api() {
    let mut f = fixture("hostile");
    let name = "x'; touch pwned; echo '$(id) `id` -rf";
    let path = p(&f, name);
    f.files.mkdir(&path).unwrap();
    assert!(f.root.join(name).is_dir());
    let listing = f.files.list(&p(&f, "")).unwrap();
    assert!(listing.entries.iter().any(|e| e.name == name));
    f.files.remove(&path, true).unwrap();
    assert!(!f.root.join(name).exists());
    assert!(!f.root.join("pwned").exists());
}

#[test]
fn stat_follows_a_symlink_like_sftp() {
    let mut f = fixture("statlink");
    std::fs::write(f.root.join("real"), b"12345678").unwrap();
    std::os::unix::fs::symlink("real", f.root.join("link")).unwrap();
    let st = f.files.stat(&p(&f, "link")).unwrap();
    assert_eq!(st.kind, RemoteEntryKind::File);
    assert_eq!(st.size, 8);
    assert_eq!(st.name, "link");
}
