//! The **audit log** — an append-only record of every decision the assistant
//! made.
//!
//! One line carries the **time**, the **profile**, the **tool**, a **short
//! summary** and the **decision** — and never the session's text, never the
//! prompt and never the key.
//!
//! ## Why the content is refused and not merely left out
//!
//! A record type with no content field is not enough on its own: a `summary`
//! is a `String`, and a caller that puts the terminal's output into it would
//! put the output into the file. So the writer **refuses** a summary that is
//! longer than [`MAX_SUMMARY_BYTES`] or that carries a line break. The refusal
//! is **loud** (an [`AuditError`]) and the file is **not touched** by it, so a
//! record that was refused is a record that was never written and not a
//! half-written line.
//!
//! ## Why the file is append-only
//!
//! Because **a record that can be edited is not a record**. The writer
//! opens with `OpenOptions::append` and never truncates, never rewrites and
//! never reads the file back to change it. The file is created `0600`, and an
//! existing file's mode is **narrowed** to `0600` on every append — the same
//! rule `emuterra-fsutil` applies to the files it writes, because a log of
//! what the program did is a file of the person, not of the world.
//!
//! ## Why the writer reads no clock
//!
//! The **time is an argument**: the record carries it as a string, and the
//! caller hands it over. A writer that read the clock would be a writer whose
//! output could not be checked, and the crate's other modules follow the same
//! rule (`badge_tooltip.rs`, `cursor.rs`, the transfer engine). The pure
//! helper [`rfc3339`] turns a count of seconds into the string, so the clock
//! is read **by the caller** and never by this module.
//!
//! ## The decision vocabulary
//!
//! The **four** decisions — `allowed`, `asked`, `allowed after
//! approval` and `refused` — and nothing else. A word that is not one of them
//! is **refused**, not stored as a free word: an audit log whose vocabulary
//! grows is an audit log nobody can read a decision out of.
//!
//! ## The **fifth** word: `dismissed`
//!
//! The **suggestion panel** of the window has three answers of its own. A
//! panel that is closed without an answer is a decision **not to run**, and a
//! decision that is not in the log is a decision nobody can read. So the
//! panel's third answer has a word of its own: `dismissed`.
//!
//! ## Why the gate's own close is still `refused`
//!
//! The MCP gate asks a person through the window's **confirmation** panel, and
//! a person who closes that panel has **refused** the tool: the gate has no
//! third answer, and `refused` is the word that means «the tool did not run».
//! The suggestion panel is a different question — *shall this command run?* —
//! and a closed panel there is a **dismissal**, not a refusal: nothing was
//! proposed to be refused, the panel was simply closed. The two are different
//! facts and they have different words.

use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use emuterra_session::settings::Settings;
use serde::{Deserialize, Serialize};

use crate::config::AiSettings;

/// The **longest summary** a record may carry, in bytes.
///
/// ## Why this number is here and not in `settings.toml`
///
/// It is a limit on **what is taken from another program** — the model's
/// answer is another program's text — and it is the same kind of constant as
/// `emuterra_ui::urls::MAX_URL_LEN` and `emuterra_termcore::cwd::MAX_CWD_PATH_BYTES`.
/// It is not a preference: a person who wants a longer summary in the log
/// wants the log to hold the content, and that is the one thing the audit must
/// not do.
pub const MAX_SUMMARY_BYTES: usize = 200;

/// `allowed`, `asked`, `allowed after approval` and `refused`, plus the
/// panel's own `dismissed` (see the module's header).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Decision {
    /// The tool was allowed without asking.
    #[serde(rename = "allowed")]
    Allowed,
    /// The person was asked.
    #[serde(rename = "asked")]
    Asked,
    /// The person was asked and said yes.
    #[serde(rename = "allowed after approval")]
    AllowedAfterApproval,
    /// The tool was refused.
    #[serde(rename = "refused")]
    Refused,
    /// The **panel was closed without an answer** — a decision **not** to run.
    ///
    /// The suggestion panel's third answer. It is **not** `refused`: nothing
    /// was proposed that could be refused, the panel was closed. The gate's
    /// own close stays `refused` (see the module's header).
    #[serde(rename = "dismissed")]
    Dismissed,
}

impl Decision {
    /// **The decisions**, plus the panel's
    /// own `dismissed`.
    pub const ALL: &'static [&'static str] = &[
        "allowed",
        "asked",
        "allowed after approval",
        "refused",
        "dismissed",
    ];

    /// The word this decision is written as.
    pub fn as_str(self) -> &'static str {
        match self {
            Decision::Allowed => "allowed",
            Decision::Asked => "asked",
            Decision::AllowedAfterApproval => "allowed after approval",
            Decision::Refused => "refused",
            Decision::Dismissed => "dismissed",
        }
    }

    /// The decision a word names — or `None`, because a word that is not one
    /// of them is **refused** and not stored as a free word.
    pub fn parse(word: &str) -> Option<Decision> {
        match word {
            "allowed" => Some(Decision::Allowed),
            "asked" => Some(Decision::Asked),
            "allowed after approval" => Some(Decision::AllowedAfterApproval),
            "refused" => Some(Decision::Refused),
            "dismissed" => Some(Decision::Dismissed),
            _ => None,
        }
    }
}

impl fmt::Display for Decision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// **One decision**, as the log holds it.
///
/// There is **no field** for the session's text, for the prompt or for the
/// key — and the writer refuses a summary that would carry the text (see the
/// module's header).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditRecord {
    /// When the decision was made — an **RFC 3339** string, handed over by
    /// the caller. The writer reads no clock.
    pub time: String,
    /// The name of the profile in force.
    pub profile: String,
    /// The tool the decision was about.
    pub tool: String,
    /// A **short** summary of what was asked for — and never the text itself.
    pub summary: String,
    /// The decision.
    pub decision: Decision,
}

impl AuditRecord {
    /// A record, from the five facts.
    pub fn new(
        time: impl Into<String>,
        profile: impl Into<String>,
        tool: impl Into<String>,
        summary: impl Into<String>,
        decision: Decision,
    ) -> AuditRecord {
        AuditRecord {
            time: time.into(),
            profile: profile.into(),
            tool: tool.into(),
            summary: summary.into(),
            decision,
        }
    }

    /// **The rules the record must satisfy** before it is written.
    ///
    /// * the **tool** names something — an empty tool is a record about
    ///   nothing;
    /// * no field carries a **line break**, because a record is one line and
    ///   because a text with line breaks in it is the session's text;
    /// * the **summary** is at most [`MAX_SUMMARY_BYTES`] bytes — a longer
    ///   summary is the content, and the content is not what this file holds.
    pub fn check(&self) -> Result<(), AuditError> {
        if self.tool.trim().is_empty() {
            return Err(AuditError::ToolIsEmpty);
        }
        for (name, text) in [
            ("time", &self.time),
            ("profile", &self.profile),
            ("tool", &self.tool),
            ("summary", &self.summary),
        ] {
            if text.contains('\n') || text.contains('\r') {
                return Err(AuditError::FieldHasLineBreak {
                    field: name.to_string(),
                });
            }
        }
        if self.summary.len() > MAX_SUMMARY_BYTES {
            return Err(AuditError::SummaryTooLong {
                bytes: self.summary.len(),
                limit: MAX_SUMMARY_BYTES,
            });
        }
        Ok(())
    }
}

/// The **suggestion panel's** record — the window's own decision, in the
/// **gate's** line format.
///
/// ## Why the panel's line looks like the gate's line
///
/// Because it is the **same file** and the same reader: `emt ai audit`
/// prints one table, and a decision of the panel that were in another shape
/// would be a row the reader has to guess about. So the panel's decisions are
/// records of the same type, and only the **tool** says where the decision
/// came from: `palette:<action>`.
///
/// ## What it carries, and what it does not
///
/// The **time**, the **profile**, the **tool** (the palette's action), a
/// **summary** of the size of the suggestion and the **decision** — and
/// **never** the command the model proposed, never the prompt and never the
/// key. The summary names the **session** the panel was opened over and the
/// **byte count** of the suggestion: two facts a reader can act on and no
/// content.
///
/// ## Why the bytes and not the text
///
/// Because a byte count is a fact about the size of the answer and the text
/// is the answer. A log that held the text would hold every secret the model
/// was shown, and the audit log is written `0600` for the person's own
/// machine — which is a reason to keep it small, not a licence.
pub fn panel_record(
    time: impl Into<String>,
    profile: impl Into<String>,
    action: &str,
    bytes: usize,
    session: Option<u64>,
    decision: Decision,
) -> AuditRecord {
    let summary = match session {
        Some(session) => format!("session {session}, {bytes} bytes"),
        None => format!("{bytes} bytes"),
    };
    AuditRecord::new(
        time,
        profile,
        format!("palette:{action}"),
        summary,
        decision,
    )
}

/// **What went wrong** while a decision was recorded.
#[derive(Debug)]
pub enum AuditError {
    /// The record names no tool.
    ToolIsEmpty,
    /// One of the record's fields carries a line break.
    FieldHasLineBreak { field: String },
    /// The summary is longer than [`MAX_SUMMARY_BYTES`].
    SummaryTooLong { bytes: usize, limit: usize },
    /// The record could not be written as JSON.
    Json(String),
    /// The file could not be opened, written or created.
    Io { path: PathBuf, source: io::Error },
}

impl fmt::Display for AuditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AuditError::ToolIsEmpty => write!(f, "the record names no tool"),
            AuditError::FieldHasLineBreak { field } => {
                write!(f, "the {field} of the record carries a line break")
            }
            AuditError::SummaryTooLong { bytes, limit } => write!(
                f,
                "the summary is {bytes} bytes long and the limit is {limit} — a summary \
                 that long is the content, and the audit holds the decision"
            ),
            AuditError::Json(detail) => write!(f, "the record is not valid JSON: {detail}"),
            AuditError::Io { path, source } => {
                write!(
                    f,
                    "cannot write the audit log at {}: {source}",
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for AuditError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            AuditError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// **The writer** — the one way a decision reaches the file.
///
/// It holds the file's **path** and whether the audit is **on** at all
/// (`ai.audit`), and it **appends** and never rewrites.
#[derive(Debug, Clone)]
pub struct AuditWriter {
    path: PathBuf,
    enabled: bool,
}

impl AuditWriter {
    /// A writer for a file, with the switch given as an argument.
    pub fn new(path: impl Into<PathBuf>, enabled: bool) -> AuditWriter {
        AuditWriter {
            path: path.into(),
            enabled,
        }
    }

    /// A writer for a file, with the switch read out of the **settings**.
    ///
    /// `ai.audit` is the key, and this is its **first reader**. The value
    /// comes from the schema and not from a copy of it, so a change of the
    /// default is seen here.
    pub fn from_settings(path: impl Into<PathBuf>, settings: &Settings) -> AuditWriter {
        AuditWriter::new(path, AiSettings::from_settings(settings).audit)
    }

    /// The file this writer appends to.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the audit is **on**. A writer that is off writes **nothing**
    /// and does not even create the file.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// **Appends** one record.
    ///
    /// Nothing is written when the audit is off, and a record that breaks the
    /// rules is **refused** — the file is not touched, so a refused record is
    /// a record that was never written.
    pub fn append(&self, record: &AuditRecord) -> Result<(), AuditError> {
        if !self.enabled {
            return Ok(());
        }
        record.check()?;
        let mut line =
            serde_json::to_string(record).map_err(|error| AuditError::Json(error.to_string()))?;
        line.push('\n');
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|source| AuditError::Io {
                    path: parent.to_path_buf(),
                    source,
                })?;
                // On Windows the **directory** the log lives in
                // gets the owner-only DACL too, its pair marked inheritable
                // so a log that arises here tomorrow by any route is born
                // restricted. A no-op on Unix, where the `mode` at creation
                // is the Unix half of the rule (the module doc).
                emuterra_fsutil::restrict_to_owner(parent).map_err(|source| AuditError::Io {
                    path: parent.to_path_buf(),
                    source: source.into(),
                })?;
            }
        }
        let mut file = open_append(&self.path)?;
        file.write_all(line.as_bytes())
            .map_err(|source| AuditError::Io {
                path: self.path.clone(),
                source,
            })?;
        file.flush().map_err(|source| AuditError::Io {
            path: self.path.clone(),
            source,
        })
    }

    /// **Reads the log back**, honouring this writer's own switch.
    pub fn listing(&self) -> AuditListing {
        read(&self.path, self.enabled)
    }
}

/// Opens the file for **appending**, `0600`, never truncating it.
///
/// On Windows the file gets an explicit **owner-only DACL**,
/// applied here on every append, so the mechanism also **heals**
/// a log written before the rule existed. The application sits between the
/// `open` and the caller's first byte, so no record is ever in a file the
/// directory merely grants.
fn open_append(path: &Path) -> Result<fs::File, AuditError> {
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

    let file = opts.open(path).map_err(|source| AuditError::Io {
        path: path.to_path_buf(),
        source,
    })?;

    // Windows: the descriptor, before a byte goes in; Unix: no-op (`Ok`),
    // the `mode` above and the `set_permissions` below are the Unix half.
    emuterra_fsutil::restrict_to_owner(path).map_err(|source| AuditError::Io {
        path: path.to_path_buf(),
        source: source.into(),
    })?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|source| AuditError::Io {
                path: path.to_path_buf(),
                source,
            })?;
    }

    Ok(file)
}

/// **What the log holds** — and, when it holds nothing, **why**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditListing {
    /// The audit is **turned off** (`ai.audit = false`).
    ///
    /// Its own variant and not an empty list: "the audit is off" and "no
    /// decision was made" are two different facts, and a reader that cannot
    /// tell them apart reads the second one into the first.
    Off,
    /// The file is **not there** — no decision was ever recorded.
    Missing,
    /// The records, and how many lines could not be read.
    Records {
        /// The records, oldest first — the order they were written in.
        records: Vec<AuditRecord>,
        /// The lines that are **not** records. A line that cannot be read is
        /// counted and not hidden: a log with a damaged line is a log with a
        /// damaged line.
        unreadable: usize,
    },
    /// The file is there and could not be read.
    Unreadable { reason: String },
}

impl AuditListing {
    /// The records — empty for every other answer.
    pub fn records(&self) -> &[AuditRecord] {
        match self {
            AuditListing::Records { records, .. } => records,
            _ => &[],
        }
    }

    /// Whether the listing holds **no** record.
    pub fn is_empty(&self) -> bool {
        self.records().is_empty()
    }

    /// The **sentence** a reader shows — the CLI's `emt ai audit`
    /// prints it, and the reason the log is off is a sentence and not an
    /// empty table.
    pub fn sentence(&self) -> String {
        match self {
            AuditListing::Off => "the audit is turned off (ai.audit = false)".to_string(),
            AuditListing::Missing => "no decision has been recorded yet".to_string(),
            AuditListing::Records {
                records,
                unreadable,
            } => {
                if *unreadable > 0 {
                    format!(
                        "{} decision(s) recorded, {} line(s) could not be read",
                        records.len(),
                        unreadable
                    )
                } else {
                    format!("{} decision(s) recorded", records.len())
                }
            }
            AuditListing::Unreadable { reason } => {
                format!("the audit log could not be read: {reason}")
            }
        }
    }
}

/// **Reads the log**, honouring the switch.
///
/// `enabled` is the answer to `ai.audit`, and it is an **argument**: a reader
/// that read the settings behind the caller's back would be a reader nobody
/// could test with two different settings.
pub fn read(path: &Path, enabled: bool) -> AuditListing {
    if !enabled {
        return AuditListing::Off;
    }
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return AuditListing::Missing;
        }
        Err(error) => {
            return AuditListing::Unreadable {
                reason: format!("{}: {error}", path.display()),
            };
        }
    };
    let mut records = Vec::new();
    let mut unreadable = 0usize;
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<AuditRecord>(line) {
            Ok(record) => records.push(record),
            Err(_) => unreadable += 1,
        }
    }
    AuditListing::Records {
        records,
        unreadable,
    }
}

/// **An RFC 3339 timestamp** from a count of seconds since the epoch, in UTC.
///
/// A **pure** function: it reads no clock, so a test can ask it about a
/// second it chose. The caller reads the clock and hands the seconds over.
///
/// The calendar is Howard Hinnant's `civil_from_days` — the arithmetic every
/// calendar agrees on, and the same one `crates/emuterra-ui/src/clock.rs` and
/// `crates/emuterra-sshcore/src/keygen.rs` use. It is written out here
/// because the AI crate must not depend on the window's crate, and a **pure**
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Read-back on Windows: the audit **file** and its
    /// **directory** carry the explicit owner-only DACL after a record —
    /// and a log that exists from before the rule is **healed** by the next
    /// append, because `open_append` restricts on every write.
    #[cfg(windows)]
    #[test]
    fn the_audit_log_and_its_directory_get_the_owner_only_dacl() {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-audit-dacl-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("ai-audit.jsonl");
        let record = AuditRecord::new(
            rfc3339(0),
            "default",
            "palette:suggest-command",
            "session 1, 3 bytes",
            Decision::Allowed,
        );
        // A plain std log file from before the rule: the append must heal it.
        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, "{\"old\": true}\n").unwrap();
        // What the log looks like **before** the writer touches it. On a
        // machine whose directory grants exactly SYSTEM and the user this
        // can already read clean — the accident the row stops relying on —
        // so the read-back is recorded and the after-arms demand the
        // protected descriptor either way.
        let before =
            emuterra_fsutil::owner_only_state(&path).expect("the old log's DACL reads back");
        let writer = AuditWriter::new(path.clone(), true);
        writer.append(&record).expect("the record is written");
        emuterra_fsutil::check_owner_only(&path).expect("the audit log is owner-only");
        emuterra_fsutil::check_owner_only(&dir).expect("the audit directory is owner-only");
        if !before.protected {
            // The healing case really happened on this machine: an
            // unprotected log became owner-only and protected only because
            // this append ran. A mutation that removes the restrict call
            // turns the `check_owner_only(&path)` above red.
            eprintln!("healed: the pre-existing audit log was unprotected before the append");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_calendar_is_the_one_everybody_agrees_on() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_000_000_000), "2001-09-09T01:46:40Z");
        assert_eq!(rfc3339(1_767_225_600), "2026-01-01T00:00:00Z");
        // A second before the epoch is still on the day before it.
        assert_eq!(rfc3339(-1), "1969-12-31T23:59:59Z");
    }

    #[test]
    fn the_four_decisions_are_the_specs_own() {
        assert_eq!(Decision::ALL.len(), 5);
        assert_eq!(Decision::Allowed.as_str(), "allowed");
        assert_eq!(Decision::Asked.as_str(), "asked");
        assert_eq!(
            Decision::AllowedAfterApproval.as_str(),
            "allowed after approval"
        );
        assert_eq!(Decision::Refused.as_str(), "refused");
        // The **fifth** word: the panel that was closed without an answer.
        assert_eq!(Decision::Dismissed.as_str(), "dismissed");
        for word in Decision::ALL {
            assert_eq!(Decision::parse(word).map(|d| d.as_str()), Some(*word));
        }
        assert_eq!(Decision::parse("maybe"), None);
        assert_eq!(Decision::parse("ALLOWED"), None);
    }

    #[test]
    fn the_panels_record_names_the_palette_and_carries_no_content() {
        let record = panel_record(
            "2026-11-15T10:00:00Z",
            "default",
            "suggest-command",
            17,
            Some(42),
            Decision::Allowed,
        );
        assert_eq!(record.tool, "palette:suggest-command");
        assert_eq!(record.summary, "session 42, 17 bytes");
        assert_eq!(record.decision, Decision::Allowed);
        assert!(record.check().is_ok());
    }
}
