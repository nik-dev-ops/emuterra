//! `emt paste-check` — the paste analyser, from the shell.
//!
//! ## What it is
//!
//! The **same** analysis the window makes before a risky paste is confirmed,
//! over a text on disk or on standard input. The analyser itself is
//! `emuterra_termcore::paste` — a pure module in the crate the CLI already
//! reads — so the shell and the window cannot disagree about what a paste
//! contains.
//!
//! ## The exit codes
//!
//! * **0** — nothing was found.
//! * **1** — something was found. The findings are on **stdout**, because
//!   they are the data; the exit code is the answer a script asks for.
//! * **8** — the file could not be read. That is a **configuration** fault:
//!   the file is not what it claims to be, and the person has to look at it.
//!
//! ## The checks come from the **settings**
//!
//! `terminal.paste_checks` is the list of the checks that are made, and the
//! command reads it from the person's own `settings.toml` — the same list the
//! window reads, so a person who turned a check off gets the same answer in
//! both places.
//!
//! ## It is **not** a security boundary
//!
//! The analyser sees text. It cannot see what the text will do, and a rule it
//! does not know about passes through it. The command's own output says so,
//! because a tool that people pipe into scripts must not look like a
//! guarantee.

use std::io::Read;
use std::path::Path;

use emuterra_termcore::paste::{analyse_paste, Check, PasteFinding};

use crate::{Ctx, Output, EXIT_CONFIG, EXIT_GENERAL, EXIT_OK};

/// The note the command prints under the findings.
///
/// **In the output and not only in the docs**: the command is meant to be run
/// in a pipeline, and a tool that people pipe into scripts must say what it is
/// not.
pub const NOT_A_BOUNDARY: &str =
    "the analyser sees text only — it is not a security boundary, and a rule it does not know about passes through it";

/// The checks the person's settings ask for.
///
/// A settings file that cannot be read is a **fault** (exit 8), the same as
/// `emt keybinds list`: a listing that silently showed the defaults for
/// a file the person wrote would be a lie about their own settings.
fn checks(ctx: &Ctx) -> Result<Vec<Check>, String> {
    let settings = ctx.settings().map_err(|e| e.to_string())?;
    let names = match settings.get_list("terminal.paste_checks") {
        Some(names) => names,
        None => emuterra_session::defaults::default_list("terminal.paste_checks"),
    };
    Ok(names.iter().filter_map(|n| Check::parse(n)).collect())
}

/// The text to analyse: the file, or standard input.
///
/// `-` and **no** file at all both mean standard input, because a script
/// pipes and a person types.
fn read_text(file: Option<&Path>) -> Result<String, String> {
    match file {
        Some(path) if path.as_os_str() != "-" => {
            std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
        }
        _ => {
            let mut text = String::new();
            std::io::stdin()
                .read_to_string(&mut text)
                .map_err(|e| format!("standard input: {e}"))?;
            Ok(text)
        }
    }
}

/// The findings of a text, as the command prints them.
pub fn output(ctx: &Ctx, file: Option<&Path>) -> Output {
    let checks = match checks(ctx) {
        Ok(c) => c,
        Err(e) => return Output::fault(format!("✗ the settings cannot be read: {e}"), EXIT_CONFIG),
    };
    let text = match read_text(file) {
        Ok(t) => t,
        Err(e) => return Output::fault(format!("✗ {e}"), EXIT_CONFIG),
    };
    let findings = analyse_paste(&text, &checks);

    if ctx.json {
        let value = serde_json::json!({
            "findings": findings.iter().map(|f| serde_json::json!({
                "check": f.check.name(),
                "reason": f.reason,
                "excerpt": f.excerpt,
                "span": { "start": f.span.start, "end": f.span.end },
            })).collect::<Vec<_>>(),
            "count": findings.len(),
            "not_a_security_boundary": NOT_A_BOUNDARY,
        });
        let code = if findings.is_empty() {
            EXIT_OK
        } else {
            EXIT_GENERAL
        };
        return Output::data(
            serde_json::to_string_pretty(&value).unwrap_or_default(),
            code,
        );
    }

    let mut text_out = String::new();
    if findings.is_empty() {
        text_out.push_str("no findings\n");
    } else {
        text_out.push_str(&format!(
            "{} finding{}\n\n",
            findings.len(),
            if findings.len() == 1 { "" } else { "s" }
        ));
        for f in &findings {
            text_out.push_str(&format!("  {} — {}\n", f.check.name(), f.reason));
            let excerpt = f.excerpt.replace('\n', " ");
            if !excerpt.is_empty() {
                text_out.push_str(&format!("      {excerpt}\n"));
            }
        }
    }
    text_out.push_str(&format!("\n{NOT_A_BOUNDARY}\n"));
    let code = if findings.is_empty() {
        EXIT_OK
    } else {
        EXIT_GENERAL
    };
    Output::data(text_out, code)
}

/// `emt paste-check`.
pub fn run(ctx: &Ctx, file: Option<&Path>) -> u8 {
    output(ctx, file).print()
}

/// The findings, for a caller that wants them rather than the text.
pub fn findings_of(text: &str, checks: &[Check]) -> Vec<PasteFinding> {
    analyse_paste(text, checks)
}
