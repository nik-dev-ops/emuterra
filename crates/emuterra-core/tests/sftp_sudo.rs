//! **SFTP through `sudo`** against the in-process SSH test server and its
//! pretend `sudo`: the probe, the check, the password line, the refusals —
//! and the rule that the password is in no command line.

use std::path::PathBuf;
use std::sync::Arc;

use emuterra_core::host_key::{KnownHostsVerifier, NoDecider};
use emuterra_core::sftp_sudo::{open_stream, prepare, start_client, SudoError};
use emuterra_core::WindowSize;
use emuterra_secrets::Secret;
use emuterra_session::Settings;
use emuterra_sshcore::sync_session::SessionChannels;
use emuterra_sshcore::test_support::{
    ed25519_key, spawn, write_fixture, ServerOptions, SubsystemHandler, SubsystemRequest, SudoSim,
    TestServerHandle,
};
use emuterra_sshcore::NoPassword;
use emuterra_sshfs::test_server::{Faults, TestServer};
use emuterra_sshfs::RemotePath;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

const ALIAS: &str = "fixture";
const SERVER: &str = "/usr/lib/openssh/sftp-server";
const SUDO_PASSWORD: &str = "sudo-p4ss-fixture";

fn sftp_handler(root: PathBuf) -> SubsystemHandler {
    Arc::new(move |request: SubsystemRequest| {
        let root = root.clone();
        tokio::spawn(async move {
            TestServer::new(root, Faults::default())
                .serve(request.stream)
                .await;
        });
    })
}

struct World {
    runtime: Runtime,
    server: TestServerHandle,
    dir: PathBuf,
    config: PathBuf,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn world(sim: SudoSim) -> World {
    let runtime = Runtime::new().expect("a runtime");
    let dir = std::env::temp_dir().join(format!(
        "emuterra-sudo-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let root = dir.join("root");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("only-root-reads.txt"), b"x").unwrap();
    let listener = runtime.block_on(async { TcpListener::bind(("127.0.0.1", 0)).await.unwrap() });
    let port = listener.local_addr().unwrap().port();
    let host = ed25519_key();
    let client = ed25519_key();
    let files = write_fixture(&dir, port, "tester", &host, &client).unwrap();
    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key: host,
            authorized_keys: vec![client.public_key().clone()],
            subsystem: Some(sftp_handler(root)),
            sudo: Some(sim),
            ..Default::default()
        },
        listener,
    ));
    World {
        runtime,
        server,
        dir,
        config: files.session_config,
    }
}

fn channels(world: &World) -> (emuterra_sshcore::sync_session::SyncSession, SessionChannels) {
    let parsed = emuterra_sshconf::IncludeLoader::parse(&world.config).0;
    let resolved = emuterra_sshconf::resolve(&parsed, ALIAS);
    let session = emuterra_core::connect(
        &resolved,
        WindowSize::default(),
        Box::new(NoPassword),
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        None,
        emuterra_core::connect::ConnectOptions::default(),
    )
    .expect("the terminal connects");
    let channels = SessionChannels::of(&session);
    (session, channels)
}

fn sim(password: Option<&str>) -> SudoSim {
    SudoSim {
        server_path: Some(SERVER.to_string()),
        password: password.map(str::to_string),
        refuse: None,
    }
}

async fn names(client: &emuterra_core::sftp::SftpSession) -> Vec<String> {
    client
        .listdir(&RemotePath::from_text("/"))
        .await
        .expect("the listing")
        .iter()
        .map(|entry| entry.name.as_str().unwrap_or_default().to_string())
        .collect()
}

#[test]
fn nopasswd_sudo_serves_sftp_with_dash_n_and_no_secret() {
    let world = world(sim(None));
    let (_session, channels) = channels(&world);
    let prepared = prepare(&channels, &[]).expect("prepared");
    assert_eq!(prepared.server_path, SERVER);
    assert!(!prepared.needs_password);
    let stream = open_stream(&channels, &prepared, None).expect("the stream");
    let client = world
        .runtime
        .block_on(start_client(stream, &Settings::default(), &prepared))
        .expect("SFTP over sudo");
    let listed = world.runtime.block_on(names(&client));
    assert!(
        listed.iter().any(|n| n == "only-root-reads.txt"),
        "{listed:?}"
    );
    let execs = world.server.execs();
    assert!(
        execs.iter().any(|c| c == &format!("sudo -n -- {SERVER}")),
        "{execs:?}"
    );
    assert_eq!(
        world.server.authentications(),
        1,
        "no second authentication"
    );
}

#[test]
fn a_password_goes_once_on_stdin_and_is_in_no_command() {
    let world = world(sim(Some(SUDO_PASSWORD)));
    let (_session, channels) = channels(&world);
    let prepared = prepare(&channels, &[]).expect("prepared");
    assert!(prepared.needs_password, "sudo -n said a password is needed");
    let secret = Secret::new(SUDO_PASSWORD);
    let stream = open_stream(&channels, &prepared, Some(&secret)).expect("the stream");
    let client = world
        .runtime
        .block_on(start_client(stream, &Settings::default(), &prepared))
        .expect("SFTP over sudo -S");
    assert!(!world.runtime.block_on(names(&client)).is_empty());
    let execs = world.server.execs();
    assert!(
        execs
            .iter()
            .any(|c| c == &format!("sudo -S -p '' -- {SERVER}")),
        "{execs:?}"
    );
    for command in &execs {
        assert!(
            !command.contains(SUDO_PASSWORD),
            "the password is in a command: {command}"
        );
    }
    assert!(!format!("{prepared:?}").contains(SUDO_PASSWORD));
    assert!(
        !format!("{secret:?}").contains(SUDO_PASSWORD),
        "Secret is redacted"
    );
}

#[test]
fn a_wrong_password_is_said_and_the_password_is_not() {
    let world = world(sim(Some(SUDO_PASSWORD)));
    let (_session, channels) = channels(&world);
    let prepared = prepare(&channels, &[]).expect("prepared");
    let wrong = Secret::new("not-the-password");
    let stream = open_stream(&channels, &prepared, Some(&wrong)).expect("the stream opens");
    let error = match world
        .runtime
        .block_on(start_client(stream, &Settings::default(), &prepared))
    {
        Ok(_) => panic!("a wrong password must not give SFTP"),
        Err(error) => error,
    };
    assert_eq!(error, SudoError::DidNotStart(SERVER.to_string()));
    let sentence = error.reason();
    assert!(sentence.contains(SERVER) && sentence.contains("password"));
    assert!(!sentence.contains("not-the-password"));
}

#[test]
fn a_missing_password_is_declined_before_anything_is_opened() {
    let world = world(sim(Some(SUDO_PASSWORD)));
    let (_session, channels) = channels(&world);
    let prepared = prepare(&channels, &[]).expect("prepared");
    match open_stream(&channels, &prepared, None) {
        Err(SudoError::Declined) => {}
        other => panic!("{:?}", other.err()),
    }
    assert!(
        !world
            .server
            .execs()
            .iter()
            .any(|c| c.starts_with("sudo -S")),
        "nothing ran under sudo"
    );
}

#[test]
fn the_fallback_reasons_are_the_servers_own() {
    // No sftp-server anywhere.
    let world_a = world(SudoSim {
        server_path: None,
        password: None,
        refuse: None,
    });
    let (_s, channels_a) = channels(&world_a);
    match prepare(&channels_a, &["/opt/sftp-server".to_string()]) {
        Err(SudoError::NoServer(paths)) => assert_eq!(paths, vec!["/opt/sftp-server".to_string()]),
        other => panic!("{:?}", other.err()),
    }
    // sudo refuses the account.
    let world_b = world(SudoSim {
        server_path: Some(SERVER.to_string()),
        password: None,
        refuse: Some("sudo: tester is not in the sudoers file.".to_string()),
    });
    let (_s2, channels_b) = channels(&world_b);
    match prepare(&channels_b, &[]) {
        Err(SudoError::Refused(why)) => assert!(why.contains("sudoers"), "{why}"),
        other => panic!("{:?}", other.err()),
    }
}

struct FixedAsker {
    answer: Option<(&'static str, bool)>,
    asked: std::sync::atomic::AtomicUsize,
}

impl emuterra_core::sftp_sudo::SudoAsker for FixedAsker {
    fn ask(&self, _host: &str, _user: &str) -> Option<emuterra_core::sftp_sudo::SudoAnswer> {
        self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.answer.map(
            |(password, remember)| emuterra_core::sftp_sudo::SudoAnswer {
                password: Secret::new(password),
                remember,
            },
        )
    }
}

#[test]
fn a_password_is_stored_only_when_remember_is_ticked() {
    use emuterra_core::sftp_sudo::password_for;
    use emuterra_secrets::{MemoryStore, SecretKey, SecretStore};
    let key = SecretKey::sudo("192.0.2.10", 22, "tester");
    assert_ne!(
        key,
        SecretKey::ssh("192.0.2.10", 22, "tester"),
        "its own record"
    );

    let store = MemoryStore::new();
    let no = FixedAsker {
        answer: Some((SUDO_PASSWORD, false)),
        asked: Default::default(),
    };
    let got = password_for(Some(&store), &key, &no, "web-1", "tester").expect("answered");
    assert_eq!(got.expose(), SUDO_PASSWORD);
    assert!(
        store.get(&key).unwrap().is_none(),
        "not stored without Remember"
    );

    let yes = FixedAsker {
        answer: Some((SUDO_PASSWORD, true)),
        asked: Default::default(),
    };
    password_for(Some(&store), &key, &yes, "web-1", "tester").expect("answered");
    assert!(store.get(&key).unwrap().is_some(), "stored with Remember");

    // A remembered password is used without asking again.
    let silent = FixedAsker {
        answer: None,
        asked: Default::default(),
    };
    assert!(password_for(Some(&store), &key, &silent, "web-1", "tester").is_some());
    assert_eq!(silent.asked.load(std::sync::atomic::Ordering::SeqCst), 0);

    // A declined prompt, and an empty answer, give nothing.
    let other = SecretKey::sudo("192.0.2.11", 22, "tester");
    assert!(password_for(Some(&store), &other, &silent, "web-2", "tester").is_none());
    let empty = FixedAsker {
        answer: Some(("", true)),
        asked: Default::default(),
    };
    assert!(password_for(Some(&store), &other, &empty, "web-2", "tester").is_none());
    assert!(store.get(&other).unwrap().is_none());
}

#[test]
fn a_remembered_wrong_password_is_forgotten_and_the_person_is_asked_again() {
    use emuterra_core::sftp_sudo::open_lister;
    use emuterra_secrets::{MemoryStore, SecretKey, SecretStore};
    let world = world(sim(Some(SUDO_PASSWORD)));
    let (_session, channels) = channels(&world);
    let store = MemoryStore::new();
    let key = SecretKey::sudo("192.0.2.10", 22, "tester");
    store.set(&key, &Secret::new("stale-password")).unwrap();
    let asker = FixedAsker {
        answer: Some((SUDO_PASSWORD, false)),
        asked: Default::default(),
    };
    let mut lister = open_lister(
        &channels,
        &Settings::default(),
        ("192.0.2.10", 22, "tester"),
        Some(&store),
        &asker,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(
        asker.asked.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "asked once"
    );
    assert!(
        store.get(&key).unwrap().is_none(),
        "the stale password was forgotten"
    );
    let _ = &mut lister;
}

#[test]
fn a_declined_prompt_opens_nothing() {
    use emuterra_core::sftp_sudo::open_lister;
    let world = world(sim(Some(SUDO_PASSWORD)));
    let (_session, channels) = channels(&world);
    let asker = FixedAsker {
        answer: None,
        asked: Default::default(),
    };
    let result = open_lister(
        &channels,
        &Settings::default(),
        ("192.0.2.10", 22, "tester"),
        None,
        &asker,
    );
    assert!(matches!(result, Err(SudoError::Declined)));
    assert!(!world
        .server
        .execs()
        .iter()
        .any(|c| c.starts_with("sudo -S")));
}
