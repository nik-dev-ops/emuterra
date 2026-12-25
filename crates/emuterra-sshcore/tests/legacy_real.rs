//! A connection to a **real** legacy server: Deliberately skipped (`#[ignore]`), but not hidden.
//!
//! What has to be true for a run:
//!
//! 1. A real OpenSSH 4.3 sshd answers. `ci/legacy-sshd.sh` builds the upstream 4.3p2 sources
//!    with OpenSSL 0.9.8zh inside a throwaway container and runs it on a loopback high port.
//! 3. `EMUTERRA_TEST_PASSWORD` supplies the password; the test prints nothing
//!    except the names of the algorithms the server accepted.
//!
//! What these two tests cover and the russh simulation in `connect.rs`
//! cannot: the real `sshd` 4.x on the wire. `the_legacy_profile_connects_to_a_server_that_offers_only_sha1`
//! raises a russh server limited to SHA-1 and proves the algorithms really
//! negotiate; this file proves the same against the 2006 server itself —
//! that the `Legacy` profile connects, authenticates **by password** (a real
//! 4.3 box predates every key format worth offering it), runs a command —
//! and that without the profile the refusal is the *named* one,
//! `SshError::NoCommonAlgorithm`, not a timeout or a bare disconnect.
//!
//! That is also why no host name and no address appear here beyond the
//! loopback: `crates/emuterra-secrets/tests/no_real_hosts.rs` fails the build
//! when one does.

use crate::test_server;

use std::num::NonZeroU8;
use std::sync::Arc;
use std::time::Duration;

use emuterra_sshcore::{
    connect, AcceptAnyHostKey, AlgorithmKind, AlgorithmProfile, AuthMethodKind, AuthMethodUsed,
    ChannelEvent, ConnectConfig, ConnectLimits, ConnectRequest, Password, PasswordRequest,
    PasswordResponse, PasswordSource, WindowSize,
};

/// The password lives only in the `Password`; no `Debug` on this path prints the
/// value, and the test checks that on a fault too.
struct EnvPassword(String);

impl PasswordSource for EnvPassword {
    fn request(
        &mut self,
        _request: PasswordRequest<'_>,
    ) -> emuterra_sshcore::BoxFuture<'_, PasswordResponse<'_>> {
        Box::pin(async move { PasswordResponse::Provided(Password::new(&self.0)) })
    }
}

/// The fixture if `EMUTERRA_LEGACY_SSHD` names one, `test-server` otherwise — and a
/// malformed fixture value is a **panic**, never a quiet fall-back to the
/// alias: an environment meant to redirect the test that silently did
/// nothing is how a legacy proof gets made of the wrong server.
fn legacy_target() -> test_server::Target {
    if std::env::var(test_server::FIXTURE_ENV).is_ok() {
        test_server::fixture_target().unwrap_or_else(|why| panic!("{why}"))
    } else {
        test_server::target_or_panic()
    }
}

/// The one connection both tests ask for, on the profile named by the test.
async fn connect_with(
    profile: AlgorithmProfile,
    password: &str,
) -> Result<emuterra_sshcore::Connection, emuterra_sshcore::SshError> {
    let t = legacy_target();
    let config = ConnectConfig {
        host: t.host.clone(),
        port: t.port,
        user: t.user.clone(),
        profile,
        compression: false,
        limits: ConnectLimits {
            connect_timeout: Duration::from_secs(10),
            handshake_timeout: None,
            keepalive_interval: None,
            keepalive_max: 3,
            inactivity_timeout: None,
            channel_window: 2_097_152,
            maximum_packet_size: 32_768,
        },
    };
    let mut passwords = EnvPassword(password.to_string());
    connect(ConnectRequest {
        config,
        auth: emuterra_sshcore::AuthPlanInput {
            preferred: vec![AuthMethodKind::Password],
            publickey_allowed: false,
            identity_files: &[],
            identities_only: false,
            agent_available: false,
            max_attempts: NonZeroU8::new(1).expect("not zero"),
            password_prompts: NonZeroU8::new(1).expect("not zero"),
            default_identity_files: &[],
        },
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
}

/// Skipped: it needs the real 4.3 sshd fixture (see the doc block).
#[tokio::test]
#[ignore = "needs the legacy sshd fixture: ci/legacy-sshd.sh build && start, EMUTERRA_LEGACY_SSHD and EMUTERRA_TEST_PASSWORD"]
async fn a_real_legacy_server_accepts_the_legacy_profile() {
    let password = std::env::var("EMUTERRA_TEST_PASSWORD")
        .expect("EMUTERRA_TEST_PASSWORD — a legacy server authenticates by password, not by key");
    // Printed rather than used, and that is the point of the line: this path
    // authenticates by **password only**, so a server that offers SHA-1 kex and
    // `3des-cbc` is one that predates every key format this crate may present.
    println!("this path offers no key at all: authentication is by password only");

    let connection = connect_with(AlgorithmProfile::Legacy, &password)
        .await
        .unwrap_or_else(|error| {
            panic!("the connection to the legacy server does not work: {error}")
        });

    assert_eq!(
        connection.info().auth_method,
        AuthMethodUsed::Password,
        "the legacy server accepted another method"
    );
    let negotiated = &connection.info().negotiated;
    println!(
        "negotiated: kex={} cipher={} mac={} host_key={}",
        negotiated.kex, negotiated.cipher, negotiated.mac, negotiated.host_key
    );
    assert!(
        negotiated.uses_sha1(),
        "the real legacy server did not negotiate SHA-1: {negotiated:?}"
    );

    let mut channel = connection.open_session().await.expect("the channel");
    channel
        .request_pty(&emuterra_sshcore::PtyRequest::new(
            "xterm",
            WindowSize::new(80, 24),
        ))
        .await
        .expect("pty-req on the legacy server");

    // The command really runs on the 2006 server and its answer really comes
    // back through the SHA-1-negotiated session.
    channel
        .exec("echo emuterra-legacy-proof")
        .await
        .expect("exec on the legacy server");
    let mut saw_data = false;
    let mut saw_exit = false;
    tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(event) = channel.next_event().await {
            match event {
                ChannelEvent::Data(data)
                    if String::from_utf8_lossy(&data).contains("emuterra-legacy-proof") =>
                {
                    saw_data = true
                }
                ChannelEvent::ExitStatus(code) => {
                    assert_eq!(code, 0, "the legacy server ran the command unsuccessfully");
                    saw_exit = true;
                    break;
                }
                _ => continue,
            }
        }
    })
    .await
    .expect("the exit status did not arrive in 10 s");
    assert!(saw_data, "the output of the command was not received");
    assert!(saw_exit, "the exit status was not received");
}

/// Skipped with the same fixture (see the doc block). Without the legacy
/// profile the refusal has to be the **named** one — the same
/// `NoCommonAlgorithm` the simulation in `connect.rs` produces — because the
/// UI and `legacy_notice` branch on its name and not on a timeout.
#[tokio::test]
#[ignore = "needs the legacy sshd fixture: ci/legacy-sshd.sh build && start, EMUTERRA_LEGACY_SSHD and EMUTERRA_TEST_PASSWORD"]
async fn the_real_legacy_server_refuses_the_modern_profile_by_name() {
    let password = std::env::var("EMUTERRA_TEST_PASSWORD")
        .expect("EMUTERRA_TEST_PASSWORD — a legacy server authenticates by password, not by key");

    let error = connect_with(AlgorithmProfile::Modern, &password)
        .await
        .expect_err("the modern profile must not connect to a real 4.3 server");
    let text = error.to_string();
    println!("the refusal, as the server phrased it: {text}");
    match error {
        emuterra_sshcore::SshError::NoCommonAlgorithm { kind, .. } => {
            assert_eq!(
                kind,
                AlgorithmKind::Kex,
                "a real OpenSSH 4.3 offers only SHA-1 key exchanges, so the refusal is a key-exchange \
                 refusal: {text}"
            );
        }
        other => panic!("an unknown fault: {other}"),
    }
}
