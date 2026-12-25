//! `emt ssh` — the interactive session.
//!
//! ## What is proved here
//!
//! 1. **the session's bytes go through the terminal, and the terminal is
//!    restored afterwards** — the raw mode is a guard, and the guard is
//!    dropped when the session ends;
//! 2. **a resize of the local terminal reaches the remote** — the
//!    `window-change` the fixture records;
//! 3. **`-T` asks for no terminal at all**;
//! 4. **the record holds the output and never the input** — a password typed
//!    at a remote prompt is input;
//! 5. **the password question is asked on the terminal**;
//! 6. **a host whose config carries a `ProxyCommand` is refused before the
//!    dial**.
//!
//! ## The fixture
//!
//! The server is the in-process `russh::server` from `emuterra-sshcore`'s
//! `test-support` feature — a real key exchange over loopback. **No real host
//! is contacted**: the config names `127.0.0.1` and a port the test itself
//! opened.

#![cfg(feature = "trust")]

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_cli::cmd_ssh::{self, Input, Pty, Screen, Seams, SshArgs};
use emuterra_cli::Ctx;
use emuterra_core::host_key::{
    ChangedDecision, ChangedRequest, HostKeyDecider, UnknownDecision, UnknownRequest,
};
use emuterra_secrets::MemoryStore;
use emuterra_sshcore::test_support::ServerOptions;
use emuterra_sshcore::test_support::TestServerHandle;
use emuterra_sshcore::test_support::{
    ed25519_key, spawn, write_fixture, FixtureFiles, LatencyRelay,
};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

use crate::drive::{child_under_a_pty, until_seen, wait_for, PATIENCE};

/// The alias the fixture's configuration uses.
const ALIAS: &str = "fixture";

/// The server, the files and the runtime — the three things a test needs.
struct Fixture {
    /// The runtime that serves the server.
    _runtime: Runtime,
    /// The handle: it dies with the fixture.
    handle: TestServerHandle,
    /// The files the client needs.
    files: FixtureFiles,
    /// The directory the fixture lives in.
    dir: PathBuf,
    /// The **latency relay** the client is pointed at, when the fixture was
    /// asked for one. It is held because its task lives on `_runtime`, and a
    /// relay that goes away mid-session is a session that goes with it.
    _relay: Option<LatencyRelay>,
    /// Removes the directory when the fixture is dropped (declared last, so
    /// it goes after the server and the runtime).
    _guard: tempfile::TempDir,
}

impl Fixture {
    /// The context the command runs with.
    fn ctx(&self) -> Ctx {
        let settings_path = self.dir.join("settings.toml");
        std::fs::write(&settings_path, "").expect("the settings are written");
        Ctx {
            ssh_config: Some(self.files.session_config.clone()),
            settings_path: Some(settings_path),
            ..Ctx::default()
        }
    }
}

/// Raises the fixture: a server and the files of a client.
fn a_fixture_with(options: ServerOptions) -> Fixture {
    a_fixture_at(options, None)
}

/// Raises the fixture behind a **slow link**: the same server, reached through
/// [`LatencyRelay`], so every byte pays `one_way` on its way in and the same on
/// its way out — an 80 ms round trip with 40 ms.
fn a_slow_fixture_with(options: ServerOptions, one_way: Duration) -> Fixture {
    a_fixture_at(options, Some(one_way))
}

/// The one builder: `latency` is the **one-way** delay of the relay the client
/// is pointed at, or `None` for the bare loopback.
fn a_fixture_at(mut options: ServerOptions, latency: Option<Duration>) -> Fixture {
    let runtime = Runtime::new().expect("a runtime");
    let listener = runtime
        .block_on(TcpListener::bind(("127.0.0.1", 0)))
        .expect("the listener is bound");
    let port = listener.local_addr().expect("the address").port();

    // The **relay** comes first, because it is the port the client is told
    // about: the fixture's own port is the relay's target, and a session that
    // went straight to it would be a session that skipped the link.
    let relay = latency.map(|one_way| {
        runtime
            .block_on(LatencyRelay::start(port, one_way))
            .expect("the relay listens")
    });
    let client_port = relay.as_ref().map_or(port, LatencyRelay::port);

    let host_key = ed25519_key();
    let client_key = ed25519_key();
    let guard = tempfile::Builder::new()
        .prefix("emuterra-ssh-")
        .tempdir()
        .expect("the directory of the test");
    let dir = guard.path().to_path_buf();
    let files = write_fixture(&dir, client_port, "tester", &host_key, &client_key)
        .expect("the fixture's files are written");

    // The server presents **the fixture's** host key, and it accepts the
    // client's key — the two ends cannot disagree.
    options.host_key = host_key;
    if options.password.is_none() {
        options.authorized_keys = vec![client_key.public_key().clone()];
    }

    let handle = runtime.block_on(spawn(options, listener));
    Fixture {
        _runtime: runtime,
        handle,
        files,
        dir,
        _relay: relay,
        _guard: guard,
    }
}

/// The fixture in its **echo** mode: what the client sends comes back.
fn an_echoing_fixture() -> Fixture {
    a_fixture_with(ServerOptions::default())
}

/// The **echo** fixture that answers the end of a **pipe's** input the way a
/// real shell does — it exits — for the tests that drive a session with an input
/// that is no terminal at all.
///
/// The status is the one the session has to report, and `0` is the ordinary
/// answer of a test about the terminal and the forwards, not about the status.
fn an_echoing_fixture_that_exits_on_eof() -> Fixture {
    a_fixture_with(ServerOptions {
        shell_exits_on_eof: Some(0),
        ..Default::default()
    })
}

/// A decider that **accepts** every host key.
struct Accepting;

impl HostKeyDecider for Accepting {
    fn unknown(&self, _request: &UnknownRequest) -> UnknownDecision {
        UnknownDecision::ConnectOnce
    }

    fn changed(&self, _request: &ChangedRequest) -> ChangedDecision {
        ChangedDecision::ConnectAnyway
    }
}

/// An input that is **over** at once — the session's own end.
struct NoInput;

impl Input for NoInput {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Ok(0)
    }
}

/// An input that hands over the bytes it was given and then ends.
struct BytesInput {
    bytes: std::io::Cursor<Vec<u8>>,
}

impl Input for BytesInput {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.bytes.read(buf)
    }
}

/// An input that waits for the bytes **the test** sends, and ends when the
/// test drops the sender.
struct ChannelInput {
    receiver: Receiver<Vec<u8>>,
    /// Whether that place is a **terminal** — it is, in this test.
    terminal: bool,
}

impl Input for ChannelInput {
    fn is_terminal(&self) -> bool {
        self.terminal
    }

    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self.receiver.recv() {
            Ok(bytes) => {
                let n = bytes.len().min(buf.len());
                buf[..n].copy_from_slice(&bytes[..n]);
                Ok(n)
            }
            Err(_) => Ok(0),
        }
    }
}

/// The terminal's size — a fact **the test** changes.
struct FakeScreen {
    shared: Arc<Mutex<(u16, u16)>>,
    last: (u16, u16),
}

impl Screen for FakeScreen {
    fn size(&mut self) -> Option<(u16, u16)> {
        Some(*self.shared.lock().expect("the size"))
    }

    fn changed(&mut self) -> Option<(u16, u16)> {
        let current = *self.shared.lock().expect("the size");
        if current == self.last {
            return None;
        }
        self.last = current;
        Some(current)
    }
}

/// A **sink** that keeps what was written to it.
#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Sink {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().expect("the sink")).into_owned()
    }
}

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("the sink").extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The seams of a test.
fn seams(input: Box<dyn Input>) -> Seams {
    Seams {
        store: Arc::new(MemoryStore::new()),
        decider: Arc::new(Accepting),
        password_input: Arc::new(Mutex::new(Box::new(std::io::empty()))),
        password_input_is_terminal: true,
        notes: Arc::new(Mutex::new(|_line: String| {})),
        input,
        screen: Box::new(FakeScreen {
            shared: Arc::new(Mutex::new((80, 24))),
            last: (80, 24),
        }),
        output: Box::new(Sink::default()),
        record: None,
    }
}

/// Waits until `what` is true, and fails rather than hanging the test.
fn wait_until(what: impl Fn() -> bool, within: Duration, what_is: &str) {
    let deadline = Instant::now() + within;
    while Instant::now() < deadline {
        if what() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("{what_is} did not happen within {within:?}");
}

// ---------------------------------------------------------------------------
// 1. The terminal
// ---------------------------------------------------------------------------

/// The session's bytes go **through the terminal**, and the terminal is
/// **restored** when the session ends.
///
/// The child runs **under a pty**, so its standard input is a terminal in the
/// way a person's is — and the raw mode the session needs is entered and
/// left. The `stty -a` after the session is the proof: the echo is back.
#[cfg(unix)]
#[test]
fn a_session_echoes_through_the_pty_and_the_terminal_is_restored_after() {
    let fixture = a_fixture_with(ServerOptions {
        exec_reply: Some("hello from the remote\n".to_string()),
        ..Default::default()
    });
    let ctx = fixture.ctx();
    let termios = fixture.dir.join("termios.txt");
    let script = format!(
        "'{}' ssh --ssh-config '{}' --config '{}' {} -- true ; stty -a <&0 > '{}'",
        env!("CARGO_BIN_EXE_emt"),
        fixture.files.session_config.display(),
        ctx.settings_path.as_ref().expect("the settings").display(),
        ALIAS,
        termios.display(),
    );
    let command = emuterra_ptyx::PtyCommand::new("sh")
        .arg("-c")
        .arg(script)
        .size(emuterra_ptyx::PtySize::new(80, 24));
    let mut pair = emuterra_ptyx::spawn(&command).expect("the child starts under a pty");

    let transcript = read_until(
        &mut *pair.master,
        "hello from the remote",
        Duration::from_secs(30),
    );
    let status = wait(&mut pair.child, Duration::from_secs(30));
    assert_eq!(status.code, Some(0), "the session ended: {transcript}");

    let settings = std::fs::read_to_string(&termios).expect("the termios are written");
    let words: Vec<&str> = settings.split_whitespace().collect();
    assert!(
        words.contains(&"echo"),
        "the terminal's echo is back after the session: {settings}"
    );
    assert!(
        !words.contains(&"-echo"),
        "the terminal's echo is back after the session: {settings}"
    );
}

// ---------------------------------------------------------------------------
// 2. The resize
// ---------------------------------------------------------------------------

/// A resize of the **local** terminal reaches the remote.
///
/// The fixture records every `pty-req` and every `window-change`, and the
/// change is the second one: the first carries the terminal's name.
#[test]
fn a_resize_of_the_local_terminal_reaches_the_remote() {
    let fixture = an_echoing_fixture();
    let (sender, receiver) = mpsc::channel::<Vec<u8>>();
    let size = Arc::new(Mutex::new((80u16, 24u16)));
    let shared = Arc::clone(&size);
    let config = fixture.files.session_config.clone();
    let dir = fixture.dir.clone();

    let worker = std::thread::spawn(move || {
        let settings_path = dir.join("settings.toml");
        std::fs::write(&settings_path, "").expect("the settings are written");
        let ctx = Ctx {
            ssh_config: Some(config),
            settings_path: Some(settings_path),
            ..Ctx::default()
        };
        let mut seams = seams(Box::new(ChannelInput {
            receiver,
            terminal: true,
        }));
        seams.screen = Box::new(FakeScreen {
            shared,
            last: (80, 24),
        });
        cmd_ssh::session_with(
            &ctx,
            &SshArgs {
                host: ALIAS.to_string(),
                ..SshArgs::default()
            },
            &mut seams,
        )
    });

    // The session is up when the terminal was asked for.
    wait_until(
        || !fixture.handle.pty_requests().is_empty(),
        Duration::from_secs(20),
        "the terminal was asked for",
    );
    // The terminal changes its size.
    *size.lock().expect("the size") = (100, 40);
    wait_until(
        || {
            fixture
                .handle
                .pty_requests()
                .iter()
                .any(|request| request.cols == 100 && request.rows == 40)
        },
        Duration::from_secs(20),
        "the change of the size reached the remote",
    );
    // The session ends when the input ends.
    drop(sender);
    let result = worker.join().expect("the session ends");
    assert_eq!(result.code, 0, "the session ended: {}", result.message);
}

// ---------------------------------------------------------------------------
// 3. `-T`
// ---------------------------------------------------------------------------

/// `-T` asks for **no terminal** — and the shell is still there.
#[test]
fn minus_capital_t_requests_no_pty() {
    // The fixture **exits on the end of the input**: the session's own input is
    // `NoInput`, a pipe that is over at once, and a client that now waits for
    // the remote (as OpenSSH does) needs a remote that answers.
    let fixture = an_echoing_fixture_that_exits_on_eof();
    let ctx = fixture.ctx();
    let mut seams = seams(Box::new(NoInput));
    let result = cmd_ssh::session_with(
        &ctx,
        &SshArgs {
            host: ALIAS.to_string(),
            pty: Pty::Never,
            ..SshArgs::default()
        },
        &mut seams,
    );
    assert_eq!(result.code, 0, "the session ended: {}", result.message);
    assert!(
        fixture.handle.pty_requests().is_empty(),
        "no terminal was asked for: {:?}",
        fixture.handle.pty_requests()
    );
    assert_eq!(
        fixture.handle.shell_requests(),
        1,
        "the shell was asked for all the same"
    );
}

// ---------------------------------------------------------------------------
// 4. The record
// ---------------------------------------------------------------------------

/// The record holds the session's **output** and never its **input**.
///
/// A password typed at a remote prompt is input, and a record that held it
/// would be a secret on disk.
#[test]
fn record_writes_the_output_and_never_the_input() {
    // The fixture's **exec reply** is the output, and not a command run by a
    // local shell: the claim is about what `--record` writes, and the shell
    // the fixture would need for a real command is `/bin/sh` — a program
    // Windows does not have (the fixture says so in its own `run_shell`). The
    // reply travels the same channel the shell's output would.
    let fixture = a_fixture_with(ServerOptions {
        exec_reply: Some("hello".to_string()),
        ..Default::default()
    });
    let ctx = fixture.ctx();
    let record = Sink::default();
    let mut seams = seams(Box::new(BytesInput {
        bytes: std::io::Cursor::new(b"the-secret-password\n".to_vec()),
    }));
    seams.record = Some(Box::new(record.clone()));
    let result = cmd_ssh::session_with(
        &ctx,
        &SshArgs {
            host: ALIAS.to_string(),
            command: vec!["printf hello".to_string()],
            ..SshArgs::default()
        },
        &mut seams,
    );
    assert_eq!(result.code, 0, "the command ended: {}", result.message);
    let recorded = record.text();
    assert!(
        recorded.contains("hello"),
        "the output is in the record: {recorded:?}"
    );
    assert!(
        !recorded.contains("the-secret-password"),
        "the input is not in the record: {recorded:?}"
    );
}

// ---------------------------------------------------------------------------
// 5. The password
// ---------------------------------------------------------------------------

/// The password question is asked **on the terminal**, and the typed answer
/// reaches the host.
///
/// The claim is measured where a person would measure it: the session connects,
/// and the host authenticates once.
#[test]
fn the_password_question_is_asked_on_the_terminal() {
    let mut pair = child_under_a_pty(
        "ssh::the_typed_password_helper_takes_a_terminal",
        "EMUTERRA_TEST_SSH_HELPER",
    );
    let mut seen = String::new();
    until_seen(&mut seen, &mut *pair.master, "SSH-DONE", PATIENCE);
    assert!(
        seen.contains("SSH-TTY-yes"),
        "the helper's standard input really is a terminal the reader can turn \
         the echo off on:\n{seen}"
    );
    assert!(
        seen.contains("SSH-ASKED-true"),
        "the question was asked, and its own words say it is about a password:\n{seen}"
    );
    assert!(
        seen.contains("SSH-AUTH-true"),
        "the password was given to the host:\n{seen}"
    );
    assert!(
        seen.contains("SSH-CODE-0"),
        "and the session ended well:\n{seen}"
    );
    assert!(
        !seen.contains("s3cret"),
        "the password is in no line the terminal shows:\n{seen}"
    );
    let status = wait_for(&mut pair.child, PATIENCE);
    assert!(status.success(), "the helper ended cleanly:\n{seen}");
    drop(pair);
}

/// The child half of [`the_password_question_is_asked_on_the_terminal`], run
/// **by name** under a pty and only when the parent says so — the rule every
/// half that takes the terminal keeps.
#[test]
#[ignore = "the child half of the typed-password test: it guards a real standard input"]
fn the_typed_password_helper_takes_a_terminal() {
    if std::env::var_os("EMUTERRA_TEST_SSH_HELPER").is_none() {
        eprintln!("the helper runs only as the child of its own test");
        return;
    }
    // **The premise**: a terminal whose echo can be turned off. Dropped before
    // the session — the reader under proof makes its own guard.
    match emuterra_ptyx::terminal::EchoOff::new() {
        Ok(guard) if guard.changed() => {
            println!("SSH-TTY-yes");
        }
        Ok(_) => {
            println!("SSH-TTY-no");
            std::io::stdout().flush().expect("the line is written");
            std::process::exit(7);
        }
        Err(why) => {
            println!("SSH-TTY-no {why}");
            std::io::stdout().flush().expect("the line is written");
            std::process::exit(7);
        }
    }
    std::io::stdout().flush().expect("the line is written");

    let fixture = a_fixture_with(ServerOptions {
        password: Some("s3cret".to_string()),
        // The session's input is `NoInput` — a pipe that is over at once — and
        // a client that waits for the remote (as OpenSSH does) needs a shell
        // that answers the end of its input by exiting.
        shell_exits_on_eof: Some(0),
        ..Default::default()
    });
    let ctx = fixture.ctx();
    let asked: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = {
        let asked = Arc::clone(&asked);
        Arc::new(Mutex::new(move |line: String| {
            asked.lock().expect("the questions").push(line);
        }))
    };
    let mut seams = seams(Box::new(NoInput));
    seams.notes = sink;
    seams.password_input = Arc::new(Mutex::new(Box::new(std::io::Cursor::new(
        b"s3cret\n".to_vec(),
    ))));
    let result = cmd_ssh::session_with(
        &ctx,
        &SshArgs {
            host: ALIAS.to_string(),
            ..SshArgs::default()
        },
        &mut seams,
    );
    // The markers first, the verdicts after: a parent waiting on `SSH-DONE`
    // has to see the answer even when the answer is no.
    println!("SSH-CODE-{}", result.code);
    println!("SSH-AUTH-{}", fixture.handle.authentications() >= 1);
    let asked = asked.lock().expect("the questions").clone().join("\n");
    println!("SSH-ASKED-{}", asked.contains("password"));
    println!("SSH-DONE");
    std::io::stdout().flush().expect("the lines are written");
    assert_eq!(result.code, 0, "the session connected: {}", result.message);
}

// ---------------------------------------------------------------------------
// 6. The unsupported directive
// ---------------------------------------------------------------------------

/// A host whose config carries a **`ProxyCommand`** is refused, and **nothing
/// is dialled**.
#[test]
fn a_host_with_a_proxy_command_is_refused_and_not_dialled() {
    let fixture = an_echoing_fixture();
    let config = fixture.dir.join("proxy.config");
    let text = std::fs::read_to_string(&fixture.files.session_config).expect("the config");
    std::fs::write(&config, format!("{text}    ProxyCommand nc %h %p\n"))
        .expect("the config is written");
    let settings_path = fixture.dir.join("settings.toml");
    std::fs::write(&settings_path, "").expect("the settings are written");
    let ctx = Ctx {
        ssh_config: Some(config.clone()),
        settings_path: Some(settings_path),
        ..Ctx::default()
    };
    let mut seams = seams(Box::new(NoInput));
    let result = cmd_ssh::session_with(
        &ctx,
        &SshArgs {
            host: ALIAS.to_string(),
            ..SshArgs::default()
        },
        &mut seams,
    );
    assert_eq!(result.code, 2, "a usage fault: {}", result.message);
    assert!(
        result.message.contains("ProxyCommand"),
        "the refusal names the directive: {}",
        result.message
    );
    assert_eq!(
        fixture.handle.connections(),
        0,
        "nothing may be dialled for a host this build refuses"
    );
}

// ---------------------------------------------------------------------------
// 7. The forwards
//    ---------------------------------------------------------------------------

/// A host whose config carries a **`LocalForward`** is **not** refused: the
/// directive is honoured, and the forward runs for the life of the session.
#[test]
fn a_host_with_a_local_forward_is_not_refused() {
    let fixture = an_echoing_fixture_that_exits_on_eof();
    let config = fixture.dir.join("forward.config");
    let text = std::fs::read_to_string(&fixture.files.session_config).expect("the config");
    std::fs::write(
        &config,
        format!("{text}    LocalForward 38471 localhost:80\n"),
    )
    .expect("the config is written");
    let settings_path = fixture.dir.join("settings.toml");
    std::fs::write(&settings_path, "").expect("the settings are written");
    let ctx = Ctx {
        ssh_config: Some(config.clone()),
        settings_path: Some(settings_path),
        ..Ctx::default()
    };
    let mut seams = seams(Box::new(NoInput));
    let result = cmd_ssh::session_with(
        &ctx,
        &SshArgs {
            host: ALIAS.to_string(),
            ..SshArgs::default()
        },
        &mut seams,
    );
    assert_eq!(result.code, 0, "the session ended: {}", result.message);
    assert!(
        !result.message.contains("LocalForward"),
        "a forward is not a refusal: {}",
        result.message
    );
    assert_eq!(
        fixture.handle.shell_requests(),
        1,
        "the host was dialled and the shell was asked for"
    );
}

/// **`-N`** without a forward is refused: there is nothing to keep open, and
/// the sentence says what to give.
#[test]
fn minus_capital_n_without_a_forward_is_refused() {
    let fixture = an_echoing_fixture();
    let ctx = fixture.ctx();
    let mut seams = seams(Box::new(NoInput));
    let result = cmd_ssh::session_with(
        &ctx,
        &SshArgs {
            host: ALIAS.to_string(),
            no_shell: true,
            ..SshArgs::default()
        },
        &mut seams,
    );
    assert_eq!(result.code, 2, "a usage fault: {}", result.message);
    assert!(
        result.message.contains("-N") && result.message.contains("-L"),
        "the refusal names the flag and what to give: {}",
        result.message
    );
    assert_eq!(
        fixture.handle.connections(),
        0,
        "nothing may be dialled for a command this build refuses"
    );
}

// ---------------------------------------------------------------------------
// 8. The end of a session — the remote ended, so this program must too
// ---------------------------------------------------------------------------

/// The **product's** `emt ssh`, started under a pty with the fixture's
/// config — the shape a person's terminal gives it.
///
/// `EMUTERRA_SSH_CONFIG` is pointed at a file that does not exist even though
/// `--ssh-config` names the fixture: a test must never read the machine's own
/// ssh config, and the guard is set as well as the flag so that a path through
/// the resolver that ignores the flag still cannot reach a real host tree.
#[cfg(unix)]
fn the_product_on_a_terminal(
    fixture: &Fixture,
    ctx: &Ctx,
    arguments: &[&str],
) -> emuterra_ptyx::PtyPair {
    let settings = ctx.settings_path.as_ref().expect("the settings");
    let mut command = emuterra_ptyx::PtyCommand::new(env!("CARGO_BIN_EXE_emt"))
        .env("EMUTERRA_PROFILE_DIR", crate::test_profile::profile_dir())
        .arg("ssh")
        .arg("--ssh-config")
        .arg(&fixture.files.session_config)
        .arg("--config")
        .arg(settings)
        .env("EMUTERRA_SSH_CONFIG", fixture.dir.join("no-such-config"))
        .size(emuterra_ptyx::PtySize::new(80, 24));
    for argument in arguments {
        command = command.arg(argument);
    }
    emuterra_ptyx::spawn(&command).expect("the product starts under a pty")
}

/// Reads the pty until the child **exits**, and fails rather than hanging the
/// test binary.
///
/// The failure kills the child first — it is the test's own — so a red test
/// leaves no session running.
#[cfg(unix)]
fn the_transcript_until_exit(
    pair: &mut emuterra_ptyx::PtyPair,
    within: Duration,
) -> (String, emuterra_ptyx::ExitStatus) {
    pair.master
        .set_nonblocking(true)
        .expect("the pty's master can be non-blocking");
    let deadline = Instant::now() + within;
    let mut transcript = String::new();
    loop {
        if let Some(text) = read_chunk(&mut *pair.master) {
            transcript.push_str(&text);
        }
        match pair.child.try_wait() {
            Ok(Some(status)) => return (transcript, status),
            Ok(None) => {}
            Err(error) => panic!("the child could not be waited for: {error}"),
        }
        if Instant::now() >= deadline {
            let _ = pair.master.kill();
            panic!("the session did not end within {within:?}: {transcript}");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// An **interactive** session ends when the shell on the remote ends.
///
/// This is the reported defect: `ssh` printed `logout` and then waited for
/// ever, because the pump waited for a terminal read that never returns. The
/// fixture's shell sends its last line, its exit status, its end-of-file and
/// its close — the order a real server sends — and this program must exit.
#[cfg(unix)]
#[test]
fn an_interactive_session_exits_when_the_remote_ends() {
    let fixture = a_fixture_with(ServerOptions {
        shell_exits_with: Some("DONE\n".to_string()),
        ..Default::default()
    });
    let ctx = fixture.ctx();
    let mut pair = the_product_on_a_terminal(&fixture, &ctx, &["--headless", ALIAS]);
    let (transcript, status) = the_transcript_until_exit(&mut pair, Duration::from_secs(30));
    assert_eq!(
        status.code,
        Some(0),
        "the session ended with the remote: {transcript}"
    );
    assert!(
        transcript.contains("DONE"),
        "the shell's output arrived before the session ended: {transcript}"
    );
}

/// A **command on a terminal** (`-t`) ends when the command ends.
///
/// The command's own path is the same `pump`, so it ends the same way.
#[cfg(unix)]
#[test]
fn a_command_on_a_terminal_exits_when_the_remote_ends() {
    let fixture = a_fixture_with(ServerOptions {
        exec_reply: Some("DONE\n".to_string()),
        ..Default::default()
    });
    let ctx = fixture.ctx();
    let mut pair = the_product_on_a_terminal(
        &fixture,
        &ctx,
        &["-t", "--headless", ALIAS, "--", "echo DONE"],
    );
    let (transcript, status) = the_transcript_until_exit(&mut pair, Duration::from_secs(30));
    assert_eq!(
        status.code,
        Some(0),
        "the command ended with the remote: {transcript}"
    );
    assert!(
        transcript.contains("DONE"),
        "the command's output arrived before the session ended: {transcript}"
    );
}

/// The **control**: a shell that is still running is **not** closed.
///
/// The fix for the test above must not be a timer. A session whose remote
/// program is still there stays open however long nothing happens — here the
/// terminal says nothing at all for two seconds, which is what a person
/// reading the screen does, and the session is still alive at the end of it.
///
/// The child is the test's own and is killed after the claim is read; the
/// pty's `Drop` reaps it.
#[cfg(unix)]
#[test]
fn a_session_whose_program_is_still_running_is_not_closed() {
    let fixture = a_fixture_with(ServerOptions {
        greeting: Some("ready\n".to_string()),
        ..Default::default()
    });
    let ctx = fixture.ctx();
    let mut pair = the_product_on_a_terminal(&fixture, &ctx, &["--headless", ALIAS]);
    let transcript = read_until(&mut *pair.master, "ready", Duration::from_secs(20));
    std::thread::sleep(Duration::from_secs(2));
    assert!(
        pair.child
            .try_wait()
            .expect("the child is waited for")
            .is_none(),
        "the session was closed while the remote program was still running: {transcript}"
    );
    pair.master
        .kill()
        .expect("the child the test started is killed");
}

/// The cause without a pty of this machine: the **remote** ends while the
/// **terminal** stays open and says nothing.
///
/// This is the honest shape of the defect in one process — an input that never
/// returns (`ChannelInput` blocks until the test sends, and the test never
/// does) and a remote that has closed. It needs no `script`, no child process
/// and no Unix, so the Windows job runs it too; the pty tests above are the
/// product-level shape.
#[test]
fn a_session_whose_terminal_never_ends_ends_when_the_remote_does() {
    let fixture = a_fixture_with(ServerOptions {
        shell_exits_with: Some("DONE\n".to_string()),
        ..Default::default()
    });
    let (sender, receiver) = mpsc::channel::<Vec<u8>>();
    let output = Sink::default();
    let sink = output.clone();
    let config = fixture.files.session_config.clone();
    let dir = fixture.dir.clone();

    let (answer, heard) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let settings_path = dir.join("settings.toml");
        std::fs::write(&settings_path, "").expect("the settings are written");
        let ctx = Ctx {
            ssh_config: Some(config),
            settings_path: Some(settings_path),
            ..Ctx::default()
        };
        let mut seams = seams(Box::new(ChannelInput {
            receiver,
            terminal: true,
        }));
        seams.output = Box::new(sink);
        let result = cmd_ssh::session_with(
            &ctx,
            &SshArgs {
                host: ALIAS.to_string(),
                ..SshArgs::default()
            },
            &mut seams,
        );
        let _ = answer.send(result);
    });

    // The terminal is **still open**: the sender lives in this test and is
    // never used, which is a person who typed nothing.
    match heard.recv_timeout(Duration::from_secs(30)) {
        Ok(result) => {
            assert_eq!(result.code, 0, "the session ended: {}", result.message);
            let text = output.text();
            assert!(
                text.contains("DONE"),
                "the shell's output arrived before the session ended: {text:?}"
            );
        }
        Err(_) => {
            // The session is stuck and the worker cannot be recovered: the
            // failure is the claim, and the process ends the thread.
            drop(sender);
            panic!("the session did not end although the remote had ended");
        }
    }
    drop(sender);
    worker.join().expect("the session's thread ends");
}

// ---------------------------------------------------------------------------
// 9. The slow link — the end of the input is **not** the end of the session
// ---------------------------------------------------------------------------

/// `emt ssh --headless HOST` whose standard input is a **pipe that is
/// already at its end**, over a link with an 80 ms round trip.
///
/// The defect `budgets-rest` found and that this test was written to keep away:
/// over `ci/latency-proxy.py` the program exited 0 with an **empty** stdout,
/// while Git's own `ssh` over the same relay printed the fixture's greeting. The
/// two halves of the claim are the two halves of the OpenSSH answer — the
/// **output** that was still on its way, and the **status** the remote reports
/// when it finishes — and the relay is what makes the race a fact instead of a
/// coincidence: the first byte arrives 40 ms after the input is over, so a
/// client that ends the session at the end of the input cannot possibly print
/// it.
#[test]
fn a_headless_session_over_a_slow_link_waits_for_the_remote() {
    let greeting = "the greeting of a slow host\n";
    let fixture = a_slow_fixture_with(
        ServerOptions {
            greeting: Some(greeting.to_string()),
            // A real shell exits when its input ends, and says what it exited
            // with. It is not `0` here on purpose: the status has to be a fact
            // the client had to **wait** for.
            shell_exits_on_eof: Some(3),
            ..Default::default()
        },
        Duration::from_millis(40),
    );
    let output = Sink::default();
    let sink = output.clone();
    let config = fixture.files.session_config.clone();
    let dir = fixture.dir.clone();

    let (answer, heard) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let settings_path = dir.join("settings.toml");
        std::fs::write(&settings_path, "").expect("the settings are written");
        let ctx = Ctx {
            ssh_config: Some(config),
            settings_path: Some(settings_path),
            ..Ctx::default()
        };
        // `NoInput`: the standard input of `emt ssh --headless HOST < /dev/null`,
        // and **not** a terminal — the shape the defect needed.
        let mut seams = seams(Box::new(NoInput));
        seams.output = Box::new(sink);
        let result = cmd_ssh::session_with(
            &ctx,
            &SshArgs {
                host: ALIAS.to_string(),
                ..SshArgs::default()
            },
            &mut seams,
        );
        let _ = answer.send(result);
    });

    match heard.recv_timeout(Duration::from_secs(60)) {
        Ok(result) => {
            let text = output.text();
            assert!(
                text.contains("the greeting of a slow host"),
                "the remote's first bytes arrived before the session ended: {text:?}"
            );
            assert_eq!(
                result.code, 3,
                "the headless session exits with the status the remote reported: {text:?} {}",
                result.message
            );
        }
        Err(_) => {
            // A session that waits for a remote that never ends is the other
            // half of the defect; the claim is the failure, and the fixture
            // goes with the process.
            panic!("the headless session did not end within 60 s of an 80 ms link");
        }
    }
    worker.join().expect("the session's thread ends");
}

// ---------------------------------------------------------------------------
// The pty, read without a timeout of its own
// ---------------------------------------------------------------------------

/// Reads the pty until `needle` is in the transcript.
#[cfg(unix)]
fn read_until(master: &mut dyn emuterra_ptyx::Pty, needle: &str, within: Duration) -> String {
    master
        .set_nonblocking(true)
        .expect("the pty's master can be non-blocking");
    let deadline = Instant::now() + within;
    let mut transcript = String::new();
    while Instant::now() < deadline {
        if let Some(text) = read_chunk(master) {
            transcript.push_str(&text);
        }
        if transcript.contains(needle) {
            return transcript;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("`{needle}` was not written within {within:?}: {transcript}");
}

/// One read of the master, if it has anything.
#[cfg(unix)]
fn read_chunk(master: &mut dyn emuterra_ptyx::Pty) -> Option<String> {
    let mut buffer = [0u8; 4096];
    match master.read(&mut buffer) {
        Ok(0) => None,
        Ok(n) => Some(String::from_utf8_lossy(&buffer[..n]).into_owned()),
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
            ) =>
        {
            None
        }
        Err(_) => None,
    }
}

/// Waits for the child, and fails rather than hanging the test binary.
#[cfg(unix)]
fn wait(child: &mut emuterra_ptyx::PtyChild, within: Duration) -> emuterra_ptyx::ExitStatus {
    let deadline = Instant::now() + within;
    while Instant::now() < deadline {
        if let Ok(Some(status)) = child.try_wait() {
            return status;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the child did not exit within {within:?}");
}

/// Keeps the unused import honest: the channel's own timeout is read in the
/// tests that wait for the input.
#[allow(dead_code)]
fn _the_channel_can_time_out(receiver: &Receiver<Vec<u8>>) -> bool {
    matches!(
        receiver.recv_timeout(Duration::from_millis(1)),
        Err(RecvTimeoutError::Timeout)
    )
}
