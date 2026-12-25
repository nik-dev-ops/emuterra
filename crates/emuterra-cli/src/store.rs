//! The store the CLI uses, and the way the **master password** of the vault is
//! asked for.
//!
//! ## Why this is a module of its own
//!
//! Because **three** commands need the same two things: the store that
//! `secrets.backend` names, and a way to ask for the master password of the
//! vault. `password ls|rm|set`, `vault status|passwd|init` and `show` all read
//! the store, and a store that each of them built for itself would be three
//! stores.
//!
//! ## The rules the master password follows
//!
//! The same four as `password set`, and for the same reasons:
//!
//! * **never on the command line** — a password on `argv` is in the shell's
//!   history and in `ps` output, and the parser has no argument for one;
//! * **never from a pipe**, unless `--stdin` says that is what the person meant;
//! * **from the terminal**, one byte at a time, so that a buffered reader does
//!   not eat the next thing the person types;
//! * **with the terminal's echo turned off** while it is read, and put back the
//!   moment the read is over — see [`Echo`].

use crate::Ctx;

use std::io::Read;
use std::sync::{Arc, Mutex};

use emuterra_secrets::{Ask, Secret, SecretStore, UnlockAnswer, VaultUnlocker};

/// The store the CLI uses, and the sentence about the choice.
pub struct Selected {
    /// The store itself.
    pub store: Arc<dyn SecretStore>,
    /// Which backend was chosen — the OS keyring or the encrypted vault file.
    ///
    /// ## Why a caller needs it
    ///
    /// Because a **listing** must not ask for the vault's master password, and
    /// the only way to know that it would is to know which backend was chosen:
    /// the keyring answers a listing without a question and the vault does not.
    pub backend: emuterra_secrets::backend::Backend,
    /// What the person has to be told about the choice, when there is something.
    pub note: Option<String>,
}

/// The chosen store, for the settings the person has.
///
/// The **choice** is `secrets.backend`: the OS keyring where the platform has
/// one, the encrypted vault file where it does not. The choice is made
/// **once**, here, and the window and the command line use the same function
/// (`emuterra_core::password::selected_store`) — a store that the window builds
/// one way and the CLI another is two stores.
pub fn selected(ctx: &Ctx, unlocker: Arc<dyn VaultUnlocker>) -> Selected {
    let settings = load(ctx);
    let selected = emuterra_core::password::selected_store(&settings, &vault_path(ctx), unlocker);
    Selected {
        // The vault opens itself on first use, as the window's store does: a
        // connect that read the unopened vault never found a saved password.
        store: Arc::new(emuterra_core::password::PreparingStore::new(selected.store)),
        backend: selected.backend,
        note: selected.note.map(|note| plain_note(ctx, note)),
    }
}

/// The note about the keyring, as **one plain sentence**.
///
/// The selection's own sentence (`emuterra_secrets::backend::vault_note`) is
/// the window's too and carries the keyring's raw error — on Linux a screen of
/// D-Bus text. The command line says what a person needs (there is no keychain,
/// the vault is used, where it is) and keeps the raw reason for `-v`.
fn plain_note(ctx: &Ctx, note: String) -> String {
    if ctx.verbose || !note.starts_with("the OS keyring is not available (") {
        return note;
    }
    emuterra_session::plain_store_note(&note, &vault_path(ctx))
}
/// The path of the vault file.
///
/// The flag exists for the same reason `--config` and `--bookmarks` exist: a
/// **test** must not touch the person's own files, and a person may want the
/// vault somewhere else.
pub fn vault_path(ctx: &Ctx) -> std::path::PathBuf {
    match ctx.vault_path.as_ref() {
        Some(p) => p.clone(),
        None => emuterra_session::Paths::resolve().vault_file(),
    }
}

/// The settings, or the defaults when the file cannot be read.
///
/// A **missing** file is the default values and not a fault (`Settings::load`'s
/// own rule). A file that exists and cannot be read is a fault for the commands
/// that change settings — but the store selection only needs **one** key out of
/// it, and the default (`auto`) is the answer that cannot lose a password: it
/// picks the keyring where there is one.
///
/// The settings come from **the one loader** ([`Ctx::settings_lenient`]), so
/// that a `--profile` that names the backend chooses it. The fallback cannot
/// hide a profile that is not there from a person: the profile is checked
/// **once**, in `main`, and the program stops there.
fn load(ctx: &Ctx) -> emuterra_session::Settings {
    ctx.settings_lenient().unwrap_or_default()
}

/// The unlocker that reads the master password from the **terminal**.
///
/// The same seam as `password set`'s reader: the reader and the answer to "is
/// this a terminal" are **arguments**, because a test cannot arrange the real
/// standard input — the test process's stdin is not a terminal, and a test that
/// only proved the refusal would never prove the reading.
pub struct TtyUnlocker {
    input: Mutex<Box<dyn Read + Send>>,
    is_terminal: bool,
    /// Whether the person said `--stdin`, which is the only way a **pipe** is
    /// accepted.
    from_stdin: bool,
}

impl std::fmt::Debug for TtyUnlocker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TtyUnlocker")
            .field("terminal", &self.is_terminal)
            .field("stdin", &self.from_stdin)
            .finish()
    }
}

impl TtyUnlocker {
    /// An unlocker over the real standard input.
    pub fn from_stdin() -> Self {
        Self::new_with(Box::new(std::io::stdin()), stdin_is_a_terminal(), false)
    }

    /// An unlocker over the real standard input, with the person's `--stdin`.
    pub fn from_stdin_with(from_stdin: bool) -> Self {
        Self::new_with(
            Box::new(std::io::stdin()),
            stdin_is_a_terminal(),
            from_stdin,
        )
    }

    /// An unlocker over a reader the caller chose.
    pub fn new(input: Box<dyn Read + Send>, is_terminal: bool) -> Self {
        Self::new_with(input, is_terminal, false)
    }

    /// An unlocker over a reader the caller chose, with the person's `--stdin`.
    pub fn new_with(input: Box<dyn Read + Send>, is_terminal: bool, from_stdin: bool) -> Self {
        Self {
            input: Mutex::new(input),
            is_terminal,
            from_stdin,
        }
    }
}

impl VaultUnlocker for TtyUnlocker {
    /// Asks for the master password, and — for a vault that does not exist yet
    /// — asks for it **twice**.
    ///
    /// The repetition is here and not in the panel because the panel is the
    /// window's: the CLI has no panel, it has a terminal and a line.
    ///
    /// Each reading goes through [`read_a_secret_typed`], so the question is said
    /// at the terminal and the answer comes back with the **echo off** and put
    /// back afterwards — the same rule `secret set`'s password is read under,
    /// because it is the same reader.
    fn ask(
        &self,
        _path: &std::path::Path,
        what: Ask,
        last_error: Option<&str>,
    ) -> Result<UnlockAnswer, String> {
        let mut input = self
            .input
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // The master password is a **secret**, so it is read with the terminal's
        // echo off and the question is said first: with the echo off, a wait that
        // says nothing looks hung.
        let master = read_a_secret_typed(
            &mut **input,
            self.from_stdin,
            self.is_terminal,
            "master password",
            if what == Ask::Create {
                "New master password: "
            } else {
                "Master password: "
            },
        )?;
        if master.is_empty() {
            return Err("the master password may not be empty".to_string());
        }
        let repeat = if what == Ask::Create {
            let again = read_a_secret_typed(
                &mut **input,
                self.from_stdin,
                self.is_terminal,
                "master password",
                "Master password again: ",
            )?;
            if again.is_empty() && self.from_stdin {
                // The confirmation never came: the input ended after one line.
                return Err(
                    "stdin ended before the confirmation line — a new vault needs the master \
                     password twice (two lines); the vault was not created"
                        .to_string(),
                );
            }
            if again != master {
                return Err(
                    "the two master passwords do not match — the vault was not created".to_string(),
                );
            }
            Some(Secret::new(again))
        } else {
            None
        };
        // The reason of the last refusal is only a note for the caller; the
        // terminal has no panel to put it in, so it is carried in the error of
        // a refusal — and the loop that asks again lives in the store.
        let _ = last_error;
        Ok(UnlockAnswer {
            master: Secret::new(master),
            repeat,
        })
    }
}

/// What the reader does with the terminal's **echo** while a value is read.
///
/// `emt key …`, `askpass`, the keyboard-interactive prompt and the
/// encrypted-key passphrase each wrapped their own read in `emuterra-ptyx`'s
/// `EchoOff`, and the shared reader — the one that takes `secret set`'s
/// password and the vault's **master password** — wrapped nothing, so the
/// secret went across the screen in the scrollback of the terminal that typed
/// it. A secret is read with the echo off, everywhere the CLI reads one, from
/// one place.
///
/// The guard is `EchoOff`: `termios` on Unix and `SetConsoleMode` on Windows,
/// and it puts the mode back in its `Drop`, so the echo comes back on **every**
/// way out of the read — the answer arriving, the refusal, a read error and a
/// panic that unwinds through it. A terminal left with no echo is a terminal
/// nobody can type in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Echo {
    /// The value is a **secret**: the echo is off while it is read, and the
    /// terminal is put back when the read ends. A terminal whose echo cannot be
    /// turned off is refused before anything is read.
    Off,
    /// The value is not a secret and the terminal is **left alone**. The
    /// keyboard-interactive prompt the server said to echo is what picks this:
    /// echoing it is the server's instruction, not a defect.
    Kept,
}

/// Reads one secret from the reader, with the terminal's echo off.
///
/// ## The four refusals
///
/// * a **pipe** on standard input, unless `--stdin` says so — a pipe is a
///   script, and a script's stdin is usually the output of something else;
/// * an **empty** value (the caller checks it, and says so in its own words);
/// * A **terminal that will not hide the typing**.
/// * and — by the parser's own shape — a value on the **command line**, which
///   never reaches this function.
pub fn read_a_secret<R: Read + ?Sized>(
    input: &mut R,
    from_stdin: bool,
    is_terminal: bool,
    what: &str,
) -> Result<String, String> {
    read_a_secret_flagged(input, from_stdin, is_terminal, what, "--stdin")
}

/// [`read_a_secret`] for a command whose flag for "yes, read it from the pipe"
/// is not `--stdin` (`export` and `import` say `--passphrase-stdin`): the hint
/// names the flag the command really has.
pub fn read_a_secret_flagged<R: Read + ?Sized>(
    input: &mut R,
    from_stdin: bool,
    is_terminal: bool,
    what: &str,
    flag: &str,
) -> Result<String, String> {
    read_a_secret_with_echo(input, from_stdin, is_terminal, what, flag, Echo::Off)
}

/// The reader with the echo decision named, so that the one caller with a real
/// exception — the keyboard-interactive prompt the server said to echo — says so
/// instead of working around the rule. Every other caller reaches it through
/// [`read_a_secret`], which asks for [`Echo::Off`].
///
/// An [`Echo::Off`] read at a terminal whose echo **cannot** be turned off is
/// refused with a sanitized error **before a byte is read**. An [`Echo::Kept`]
/// read never asks the terminal for anything: it is the caller-managed
/// exception, named by the variant and scoped to the one caller that asks.
pub fn read_a_secret_with_echo<R: Read + ?Sized>(
    input: &mut R,
    from_stdin: bool,
    is_terminal: bool,
    what: &str,
    flag: &str,
    echo: Echo,
) -> Result<String, String> {
    if !from_stdin && !is_terminal {
        return Err(format!(
            "the {what} is read from the terminal, and this is not one\n  \
             a {what} on a pipe is in whatever produced the pipe; if that is what you \
             want, say {flag}"
        ));
    }
    // The echo goes off **only** where there is a terminal to turn it off on: a
    // **pipe** has no echo at all, and the guard would fail there and say so
    // (`EchoOff::new` refuses one). `EchoOff::new` works on the process's own
    // standard input, which is what every caller of this reader passes.
    //
    // The guard is a **named value**, not a temporary: `let _ = EchoOff::new()`
    // would restore the echo before the first byte was read. Held here, it is
    // dropped on every exit of this function, and its `Drop` is what puts the
    // terminal back — including when a panic unwinds through the read.
    //
    // A guard that **fails** is a refusal, not a pass. `EchoOff::new().ok()`
    // went on reading the answer with the echo **on** wherever disabling it
    // failed, and that is the very defect the row closed, one swallowed
    // `Result` away: the secret typed in the clear. The read now stops **before
    // a byte is taken**, and the error is a sanitized sentence — it names the
    // value that was *not* read and the terminal's own reason, and it can hold
    // nothing of the answer because nothing of the answer was read.
    let _echo_guard = if is_terminal && echo == Echo::Off {
        match emuterra_ptyx::terminal::EchoOff::new() {
            Ok(guard) => Some(guard),
            Err(why) => {
                return Err(format!(
                    "the {what} is read with the typing hidden, and this terminal will \
                     not hide it: nothing was read\n  the terminal said: {why}"
                ));
            }
        }
    } else {
        None
    };
    // **One byte at a time**, and not a buffered line: a buffer would read
    // **past** the end of the line, and on a terminal that is the next thing the
    // person types — which would be eaten by the secret and never seen.
    let mut bytes: Vec<u8> = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match input.read(&mut byte) {
            Ok(0) => break,
            Ok(_) => {
                if byte[0] == b'\n' {
                    break;
                }
                bytes.push(byte[0]);
            }
            Err(e) => return Err(format!("the {what} could not be read: {e}")),
        }
    }
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// [`read_a_secret`] for a value the person **types**: the question is said at
/// the terminal first, on **standard error**.
///
/// The question is part of the echo rule, not a decoration. The reader turns the
/// echo **off** while it reads, so a command that only waited would sit there
/// showing a person their own typing nowhere and looking hung; and the newline
/// after the answer is the one the person's Enter no longer draws, which is why
/// the prompt sits beside the cursor and not on a line of its own. Both are said
/// **only at a terminal**: a pipe has nobody at the keyboard, and a script's
/// standard error is for messages.
///
/// The same pair `kbdint.rs` and `passphrase.rs` print around their own guarded
/// reads; those two keep their own words because the question is the **server's**
/// or the **key's**, and this one is the CLI's.
pub fn read_a_secret_typed<R: Read + ?Sized>(
    input: &mut R,
    from_stdin: bool,
    is_terminal: bool,
    what: &str,
    question: &str,
) -> Result<String, String> {
    read_a_secret_typed_flagged(input, from_stdin, is_terminal, what, "--stdin", question)
}

/// [`read_a_secret_typed`] for a command whose flag for "yes, read it from the
/// pipe" is not `--stdin` — the hint in the refusal names the flag the command
/// really has, and the question is still said at a terminal.
pub fn read_a_secret_typed_flagged<R: Read + ?Sized>(
    input: &mut R,
    from_stdin: bool,
    is_terminal: bool,
    what: &str,
    flag: &str,
    question: &str,
) -> Result<String, String> {
    if is_terminal {
        use std::io::Write as _;
        // The **space** between the question and the answer is the **reader's**
        // and not the question's: the answer is typed right after the
        // question, and an answer typed against the last word of the question
        // is an answer nobody can read. The catalogue's reader trims a row's
        // trailing whitespace, so a question that comes from a **row** has no
        // space of its own — the row says the sentence and the reader says
        // where the answer goes. A question that already ends with a space
        // keeps **one** space, never two.
        let mut said = question.to_string();
        if !said.ends_with(' ') {
            said.push(' ');
        }
        eprint!("{said}");
        let _ = std::io::stderr().flush();
    }
    let value = read_a_secret_flagged(input, from_stdin, is_terminal, what, flag);
    if is_terminal {
        eprintln!();
    }
    value
}

/// Whether the process's standard input is a terminal.
pub fn stdin_is_a_terminal() -> bool {
    use std::io::IsTerminal;
    std::io::stdin().is_terminal()
}
