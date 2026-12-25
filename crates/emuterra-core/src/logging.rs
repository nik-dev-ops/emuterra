//! The **log file** — the `tracing` subscriber that writes it.
//!
//! ## Why this module exists
//!
//! Because the `log.*` settings were read by nobody: there was no subscriber,
//! no log file and no rotation — the `tracing` events the program emits went
//! nowhere.
//!
//! ## What it writes
//!
//! One line per event: the time, the level, the target and the message. The
//! file is **rotated** when it grows past `log.max_size_mb`, and the oldest
//! files are removed when there are more than `log.max_files` of them.
//!
//! ## What it does not write
//!
//! A **secret**. Every line goes through the [redactor](crate::crash::Redactor)
//! when `log.redact_secrets` is on — and in a **release** build it is on
//! whatever the settings say, because a release build that writes a password
//! to a file on the person's disk is a defect and not a choice.
//!
//! [redactor]: crate::crash::Redactor

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use emuterra_session::logging::{LogConfig, LogLevel};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Record};
use tracing::{Event, Id, Metadata, Subscriber};

/// The **subscriber** — the thing that turns the program's events into lines.
///
/// It is a `tracing` subscriber and not a wrapper around one: the tracing
/// stack has no file appender in this build, and the program needs a file
/// that **rotates** and that **redacts** — two things a subscriber of our
/// own does in one place.
struct FileSubscriber {
    /// The configuration — the level and the redaction.
    config: LogConfig,
    /// The file the lines go into.
    path: PathBuf,
    /// The lock the writer takes: the log is written from every thread of the
    /// program, and a line that is half written is a line that cannot be
    /// read.
    writer: Mutex<()>,
}

/// Writes one line into the log file — the rotation and the redaction.
///
/// The **rotation** is decided by the file's own size on the disk, so it
/// needs no state of its own: a program that was killed and started again
/// rotates the same way.
pub fn write_line(config: &LogConfig, path: &Path, line: &str) {
    let redactor = if config.redact || !cfg!(debug_assertions) {
        Some(crate::crash::Redactor::new())
    } else {
        None
    };
    let text = match &redactor {
        Some(redactor) => redactor.redact(line),
        None => line.to_string(),
    };
    let mut text = text;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    if let Some(parent) = path.parent() {
        if let Err(error) = std::fs::create_dir_all(parent) {
            tracing::debug!("the log directory could not be made: {error}");
            return;
        }
    }
    // The **rotation**: the file is moved aside before it grows past the
    // bound, and the files that are already there are moved one step further
    // — the oldest one goes away.
    if file_is_at_the_bound(config, path) {
        rotate(config, path);
    }
    match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        Ok(mut file) => {
            if let Err(error) = file.write_all(text.as_bytes()) {
                tracing::debug!("the log line could not be written: {error}");
            }
        }
        Err(error) => {
            tracing::debug!("the log file could not be opened: {error}");
        }
    }
}

/// Whether the file is at the bound.
fn file_is_at_the_bound(config: &LogConfig, path: &Path) -> bool {
    match std::fs::metadata(path) {
        Ok(meta) => meta.len() >= config.max_size_bytes.max(1),
        Err(_) => false,
    }
}

/// Moves the files one step further and drops the oldest.
///
/// The **kept** files are the current one and the ones beside it: with five
/// files kept they are `emuterra.log`, `emuterra.log.1` … `emuterra.log.4`.
/// The oldest of them goes away when the file is rotated, so the number of
/// files on the disk never grows past the bound.
fn rotate(config: &LogConfig, path: &Path) {
    let kept = config.max_files.max(1);
    if kept == 1 {
        // One file kept: the old one goes and the new one starts empty.
        let _ = std::fs::remove_file(path);
        return;
    }
    let _ = std::fs::remove_file(rotated_path(path, kept - 1));
    for index in (1..kept - 1).rev() {
        let from = rotated_path(path, index);
        let to = rotated_path(path, index + 1);
        if from.exists() {
            let _ = std::fs::rename(&from, &to);
        }
    }
    if path.exists() {
        let _ = std::fs::rename(path, rotated_path(path, 1));
    }
}

/// The path of the n-th rotated file.
fn rotated_path(path: &Path, index: u32) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(format!(".{index}"));
    PathBuf::from(name)
}

impl Subscriber for FileSubscriber {
    /// Whether the event is written at all.
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        let level = match *metadata.level() {
            tracing::Level::TRACE => LogLevel::Trace,
            tracing::Level::DEBUG => LogLevel::Debug,
            tracing::Level::INFO => LogLevel::Info,
            tracing::Level::WARN => LogLevel::Warn,
            tracing::Level::ERROR => LogLevel::Error,
        };
        level <= self.config.level
    }

    /// The spans are not written: the log is a line per event, and a line
    /// per span would be a second format nobody asked for.
    fn new_span(&self, _span: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    /// Nothing to record: the spans carry no line.
    fn record(&self, _span: &Id, _values: &Record<'_>) {}

    /// Nothing to follow.
    fn record_follows_from(&self, _span: &Id, _follows: &Id) {}

    /// The **event** — the one thing the log is made of.
    fn event(&self, event: &Event<'_>) {
        let mut visitor = Fields::default();
        event.record(&mut visitor);
        let line = format!(
            "{} {} {} {}",
            timestamp(),
            event.metadata().level(),
            event.metadata().target(),
            visitor.text()
        );
        let _guard = self.writer.lock();
        write_line(&self.config, &self.path, &line);
    }

    /// Nothing to do on the way in.
    fn enter(&self, _span: &Id) {}

    /// Nothing to do on the way out.
    fn exit(&self, _span: &Id) {}
}

/// The **fields** of an event, as one piece of text.
#[derive(Default)]
struct Fields {
    /// The message the event carries.
    message: String,
    /// The other fields, as `name=value` pairs.
    rest: Vec<String>,
}

impl Fields {
    /// The line's own text.
    fn text(&self) -> String {
        let mut out = self.message.clone();
        for field in &self.rest {
            out.push(' ');
            out.push_str(field);
        }
        out
    }
}

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let text = format!("{field}={value:?}");
        if field.name() == "message" {
            self.message = text.trim_start_matches("message=").to_string();
        } else {
            self.rest.push(text);
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        let text = format!("{field}={value}");
        if field.name() == "message" {
            self.message = value.to_string();
        } else {
            self.rest.push(text);
        }
    }
}

/// The **time** of the line — UTC, to the second.
///
/// The zone is not printed: the log is read by a person and by a program, and
/// a program that wants the exact time reads the file's own timestamps. The
/// program prints UTC everywhere else too, and a log that mixed the two would
/// be a log nobody could read.
fn timestamp() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let seconds = now.as_secs();
    let days = seconds / 86_400;
    let rest = seconds % 86_400;
    let (year, month, day) = civil_from_days(days as i64);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        (rest % 3600) / 60,
        rest % 60
    )
}

/// The **date** of a day count since the epoch (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// The **error** of the installation — why the log is not there.
#[derive(Debug)]
pub enum InstallError {
    /// The file could not be prepared.
    File(String),
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InstallError::File(why) => write!(f, "the log file could not be prepared: {why}"),
        }
    }
}

/// Installs the **log file** — the subscriber that writes it.
///
/// The settings decide everything: the level (`log.level`), whether there is
/// a file at all (`log.file`), how large it may grow (`log.max_size_mb`), how
/// many files are kept (`log.max_files`) and whether the lines are redacted
/// (`log.redact_secrets`).
///
/// The **redaction** is mandatory in a release build: `log.redact_secrets`
/// says "redaction in a release build is mandatory", and a release build that
/// writes a secret to a file on the person's disk is a defect and not a
/// choice.
pub fn install(config: &LogConfig, path: &Path) -> Result<(), InstallError> {
    if !config.to_file {
        return Ok(());
    }
    let subscriber = FileSubscriber {
        config: config.clone(),
        path: path.to_path_buf(),
        writer: Mutex::new(()),
    };
    // The subscriber is **global**: the events come from every thread of the
    // program, and a subscriber that belonged to one window would leave the
    // other windows' events unwritten.
    let _ = tracing::subscriber::set_global_default(subscriber);
    Ok(())
}

/// The **configuration** the settings describe, and the file they name.
///
/// The two are one call because a caller that had to ask twice could ask
/// with two different settings.
pub fn prepare(settings: &emuterra_session::Settings) -> (LogConfig, PathBuf) {
    let config = LogConfig::from_settings(settings);
    let path = emuterra_session::Paths::resolve().log_file();
    (config, path)
}
