//! The **history** of the commands the command line ran — and the number of
//! lines of it that are kept (`cli.history_limit`).
//!
//! ## Why this module exists
//!
//! Because `cli.history_limit` was a promise without a reader: the schema
//! named it, the Settings page showed it, the reference described it — "How
//! many lines of history the CLI reads" — and nothing in the program read
//! it. There was no history at all.
//!
//! ## What it is
//!
//! A file of the commands the program ran, one per line, in the
//! configuration directory. A shell keeps such a file; the command line
//! keeps one too, and `emt history` prints it.
//!
//! ## What it is not
//!
//! It holds **no secret**: the command line refuses a password and a
//! passphrase on `argv`, and a value that never reaches `argv` never reaches
//! the history.

use std::io::Write;
use std::path::{Path, PathBuf};

/// The **history** of the commands, at one path, with one limit.
#[derive(Debug, Clone)]
pub struct History {
    /// The file the lines are in.
    path: PathBuf,
    /// How many lines are kept (`cli.history_limit`).
    limit: usize,
}

/// The rough length of a line, in bytes — the bound the file is trimmed at.
///
/// The file is trimmed when it is **twice** the limit's worth of lines, so
/// the trimming is rare and the writing stays cheap: a command line that
/// appended a line and read the whole file every time would be a slow
/// command.
const LINE_BUDGET: usize = 200;

impl History {
    /// The history at this path, with this limit.
    ///
    /// A limit of **zero** is a history that is not kept: nothing is written
    /// and nothing is read.
    pub fn new(path: impl Into<PathBuf>, limit: usize) -> History {
        History {
            path: path.into(),
            limit,
        }
    }

    /// The path of the file — **beside the settings file**.
    ///
    /// The same rule the syntax definitions and the shell integration use:
    /// the file belongs to the configuration the program was pointed at, and a
    /// copy with its own settings file keeps its own history.
    pub fn path_beside(settings_file: &Path) -> PathBuf {
        settings_file
            .parent()
            .map(|dir| dir.join("history"))
            .unwrap_or_else(|| PathBuf::from("history"))
    }

    /// Records one command.
    ///
    /// The line is written **as it is**: the person may want to run it again
    /// (that is what a history is for), and the program does not rewrite what
    /// a person typed.
    pub fn record(&self, line: &str) -> std::io::Result<()> {
        if self.limit == 0 {
            return Ok(());
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.trim().is_empty() {
            return Ok(());
        }
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // One writer at a time: the append and the trim's read-then-rewrite
        // must not interleave with another process finishing at once.
        let _lock = emuterra_fsutil::FileLock::acquire_with(
            &self.path,
            emuterra_fsutil::LockOptions::new(1000, 30_000),
        )
        .map_err(|e| std::io::Error::other(e.to_string()))?;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        writeln!(file, "{line}")?;
        self.trim_if_needed();
        Ok(())
    }

    /// The lines of the history — at most `limit` of them, oldest first.
    pub fn read(&self) -> std::io::Result<Vec<String>> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let lines: Vec<String> = text.lines().map(|line| line.to_string()).collect();
        let start = lines.len().saturating_sub(self.limit);
        Ok(lines[start..].to_vec())
    }

    /// Trims the file to the last `limit` lines, when it has grown past the
    /// bound.
    fn trim_if_needed(&self) {
        let bound = self.limit.saturating_mul(LINE_BUDGET);
        if bound == 0 {
            return;
        }
        let size = match std::fs::metadata(&self.path) {
            Ok(meta) => meta.len() as usize,
            Err(_) => return,
        };
        if size <= bound {
            return;
        }
        let Ok(lines) = self.read() else {
            return;
        };
        let mut text = String::new();
        for line in lines {
            text.push_str(&line);
            text.push('\n');
        }
        // Atomic: a crash or a kill leaves the old file, never an empty one.
        if let Err(error) = emuterra_fsutil::write_atomic_detailed(&self.path, text.as_bytes()) {
            eprintln!(
                "{}",
                crate::i18n::t_with("cmd.history.trim-failed", &[("error", &error.to_string())])
            );
        }
    }
}

/// The **limit** the next histories use — `cli.history_limit`.
///
/// A process-wide value, for the same reason the pager's is: the recording
/// happens after the command ran and does not hold the settings, and the
/// settings loader hands them over once.
static LIMIT: std::sync::Mutex<Option<usize>> = std::sync::Mutex::new(None);

/// The limit the settings name — `cli.history_limit`.
///
/// A **pure** reader: the number of lines of the history that are kept and
/// read. Zero is a history that is not kept.
pub fn limit_from_settings(settings: &emuterra_session::settings::Settings) -> usize {
    settings.int_or_default("cli.history_limit").max(0) as usize
}

/// Makes the histories that follow use this limit.
pub fn set_limit_from_settings(settings: &emuterra_session::settings::Settings) {
    let limit = limit_from_settings(settings);
    if let Ok(mut slot) = LIMIT.lock() {
        *slot = Some(limit);
    }
}

/// The limit a history is written and read with now.
pub fn current_limit() -> usize {
    let set = LIMIT.lock().ok().and_then(|slot| *slot);
    set.unwrap_or_else(|| limit_from_settings(&emuterra_session::settings::Settings::default()))
}

/// Records one command in the **history** — the file beside the settings
/// file.
///
/// A history that cannot be written is not a fault: the command has already
/// run and its answer is on the screen.
///
/// ## When a command is recorded
///
/// Only when the standard output **is a terminal**: the history is what a
/// **person** ran, and a script's commands are in the script. A script that
/// ran the program a thousand times leaves a thousand lines nobody asked for.
pub fn record(ctx: &crate::Ctx, line: &str) {
    if !crate::pager::stdout_is_a_terminal() {
        return;
    }
    let limit = current_limit();
    if limit == 0 {
        return;
    }
    let Some(settings_file) = ctx.settings_path.clone() else {
        return;
    };
    let history = History::new(History::path_beside(&settings_file), limit);
    let _ = history.record(line);
}
