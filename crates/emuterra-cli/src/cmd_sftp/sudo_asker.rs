//! The sudo password, asked on the terminal.
//!
//! It is read with the echo off by the reader every other secret uses, and it
//! is **never stored** from the CLI: *Remember* is a window choice. A pipe is
//! refused unless `--stdin` was said, like the login password.

use std::sync::Mutex;

use emuterra_core::sftp_sudo::{SudoAnswer, SudoAsker};
use emuterra_secrets::Secret;

/// Reads the sudo password from the terminal.
pub struct CliSudoAsker {
    from_stdin: bool,
    asked: Mutex<bool>,
}

impl CliSudoAsker {
    pub fn new(from_stdin: bool) -> Self {
        Self {
            from_stdin,
            asked: Mutex::new(false),
        }
    }
}

impl SudoAsker for CliSudoAsker {
    fn ask(&self, host: &str, user: &str) -> Option<SudoAnswer> {
        // One question per run: a second one would mean the first was refused,
        // and the channel's error says that.
        {
            let mut asked = self.asked.lock().ok()?;
            if *asked {
                return None;
            }
            *asked = true;
        }
        let question = crate::i18n::t_with(
            "cmd.sftp.sudo-password-question",
            &[("user", user), ("host", host)],
        );
        let mut input = std::io::stdin();
        let value = crate::store::read_a_secret_typed(
            &mut input,
            self.from_stdin,
            crate::store::stdin_is_a_terminal(),
            "sudo password",
            &question,
        )
        .ok()?;
        if value.is_empty() {
            return None;
        }
        Some(SudoAnswer {
            password: Secret::new(value),
            remember: false,
        })
    }
}
