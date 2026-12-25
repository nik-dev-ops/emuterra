//! The design's keyboard-interactive, asked **on the terminal**.
//!
//! ## The reader is the one the password uses
//!
//! `crate::store::read_a_secret` reads a secret from the terminal, and this
//! module **reuses** it: two readers for two secrets is two answers to "how
//! does this program read a secret", and the second one would be the one that
//! forgets the "a pipe is not a terminal" rule.
//!
//! ## The three refusals
//!
//! * a **pipe** on standard input, unless `--stdin` says so — the same rule
//!   as `emt password set`;
//! * a **value on the command line** — there is no argument for one, and the
//!   parser never sees a secret;
//! * an **empty** answer is allowed here (a one-time code is never empty, but
//!   the server decides), and the *prompt* is never empty either.
//!
//! ## The echo
//!
//! A prompt the server said not to echo (`echo = false`) is read with the
//! terminal's echo **off**, and one it said to echo is read with the echo
//! **kept** — the server's own instruction. Both are the reader's
//! `crate::store::Echo`, which wraps the read in `emuterra-ptyx`'s guard;
//! that is where this repository keeps the platform code, because this crate
//! forbids `unsafe`.

use std::io::{Read, Write};
use std::sync::Mutex;

use emuterra_core::kbdint::{KbdIntAnswer, KbdIntAsker, KbdIntQuestion};
use emuterra_secrets::Secret;

use crate::store::{read_a_secret_with_echo, Echo};

/// The keyboard-interactive answers, read from the terminal.
///
/// The reader, the answer to "is this a terminal" and the person's `--stdin`
/// are **arguments**, because a test cannot arrange the real standard input —
/// the test process's stdin is not a terminal, and a test that only proved
/// the refusal would never prove the reading.
pub struct TtyKbdInt {
    input: Mutex<Box<dyn Read + Send>>,
    is_terminal: bool,
    /// Whether the person said `--stdin`, which is the only way a **pipe** is
    /// accepted.
    from_stdin: bool,
}

impl std::fmt::Debug for TtyKbdInt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TtyKbdInt")
            .field("terminal", &self.is_terminal)
            .field("stdin", &self.from_stdin)
            .finish()
    }
}

impl TtyKbdInt {
    /// An asker over the real standard input.
    pub fn from_stdin() -> Self {
        Self::new(
            Box::new(std::io::stdin()),
            crate::store::stdin_is_a_terminal(),
            false,
        )
    }

    /// An asker over the real standard input, with the person's `--stdin`.
    pub fn from_stdin_with(from_stdin: bool) -> Self {
        Self::new(
            Box::new(std::io::stdin()),
            crate::store::stdin_is_a_terminal(),
            from_stdin,
        )
    }

    /// An asker over a reader the caller chose.
    pub fn new(input: Box<dyn Read + Send>, is_terminal: bool, from_stdin: bool) -> Self {
        Self {
            input: Mutex::new(input),
            is_terminal,
            from_stdin,
        }
    }

    /// The refusal a **pipe** gets, in the words of the design's three
    /// refusals.
    fn refuse_pipe() {
        eprintln!(
            "{}\n  {}",
            crate::i18n::t("cmd.kbdint.pipe-refusal"),
            crate::i18n::t("cmd.pipe.secret-how")
        );
    }
}

impl KbdIntAsker for TtyKbdInt {
    fn ask(&self, question: &KbdIntQuestion) -> KbdIntAnswer {
        if !self.from_stdin && !self.is_terminal {
            // The same refusal `emt password set` gives, in the same
            // words: a pipe is a script, and a script's standard input is
            // usually the output of something else.
            Self::refuse_pipe();
            return KbdIntAnswer::Cancelled;
        }
        let mut input = self
            .input
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut answers = Vec::with_capacity(question.prompts.len());
        for prompt in &question.prompts {
            // The prompt is shown **literally**, on standard error:
            // standard output is data.
            eprint!("{} ", crate::display_safe::display_name(&prompt.prompt));
            let _ = std::io::stderr().flush();
            // The echo is off for a prompt the server said not to echo and kept
            // for one it said to echo. The **reader** holds the guard: it is
            // dropped on every way out of the read, the answer, the refusal and
            // a panic that unwinds through it.
            let echo = if prompt.echo { Echo::Kept } else { Echo::Off };
            let value = read_a_secret_with_echo(
                &mut **input,
                self.from_stdin,
                self.is_terminal,
                "answer",
                "--stdin",
                echo,
            );
            eprintln!();
            let Ok(value) = value else {
                return KbdIntAnswer::Cancelled;
            };
            answers.push(Secret::new(value));
        }
        KbdIntAnswer::Given {
            answers,
            // The CLI has no store to take a saved password from: the saved
            // password is the **core's** business, and the core substitutes
            // it when the person asked for it.
            use_saved: false,
            // A terminal that drew no box is not a terminal that decided `no` — so
            // the flag is the policy's own, and `remember_offered` is the guard the
            // window's checkbox is for a person.
            remember: question.remember_default && question.remember_offered,
        }
    }
}
