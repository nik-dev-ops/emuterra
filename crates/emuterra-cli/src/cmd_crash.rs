//! `emt crash` — the **crash files**, seen from the shell.
//!
//! ## What the command is
//!
//! The crash reporter writes a file when the program panics. This command is
//! the way a person **looks at** those files: to list them, to print one, and
//! to print the **draft** that sends one.
//!
//! ## What the command does **not** do
//!
//! It sends **nothing**. There is no endpoint in this build, and "send" is a
//! **draft** — a text the person pastes into an issue or a mail, with the file
//! named for attaching. The program that writes a report and the program that
//! would send it are two different acts, and only the first one is in this
//! build.
//!
//! ## The build without the `trust` feature
//!
//! The command **exists** in every build and says that this build has no
//! crash reporter, because "unrecognized subcommand" would send the reader
//! looking for a typo. The same shape as `emt vault`.
//!
//! Behind the `trust` feature because the crash module is
//! `emuterra-core`'s, and the **fast** build of the command line does not link
//! the core crate (its closure is 50 packages against the core's 300). The
//! **shipped** build has the feature.

use std::path::PathBuf;

#[cfg(not(feature = "trust"))]
use crate::EXIT_CONFIG;
use crate::{Ctx, Output};
#[cfg(feature = "trust")]
use crate::{EXIT_NOT_FOUND, EXIT_OK};

/// What the command can do.
#[derive(clap::Subcommand, Debug, Clone)]
pub enum CrashAction {
    /// List the crash files, oldest first
    Ls {
        /// The directory to list — the program's own by default
        #[arg(long, value_name = "DIR")]
        dir: Option<PathBuf>,
    },
    /// Print one report
    Show {
        /// The report to print — a path, or a name `crash ls` listed
        #[arg(value_name = "FILE")]
        file: PathBuf,
    },
    /// Print the draft that sends it
    ///
    /// Paste the draft into an issue or an e-mail and attach the file.
    Draft {
        /// The report to draft — a path, or a name `crash ls` listed
        #[arg(value_name = "FILE")]
        file: PathBuf,
    },
}

/// Runs the command and prints what it produced.
pub fn run(ctx: &Ctx, action: &CrashAction) -> u8 {
    output(ctx, action).print()
}

/// The command's output **without** printing it — the shape a test reads.
#[cfg(feature = "trust")]
pub fn output(ctx: &Ctx, action: &CrashAction) -> Output {
    match action {
        CrashAction::Ls { dir } => list(ctx, dir.as_deref()),
        CrashAction::Show { file } => show(ctx, file),
        CrashAction::Draft { file } => draft(ctx, file),
    }
}

/// The message of a build that does not have the crash reporter.
///
/// It names the feature and says that the shipped build has it, because
/// "unrecognized subcommand" would send the reader looking for a typo.
#[cfg(not(feature = "trust"))]
pub fn output(ctx: &Ctx, action: &CrashAction) -> Output {
    let _ = (ctx, action);
    Output::fault(
        "✗ this build of Emuterra has no crash reporter\n  \
         this installation does not include it\n  \
         install the full release of emuterra\n",
        EXIT_CONFIG,
    )
}

/// The **position** the program states, on stderr.
///
/// The data is on stdout, and the position is a note about the program, not
/// about the data.
#[cfg(feature = "trust")]
fn position(ctx: &Ctx) -> String {
    let settings = ctx.settings_lenient().unwrap_or_default();
    let position = emuterra_core::crash::TelemetrySettings::from_settings(&settings);
    format!("{}\n", position.position())
}

/// The crash files of a directory.
#[cfg(feature = "trust")]
fn list(ctx: &Ctx, dir: Option<&std::path::Path>) -> Output {
    let dir = dir
        .map(|d| d.to_path_buf())
        .unwrap_or_else(|| emuterra_session::Paths::resolve().crashes_dir());
    let files = emuterra_core::crash::list(&dir);
    if ctx.json {
        let rows: Vec<serde_json::Value> = files
            .iter()
            .map(|f| {
                serde_json::json!({
                    "name": f.name,
                    "path": f.path.display().to_string(),
                    "bytes": f.bytes,
                })
            })
            .collect();
        return Output {
            stdout: format!(
                "{}\n",
                serde_json::to_string_pretty(&serde_json::json!({
                    "dir": dir.display().to_string(),
                    "files": rows,
                }))
                .unwrap_or_default()
            ),
            stderr: position(ctx),
            code: EXIT_OK,
        };
    }
    if files.is_empty() {
        return Output {
            stdout: format!(
                "no crash reports in {}\n",
                emuterra_session::display_path(&dir)
            ),
            stderr: position(ctx),
            code: EXIT_OK,
        };
    }
    let mut stdout = String::new();
    for file in &files {
        stdout.push_str(&format!("{:<28} {:>8} bytes\n", file.name, file.bytes));
    }
    Output {
        stdout,
        stderr: position(ctx),
        code: EXIT_OK,
    }
}

/// The report a person means: a path as given, or — when there is no such
/// path and the argument is a bare name — the name `crash ls` listed, looked
/// up in the crashes directory.
#[cfg(feature = "trust")]
fn named(file: &std::path::Path) -> std::path::PathBuf {
    let bare = file.components().count() == 1 && !file.exists();
    if bare {
        let candidate = emuterra_session::Paths::resolve().crashes_dir().join(file);
        if candidate.exists() {
            return candidate;
        }
    }
    file.to_path_buf()
}

/// One report, printed as it is on the disk.
#[cfg(feature = "trust")]
fn show(ctx: &Ctx, file: &std::path::Path) -> Output {
    let file = &named(file);
    match std::fs::read_to_string(file) {
        Ok(text) => Output {
            stdout: text,
            stderr: position(ctx),
            code: EXIT_OK,
        },
        Err(e) => Output::fault(
            format!(
                "✗ {} cannot be read: {e}\n",
                emuterra_session::display_path(file)
            ),
            EXIT_NOT_FOUND,
        ),
    }
}

/// The **draft** — the text a person pastes into an issue or a mail.
///
/// Nothing is sent: the report is on the disk, the draft is on the standard
/// output, and the person decides what happens next.
#[cfg(feature = "trust")]
fn draft(ctx: &Ctx, file: &std::path::Path) -> Output {
    let file = &named(file);
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) => {
            return Output::fault(
                format!(
                    "✗ {} cannot be read: {e}\n",
                    emuterra_session::display_path(file)
                ),
                EXIT_NOT_FOUND,
            )
        }
    };
    let build =
        emuterra_core::crash::BuildInfo::new(env!("CARGO_PKG_VERSION"), crate::build_info::GIT_SHA);
    Output {
        stdout: emuterra_core::crash::draft(file, &text, &build),
        stderr: position(ctx),
        code: EXIT_OK,
    }
}
