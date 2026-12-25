//! The **serial log** — the bytes a session records, in one of the two formats
//! of `serial.log_format`.
//!
//! # The three keys
//!
//! * `serial.log_enabled` — off is the default; **off opens no file at all**,
//!   because a log path that is created for a log nobody asked for is a file
//!   the person did not want.
//! * `serial.log_path` — the empty default means `<config>/serial-<port>.log`
//!   ([`Paths::config`](emuterra_session::Paths::config), the directory of the
//!   program's own files). The port's **name** becomes the file's name after
//!   [`log_file_name`], which replaces every character that is not a letter, a
//!   digit, `.`, `-` or `_` — so `COM1`, `/dev/ttyUSB0` and `../x` all become a
//!   file **inside** the log directory and none of them can name another one.
//! * `serial.log_format` — `raw` writes the bytes as they arrived; `timestamped`
//!   writes one line per received line, prefixed with an RFC 3339 stamp.
//!
//! # The clock, and why the stamp is an argument
//!
//! The log takes the **seconds** with every write, and reads no clock — the
//! same rule as the AI crate's audit file. A test asks it about a second it
//! chose, and the session hands over its own clock (`now_ms / 1000`).
//!
//! # The timestamped format
//!
//! One line, one stamp: A line ends at `\n`; a `\r` before it — the serial world
//! writes `\r\n` — is dropped, so a Windows device does not leave an invisible
//! carriage return in every stamped line. Bytes that have not ended a line yet
//! are held until the newline arrives, which is what makes "every line" true for
//! a device that sends a line in pieces. [`SerialLog::finish`] stamps and writes
//! whatever remains when the session ends.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use emuterra_session::Settings;

/// **How the log writes** — the two words of `serial.log_format`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    /// The bytes exactly as they arrived.
    Raw,
    /// One stamped line per received line.
    Timestamped,
}

impl LogFormat {
    /// The format of a word of the schema's own vocabulary.
    ///
    /// An unknown word is **`raw`** — the schema's default — because the schema
    /// has already refused it and said so.
    pub fn from_word(word: &str) -> LogFormat {
        match word {
            "timestamped" => LogFormat::Timestamped,
            _ => LogFormat::Raw,
        }
    }

    /// The word the schema uses.
    pub fn as_str(self) -> &'static str {
        match self {
            LogFormat::Raw => "raw",
            LogFormat::Timestamped => "timestamped",
        }
    }
}

/// A **serial log**: one file, one format, opened for appending.
///
/// The file is opened in **append** mode and never truncated: a session that is
/// reopened — the same port, after a disconnect — must add to the record, not
/// replace the history that explains why it disconnected.
#[derive(Debug)]
pub struct SerialLog {
    /// The file being written.
    path: PathBuf,
    /// The format in force.
    format: LogFormat,
    /// The open file.
    file: File,
    /// The bytes of a timestamped line that has not ended yet.
    pending: Vec<u8>,
}

impl SerialLog {
    /// **Opens the log the settings name**, or answers `None` when it is off.
    ///
    /// `config` is the program's configuration directory — the one
    /// `serial.log_path`'s empty default means. The parent directory of the
    /// file is created when it is missing, so a person's own path works on the
    /// first run; an error is the caller's to report, never a silent nothing.
    pub fn from_settings(
        settings: &Settings,
        config: &Path,
        port_name: &str,
    ) -> io::Result<Option<SerialLog>> {
        Self::open(
            settings.bool_or_default("serial.log_enabled"),
            settings.str_or_default("serial.log_path"),
            LogFormat::from_word(settings.str_or_default("serial.log_format")),
            config,
            port_name,
        )
    }

    /// **Opens the log the three values name**, without the settings.
    ///
    /// The same log [`SerialLog::from_settings`] opens, from the three values
    /// themselves: the window reads its settings and hands the three over, so
    /// the window and the command line write the **same** file in the
    /// **same** format — and the rule about the path and the format lives
    /// here, once.
    ///
    /// `configured_path` is `serial.log_path` — empty means the
    /// configuration directory, and `config` is that directory.
    pub fn open(
        enabled: bool,
        configured_path: &str,
        format: LogFormat,
        config: &Path,
        port_name: &str,
    ) -> io::Result<Option<SerialLog>> {
        if !enabled {
            return Ok(None);
        }
        let path = if configured_path.is_empty() {
            config.join(log_file_name(port_name))
        } else {
            PathBuf::from(configured_path)
        };
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        Ok(Some(SerialLog {
            path,
            format,
            file,
            pending: Vec::new(),
        }))
    }

    /// The file being written.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The format in force.
    pub fn format(&self) -> LogFormat {
        self.format
    }

    /// **Writes what the device sent**, stamped with `unix_seconds` when the
    /// format is timestamped.
    ///
    /// The stamp is read once per call for every complete line, so a device
    /// that sends a line in pieces stamps the line with the second the log was
    /// told about when the newline arrived. The file is flushed after every
    /// write: a session log that loses its last line when the program dies is
    /// the one line somebody needed.
    pub fn write(&mut self, bytes: &[u8], unix_seconds: i64) -> io::Result<()> {
        match self.format {
            LogFormat::Raw => {
                self.file.write_all(bytes)?;
            }
            LogFormat::Timestamped => {
                self.pending.extend_from_slice(bytes);
                while let Some(newline) = self.pending.iter().position(|byte| *byte == b'\n') {
                    let mut line: Vec<u8> = self.pending.drain(..=newline).collect();
                    // The terminator is not part of the line: every stamped
                    // line gets exactly one `\n` of its own.
                    line.pop();
                    if line.last() == Some(&b'\r') {
                        line.pop();
                    }
                    write_stamped(&mut self.file, unix_seconds, &line)?;
                }
            }
        }
        self.file.flush()
    }

    /// **Stamps and writes the line that has not ended yet.**
    ///
    /// The caller calls this when the session closes: a device whose last line
    /// has no newline — a boot prompt, the end of a capture — must still reach
    /// the log. In `raw` format there is nothing to finish and the call only
    /// flushes.
    pub fn finish(&mut self, unix_seconds: i64) -> io::Result<()> {
        if self.format == LogFormat::Timestamped && !self.pending.is_empty() {
            let line = std::mem::take(&mut self.pending);
            let line = line.strip_suffix(b"\r").unwrap_or(&line).to_vec();
            write_stamped(&mut self.file, unix_seconds, &line)?;
        }
        self.file.flush()
    }
}

/// **The path of the log**, as the settings name it.
///
/// A non-empty `serial.log_path` is the person's own answer and is used as it
/// is written; the empty default is the configuration directory joined with
/// [`log_file_name`].
pub fn log_path(settings: &Settings, config: &Path, port_name: &str) -> PathBuf {
    let configured = settings.str_or_default("serial.log_path");
    if !configured.is_empty() {
        return PathBuf::from(configured);
    }
    config.join(log_file_name(port_name))
}

/// **The file name a port's log gets**: `serial-<port>.log`, sanitised.
///
/// Every character that is not an ASCII letter, a digit, `.`, `-` or `_` is
/// replaced by `_`, so a port name cannot carry a **path separator** into the
/// file name: `/dev/ttyUSB0` becomes `serial-_dev_ttyUSB0.log`, `COM1` becomes
/// `serial-COM1.log`, and `../x` becomes `serial-.._x.log` — three names, all
/// inside the directory they were joined to. A name of only dots would be `.`
/// or `..` on a file system that reads it that way, and it is given the name
/// `port` instead.
pub fn log_file_name(port_name: &str) -> String {
    let mut name: String = port_name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if name.is_empty() || name.chars().all(|ch| ch == '.') {
        name = "port".to_string();
    }
    format!("serial-{name}.log")
}

/// Writes one stamped line.
fn write_stamped(file: &mut File, unix_seconds: i64, line: &[u8]) -> io::Result<()> {
    file.write_all(rfc3339(unix_seconds).as_bytes())?;
    file.write_all(b" ")?;
    file.write_all(line)?;
    file.write_all(b"\n")
}

/// **An RFC 3339 timestamp** from a count of seconds since the epoch, in UTC.
///
/// A **pure** function: it reads no clock, so a test can ask it about a second
/// it chose. It is the same calendar arithmetic as the AI crate's audit file
/// and the window's status strip — Howard Hinnant's `civil_from_days` — written
/// out here because this crate must not depend on either of them, and a pure
/// function of a number is a thing that can be copied.
pub fn rfc3339(unix_seconds: i64) -> String {
    let days = unix_seconds.div_euclid(86_400);
    let seconds_of_day = unix_seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        seconds_of_day / 3600,
        (seconds_of_day % 3600) / 60,
        seconds_of_day % 60
    )
}

/// Days from 1970-01-01 to a civil date (Hinnant).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    // Shift the epoch to 0000-03-01 so that the leap day is the last day of
    // the "year", and a 400- and a 100-year rule become one expression.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m, d)
}
