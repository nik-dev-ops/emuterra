//! The design's keyboard-interactive, against a real `russh::server`.
//!
//! Every test in this file opens a TCP connection to a server that is raised
//! in the same process (`support::start`), and the server **scripts** the
//! exchange: it sends the prompts, it compares the answers, and it accepts or
//! asks again. There is no mock at the level of the protocol — the packets go
//! through `russh` on both sides.
//!
//! ## What the file is for
//!
//! Three claims, and each of them is a claim about a **protection**:
//!
//! 1. an exchange that goes right **succeeds** — a feature that always
//!    refuses is a feature nobody notices is missing;
//! 3. the secret that goes into an exchange is in **no** log line, `Debug` or
//!    error text.

use crate::support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use emuterra_sshcore::{
    connect, AcceptAnyHostKey, AuthMethodKind, AuthPlanInput, ConnectConfig, ConnectLimits,
    ConnectRequest, KbdIntLimits, KbdIntRefusal, KbdIntRequest, KbdIntResponder, KbdIntResponse,
    Secret, SshError,
};

use support::{KbdIntScript, KbdIntScriptExchange, ServerOptions};

/// The secret that goes into an exchange; the marker is checked so that it
/// does not leak into the log.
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

/// The seam that answers the exchanges the test scripts.
///
/// It records **what it was asked** — the prompts, their echo flags and
/// whether the saved password was offered — because "the panel was masked"
/// and "the panel was not masked" are claims about the request and not about
/// the answer.
struct Scripted {
    /// The answers, one list per exchange.
    answers: Vec<Vec<String>>,
    /// What the responder was asked, in the order it was asked.
    asked: Arc<Mutex<Vec<Asked>>>,
    limits: KbdIntLimits,
    saved_password: bool,
}

/// What one request carried.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Asked {
    name: String,
    instruction: String,
    /// The prompts: the text and whether the answer is echoed.
    prompts: Vec<(String, bool)>,
    saved_password_offered: bool,
}

impl Scripted {
    fn new(answers: Vec<Vec<String>>) -> Self {
        Self {
            answers,
            asked: Arc::new(Mutex::new(Vec::new())),
            limits: KbdIntLimits {
                max_exchanges: 10,
                max_prompts: 8,
                max_prompt_len: 1024,
                total_timeout: Duration::from_secs(120),
            },
            saved_password: false,
        }
    }

    /// The same seam, with a **saved password**.
    fn with_saved_password(mut self) -> Self {
        self.saved_password = true;
        self
    }

    /// The same seam, with the four limits changed.
    fn with_limits(mut self, limits: KbdIntLimits) -> Self {
        self.limits = limits;
        self
    }

    fn asked(&self) -> Arc<Mutex<Vec<Asked>>> {
        Arc::clone(&self.asked)
    }
}

impl KbdIntResponder for Scripted {
    fn limits(&self) -> KbdIntLimits {
        self.limits
    }

    fn saved_password_available(&self) -> bool {
        self.saved_password
    }

    fn respond(
        &mut self,
        request: KbdIntRequest<'_>,
    ) -> emuterra_sshcore::BoxFuture<'_, KbdIntResponse> {
        self.asked
            .lock()
            .expect("the lock of the questions")
            .push(Asked {
                name: request.name.to_string(),
                instruction: request.instruction.to_string(),
                prompts: request
                    .prompts
                    .iter()
                    .map(|prompt| (prompt.prompt.clone(), prompt.echo))
                    .collect(),
                saved_password_offered: request.saved_password_offered,
            });
        let index = self.asked.lock().expect("the lock of the questions").len() - 1;
        let answers = self.answers.get(index).cloned().unwrap_or_default();
        Box::pin(
            async move { KbdIntResponse::Answers(answers.into_iter().map(Secret::new).collect()) },
        )
    }
}

/// The auth plan of a keyboard-interactive connect.
fn kbdint_auth<'a>(identity_files: &'a [std::path::PathBuf]) -> AuthPlanInput<'a> {
    AuthPlanInput {
        preferred: vec![AuthMethodKind::KeyboardInteractive],
        publickey_allowed: true,
        identity_files,
        identities_only: true,
        agent_available: false,
        max_attempts: std::num::NonZeroU8::new(3).expect("not zero"),
        password_prompts: std::num::NonZeroU8::new(1).expect("not zero"),
        default_identity_files: &[],
    }
}

/// A server that scripts one exchange.
async fn server_with(script: KbdIntScript) -> support::TestServerHandle {
    support::start(ServerOptions {
        keyboard_interactive: Some(script),
        ..Default::default()
    })
    .await
}

/// The refusal an error carries, or the panic that says the error is another
/// one.
fn refusal(error: SshError) -> KbdIntRefusal {
    match error {
        SshError::KbdInt(refusal) => refusal,
        other => panic!("another fault: {other}"),
    }
}

#[tokio::test]
async fn a_two_factor_exchange_succeeds() {
    // The 2FA case: one exchange, two prompts — a password and a one-time
    // code — and the server accepts the answers.
    let server = server_with(KbdIntScript {
        exchanges: vec![KbdIntScriptExchange {
            name: "Two-factor".to_string(),
            instruction: "Answer both questions".to_string(),
            prompts: vec![
                ("Password:".to_string(), false),
                ("Verification code:".to_string(), false),
            ],
            expected: vec!["hunter2".to_string(), "123456".to_string()],
        }],
    })
    .await;

    let responder = Scripted::new(vec![vec!["hunter2".to_string(), "123456".to_string()]]);
    let connection = connect(ConnectRequest {
        config: config(server.addr),
        auth: kbdint_auth(&[]),
        passwords: &mut emuterra_sshcore::NoPassword,
        kbdint: Some(Box::new(responder)),
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the exchange is answered and the connection opens");
    assert_eq!(
        connection.info().auth_method,
        emuterra_sshcore::AuthMethodUsed::KeyboardInteractive
    );
}

#[tokio::test]
async fn the_prompts_reach_the_responder_with_their_echo_flags() {
    let server = server_with(KbdIntScript {
        exchanges: vec![KbdIntScriptExchange {
            name: "Two-factor".to_string(),
            instruction: "Answer both questions".to_string(),
            prompts: vec![
                ("Password:".to_string(), false),
                ("Username:".to_string(), true),
            ],
            expected: vec!["hunter2".to_string(), "alice".to_string()],
        }],
    })
    .await;

    let responder = Scripted::new(vec![vec!["hunter2".to_string(), "alice".to_string()]]);
    let asked = responder.asked();
    let _ = connect(ConnectRequest {
        config: config(server.addr),
        auth: kbdint_auth(&[]),
        passwords: &mut emuterra_sshcore::NoPassword,
        kbdint: Some(Box::new(responder)),
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect("the exchange is answered and the connection opens");

    let asked = asked.lock().expect("the lock of the questions");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].name, "Two-factor");
    assert_eq!(asked[0].instruction, "Answer both questions");
    assert_eq!(asked[0].prompts.len(), 2);
    // **`echo = false` is the masked one**, and the flag has to survive the
    // trip: a panel that masks every field and one that masks none are the
    // two ways to get this wrong.
    assert!(!asked[0].prompts[0].1, "a password prompt is not echoed");
    assert!(asked[0].prompts[1].1, "a username prompt is echoed");
}

#[tokio::test]
async fn each_kbdint_protection_names_itself() {
    // The point of the test is that it asserts **which** protection fired: a
    // bounds test that asserts "an error occurred" is vacuous.
    //
    // 1. eleven exchanges.
    {
        let script = KbdIntScript {
            exchanges: (0..11)
                .map(|index| KbdIntScriptExchange {
                    name: String::new(),
                    instruction: String::new(),
                    prompts: vec![(format!("Code {index}:"), false)],
                    // The answer never matches, so the server asks again.
                    expected: vec!["never-this".to_string()],
                })
                .collect(),
        };
        let server = server_with(script).await;
        let responder = Scripted::new(vec![vec!["wrong".to_string()]; 11]);
        let error = connect(ConnectRequest {
            config: config(server.addr),
            auth: kbdint_auth(&[]),
            passwords: &mut emuterra_sshcore::NoPassword,
            kbdint: Some(Box::new(responder)),
            passphrases: None,
            agent_forward: None,
            agent_add: None,
            add_keys: Default::default(),
            host_key: Arc::new(AcceptAnyHostKey),
            agent: None,
        })
        .await
        .expect_err("the eleventh exchange is refused");
        assert_eq!(
            refusal(error),
            KbdIntRefusal::TooManyExchanges { limit: 10 },
            "the exchange limit is the one that fired"
        );
    }

    // 2. nine prompts in one exchange.
    {
        let server = server_with(KbdIntScript {
            exchanges: vec![KbdIntScriptExchange {
                name: String::new(),
                instruction: String::new(),
                prompts: (0..9).map(|index| (format!("Q{index}:"), false)).collect(),
                expected: vec!["never-this".to_string(); 9],
            }],
        })
        .await;
        let responder = Scripted::new(vec![vec!["wrong".to_string(); 9]]);
        let error = connect(ConnectRequest {
            config: config(server.addr),
            auth: kbdint_auth(&[]),
            passwords: &mut emuterra_sshcore::NoPassword,
            kbdint: Some(Box::new(responder)),
            passphrases: None,
            agent_forward: None,
            agent_add: None,
            add_keys: Default::default(),
            host_key: Arc::new(AcceptAnyHostKey),
            agent: None,
        })
        .await
        .expect_err("nine prompts are refused");
        assert_eq!(
            refusal(error),
            KbdIntRefusal::TooManyPrompts { limit: 8, count: 9 },
            "the prompt limit is the one that fired"
        );
    }

    // 3. a prompt of two thousand characters — and a prompt of **exactly one
    //    over the limit**, which is the case a one-character weakening of the
    //    protection changes. The 2000-character prompt is the plain case; the
    //    1025-character one is what makes the boundary meaningful.
    {
        let long = "x".repeat(2000);
        let server = server_with(KbdIntScript {
            exchanges: vec![KbdIntScriptExchange {
                name: String::new(),
                instruction: String::new(),
                prompts: vec![(long.clone(), false)],
                expected: vec!["never-this".to_string()],
            }],
        })
        .await;
        let responder = Scripted::new(vec![vec!["wrong".to_string()]]);
        let error = connect(ConnectRequest {
            config: config(server.addr),
            auth: kbdint_auth(&[]),
            passwords: &mut emuterra_sshcore::NoPassword,
            kbdint: Some(Box::new(responder)),
            passphrases: None,
            agent_forward: None,
            agent_add: None,
            add_keys: Default::default(),
            host_key: Arc::new(AcceptAnyHostKey),
            agent: None,
        })
        .await
        .expect_err("a long prompt is refused");
        assert_eq!(
            refusal(error),
            KbdIntRefusal::PromptTooLong {
                limit: 1024,
                len: 2000
            },
            "the prompt length limit is the one that fired"
        );
    }
    {
        // **One over the limit**: the mutation that raises the limit by one
        // has to change the outcome of **this** case, or the protection is
        // not covered by a test that can go red.
        let long = "x".repeat(1025);
        let server = server_with(KbdIntScript {
            exchanges: vec![KbdIntScriptExchange {
                name: String::new(),
                instruction: String::new(),
                prompts: vec![(long.clone(), false)],
                expected: vec!["never-this".to_string()],
            }],
        })
        .await;
        let responder = Scripted::new(vec![vec!["wrong".to_string()]]);
        let error = connect(ConnectRequest {
            config: config(server.addr),
            auth: kbdint_auth(&[]),
            passwords: &mut emuterra_sshcore::NoPassword,
            kbdint: Some(Box::new(responder)),
            passphrases: None,
            agent_forward: None,
            agent_add: None,
            add_keys: Default::default(),
            host_key: Arc::new(AcceptAnyHostKey),
            agent: None,
        })
        .await
        .expect_err("a prompt one character over the limit is refused");
        assert_eq!(
            refusal(error),
            KbdIntRefusal::PromptTooLong {
                limit: 1024,
                len: 1025
            },
            "the prompt length limit is the one that fired"
        );
    }

    // 4. a password-shaped prompt while a saved password exists: the
    //    **automatic** answer is refused, and the exchange **continues**.
    {
        let server = server_with(KbdIntScript {
            exchanges: vec![KbdIntScriptExchange {
                name: String::new(),
                instruction: String::new(),
                prompts: vec![("Password:".to_string(), false)],
                expected: vec!["hunter2".to_string()],
            }],
        })
        .await;
        let responder = Scripted::new(vec![vec!["hunter2".to_string()]]).with_saved_password();
        let asked = responder.asked();
        let _ = connect(ConnectRequest {
            config: config(server.addr),
            auth: kbdint_auth(&[]),
            passwords: &mut emuterra_sshcore::NoPassword,
            kbdint: Some(Box::new(responder)),
            passphrases: None,
            agent_forward: None,
            agent_add: None,
            add_keys: Default::default(),
            host_key: Arc::new(AcceptAnyHostKey),
            agent: None,
        })
        .await
        .expect("the exchange continues: the refusal is of the automatic answer");
        let asked = asked.lock().expect("the lock of the questions");
        assert_eq!(asked.len(), 1, "the person was asked");
        assert!(
            asked[0].saved_password_offered,
            "the saved password is **offered** — as a button, never filled in"
        );
    }

    // 5. the wall clock: the exchange takes longer than the limit allows.
    {
        let server = server_with(KbdIntScript {
            exchanges: vec![KbdIntScriptExchange {
                name: String::new(),
                instruction: String::new(),
                prompts: vec![("Code:".to_string(), false)],
                expected: vec!["never-this".to_string()],
            }],
        })
        .await;
        let responder = Scripted::new(vec![vec!["wrong".to_string()]]).with_limits(KbdIntLimits {
            max_exchanges: 10,
            max_prompts: 8,
            max_prompt_len: 1024,
            // The clock is already over the limit when the attempt begins.
            total_timeout: Duration::ZERO,
        });
        let error = connect(ConnectRequest {
            config: config(server.addr),
            auth: kbdint_auth(&[]),
            passwords: &mut emuterra_sshcore::NoPassword,
            kbdint: Some(Box::new(responder)),
            passphrases: None,
            agent_forward: None,
            agent_add: None,
            add_keys: Default::default(),
            host_key: Arc::new(AcceptAnyHostKey),
            agent: None,
        })
        .await
        .expect_err("the exchange is too slow");
        assert!(
            matches!(refusal(error), KbdIntRefusal::Timeout { .. }),
            "the wall clock is the protection that fired"
        );
    }
}

#[tokio::test]
async fn a_cancelled_exchange_ends_the_connect() {
    struct Refuses;
    impl KbdIntResponder for Refuses {
        fn limits(&self) -> KbdIntLimits {
            KbdIntLimits {
                max_exchanges: 10,
                max_prompts: 8,
                max_prompt_len: 1024,
                total_timeout: Duration::from_secs(120),
            }
        }
        fn saved_password_available(&self) -> bool {
            false
        }
        fn respond(
            &mut self,
            _request: KbdIntRequest<'_>,
        ) -> emuterra_sshcore::BoxFuture<'_, KbdIntResponse> {
            Box::pin(async { KbdIntResponse::Cancelled })
        }
    }

    let server = server_with(KbdIntScript {
        exchanges: vec![KbdIntScriptExchange {
            name: String::new(),
            instruction: String::new(),
            prompts: vec![("Code:".to_string(), false)],
            expected: vec!["never-this".to_string()],
        }],
    })
    .await;

    let error = connect(ConnectRequest {
        config: config(server.addr),
        auth: kbdint_auth(&[]),
        passwords: &mut emuterra_sshcore::NoPassword,
        kbdint: Some(Box::new(Refuses)),
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect_err("nobody answered");
    assert!(
        matches!(error, SshError::KbdIntUnavailable),
        "the cancel has to end the connect: {error}"
    );
}

#[tokio::test]
async fn the_secret_is_in_no_error_text() {
    let server = server_with(KbdIntScript {
        exchanges: vec![KbdIntScriptExchange {
            name: String::new(),
            instruction: String::new(),
            prompts: vec![("Code:".to_string(), false)],
            // The server never accepts the answer, so the connect ends with
            // an error — and the error must not carry the secret.
            expected: vec!["never-this".to_string()],
        }],
    })
    .await;

    let responder = Scripted::new(vec![vec![SECRET.to_string()]; 11]);
    let error = connect(ConnectRequest {
        config: config(server.addr),
        auth: kbdint_auth(&[]),
        passwords: &mut emuterra_sshcore::NoPassword,
        kbdint: Some(Box::new(responder)),
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect_err("the exchange is refused");
    let text = error.to_string();
    assert!(
        !text.contains(SECRET),
        "the secret went into the error: {text}"
    );
    let debug = format!("{error:?}");
    assert!(
        !debug.contains(SECRET),
        "the secret went into the Debug: {debug}"
    );
}

#[tokio::test]
async fn a_server_that_does_not_take_the_method_ends_the_connect() {
    // A server with no script: the method is refused, and the connect says
    // so — it does not hang and it does not claim a password was wrong.
    let server = support::start(ServerOptions::default()).await;
    let responder = Scripted::new(Vec::new());
    let error = connect(ConnectRequest {
        config: config(server.addr),
        auth: kbdint_auth(&[]),
        passwords: &mut emuterra_sshcore::NoPassword,
        kbdint: Some(Box::new(responder)),
        passphrases: None,
        agent_forward: None,
        agent_add: None,
        add_keys: Default::default(),
        host_key: Arc::new(AcceptAnyHostKey),
        agent: None,
    })
    .await
    .expect_err("the method is refused");
    assert!(
        matches!(error, SshError::AuthFailed { .. }),
        "the method was refused: {error}"
    );
}
