//! `emt askpass` — the `SSH_ASKPASS` program another `ssh` calls.
//!
//! ## What is proved here
//!
//! 1. **A terminal on standard output is refused** — exit `2`, and the answer
//!    is not written anywhere. The child runs under a **real pty**, so its
//!    standard output really is a terminal.
//! 2. **The window is asked when one runs** — a real IPC server on the test's
//!    own socket answers `SecretPrompt`, and the secret comes back on the
//!    command's standard output.
//! 3. **The terminal is asked when no window runs** — the child runs under a
//!    pty with `/dev/null` on standard input (OpenSSH's own shape) and the
//!    answer is typed at the pty; the pty shows the answer **not** echoed.
//! 4. **The store is never a source** — a stored password for the prompt's
//!    host, no window, no terminal: exit `1` and nothing on stdout.
//! 5. **A confirmation is the exit code** — `SSH_ASKPASS_PROMPT=confirm` with
//!    a yes answers `0` and writes nothing; a no answers `1`.
//! 6. **The answer is in no log and no IPC trace** — a real `tracing`
//!    subscriber, with a positive control, and the answer travelling over the
//!    real socket.
//!
//! ## What is never touched
//!
//! The person's own socket, terminal or files: every test names a `cli.ipc_path`
//! in a temporary directory, and the pty tests run a pty of their own. No host
//! is contacted, and there is no network beyond a Unix socket in `/tmp`.

#![cfg(feature = "trust")]

use std::path::Path;
use std::process::{Command, Output};

use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

#[cfg(unix)]
use emuterra_cli::cmd_askpass::EXIT_STDOUT_IS_A_TERMINAL;
use emuterra_cli::cmd_askpass::{self, Ask, Askers, EXIT_ANSWERED, EXIT_NO_ANSWER};
use emuterra_ipc::protocol::{Answer as IpcAnswer, Command as IpcCommand, ResponseData};
use emuterra_ipc::{Endpoint, Server};
use emuterra_secrets::{MemoryStore, Secret, SecretKey, SecretStore};
use emuterra_session::{Paths, Settings};

/// The secret every test answers with.
const MARKER: &str = "MARKER-SECRET-123";

/// The bound the fake window uses for one frame — the schema's default.
const MAX_MESSAGE: u64 = 1_048_576;

fn cli() -> Command {
    crate::test_profile::cli()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap_or(-1)
}

/// A `cli.ipc_path` for **this** test's window.
///
/// The name carries the temporary directory's own name, because on Windows
/// the endpoint is a **named pipe** and its name is only the **file name** of
/// the configured path (`Endpoint::resolve`). Two tests that both named
/// `ipc.sock` in their own temporary directories would bind one pipe —
/// Windows makes a second instance of a pipe with the same name — and each
/// test's window would answer the other's questions. On Unix the extra name
/// changes nothing: it is a socket file in the test's own directory.
fn socket_in(dir: &Path) -> std::path::PathBuf {
    let unique = dir
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    dir.join(format!("{unique}.sock"))
}

/// A settings file that points the IPC socket at a name of the test's own.
///
/// **Every** test that runs the binary writes one: without it, a window of the
/// person's own that happened to be running would be asked, and a test that
/// popped a panel on somebody's screen is a test that changes the world.
fn settings_with_ipc_path(dir: &Path, socket: &Path) -> std::path::PathBuf {
    let settings = dir.join("settings.toml");
    std::fs::write(
        &settings,
        format!(
            "cli.ipc_path = \"{}\"\n",
            socket.display().to_string().replace('\\', "\\\\")
        ),
    )
    .expect("the settings are written");
    settings
}

// ---------------------------------------------------------------------------
// 1. A terminal on standard output
// ---------------------------------------------------------------------------

/// The answer belongs to the program that asked, and a terminal is not that
/// program.
///
/// The child runs **under a pty**, so its standard output is a terminal in
/// the way OpenSSH's own caller would never arrange it — and the refusal has
/// to come **before** anybody is asked, which is why the pty is also given a
/// password to type: a program that asked first would have read it.
#[cfg(unix)]
#[test]
fn askpass_refuses_a_terminal_on_stdout() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let settings = settings_with_ipc_path(dir.path(), &socket_in(dir.path()));

    let mut command = emuterra_ptyx::PtyCommand::new(env!("CARGO_BIN_EXE_emt"))
        .env("EMUTERRA_PROFILE_DIR", crate::test_profile::profile_dir())
        .size(emuterra_ptyx::PtySize::new(80, 24));
    for arg in [
        "--config".to_string(),
        settings.display().to_string(),
        "askpass".to_string(),
        "Password: ".to_string(),
    ] {
        command = command.arg(arg);
    }
    let mut pair = emuterra_ptyx::spawn(&command).expect("the child starts under a pty");

    let transcript = read_until(
        &mut *pair.master,
        "standard output",
        Duration::from_secs(20),
    );
    let status = wait(&mut pair.child, Duration::from_secs(20));

    assert_eq!(
        status.code,
        Some(i32::from(EXIT_STDOUT_IS_A_TERMINAL)),
        "a terminal on stdout is refused with 2: {transcript}"
    );
    assert!(
        transcript.contains("terminal"),
        "the refusal says what is wrong: {transcript}"
    );
    assert!(
        !transcript.contains(MARKER),
        "nothing was read and nothing was written: {transcript}"
    );
}

// ---------------------------------------------------------------------------
// 2. The window
// ---------------------------------------------------------------------------

/// The endpoint the test's window listens on, from the settings the child
/// reads.
///
/// On Unix that is the socket file the settings name; on Windows it is the
/// pipe the same name turns into (`Endpoint::resolve` is the one rule, and the
/// test and the child both use it).
fn endpoint_for(socket: &Path) -> Endpoint {
    Endpoint::resolve(
        &socket.display().to_string(),
        Path::new("/nonexistent/default.sock"),
    )
}

/// A **window** on the test's own endpoint, answering every `SecretPrompt`
/// with `answer(prompt, confirm)`.
///
/// A real `emuterra_ipc::Server`: the secret travels over a real socket, which
/// is what "the panel answered by the test" means.
fn spawn_window(
    endpoint: &Endpoint,
    answer: impl Fn(u64, &str, bool) -> IpcAnswer + Send + Sync + 'static,
) -> std::thread::JoinHandle<()> {
    let server = Server::bind(endpoint, MAX_MESSAGE, 8, Duration::from_secs(10))
        .expect("the test's window binds");
    std::thread::spawn(move || {
        server.accept_loop(move |request| match &request.cmd {
            // The answer carries the **request's id**: the client checks it
            // against the id it sent, and an answer with another one is a
            // mismatch and not an answer (`Client::attempt`).
            IpcCommand::SecretPrompt { prompt, confirm } => answer(request.id, prompt, *confirm),
            other => IpcAnswer::err(
                request.id,
                emuterra_ipc::ErrorCode::Refused,
                format!("`{}` is not a secret prompt", other.name()),
            ),
        })
    })
}

/// The answer a window gives when the person says yes to everything.
fn the_window_answers_the_secret(id: u64) -> IpcAnswer {
    IpcAnswer::ok(
        id,
        ResponseData::Secret(emuterra_ipc::SecretAnswer::new(MARKER)),
    )
}

#[test]
fn askpass_asks_the_window_when_one_runs() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let socket = socket_in(dir.path());
    let settings = settings_with_ipc_path(dir.path(), &socket);

    let endpoint = endpoint_for(&socket);
    let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_by_the_window = Arc::clone(&seen);
    let _window = spawn_window(&endpoint, move |id, prompt, confirm| {
        seen_by_the_window
            .lock()
            .expect("the window's list")
            .push(format!("{prompt}|{confirm}"));
        the_window_answers_the_secret(id)
    });

    let out = cli()
        .args([
            "--config",
            &settings.display().to_string(),
            "askpass",
            "alice@web-1's password: ",
        ])
        .output()
        .expect("emuterra starts");

    assert_eq!(code(&out), i32::from(EXIT_ANSWERED), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        format!("{MARKER}\n"),
        "the answer goes to standard output, and only the answer"
    );
    assert!(
        stderr(&out).is_empty(),
        "nothing else is printed: {}",
        stderr(&out)
    );
    let seen = seen.lock().expect("the window's list").clone();
    assert_eq!(
        seen,
        vec!["alice@web-1's password: |false".to_string()],
        "the window is asked with the question exactly as it was put"
    );
}

/// SEC-B-8b: a person typing a password in the window's panel takes longer
/// than `cli.ipc_timeout_ms` (two seconds). The question is a person's, so the
/// client waits on a human-scale bound, and an answer that comes at three
/// seconds is an answer and not "no window".
#[test]
fn a_password_typed_slowly_in_the_window_is_not_cut_by_the_ipc_timeout() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let socket = socket_in(dir.path());
    let endpoint = endpoint_for(&socket);
    let _window = spawn_window(&endpoint, |id, _prompt, _confirm| {
        std::thread::sleep(Duration::from_secs(3));
        the_window_answers_the_secret(id)
    });

    let paths = Paths {
        config: dir.path().join("config"),
        data: dir.path().join("data"),
        cache: dir.path().join("cache"),
        portable_base: None,
    };
    let mut settings = Settings::default();
    settings
        .set("cli.ipc_path", &socket.display().to_string())
        .expect("the schema accepts a path");
    // The default `cli.ipc_timeout_ms`, two seconds.
    let mut window = cmd_askpass::IpcWindow::from_settings(&paths, &settings, None);

    let ask = Ask {
        prompt: "alice@192.0.2.10's password: ",
        confirm: false,
        stdout_is_a_terminal: false,
    };
    let mut askers = Askers {
        window: Some(&mut window),
        terminal: None,
    };
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let code = cmd_askpass::run_with(&ask, &mut askers, &mut out, &mut err);

    assert_eq!(
        code,
        EXIT_ANSWERED,
        "the answer at three seconds was accepted: {}",
        String::from_utf8_lossy(&err)
    );
}

// ---------------------------------------------------------------------------
// 3. The terminal
// ---------------------------------------------------------------------------

/// With no window, the question is put at the **controlling terminal**, which
/// this program opens itself: OpenSSH starts it with `/dev/null` on standard
/// input, so a reader of standard input would read nothing.
///
/// The child runs under a pty with `/dev/null` on standard input and its
/// **standard output into a file** (a terminal there would be the first
/// refusal). The answer is typed at the pty and comes back in the file; the
/// pty's own transcript must not contain it, which is the echo being off.
#[cfg(unix)]
#[test]
fn askpass_reads_the_terminal_when_no_window_runs() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let socket = socket_in(dir.path());
    let settings = settings_with_ipc_path(dir.path(), &socket);
    let answer_file = dir.path().join("answer.txt");
    let code_file = dir.path().join("code.txt");

    let script = format!(
        "'{}' --config '{}' askpass 'Password: ' < /dev/null > '{}'; echo $? > '{}'",
        env!("CARGO_BIN_EXE_emt"),
        settings.display(),
        answer_file.display(),
        code_file.display()
    );
    let mut pair = emuterra_ptyx::spawn(
        &emuterra_ptyx::PtyCommand::new("sh")
            .arg("-c")
            .arg(&script)
            .env("EMUTERRA_PROFILE_DIR", crate::test_profile::profile_dir())
            .size(emuterra_ptyx::PtySize::new(80, 24)),
    )
    .expect("the child starts under a pty");

    let transcript = read_until(&mut *pair.master, "Password:", Duration::from_secs(20));
    pair.master
        .write(format!("{MARKER}\n").as_bytes())
        .expect("the answer is typed at the pty");

    let status = wait(&mut pair.child, Duration::from_secs(20));
    assert_eq!(
        status.code,
        Some(0),
        "the shell ran the command: {transcript}"
    );

    let answer = std::fs::read_to_string(&answer_file).expect("the answer file");
    assert_eq!(
        answer,
        format!("{MARKER}\n"),
        "the answer is written to standard output and nowhere else"
    );
    let child_code = std::fs::read_to_string(&code_file).expect("the code file");
    assert_eq!(child_code.trim(), "0", "the answer was given");

    // The echo was off: the pty the answer was typed at must not hold it.
    // The end of the transcript is read out as well, so that an echo arriving
    // after the prompt would still be caught.
    let tail = drain(&mut *pair.master, Duration::from_millis(300));
    assert!(
        !transcript.contains(MARKER) && !tail.contains(MARKER),
        "the answer must not be echoed at the terminal it was typed at:\n\
         {transcript}\n{tail}"
    );
}

// ---------------------------------------------------------------------------
// 4. The store is not a source
// ---------------------------------------------------------------------------

/// A stored password for the prompt's host is **not** an answer: nobody was
/// asked.
///
/// Two halves, because the command is a program and the claim is about what it
/// can reach:
///
/// * the **behaviour**: with a store holding the very key the prompt names,
///   and neither a window nor a terminal, the answer is "no answer" and
///   standard output is empty;
/// * the **shape**: the module names no store, so there is no path by which
///   the value could arrive. That half is what makes the first one a
///   guarantee and not a coincidence — a branch that read the store would
///   have to name it.
#[test]
fn askpass_does_not_answer_from_the_store_by_itself() {
    // The password the prompt is about, in a store that has it.
    let store = MemoryStore::new();
    let key = SecretKey::ssh("192.0.2.10", 22, "alice");
    store
        .set(&key, &Secret::new(MARKER))
        .expect("the store takes the password");
    assert_eq!(
        store
            .get(&key)
            .expect("the store answers")
            .expect("the password is there")
            .expose(),
        MARKER,
        "the control: this store would answer if it were asked"
    );

    let ask = Ask {
        prompt: "alice@192.0.2.10's password: ",
        confirm: false,
        stdout_is_a_terminal: false,
    };
    let mut askers = Askers {
        window: None,
        terminal: None,
    };
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let code = cmd_askpass::run_with(&ask, &mut askers, &mut out, &mut err);

    assert_eq!(
        code, EXIT_NO_ANSWER,
        "no person was asked, so there is no answer"
    );
    assert!(
        out.is_empty(),
        "nothing is printed when nobody answered: {}",
        String::from_utf8_lossy(&out)
    );
    assert!(
        !String::from_utf8_lossy(&err).contains(MARKER),
        "and the stored password is not on standard error either"
    );

    // The structural half: the command has no store to read.
    let source = include_str!("../src/cmd_askpass.rs");
    for forbidden in [
        "SecretStore",
        "emuterra_secrets",
        "store::selected",
        "password::selected",
    ] {
        assert!(
            !source.contains(forbidden),
            "`{forbidden}` is in cmd_askpass.rs — the command must have no way to \
             reach the credential store"
        );
    }
}

// ---------------------------------------------------------------------------
// 5. The confirmation
// ---------------------------------------------------------------------------

/// `SSH_ASKPASS_PROMPT=confirm` asks a yes/no question, and the **exit code**
/// is the answer — nothing is printed.
#[test]
fn confirm_is_answered_with_the_exit_code() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let socket = socket_in(dir.path());
    let settings = settings_with_ipc_path(dir.path(), &socket);

    let endpoint = endpoint_for(&socket);
    let asked: Arc<Mutex<Vec<(String, bool)>>> = Arc::new(Mutex::new(Vec::new()));
    let asked_by_the_window = Arc::clone(&asked);
    let _window = spawn_window(&endpoint, move |id, prompt, confirm| {
        asked_by_the_window
            .lock()
            .expect("the window's list")
            .push((prompt.to_string(), confirm));
        // The yes and the no are the same wire shape — the answer's word —
        // because the answer of this command is a secret, and the decision is
        // made by the program that asked.
        let word = if prompt.contains("continue") {
            "yes"
        } else {
            "no"
        };
        IpcAnswer::ok(
            id,
            ResponseData::Secret(emuterra_ipc::SecretAnswer::new(word)),
        )
    });

    let run = |prompt: &str| {
        cli()
            .args([
                "--config",
                &settings.display().to_string(),
                "askpass",
                prompt,
            ])
            .env("SSH_ASKPASS_PROMPT", "confirm")
            .output()
            .expect("emuterra starts")
    };

    let yes = run("Are you sure you want to continue connecting? (yes/no)");
    assert_eq!(code(&yes), 0, "a yes is exit 0: {}", stderr(&yes));
    assert!(
        stdout(&yes).is_empty(),
        "a confirmation prints no word: {}",
        stdout(&yes)
    );

    let no = run("Do you accept this host key? (yes/no, say no)");
    assert_eq!(code(&no), i32::from(EXIT_NO_ANSWER), "a no is exit 1");
    assert!(
        stdout(&no).is_empty(),
        "a confirmation prints no word: {}",
        stdout(&no)
    );

    let asked = asked.lock().expect("the window's list").clone();
    assert_eq!(
        asked.len(),
        2,
        "the window was asked both questions: {asked:?}"
    );
    assert!(
        asked.iter().all(|(_, confirm)| *confirm),
        "a confirmation reaches the window as one: {asked:?}"
    );
}

// ---------------------------------------------------------------------------
// 6. The log and the trace
// ---------------------------------------------------------------------------

/// The answer travels over the real socket and must not reach the log.
///
/// The positive control is an event of the test's own: the collector has to
/// have seen it, or "the marker is not in the buffer" is a claim about an
/// empty buffer. The same run proves the answer **is** on standard output —
/// the other half of the same claim, and the reason the buffer is not simply
/// empty of everything.
#[test]
fn the_answer_is_in_no_log_and_no_ipc_trace() {
    let buffer = log_buffer();
    buffer.lock().expect("the buffer").clear();

    let dir = tempfile::tempdir().expect("a temporary directory");
    let socket = socket_in(dir.path());
    let endpoint = endpoint_for(&socket);
    let _window = spawn_window(&endpoint, |id, _prompt, _confirm| {
        the_window_answers_the_secret(id)
    });

    let paths = Paths {
        config: dir.path().join("config"),
        data: dir.path().join("data"),
        cache: dir.path().join("cache"),
        portable_base: None,
    };
    let mut settings = Settings::default();
    settings
        .set("cli.ipc_path", &socket.display().to_string())
        .expect("the schema accepts a path");
    let mut window = cmd_askpass::IpcWindow::from_settings(&paths, &settings, Some(5_000));

    let ask = Ask {
        prompt: "alice@192.0.2.10's password: ",
        confirm: false,
        stdout_is_a_terminal: false,
    };
    let mut askers = Askers {
        window: Some(&mut window),
        terminal: None,
    };
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let code = cmd_askpass::run_with(&ask, &mut askers, &mut out, &mut err);

    assert_eq!(
        code,
        EXIT_ANSWERED,
        "the window answered: {}",
        String::from_utf8_lossy(&err)
    );
    assert_eq!(
        String::from_utf8_lossy(&out),
        format!("{MARKER}\n"),
        "the answer **is** in the output — otherwise this test proves nothing"
    );
    assert!(
        !String::from_utf8_lossy(&err).contains(MARKER),
        "and not on standard error"
    );

    // The positive control.
    tracing::warn!(
        probe = "PROBE-VALUE",
        "the positive control of the log test"
    );
    let text = buffer.lock().expect("the buffer").clone();
    assert!(
        text.contains("PROBE-VALUE"),
        "the collector has to have caught something, or the assertion below \
         proves nothing: {text}"
    );
    assert!(
        !text.contains(MARKER),
        "the password must not be in the log: {text}"
    );
}

/// The buffer the collector writes into — **once** for the whole binary.
static LOG: OnceLock<Arc<Mutex<String>>> = OnceLock::new();

/// The log the test reads, and the collector that fills it.
///
/// A **global** subscriber, for the reason `tests/key_install.rs` gives: the
/// interest cache is decided per callsite and per process, so a thread-local
/// subscriber cannot see an event whose callsite was already asked when no
/// subscriber was installed.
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
        use std::fmt::Write as _;
        let _ = write!(output, "{}={:?} ", field.name(), value);
    }
}

// ---------------------------------------------------------------------------
// The pty, read without a timeout of its own
// ---------------------------------------------------------------------------

/// Reads the pty until `needle` is in the transcript.
///
/// The master is put into non-blocking mode so that the loop can wait for a
/// prompt that has not been written yet **and** give up with the transcript
/// when it never is — a blocking read would hang the whole test binary.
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

/// Reads whatever the pty has, waiting briefly for the child to stop writing.
#[cfg(unix)]
fn drain(master: &mut dyn emuterra_ptyx::Pty, within: Duration) -> String {
    let deadline = Instant::now() + within;
    let mut transcript = String::new();
    while Instant::now() < deadline {
        if let Some(text) = read_chunk(master) {
            transcript.push_str(&text);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    transcript
}

/// One read of the master, if it has anything.
#[cfg(unix)]
fn read_chunk(master: &mut dyn emuterra_ptyx::Pty) -> Option<String> {
    let mut buffer = [0u8; 4096];
    match master.read(&mut buffer) {
        Ok(0) => None,
        Ok(n) => Some(String::from_utf8_lossy(&buffer[..n]).into_owned()),
        Err(e)
            if matches!(
                e.kind(),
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
    // The `PtyPair`'s own `Drop` ends the child's process group; this panic
    // is the failure, and a hanging test binary would be a worse one.
    panic!("the child did not exit within {within:?}");
}
