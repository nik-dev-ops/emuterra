//! `emt history` — the commands this program ran.
//!
//! ## What it prints
//!
//! The lines of the history file, oldest first, and at most
//! `cli.history_limit` of them. The file is in the configuration directory
//! and it holds **no secret**: the command line refuses a password and a
//! passphrase on the command line, and a value that never reaches the
//! command line never reaches the history.

use crate::{Ctx, EXIT_CONFIG, EXIT_OK};
use emuterra_session::Paths;

/// The command — the history, as it is.
pub fn run(ctx: &Ctx) -> u8 {
    let settings = match ctx.settings_lenient() {
        Ok(settings) => settings,
        Err(error) => {
            eprintln!("✗ {error}");
            return EXIT_CONFIG;
        }
    };
    let limit = settings.int_or_default("cli.history_limit").max(0) as usize;
    let settings_file = ctx
        .settings_path
        .clone()
        .unwrap_or_else(|| Paths::resolve().settings_file());
    let history =
        crate::history::History::new(crate::history::History::path_beside(&settings_file), limit);
    let lines = match history.read() {
        Ok(lines) => lines,
        Err(error) => {
            eprintln!(
                "✗ {}",
                crate::i18n::t_with("cmd.history.cannot-read", &[("why", &error.to_string())])
            );
            return EXIT_CONFIG;
        }
    };
    if lines.is_empty() {
        // An empty history is not a fault: it is a history with nothing in
        // it yet.
        println!("{}", crate::i18n::t("cmd.history.empty"));
        return EXIT_OK;
    }
    for line in lines {
        println!("{line}");
    }
    EXIT_OK
}
