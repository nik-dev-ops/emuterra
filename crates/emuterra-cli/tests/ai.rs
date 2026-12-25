//! `emt ai key` — the AI's key in the **credential store**.
//!
//! ## What is proved here
//!
//! 1. **The key is in the store and not in the file.** The value goes into
//!    the credential store under the AI's own service, and `ai.toml` — the
//!    file that names the key — does not hold the value.
//! 2. **The reference names the service and the user**, and the split is made
//!    at the **longest** service the program knows; a reference to a service
//!    it does not know is refused rather than guessed.
//! 3. **Without a key the command says "no key" and asks for nothing** — the
//!    reader is asked **zero** questions.
//! 4. **The key is in neither stream nor the log** — not on stdout, not on
//!    stderr and not in a `tracing` line.
//! 5. **A pipe is refused** unless `--stdin` says that is what the person
//!    meant: a key on a pipe is in whatever produced the pipe.
//!
//! ## The seam the key arrives on
//!
//! A test therefore cannot lend a fake reader a terminal it does not have.
//!
//! The three tests whose subject is where the value **goes** — the store, the
//! reference, the streams and the log — read it through the seam the command
//! itself offers a script: `--stdin` says the key is on the pipe and
//! `is_terminal` says what this process really is, **not** a terminal. What the
//! pipe route does not carry is the typed route, and that is proved where the
//! shared reader lives, in `tests/secret.rs`
//! (`the_secret_reader_turns_the_echo_off_at_a_real_terminal` on a real ConPTY,
//! `the_reader_refuses_when_the_echo_cannot_be_turned_off` on the refusal before
//! the read) and in `tests/password.rs`
//! (`set_refuses_a_terminal_that_will_not_hide_the_typing`): `cmd_ai`'s `set`
//! reaches the very same `crate::store::read_a_secret_typed`, so the refusal and
//! the hidden echo are one rule for the AI's key and the password of a host.
//!
//! ## The store
//!
//! A `MemoryStore`, never the real keyring: the real one is a side effect on
//! the user's machine, and a test that wrote a key into it would be a test
//! that changes the world.

#![cfg(feature = "ai")]

#[path = "common/profile.rs"]
mod test_profile;

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use emuterra_ai::{
    Action, AiSettings, AiStore, AuditDecision, AuditRecord, AuditWriter, Context, ContextLimits,
    HttpClient, KeyRef, UreqClient, CHANGES_SYSTEM_NOTE, DEFAULT_AI_TOML,
};
use emuterra_cli::cmd_ai::{output as ai_output, output_with_client, output_with_store_reading};
use emuterra_cli::{
    AiAction, AiInput, AiKeyAction, Ctx, EXIT_CONFIG, EXIT_CONNECT, EXIT_NOT_FOUND, EXIT_NO_ANSWER,
    EXIT_OK, EXIT_USAGE,
};
use emuterra_secrets::{MemoryStore, Secret, SecretKey, SecretStore};
use emuterra_session::Settings;
use std::process::Stdio;
use tempfile::TempDir;

/// The key every test writes.
const MARKER: &str = "MARKER-AI-KEY-123";

/// The service the AI's keys live under.
const SERVICE: &str = "emuterra.ai";

/// The path of a settings file that is **not there**.
///
/// The program reads the settings of the **person** who runs it, and on
/// Windows there is no environment variable that moves the settings
/// directory — `dirs` asks the shell for `FOLDERID_RoamingAppData` — so a
/// test that drives the real binary reads the **machine's** settings, its
/// language included, and its answer depends on the machine the suite runs
/// on. `--config` names the settings file, and a file that is **not there**
/// is the defaults: the English catalogue every run of this suite expects.
fn an_absent_settings_file() -> std::path::PathBuf {
    std::env::temp_dir().join("emuterra-cli-ai-absent-settings.toml")
}

fn ctx() -> Ctx {
    Ctx {
        json: false,
        ssh_config: None,
        settings_path: None,
        bookmarks_path: None,
        vault_path: None,
        ..Default::default()
    }
}

/// The store of the test and the AI's access to it.
fn a_store() -> (Arc<MemoryStore>, AiStore) {
    let store = Arc::new(MemoryStore::new());
    let ai = AiStore::from_store(store.clone());
    (store, ai)
}

/// The key of one field of one profile — as the store knows it.
fn the_key(profile: &str, field: &str) -> SecretKey {
    SecretKey {
        service: SERVICE.to_string(),
        user: format!("{profile}.{field}"),
    }
}

/// The `set` action.
fn set(profile: &str, field: &str, stdin: bool) -> AiAction {
    AiAction::Key(AiKeyAction::Set {
        profile_name: profile.to_string(),
        field: field.to_string(),
        stdin,
    })
}

/// A reader that **counts** the questions it is asked and answers them.
///
/// The count is the instrument: "the command asked for nothing" is a claim
/// about the number of questions, and a number is the only thing a test can
/// check.
struct Recording {
    bytes: Vec<u8>,
    at: usize,
    /// How many times the reader was asked for something.
    questions: usize,
}

impl Recording {
    fn new(text: &str) -> Self {
        Self {
            bytes: text.as_bytes().to_vec(),
            at: 0,
            questions: 0,
        }
    }
}

impl std::io::Read for Recording {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.questions += 1;
        if self.at >= self.bytes.len() {
            return Ok(0);
        }
        let n = buf.len().min(self.bytes.len() - self.at);
        buf[..n].copy_from_slice(&self.bytes[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

/// The lock the tests that change the **environment** take.
///
/// The environment is **process-wide**, and the tests of one binary run in
/// parallel threads.
static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Sets an environment variable for the time of a test — and puts it back.
struct EnvVar {
    name: &'static str,
    was: Option<std::ffi::OsString>,
}

impl EnvVar {
    fn set(name: &'static str, value: &std::path::Path) -> Self {
        let was = std::env::var_os(name);
        std::env::set_var(name, value);
        EnvVar { name, was }
    }
}

impl Drop for EnvVar {
    fn drop(&mut self) {
        match &self.was {
            Some(value) => std::env::set_var(self.name, value),
            None => std::env::remove_var(self.name),
        }
    }
}

// ---------------------------------------------------------------------------
// The key is in the store and not in the file
// ---------------------------------------------------------------------------

/// The key goes into the **store**, and the file that names it does not hold
/// the value.
///
/// The file is the program's **own** `ai.toml` — the one
/// `Paths::resolve().ai_file()` names — so the claim is about the file the
/// program would read, and not about a file of the test's own making.
///
/// The key comes in over the **named pipe seam**: `--stdin` says the value is on
/// the pipe, and `is_terminal` says what this process's standard input is — not
/// a terminal. The claim is about where the value **lands**, and that is the
/// same on either route; the typed route and its echo guard are proved at the
/// reader itself, as the module header says.
#[test]
fn the_key_is_written_to_the_store_and_not_the_file() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let home = TempDir::new().expect("a temporary directory");
    let _xdg = EnvVar::set("XDG_CONFIG_HOME", home.path());
    let _profile = EnvVar::set("EMUTERRA_PROFILE_DIR", &home.path().join("emuterra"));

    let ai_file = emuterra_session::Paths::resolve().ai_file();
    std::fs::create_dir_all(ai_file.parent().expect("the file has a parent"))
        .expect("the directory is made");
    let before = b"[[profiles.default]]\nprovider = \"anthropic\"\nmodel = \"claude-opus-5-5\"\n";
    std::fs::write(&ai_file, before).expect("the profile file is written");

    let (store, ai) = a_store();
    let mut reader = Recording::new(&format!("{MARKER}\n"));
    let out = output_with_store_reading(
        &ctx(),
        set("default", "anthropic", true),
        &ai,
        &mut reader,
        false,
    );
    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);

    // The **store** holds it, under the AI's own service.
    let held = store
        .get(&the_key("default", "anthropic"))
        .expect("the store answers")
        .expect("the key is in the store");
    assert_eq!(held.expose(), MARKER, "the store holds the value");

    // The **file** does not.
    let after = std::fs::read(&ai_file).expect("the profile file is readable");
    assert!(
        !after
            .windows(MARKER.len())
            .any(|window| window == MARKER.as_bytes()),
        "the key must not be in {ai_file:?}"
    );
    assert_eq!(
        after, before,
        "the profile file must be byte for byte what it was"
    );
}

// ---------------------------------------------------------------------------
// The reference
// ---------------------------------------------------------------------------

/// The reference names the **service** and the **user**, and the split is made
/// at the longest service the program knows.
#[test]
fn the_reference_names_the_service_and_the_user() {
    let split = |reference: &str| KeyRef::parse(reference);
    assert_eq!(
        split("emuterra.ai.default.anthropic"),
        Some((SERVICE.to_string(), "default.anthropic".to_string())),
        "the profile's key"
    );
    assert_eq!(
        split("emuterra.ai.mcp.token"),
        Some((SERVICE.to_string(), "mcp.token".to_string())),
        "the MCP server's token"
    );
    assert_eq!(
        split("emuterra.ssh.v1/root@192.0.2.82:22"),
        Some((
            "emuterra.ssh".to_string(),
            "v1/root@192.0.2.82:22".to_string()
        )),
        "the SSH password"
    );
    assert_eq!(
        split("emuterra.keypassphrase.v1/passphrase:SHA256:abc"),
        Some((
            "emuterra.keypassphrase".to_string(),
            "v1/passphrase:SHA256:abc".to_string()
        )),
        "the passphrase of a private key"
    );

    // A service the program does not know is **refused**, not guessed: a key
    // in an unknown namespace is a key nobody can find.
    assert_eq!(split("other.service.user"), None, "an unknown service");
    assert_eq!(split("emuterra.aix.user"), None, "a near miss");
    assert_eq!(split("emuterra.ai"), None, "a reference with no user");
    assert_eq!(split(""), None, "nothing at all");

    // And the command prints that reference — the thing the profile is to
    // name. The value arrives over the **named pipe seam** (`--stdin`, and no
    // terminal claimed for this process's standard input): what is under proof
    // is the **reference** the saved key prints, and the reference is the same
    // whichever route carried the value.
    let (_store, ai) = a_store();
    let mut reader = Recording::new(&format!("{MARKER}\n"));
    let out = output_with_store_reading(
        &ctx(),
        set("default", "anthropic", true),
        &ai,
        &mut reader,
        false,
    );
    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    assert!(
        out.stdout.contains("emuterra.ai.default.anthropic"),
        "the reference is what the output names: {}",
        out.stdout
    );
}

// ---------------------------------------------------------------------------
// Without a key
// ---------------------------------------------------------------------------

/// Without a key the command says **"no key"** and asks for nothing.
///
/// The asker is the **reader**: a command that asked for a key would ask the
/// reader, and the reader counts the questions. Zero questions is the claim.
#[test]
fn without_a_key_the_command_says_no_key_and_does_not_ask() {
    let (_store, ai) = a_store();
    let mut reader = Recording::new(&format!("{MARKER}\n"));
    let out = output_with_store_reading(
        &ctx(),
        AiAction::Key(AiKeyAction::Ls { stdin: false }),
        &ai,
        &mut reader,
        true,
    );
    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    assert!(
        out.stdout.contains("no key"),
        "the answer is \"no key\": {}",
        out.stdout
    );
    assert_eq!(
        reader.questions, 0,
        "the command asked for nothing — it read {} time(s)",
        reader.questions
    );
}

// ---------------------------------------------------------------------------
// The key is in neither stream nor the log
// ---------------------------------------------------------------------------

/// The key is in **neither** stream and not in the log.
///
/// The log is read through a real `tracing` subscriber, and the test has a
/// **positive control**: a collector that caught nothing would make the
/// assertion below prove nothing — and the read has one of its own, because
/// three assertions that a marker is **nowhere** pass for the wrong reason when
/// nothing was read at all.
///
/// The key arrives over the **named pipe seam** (`--stdin`, no terminal claimed
/// for this process's standard input): the claim is about what the command
/// **prints** and **logs** on its way to the store, and the value crosses the
/// reader and the store either way.
#[test]
fn the_key_is_in_neither_stream_nor_the_log() {
    let buffer = log_buffer();
    let (_store, ai) = a_store();
    let mut reader = Recording::new(&format!("{MARKER}\n"));
    let out = output_with_store_reading(
        &ctx(),
        set("default", "anthropic", true),
        &ai,
        &mut reader,
        false,
    );
    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    // The value really came through the reader: the bytes were asked for, and
    // the command went on to save what it read.
    assert!(
        reader.questions > 0,
        "the key was read, or the three claims below prove nothing — the \
         reader was asked {} time(s)",
        reader.questions
    );
    assert!(
        !out.stdout.contains(MARKER),
        "the key must not be on stdout: {}",
        out.stdout
    );
    assert!(
        !out.stderr.contains(MARKER),
        "the key must not be on stderr: {}",
        out.stderr
    );

    // The positive control: the collector has to have caught something, or
    // the assertion below proves nothing.
    tracing::warn!(
        probe = "PROBE-VALUE",
        "the positive control of the log test"
    );
    let text = buffer.lock().expect("the buffer").clone();
    assert!(
        text.contains("PROBE-VALUE"),
        "the collector has to have caught something: {text}"
    );
    assert!(
        !text.contains(MARKER),
        "the key must not be in the log: {text}"
    );
}

// ---------------------------------------------------------------------------
// The pipe
// ---------------------------------------------------------------------------

/// A **pipe** is refused unless `--stdin` says that is what the person meant.
///
/// The same rule the password of a host obeys: a secret on a pipe is in
/// whatever produced the pipe.
#[test]
fn a_pipe_is_refused_unless_stdin_is_given() {
    let (store, ai) = a_store();

    // A pipe, and no `--stdin`: refused, and nothing is written.
    let mut reader = Recording::new(&format!("{MARKER}\n"));
    let out = output_with_store_reading(
        &ctx(),
        set("default", "anthropic", false),
        &ai,
        &mut reader,
        false,
    );
    assert_eq!(out.code, EXIT_USAGE, "{}", out.stdout);
    assert!(
        out.stderr.contains("--stdin"),
        "the refusal names the way out: {}",
        out.stderr
    );
    assert!(
        store
            .get(&the_key("default", "anthropic"))
            .expect("the store answers")
            .is_none(),
        "a refused key is not written"
    );

    // The same pipe with `--stdin`: read, and written.
    let mut reader = Recording::new(&format!("{MARKER}\n"));
    let out = output_with_store_reading(
        &ctx(),
        set("default", "anthropic", true),
        &ai,
        &mut reader,
        false,
    );
    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    let held = store
        .get(&the_key("default", "anthropic"))
        .expect("the store answers")
        .expect("the key is in the store");
    assert_eq!(held.expose(), MARKER, "the store holds the value");
}

// ---------------------------------------------------------------------------
// The arguments
// ---------------------------------------------------------------------------

/// The **arguments** reach the command — and not the CLI's own `--profile`.
///
/// The defect this test was written for: the subcommand's positional was
/// named `profile`, and the CLI has a **global** `--profile`. Clap bound
/// the positional to the global option, so `emt ai key set default
/// anthropic` asked for a **settings** profile called `default` and never
/// reached the command at all.
///
/// The command is run **as a program**, because the defect is in the
/// **parser** — a test that calls the library cannot see it. The name is
/// refused **before** the store is touched, so the test changes nothing on
/// the person's machine.
#[test]
fn the_arguments_reach_the_command() {
    let output = test_profile::cli()
        .args(["ai", "key", "set", "bad.name", "anthropic"])
        .env("NO_COLOR", "1")
        .arg("--config")
        .arg(an_absent_settings_file())
        .output()
        .expect("emuterra starts");
    let text = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(i32::from(EXIT_USAGE)),
        "a name that cannot be part of a reference is a usage fault: {text}"
    );
    assert!(
        text.contains("may not hold a dot"),
        "the refusal is about the **AI's** profile: {text}"
    );
    assert!(
        !text.contains("no such profile"),
        "the value must not have gone to the settings' own profile: {text}"
    );
}

// ---------------------------------------------------------------------------
// The check commands — `emt ai test` and `emt ai models`
// ---------------------------------------------------------------------------

/// Without a key the **test** command says "no key" and asks for nothing.
///
/// Three claims, and each has an instrument:
///
/// * **the answer is "no key"** — the output says it;
/// * **nothing was sent** — the fake endpoint recorded **no** request, so
///   the command did not reach out to anybody;
/// * **the key was not printed** — the marker is in neither stream.
///
/// And the "asks for nothing" is structural: the key is only ever read from
/// the **store** — the one command that reads a key from a person is
/// `emt ai key set` — so there is no prompt to answer.
#[test]
fn without_a_key_the_test_says_no_key_and_does_not_ask() {
    let fake = FakeEndpoint::start();
    let (_store, ai) = a_store();
    let out = with_profiles(&default_profile(&fake), || {
        output_with_client(
            &ctx(),
            test_action(None),
            &the_settings(),
            the_client(),
            &ai,
        )
    });

    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    assert_eq!(
        the_key_line(&out.stdout),
        "no key",
        "the answer is \"no key\": {}",
        out.stdout
    );
    assert!(
        !out.stdout.contains(MARKER) && !out.stderr.contains(MARKER),
        "the key must be in neither stream: {}{}",
        out.stdout,
        out.stderr
    );
    assert!(
        fake.recorded().is_empty(),
        "nothing may be sent without a key — the endpoint was sent: {:?}",
        fake.recorded()
    );
}

/// The **test** command names the profile and the model — and says whether
/// the endpoint answered.
#[test]
fn the_test_names_the_profile_and_the_model() {
    let fake = FakeEndpoint::start();
    let (_store, ai) = a_store();
    ai.set("default", "anthropic", &Secret::new(MARKER))
        .expect("the key is in the store");
    let out = with_profiles(&default_profile(&fake), || {
        output_with_client(
            &ctx(),
            test_action(None),
            &the_settings(),
            the_client(),
            &ai,
        )
    });

    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    assert!(
        out.stdout.contains("default"),
        "the profile is named: {}",
        out.stdout
    );
    assert!(
        out.stdout.contains("claude-opus-5-5"),
        "the model is named: {}",
        out.stdout
    );
    assert!(
        out.stdout.contains("the endpoint answered"),
        "the endpoint's answer is reported: {}",
        out.stdout
    );
    // The key is there — and the output says **that**, not the key.
    assert_eq!(
        the_key_line(&out.stdout),
        "in the credential store",
        "the presence of the key is reported: {}",
        out.stdout
    );
    assert!(
        !out.stdout.contains(MARKER) && !out.stderr.contains(MARKER),
        "the key must be in neither stream: {}{}",
        out.stdout,
        out.stderr
    );
}

/// The **listing** is the endpoint's own — nothing else is in it.
#[test]
fn models_lists_what_the_endpoint_lists() {
    let fake = FakeEndpoint::start();
    let (_store, ai) = a_store();
    let out = with_profiles(&local_profile(&fake), || {
        output_with_client(
            &ctx(),
            models_action(Some("local")),
            &the_settings(),
            the_client(),
            &ai,
        )
    });

    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    assert!(
        out.stdout.contains("llama3.2") && out.stdout.contains("qwen2.5"),
        "the endpoint's own models are listed: {}",
        out.stdout
    );
    assert!(
        !out.stdout.contains("a-model-the-endpoint-does-not-have"),
        "only what the endpoint lists is in the listing: {}",
        out.stdout
    );
    // The request was the **listing** of the endpoint, and it went to the
    // endpoint of the profile.
    let sent = fake.recorded();
    assert_eq!(sent.len(), 1, "one request, and one only: {sent:?}");
    assert!(
        sent[0].starts_with("GET /v1/models"),
        "the listing is the endpoint's own request: {}",
        sent[0]
    );
}

/// A profile the file does not hold is a **not found** fault — and not a
/// configuration fault: the person's **argument** is wrong, and the file is
/// fine.
#[test]
fn an_unknown_profile_is_a_not_found_fault() {
    let fake = FakeEndpoint::start();
    let (_store, ai) = a_store();
    let out = with_profiles(&default_profile(&fake), || {
        output_with_client(
            &ctx(),
            test_action(Some("no-such-profile")),
            &the_settings(),
            the_client(),
            &ai,
        )
    });

    assert_eq!(out.code, EXIT_NOT_FOUND, "{}", out.stdout);
    assert!(
        out.stderr.contains("no such profile") || out.stderr.contains("there is no profile"),
        "the refusal names the profile that is not there: {}",
        out.stderr
    );
    assert!(
        out.stdout.is_empty(),
        "a fault has no data on stdout: {}",
        out.stdout
    );
}

/// The **JSON** carries the profile and the model — and the key's presence as
/// a **boolean**, never as the key.
#[test]
fn the_json_carries_the_profile_and_the_model() {
    let fake = FakeEndpoint::start();
    let (_store, ai) = a_store();
    ai.set("default", "anthropic", &Secret::new(MARKER))
        .expect("the key is in the store");
    let out = with_profiles(&default_profile(&fake), || {
        output_with_client(
            &ctx_json(),
            test_action(None),
            &the_settings(),
            the_client(),
            &ai,
        )
    });

    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    let value: serde_json::Value = serde_json::from_str(&out.stdout).expect("the output is JSON");
    assert_eq!(value["profile"], "default", "{}", out.stdout);
    assert_eq!(value["model"], "claude-opus-5-5", "{}", out.stdout);
    assert_eq!(value["provider"], "anthropic", "{}", out.stdout);
    assert_eq!(value["has_key"], true, "{}", out.stdout);
    assert_eq!(value["answered"], true, "{}", out.stdout);
    assert!(
        !out.stdout.contains(MARKER),
        "the key must not be in the JSON: {}",
        out.stdout
    );
}

/// An endpoint that **answers with an error** did not answer — and that is a
/// fault of its own.
#[test]
fn the_endpoint_that_answers_with_an_error_is_its_own_fault() {
    let fake = FakeEndpoint::start_broken();
    let (_store, ai) = a_store();
    ai.set("default", "anthropic", &Secret::new(MARKER))
        .expect("the key is in the store");
    let out = with_profiles(&default_profile(&fake), || {
        output_with_client(
            &ctx(),
            test_action(None),
            &the_settings(),
            the_client(),
            &ai,
        )
    });

    assert_eq!(out.code, EXIT_NO_ANSWER, "{}{}", out.stdout, out.stderr);
    assert!(
        out.stderr.contains("500"),
        "the status is the provider's own: {}",
        out.stderr
    );
}

/// An endpoint that is **not there** is a connection that was not
/// established.
#[test]
fn the_endpoint_that_is_not_there_is_a_connection_fault() {
    let (_store, ai) = a_store();
    ai.set("default", "anthropic", &Secret::new(MARKER))
        .expect("the key is in the store");
    let out = with_profiles(&default_profile(&a_closed_port()), || {
        output_with_client(
            &ctx(),
            test_action(None),
            &the_settings(),
            the_client(),
            &ai,
        )
    });

    assert_eq!(out.code, EXIT_CONNECT, "{}{}", out.stdout, out.stderr);
}

/// The **`--ai-profile` flag** is the AI's profile and not the **settings'**
/// one — the CLI has a global `--profile`, and the two are different things.
///
/// The command is run **as a program**, because the claim is about the
/// **parser**: a library test cannot see which option a flag was bound to.
/// Had the flag been the global `--profile`, the program would have refused
/// the *settings* profile `local` with exit `8` and the command would never
/// have run.
#[test]
fn the_ai_profile_flag_is_not_the_settings_profile() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fake = FakeEndpoint::start();
    let home = TempDir::new().expect("a temporary directory");
    // The path is the **program's own** — the environment variable is read
    // when the paths are resolved, and the binary resolves them itself.
    let _xdg = EnvVar::set("XDG_CONFIG_HOME", home.path());
    let _profile = EnvVar::set("EMUTERRA_PROFILE_DIR", &home.path().join("emuterra"));
    let ai_file = emuterra_session::Paths::resolve().ai_file();
    std::fs::create_dir_all(ai_file.parent().expect("the file has a parent"))
        .expect("the directory is made");
    std::fs::write(&ai_file, local_profile(&fake)).expect("the profile file is written");

    let output = test_profile::cli()
        .args(["ai", "test", "--ai-profile", "local"])
        .env("NO_COLOR", "1")
        .env("XDG_CONFIG_HOME", home.path())
        .output()
        .expect("emuterra starts");
    let text = String::from_utf8_lossy(&output.stdout);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(i32::from(EXIT_OK)),
        "the AI's profile is the one that was named: {text}{errors}"
    );
    assert!(
        text.contains("local"),
        "the profile that was named is the one in force: {text}"
    );
}

// ---------------------------------------------------------------------------
// The actions.

/// The **same fixture** through the window's half and through the command's
/// half is the same prompt, byte for byte.
///
/// The window's panel does not exist yet; its half is the shared
/// `Action::build_prompt` over the `Context` the panel will build. That is
/// the point of the test: the command must not build a prompt of its own. The
/// CLI reads a **file**, builds the context the shared code builds, and the
/// captured request body must carry the shared builder's two strings exactly.
#[test]
fn the_window_and_the_cli_build_the_same_prompt() {
    let fake = FakeEndpoint::start();
    let (_store, ai) = a_store();
    ai.set("default", "anthropic", &Secret::new(MARKER))
        .expect("the key is in the memory store");

    let fixture = "nginx: [emerg] unknown directive \"server_name\"\n\
                   in /etc/nginx/nginx.conf:3\n\
                   nginx: configuration file /etc/nginx/nginx.conf test failed\n";
    let dir = TempDir::new().expect("a temporary directory");
    let file = dir.path().join("out.txt");
    std::fs::write(&file, fixture).expect("the fixture is written");

    let out = with_profiles(&default_profile(&fake), || {
        output_with_client(
            &ctx(),
            AiAction::Explain(AiInput {
                file: Some(file.clone()),
                ..AiInput::default()
            }),
            &the_settings(),
            the_client(),
            &ai,
        )
    });
    assert_eq!(
        out.code, EXIT_OK,
        "the command answered: {}{}",
        out.stdout, out.stderr
    );

    // The **panel's** half — the same fixture over the shared builder, with
    // the same limits the settings name.
    let limits = ContextLimits::from_settings(&Settings::default());
    let lines: Vec<String> = fixture.lines().map(str::to_string).collect();
    let context = Context::build(&lines, None, None, None, &limits);
    let expected = Action::ExplainLastCommand
        .build_prompt(&context)
        .as_completion_request();

    let bodies = fake.recorded_bodies();
    assert_eq!(bodies.len(), 1, "exactly one request: {bodies:?}");
    let body: serde_json::Value =
        serde_json::from_str(&bodies[0]).expect("the request body is JSON");
    assert_eq!(
        body["system"],
        expected.system.expect("the action has a system half"),
        "the system half is the shared builder's"
    );
    assert_eq!(
        body["messages"][0]["content"], expected.prompt,
        "the user half is the shared builder's"
    );
}

/// The text is read from a **file** given positionally.
#[test]
fn the_command_reads_a_file() {
    let fake = FakeEndpoint::start();
    let (_store, ai) = a_store();
    ai.set("default", "anthropic", &Secret::new(MARKER))
        .expect("the key is in the memory store");

    let dir = TempDir::new().expect("a temporary directory");
    let file = dir.path().join("output.txt");
    std::fs::write(&file, "the file's own text\n").expect("the fixture is written");

    let out = with_profiles(&default_profile(&fake), || {
        output_with_client(
            &ctx(),
            AiAction::Summarise(AiInput {
                path: Some(file.display().to_string()),
                ..AiInput::default()
            }),
            &the_settings(),
            the_client(),
            &ai,
        )
    });
    assert_eq!(out.code, EXIT_OK, "{}{}", out.stdout, out.stderr);
    assert_eq!(out.stdout.trim(), "pong");

    let bodies = fake.recorded_bodies();
    assert_eq!(bodies.len(), 1, "one request: {bodies:?}");
    let body: serde_json::Value =
        serde_json::from_str(&bodies[0]).expect("the request body is JSON");
    let prompt = body["messages"][0]["content"]
        .as_str()
        .expect("the prompt is a string");
    assert!(
        prompt.contains("the file's own text"),
        "the file's text is in the prompt: {prompt}"
    );
}

/// The text is read from **standard input** when the argument is `-`, through
/// the real binary and a real pipe.
#[test]
fn the_command_reads_standard_input() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fake = FakeEndpoint::start();
    let home = TempDir::new().expect("a temporary directory");
    let _xdg = EnvVar::set("XDG_CONFIG_HOME", home.path());
    let _profile = EnvVar::set("EMUTERRA_PROFILE_DIR", &home.path().join("emuterra"));
    let ai_file = emuterra_session::Paths::resolve().ai_file();
    std::fs::create_dir_all(ai_file.parent().expect("the file has a parent"))
        .expect("the directory is made");
    std::fs::write(&ai_file, local_profile(&fake)).expect("the profile file is written");

    let mut child = test_profile::cli()
        .args(["ai", "explain", "--ai-profile", "local", "-"])
        .arg("--ssh-config")
        .arg(gallery_config())
        .env("NO_COLOR", "1")
        .env("XDG_CONFIG_HOME", home.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("emuterra starts");
    child
        .stdin
        .as_mut()
        .expect("the pipe is open")
        .write_all(b"the piped text\n")
        .expect("the pipe is written");
    drop(child.stdin.take());
    let output = child.wait_with_output().expect("emuterra ends");
    let text = String::from_utf8_lossy(&output.stdout);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(i32::from(EXIT_OK)),
        "the piped text is read: {text}{errors}"
    );
    assert_eq!(text.trim(), "pong", "the answer is printed: {text}");

    let bodies = fake.recorded_bodies();
    assert_eq!(bodies.len(), 1, "one request: {bodies:?}");
    assert!(
        bodies[0].contains("the piped text"),
        "the pipe's text is in the request: {}",
        bodies[0]
    );
}

/// The suggestion is **printed** and **nothing is run**.
#[test]
fn the_command_prints_the_suggestion_and_runs_nothing() {
    let dir = TempDir::new().expect("a temporary directory");
    let marker = dir.path().join("the-command-ran");
    // A command that would leave the marker behind if it were executed — and
    // a path of the temporary directory, never a real one.
    let command = if cfg!(windows) {
        format!("cmd /C type nul > \"{}\"", marker.display())
    } else {
        format!("touch '{}'", marker.display())
    };
    let fake = FakeEndpoint::start_with_answer(&command);
    let (_store, ai) = a_store();
    ai.set("default", "anthropic", &Secret::new(MARKER))
        .expect("the key is in the memory store");

    let out = with_profiles(&default_profile(&fake), || {
        output_with_client(
            &ctx(),
            AiAction::Command {
                request: Some("write a file".to_string()),
                file: None,
                ai_profile: None,
            },
            &the_settings(),
            the_client(),
            &ai,
        )
    });
    assert_eq!(out.code, EXIT_OK, "{}{}", out.stdout, out.stderr);
    assert_eq!(
        out.stdout.trim(),
        command,
        "the command is printed as the model wrote it"
    );
    assert!(
        !marker.exists(),
        "the command was not run: {} exists",
        marker.display()
    );
    assert!(
        out.stderr.is_empty(),
        "a `touch` changes nothing and is not marked: {}",
        out.stderr
    );
}

/// A command that changes the system carries a warning sentence on
/// **stderr** — and is still not run.
#[test]
fn the_command_action_marks_a_command_that_changes_the_system() {
    let answer = "sudo systemctl restart nginx";
    let fake = FakeEndpoint::start_with_answer(answer);
    let (_store, ai) = a_store();
    ai.set("default", "anthropic", &Secret::new(MARKER))
        .expect("the key is in the memory store");

    let out = with_profiles(&default_profile(&fake), || {
        output_with_client(
            &ctx(),
            AiAction::Command {
                request: Some("restart nginx".to_string()),
                file: None,
                ai_profile: None,
            },
            &the_settings(),
            the_client(),
            &ai,
        )
    });
    assert_eq!(out.code, EXIT_OK, "{}{}", out.stdout, out.stderr);
    assert_eq!(out.stdout.trim(), answer);
    assert!(
        out.stderr.contains(CHANGES_SYSTEM_NOTE),
        "the mark is on stderr: {}",
        out.stderr
    );
}

/// `--json` carries the answer and the mark as data, and the sentence stays on
/// stderr.
#[test]
fn the_action_json_carries_the_answer_and_the_mark() {
    let answer = "rm -rf /var/tmp/wt-9t14-example";
    let fake = FakeEndpoint::start_with_answer(answer);
    let (_store, ai) = a_store();
    ai.set("default", "anthropic", &Secret::new(MARKER))
        .expect("the key is in the memory store");

    let out = with_profiles(&default_profile(&fake), || {
        output_with_client(
            &ctx_json(),
            AiAction::Command {
                request: Some("remove the example".to_string()),
                file: None,
                ai_profile: None,
            },
            &the_settings(),
            the_client(),
            &ai,
        )
    });
    assert_eq!(out.code, EXIT_OK, "{}{}", out.stdout, out.stderr);
    let value: serde_json::Value = serde_json::from_str(&out.stdout).expect("the output is JSON");
    assert_eq!(value["action"], "command");
    assert_eq!(value["answer"], answer);
    assert_eq!(value["changes_system"], true);
    assert_eq!(value["warning"], CHANGES_SYSTEM_NOTE);
    assert!(
        out.stderr.contains(CHANGES_SYSTEM_NOTE),
        "the sentence is on stderr too: {}",
        out.stderr
    );
}

/// A file that cannot be read is a **configuration** fault (exit `8`), and
/// the request is never sent.
#[test]
fn a_file_that_cannot_be_read_is_a_configuration_fault() {
    let fake = FakeEndpoint::start();
    let (_store, ai) = a_store();
    ai.set("default", "anthropic", &Secret::new(MARKER))
        .expect("the key is in the memory store");

    let dir = TempDir::new().expect("a temporary directory");
    let missing = dir.path().join("not-there.txt");
    let out = with_profiles(&default_profile(&fake), || {
        output_with_client(
            &ctx(),
            AiAction::Explain(AiInput {
                file: Some(missing),
                ..AiInput::default()
            }),
            &the_settings(),
            the_client(),
            &ai,
        )
    });
    assert_eq!(out.code, EXIT_CONFIG, "{}{}", out.stdout, out.stderr);
    assert!(
        out.stderr.contains("cannot read"),
        "the file is named: {}",
        out.stderr
    );
    assert!(
        fake.recorded().is_empty(),
        "nothing was sent: {:?}",
        fake.recorded()
    );
}

/// The audit's five facts are printed, and **a field of a record that is not
/// one of the five is dropped** — the content cannot be in the output even if
/// someone wrote it into the file.
#[test]
fn ai_audit_prints_decisions_and_no_content() {
    let dir = TempDir::new().expect("a temporary directory");
    let audit_path = dir.path().join("ai-audit.jsonl");
    let settings_path = dir.path().join("settings.toml");
    std::fs::write(
        &settings_path,
        format!(
            "[ai]\naudit = true\naudit_path = '{}'\n",
            audit_path.display()
        ),
    )
    .expect("the settings are written");

    let writer = AuditWriter::new(&audit_path, true);
    writer
        .append(&AuditRecord::new(
            "2026-10-22T10:00:00Z",
            "default",
            "list_hosts",
            "list_hosts web-1",
            AuditDecision::Allowed,
        ))
        .expect("the first record is written");
    writer
        .append(&AuditRecord::new(
            "2026-10-22T10:01:00Z",
            "default",
            "run_command",
            "run_command on web-1",
            AuditDecision::Refused,
        ))
        .expect("the second record is written");
    // A **pasted** line with a sixth field: a client of another program could
    // have written it, and the reader must keep the five facts and drop the
    // rest. The marker stands for the content that must never be printed.
    let mut line = std::fs::read_to_string(&audit_path).expect("the log is read");
    line.push_str(
        "{\"time\":\"2026-10-22T10:02:00Z\",\"profile\":\"default\",\"tool\":\"send_input\",\
         \"summary\":\"send_input on web-1\",\"decision\":\"allowed\",\
         \"content\":\"MARKER-THE-CONTENT-MUST-NOT-BE-PRINTED\"}\n",
    );
    std::fs::write(&audit_path, line).expect("the planted line is written");

    let out = ai_output(
        &Ctx {
            settings_path: Some(settings_path),
            ..ctx()
        },
        AiAction::Audit,
    );
    assert_eq!(out.code, EXIT_OK, "{}{}", out.stdout, out.stderr);
    assert!(
        out.stdout.contains("list_hosts"),
        "the tool is printed: {}",
        out.stdout
    );
    assert!(
        out.stdout.contains("allowed") && out.stdout.contains("refused"),
        "both decisions are printed: {}",
        out.stdout
    );
    assert!(
        out.stdout.contains("send_input"),
        "the planted record's five facts are printed: {}",
        out.stdout
    );
    assert!(
        !out.stdout
            .contains("MARKER-THE-CONTENT-MUST-NOT-BE-PRINTED"),
        "the sixth field is not printed: {}",
        out.stdout
    );
}

/// `ai check-command` prints the verdict and the rule, from the person's own
/// lists, and runs nothing.
#[test]
fn ai_check_command_prints_the_verdict_and_the_rule() {
    let dir = TempDir::new().expect("a temporary directory");
    let settings_path = dir.path().join("settings.toml");
    std::fs::write(&settings_path, "").expect("the settings are written");
    let ctx = Ctx {
        settings_path: Some(settings_path.clone()),
        ..ctx()
    };
    let check = |sql: bool, script: Option<&str>, text: &str| {
        let out = ai_output(
            &ctx,
            AiAction::CheckCommand {
                sql,
                script: script.map(str::to_string),
                text: text.to_string(),
            },
        );
        assert_eq!(out.code, EXIT_OK, "{}{}", out.stdout, out.stderr);
        out.stdout
    };
    assert_eq!(check(false, None, "ls -la"), "safe\n");
    assert_eq!(check(false, None, "rm x"), "destructive (rm)\n");
    assert_eq!(check(false, None, "sudo reboot"), "deny (reboot)\n");
    assert_eq!(
        check(true, None, "drop database x"),
        "deny (DROP DATABASE)\n"
    );
    assert!(check(false, None, "foo").starts_with("unknown"));
    assert_eq!(check(false, Some("sql"), "SELECT 1"), "safe\n");
    // A file, by `@`.
    let file = dir.path().join("x.sh");
    std::fs::write(&file, "ls\nrm -rf /\n").expect("the script");
    assert_eq!(
        check(false, Some("sh"), &format!("@{}", file.display())),
        "deny (rm -rf /)\n"
    );
    // The person's list wins.
    std::fs::write(&settings_path, "[ai.mcp.rules]\nsafe = [\"foo\"]\n")
        .expect("the settings are written");
    assert_eq!(check(false, None, "foo"), "safe\n");
}

/// `ai init` writes the default profile file, and it **refuses to overwrite**
/// one that is there (exit `8`), leaving the person's file untouched.
#[test]
fn ai_init_refuses_to_overwrite() {
    let dir = TempDir::new().expect("a temporary directory");
    let path = dir.path().join("ai.toml");

    let out = ai_output(
        &ctx(),
        AiAction::Init {
            file: Some(path.clone()),
        },
    );
    assert_eq!(out.code, EXIT_OK, "{}{}", out.stdout, out.stderr);
    let written = std::fs::read_to_string(&path).expect("the file is written");
    assert_eq!(written, DEFAULT_AI_TOML, "the file is the default text");

    std::fs::write(&path, "my own profiles\n").expect("the person's file is written");
    let out = ai_output(
        &ctx(),
        AiAction::Init {
            file: Some(path.clone()),
        },
    );
    assert_eq!(out.code, EXIT_CONFIG, "{}{}", out.stdout, out.stderr);
    assert_eq!(
        std::fs::read_to_string(&path).expect("the file is still there"),
        "my own profiles\n",
        "the file is not replaced"
    );
}

/// Every action of the design the CLI can answer is the action its name says.
///
/// The five arms are one match in `cmd_ai`; a copy-paste that pointed
/// `translate` at the summariser's prompt would make every action "work" and
/// answer the wrong question. The JSON names the action, and the provider was
/// sent exactly one request.
#[test]
fn each_action_is_the_action_it_names() {
    let dir = TempDir::new().expect("a temporary directory");
    let file = dir.path().join("fixture.txt");
    std::fs::write(&file, "a fixture for the action\n").expect("the fixture is written");

    let cases: Vec<(AiAction, &str)> = vec![
        (
            AiAction::Explain(AiInput {
                file: Some(file.clone()),
                ..AiInput::default()
            }),
            "explain",
        ),
        (
            AiAction::Fix(AiInput {
                file: Some(file.clone()),
                ..AiInput::default()
            }),
            "fix",
        ),
        (
            AiAction::Command {
                request: Some("list the files".to_string()),
                file: None,
                ai_profile: None,
            },
            "command",
        ),
        (
            AiAction::Translate(AiInput {
                file: Some(file.clone()),
                ..AiInput::default()
            }),
            "translate",
        ),
        (
            AiAction::Summarise(AiInput {
                file: Some(file.clone()),
                ..AiInput::default()
            }),
            "summarise",
        ),
    ];

    for (action, name) in cases {
        let fake = FakeEndpoint::start();
        let (_store, ai) = a_store();
        ai.set("default", "anthropic", &Secret::new(MARKER))
            .expect("the key is in the memory store");
        let out = with_profiles(&default_profile(&fake), || {
            output_with_client(&ctx_json(), action, &the_settings(), the_client(), &ai)
        });
        assert_eq!(out.code, EXIT_OK, "{name}: {}{}", out.stdout, out.stderr);
        let value: serde_json::Value =
            serde_json::from_str(&out.stdout).expect("the output is JSON");
        assert_eq!(value["action"], name, "the action is the one named");
        assert_eq!(
            fake.recorded().len(),
            1,
            "{name}: exactly one request was sent"
        );
    }
}

/// **The credential does not leave the machine**: the file's `password=` is
/// masked before the prompt is built, and the marker is what the endpoint
/// sees.
#[test]
fn the_request_carries_no_credential() {
    let fake = FakeEndpoint::start();
    let (_store, ai) = a_store();
    ai.set("default", "anthropic", &Secret::new(MARKER))
        .expect("the key is in the memory store");

    let dir = TempDir::new().expect("a temporary directory");
    let file = dir.path().join("out.txt");
    std::fs::write(&file, "psql --password=hunter2 -h db-1\n").expect("the fixture is written");

    let out = with_profiles(&default_profile(&fake), || {
        output_with_client(
            &ctx(),
            AiAction::Explain(AiInput {
                file: Some(file),
                ..AiInput::default()
            }),
            &the_settings(),
            the_client(),
            &ai,
        )
    });
    assert_eq!(out.code, EXIT_OK, "{}{}", out.stdout, out.stderr);
    let bodies = fake.recorded_bodies();
    assert_eq!(bodies.len(), 1, "one request: {bodies:?}");
    assert!(
        !bodies[0].contains("hunter2"),
        "the password is not in the request: {}",
        bodies[0]
    );
    assert!(
        bodies[0].contains(emuterra_ai::redact::MARKER),
        "the credential is masked with the marker: {}",
        bodies[0]
    );
}

/// The AI's own switch stops the action: `ai.enabled = false` is **no call**,
/// whatever the profile file says.
#[test]
fn the_action_refuses_when_the_ai_is_turned_off() {
    let dir = TempDir::new().expect("a temporary directory");
    let settings_path = dir.path().join("settings.toml");
    std::fs::write(&settings_path, "[ai]\nenabled = false\n").expect("the settings are written");
    let file = dir.path().join("out.txt");
    std::fs::write(&file, "a fixture\n").expect("the fixture is written");

    let fake = FakeEndpoint::start();
    let (_store, ai) = a_store();
    ai.set("default", "anthropic", &Secret::new(MARKER))
        .expect("the key is in the memory store");

    let out = with_profiles(&default_profile(&fake), || {
        output_with_client(
            &Ctx {
                settings_path: Some(settings_path.clone()),
                ..ctx()
            },
            AiAction::Explain(AiInput {
                file: Some(file),
                ..AiInput::default()
            }),
            &the_settings(),
            the_client(),
            &ai,
        )
    });
    assert_eq!(out.code, EXIT_CONFIG, "{}{}", out.stdout, out.stderr);
    assert!(
        out.stderr.contains("turned off"),
        "the switch is named: {}",
        out.stderr
    );
    assert!(
        fake.recorded().is_empty(),
        "nothing was sent: {:?}",
        fake.recorded()
    );
}

/// The path of the gallery's deliberate non-config, so that a spawned binary
/// never reads a real ssh config.
fn gallery_config() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("ci")
        .join("fixtures")
        .join("demo")
        .join("no-such-config")
}

// ---------------------------------------------------------------------------
// The check commands' helpers
// ---------------------------------------------------------------------------

/// The **settings** of the test — the schema's own defaults.
///
/// The defaults are the program's own (`ai.profile` is `default`, the timeout
/// is the schema's), so the test does not invent a value.
fn the_settings() -> AiSettings {
    AiSettings::from_settings(&emuterra_session::Settings::default())
}

/// The **client** of the test — the product's own, over the loopback.
///
/// The timeout is **five seconds** and not the schema's two minutes: a test
/// that hangs must fail in seconds. The client is the product's — `ureq` over
/// `rustls` — so the test speaks the **real** protocol to the fake endpoint.
fn the_client() -> Arc<dyn HttpClient> {
    Arc::new(UreqClient::new(5_000))
}

/// The `test` action.
fn test_action(ai_profile: Option<&str>) -> AiAction {
    AiAction::Test {
        ai_profile: ai_profile.map(str::to_string),
    }
}

/// The `models` action.
fn models_action(ai_profile: Option<&str>) -> AiAction {
    AiAction::Models {
        ai_profile: ai_profile.map(str::to_string),
    }
}

/// The context of the test, with the **JSON** on.
fn ctx_json() -> Ctx {
    Ctx {
        json: true,
        ..ctx()
    }
}

/// The **key's line** of the output — the presence of the key and nothing
/// else.
///
/// The line is read and not the whole text: the output says "there is no
/// key" in its answer line as well, and a claim about the key's own line
/// that is really a claim about some other line is not a claim.
fn the_key_line(output: &str) -> String {
    output
        .lines()
        .find_map(|line| line.strip_prefix("key:"))
        .map(str::trim)
        .unwrap_or_default()
        .to_string()
}

/// Writes the profile file into a temporary **configuration directory** and
/// runs the body with it.
///
/// The path is the **program's own** (`Paths::resolve().ai_file()`), so the
/// file the test writes is the file the program reads — and the environment
/// is process-wide, so the lock is taken.
fn with_profiles<R, F: FnOnce() -> R>(ai_toml: &str, body: F) -> R {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let home = TempDir::new().expect("a temporary directory");
    let _xdg = EnvVar::set("XDG_CONFIG_HOME", home.path());
    let _profile = EnvVar::set("EMUTERRA_PROFILE_DIR", &home.path().join("emuterra"));
    let ai_file = emuterra_session::Paths::resolve().ai_file();
    std::fs::create_dir_all(ai_file.parent().expect("the file has a parent"))
        .expect("the directory is made");
    std::fs::write(&ai_file, ai_toml).expect("the profile file is written");
    body()
}

/// The **default profile** of the test — the Anthropic one, pointed at the
/// fake endpoint.
fn default_profile(fake: &FakeEndpoint) -> String {
    format!(
        "[[profiles.default]]\nprovider = \"anthropic\"\nmodel = \"claude-opus-5-5\"\n\
         api_key_ref = \"emuterra.ai.default.anthropic\"\nendpoint = \"{}\"\n",
        fake.base()
    )
}

/// The **local profile** of the test — the OpenAI one, pointed at the fake
/// endpoint, with no key at all.
fn local_profile(fake: &FakeEndpoint) -> String {
    format!(
        "[[profiles.local]]\nprovider = \"openai\"\nmodel = \"llama3.2\"\n\
         api_key_ref = \"\"\nendpoint = \"{}/v1\"\n",
        fake.base()
    )
}

/// An address of the loopback that **nothing listens on**.
///
/// The port is taken from a listener that is closed again, so the port is
/// free: a connection to it is refused at once, and the test does not wait
/// for a timeout.
fn a_closed_port() -> FakeEndpoint {
    FakeEndpoint::closed()
}

// ---------------------------------------------------------------------------
// The fake endpoint
// ---------------------------------------------------------------------------

/// The bound of one read on a connection.
const READ_TIMEOUT: Duration = Duration::from_secs(5);

/// The **fake endpoint** — a local HTTP server on the loopback.
///
/// It answers the two requests the check commands make — the **listing**
/// (`GET /v1/models`) and the **ping** (`POST /v1/messages`) — and it
/// records what it was sent, so a test can assert that **nothing** was sent.
///
/// It binds `127.0.0.1:0` and nothing else: a test that reaches the network
/// is a test that reaches a stranger's machine.
struct FakeEndpoint {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    /// The request heads, in order.
    recorded: Arc<Mutex<Vec<String>>>,
    /// The request **bodies**, in order — the prompt the provider sent, which
    /// the parity test reads byte for byte.
    bodies: Arc<Mutex<Vec<String>>>,
    handle: Option<JoinHandle<()>>,
}

impl FakeEndpoint {
    /// Starts the fake, answering the way a healthy endpoint does.
    fn start() -> FakeEndpoint {
        FakeEndpoint::start_with(200)
    }

    /// Starts the fake with the answer every completion carries.
    fn start_with_answer(answer: &str) -> FakeEndpoint {
        FakeEndpoint::start_full(200, answer)
    }

    /// Starts the fake, answering **every** request with the status `500` —
    /// the endpoint that is there and does not answer.
    fn start_broken() -> FakeEndpoint {
        FakeEndpoint::start_with(500)
    }

    /// Starts the fake with the given status.
    fn start_with(status: u16) -> FakeEndpoint {
        FakeEndpoint::start_full(status, "pong")
    }

    /// Starts the fake with the given status and answer.
    fn start_full(status: u16, answer: &str) -> FakeEndpoint {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("the loopback binds");
        let address = listener.local_addr().expect("the listener has an address");
        let stop = Arc::new(AtomicBool::new(false));
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let answer = answer.to_string();
        let handle = {
            let stop = Arc::clone(&stop);
            let recorded = Arc::clone(&recorded);
            let bodies = Arc::clone(&bodies);
            thread::spawn(move || serve(listener, status, &answer, stop, recorded, bodies))
        };
        FakeEndpoint {
            address,
            stop,
            recorded,
            bodies,
            handle: Some(handle),
        }
    }

    /// An address of the loopback that **nothing listens on**.
    ///
    /// The port is **1** and not an ephemeral one: an ephemeral port that
    /// was just freed is a port **anybody** may take, and this test runs
    /// beside twenty-five others in one binary — one of them binding the
    /// freed port is enough for the "connection fault" to become a
    /// connection, and the test fails at random. Port 1 is **privileged**,
    /// so nothing that is not root listens on it, and the connection is
    /// refused at once.
    fn closed() -> FakeEndpoint {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, 1));
        FakeEndpoint {
            address,
            stop: Arc::new(AtomicBool::new(false)),
            recorded: Arc::new(Mutex::new(Vec::new())),
            bodies: Arc::new(Mutex::new(Vec::new())),
            handle: None,
        }
    }

    /// The **base** of the fake — the address without a path.
    fn base(&self) -> String {
        format!("http://{}", self.address)
    }

    /// The **requests** the fake was sent, in order.
    fn recorded(&self) -> Vec<String> {
        self.recorded
            .lock()
            .expect("the record is not poisoned")
            .clone()
    }

    /// The request **bodies** — the prompts themselves — in order.
    fn recorded_bodies(&self) -> Vec<String> {
        self.bodies
            .lock()
            .expect("the record is not poisoned")
            .clone()
    }
}

impl Drop for FakeEndpoint {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // The accept is woken by a connection to ourselves — the thread is
        // **not** left waiting for ever, and the endpoint is not left holding
        // a port.
        let _ = TcpStream::connect(self.address);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// The accept loop.
fn serve(
    listener: TcpListener,
    status: u16,
    answer: &str,
    stop: Arc<AtomicBool>,
    recorded: Arc<Mutex<Vec<String>>>,
    bodies: Arc<Mutex<Vec<String>>>,
) {
    for stream in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let Ok(mut stream) = stream else {
            break;
        };
        let recorded = Arc::clone(&recorded);
        let bodies = Arc::clone(&bodies);
        let answer = answer.to_string();
        thread::spawn(move || {
            let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
            let _ = stream.set_write_timeout(Some(READ_TIMEOUT));
            let Some((request, request_body)) = read_request(&mut stream) else {
                return;
            };
            if let Ok(mut record) = recorded.lock() {
                record.push(request.clone());
            }
            if let Ok(mut record) = bodies.lock() {
                record.push(request_body);
            }
            let body = the_answer(&request, status, &answer);
            let head = format!(
                "HTTP/1.1 {status} {}\r\ncontent-type: application/json\r\n\
                 content-length: {}\r\nconnection: close\r\n\r\n",
                reason(status),
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body.as_bytes());
            let _ = stream.flush();
            let _ = stream.shutdown(std::net::Shutdown::Both);
        });
    }
}

/// The reason phrase of a status.
fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        500 => "Internal Server Error",
        _ => "Answer",
    }
}

/// The **answer** of the fake — the listing for a `GET`, the message for
/// anything else.
///
/// The message carries **both** shapes: the Anthropic one (`content`) and the
/// OpenAI one (`choices`). The fake is not a provider — it is a server that
/// answers — and a test must not depend on which of the two the profile
/// names.
fn the_answer(request: &str, status: u16, answer: &str) -> String {
    if status != 200 {
        return "{\"error\":{\"type\":\"the fake is broken\"}}".to_string();
    }
    if request.starts_with("GET ") {
        return "{\"object\":\"list\",\"data\":[{\"id\":\"llama3.2\",\"object\":\"model\"},\
                {\"id\":\"qwen2.5\",\"object\":\"model\"}]}"
            .to_string();
    }
    // **Both shapes**, with the answer the test chose: the fake is a server
    // that answers, and a test must not depend on which provider the profile
    // names.
    serde_json::json!({
        "model": "claude-opus-5-5",
        "content": [{ "type": "text", "text": answer }],
        "stop_reason": "end_turn",
        "choices": [{
            "index": 0,
            "message": { "role": "assistant", "content": answer },
            "finish_reason": "stop"
        }],
        "usage": { "input_tokens": 1, "output_tokens": 1 }
    })
    .to_string()
}

/// Reads one request — the **head** (the request line and the headers) and
/// the **body** whose length the head names.
///
/// The body is what the action commands send, and it is the half the parity
/// test reads: the prompt on the wire must be the shared builder's own bytes.
fn read_request(stream: &mut TcpStream) -> Option<(String, String)> {
    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        if let Some(at) = find(&buffer, b"\r\n\r\n") {
            break at;
        }
        match stream.read(&mut chunk) {
            Ok(0) => return None,
            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
            Err(_) => return None,
        }
    };
    let head = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let length = content_length(&head);
    let body_start = header_end + 4;
    while buffer.len() < body_start + length {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
    }
    let end = (body_start + length).min(buffer.len());
    let body = String::from_utf8_lossy(&buffer[body_start..end]).to_string();
    Some((head, body))
}

/// The `content-length` of a request head, or zero.
fn content_length(head: &str) -> usize {
    head.lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name.eq_ignore_ascii_case("content-length") {
                value.trim().parse().ok()
            } else {
                None
            }
        })
        .unwrap_or(0)
}

/// The place of a byte pattern in a buffer.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.len() > haystack.len() {
        return None;
    }
    (0..=haystack.len() - needle.len()).find(|&at| &haystack[at..at + needle.len()] == needle)
}

// ---------------------------------------------------------------------------
// The log the test reads
// ---------------------------------------------------------------------------

/// The buffer the collector writes into — **once** for the whole binary.
static LOG: std::sync::OnceLock<Arc<Mutex<String>>> = std::sync::OnceLock::new();

/// The log the test reads, and the collector that fills it.
///
/// A **global** subscriber, and not a thread-local one: `tracing` decides once
/// per **callsite** whether anything is interested, and it caches that
/// decision.
fn log_buffer() -> Arc<Mutex<String>> {
    LOG.get_or_init(|| {
        let buffer = Arc::new(Mutex::new(String::new()));
        let collector = Collector {
            output: Arc::clone(&buffer),
        };
        tracing::subscriber::set_global_default(collector).expect(
            "the global subscriber is set once, and this file is the only one that sets it",
        );
        tracing::callsite::rebuild_interest_cache();
        buffer
    })
    .clone()
}

/// The subscriber: every event is written into the buffer as one line.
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
        let meta = event.metadata();
        let mut line = format!("{} {}: ", meta.level(), meta.target());
        event.record(&mut visitor(&mut line));
        line.push('\n');
        let mut buffer = self.output.lock().unwrap_or_else(|p| p.into_inner());
        buffer.push_str(&line);
    }

    fn enter(&self, _span: &tracing::Id) {}

    fn exit(&self, _span: &tracing::Id) {}
}

/// The visitor of the fields: every field is written as `name=value`.
fn visitor(output: &mut String) -> impl tracing::field::Visit + '_ {
    move |field: &tracing::field::Field, value: &dyn std::fmt::Debug| {
        let _ = write!(output, "{}={:?} ", field.name(), value);
    }
}

// ── `emt ai vision` ────────────────────────────────

/// A PNG's signature and some bytes — enough for the type check, never decoded.
fn png_bytes(len: usize) -> Vec<u8> {
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    bytes.resize(len, 7);
    bytes
}

/// The vision action over a file.
fn vision_action(path: std::path::PathBuf, prompt: Option<&str>) -> AiAction {
    AiAction::Vision {
        image: path,
        prompt: prompt.map(str::to_string),
        ai_profile: None,
    }
}

/// The parser takes `--image PATH` and a positional prompt, and `--help` names
/// the flag. The command is run as a program: the parser is what is tested.
#[test]
fn vision_arguments_reach_the_command() {
    let help = test_profile::cli()
        .args(["ai", "vision", "--help"])
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts");
    let text = String::from_utf8_lossy(&help.stdout);
    assert_eq!(help.status.code(), Some(0), "{text}");
    assert!(text.contains("--image"), "the flag is in the help: {text}");

    let missing = test_profile::cli()
        .args(["ai", "vision", "what is this?"])
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts");
    assert_eq!(
        missing.status.code(),
        Some(i32::from(EXIT_USAGE)),
        "the image is required"
    );
}

/// A file that is not an image is refused with the reason, and **nothing is
/// sent**.
#[test]
fn vision_refuses_a_file_that_is_not_an_image() {
    let fake = FakeEndpoint::start();
    let (_store, ai) = a_store();
    ai.set("default", "anthropic", &Secret::new(MARKER))
        .expect("the key is in the memory store");
    let dir = TempDir::new().expect("a temporary directory");
    let file = dir.path().join("notes.txt");
    std::fs::write(&file, "just text\n").expect("the fixture is written");

    let out = with_profiles(&default_profile(&fake), || {
        output_with_client(
            &ctx(),
            vision_action(file, None),
            &the_settings(),
            the_client(),
            &ai,
        )
    });
    assert_eq!(out.code, EXIT_USAGE, "{}{}", out.stdout, out.stderr);
    assert!(out.stderr.contains("not an image"), "{}", out.stderr);
    assert!(fake.recorded().is_empty(), "nothing was sent");
}

/// An image over `ai.image_max_bytes` is refused with its size and the bound,
/// and **nothing is sent**.
#[test]
fn vision_refuses_an_image_over_the_bound() {
    let fake = FakeEndpoint::start();
    let (_store, ai) = a_store();
    ai.set("default", "anthropic", &Secret::new(MARKER))
        .expect("the key is in the memory store");
    let dir = TempDir::new().expect("a temporary directory");
    let file = dir.path().join("big.png");
    std::fs::write(&file, png_bytes(4096)).expect("the fixture is written");
    let settings_path = dir.path().join("settings.toml");
    std::fs::write(&settings_path, "ai.image_max_bytes = 1024\n").expect("the settings");
    let ctx = Ctx {
        settings_path: Some(settings_path),
        ..ctx()
    };

    let out = with_profiles(&default_profile(&fake), || {
        output_with_client(
            &ctx,
            vision_action(file, None),
            &the_settings(),
            the_client(),
            &ai,
        )
    });
    assert_eq!(out.code, EXIT_USAGE, "{}{}", out.stdout, out.stderr);
    assert!(out.stderr.contains("4096 bytes"), "{}", out.stderr);
    assert!(out.stderr.contains("1024 bytes"), "{}", out.stderr);
    assert!(fake.recorded().is_empty(), "nothing was sent");
}

/// A good image reaches the endpoint as the provider's image block (the fake
/// is the loopback; the network is never reached).
#[test]
fn vision_sends_the_image_block() {
    let fake = FakeEndpoint::start();
    let (_store, ai) = a_store();
    ai.set("default", "anthropic", &Secret::new(MARKER))
        .expect("the key is in the memory store");
    let dir = TempDir::new().expect("a temporary directory");
    let file = dir.path().join("shot.png");
    std::fs::write(&file, png_bytes(64)).expect("the fixture is written");

    let out = with_profiles(&default_profile(&fake), || {
        output_with_client(
            &ctx(),
            vision_action(file, Some("what is the error?")),
            &the_settings(),
            the_client(),
            &ai,
        )
    });
    assert_eq!(out.code, EXIT_OK, "{}{}", out.stdout, out.stderr);
    let recorded = fake.recorded();
    assert_eq!(recorded.len(), 1, "exactly one request was sent");
    let body = fake.recorded_bodies().join("\n");
    assert!(body.contains("what is the error?"), "{body}");
    assert!(body.contains("image/png"), "{body}");
}
