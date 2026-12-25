//! `emt exec` — a command on a host, from the shell.
//!
//! ## What is proved here
//!
//! 1. **The exit code is the remote's**.
//! 2. **the bytes come back byte for byte** — binary input goes to the
//!    command and binary output comes back unchanged, because a command that
//!    prints a file is not a command that prints text;
//! 4. **the host key is asked, and refused without an answer** — the question
//!    reaches the decider with the host and the fingerprint, and a refusal
//!    stops the connect **before** a credential is sent;
//! 5. **`-L` is refused, and the sentence says the *flag* is what is
//!    missing** — a flag that is silently ignored is a flag the person
//!    believes is in force;
//! 6. **`cli.exit_codes = legacy` makes an own failure 255** — OpenSSH's own
//!    convention, for a script written against `ssh`;
//! 7. **`-o Port=` reaches the resolution** — the command line is obtained
//!    before the file, so it wins;
//! 8. **a directive this build does not honour is refused before the dial** —
//!    the refusal names the directive and its `file:line`, and **nothing is
//!    dialled**.
//!
//! ## The fixture
//!
//! The server is the in-process `russh::server` from `emuterra-sshcore`'s
//! `test-support` feature — a real key exchange over loopback, in its **shell
//! mode**: the command really runs, under `/bin/sh`, and its status is the
//! status of the process. **No real host is contacted**: the config names
//! `127.0.0.1` and a port the test itself opened.
//!
//! The shell mode needs `/bin/sh`, so the tests that need a command **skip**
//! with a printed reason on the platform that has none.

#![cfg(feature = "trust")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use emuterra_cli::cmd_exec::{self, ExecArgs, Seams};
use emuterra_cli::host_key_tty::TtyDecider;
use emuterra_cli::Ctx;
use emuterra_core::host_key::{
    ChangedDecision, ChangedRequest, HostKeyDecider, UnknownDecision, UnknownRequest,
};
use emuterra_secrets::MemoryStore;
use emuterra_sshcore::test_support::ServerOptions;
use emuterra_sshcore::test_support::{ed25519_key, spawn, write_fixture, FixtureFiles};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The reason the tests that need a command skip on a platform without a shell.
const NO_SHELL: &str = "the fixture's shell mode needs /bin/sh, which this platform does not have";

/// The alias the fixture's configuration uses.
const ALIAS: &str = "fixture";

/// The server, the files and the runtime — the three things a test needs.
struct Fixture {
    /// The runtime that serves the server.
    _runtime: Runtime,
    /// The handle: it dies with the fixture.
    _handle: emuterra_sshcore::test_support::TestServerHandle,
    /// The files the client needs.
    files: FixtureFiles,
    /// The directory the fixture lives in.
    dir: PathBuf,
    /// Removes the directory when the fixture is dropped (declared last, so
    /// it goes after the server and the runtime).
    _guard: tempfile::TempDir,
}

impl Fixture {
    /// The context the command runs with: the fixture's config and a settings
    /// file of the test's own.
    fn ctx(&self, settings: Option<&str>) -> Ctx {
        let settings_path = self.dir.join("settings.toml");
        let text = settings.unwrap_or("");
        std::fs::write(&settings_path, text).expect("the settings are written");
        Ctx {
            ssh_config: Some(self.files.session_config.clone()),
            settings_path: Some(settings_path),
            ..Ctx::default()
        }
    }

    /// The context of the configuration whose `known_hosts` holds **nothing**.
    fn unknown_ctx(&self) -> Ctx {
        let settings_path = self.dir.join("settings.toml");
        std::fs::write(&settings_path, "").expect("the settings are written");
        Ctx {
            ssh_config: Some(self.files.unknown_config.clone()),
            settings_path: Some(settings_path),
            ..Ctx::default()
        }
    }
}

/// Raises the fixture: a server in its shell mode and the files of a client.
fn a_fixture() -> Fixture {
    let runtime = Runtime::new().expect("a runtime");
    let listener = runtime
        .block_on(TcpListener::bind(("127.0.0.1", 0)))
        .expect("the listener is bound");
    let port = listener.local_addr().expect("the address").port();

    let host_key = ed25519_key();
    let client_key = ed25519_key();
    let guard = tempfile::Builder::new()
        .prefix("emuterra-exec-")
        .tempdir()
        .expect("the directory of the test");
    let dir = guard.path().to_path_buf();
    let files = write_fixture(&dir, port, "tester", &host_key, &client_key)
        .expect("the fixture's files are written");

    let handle = runtime.block_on(spawn(
        ServerOptions {
            host_key,
            authorized_keys: vec![client_key.public_key().clone()],
            // The **shell mode**: the command really runs, under `/bin/sh`.
            shell_home: Some(dir.clone()),
            ..Default::default()
        },
        listener,
    ));
    Fixture {
        _runtime: runtime,
        _handle: handle,
        files,
        dir,
        _guard: guard,
    }
}

/// The command of a test.
fn a_command(words: &[&str]) -> ExecArgs {
    ExecArgs {
        host: ALIAS.to_string(),
        command: words.iter().map(|w| w.to_string()).collect(),
        ..ExecArgs::default()
    }
}

/// A decider that **records** what it was asked and answers what it was told.
struct Recording {
    /// What it was asked, one line per question.
    asked: Mutex<Vec<String>>,
    /// The answer to an unknown host.
    answer: UnknownDecision,
}

impl Recording {
    fn new(answer: UnknownDecision) -> Self {
        Self {
            asked: Mutex::new(Vec::new()),
            answer,
        }
    }

    fn asked(&self) -> Vec<String> {
        self.asked
            .lock()
            .expect("the lock of the questions")
            .clone()
    }
}

impl HostKeyDecider for Recording {
    fn unknown(&self, request: &UnknownRequest) -> UnknownDecision {
        self.asked
            .lock()
            .expect("the lock of the questions")
            .push(format!(
                "{}:{} {} {}",
                request.host, request.port, request.algorithm, request.fingerprint_sha256
            ));
        self.answer
    }

    fn changed(&self, request: &ChangedRequest) -> ChangedDecision {
        self.asked
            .lock()
            .expect("the lock of the questions")
            .push(format!(
                "changed {}:{} {} {}",
                request.host,
                request.port,
                request.fingerprint_sha256,
                request.recorded_fingerprint_sha256
            ));
        ChangedDecision::Cancel
    }
}

/// The store the tests use — never the OS keyring.
fn a_store() -> Arc<dyn emuterra_secrets::SecretStore> {
    Arc::new(MemoryStore::new())
}

/// Runs the command with the seams a test chooses.
fn run(
    ctx: &Ctx,
    args: &ExecArgs,
    input: &[u8],
    decider: Arc<dyn HostKeyDecider>,
) -> cmd_exec::ExecResult {
    let mut reader = std::io::Cursor::new(input.to_vec());
    let mut seams = Seams {
        store: a_store(),
        input: &mut reader,
        stdin_is_terminal: false,
        decider,
    };
    cmd_exec::output_with(ctx, args, &mut seams)
}

/// Whether this platform can run a command on the fixture.
fn can_run_a_command() -> bool {
    cfg!(unix)
}

// ── the exit code ───────────────────────────────────────────────────────────

#[test]
fn the_remote_exit_status_is_the_exit_code() {
    if !can_run_a_command() {
        eprintln!("skipped: {NO_SHELL}");
        return;
    }
    let fixture = a_fixture();
    let ctx = fixture.ctx(None);
    let result = run(
        &ctx,
        &a_command(&["exit 7"]),
        b"",
        Arc::new(Recording::new(UnknownDecision::Cancel)),
    );
    assert_eq!(
        result.code,
        7,
        "the remote's status is the exit code (stderr: {})",
        String::from_utf8_lossy(&result.stderr)
    );
}

/// A remote command killed by a signal exits 128 + the signal, as OpenSSH
/// does, and says so. It used to print `signal KILL: ` and exit 0.
#[test]
fn a_remote_killed_by_a_signal_exits_128_plus_the_signal() {
    if !can_run_a_command() {
        eprintln!("skipped: {NO_SHELL}");
        return;
    }
    let fixture = a_fixture();
    let ctx = fixture.ctx(None);
    for (command, code, name) in [("kill -9 $$", 137, "KILL"), ("kill -15 $$", 143, "TERM")] {
        let result = run(
            &ctx,
            &a_command(&[command]),
            b"",
            Arc::new(Recording::new(UnknownDecision::Cancel)),
        );
        let stderr = String::from_utf8_lossy(&result.stderr).to_string();
        assert_eq!(result.code, code, "{command}: {stderr}");
        assert!(
            stderr.contains(&format!("remote command killed by signal {name}")),
            "{stderr}"
        );
    }
}

#[test]
fn a_command_that_worked_exits_zero() {
    if !can_run_a_command() {
        eprintln!("skipped: {NO_SHELL}");
        return;
    }
    let fixture = a_fixture();
    let ctx = fixture.ctx(None);
    let result = run(
        &ctx,
        &a_command(&["true"]),
        b"",
        Arc::new(Recording::new(UnknownDecision::Cancel)),
    );
    assert_eq!(
        result.code,
        0,
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
}

// ── the bytes ───────────────────────────────────────────────────────────────

#[test]
fn stdin_reaches_the_remote_and_stdout_comes_back_byte_for_byte() {
    if !can_run_a_command() {
        eprintln!("skipped: {NO_SHELL}");
        return;
    }
    let fixture = a_fixture();
    let ctx = fixture.ctx(None);
    // **Binary** bytes: a NUL, a byte that is not UTF-8, and the whole band
    // of the first two hundred and fifty-six values. A `String` could not
    // hold them, and that is the point.
    let mut payload: Vec<u8> = (0u8..=255).collect();
    payload.extend_from_slice(&[0x00, 0xff, 0xfe, 0x00]);
    let result = run(
        &ctx,
        &a_command(&["cat"]),
        &payload,
        Arc::new(Recording::new(UnknownDecision::Cancel)),
    );
    assert_eq!(
        result.code,
        0,
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        result.stdout, payload,
        "the bytes must come back unchanged — a command that pipes bytes around \
         cannot afford a lossy reading"
    );
}

#[test]
fn stderr_stays_on_stderr() {
    if !can_run_a_command() {
        eprintln!("skipped: {NO_SHELL}");
        return;
    }
    let fixture = a_fixture();
    let ctx = fixture.ctx(None);
    let result = run(
        &ctx,
        &a_command(&["echo out; echo err 1>&2"]),
        b"",
        Arc::new(Recording::new(UnknownDecision::Cancel)),
    );
    let stdout = String::from_utf8_lossy(&result.stdout);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stdout.contains("out"),
        "the output is on stdout: {stdout:?}"
    );
    assert!(
        !stdout.contains("err"),
        "the error is not on stdout: {stdout:?}"
    );
    assert!(stderr.contains("err"), "the error is on stderr: {stderr:?}");
    assert!(
        !stderr.contains("out"),
        "the output is not on stderr: {stderr:?}"
    );
}

// ── the host key ────────────────────────────────────────────────────────────

#[test]
fn an_unknown_host_key_is_asked_on_the_terminal_and_refused_without_one() {
    let fixture = a_fixture();
    let ctx = fixture.unknown_ctx();
    let decider = Arc::new(Recording::new(UnknownDecision::Cancel));
    let result = run(&ctx, &a_command(&["true"]), b"", decider.clone());

    // The **question** reached the decider, with the host and the
    // fingerprint — the two facts a person compares.
    let asked = decider.asked();
    assert_eq!(asked.len(), 1, "the host key was asked about: {asked:?}");
    assert!(asked[0].contains("127.0.0.1"), "the host: {asked:?}");
    assert!(asked[0].contains("SHA256:"), "the fingerprint: {asked:?}");

    // The refusal stopped the connect **before** a credential was sent.
    assert_eq!(
        result.code,
        8,
        "a refused trust decision is the configuration's own answer (stderr: {})",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        fixture._handle.authentications(),
        0,
        "no credential may be sent to a host whose key was not confirmed"
    );
}

#[test]
fn the_terminal_decider_refuses_when_there_is_no_terminal() {
    // The decider of the product, over a **pipe**: there is nobody to ask,
    // and the answer is a refusal.
    let notes: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = {
        let notes = Arc::clone(&notes);
        Arc::new(Mutex::new(move |line: String| {
            notes.lock().expect("the lock of the notes").push(line);
        }))
    };
    let decider = TtyDecider::new(
        Box::new(std::io::Cursor::new(b"yes\n".to_vec())),
        false,
        sink,
    );
    let request = UnknownRequest {
        host: "127.0.0.1".to_string(),
        port: 2222,
        algorithm: "ssh-ed25519".to_string(),
        fingerprint_sha256: "SHA256:abc".to_string(),
        fingerprint_md5: "aa:bb".to_string(),
        fingerprint_hex: "00112233".to_string(),
        bits: Some(256),
        strict: emuterra_sshconf::StrictMode::Ask,
        can_store: true,
    };
    let decision = decider.unknown(&request);
    assert_eq!(
        decision,
        UnknownDecision::Cancel,
        "a pipe cannot answer the host key question"
    );
    let said = notes.lock().expect("the lock of the notes").join("\n");
    assert!(
        said.contains("no terminal"),
        "the refusal says why: {said:?}"
    );
}

// ── the flags ───────────────────────────────────────────────────────────────

#[test]
fn the_forward_flags_are_parsed_and_not_refused() {
    let parsed = emuterra_cli::ssh_args::parse(
        &[
            "-L".to_string(),
            "8080:localhost:80".to_string(),
            ALIAS.to_string(),
        ],
        true,
    )
    .expect("the forward flag is parsed");
    assert_eq!(
        parsed.forwards,
        vec![emuterra_cli::ssh_args::ForwardFlag {
            letter: 'L',
            spec: "8080:localhost:80".to_string()
        }],
        "the flag is OpenSSH's and the forward engine is built"
    );
}

#[test]
fn the_glued_form_of_a_forward_flag_is_parsed() {
    let parsed = emuterra_cli::ssh_args::parse(
        &["-L8080:localhost:80".to_string(), ALIAS.to_string()],
        true,
    )
    .expect("the glued forward flag is parsed");
    assert_eq!(parsed.forwards.len(), 1);
    assert_eq!(parsed.forwards[0].spec, "8080:localhost:80");
}

#[test]
fn the_no_shell_flag_is_the_ssh_commands_own() {
    let refusal = emuterra_cli::ssh_args::parse(&["-N".to_string(), ALIAS.to_string()], true)
        .expect_err("`exec` has no `-N`");
    assert!(
        refusal.sentence().contains("emt ssh"),
        "the refusal names the command the flag belongs to: {}",
        refusal.sentence()
    );
}

#[test]
fn the_short_flags_are_off_when_the_setting_says_so() {
    let refusal = emuterra_cli::ssh_args::parse(
        &["-p".to_string(), "2222".to_string(), ALIAS.to_string()],
        false,
    )
    .expect_err("the short flag is refused");
    assert!(
        refusal.sentence().contains("cli.ssh_compat"),
        "the refusal names the setting: {:?}",
        refusal.sentence()
    );
}

#[test]
fn a_dash_o_option_reaches_the_resolution() {
    if !can_run_a_command() {
        eprintln!("skipped: {NO_SHELL}");
        return;
    }
    let fixture = a_fixture();
    // The configuration names the **wrong** port, and the command line names
    // the right one: OpenSSH's rule is "the first obtained value for each
    // parameter is used", and the command line is obtained first.
    let config = fixture.dir.join("wrong-port.config");
    let text = std::fs::read_to_string(&fixture.files.session_config).expect("the config");
    let wrong = text.replace(&format!("Port {}", fixture.files.port), "Port 65000");
    std::fs::write(&config, wrong).expect("the config is written");

    let ctx = Ctx {
        ssh_config: Some(config),
        settings_path: Some(fixture.dir.join("settings.toml")),
        ..Ctx::default()
    };
    std::fs::write(ctx.settings_path.as_ref().unwrap(), "").expect("the settings");

    let parsed = emuterra_cli::ssh_args::parse(
        &[
            "-o".to_string(),
            format!("Port={}", fixture.files.port),
            ALIAS.to_string(),
            "--".to_string(),
            "true".to_string(),
        ],
        true,
    )
    .expect("the flags are read");
    assert_eq!(
        parsed.options,
        vec![("Port".to_string(), format!("{}", fixture.files.port))]
    );

    let result = run(
        &ctx,
        &ExecArgs {
            host: ALIAS.to_string(),
            command: vec!["true".to_string()],
            options: parsed.options,
            ..ExecArgs::default()
        },
        b"",
        Arc::new(Recording::new(UnknownDecision::Cancel)),
    );
    assert_eq!(
        result.code,
        0,
        "the command line's port wins over the file's (stderr: {})",
        String::from_utf8_lossy(&result.stderr)
    );
}

// ── the exit codes ──────────────────────────────────────────────────────────

#[test]
fn legacy_exit_codes_make_an_own_failure_255() {
    let fixture = a_fixture();
    let ctx = fixture.ctx(Some("cli.exit_codes = \"legacy\"\n"));
    let result = run(
        &ctx,
        &ExecArgs {
            host: "no-such-host".to_string(),
            command: vec!["true".to_string()],
            ..ExecArgs::default()
        },
        b"",
        Arc::new(Recording::new(UnknownDecision::Cancel)),
    );
    assert_eq!(
        result.code,
        255,
        "the legacy style makes every own failure 255 (stderr: {})",
        String::from_utf8_lossy(&result.stderr)
    );

    let standard = fixture.ctx(None);
    let result = run(
        &standard,
        &ExecArgs {
            host: "no-such-host".to_string(),
            command: vec!["true".to_string()],
            ..ExecArgs::default()
        },
        b"",
        Arc::new(Recording::new(UnknownDecision::Cancel)),
    );
    assert_eq!(
        result.code, 5,
        "the standard style keeps the documented codes"
    );
}

// ── the unsupported directives ──────────────────────────────────────────────

#[test]
fn a_host_with_an_unsupported_directive_is_refused_before_the_dial() {
    let fixture = a_fixture();
    // The configuration carries a directive this build does not honour: the
    // person believes a connection goes through a proxy command, and it does
    // not.
    let config = fixture.dir.join("forward.config");
    let text = std::fs::read_to_string(&fixture.files.session_config).expect("the config");
    let with_forward = format!("{text}    ProxyCommand ssh -W %h:%p bastion\n");
    std::fs::write(&config, with_forward).expect("the config is written");
    let ctx = Ctx {
        ssh_config: Some(config.clone()),
        settings_path: Some(fixture.dir.join("settings.toml")),
        ..Ctx::default()
    };
    std::fs::write(ctx.settings_path.as_ref().unwrap(), "").expect("the settings");

    let result = run(
        &ctx,
        &a_command(&["true"]),
        b"",
        Arc::new(Recording::new(UnknownDecision::Cancel)),
    );
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert_eq!(result.code, 2, "a usage fault: {stderr}");
    assert!(
        stderr.contains("ProxyCommand"),
        "the refusal names the directive: {stderr}"
    );
    assert!(
        stderr.contains("forward.config:"),
        "the refusal names the file and the line: {stderr}"
    );
    assert_eq!(
        fixture._handle.connections(),
        0,
        "nothing may be dialled for a host this build refuses"
    );
}

// ── the binary ──────────────────────────────────────────────────────────────

#[test]
fn the_binary_runs_the_command_and_exits_with_its_status() {
    if !can_run_a_command() {
        eprintln!("skipped: {NO_SHELL}");
        return;
    }
    let fixture = a_fixture();
    let output = crate::test_profile::cli()
        .args([
            "exec",
            "--ssh-config",
            fixture.files.session_config.to_str().unwrap(),
            "--config",
            fixture.dir.join("settings.toml").to_str().unwrap(),
            ALIAS,
            "--",
            "echo",
            "hello",
        ])
        .output()
        .expect("emuterra runs");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stdout.contains("hello"),
        "the output is on stdout: {stdout:?} (stderr: {stderr:?})"
    );
    assert_eq!(output.status.code(), Some(0), "stderr: {stderr:?}");

    // And the **status** of the command is the status of the program.
    let output = crate::test_profile::cli()
        .args([
            "exec",
            "--ssh-config",
            fixture.files.session_config.to_str().unwrap(),
            "--config",
            fixture.dir.join("settings.toml").to_str().unwrap(),
            ALIAS,
            "--",
            "exit",
            "5",
        ])
        .output()
        .expect("emuterra runs");
    assert_eq!(
        output.status.code(),
        Some(5),
        "the remote's status is the program's status (stderr: {})",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The fixture's own directory — used by the tests that write beside it.
#[allow(dead_code)]
fn dir_of(fixture: &Fixture) -> &Path {
    &fixture.dir
}
