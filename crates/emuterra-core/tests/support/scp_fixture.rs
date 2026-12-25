//! Shared fixture of the SCP transfer tests: the in-process SSH server in its
//! streaming shell mode and a connected session.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use emuterra_core::host_key::{
    ChangedDecision, ChangedRequest, HostKeyDecider, KnownHostsVerifier, UnknownDecision,
    UnknownRequest,
};
use emuterra_core::known_hosts::KnownHosts;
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

pub struct Fixture {
    pub root: PathBuf,
    pub channels: SessionChannels,
    pub home: PathBuf,
    // Kept alive: the session, the server and its runtime.
    _session: SyncSession,
    _server: emuterra_sshcore::test_support::TestServerHandle,
    pub runtime: Runtime,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.root.parent().unwrap());
    }
}

pub fn fixture(tag: &str) -> Fixture {
    let base =
        std::env::temp_dir().join(format!("emuterra-scptransfer-{tag}-{}", std::process::id()));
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
            shell_home: Some(home.clone()),
            shell_streaming: true,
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
    let channels = SessionChannels::of(&session);
    Fixture {
        root,
        channels,
        home,
        _session: session,
        _server: server,
        runtime,
    }
}
