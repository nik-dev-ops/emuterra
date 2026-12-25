//! This file is those steps as tests.
//!
//! ## The instrument is a **real server**, not a mocked seam
//!
//! The password source is asked by `emuterra-sshcore`'s authentication loop, and the
//! number of questions a person sees is a property of **the plan the loop builds** —
//! `NumberOfPasswordPrompts`, `PreferredAuthentications`, `PubkeyAuthentication` — and
//! not of the source. A test with a fake transport would prove that the source answers
//! correctly and nothing at all about how many times it is asked. So the fixture is
//! `emuterra_sshcore::test_support`: a real server on the loopback, a real key
//! exchange, a real password authentication.
//!
//! ## The `known_hosts` file is **pre-filled**, and that is the point
//!
//! "**never** is a password stored when `StrictHostKeyChecking` was confirmed only just
//! now in that session". The verifier sets that flag for every branch except a
//! **match** (`host_key.rs`), so a test that wants the password stored has to give the
//! verifier a host it already knows. Pre-filling the file is therefore not a
//! convenience — it is what makes "the password was stored" mean "the host was known
//! before the password was asked for".
//!
//! ## The store is a `MemoryStore`, and never the OS keyring
//!
//! The real keyring is a **side effect on the user's machine**: a test that wrote to it
//! would leave a password in somebody's credential store and would fail on a machine
//! with no store at all. `MemoryStore` is the same trait with the same key format
//! (`v1/{user}@{host}:{port}`), so what is proved here is the flow and the key, and the
//! OS store is proved by the product's own code path.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emuterra_core::host_key::{
    ChangedDecision, ChangedRequest, HostKeyDecider, KnownHostsVerifier, UnknownDecision,
    UnknownRequest,
};
use emuterra_core::known_hosts::KnownHosts;
use emuterra_core::password::{
    KeyringPasswordSource, PasswordAnswer, PasswordAsker, PasswordPolicy, PasswordQuestion,
    SessionCache,
};
use emuterra_core::WindowSize;
use emuterra_secrets::{MemoryStore, Secret, SecretKey, SecretStore};
use emuterra_sshcore::test_support::{ed25519_key, spawn, ServerOptions};
use emuterra_sshcore::HostKeyEntry;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The password the fixture server accepts.
const RIGHT: &str = "the-right-password";

/// A password that is **not** the one the server accepts.
const WRONG: &str = "the-wrong-password";

/// The marker of the "no secret anywhere" test.
const MARKER: &str = "MARKER-SECRET-123";

/// The alias both the config and the store's key speak.
const ALIAS: &str = "loopback";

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
            "emuterra-tm28-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("the directory of the test");
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// `/` instead of `\`, so the paths written into `ssh/config` are the ones Windows
/// accepts too — this test runs on both.
fn config_value(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// An ephemeral port that is then given up.
fn a_free_port() -> u16 {
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a probe listener");
    let port = probe.local_addr().expect("the probe address").port();
    drop(probe);
    port
}

/// Binds `port`, retrying while the previous socket is still being closed.
fn bind(runtime: &Runtime, port: u16) -> TcpListener {
    runtime.block_on(async {
        for attempt in 0..100u32 {
            match TcpListener::bind(("127.0.0.1", port)).await {
                Ok(listener) => return listener,
                Err(e) if attempt == 99 => panic!("127.0.0.1:{port} never became free: {e}"),
                Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
        unreachable!("the loop returns or panics")
    })
}

/// The fixture: a server, a config and a `known_hosts` file that already knows the
/// server's key.
struct Fixture {
    /// Kept alive: the runtime owns the server's task, and the directory owns the
    /// files.
    _dir: TempDir,
    _runtime: Runtime,
    port: u16,
    config: PathBuf,
    /// Kept alive: the server exists only while the handle does.
    _server: emuterra_sshcore::test_support::TestServerHandle,
}

impl Fixture {
    /// A fixture with `prompts` password questions allowed
    /// (`NumberOfPasswordPrompts`) and the server accepting `RIGHT`.
    fn new(tag: &str, prompts: u8) -> Self {
        Self::with_password(tag, prompts, RIGHT)
    }

    /// The same fixture, with a server that accepts `password` — so a test can
    /// make the **marker** the password the server wants.
    fn with_password(tag: &str, prompts: u8, password: &str) -> Self {
        let dir = TempDir::new(tag);
        let runtime = Runtime::new().expect("a runtime");
        let port = a_free_port();

        let host_key = ed25519_key();
        let listener = bind(&runtime, port);
        let server = runtime.block_on(spawn(
            ServerOptions {
                host_key: host_key.clone(),
                password: Some(password.to_string()),
                ..Default::default()
            },
            listener,
        ));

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
            .expect("the key is written");

        let config = dir.path("config");
        fs::write(
            &config,
            format!(
                "Host {ALIAS}\n    HostName 127.0.0.1\n    Port {port}\n    User {USER}\n    \
                 PreferredAuthentications password\n    PubkeyAuthentication no\n    \
                 NumberOfPasswordPrompts {prompts}\n    UserKnownHostsFile {known_hosts}\n    \
                 StrictHostKeyChecking ask\n",
                known_hosts = config_value(&known_hosts),
            ),
        )
        .expect("the config is written");

        Self {
            _dir: dir,
            _runtime: runtime,
            port,
            config,
            _server: server,
        }
    }

    /// The resolution the connect and the verifier share.
    fn resolved(&self) -> emuterra_sshconf::ResolvedHost {
        emuterra_sshconf::resolve(
            &emuterra_sshconf::IncludeLoader::parse(&self.config).0,
            ALIAS,
        )
    }

    /// A verifier for a host the store already knows: the decider is never asked,
    /// because a **match** is not a question.
    fn verifier(&self) -> Arc<KnownHostsVerifier> {
        Arc::new(KnownHostsVerifier::new(
            &self.resolved(),
            true,
            Arc::new(NeverAsked),
        ))
    }

    /// The key the store holds this host's password under.
    fn key(&self) -> SecretKey {
        SecretKey::ssh("127.0.0.1", self.port, USER)
    }
}

/// A decider that refuses every question — a fixture whose host is already known must
/// never be asked anything, and a decider that answered would hide that.
struct NeverAsked;

impl HostKeyDecider for NeverAsked {
    fn unknown(&self, _request: &UnknownRequest) -> UnknownDecision {
        UnknownDecision::Cancel
    }

    fn changed(&self, _request: &ChangedRequest) -> ChangedDecision {
        ChangedDecision::Cancel
    }
}

// ---------------------------------------------------------------------------
// The asker
// ---------------------------------------------------------------------------

/// An asker that **records every question** and answers from a script.
///
/// The recording is the point: "exactly one question" is a claim about the number of
/// times the person was interrupted, and an asker that only answered would make it
/// unprovable.
struct Scripted {
    questions: Mutex<Vec<PasswordQuestion>>,
    answers: Mutex<Vec<PasswordAnswer>>,
}

impl Scripted {
    fn new(answers: Vec<PasswordAnswer>) -> Self {
        Self {
            questions: Mutex::new(Vec::new()),
            answers: Mutex::new(answers),
        }
    }

    /// The questions this asker was asked, in order.
    fn questions(&self) -> Vec<PasswordQuestion> {
        self.questions.lock().expect("the questions lock").clone()
    }

    /// How many times it was asked.
    fn count(&self) -> usize {
        self.questions.lock().expect("the questions lock").len()
    }
}

impl PasswordAsker for Scripted {
    fn ask(&self, question: &PasswordQuestion) -> PasswordAnswer {
        self.questions
            .lock()
            .expect("the questions lock")
            .push(question.clone());
        let mut answers = self.answers.lock().expect("the answers lock");
        if answers.is_empty() {
            // Nothing left to say: a refusal, so the connect fails instead of
            // hanging on a question nobody answers.
            return PasswordAnswer::Cancelled;
        }
        answers.remove(0)
    }
}

/// The answer "the person typed this password".
fn given(password: &str, remember: bool) -> PasswordAnswer {
    PasswordAnswer::Given {
        password: Secret::new(password),
        remember,
    }
}

// ---------------------------------------------------------------------------
// The connect
// ---------------------------------------------------------------------------

/// Everything one connect needs, so that a test can say what it is about.
struct Parts {
    store: Arc<MemoryStore>,
    cache: Arc<SessionCache>,
    asker: Arc<Scripted>,
}

impl Parts {
    fn new(answers: Vec<PasswordAnswer>) -> Self {
        Self {
            store: Arc::new(MemoryStore::new()),
            cache: Arc::new(SessionCache::new(Duration::from_secs(900))),
            asker: Arc::new(Scripted::new(answers)),
        }
    }

    /// The source and the handle the caller keeps.
    fn source(
        &self,
        policy: PasswordPolicy,
        key_just_accepted: bool,
    ) -> (
        KeyringPasswordSource,
        emuterra_core::password::PasswordOutcome,
    ) {
        KeyringPasswordSource::new(
            self.store.clone(),
            policy,
            self.cache.clone(),
            self.asker.clone(),
            Arc::new(move || key_just_accepted),
        )
    }
}

/// Connect, and say what happened.
fn connect(
    fixture: &Fixture,
    parts: &Parts,
    policy: PasswordPolicy,
    key_just_accepted: bool,
) -> Result<(), emuterra_core::ConnectError> {
    let (source, outcome) = parts.source(policy, key_just_accepted);
    let result = emuterra_core::connect(
        &fixture.resolved(),
        WindowSize::default(),
        Box::new(source),
        fixture.verifier(),
        None,
        emuterra_core::connect::ConnectOptions::default(),
    );
    match result {
        Ok(session) => {
            drop(session);
            outcome.connected();
            Ok(())
        }
        Err(e) => {
            outcome.failed();
            Err(e)
        }
    }
}

// ---------------------------------------------------------------------------
// The tests
// ---------------------------------------------------------------------------

/// A miss asks once, and the answer is stored.
#[test]
fn t_m2_8_a_miss_asks_once_and_stores_the_answer() {
    let fixture = Fixture::new("miss", 3);
    let parts = Parts::new(vec![given(RIGHT, true)]);

    connect(&fixture, &parts, PasswordPolicy::Always, false).expect("the connect succeeds");

    assert_eq!(
        parts.asker.count(),
        1,
        "a miss must ask **once**: the store had nothing, so there is nothing to ask twice about"
    );
    let stored = parts
        .store
        .get(&fixture.key())
        .expect("the store reads")
        .expect("the password was stored");
    assert_eq!(
        stored.expose(),
        RIGHT,
        "a success writes the password to the store"
    );
}

/// The second connect asks **nothing**: the store has the password.
#[test]
fn a_second_connect_asks_nothing_because_the_store_has_the_password() {
    let fixture = Fixture::new("hit", 3);
    let parts = Parts::new(vec![given(RIGHT, true)]);

    connect(&fixture, &parts, PasswordPolicy::Always, false).expect("the first connect succeeds");
    assert_eq!(parts.asker.count(), 1, "the first connect asks once");

    connect(&fixture, &parts, PasswordPolicy::Always, false).expect("the second connect succeeds");

    assert_eq!(
        parts.asker.count(),
        1,
        "a **hit** uses the password right away and the dialog does not appear"
    );
}

/// A wrong password asks again, and the second question says why.
#[test]
fn a_wrong_password_asks_again_and_the_second_question_says_why() {
    let fixture = Fixture::new("wrong", 3);
    let parts = Parts::new(vec![given(WRONG, false), given(RIGHT, false)]);

    connect(&fixture, &parts, PasswordPolicy::Always, false).expect("the connect succeeds");

    let questions = parts.asker.questions();
    assert_eq!(
        questions.len(),
        2,
        "the wrong password is asked about again"
    );
    assert_eq!(
        questions[0].last_error, None,
        "the first question has no reason to give: nothing has failed yet"
    );
    assert_eq!(
        questions[1].last_error.as_deref(),
        Some("wrong password"),
        "the message is \"wrong password\""
    );
    assert!(
        questions[1].attempts_left < questions[0].attempts_left,
        "and the attempts left go down: {} then {}",
        questions[0].attempts_left,
        questions[1].attempts_left
    );
}

/// Three wrong passwords: the connect fails and **nothing is stored**.
#[test]
fn three_wrong_passwords_fail_the_connect_and_store_nothing() {
    let fixture = Fixture::new("three", 3);
    let parts = Parts::new(vec![
        given(WRONG, true),
        given(WRONG, true),
        given(WRONG, true),
    ]);

    let error = connect(&fixture, &parts, PasswordPolicy::Always, false)
        .expect_err("three wrong passwords cannot connect");

    assert_eq!(parts.asker.count(), 3, "each attempt is a question");
    assert!(
        parts
            .store
            .get(&fixture.key())
            .expect("the store reads")
            .is_none(),
        "a connect that failed must not leave a password in the store: {error}"
    );
}

/// Connect with `attempts` as the total number of authentication attempts and
/// say how many passwords were asked for.
fn questions_asked_with(attempts: Option<u8>, tag: &str) -> usize {
    let fixture = Fixture::new(tag, 5);
    let parts = Parts::new(vec![given(WRONG, false); 6]);
    let (source, _outcome) = parts.source(PasswordPolicy::Always, false);
    let mut options = emuterra_core::connect::ConnectOptions::default();
    if let Some(attempts) = attempts {
        options.max_auth_attempts = attempts;
    }
    let result = emuterra_core::connect(
        &fixture.resolved(),
        WindowSize::default(),
        Box::new(source),
        fixture.verifier(),
        None,
        options,
    );
    assert!(result.is_err(), "wrong passwords cannot connect");
    parts.asker.count()
}

/// `ssh.max_auth_attempts` is read: two attempts mean two questions even though
/// the config would allow five, and the schema's default keeps today's three.
#[test]
fn max_auth_attempts_bounds_the_attempts() {
    assert_eq!(questions_asked_with(Some(2), "attempts-two"), 2);
    assert_eq!(questions_asked_with(None, "attempts-default"), 3);
}

/// The helper the window and the command line call reads the key and clamps it to the schema.
#[test]
fn max_auth_attempts_is_read_from_the_settings() {
    let settings = emuterra_session::Settings::default();
    assert_eq!(
        emuterra_core::connect::max_auth_attempts_from_settings(&settings),
        emuterra_core::connect::default_max_auth_attempts()
    );
}

/// `never`: the password is not stored, and the choice is not offered.
#[test]
fn the_never_policy_never_stores_and_never_offers_the_choice() {
    let fixture = Fixture::new("never", 3);
    let parts = Parts::new(vec![given(RIGHT, true)]);

    connect(&fixture, &parts, PasswordPolicy::Never, false).expect("the connect succeeds");

    let questions = parts.asker.questions();
    assert_eq!(questions.len(), 1);
    assert!(
        !questions[0].remember_offered,
        "under `never` the choice is not offered at all"
    );
    assert!(
        !questions[0].remember_default,
        "and it cannot be on by default either"
    );
    assert!(
        parts
            .store
            .get(&fixture.key())
            .expect("the store reads")
            .is_none(),
        "under `never` nothing is written to the store"
    );
}

/// `always`: the choice is offered **and** it is on.
#[test]
fn the_always_policy_offers_the_choice_and_starts_it_on() {
    let fixture = Fixture::new("always", 3);
    let parts = Parts::new(vec![given(RIGHT, true)]);

    connect(&fixture, &parts, PasswordPolicy::Always, false).expect("the connect succeeds");

    let questions = parts.asker.questions();
    assert!(questions[0].remember_offered, "the choice is offered");
    assert!(
        questions[0].remember_default,
        "the default state of the checkbox is **enabled**"
    );
}

/// `ask`: the choice is offered and it is **off**.
#[test]
fn the_ask_policy_offers_the_choice_and_starts_it_off() {
    let fixture = Fixture::new("ask", 3);
    let parts = Parts::new(vec![given(RIGHT, false)]);

    connect(&fixture, &parts, PasswordPolicy::Ask, false).expect("the connect succeeds");

    let questions = parts.asker.questions();
    assert!(questions[0].remember_offered, "the choice is offered");
    assert!(
        !questions[0].remember_default,
        "under `ask` the box starts unchecked"
    );
}

/// Declining "remember" keeps the password for **this session only**.
#[test]
fn declining_to_remember_keeps_it_for_the_session_but_not_in_the_store() {
    let fixture = Fixture::new("decline", 3);
    let parts = Parts::new(vec![given(RIGHT, false)]);

    connect(&fixture, &parts, PasswordPolicy::Always, false).expect("the connect succeeds");
    assert!(
        parts
            .store
            .get(&fixture.key())
            .expect("the store reads")
            .is_none(),
        "the person said no, so the store must not have it"
    );

    // The **next** connect in the same process: the session cache has it, so nobody
    // is asked again.
    connect(&fixture, &parts, PasswordPolicy::Always, false).expect("the second connect succeeds");
    assert_eq!(
        parts.asker.count(),
        1,
        "do not ask again in the same session"
    );
}

/// The design's last rule: a host whose key was confirmed **in this session**
/// gets no password in the store.
#[test]
fn a_just_accepted_host_key_means_the_password_is_not_stored() {
    let fixture = Fixture::new("tofu", 3);
    let parts = Parts::new(vec![given(RIGHT, true)]);

    connect(&fixture, &parts, PasswordPolicy::Always, true).expect("the connect succeeds");

    assert_eq!(parts.asker.count(), 1, "the question was still asked");
    assert!(
        parts
            .store
            .get(&fixture.key())
            .expect("the store reads")
            .is_none(),
        "**never** is a password stored when StrictHostKeyChecking was \
         confirmed only just now in that session\""
    );
}

/// A password that is in the store and is **wrong** asks again — and the store keeps
/// the old value until a successful save replaces it.
#[test]
fn a_stored_but_wrong_password_asks_again_and_the_store_keeps_the_old_value() {
    let fixture = Fixture::new("stale", 3);
    let parts = Parts::new(vec![given(RIGHT, false)]);

    // The store holds a password that is no longer the right one — the server's
    // password was changed and the store was not.
    parts
        .store
        .set(&fixture.key(), &Secret::new(WRONG))
        .expect("the store writes");

    connect(&fixture, &parts, PasswordPolicy::Always, false).expect("the connect succeeds");

    assert_eq!(
        parts.asker.count(),
        1,
        "the stored password was wrong, so the person is asked"
    );
    let questions = parts.asker.questions();
    assert_eq!(
        questions[0].last_error.as_deref(),
        Some("wrong password"),
        "and the question says why"
    );
    assert_eq!(
        parts
            .store
            .get(&fixture.key())
            .expect("the store reads")
            .expect("the store still holds the old value")
            .expose(),
        WRONG,
        "the old value is **not** deleted: a server can refuse for other reasons, \
         and the store is not the place that decides that"
    );
}

/// …and a save **does** replace it.
#[test]
fn a_successful_save_replaces_the_old_value_in_the_store() {
    let fixture = Fixture::new("replace", 3);
    let parts = Parts::new(vec![given(RIGHT, true)]);

    parts
        .store
        .set(&fixture.key(), &Secret::new(WRONG))
        .expect("the store writes");

    connect(&fixture, &parts, PasswordPolicy::Always, false).expect("the connect succeeds");

    assert_eq!(
        parts
            .store
            .get(&fixture.key())
            .expect("the store reads")
            .expect("the store holds the new value")
            .expose(),
        RIGHT,
        "a remembered password replaces the old one"
    );
}

/// `NumberOfPasswordPrompts 1`: **one** question, and the second attempt is refused.
#[test]
fn one_password_prompt_means_one_question() {
    let fixture = Fixture::new("one", 1);
    let parts = Parts::new(vec![given(WRONG, false), given(RIGHT, false)]);

    let _ = connect(&fixture, &parts, PasswordPolicy::Always, false);

    assert_eq!(
        parts.asker.count(),
        1,
        "`NumberOfPasswordPrompts 1` means one question, and the second answer in \
         the script is never used"
    );
}

/// The session cache is asked **before** the store, and a cache hit asks nobody.
#[test]
fn the_session_cache_is_consulted_before_the_store() {
    let fixture = Fixture::new("cache", 3);
    let parts = Parts::new(vec![given(RIGHT, false)]);

    // Nothing in the store: the first connect asks and the answer stays in the
    // session cache.
    connect(&fixture, &parts, PasswordPolicy::Always, false).expect("the connect succeeds");
    assert!(parts
        .store
        .get(&fixture.key())
        .expect("the store reads")
        .is_none());

    // Now the store holds something **else** — and the cache still has the right
    // one, so the cache is the one that answers.
    parts
        .store
        .set(&fixture.key(), &Secret::new(WRONG))
        .expect("the store writes");
    connect(&fixture, &parts, PasswordPolicy::Always, false).expect("the second connect succeeds");

    assert_eq!(
        parts.asker.count(),
        1,
        "the session cache answered the second connect, so nobody was asked"
    );
}

/// A cancelled question fails the connect — and stores nothing.
#[test]
fn a_cancelled_question_fails_the_connect_and_stores_nothing() {
    let fixture = Fixture::new("cancel", 3);
    let parts = Parts::new(vec![PasswordAnswer::Cancelled]);

    let error = connect(&fixture, &parts, PasswordPolicy::Always, false)
        .expect_err("a cancelled password cannot connect");

    assert_eq!(parts.asker.count(), 1, "the question was asked once");
    assert!(
        parts
            .store
            .get(&fixture.key())
            .expect("the store reads")
            .is_none(),
        "and nothing was stored: {error}"
    );
}

// ---------------------------------------------------------------------------
// No secret anywhere
// ---------------------------------------------------------------------------

/// A subscriber that **formats** every field and writes it into an in-memory
/// buffer.
///
/// Without `tracing-subscriber`, on purpose: the property proven here is not
/// the output of some formatter but the **catching of the fields** — `?value`
/// always ends up in `Visit::record_debug`, and that is the point at which the
/// `Debug` of a `Secret` becomes `«redacted»`. This subscriber goes through the
/// same `record_debug` as the production `fmt` subscriber.
struct Collector {
    output: Arc<Mutex<String>>,
    next_span: std::sync::atomic::AtomicU64,
}

impl Collector {
    fn new() -> (Self, Arc<Mutex<String>>) {
        let output = Arc::new(Mutex::new(String::new()));
        (
            Self {
                output: Arc::clone(&output),
                next_span: std::sync::atomic::AtomicU64::new(1),
            },
            output,
        )
    }

    fn line(&self, compose: impl FnOnce(&mut String)) {
        let mut buffer = self.output.lock().expect("THE BUFFER IS LOCKED");
        compose(&mut buffer);
        buffer.push('\n');
    }
}

impl tracing::Subscriber for Collector {
    fn enabled(&self, _meta: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, attrs: &tracing::span::Attributes<'_>) -> tracing::Id {
        self.line(|output| {
            let _ = write!(output, "span {} {{", attrs.metadata().name());
            attrs.record(&mut visitor(output));
            output.push('}');
        });
        tracing::Id::from_u64(
            self.next_span
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        )
    }

    fn record(&self, _span: &tracing::Id, values: &tracing::span::Record<'_>) {
        self.line(|output| {
            output.push_str("span.record {");
            values.record(&mut visitor(output));
            output.push('}');
        });
    }

    fn record_follows_from(&self, _span: &tracing::Id, _follows: &tracing::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let meta = event.metadata();
        self.line(|output| {
            let _ = write!(output, "{} {}: ", meta.level(), meta.target());
            event.record(&mut visitor(output));
        });
    }

    fn enter(&self, _span: &tracing::Id) {}

    fn exit(&self, _span: &tracing::Id) {}
}

/// The visitor of the fields: every field is written as `name=value`, formatted
/// through `Debug` — the same format as the production `fmt` subscriber.
fn visitor(output: &mut String) -> impl tracing::field::Visit + '_ {
    move |field: &tracing::field::Field, value: &dyn std::fmt::Debug| {
        let _ = write!(output, "{}={:?} ", field.name(), value);
    }
}

/// The marker must not be in the logs, in any `Debug`, or in the error.
#[test]
fn the_password_is_not_in_the_log_nor_in_any_debug_nor_in_the_error() {
    let fixture = Fixture::new("leak", 3);
    let parts = Parts::new(vec![given(MARKER, true)]);

    // The connect **fails**: the server does not accept the marker as a password, so
    // the error is the one the window shows.
    let error = connect(&fixture, &parts, PasswordPolicy::Always, false)
        .expect_err("the marker is not the server's password");

    // The error a person sees.
    let shown = error.to_string();
    assert!(
        !shown.contains(MARKER),
        "the error the window puts in the status strip must not carry the password: {shown}"
    );

    // The `Debug` of every new type.
    let question = PasswordQuestion {
        host: "127.0.0.1".to_string(),
        port: 22,
        user: USER.to_string(),
        attempts_left: 1,
        remember_offered: true,
        remember_default: true,
        stored_where: "the system keychain".to_string(),
        last_error: None,
        host_key_just_accepted: true,
    };
    let answer = given(MARKER, true);
    for (what, text) in [
        ("the question", format!("{question:?}")),
        ("the answer", format!("{answer:?}")),
    ] {
        assert!(
            !text.contains(MARKER),
            "{what} must not print the password: {text}"
        );
    }

    // The store's own error, and the secret's own `Debug`.
    let secret = Secret::new(MARKER);
    assert!(
        !format!("{secret:?}").contains(MARKER),
        "the secret type's own Debug"
    );
}

/// The marker must not be in the **`tracing` output** either — and the check has to
/// have caught something, or it proves nothing.
///
/// ## The positive control, and why it is here
///
/// The subscriber is installed **on this thread** (`with_default`), so only the
/// events emitted on this thread are caught. The connect runs on its own thread,
/// so the event this test reads is the one `PasswordOutcome::connected()` emits
/// **here** — the warning that a password was not stored because the host key was
/// accepted in this session. Without that warning the buffer would be empty and
/// "the marker is not in the buffer" would be a claim about nothing.
///
/// The warning names the **key**, and that is the point of the assertion beside
/// it: the key is in the log and the value is not.
#[test]
fn the_password_is_not_in_the_tracing_output() {
    // The server accepts the **marker** as its password, so the marker really is
    // the secret that flows through the whole flow — and the connect succeeds, so
    // `connected()` runs and warns.
    let fixture = Fixture::with_password("leak-log", 3, MARKER);
    let parts = Parts::new(vec![given(MARKER, true)]);

    let (collector, buffer) = Collector::new();
    // **A global subscriber, and not a thread-local one**, and the reason is the
    // interest cache.
    //
    // `tracing` decides once per **callsite** whether anything is interested, and
    // it caches that decision. Another test in this binary reaches the same
    // `warn!` — and it reaches it with **no** subscriber installed, which caches
    // "nobody is interested" for the whole process. A thread-local subscriber
    // cannot undo that: the event is dropped before the dispatcher is asked.
    //
    // A **global** subscriber has no such window: it is alive for the whole
    // process, so a callsite registered at any moment — by any thread — computes
    // its interest against it. The `rebuild_interest_cache()` after it is for the
    // callsite that was **already** registered as "never" before the global
    // subscriber existed.
    tracing::subscriber::set_global_default(collector)
        .expect("the global subscriber is set once, and this test is the only one that sets it");
    tracing::callsite::rebuild_interest_cache();

    // The host key was accepted in this session, so `connected()` warns.
    connect(&fixture, &parts, PasswordPolicy::Always, true).expect("the connect succeeds");

    let captured = buffer.lock().expect("THE BUFFER IS LOCKED").clone();
    assert!(
        !captured.contains(MARKER),
        "the log must not carry the password:\n{captured}"
    );
    assert!(
        !captured.is_empty(),
        "the buffer is empty, so the check above proves nothing: the warning that \
         `connected()` emits for a just-accepted host key was not caught"
    );
    assert!(
        captured.contains("key="),
        "the warning was not caught — only this was caught:\n{captured}"
    );
}
