//! The connection, the authentication and the channel — against a real
//! connection over `loopback`.
//!
//! Every test in this file opens a TCP connection to a `russh::server` that is
//! raised in the same process (`support::start`). There are no mocks at the level
//! of the network: the kex, the signatures and the packets go through `russh` on
//! both sides.

mod support;

use std::num::NonZeroU8;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emuterra_sshcore::AgentSource;
use emuterra_sshcore::{
    connect, AcceptAnyHostKey, AuthMethodKind, AuthMethodUsed, ConnectConfig, ConnectLimits,
    ConnectRequest, HostKeyRejection, Password, PasswordRequest, PasswordResponse, PasswordSource,
    RejectAllHostKeys, WindowSize,
};
use russh::keys::{Algorithm, PrivateKey, PublicKey};

use support::{ServerOptions, TestServerHandle};

/// The password that the "user" enters; the marker is checked so that it does
/// not leak into the log.
const SECRET: &str = "MARKER-SECRET-123";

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

#[tokio::test]
async fn negotiated_compression_follows_the_connect_setting() {
    for (enabled, expected) in [(true, "ZlibOpenSSH"), (false, "None")] {
        let server = support::start(ServerOptions {
            password: Some(SECRET.to_string()),
            ..Default::default()
        })
        .await;
        let mut passwords = FixedPassword::new(SECRET);
        let mut config = config(server.addr);
        config.compression = enabled;
        let connection = connect(ConnectRequest {
            config,
            auth: auth_input(PASSWORD_ONLY, &[], false, false, 1),
            passwords: &mut passwords,
            kbdint: None,
            passphrases: None,
            agent_forward: None,
            agent_add: None,
            add_keys: Default::default(),
            host_key: Arc::new(AcceptAnyHostKey),
            agent: None,
        })
        .await
        .expect("the loopback connection");
        assert_eq!(connection.info().negotiated.compression, expected);
    }
}

/// The seam that returns a fixed password and records how many times it was
/// called.
struct FixedPassword {
    value: String,
    calls: Arc<Mutex<usize>>,
}

impl FixedPassword {
    fn new(value: &str) -> Self {
        Self {
            value: value.to_string(),
            calls: Arc::new(Mutex::new(0)),
        }
    }

    fn calls(&self) -> Arc<Mutex<usize>> {
        Arc::clone(&self.calls)
    }
}

impl PasswordSource for FixedPassword {
    fn request(
        &mut self,
        request: PasswordRequest<'_>,
    ) -> emuterra_sshcore::BoxFuture<'_, PasswordResponse<'_>> {
        *self.calls.lock().expect("the lock of the calls") += 1;
        assert_eq!(request.user, "root");
        Box::pin(async move { PasswordResponse::Provided(Password::new(&self.value)) })
    }
}

/// The seam that always refuses, so that it is proven that `Cancelled` breaks the
/// connection.
struct Refuses;
impl PasswordSource for Refuses {
    fn request(
        &mut self,
        _request: PasswordRequest<'_>,
    ) -> emuterra_sshcore::BoxFuture<'_, PasswordResponse<'_>> {
        Box::pin(async { PasswordResponse::Cancelled })
    }
}

/// Writes every key document into a temporary directory of the test.
struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "emuterra-sshcore-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&path).expect("the directory of the test");
        Self(path)
    }

    fn write_key(&self, name: &str, key: &PrivateKey) -> PathBuf {
        let path = self.0.join(name);
        let pem = key
            .to_openssh(russh::keys::ssh_key::LineEnding::LF)
            .expect("the key in PEM");
        std::fs::write(&path, pem.as_bytes()).expect("the write of the key");
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ed25519() -> PrivateKey {
    support::ed25519_key()
}

fn authorize(key: &PrivateKey) -> Vec<PublicKey> {
    vec![key.public_key().clone()]
}

#[tokio::test]
async fn a_key_from_disk_authenticates_the_session() {
    let key = ed25519();
    let server = support::start(ServerOptions {
        authorized_keys: authorize(&key),
        ..Default::default()
    })
    .await;
    let temp = TempDir::new("key");
    let path = temp.write_key("id_ed25519", &key);

    let mut passwords = FixedPassword::new(SECRET);
    let connection = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(KEY_ONLY, std::slice::from_ref(&path), false, false, 3),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the connection with a key");

    assert_eq!(
        connection.info().auth_method,
        AuthMethodUsed::PublicKeyFile(path.clone())
    );
    assert_eq!(connection.info().attempts, 1);
    assert_eq!(
        connection.info().profile,
        emuterra_sshcore::AlgorithmProfile::Modern
    );
    assert!(
        connection
            .info()
            .host_key
            .fingerprint_sha256
            .starts_with("SHA256:"),
        "the fingerprint is not in the OpenSSH format: {}",
        connection.info().host_key.fingerprint_sha256
    );
}

#[tokio::test]
async fn a_wrong_password_gives_a_fault_and_not_a_pass() {
    let server = support::start(ServerOptions {
        password: Some("correct".to_string()),
        ..Default::default()
    })
    .await;

    let mut passwords = FixedPassword::new("wrong");
    let calls = passwords.calls();
    let error = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(PASSWORD_ONLY, &[], false, false, 3),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect_err("a wrong password must not pass");

    assert!(
        matches!(
            error,
            emuterra_sshcore::SshError::AuthFailed { attempts: 1, .. }
        ),
        "an unknown fault: {error}"
    );
    assert!(
        !error.to_string().contains(SECRET),
        "the fault contains the password: {error}"
    );
    assert_eq!(
        *calls.lock().expect("the lock of the calls"),
        1,
        "the password is asked once"
    );
}

#[tokio::test]
async fn the_right_password_authenticates_and_is_used_once() {
    let server = support::start(ServerOptions {
        password: Some(SECRET.to_string()),
        ..Default::default()
    })
    .await;

    let mut passwords = FixedPassword::new(SECRET);
    let calls = passwords.calls();
    let connection = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(PASSWORD_ONLY, &[], false, false, 1),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the connection with a password");

    assert_eq!(connection.info().auth_method, AuthMethodUsed::Password);
    assert_eq!(*calls.lock().expect("the lock of the calls"), 1);
}

/// A verifier that accepts a key that **changed** without anybody confirming it
/// (`accept-and-log`).
struct UnconfirmedChange;

impl emuterra_sshcore::HostKeyVerifier for UnconfirmedChange {
    fn verify(
        &self,
        _context: emuterra_sshcore::HostKeyContext<'_>,
        _key: &emuterra_sshcore::HostKeyEntry,
    ) -> emuterra_sshcore::BoxFuture<'_, Result<(), HostKeyRejection>> {
        Box::pin(async { Ok(()) })
    }

    fn unconfirmed_key_change(&self) -> bool {
        true
    }
}

#[tokio::test]
async fn a_password_is_never_asked_or_sent_to_a_key_nobody_confirmed() {
    let server = support::start(ServerOptions {
        password: Some(SECRET.to_string()),
        ..Default::default()
    })
    .await;

    let mut passwords = FixedPassword::new(SECRET);
    let calls = passwords.calls();
    let error = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(PASSWORD_ONLY, &[], false, false, 1),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(UnconfirmedChange),
        agent: None,
    })
    .await
    .expect_err("a password must not be sent to a key that changed unconfirmed");

    assert!(
        matches!(
            error,
            emuterra_sshcore::SshError::HostKeyRejected(HostKeyRejection::Changed)
        ),
        "the refusal names the changed key: {error}"
    );
    assert_eq!(
        *calls.lock().expect("the lock of the calls"),
        0,
        "the password source was not even asked"
    );
}

#[tokio::test]
async fn a_cancelled_password_input_breaks_the_connection() {
    let server = support::start(ServerOptions {
        password: Some(SECRET.to_string()),
        ..Default::default()
    })
    .await;

    let mut passwords = Refuses;
    let error = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(PASSWORD_ONLY, &[], false, false, 1),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect_err("the cancellation has to break the connection");
    assert!(matches!(
        error,
        emuterra_sshcore::SshError::PasswordUnavailable
    ));
    assert_eq!(
        server.attempts(),
        0,
        "the server must not even see the attempt"
    );
}

#[tokio::test]
async fn a_nonexistent_key_gives_a_fault_with_the_path() {
    let server = support::start(ServerOptions::default()).await;
    let mut passwords = FixedPassword::new(SECRET);
    let missing = PathBuf::from("/tmp/emuterra-no-such-key");
    let error = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(KEY_ONLY, std::slice::from_ref(&missing), false, false, 3),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect_err("a nonexistent key must not pass");

    match error {
        emuterra_sshcore::SshError::KeyFile { path, .. } => {
            assert!(path.ends_with("emuterra-no-such-key"), "the path: {path}");
        }
        other => panic!("an unknown fault: {other}"),
    }
}

#[tokio::test]
async fn a_pub_identity_with_a_private_sibling_signs_in_through_the_sibling() {
    let key = ed25519();
    let server = support::start(ServerOptions {
        authorized_keys: authorize(&key),
        ..Default::default()
    })
    .await;
    let temp = TempDir::new("pubsibling");
    let private = temp.write_key("id_ed25519", &key);
    let public = temp.0.join("id_ed25519.pub");
    std::fs::write(&public, key.public_key().to_openssh().expect("public text"))
        .expect("the public half");

    let mut passwords = FixedPassword::new(SECRET);
    let connection = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(KEY_ONLY, std::slice::from_ref(&public), false, false, 3),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the .pub path signs in through the private sibling");
    assert!(matches!(
        connection.info().auth_method,
        AuthMethodUsed::PublicKeyFile(_)
    ));
    let _ = private;
}

#[tokio::test]
async fn a_pub_identity_without_a_sibling_says_it_is_a_public_key() {
    let key = ed25519();
    let server = support::start(ServerOptions {
        authorized_keys: authorize(&key),
        ..Default::default()
    })
    .await;
    let temp = TempDir::new("pubalone");
    let public = temp.0.join("id_ed25519.pub");
    std::fs::write(&public, key.public_key().to_openssh().expect("public text"))
        .expect("the public half");

    let mut passwords = FixedPassword::new(SECRET);
    let error = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(KEY_ONLY, std::slice::from_ref(&public), false, false, 3),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect_err("a public key alone cannot sign in");
    let text = error.to_string();
    assert!(text.contains("public key (.pub)"), "{text}");
    assert!(!text.contains("Could not read key"), "{text}");
}

#[tokio::test]
async fn a_rejected_host_key_breaks_the_connection_before_the_authentication() {
    let key = ed25519();
    let server = support::start(ServerOptions {
        authorized_keys: authorize(&key),
        ..Default::default()
    })
    .await;
    let temp = TempDir::new("reject-host");
    let path = temp.write_key("id_ed25519", &key);
    let before = server.attempts();

    let mut passwords = FixedPassword::new(SECRET);
    let error = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(KEY_ONLY, std::slice::from_ref(&path), false, false, 3),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(RejectAllHostKeys),
        agent: None,
    })
    .await
    .expect_err("a rejected key has to break the connection");

    assert!(matches!(
        error,
        emuterra_sshcore::SshError::HostKeyRejected(HostKeyRejection::Untrusted)
    ));
    assert_eq!(
        server.attempts(),
        before,
        "the authentication started although the key was not accepted"
    );
}

#[tokio::test]
async fn the_channel_with_a_pty_rejects_all_four_fields() {
    let key = ed25519();
    let server = support::start(ServerOptions {
        authorized_keys: authorize(&key),
        ..Default::default()
    })
    .await;
    let temp = TempDir::new("pty");
    let path = temp.write_key("id_ed25519", &key);
    let mut passwords = FixedPassword::new(SECRET);
    let connection = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(KEY_ONLY, std::slice::from_ref(&path), false, false, 3),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the connection");

    let channel = connection
        .open_session()
        .await
        .expect("the session channel");
    let request = emuterra_sshcore::PtyRequest::new(
        "xterm-256color",
        WindowSize::new(120, 40).with_pixels(960, 640),
    )
    .with_mode(emuterra_sshcore::TermMode::Ispeed, 115_200);
    channel.request_pty(&request).await.expect("pty-req");
    channel.shell().await.expect("shell");

    // The server writes the request asynchronously; one short wait instead of a
    // `sleep`.
    let recorded = wait_for_pty(&server, 1).await;
    assert_eq!(recorded.term, "xterm-256color");
    assert_eq!(recorded.cols, 120);
    assert_eq!(recorded.rows, 40);
    assert_eq!(recorded.width_px, 960);
    assert_eq!(recorded.height_px, 640);
    assert!(
        recorded
            .modes
            .iter()
            .any(|(mode, value)| *value == 115_200 && *mode as u8 == 128),
        "the TTY_OP_ISPEED mode did not pass: {:?}",
        recorded.modes
    );
}

#[tokio::test]
async fn window_change_reaches_the_server() {
    let key = ed25519();
    let server = support::start(ServerOptions {
        authorized_keys: authorize(&key),
        ..Default::default()
    })
    .await;
    let temp = TempDir::new("resize");
    let path = temp.write_key("id_ed25519", &key);
    let mut passwords = FixedPassword::new(SECRET);
    let connection = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(KEY_ONLY, std::slice::from_ref(&path), false, false, 3),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the connection");

    let channel = connection
        .open_session()
        .await
        .expect("the session channel");
    channel
        .request_pty(&emuterra_sshcore::PtyRequest::new(
            "xterm",
            WindowSize::new(80, 24),
        ))
        .await
        .expect("pty-req");
    channel
        .window_change(WindowSize::new(200, 50).with_pixels(1600, 900))
        .await
        .expect("window-change");

    let recorded = wait_for_pty(&server, 2).await;
    assert_eq!(recorded.cols, 200, "the server did not get the new width");
    assert_eq!(recorded.rows, 50);
    assert_eq!(recorded.width_px, 1600);
    assert_eq!(recorded.height_px, 900);
}

#[tokio::test]
async fn data_goes_in_both_directions() {
    let key = ed25519();
    let server = support::start(ServerOptions {
        authorized_keys: authorize(&key),
        ..Default::default()
    })
    .await;
    let temp = TempDir::new("data");
    let path = temp.write_key("id_ed25519", &key);
    let mut passwords = FixedPassword::new(SECRET);
    let connection = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(KEY_ONLY, std::slice::from_ref(&path), false, false, 3),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the connection");

    let mut channel = connection.open_session().await.expect("the channel");
    channel
        .request_pty(&emuterra_sshcore::PtyRequest::new(
            "xterm",
            WindowSize::new(80, 24),
        ))
        .await
        .expect("pty-req");
    let written = channel.write(b"stty size\n").await.expect("the write");
    assert_eq!(written, 10);

    let echoed = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match channel.next_event().await {
                Some(emuterra_sshcore::ChannelEvent::Data(data)) if data == b"stty size\n" => {
                    return data;
                }
                Some(_) => continue,
                None => panic!("the channel is closed before the echo"),
            }
        }
    })
    .await
    .expect("the echo did not arrive in 5 s");
    assert_eq!(echoed, b"stty size\n".to_vec());
}

#[tokio::test]
async fn exec_arrives_with_an_exit_status() {
    let key = ed25519();
    let server = support::start(ServerOptions {
        authorized_keys: authorize(&key),
        exec_reply: Some("80 24\n".to_string()),
        ..Default::default()
    })
    .await;
    let temp = TempDir::new("exec");
    let path = temp.write_key("id_ed25519", &key);
    let mut passwords = FixedPassword::new(SECRET);
    let connection = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(KEY_ONLY, std::slice::from_ref(&path), false, false, 3),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the connection");

    let mut channel = connection.open_session().await.expect("the channel");
    channel.exec("stty size").await.expect("exec");

    let mut saw_data = false;
    let mut saw_exit = false;
    tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(event) = channel.next_event().await {
            match event {
                emuterra_sshcore::ChannelEvent::Data(data)
                    if String::from_utf8_lossy(&data).contains("80 24") =>
                {
                    saw_data = true
                }
                emuterra_sshcore::ChannelEvent::ExitStatus(code) => {
                    assert_eq!(code, 0);
                    saw_exit = true;
                    break;
                }
                _ => continue,
            }
        }
    })
    .await
    .expect("the exit status did not arrive in 5 s");

    assert!(saw_data, "the output of the command was not received");
    assert!(saw_exit, "the exit status was not received");
    assert_eq!(server.execs(), vec!["stty size".to_string()]);
}

/// The seam for `emuterra-ptyx`: reading the output and writing the input are
/// `AsyncRead` and `AsyncWrite`, so the local PTY is joined with two
/// `tokio::io::copy` calls.
#[tokio::test]
async fn the_channel_becomes_streams() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let key = ed25519();
    let server = support::start(ServerOptions {
        authorized_keys: authorize(&key),
        ..Default::default()
    })
    .await;
    let temp = TempDir::new("streams");
    let path = temp.write_key("id_ed25519", &key);
    let mut passwords = FixedPassword::new(SECRET);
    let connection = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(KEY_ONLY, std::slice::from_ref(&path), false, false, 3),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the connection");

    let channel = connection.open_session().await.expect("the channel");
    channel
        .request_pty(&emuterra_sshcore::PtyRequest::new(
            "xterm",
            WindowSize::new(80, 24),
        ))
        .await
        .expect("pty-req");
    let mut streams = channel.into_streams();
    streams
        .write_all(b"tty\n")
        .await
        .expect("the write into the stream");
    streams.flush().await.expect("flush");

    let mut buffer = [0u8; 4];
    tokio::time::timeout(Duration::from_secs(5), streams.read_exact(&mut buffer))
        .await
        .expect("the echo did not arrive in 5 s")
        .expect("the read from the stream");
    assert_eq!(&buffer, b"tty\n");
}

/// The legacy profile: the server offers SHA-1 only, all of it, and the
/// connection is established on exactly those algorithms. This is the legacy
/// simulation without docker.
#[tokio::test]
async fn the_legacy_profile_connects_to_a_server_that_offers_only_sha1() {
    let server = support::start(ServerOptions {
        preferred: support::legacy_preferred(),
        host_key: support::rsa_host_key(),
        password: Some(SECRET.to_string()),
        ..Default::default()
    })
    .await;

    let mut config = config(server.addr);
    config.profile = emuterra_sshcore::AlgorithmProfile::Legacy;
    let mut passwords = FixedPassword::new(SECRET);
    let connection = connect(ConnectRequest {
        config,
        auth: auth_input(PASSWORD_ONLY, &[], false, false, 1),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the legacy connection");

    let info = connection.info();
    assert_eq!(info.negotiated.kex, "diffie-hellman-group14-sha1");
    // The server offers `3des-cbc` before `aes128-cbc`, and the choice goes by
    // the preference of the client, so here `aes128-cbc` won. The proof that
    // `3des-cbc` works is the separate test below, where the server offers only
    // `3des-cbc`.
    assert_eq!(info.negotiated.cipher, "aes128-cbc");
    assert_eq!(info.negotiated.mac, "hmac-sha1");
    assert_eq!(info.negotiated.host_key, "ssh-rsa");
    assert!(
        info.negotiated.uses_sha1(),
        "SHA-1 is not reported to the UI"
    );
    assert_eq!(
        info.host_key.algorithm, "ssh-rsa",
        "the host key is not an RSA signed with SHA-1"
    );
}

/// A server that offers **only** `3des-cbc`: here it is proven that the `des`
/// feature really exists in `russh` for us. Without it this test would not even
/// compile, and with it but without `des` in `Cargo.toml` there would not be a
/// `russh::cipher::TRIPLE_DES_CBC` that `policy::LEGACY_CIPHER` names.
#[tokio::test]
async fn a_server_that_offers_only_3des_connects_with_the_legacy_profile() {
    let server = support::start(ServerOptions {
        preferred: support::legacy_preferred_only_des(),
        host_key: support::rsa_host_key(),
        password: Some(SECRET.to_string()),
        ..Default::default()
    })
    .await;

    let mut config = config(server.addr);
    config.profile = emuterra_sshcore::AlgorithmProfile::Legacy;
    let mut passwords = FixedPassword::new(SECRET);
    let connection = connect(ConnectRequest {
        config,
        auth: auth_input(PASSWORD_ONLY, &[], false, false, 1),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the connection over 3des-cbc");

    assert_eq!(connection.info().negotiated.cipher, "3des-cbc");
}

/// The same server, but without the legacy profile: the connection has to fail.
/// This proves that the legacy profile is not a decoration — without it there is
/// no way to connect at all.
#[tokio::test]
async fn without_the_legacy_profile_there_is_no_connection_to_a_legacy_server() {
    let server = support::start(ServerOptions {
        preferred: support::legacy_preferred(),
        host_key: support::rsa_host_key(),
        password: Some(SECRET.to_string()),
        ..Default::default()
    })
    .await;

    let mut passwords = FixedPassword::new(SECRET);
    let error = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(PASSWORD_ONLY, &[], false, false, 1),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect_err("the modern profile must not connect to a SHA-1 server");

    let text = error.to_string();
    assert!(
        matches!(error, emuterra_sshcore::SshError::NoCommonAlgorithm { .. }),
        "an unknown fault: {text}"
    );
    assert!(text.contains("diffie-hellman-group14-sha1"), "{text}");
}

/// The agent through `SSH_AUTH_SOCK`: a fixture agent in the process, the real
/// agent protocol.
#[cfg(unix)]
#[tokio::test]
async fn the_agent_through_ssh_auth_sock_authenticates_the_session() {
    let key = ed25519();
    let server = support::start(ServerOptions {
        authorized_keys: authorize(&key),
        ..Default::default()
    })
    .await;
    let dir = TempDir::new("agent");
    let sock = dir.0.join("agent.sock");
    let _agent = support::spawn_agent(key, sock.clone()).await;

    // `SSH_AUTH_SOCK` is the only way in which the editor knows that the agent
    // exists, so it is set through the environment here too.
    let previous = std::env::var("SSH_AUTH_SOCK").ok();
    // SAFETY: the test is the only thread that reads this variable; a tokio test
    // is the only task in the process for these tests.
    std::env::set_var("SSH_AUTH_SOCK", &sock);

    let mut passwords = FixedPassword::new(SECRET);
    let connection = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(KEY_ONLY, &[], false, true, 3),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: Some(AgentSource::Environment),
    })
    .await;

    match previous {
        Some(value) => std::env::set_var("SSH_AUTH_SOCK", value),
        None => std::env::remove_var("SSH_AUTH_SOCK"),
    }

    let connection = connection.expect("the connection through the agent");
    assert_eq!(
        connection.info().auth_method,
        AuthMethodUsed::PublicKeyAgent,
        "the key did not come from the agent"
    );
}

/// The same test through an explicit path to the socket (without the
/// environment).
#[cfg(unix)]
#[tokio::test]
async fn the_agent_through_the_path_to_the_socket_authenticates_the_session() {
    let key = ed25519();
    let server = support::start(ServerOptions {
        authorized_keys: authorize(&key),
        ..Default::default()
    })
    .await;
    let dir = TempDir::new("agent-path");
    let sock = dir.0.join("agent.sock");
    let _agent = support::spawn_agent(key, sock.clone()).await;

    let mut passwords = FixedPassword::new(SECRET);
    let connection = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(KEY_ONLY, &[], false, true, 3),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: Some(AgentSource::UnixSocket(sock)),
    })
    .await
    .expect("the connection through the agent");
    assert_eq!(
        connection.info().auth_method,
        AuthMethodUsed::PublicKeyAgent
    );
}

/// No socket: the user gets a message about the agent, not a panic.
#[cfg(unix)]
#[tokio::test]
async fn an_agent_that_does_not_exist_gives_a_readable_fault() {
    let key = ed25519();
    let server = support::start(ServerOptions {
        authorized_keys: authorize(&key),
        ..Default::default()
    })
    .await;
    let dir = TempDir::new("agent-none");
    let missing = dir.0.join("none.sock");
    let mut passwords = FixedPassword::new(SECRET);
    let error = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(KEY_ONLY, &[], false, true, 3),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: Some(AgentSource::UnixSocket(missing)),
    })
    .await
    .expect_err("a nonexistent agent must not pass");
    assert!(
        matches!(error, emuterra_sshcore::SshError::Agent(_)),
        "the fault: {error}"
    );
}

/// The legacy profile from your `ssh_config`: no keys, only a password, and a
/// warning for the user.
#[tokio::test]
async fn a_legacy_host_profile_asks_only_for_a_password_and_offers_the_warning() {
    let server = support::start(ServerOptions {
        preferred: support::legacy_preferred(),
        host_key: support::rsa_host_key(),
        password: Some(SECRET.to_string()),
        max_auth_attempts: 1,
        ..Default::default()
    })
    .await;
    let mut config = config(server.addr);
    config.profile = emuterra_sshcore::AlgorithmProfile::Legacy;

    let mut passwords = FixedPassword::new(SECRET);
    let connection = connect(ConnectRequest {
        config: config.clone(),
        auth: auth_input(PASSWORD_ONLY, &[], false, false, 1),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the legacy-host connection");

    let notice = config
        .profile
        .notice()
        .expect("the legacy profile must have a notice");
    assert!(notice.headline.contains("legacy"));
    assert!(notice
        .detail_lines()
        .iter()
        .any(|line| line.contains("3des-cbc")));
    assert!(connection.info().negotiated.uses_sha1());
}

/// A password must never appear in the `tracing` output. The test catches
/// **every** document that the crate emits during a whole connection with a
/// password and looks for the marker in it. The writer is a hand-written
/// `tracing::Subscriber` — deliberately without `tracing-subscriber`, because
/// that crate is a dependency of neither this test nor this crate; the only
/// source of the dependency stays the `tracing` from `Cargo.toml`.
#[tokio::test]
async fn the_tracing_output_does_not_contain_the_password() {
    use tracing::field::{Field, Visit};
    use tracing::span::{Attributes, Id, Record};
    use tracing::{Event, Metadata, Subscriber};

    struct Capture(Arc<Mutex<Vec<String>>>);

    struct V<'a>(&'a Arc<Mutex<Vec<String>>>);

    impl Visit for V<'_> {
        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            self.0
                .lock()
                .expect("the lock of the events")
                .push(format!("{field}={value:?}"));
        }

        fn record_str(&mut self, field: &Field, value: &str) {
            self.0
                .lock()
                .expect("the lock of the events")
                .push(format!("{field}={value}"));
        }
    }

    impl Subscriber for Capture {
        fn enabled(&self, _metadata: &Metadata<'_>) -> bool {
            true
        }

        fn new_span(&self, _span: &Attributes<'_>) -> Id {
            Id::from_u64(1)
        }

        fn record(&self, _span: &Id, _values: &Record<'_>) {}

        fn record_follows_from(&self, _span: &Id, _follows: &Id) {}

        fn event(&self, event: &Event<'_>) {
            event.record(&mut V(&self.0));
        }

        fn enter(&self, _span: &Id) {}

        fn exit(&self, _span: &Id) {}
    }

    let captured: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let guard = tracing::subscriber::set_default(Capture(Arc::clone(&captured)));

    let server = support::start(ServerOptions {
        password: Some(SECRET.to_string()),
        ..Default::default()
    })
    .await;
    let mut passwords = FixedPassword::new(SECRET);
    let connected = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(PASSWORD_ONLY, &[], false, false, 1),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await;
    drop(guard);

    assert!(
        connected.is_ok(),
        "the connection with a password did not succeed: {connected:?}"
    );
    let events = captured.lock().expect("the lock of the events").clone();
    for event in &events {
        assert!(
            !event.contains(SECRET),
            "the password appeared in a tracing event: {event}"
        );
    }
}

/// A helper: waits for the server to record the `pty` request.
async fn wait_for_pty(server: &TestServerHandle, count: usize) -> support::TerminalRequest {
    for _ in 0..200 {
        if server.pty_requests().len() >= count {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let requests = server.pty_requests();
    assert!(
        requests.len() >= count,
        "the server did not record {count} pty requests (it has {})",
        requests.len()
    );
    requests[count - 1].clone()
}

/// A server that answers a request **too late** must not park the client for
/// ever.
///
/// The fixture answers the `pty-req` after [`support::ServerOptions::
/// answer_delay`] — a server that is slow, not one that is broken. The
/// client waits for the answer with the bound of its own connect timeout, so
/// the answer that comes late is a **timeout** with a name.
///
/// ## Why it matters
///
/// A request that is answered late is the shape of that wait, and it is
/// provable.
#[tokio::test]
async fn a_request_the_server_answers_too_late_gives_a_timeout() {
    let server = support::start(ServerOptions {
        password: Some(SECRET.to_string()),
        // The answer comes half a minute later — long past the bound below.
        answer_delay: Duration::from_secs(30),
        ..Default::default()
    })
    .await;
    let mut cfg = config(server.addr);
    // The bound of the requests of a connection is the connect timeout of
    // that connection (`ssh.connect_timeout_ms`).
    cfg.limits.connect_timeout = Duration::from_secs(1);
    let mut passwords = FixedPassword::new(SECRET);
    let connection = connect(ConnectRequest {
        config: cfg,
        auth: auth_input(PASSWORD_ONLY, &[], false, false, 1),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the connection");

    let started = std::time::Instant::now();
    let error = match connection.open_session().await {
        Ok(_) => panic!("a server that answers too late must not park the client"),
        Err(error) => error,
    };
    assert!(
        matches!(error, emuterra_sshcore::SshError::Timeout { .. }),
        "the fault is not a timeout: {error:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "the request waited for the whole answer: {:?}",
        started.elapsed()
    );
}

/// The orders that the tests use as constants: the legacy host asks only for a password,
/// the other hosts ask for the key first.
const KEY_ONLY: &[AuthMethodKind] = &[AuthMethodKind::PublicKey];
const PASSWORD_ONLY: &[AuthMethodKind] = &[AuthMethodKind::Password];

/// `auth_input` keeps the signatures short so that the tests read like a table.
fn auth_input<'a>(
    preferred: &'static [AuthMethodKind],
    identity_files: &'a [PathBuf],
    identities_only: bool,
    agent_available: bool,
    max_attempts: u8,
) -> emuterra_sshcore::AuthPlanInput<'a> {
    emuterra_sshcore::AuthPlanInput {
        preferred: preferred.to_vec(),
        publickey_allowed: true,
        identity_files,
        identities_only,
        agent_available,
        max_attempts: NonZeroU8::new(max_attempts).expect("not zero"),
        password_prompts: NonZeroU8::new(1).expect("not zero"),
        default_identity_files: &[],
    }
}

#[test]
fn the_rsa_key_for_the_server_is_in_the_sha1_mode() {
    // A guard of the test: if russh changes the default, the legacy test fails on
    // display.
    let key = support::rsa_host_key();
    assert_eq!(key.algorithm(), Algorithm::Rsa { hash: None });
}

/// Opens a modern password connection to the in-process server.
async fn open_modern(server: &TestServerHandle) -> emuterra_sshcore::Connection {
    let mut passwords = FixedPassword::new(SECRET);
    connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(PASSWORD_ONLY, &[], false, false, 1),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the connection")
}

/// The status strip's latency: a timed ping the connection answers, recorded by the
/// session's driver. Before the first reply there is no measurement, not `0 ms`.
///
/// The driver's **first** sample is a whole period away. A session that pinged
/// the instant it opened put a round trip on the link that nobody was waiting
/// behind, in front of the prompt's own bytes —
/// `crates/emuterra-core/tests/connect_round_trips.rs` counts the request this
/// used to cost, and `a_session_puts_no_request_on_the_link_when_it_opens` there
/// is the guard. So this test shortens the **period** through the seam
/// [`emuterra_sshcore::sync_session::set_ping_period`] instead of waiting five
/// seconds for the ticker: the product default is unchanged, the sample is still
/// a whole period away, and both claims are checked in about half a second.
#[tokio::test]
async fn the_session_records_the_round_trip_of_a_timed_ping() {
    let server = support::start(ServerOptions {
        password: Some(SECRET.to_string()),
        ..Default::default()
    })
    .await;
    let connection = open_modern(&server).await;
    let rtt = connection.ping().await.expect("a timed ping");
    assert!(
        rtt < Duration::from_secs(5),
        "an absurd round trip: {rtt:?}"
    );

    let previous = emuterra_sshcore::sync_session::set_ping_period(Duration::from_millis(200));
    let session =
        emuterra_sshcore::sync_session::SyncSession::on_current_runtime_with_connection(connection);
    let link = session.link();
    // The session has not spoken yet: no sample at the door.
    assert_eq!(
        link.rtt_ms(),
        None,
        "a session reports a latency the moment it opens — the driver pinged at the \
         door instead of waiting its period"
    );
    let mut seen = None;
    for _ in 0..40 {
        seen = link.rtt_ms();
        if seen.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    emuterra_sshcore::sync_session::set_ping_period(previous);
    assert!(
        seen.is_some(),
        "the driver never recorded a round trip, after a whole second of polling a \
         200 ms period"
    );
}

/// A session that holds no connection (a chain's channel) cannot be timed, so it
/// reports no latency at all.
#[tokio::test]
async fn a_session_without_a_connection_has_no_latency() {
    let session = emuterra_sshcore::sync_session::LinkStats::default();
    assert_eq!(session.rtt_ms(), None);
    assert_eq!(session.legacy_algorithm(), None);
}

/// A legacy session names the legacy algorithm it negotiated; a modern one names none.
#[tokio::test]
async fn the_session_names_a_negotiated_legacy_algorithm_and_a_modern_one_names_none() {
    let server = support::start(ServerOptions {
        preferred: support::legacy_preferred(),
        host_key: support::rsa_host_key(),
        password: Some(SECRET.to_string()),
        ..Default::default()
    })
    .await;
    let mut config = config(server.addr);
    config.profile = emuterra_sshcore::AlgorithmProfile::Legacy;
    let mut passwords = FixedPassword::new(SECRET);
    let connection = connect(ConnectRequest {
        config,
        auth: auth_input(PASSWORD_ONLY, &[], false, false, 1),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the legacy connection");
    let session =
        emuterra_sshcore::sync_session::SyncSession::on_current_runtime_with_connection(connection);
    let name = session.link().legacy_algorithm().expect("a legacy name");
    assert!(
        emuterra_sshcore::LEGACY_ALGORITHM_NAMES.contains(&name.as_str()),
        "not a legacy name: {name}"
    );

    let modern = support::start(ServerOptions {
        password: Some(SECRET.to_string()),
        ..Default::default()
    })
    .await;
    let session = emuterra_sshcore::sync_session::SyncSession::on_current_runtime_with_connection(
        open_modern(&modern).await,
    );
    assert_eq!(session.link().legacy_algorithm(), None);
}

// ---------------------------------------------------------------------------
// The connect timeout bounds the network, not the person
// ---------------------------------------------------------------------------

/// A host-key answerer that takes **longer than the connect timeout** to say yes.
struct SlowYes(Duration);

impl emuterra_sshcore::HostKeyVerifier for SlowYes {
    fn verify(
        &self,
        _context: emuterra_sshcore::HostKeyContext<'_>,
        _key: &emuterra_sshcore::HostKeyEntry,
    ) -> emuterra_sshcore::BoxFuture<'_, Result<(), HostKeyRejection>> {
        let wait = self.0;
        Box::pin(async move {
            tokio::time::sleep(wait).await;
            Ok(())
        })
    }
}

/// A password answerer as slow as the person above.
struct SlowPassword(Duration);

impl PasswordSource for SlowPassword {
    fn request(
        &mut self,
        _request: PasswordRequest<'_>,
    ) -> emuterra_sshcore::BoxFuture<'_, PasswordResponse<'_>> {
        let wait = self.0;
        Box::pin(async move {
            tokio::time::sleep(wait).await;
            PasswordResponse::Provided(Password::new("correct"))
        })
    }
}

#[tokio::test]
async fn a_slow_host_key_answer_does_not_fail_the_connect() {
    let server = support::start(ServerOptions {
        password: Some("correct".to_string()),
        ..Default::default()
    })
    .await;
    let mut cfg = config(server.addr);
    cfg.limits.connect_timeout = Duration::from_millis(400);
    let mut passwords = FixedPassword::new("correct");
    let started = std::time::Instant::now();
    let connection = connect(ConnectRequest {
        config: cfg,
        auth: auth_input(PASSWORD_ONLY, &[], false, false, 3),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        // Three times the timeout: the person is still reading the fingerprint.
        host_key: Arc::new(SlowYes(Duration::from_millis(1_200))),
        agent: None,
    })
    .await
    .expect("a slow answer to the host-key dialog still connects");
    assert!(started.elapsed() >= Duration::from_millis(1_200));
    assert_eq!(connection.info().attempts, 1);
}

#[tokio::test]
async fn a_slow_password_answer_does_not_fail_the_connect() {
    let server = support::start(ServerOptions {
        password: Some("correct".to_string()),
        ..Default::default()
    })
    .await;
    let mut cfg = config(server.addr);
    cfg.limits.connect_timeout = Duration::from_millis(400);
    let mut passwords = SlowPassword(Duration::from_millis(1_200));
    let connection = connect(ConnectRequest {
        config: cfg,
        auth: auth_input(PASSWORD_ONLY, &[], false, false, 3),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("a slow password still connects");
    assert_eq!(connection.info().attempts, 1);
}

#[tokio::test]
async fn the_timeout_still_bounds_a_server_that_does_not_answer() {
    // A listener that accepts and says nothing: the handshake never starts.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a listener");
    let addr = listener.local_addr().expect("its address");
    let _hold = tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((socket, _)) = listener.accept().await {
            held.push(socket);
        }
    });
    let mut cfg = config(addr);
    cfg.limits.connect_timeout = Duration::from_millis(300);
    let mut passwords = FixedPassword::new("x");
    let started = std::time::Instant::now();
    let error = connect(ConnectRequest {
        config: cfg,
        auth: auth_input(PASSWORD_ONLY, &[], false, false, 3),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect_err("a silent server times out");
    assert!(
        matches!(error, emuterra_sshcore::SshError::Timeout { .. }),
        "{error:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(3));
}

// ---------------------------------------------------------------------------
// The authentication's own timeout
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_server_that_stalls_after_the_handshake_times_the_authentication_out() {
    // The handshake and the host-key exchange complete; then the server never
    // answers the password request. The connect used to wait for ever.
    let server = support::start(ServerOptions {
        password: Some("correct".to_string()),
        stall_auth: true,
        ..Default::default()
    })
    .await;
    let mut cfg = config(server.addr);
    cfg.limits.connect_timeout = Duration::from_millis(500);
    let mut passwords = FixedPassword::new("correct");
    let started = std::time::Instant::now();
    let error = connect(ConnectRequest {
        config: cfg,
        auth: auth_input(PASSWORD_ONLY, &[], false, false, 3),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect_err("a stalled authentication times out");
    assert!(
        matches!(error, emuterra_sshcore::SshError::Timeout { .. }),
        "{error:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "it gave up on its own: {:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn a_slow_person_is_not_a_stalled_server() {
    // Against a server that answers, a password dialog that outlasts the
    // timeout still connects: only the server's round-trip is bounded.
    let server = support::start(ServerOptions {
        password: Some("correct".to_string()),
        ..Default::default()
    })
    .await;
    let mut cfg = config(server.addr);
    cfg.limits.connect_timeout = Duration::from_millis(400);
    let mut passwords = SlowPassword(Duration::from_millis(1_200));
    connect(ConnectRequest {
        config: cfg,
        auth: auth_input(PASSWORD_ONLY, &[], false, false, 3),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the answer of a slow person is waited for");
}

/// Connects with every method allowed, no key files, and `agent` as the agent.
async fn sign_in_with_a_password_beside(agent: AgentSource) -> AuthMethodUsed {
    let server = support::start(ServerOptions {
        password: Some(SECRET.to_string()),
        ..Default::default()
    })
    .await;
    let mut passwords = FixedPassword::new(SECRET);
    let connection = connect(ConnectRequest {
        config: config(server.addr),
        auth: auth_input(
            &[AuthMethodKind::PublicKey, AuthMethodKind::Password],
            &[],
            false,
            true,
            3,
        ),
        passwords: &mut passwords,
        kbdint: None,
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: Some(agent),
    })
    .await
    .expect("the password signs in when the agent cannot");
    connection.info().auth_method.clone()
}

/// An agent that cannot be opened is one method fewer, not a failed sign-in.
#[tokio::test]
async fn an_agent_that_does_not_open_leaves_the_password_to_sign_in() {
    #[cfg(unix)]
    let agent = AgentSource::UnixSocket(TempDir::new("agent-gone").0.join("none.sock"));
    #[cfg(windows)]
    let agent = AgentSource::NamedPipe("emuterra-test-no-such-agent".to_string());

    assert_eq!(
        sign_in_with_a_password_beside(agent).await,
        AuthMethodUsed::Password
    );
}

/// macOS always runs an agent, and it is empty until a key is added to it.
#[cfg(unix)]
#[tokio::test]
async fn an_empty_agent_leaves_the_password_to_sign_in() {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let dir = TempDir::new("agent-empty");
    let sock = dir.0.join("agent.sock");
    let listener = tokio::net::UnixListener::bind(&sock).expect("the agent's socket");
    let agent = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("the client opens the agent");
        let mut request = [0u8; 5];
        stream.read_exact(&mut request).await.expect("the request");
        assert_eq!(request, [0, 0, 0, 1, 11], "it asks for the identities");
        // `SSH_AGENT_IDENTITIES_ANSWER` with a count of zero.
        stream
            .write_all(&[0, 0, 0, 5, 12, 0, 0, 0, 0])
            .await
            .expect("the answer");
        stream
    });

    let used = sign_in_with_a_password_beside(AgentSource::UnixSocket(sock)).await;
    agent.await.expect("the agent was asked");
    assert_eq!(used, AuthMethodUsed::Password);
}
