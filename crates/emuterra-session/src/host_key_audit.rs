//! The **host-key audit log** — the record of a changed host key the program
//! accepted **without asking**.
//!
//! ## Why the log exists
//!
//! Because `ssh.host_key_changed = "accept-and-log"` is the one setting in this
//! program that lets a connection continue past a **changed** host key. So
//! there has to be a log.
//!
//! ## What it holds, and what it never holds
//!
//! One line per accepted change: the **time**, the **host**, the **port**, the
//! **recorded** fingerprint and the **offered** one, and the decision. It never
//! holds a key, a password or a session's text — the fingerprints are the two
//! public halves of the comparison and nothing else is written.
//!
//! ## Append-only
//!
//! The file is opened with `append` and never truncated, never rewritten and
//! never read back to change it: a record that can be edited is not a record.
//! It is created `0600` and an existing file's mode is narrowed to `0600` on
//! every append — the same rule `emuterra-fsutil` applies, because a log of
//! what the program did is a file of the person.
//!
//! ## The clock is the caller's
//!
//! The **time** is an argument of the record and the pure helper
//! [`rfc3339`] turns a count of seconds into the string, so a test can ask it
//! about a second it chose.

use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// What to do when a host's key **changed** — `ssh.host_key_changed`.
///
/// ## The two answers, and the default
///
/// * This is the **default**, and it is the answer a settings file that does
///   not mention the key gets.
/// * **Accept and log** — the new key replaces the recorded one, the connect
///   carries on, and the change is written to the **audit log**.
///
/// ## An unknown value is `Ask`
///
/// A value the schema does not know is **not** a licence to accept a changed
/// key: the answer is the safe one. The schema refuses the value on a write
/// anyway, so this only decides what an old or hand-edited file means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangedKeyPolicy {
    /// Ask the person — the default.
    Ask,
    /// Accept the new key, connect, and write the audit line.
    AcceptAndLog,
}

impl ChangedKeyPolicy {
    /// The schema's word for **ask**.
    pub const ASK: &'static str = "ask";
    /// The schema's word for **accept and log**.
    pub const ACCEPT_AND_LOG: &'static str = "accept-and-log";

    /// The policy a setting value names — and `Ask` for every value that is
    /// not `accept-and-log`.
    pub fn parse(value: &str) -> ChangedKeyPolicy {
        match value.trim() {
            Self::ACCEPT_AND_LOG => ChangedKeyPolicy::AcceptAndLog,
            _ => ChangedKeyPolicy::Ask,
        }
    }

    /// The word the policy is written as.
    pub fn as_str(self) -> &'static str {
        match self {
            ChangedKeyPolicy::Ask => Self::ASK,
            ChangedKeyPolicy::AcceptAndLog => Self::ACCEPT_AND_LOG,
        }
    }
}

/// The hosts `ssh.accept_and_log_hosts` names — split on commas and whitespace,
/// empty items dropped.
///
/// `accept-and-log` is an **opt-in per host**: the policy alone
/// accepts nothing, and a host must be listed by name.
pub fn parse_opt_in_hosts(value: &str) -> Vec<String> {
    value
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether `host` is one of the opted-in names — an exact name, compared without
/// regard to case; no patterns, because a wildcard would opt in a whole fleet.
pub fn host_is_opted_in(hosts: &[String], host: &str) -> bool {
    hosts.iter().any(|item| item.eq_ignore_ascii_case(host))
}

/// **One accepted change**, as the log holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostKeyAuditRecord {
    /// When the change was accepted — an **RFC 3339** string, handed over by
    /// the caller.
    pub time: String,
    /// The host whose key changed.
    pub host: String,
    /// The port it was asked on.
    pub port: u16,
    /// The fingerprint that **was** recorded (`SHA256:…`).
    pub recorded_fingerprint_sha256: String,
    /// The fingerprint the server **offered** (`SHA256:…`).
    pub offered_fingerprint_sha256: String,
    /// The decision — `accept-and-log`.
    pub decision: String,
}

impl HostKeyAuditRecord {
    /// A record, from the five facts and the time.
    pub fn new(
        time: impl Into<String>,
        host: impl Into<String>,
        port: u16,
        recorded_fingerprint_sha256: impl Into<String>,
        offered_fingerprint_sha256: impl Into<String>,
    ) -> HostKeyAuditRecord {
        HostKeyAuditRecord {
            time: time.into(),
            host: host.into(),
            port,
            recorded_fingerprint_sha256: recorded_fingerprint_sha256.into(),
            offered_fingerprint_sha256: offered_fingerprint_sha256.into(),
            decision: ChangedKeyPolicy::ACCEPT_AND_LOG.to_string(),
        }
    }
}

/// **What went wrong** while a change was recorded.
#[derive(Debug)]
pub enum HostKeyAuditError {
    /// The record could not be written as JSON.
    Json(String),
    /// The file could not be opened, written or created.
    Io { path: PathBuf, source: io::Error },
}

impl fmt::Display for HostKeyAuditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HostKeyAuditError::Json(detail) => {
                write!(f, "the record is not valid JSON: {detail}")
            }
            HostKeyAuditError::Io { path, source } => {
                write!(
                    f,
                    "cannot write the host-key audit log at {}: {source}",
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for HostKeyAuditError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            HostKeyAuditError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// The **writer** — the one way a change reaches the file.
///
/// It holds the file's **path** and it **appends** and never rewrites.
#[derive(Debug, Clone)]
pub struct HostKeyAuditWriter {
    path: PathBuf,
}

impl HostKeyAuditWriter {
    /// A writer for a file.
    pub fn new(path: impl Into<PathBuf>) -> HostKeyAuditWriter {
        HostKeyAuditWriter { path: path.into() }
    }

    /// The file this writer appends to.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// **Appends** one record.
    ///
    /// The record is written as **one JSON line**, and the file is never
    /// truncated: a refusal leaves the file exactly as it was, so a record that
    /// was not written is a record that was never written.
    pub fn append(&self, record: &HostKeyAuditRecord) -> Result<(), HostKeyAuditError> {
        let mut line = serde_json::to_string(record)
            .map_err(|error| HostKeyAuditError::Json(error.to_string()))?;
        line.push('\n');
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|source| HostKeyAuditError::Io {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
        }
        let mut file = open_append(&self.path)?;
        file.write_all(line.as_bytes())
            .map_err(|source| HostKeyAuditError::Io {
                path: self.path.clone(),
                source,
            })?;
        file.flush().map_err(|source| HostKeyAuditError::Io {
            path: self.path.clone(),
            source,
        })
    }
}

/// Opens the file for **appending**, `0600`, never truncating it.
fn open_append(path: &Path) -> Result<fs::File, HostKeyAuditError> {
    let mut opts = OpenOptions::new();
    opts.create(true).append(true);

    // The mode belongs in the `open` and not after it: `mode` holds only when
    // the file is **created**, and a file that already exists keeps the
    // permission its inode has — which is why the permission is set again
    // below, for the file that was already there.
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }

    let file = opts.open(path).map_err(|source| HostKeyAuditError::Io {
        path: path.to_path_buf(),
        source,
    })?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|source| HostKeyAuditError::Io {
                path: path.to_path_buf(),
                source,
            })?;
    }

    Ok(file)
}

/// The answer a decider gives **without asking** — and the record it writes.
///
/// ## The rule
///
/// `true` when the change was **accepted and written down**: the caller may
/// connect and replace the recorded key. `false` in every other case — the
/// policy says *ask*, or the record could not be written.
///
/// ## The host must be opted in
///
/// `opt_in_hosts` is `ssh.accept_and_log_hosts`: a host that is not listed is
/// asked about, whatever the policy says. The accepted key is **not** trusted
/// (`ChangedDecision::AcceptAndLog`): nothing is written to `known_hosts` and no
/// password or keyboard-interactive answer is sent to it.
///
/// ## Why a record that could not be written is **not** an acceptance
///
/// Because the setting says *accept **and log***: the log is half of the
/// promise, and a change nobody can read is a change that happened in silence.
/// So a failed write falls back to **asking**, which is the answer that cannot
/// connect by accident.
pub fn accept_changed_key(
    policy: ChangedKeyPolicy,
    opt_in_hosts: &[String],
    writer: &HostKeyAuditWriter,
    host: &str,
    port: u16,
    recorded_fingerprint_sha256: &str,
    offered_fingerprint_sha256: &str,
) -> bool {
    if policy != ChangedKeyPolicy::AcceptAndLog || !host_is_opted_in(opt_in_hosts, host) {
        return false;
    }
    let record = HostKeyAuditRecord::new(
        rfc3339(now_seconds()),
        host,
        port,
        recorded_fingerprint_sha256,
        offered_fingerprint_sha256,
    );
    writer.append(&record).is_ok()
}

/// The **now**, in seconds since the epoch.
///
/// A function and not a constant: the clock is read **here**, once, and the
/// pure [`rfc3339`] turns it into the string the record carries.
fn now_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// An **RFC 3339** timestamp from a count of seconds since the epoch, in UTC.
///
/// A **pure** function: it reads no clock, so a test can ask it about a second
/// it chose. The calendar is Howard Hinnant's `civil_from_days` — the
/// arithmetic every calendar agrees on.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_answers_are_the_schema_s_own_words() {
        assert_eq!(ChangedKeyPolicy::parse("ask"), ChangedKeyPolicy::Ask);
        assert_eq!(
            ChangedKeyPolicy::parse("accept-and-log"),
            ChangedKeyPolicy::AcceptAndLog
        );
        // An unknown value is the safe one.
        assert_eq!(ChangedKeyPolicy::parse("yes"), ChangedKeyPolicy::Ask);
        assert_eq!(ChangedKeyPolicy::parse(""), ChangedKeyPolicy::Ask);
        assert_eq!(ChangedKeyPolicy::Ask.as_str(), "ask");
    }

    #[test]
    fn the_calendar_is_the_one_everybody_agrees_on() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_000_000_000), "2001-09-09T01:46:40Z");
        assert_eq!(rfc3339(1_767_225_600), "2026-01-01T00:00:00Z");
    }
}
