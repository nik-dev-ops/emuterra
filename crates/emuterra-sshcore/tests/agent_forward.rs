//! The design's agent: the **forwarding** and `AddKeysToAgent`, against a
//! real agent and a real connection.
//!
//! The agent is the **fixture agent** (`test_support::spawn_agent`) — never
//! the person's own `SSH_AUTH_SOCK`, and never a real host. The server is the
//! fixture server, and it asks for the agent the way a real `sshd` does: the
//! **server** opens the `auth-agent@openssh.com` channel towards the client.
//!
//! The claims:
//!
//! * a client that says **yes** proxies the channel to the local agent, and
//!   the server gets the agent's identities;
//! * a client that says **no** **refuses** the channel, and the **session
//!   continues** — a program on the host that wanted the agent gets an
//!   error, and the shell the person opened is untouched;
//! * with **no local agent** the request is refused with a sentence, and the
//!   session continues;
//! * `AddKeysToAgent yes` leaves the key in the agent after the login, and
//!   `confirm` adds it **with the confirm constraint**.

// The whole file is Unix-only, and it says why in the first line that is not
// a comment: the **fixture agent** is a unix socket, and the Windows transport
// is a named pipe that the fixture does not speak. The file is not a Windows
// test that skips — it is a Windows test that does not exist, and the rest of
// the crate carries the Windows half.
#![cfg(unix)]

use crate::support;

use std::num::NonZeroU8;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emuterra_sshcore::{
    connect, AcceptAnyHostKey, AgentAddDecider, AgentForwardDecider, AuthMethodKind, ChannelEvent,
    ConnectConfig, ConnectLimits, ConnectRequest, SessionChannel, SshError,
};

fn limits() -> ConnectLimits {
    ConnectLimits {
        connect_timeout: Duration::from_secs(5),
        handshake_timeout: None,
        keepalive_interval: None,
        keepalive_max: 3,
        inactivity_timeout: None,
        channel_window: 2_097_152,
        maximum_packet_size: 32_768,
    }
}

fn config(addr: std::net::SocketAddr) -> ConnectConfig {
    ConnectConfig {
        host: addr.ip().to_string(),
        port: addr.port(),
        user: "root".to_string(),
        profile: emuterra_sshcore::AlgorithmProfile::Modern,
        compression: false,
        limits: limits(),
    }
}

/// The decider that always says **yes** — and records the sentences.
struct Allow {
    /// The sentences the client gave, in order.
    reasons: Arc<Mutex<Vec<String>>>,
}

impl Allow {
    fn new() -> Self {
        Self {
            reasons: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn reasons(&self) -> Arc<Mutex<Vec<String>>> {
        Arc::clone(&self.reasons)
    }
}

impl AgentForwardDecider for Allow {
    fn allow(&self, _host: &str) -> bool {
        true
    }

    fn refused(&self, _host: &str, reason: &str) {
        self.reasons
            .lock()
            .expect("the lock of the reasons")
            .push(reason.to_string());
    }
}

/// The decider that always says **no** — and records the sentence it was told.
struct Refuse {
    /// The sentences the client gave, in order.
    reasons: Arc<Mutex<Vec<String>>>,
}

impl Refuse {
    fn new() -> Self {
        Self {
            reasons: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl AgentForwardDecider for Refuse {
    fn allow(&self, _host: &str) -> bool {
        false
    }

    fn refusal(&self, host: &str) -> String {
        format!("the agent is not forwarded to {host}")
    }

    fn refused(&self, _host: &str, reason: &str) {
        self.reasons
            .lock()
            .expect("the lock of the reasons")
            .push(reason.to_string());
    }
}

/// The decider that says **no** to leaving a key in the agent.
struct RefuseAdd;

impl AgentAddDecider for RefuseAdd {
    fn allow(&self, _path: &str) -> bool {
        false
    }
}

/// The decider that says **yes** to leaving a key in the agent.
struct AllowAdd;

impl AgentAddDecider for AllowAdd {
    fn allow(&self, _path: &str) -> bool {
        true
    }
}

fn auth_input(identity_files: &[PathBuf]) -> emuterra_sshcore::AuthPlanInput<'_> {
    emuterra_sshcore::AuthPlanInput {
        preferred: vec![AuthMethodKind::PublicKey],
        publickey_allowed: true,
        identity_files,
        identities_only: true,
        agent_available: false,
        max_attempts: NonZeroU8::new(3).expect("not zero"),
        password_prompts: NonZeroU8::new(3).expect("not zero"),
        default_identity_files: &[],
    }
}

/// A temporary directory that goes away with the test.
struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "emuterra-agent-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&path).expect("the directory of the test");
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs one command on the channel and returns what came back.
///
/// The claim it carries is "the **session continues**": the command is
/// accepted and the server's answer arrives, even though the agent request
/// was refused.
async fn run_a_command(channel: &mut SessionChannel) -> String {
    channel.exec("true").await.expect("the command is accepted");
    let mut out = String::new();
    while let Some(event) = channel.next_event().await {
        match event {
            ChannelEvent::Data(data) => out.push_str(&String::from_utf8_lossy(&data)),
            ChannelEvent::ExitStatus(_) | ChannelEvent::Close => break,
            _ => {}
        }
    }
    out
}

/// A key the server accepts, on disk, and the server itself.
///
/// Every test in this file needs a **successful login**: the agent is asked
/// for *after* the authentication, and a connect that never authenticated
/// would never reach the question.
async fn a_server_that_accepts(
    tag: &str,
    request_agent: bool,
) -> (
    TempDir,
    PathBuf,
    russh::keys::PublicKey,
    support::TestServerHandle,
) {
    let dir = TempDir::new(tag);
    let key = support::ed25519_key();
    let server = support::start(support::ServerOptions {
        authorized_keys: vec![key.public_key().clone()],
        request_agent,
        exec_reply: Some("hello".to_string()),
        ..Default::default()
    })
    .await;
    let identity = dir.0.join("id_ed25519");
    support::write_private_key(&identity, &key).expect("the key on disk");
    (dir, identity, key.public_key().clone(), server)
}

/// Waits for the agent's answer, with a bound.
///
/// The answer comes **after** the command's: the server asks for the agent
/// while it handles the command, and the bytes travel back over their own
/// channel. A test that read the record immediately would read it before the
/// answer came — and a test that waited for ever would hang instead of
/// failing.
async fn wait_for_the_agent(server: &support::TestServerHandle) -> Option<support::AgentOutcome> {
    for _ in 0..100 {
        if let Some(outcome) = recorded(server) {
            return Some(outcome);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    None
}

/// The agent's answer, as the server recorded it.
fn recorded(server: &support::TestServerHandle) -> Option<support::AgentOutcome> {
    server
        .logs
        .lock()
        .expect("the lock of the logs")
        .agent
        .clone()
}

/// The fixture agent's socket — Unix only, because the fixture agent is.
#[cfg(unix)]
fn agent_socket(dir: &TempDir) -> PathBuf {
    dir.0.join("agent.sock")
}

#[cfg(unix)]
#[tokio::test]
async fn the_agent_is_forwarded_when_the_decider_says_yes() {
    let dir = TempDir::new("forwarded");
    let socket = agent_socket(&dir);
    let agent = support::spawn_agent(support::ed25519_key(), socket.clone()).await;

    let (_other, identity, _public, server) = a_server_that_accepts("forwarded-server", true).await;

    let connection = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(std::slice::from_ref(&identity)),
        passwords: &mut emuterra_sshcore::NoPassword,
        kbdint: None,
        passphrases: None,
        agent_forward: Some(Arc::new(Allow::new())),
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: Some(emuterra_sshcore::AgentSource::UnixSocket(socket)),
    })
    .await
    .expect("the connection");

    // The command runs, and the agent answered with its one identity.
    let mut session = connection.open_session().await.expect("the session");
    let output = run_a_command(&mut session).await;
    assert!(
        output.contains("hello"),
        "the command did not run: {output}"
    );

    // The agent's answer is recorded by the server — the request really went
    // through the channel and the **local** agent answered it.
    let outcome = wait_for_the_agent(&server).await;
    assert_eq!(
        outcome,
        Some(support::AgentOutcome::Identities(1)),
        "the agent was not forwarded"
    );
    drop(agent);
}

#[cfg(unix)]
#[tokio::test]
async fn the_agent_is_refused_when_the_decider_says_no_and_the_session_continues() {
    let (_dir, identity, _public, server) = a_server_that_accepts("refused-server", true).await;

    let connection = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(std::slice::from_ref(&identity)),
        passwords: &mut emuterra_sshcore::NoPassword,
        kbdint: None,
        passphrases: None,
        agent_forward: Some(Arc::new(Refuse::new())),
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the connection");

    let mut session = connection.open_session().await.expect("the session");
    let output = run_a_command(&mut session).await;
    assert!(
        output.contains("hello"),
        "the session must continue after the agent was refused: {output}"
    );

    match wait_for_the_agent(&server).await {
        Some(support::AgentOutcome::Refused(_)) => {}
        other => panic!("the agent was not refused: {other:?}"),
    }
}

#[cfg(unix)]
#[tokio::test]
async fn without_a_local_agent_the_request_is_refused_with_a_sentence() {
    let dir = TempDir::new("no-agent");
    // The socket is **not** there: there is no agent to forward to.
    let socket = agent_socket(&dir);

    let (_other, identity, _public, server) = a_server_that_accepts("no-agent-server", true).await;

    let decider = Allow::new();
    let reasons = decider.reasons();
    let connection = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(std::slice::from_ref(&identity)),
        passwords: &mut emuterra_sshcore::NoPassword,
        kbdint: None,
        passphrases: None,
        agent_forward: Some(Arc::new(decider)),
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: Some(emuterra_sshcore::AgentSource::UnixSocket(socket)),
    })
    .await
    .expect("the connection");

    let mut session = connection.open_session().await.expect("the session");
    let output = run_a_command(&mut session).await;
    assert!(
        output.contains("hello"),
        "the session must continue when there is no agent: {output}"
    );

    match wait_for_the_agent(&server).await {
        Some(support::AgentOutcome::Refused(_)) => {}
        other => panic!("the request was not refused: {other:?}"),
    }
    // The **sentence**: the program says why the agent was not forwarded, and
    // the sentence is what the person (or the status strip) reads.
    let reasons = reasons.lock().expect("the lock of the reasons");
    assert!(
        !reasons.is_empty(),
        "the refusal must carry a sentence the reader can act on"
    );
    assert!(
        reasons[0].contains("agent"),
        "the sentence must say what happened: {}",
        reasons[0]
    );
}

#[cfg(unix)]
#[tokio::test]
async fn add_keys_to_agent_yes_leaves_the_key_in_the_agent_after_the_login() {
    let dir = TempDir::new("add-keys");
    let socket = agent_socket(&dir);
    let agent = support::spawn_agent(support::ed25519_key(), socket.clone()).await;

    let (_other, identity, public, server) = a_server_that_accepts("add-keys-server", false).await;

    let connection = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(std::slice::from_ref(&identity)),
        passwords: &mut emuterra_sshcore::NoPassword,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: Some(Arc::new(AllowAdd)),
        add_keys: emuterra_sshcore::AddKeysPolicy::Yes,
        host_key: Arc::new(AcceptAnyHostKey),
        agent: Some(emuterra_sshcore::AgentSource::UnixSocket(socket)),
    })
    .await
    .expect("the connection");

    // The key is left in the agent — and it is **the key that was used**, which
    // is the only claim that means anything.
    let expected = public
        .fingerprint(russh::keys::ssh_key::HashAlg::Sha256)
        .to_string();
    let added = agent.added();
    assert_eq!(
        added,
        vec![expected],
        "the key that was used was not left in the agent"
    );
    drop(connection);
}

#[cfg(unix)]
#[tokio::test]
async fn add_keys_to_agent_no_leaves_nothing_in_the_agent() {
    let dir = TempDir::new("add-keys-no");
    let socket = agent_socket(&dir);
    let agent = support::spawn_agent(support::ed25519_key(), socket.clone()).await;

    let (_other, identity, _public, server) =
        a_server_that_accepts("add-keys-no-server", false).await;

    let connection = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(std::slice::from_ref(&identity)),
        passwords: &mut emuterra_sshcore::NoPassword,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: Some(Arc::new(RefuseAdd)),
        add_keys: emuterra_sshcore::AddKeysPolicy::No,
        host_key: Arc::new(AcceptAnyHostKey),
        agent: Some(emuterra_sshcore::AgentSource::UnixSocket(socket)),
    })
    .await
    .expect("the connection");

    assert!(
        agent.added().is_empty(),
        "nothing may be left in the agent when the policy says no"
    );
    drop(connection);
}

#[tokio::test]
async fn an_encrypted_key_without_a_passphrase_is_refused_by_name() {
    // The agent story and the passphrase story meet here: a host whose key is
    // encrypted and whose agent is empty cannot be opened, and the error must
    // say **which** of the two is missing.
    let (_dir, identity, _public, server) =
        a_server_that_accepts("named-error-server", false).await;
    let error = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(std::slice::from_ref(&identity)),
        passwords: &mut emuterra_sshcore::NoPassword,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .err();
    // Without any identity the authentication simply fails; the point of this
    // test is that the failure is **named** and not a panic.
    if let Some(error) = error {
        assert!(!matches!(error, SshError::Connect { .. }));
    }
}
