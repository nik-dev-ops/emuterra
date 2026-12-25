//! `emt askpass` — the `SSH_ASKPASS` program another `ssh` calls.
//!
//! # The protocol it implements
//!
//! OpenSSH's askpass protocol is four facts and no file format:
//!
//! * the **question** is `argv[1]`, exactly as the program that asked wrote
//!   it (`alice@web-1's password: `);
//! * the **answer** is written to **standard output**, and nothing else is;
//! * a **non-zero exit** means "no answer", and the program that asked
//!   cancels;
//! * `SSH_ASKPASS_PROMPT=confirm` asks a **yes/no** question instead, and the
//!   answer is the **exit code** — `0` is yes and `1` is no, because a caller
//!   that asked "are you sure?" wants a decision and not a string.
//!
//! # Where the answer comes from, in this order
//!
//! 1. **The running window**, over the IPC socket: `SecretPrompt { prompt,
//!    confirm }`, and the window shows a masked panel naming the program that
//!    asked.
//! 2. **The terminal**, when no window answers: `/dev/tty` on Unix and
//!    `CONIN$` on Windows, with the **echo off**. Not the standard input —
//!    OpenSSH starts this program with `/dev/null` there, and the secret is
//!    typed at the controlling terminal.
//! 3. **Nowhere**: exit `1` and print nothing.
//!
//! # The three refusals
//!
//! * **`stdout` is a terminal** → exit `2`. The answer belongs to the program
//!   that asked; a terminal is not that program, and a secret written to the
//!   screen is a secret in the scrollback. This is checked **before** anybody
//!   is asked, so a person is never prompted for a secret that is then
//!   refused.
//! * **No person** → no answer, **even when the store holds the very password
//!   the prompt names**. This command has no store and no key: it is not a
//!   `use` in this file, not an argument, and not a branch. *Use saved* is a
//!   **button on the window's panel**, and a button is a person's act; a
//!   program asking a question is not.
//! * **The answer is in no log and no trace** — no `Debug`, no `tracing`
//!   event, no IPC trace. The answer lives in a `String` for the length of one
//!   function and goes to the handle it was asked for.
//!
//! # Why the IPC call is **not** retried
//!
//! The client's `cli.ipc_retries` exists so that a request that was lost does
//! not fail. For a **person's** question a retry is wrong: a window that takes
//! longer than the client's wait would be asked a **second** time, and the
//! person would see two panels for one password. So this command makes **one**
//! attempt, and a timeout means "no window answered" and the terminal is tried
//! instead.
//!
//! # Why the request's **id** is unique
//!
//! The window's dedup table answers a request whose id it has already answered
//! — that is what makes a **retry** safe. But the client's own counter starts
//! at one in **every process**, and two `askpass` runs are two processes:
//! without a unique id, the second question would be answered with the **first
//! one's secret**. So every question here carries its own id, and the command
//! does not retry (and so has nothing to keep the id for).

use std::io::{Read, Write};
use std::time::Duration;

use emuterra_ipc::protocol::{Response, ResponseData};
use emuterra_ipc::{Client, Command as IpcCommand, Endpoint};
use emuterra_session::{IpcSettings, Paths, Settings};

use crate::Ctx;

/// The answer was given: it is on standard output (or, for a confirmation,
/// it was a yes).
pub const EXIT_ANSWERED: u8 = 0;

/// Nobody could be asked — no window, no terminal — or the person said no.
///
/// The same code for both, because the protocol has one meaning for it: the
/// program that asked is cancelled.
pub const EXIT_NO_ANSWER: u8 = 1;

/// Standard output is a terminal, so the answer would go to the screen.
pub const EXIT_STDOUT_IS_A_TERMINAL: u8 = 2;

/// The **word** a window or a terminal answers for "yes".
///
/// The answer of a confirmation travels as text (the IPC answer carries a
/// secret and the terminal carries a line), so the word is the contract. It is
/// trimmed and compared without case, because a person types `Yes`.
const CONFIRM_YES: &str = "yes";

/// Whether OpenSSH asked for a **confirmation** (`SSH_ASKPASS_PROMPT=confirm`).
///
/// Read from the environment and not from a flag: OpenSSH sets the variable
/// itself, and a flag would be a second way to say the same thing that no
/// caller of this program would use.
pub fn confirm_is_asked() -> bool {
    std::env::var("SSH_ASKPASS_PROMPT")
        .map(|value| value.trim().eq_ignore_ascii_case("confirm"))
        .unwrap_or(false)
}

/// Where an answer may come from.
///
/// The two sources are **traits** and not calls, because a test cannot open
/// the person's window and cannot type at the test runner's terminal: the test
/// answers as the window does, and the answer goes through the same function
/// the product uses.
pub trait Window {
    /// Ask the window, and say what happened.
    fn ask(&mut self, prompt: &str, confirm: bool) -> Answer;
}

/// The terminal — the second source, and the only one without a window.
pub trait Terminal {
    /// Ask at the terminal; `None` when there is no terminal to ask at.
    fn ask(&mut self, prompt: &str, confirm: bool) -> Option<String>;
}

/// What a window said.
pub enum Answer {
    /// The person answered.
    Given(String),
    /// There is no window to ask — try the next source.
    ///
    /// A connection that is refused, a timeout, or a window too old to know
    /// the command are all this: the question was not put to anybody.
    NoWindow,
    /// The window was asked and there is **no** answer (the person said no,
    /// or the panel was closed). The message is the window's own sentence.
    Refused(String),
}

/// The two sources, for one question.
///
/// `None` means "there is no such source", which is what the tests use to
/// stand at the third case — nowhere to ask — without arranging a machine
/// that has neither a window nor a terminal.
pub struct Askers<'a> {
    /// The window, when one may be running.
    pub window: Option<&'a mut dyn Window>,
    /// The terminal, when there is one.
    pub terminal: Option<&'a mut dyn Terminal>,
}

/// One question, and the facts the answer depends on.
pub struct Ask<'a> {
    /// The question, exactly as the program that asked wrote it.
    pub prompt: &'a str,
    /// Whether the answer is a yes/no decision (`SSH_ASKPASS_PROMPT=confirm`).
    pub confirm: bool,
    /// Whether **standard output** is a terminal — the first refusal.
    pub stdout_is_a_terminal: bool,
}

/// The product path: what the binary calls.
pub fn run(ctx: &Ctx, prompt: &str) -> u8 {
    let mut window = IpcWindow::from_context(ctx);
    let mut terminal = TtyTerminal::new();
    let mut askers = Askers {
        window: window.as_mut().map(|w| w as &mut dyn Window),
        terminal: Some(&mut terminal as &mut dyn Terminal),
    };
    let ask = Ask {
        prompt,
        confirm: confirm_is_asked(),
        stdout_is_a_terminal: stdout_is_a_terminal(),
    };
    let mut out = std::io::stdout().lock();
    let mut err = std::io::stderr().lock();
    run_with(&ask, &mut askers, &mut out, &mut err)
}

/// The same, with the sources, the streams and the terminal fact handed in.
///
/// Every claim this module makes is a claim about **bytes**: what went to
/// standard output, what went to standard error, and what was asked of whom.
/// A test cannot see the process's own stdout, so the streams are arguments —
/// the same shape `emt secret` uses for its own output (`lib.rs`).
pub fn run_with(
    ask: &Ask<'_>,
    askers: &mut Askers<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    // The first refusal, and **before** anybody is asked: a secret written to
    // a terminal is in the scrollback, the recording and the person's
    // shoulders' view, and prompting for it first would be worse than
    // useless.
    if ask.stdout_is_a_terminal {
        let _ = writeln!(
            err,
            "✗ the answer would go to a terminal\n  \
             `askpass` writes the secret to the program that asked, on its standard \
             output; a terminal is not that program.\n  \
             Run this only from a program that redirects the answer, or let the \
             program ask you itself."
        );
        return EXIT_STDOUT_IS_A_TERMINAL;
    }

    let window_answer = askers
        .window
        .as_deref_mut()
        .map(|window| window.ask(ask.prompt, ask.confirm));
    let answer = match window_answer {
        Some(Answer::Given(answer)) => Some(answer),
        Some(Answer::NoWindow) | None => ask_the_terminal(askers, ask),
        Some(Answer::Refused(message)) => {
            // The person was asked and there is no answer. The sentence is the
            // window's and it does not hold the secret by construction (the
            // panel's own rule); it is printed because a caller that sees
            // "cancelled" with no reason is worse off.
            let _ = writeln!(err, "✗ {message}");
            None
        }
    };

    let Some(answer) = answer else {
        return EXIT_NO_ANSWER;
    };

    if ask.confirm {
        // The decision **is** the answer: nothing is printed, because a yes/no
        // that also printed a word would be a second answer to the same
        // question.
        return if is_yes(&answer) {
            EXIT_ANSWERED
        } else {
            EXIT_NO_ANSWER
        };
    }

    // The one place the secret leaves this program. `writeln!` and not
    // `print!`: OpenSSH reads a **line**, and an answer without its newline
    // would make the caller wait for one.
    if writeln!(out, "{answer}")
        .and_then(|()| out.flush())
        .is_err()
    {
        // A closed pipe: the program that asked is gone, so there is nobody
        // left to answer.
        return EXIT_NO_ANSWER;
    }
    EXIT_ANSWERED
}

/// The second source, or nothing.
fn ask_the_terminal(askers: &mut Askers<'_>, ask: &Ask<'_>) -> Option<String> {
    let terminal = askers.terminal.as_mut()?;
    terminal.ask(ask.prompt, ask.confirm)
}

/// Whether an answer means yes.
fn is_yes(answer: &str) -> bool {
    answer.trim().eq_ignore_ascii_case(CONFIRM_YES)
}

/// An id that no other question of this machine carries.
///
/// The rule is the protocol's own (`emuterra_ipc::unique_request_id`): the
/// window's dedup table answers a request whose id it has already answered,
/// and the table is shared by every client of the socket.
fn unique_id() -> u64 {
    emuterra_ipc::unique_request_id()
}

/// Whether the process's **standard output** is a terminal.
pub fn stdout_is_a_terminal() -> bool {
    use std::io::IsTerminal;
    std::io::stdout().is_terminal()
}

// ---------------------------------------------------------------------------
// The window
// ---------------------------------------------------------------------------

/// The running window, over the IPC socket.
pub struct IpcWindow {
    client: Client,
}

impl IpcWindow {
    /// The window this program's settings name, or `None` when the settings
    /// cannot be read.
    ///
    /// A settings file that exists and cannot be read is **not** a reason to
    /// refuse an answer: the person asked for a password, and the defaults
    /// name a socket like any other file. The settings are read through the
    /// **lenient** loader for that reason (`Ctx::settings_lenient`), and a
    /// profile that is not there is still a fault — `main` has already refused
    /// it before any command runs.
    pub fn from_context(ctx: &Ctx) -> Option<Self> {
        let settings = ctx.settings_lenient().ok()?;
        Some(Self::from_settings(
            &Paths::resolve(),
            &settings,
            ctx.timeout,
        ))
    }

    /// The client for these settings.
    pub fn from_settings(paths: &Paths, settings: &Settings, timeout_ms: Option<u64>) -> Self {
        let ipc = IpcSettings::from_settings(paths, settings);
        let endpoint = Endpoint::resolve(settings.str_or_default("cli.ipc_path"), &ipc.socket);
        // The question is a **person's**: they type into the window's panel,
        // which takes longer than `cli.ipc_timeout_ms` (two seconds, the bound
        // on a peer that is a program). The wait is the human-scale bound the
        // window keeps the panel open for; only an explicit `--timeout`
        // shortens it (SEC-B-8b).
        let timeout = timeout_ms
            .map(Duration::from_millis)
            .unwrap_or(emuterra_ipc::SECRET_PROMPT_TIMEOUT);
        // **No retries** — see the module's own reason: a retried question
        // asks the person twice.
        Self {
            client: Client::new(endpoint, timeout, 0, ipc.max_message_bytes),
        }
    }

    /// The endpoint this window would be asked at — for a message, never for
    /// an answer.
    pub fn endpoint(&self) -> &Endpoint {
        self.client.endpoint()
    }
}

impl Window for IpcWindow {
    fn ask(&mut self, prompt: &str, confirm: bool) -> Answer {
        let command = IpcCommand::SecretPrompt {
            prompt: prompt.to_string(),
            confirm,
        };
        // The **id is unique per question**, and not the client's own
        // counter: the window's dedup table answers a request whose id it has
        // already answered, and the client's counter starts at one in **every
        // process**. Two `askpass` runs — two passwords, two people — would
        // therefore carry the same id, and the second one would be answered
        // with the **first one's secret**.
        //
        // A retry would need the same id again, which is why this command
        // makes one attempt and does not retry (see the module's own reason).
        let id = unique_id();
        match self.client.call_with_id(id, command) {
            Ok(answer) => match answer.response {
                Response::Ok(ResponseData::Secret(secret)) => {
                    Answer::Given(secret.expose().to_string())
                }
                // The command's answer **is** a secret, and a window that
                // answered with an ordinary value answered something else. It
                // is not a secret and it is not an answer, so it is refused
                // rather than printed.
                Response::Ok(_) => Answer::Refused(
                    "the window answered the question with something that is not an answer"
                        .to_string(),
                ),
                // A window too old to know the command: the question was not
                // put to anybody, so the terminal is asked.
                Response::Err {
                    code: emuterra_ipc::ErrorCode::NotBuilt { .. },
                    ..
                } => Answer::NoWindow,
                Response::Err { code, message } => Answer::Refused(format!(
                    "the window could not ask: {} ({code})",
                    // The message is the window's own sentence about *why*
                    // there is no answer — never the answer.
                    message.replace('\n', " ")
                )),
            },
            // A refused connection, a socket that is not there, a timeout:
            // in all three no window **answered**, which is the fact this
            // decision needs.
            Err(_) => Answer::NoWindow,
        }
    }
}

impl std::fmt::Debug for IpcWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IpcWindow")
            .field("endpoint", &self.client.endpoint().describe())
            .finish()
    }
}

// ---------------------------------------------------------------------------
// The terminal
// ---------------------------------------------------------------------------

/// The controlling terminal, with the echo off for a secret.
pub struct TtyTerminal {
    /// Where the question is written and the answer is read — `/dev/tty` on
    /// Unix, `CONIN$` on Windows. `None` when it could not be opened, which is
    /// the honest "there is no person here".
    tty: Option<Tty>,
}

impl TtyTerminal {
    /// The real controlling terminal.
    pub fn new() -> Self {
        Self { tty: Tty::open() }
    }

    /// A terminal a test can arrange — a pty in the tests.
    pub fn with(tty: Option<Tty>) -> Self {
        Self { tty }
    }
}

impl Default for TtyTerminal {
    fn default() -> Self {
        Self::new()
    }
}

impl Terminal for TtyTerminal {
    fn ask(&mut self, prompt: &str, confirm: bool) -> Option<String> {
        let tty = self.tty.as_mut()?;
        tty.ask(prompt, confirm)
    }
}

/// The terminal as a pair of handles: one to read the answer from, one to
/// write the question to.
///
/// Two handles and not one, because Windows has two (`CONIN$` and
/// `CONOUT$`) and a type that only existed on Unix would have to be special
/// everywhere else.
pub struct Tty {
    input: std::fs::File,
    output: std::fs::File,
    /// The console handle for the echo guard on Windows (`CONIN$` has no
    /// descriptor), and the descriptor itself on Unix.
    #[cfg(unix)]
    input_fd: std::os::fd::RawFd,
}

impl Tty {
    /// Opens the controlling terminal, or says there is none.
    #[cfg(unix)]
    pub fn open() -> Option<Self> {
        use std::os::fd::AsRawFd;
        let input = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/tty")
            .ok()?;
        let output = input.try_clone().ok()?;
        let input_fd = input.as_raw_fd();
        Some(Self {
            input,
            output,
            input_fd,
        })
    }

    /// The Windows half: `CONIN$` and `CONOUT$`.
    #[cfg(windows)]
    pub fn open() -> Option<Self> {
        let input = std::fs::OpenOptions::new().read(true).open("CONIN$").ok()?;
        let output = std::fs::OpenOptions::new()
            .write(true)
            .open("CONOUT$")
            .ok()?;
        Some(Self { input, output })
    }

    /// Asks the question at this terminal.
    ///
    /// The echo is off for a **secret** and left alone for a **confirmation**:
    /// a yes/no is not a secret, and a person who cannot see the `y` they typed
    /// wonders whether the terminal heard them.
    ///
    /// The difference is who owns the terminal and what a non-answer costs:
    /// this guard is asked on `/dev/tty` / `CONIN$` that **this program
    /// opened**, and the answer belongs to the `ssh` that is waiting — a
    /// non-answer here is a non-zero exit and **no attempt at all**, not a
    /// protected read. The choice is made in this method alone (`echo_off` has
    /// no other caller), and types in the clear **only** where the console
    /// itself refused to hide.
    pub fn ask(&mut self, prompt: &str, confirm: bool) -> Option<String> {
        let _ = self.output.write_all(prompt.as_bytes());
        let _ = self.output.flush();

        let echo = if confirm { None } else { self.echo_off() };
        let answer = self.read_a_line();
        drop(echo);

        // The line the person's Enter did not draw: the echo was off, so the
        // cursor is still beside the question.
        let _ = self.output.write_all(b"\n");
        let _ = self.output.flush();

        answer
    }

    /// The echo off on this terminal, if it can be turned off. The `None` is
    /// the read **in the clear** — deliberate, scoped, and named once in
    /// [`Tty::ask`](Self::ask); it is not the shared reader's rule.
    #[cfg(unix)]
    fn echo_off(&self) -> Option<emuterra_ptyx::terminal::EchoOff> {
        emuterra_ptyx::terminal::EchoOff::on(self.input_fd).ok()
    }

    /// The echo off on this console, if it can be turned off — the same named
    /// exception as the Unix half.
    #[cfg(windows)]
    fn echo_off(&self) -> Option<emuterra_ptyx::terminal::EchoOff> {
        use std::os::windows::io::AsRawHandle;
        emuterra_ptyx::terminal::EchoOff::on_handle(self.input.as_raw_handle()).ok()
    }

    /// One line, **one byte at a time**.
    ///
    /// A buffered reader would read past the newline and eat the next thing
    /// the person types — the rule `store::read_a_secret` was written for, and
    /// the reason this is not `read_line`.
    fn read_a_line(&mut self) -> Option<String> {
        let mut bytes: Vec<u8> = Vec::new();
        let mut byte = [0u8; 1];
        loop {
            match self.input.read(&mut byte) {
                Ok(0) => break,
                Ok(_) => {
                    if byte[0] == b'\n' {
                        break;
                    }
                    bytes.push(byte[0]);
                }
                // A read that a signal interrupted is not the end of the
                // answer.
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return None,
            }
        }
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }
}

impl std::fmt::Debug for Tty {
    /// A handle's number is not a secret and not a fact this type is asked
    /// about; the formatter says only that the terminal is open.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Tty")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_confirm_word_is_yes_and_nothing_else() {
        assert!(is_yes("yes"));
        assert!(is_yes("YES\n"));
        assert!(is_yes(" Yes "));
        assert!(!is_yes(""));
        assert!(!is_yes("no"));
        assert!(!is_yes("y"));
    }

    #[test]
    fn the_refusal_of_a_terminal_writes_nothing_to_stdout() {
        let ask = Ask {
            prompt: "Password: ",
            confirm: false,
            stdout_is_a_terminal: true,
        };
        let mut askers = Askers {
            window: None,
            terminal: None,
        };
        let mut out: Vec<u8> = Vec::new();
        let mut err: Vec<u8> = Vec::new();
        let code = run_with(&ask, &mut askers, &mut out, &mut err);
        assert_eq!(code, EXIT_STDOUT_IS_A_TERMINAL);
        assert!(out.is_empty(), "the refusal must not write the answer");
        assert!(
            String::from_utf8_lossy(&err).contains("terminal"),
            "the refusal says why: {}",
            String::from_utf8_lossy(&err)
        );
    }
}
