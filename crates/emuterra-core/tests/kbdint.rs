//! The design's keyboard-interactive in the GUI-free layer.
//!
//! ## What is measured here
//!
//! 1. **The second hop of a chain answers a keyboard-interactive question** —
//!    every hop authenticates through the same loop, so a 2FA prompt on the
//!    *target* of a `ProxyJump` chain has to work.
//! 2. **`KbdInteractiveDevices` is ignored** — a config that names it resolves
//!    exactly like a config that does not.
//! 3. **The answer is in no log line** — the marker convention of
//!    `crates/emuterra-secrets/tests/no_leak.rs`, with a **positive control**,
//!    because a log test that reads an empty buffer proves nothing.
//!
//! Every address is the loopback and every host name is an example. The
//! fixture's **own** helpers are used for the keys, so this file names no
//! `russh` type — `emuterra-core` must not depend on `russh`.

use std::fmt::Write as _;
use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;

mod support;

use emuterra_core::chain::{Hop, HopProvider};
use emuterra_core::host_key::{HostKeyDecider, KnownHostsVerifier};
use emuterra_core::{connect_chain, WindowSize};
use emuterra_sshconf::chain::{validate_chain, ConfigResolver};
use emuterra_sshconf::{resolve_with, ResolvedHost};
use emuterra_sshcore::test_support::{
    ed25519_key, public_key_line, spawn, KbdIntScript, KbdIntScriptExchange, ServerOptions,
};
use emuterra_sshcore::{KbdIntLimits, KbdIntRequest, KbdIntResponder, KbdIntResponse, NoPassword};
use support::{config_value, load, read_greeting, Decider, TempDir, GREETING};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The secret that goes into an exchange.
const SECRET: &str = "MARKER-SECRET-123";

/// The prompts of one question: the text and whether the answer is echoed.
type Asked = Vec<(String, bool)>;

/// The questions the responder was asked, in order.
type Questions = Arc<Mutex<Vec<Asked>>>;

/// The responder that answers the question with a fixed answer.
///
/// It records **what it was asked**, because "the question reached the hop"
/// and "the question reached the hop **with the prompts the server sent**"
/// are two different claims.
struct Answers {
    answers: Vec<String>,
    asked: Questions,
    limits: KbdIntLimits,
}

impl Answers {
    fn new(answers: &[&str]) -> Self {
        Self {
            answers: answers.iter().map(|answer| (*answer).to_string()).collect(),
            asked: Arc::new(Mutex::new(Vec::new())),
            limits: KbdIntLimits {
                max_exchanges: 10,
                max_prompts: 8,
                max_prompt_len: 1024,
                total_timeout: Duration::from_secs(120),
            },
        }
    }

    fn asked(&self) -> Questions {
        Arc::clone(&self.asked)
    }
}

impl KbdIntResponder for Answers {
    fn limits(&self) -> KbdIntLimits {
        self.limits
    }

    fn saved_password_available(&self) -> bool {
        false
    }

    fn respond(
        &mut self,
        request: KbdIntRequest<'_>,
    ) -> emuterra_sshcore::BoxFuture<'_, KbdIntResponse> {
        self.asked.lock().expect("the lock of the questions").push(
            request
                .prompts
                .iter()
                .map(|prompt| (prompt.prompt.clone(), prompt.echo))
                .collect(),
        );
        let answers = self.answers.clone();
        Box::pin(async move {
            KbdIntResponse::Answers(
                answers
                    .into_iter()
                    .map(emuterra_sshcore::Secret::new)
                    .collect(),
            )
        })
    }
}

/// The provider: the **target** answers a keyboard-interactive question and
/// the hop authenticates with its key.
struct KbdIntProvider {
    decider: Arc<dyn HostKeyDecider>,
    answers: Arc<Mutex<Answers>>,
}

impl HopProvider for KbdIntProvider {
    fn hop(&self, hop: &ResolvedHost) -> Hop {
        Hop {
            passphrases: None,
            agent_forward: None,
            agent_add: None,
            add_keys: emuterra_sshcore::AddKeysPolicy::No,
            host_key: Arc::new(KnownHostsVerifier::new(
                hop,
                true,
                Arc::clone(&self.decider),
            )),
            passwords: Box::new(NoPassword),
            // **Every hop** gets its own responder: the hop is a different
            // host, and a question on the target is not a question on the
            // hop.
            kbdint: Some(Box::new(
                self.answers
                    .lock()
                    .expect("the lock of the answers")
                    .clone_responder(),
            )),
            outcome: None,
        }
    }
}

impl Answers {
    /// A copy of the responder, with the same answers.
    ///
    /// The provider is asked for a hop **by value**, and the responder has to
    /// be fresh for every hop — the same host asked twice must not see the
    /// first hop's answers.
    fn clone_responder(&self) -> Answers {
        Answers {
            answers: self.answers.clone(),
            asked: Arc::clone(&self.asked),
            limits: self.limits,
        }
    }
}

/// The second hop of a chain answers a keyboard-interactive question.
///
/// The chain is a **real** one: two fixture servers on the loopback, the hop's
/// key exchange, and the target's question travelling through the hop's
/// `direct-tcpip` channel.
#[test]
fn the_second_hop_answers_a_keyboard_interactive_question() {
    let runtime = Runtime::new().expect("a runtime");
    let dir = TempDir::new("kbdint-chain");

    // The client key, and the identity file the config names.
    let user_key = ed25519_key();
    let identity = dir.path("id_ed25519");
    emuterra_sshcore::test_support::write_private_key(&identity, &user_key)
        .expect("the identity file is written");

    // The **hop**: a key server, like every other hop.
    let hop_key = ed25519_key();
    let hop = runtime.block_on(async {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("a listener on the loopback");
        spawn(
            ServerOptions {
                host_key: hop_key.clone(),
                authorized_keys: vec![user_key.public_key().clone()],
                greeting: Some(GREETING.to_string()),
                ..Default::default()
            },
            listener,
        )
        .await
    });

    // The **target**: it asks a keyboard-interactive question and takes
    // nothing else. The list of methods it accepts says so, and the client
    // uses it: a method the server does not take is not tried at all.
    let target_key = ed25519_key();
    let target = runtime.block_on(async {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("a listener on the loopback");
        spawn(
            ServerOptions {
                host_key: target_key.clone(),
                keyboard_interactive: Some(KbdIntScript {
                    exchanges: vec![KbdIntScriptExchange {
                        name: "Two-factor".to_string(),
                        instruction: "Answer the question".to_string(),
                        prompts: vec![("Verification code:".to_string(), false)],
                        expected: vec!["123456".to_string()],
                    }],
                }),
                supported_methods: Some(vec!["keyboard-interactive"]),
                greeting: Some(GREETING.to_string()),
                ..Default::default()
            },
            listener,
        )
        .await
    });

    let known_hosts = dir.path("known_hosts");
    fs::write(
        &known_hosts,
        format!(
            "[127.0.0.1]:{} {}\n[127.0.0.1]:{} {}\n",
            hop.addr.port(),
            public_key_line(&hop_key).expect("the hop key is written"),
            target.addr.port(),
            public_key_line(&target_key).expect("the target key is written"),
        ),
    )
    .expect("the store is written");

    let config = dir.path("config");
    fs::write(
        &config,
        format!(
            "Host hop\n    HostName 127.0.0.1\n    Port {hop_port}\n    User tester\n    \
             IdentityFile {identity}\n    UserKnownHostsFile {known_hosts}\n    \
             IdentitiesOnly yes\n    StrictHostKeyChecking ask\n    \
             PreferredAuthentications publickey\n\
             Host target\n    HostName 127.0.0.1\n    Port {target_port}\n    User tester\n    \
             ProxyJump hop\n    IdentityFile {identity}\n    \
             UserKnownHostsFile {known_hosts}\n    IdentitiesOnly yes\n    \
             StrictHostKeyChecking ask\n    PreferredAuthentications keyboard-interactive\n",
            hop_port = hop.addr.port(),
            target_port = target.addr.port(),
            identity = config_value(&identity),
            known_hosts = config_value(&known_hosts),
        ),
    )
    .expect("the config is written");

    let (parsed, opts) = load(&config);
    let resolver = ConfigResolver::new(parsed.clone(), opts.clone());
    let resolved = resolve_with(&parsed, "target", &opts);
    let chain = validate_chain(&resolved, &resolver, 5).expect("the chain is valid");
    assert_eq!(chain.len(), 2, "the chain is the hop and the target");

    let answers = Arc::new(Mutex::new(Answers::new(&["123456"])));
    let asked = answers.lock().expect("the lock of the answers").asked();
    let provider = Arc::new(KbdIntProvider {
        decider: Arc::new(Decider),
        answers,
    });

    let mut session =
        connect_chain(chain, WindowSize::default(), provider).expect("the chain connects");
    let text = read_greeting(&mut session);
    assert!(
        text.contains(GREETING),
        "the target's greeting must arrive through the hop: {text:?}"
    );
    let asked = asked.lock().expect("the lock of the questions");
    assert_eq!(
        asked.len(),
        1,
        "the target asked exactly one question: {asked:?}"
    );
    assert_eq!(asked[0].len(), 1);
    assert_eq!(asked[0][0].0, "Verification code:");
    assert!(
        !asked[0][0].1,
        "a one-time code is not echoed — the panel masks it"
    );
}

/// The design rule 5: `KbdInteractiveDevices` is **ignored**.
/// `KbdInteractiveDevices` is **ignored**.
///
/// The OpenSSH default supports every device, and the directive is not read:
/// a config that names it must resolve exactly like a config that does not.
#[test]
fn kbd_interactive_devices_is_ignored() {
    let dir = TempDir::new("devices");
    let without = dir.path("without");
    let with = dir.path("with");
    fs::write(
        &without,
        "Host a\n    HostName 192.0.2.10\n    User tester\n    Port 2222\n",
    )
    .expect("the config is written");
    fs::write(
        &with,
        "Host a\n    HostName 192.0.2.10\n    User tester\n    Port 2222\n    \
         KbdInteractiveDevices pam,otp\n",
    )
    .expect("the config is written");

    let (parsed_without, opts) = load(&without);
    let (parsed_with, _) = load(&with);
    let a = resolve_with(&parsed_without, "a", &opts);
    let b = resolve_with(&parsed_with, "a", &opts);
    assert_eq!(
        a.hostname, b.hostname,
        "the directive must not change the host"
    );
    assert_eq!(a.port, b.port, "the directive must not change the port");
    assert_eq!(a.user, b.user, "the directive must not change the user");
    assert_eq!(
        a.kbd_interactive_auth, b.kbd_interactive_auth,
        "the directive must not change whether the method is allowed"
    );
}

/// The subscriber that catches every field, without `tracing-subscriber`.
///
/// The property proven here is not the output of some formatter but the
/// **catching of the fields** — `?value` always ends up in
/// `Visit::record_debug`, and that is the point at which the `Debug` of a
/// secret becomes `«redacted»`.
struct Collector {
    output: Arc<Mutex<String>>,
}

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
        let mut buffer = self.output.lock().expect("the lock of the output");
        event.record(&mut visitor(&mut buffer));
        buffer.push('\n');
    }

    fn enter(&self, _span: &tracing::Id) {}

    fn exit(&self, _span: &tracing::Id) {}
}

/// The visitor of the fields: every field is written as `name=value`, through
/// `Debug` — the same format as the production `fmt` subscriber.
fn visitor(output: &mut String) -> impl tracing::field::Visit + '_ {
    move |field: &tracing::field::Field, value: &dyn std::fmt::Debug| {
        let _ = write!(output, "{}={:?} ", field.name(), value);
    }
}

/// The answer is in no log line.
///
/// The **positive control** is in the same test: the buffer has to contain
/// something, or the test would pass with a subscriber that caught nothing.
#[test]
fn the_answer_is_in_no_log_line() {
    let output = Arc::new(Mutex::new(String::new()));
    let collector = Collector {
        output: Arc::clone(&output),
    };
    // The **global** default, and then the interest cache is rebuilt: the
    // `tracing` macro caches "is anybody interested" per callsite, and a
    // callsite that was already registered would keep the answer it was
    // given the first time.
    let _ = tracing::subscriber::set_global_default(collector);
    tracing::callsite::rebuild_interest_cache();

    // The **positive control**: a line that must be caught.
    tracing::warn!(control = "the control line");
    let caught = output.lock().expect("the lock of the output").clone();
    assert!(
        caught.contains("the control line"),
        "the subscriber caught nothing, so the rest of the test would pass for the \
         wrong reason: {caught:?}"
    );

    // The answer to a keyboard-interactive question.
    let marker = emuterra_secrets::Secret::new(SECRET);
    let answer = emuterra_core::kbdint::KbdIntAnswer::Given {
        answers: vec![marker],
        use_saved: false,
        remember: false,
    };
    tracing::warn!(answer = ?answer);
    let caught = output.lock().expect("the lock of the output").clone();
    assert!(
        !caught.contains(SECRET),
        "the answer went into the log: {caught}"
    );
}

/// The answer is in no `Debug` and in no error text.
#[test]
fn the_answer_is_in_no_debug_and_in_no_error() {
    let answer = emuterra_core::kbdint::KbdIntAnswer::Given {
        answers: vec![emuterra_secrets::Secret::new(SECRET)],
        use_saved: false,
        // **Ticked**, so the `Debug` that carries the flags is tested with the one
        // field that could have made a second leak: a word about the choice, and not
        // the answer.
        remember: true,
    };
    let text = format!("{answer:?}");
    assert!(
        !text.contains(SECRET),
        "the answer went through Debug: {text}"
    );
    assert!(text.contains("«redacted»"), "{text}");

    let refusal = emuterra_sshcore::KbdIntRefusal::LooksLikePassword {
        prompt: "Password:".to_string(),
    };
    let text = refusal.to_string();
    assert!(
        !text.contains(SECRET),
        "the secret went into the refusal: {text}"
    );
}

// ---------------------------------------------------------------------------
// The order of the methods
// ---------------------------------------------------------------------------

/// The password the fixture's server takes.
const PASSWORD: &str = "the-secret-password";

/// The password source: it **records that it was asked** and answers.
///
/// The recording is the point: "the password was never asked" is a claim
/// about what the person was interrupted with, and a source that only
/// answered would make it unprovable.
struct Recorder {
    /// How many times a password was asked for.
    asked: Arc<Mutex<usize>>,
}

impl Recorder {
    fn new() -> Self {
        Self {
            asked: Arc::new(Mutex::new(0)),
        }
    }
}

impl emuterra_sshcore::PasswordSource for Recorder {
    fn request(
        &mut self,
        _request: emuterra_sshcore::PasswordRequest<'_>,
    ) -> emuterra_sshcore::BoxFuture<'_, emuterra_sshcore::PasswordResponse<'_>> {
        *self.asked.lock().expect("the lock of the count") += 1;
        Box::pin(async {
            emuterra_sshcore::PasswordResponse::Provided(emuterra_sshcore::Password::new(PASSWORD))
        })
    }
}

/// The fixture of the order tests: a server that takes **both** methods, a
/// config that says `preferred` (or says nothing at all), and the files the
/// connect needs.
///
/// ## Why the server takes both methods
///
/// Because the order is the **only** thing the test measures: a server that
/// took one method would make the order invisible — the engine skips a
/// method the server's own list does not contain.
fn order_fixture(
    tag: &str,
    preferred: Option<&str>,
) -> (
    TempDir,
    Runtime,
    emuterra_sshcore::test_support::TestServerHandle,
    std::path::PathBuf,
) {
    let dir = TempDir::new(tag);
    let runtime = Runtime::new().expect("a runtime");

    let host_key = ed25519_key();
    let listener = runtime.block_on(async {
        TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("a listener on the loopback")
    });
    let port = listener.local_addr().expect("the address").port();
    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key: host_key.clone(),
            // The server takes **both** methods.
            password: Some(PASSWORD.to_string()),
            keyboard_interactive: Some(KbdIntScript {
                exchanges: vec![KbdIntScriptExchange {
                    name: "Two-factor".to_string(),
                    instruction: "Answer the question".to_string(),
                    prompts: vec![("Verification code:".to_string(), false)],
                    expected: vec!["123456".to_string()],
                }],
            }),
            supported_methods: Some(vec!["keyboard-interactive", "password"]),
            greeting: Some(GREETING.to_string()),
            ..Default::default()
        },
        listener,
    ));

    let known_hosts = dir.path("known_hosts");
    fs::write(
        &known_hosts,
        format!(
            "[127.0.0.1]:{port} {}\n",
            public_key_line(&host_key).expect("the host key is written")
        ),
    )
    .expect("the store is written");

    let preferred_line = match preferred {
        Some(value) => format!("    PreferredAuthentications {value}\n"),
        None => String::new(),
    };
    let config = dir.path("config");
    fs::write(
        &config,
        format!(
            "Host target\n    HostName 127.0.0.1\n    Port {port}\n    User tester\n    \
             UserKnownHostsFile {known_hosts}\n    StrictHostKeyChecking ask\n{preferred_line}",
            known_hosts = config_value(&known_hosts),
        ),
    )
    .expect("the config is written");

    (dir, runtime, server, config)
}

/// The keyboard-interactive question comes **before** the password.
///
/// ## Why the order is measured and not read off a list
///
/// Because the order is a fact a person feels: on a two-factor server the
/// question the server asks must reach the screen **before** a password
/// attempt, or the attempt burns one of the `NumberOfPasswordPrompts` the
/// config allows — and a server that counts the wrong passwords can lock the
/// account before the challenge is asked.
///
/// `ssh(1)` documents the order as publickey, keyboard-interactive, password,
/// and the config of this host says nothing about the methods: the default
/// order is the one that is measured.
#[test]
fn the_keyboard_interactive_question_comes_before_the_password() {
    let (_dir, _runtime, _server, config) = order_fixture("order-default", None);
    let (parsed, opts) = load(&config);
    let resolved = resolve_with(&parsed, "target", &opts);

    let answers = Arc::new(Mutex::new(Answers::new(&["123456"])));
    let asked = answers.lock().expect("the lock of the answers").asked();
    let password = Recorder::new();
    let password_asked = Arc::clone(&password.asked);

    let mut session = emuterra_core::connect(
        &resolved,
        WindowSize::default(),
        Box::new(password),
        Arc::new(KnownHostsVerifier::new(&resolved, true, Arc::new(Decider))),
        Some(Box::new(
            answers
                .lock()
                .expect("the lock of the answers")
                .clone_responder(),
        )),
        emuterra_core::connect::ConnectOptions::default(),
    )
    .expect("the connect succeeds");

    let text = read_greeting(&mut session);
    assert!(text.contains(GREETING), "the greeting arrives: {text:?}");
    assert_eq!(
        asked.lock().expect("the lock of the questions").len(),
        1,
        "the server asked exactly one question"
    );
    assert_eq!(
        *password_asked.lock().expect("the lock of the count"),
        0,
        "the password must never be asked: the question the server asks comes first"
    );
}

/// The config's own order stands: a config that names the password **before**
/// the keyboard-interactive method gets the password first.
///
/// `ssh_config(5)`: `PreferredAuthentications` "specifies the order in which
/// the client should try authentication methods" — and the config's order is
/// the order, whatever `ssh(1)`'s default is.
#[test]
fn the_config_own_order_puts_the_password_first() {
    let (_dir, _runtime, _server, config) =
        order_fixture("order-config", Some("password,keyboard-interactive"));
    let (parsed, opts) = load(&config);
    let resolved = resolve_with(&parsed, "target", &opts);

    let answers = Arc::new(Mutex::new(Answers::new(&["123456"])));
    let asked = answers.lock().expect("the lock of the answers").asked();
    let password = Recorder::new();
    let password_asked = Arc::clone(&password.asked);

    let mut session = emuterra_core::connect(
        &resolved,
        WindowSize::default(),
        Box::new(password),
        Arc::new(KnownHostsVerifier::new(&resolved, true, Arc::new(Decider))),
        Some(Box::new(
            answers
                .lock()
                .expect("the lock of the answers")
                .clone_responder(),
        )),
        emuterra_core::connect::ConnectOptions::default(),
    )
    .expect("the connect succeeds");

    let text = read_greeting(&mut session);
    assert!(text.contains(GREETING), "the greeting arrives: {text:?}");
    assert_eq!(
        *password_asked.lock().expect("the lock of the count"),
        1,
        "the config's own order asks the password first"
    );
    assert_eq!(
        asked.lock().expect("the lock of the questions").len(),
        0,
        "the keyboard-interactive question must not be asked: the password came first"
    );
}
