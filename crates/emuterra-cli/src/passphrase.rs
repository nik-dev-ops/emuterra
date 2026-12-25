//! The design's passphrase, asked **on the terminal**.
//!
//! ## The reader is the one the password uses
//!
//! `crate::store::read_a_secret` reads a secret from the terminal, and this
//! module **reuses** it: two readers for two secrets is two answers to "how
//! does this program read a secret", and the second one would be the one that
//! forgets the "a pipe is not a terminal" rule. The echo is off through
//! `emuterra-ptyx`, the same guard the keyboard-interactive answers use.
//!
//! ## The three refusals
//!
//! * a **pipe** on standard input, unless `--stdin` says so — the same rule
//!   as `emt password set`;
//! * a **value on the command line** — there is no argument for one, and the
//!   parser never sees a secret;
//! * an **empty** passphrase is refused: a key that opens with an empty
//!   passphrase is a key with no passphrase, and this program does not make
//!   that decision for the person.

use std::io::{Read, Write};
use std::sync::Mutex;

use emuterra_core::passphrase::{PassphraseAnswer, PassphraseAsker, PassphraseQuestion};
use emuterra_secrets::Secret;

use crate::store::read_a_secret;

/// The passphrase of an encrypted key, read from the terminal.
///
/// The reader, the answer to "is this a terminal" and the person's `--stdin`
/// are **arguments**, because a test cannot arrange the real standard input —
/// the test process's stdin is not a terminal, and a test that only proved
/// the refusal would never prove the reading.
pub struct TtyPassphrase {
    input: Mutex<Box<dyn Read + Send>>,
    is_terminal: bool,
    /// Whether the person said `--stdin`, which is the only way a **pipe** is
    /// accepted.
    from_stdin: bool,
}

impl std::fmt::Debug for TtyPassphrase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TtyPassphrase")
            .field("terminal", &self.is_terminal)
            .field("stdin", &self.from_stdin)
            .finish()
    }
}

impl TtyPassphrase {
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
            crate::i18n::t("cmd.passphrase.pipe-refusal"),
            crate::i18n::t("cmd.pipe.secret-how")
        );
    }
}

impl PassphraseAsker for TtyPassphrase {
    fn ask(&self, question: &PassphraseQuestion) -> PassphraseAnswer {
        if !self.from_stdin && !self.is_terminal {
            // The same refusal `emt password set` gives, in the same
            // words: a pipe is a script, and a script's standard input is
            // usually the output of something else.
            Self::refuse_pipe();
            return PassphraseAnswer::Cancelled;
        }
        let mut input = self
            .input
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // The prompt says **which key** and how many attempts are left: the
        // fingerprint is the store's key and the person may be opening two
        // different keys in one session.
        eprint!(
            "{} ",
            crate::i18n::t_with(
                "cmd.passphrase.ask",
                &[("what", &question.path), ("where", &question.fingerprint),],
            )
        );
        let _ = std::io::stderr().flush();
        // The echo is off while the value is read: a passphrase is a secret, and
        // a secret on the screen is a secret in the scrollback of the terminal.
        // The guard is the **reader's**, so this command cannot forget it and
        // cannot put the terminal back on one path and not on another.
        let value = read_a_secret(
            &mut **input,
            self.from_stdin,
            self.is_terminal,
            "passphrase",
        );
        eprintln!();
        let Ok(value) = value else {
            return PassphraseAnswer::Cancelled;
        };
        if value.is_empty() {
            eprintln!("{}", crate::i18n::t("cmd.passphrase.empty"));
            return PassphraseAnswer::Cancelled;
        }
        PassphraseAnswer::Given {
            passphrase: Secret::new(value),
            // The CLI's `--remember` flag is the password's decision, and this
            // question has no flag of its own: the CLI does not remember a
            // passphrase it was asked for, and the store is filled by the
            // program that owns it.
            remember: false,
        }
    }
}
