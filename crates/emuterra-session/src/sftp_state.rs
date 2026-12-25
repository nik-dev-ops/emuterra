//! The **SFTP state file** — what the browser remembers between the panes of
//! one session.
//!
//! ## What is remembered, and what is not
//!
//! *"Per bookmark alias: the last remote folder; per pane kind: the column
//! widths and the sort."*
//!
//! So there are **two** tables and they answer **two** different questions:
//!
//! * [`SftpState::folders`] — *where* a person was, **per alias**. The key is
//!   the **alias**, because the alias is the session's identity: the same host
//!   reached through two bookmarks is two sessions, and a `cd` in one of them
//!   is not a `cd` in the other.
//! * [`SftpState::panes`] — *how* the pane is drawn, **per pane kind**. The key
//!   is the kind (`remote`, `local`), because the widths of the remote pane and
//!   the widths of the local pane are two different arrangements and a person
//!   who widened the name column of one of them did not widen the other.
//!
//! ## Why a file of its own and not `bookmarks.toml`
//!
//! *"Not `bookmarks.toml`: a `cd` is not an edit of a bookmark, and a file
//! written on every `cd` must not be the one the person's bookmarks live in."*
//! The bookmarks file is **the person's** record of their sessions; this file
//! is the program's record of where it last looked.
//!
//! ## The rules
//!
//! * A **missing** file is no state — not an error. A program that has never
//!   opened a browser has no file, and that is not a fault.
//! * A file that **does not parse** is **set aside**, never deleted: the bytes
//!   may be the only copy of a folder somebody looked at, and the error names
//!   the new name.
//! * A file of **another schema** is refused **with its number** and left
//!   where it is — a newer program may read it.
//! * The write is **atomic** and **`0600`**, through `emuterra-fsutil`'s own
//!   writer: the same writer `settings.toml`, `bookmarks.toml` and
//!   `layout.toml` use, because a temporary file and a permission are a
//!   **contract about how a file is written** and not a decision each writer
//!   makes.
//! * **No secret can be in it.** The file holds folder paths and column
//!   widths; a path may name a host's directory and nothing else, and the type
//!   has no field a password could go into.

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use emuterra_fsutil::write_atomic_detailed;

/// The name of the state file — `<data>/sftp_state.toml`.
pub const FILE_NAME: &str = "sftp_state.toml";

/// The schema this build reads and writes.
pub const SCHEMA: u32 = 1;

/// The **pane kinds** the file remembers an arrangement for.
///
/// Four today — the remote pane of the SFTP side tab, the local pane of the
/// *Files* tab, the sidebar and the Files page's queue table — and they are
/// named here rather than being free strings at the call sites, because a
/// free string is a spelling that two callers may disagree about.
pub const PANE_KINDS: [&str; 4] = ["remote", "local", "sidebar", "queue"];

/// One pane's own arrangement: the column widths and the sort.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaneState {
    /// The width of each column, in cells, by column name (`name`, `size`,
    /// `date`, `owner`).
    ///
    /// A `BTreeMap` and not a fixed struct, because the columns are the
    /// **schema's** and a column added tomorrow must be able to be remembered
    /// without this type changing.
    #[serde(default)]
    pub widths: BTreeMap<String, u32>,
    /// The column the listing is sorted by — `name`, `size`, `date` or `type`.
    ///
    /// `None` means "the pane has not been sorted by anybody", which is
    /// **not** the same as "sorted by the name": the pane model's own rule is
    /// that the first click on the column the pane starts with does not
    /// reverse it, and a state that said "name" could not tell the two apart.
    #[serde(default)]
    pub sort: Option<String>,
    /// Whether the listing is in descending order.
    #[serde(default)]
    pub descending: bool,
    /// The columns the person chose for this placement, in order (`name`,
    /// `size`, `modified`, `permissions`, `owner`, `type`).
    ///
    /// `None` means "the placement's setting decides" (`sftp.columns_sidebar`, `sftp.columns_page`); a header's *Reset columns* puts it back to `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<Vec<String>>,
}

/// The whole file: the schema and the two tables.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SftpState {
    /// The schema of the file — [`SCHEMA`] for this build.
    #[serde(default = "default_schema")]
    pub schema: u32,
    /// The last remote folder of each **alias**.
    #[serde(default)]
    pub folders: BTreeMap<String, String>,
    /// The arrangement of each **pane kind**.
    #[serde(default)]
    pub panes: BTreeMap<String, PaneState>,
    /// The folders the path box visited on each **alias**, newest first.
    ///
    /// Remembered per host (Files second pass, part 1), and bounded by
    /// `sftp.path_history`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub history: BTreeMap<String, Vec<String>>,
    /// Where the Files page's splitter stands: the local pane's share of the
    /// width, in thousandths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_split: Option<u32>,
    /// How many rows of the queue table the person dragged it to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_queue_lines: Option<u32>,
    /// How many transfer rows the sidebar's transfer panel was dragged to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar_queue_rows: Option<u32>,
    /// The hosts whose browser runs through `sudo`, by **alias**. A host that
    /// is not here follows `sftp.use_sudo`. Only the switch is kept: never the
    /// password.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sudo: BTreeMap<String, bool>,
}

fn default_schema() -> u32 {
    SCHEMA
}

impl Default for SftpState {
    fn default() -> Self {
        SftpState {
            schema: SCHEMA,
            folders: BTreeMap::new(),
            panes: BTreeMap::new(),
            history: BTreeMap::new(),
            page_split: None,
            page_queue_lines: None,
            sidebar_queue_rows: None,
            sudo: BTreeMap::new(),
        }
    }
}

impl SftpState {
    /// A state of this build's schema, with nothing in it.
    pub fn new() -> SftpState {
        SftpState::default()
    }

    /// The last remote folder of an alias, when there is one.
    pub fn folder(&self, alias: &str) -> Option<&str> {
        self.folders.get(alias).map(String::as_str)
    }

    /// Remember the last remote folder of an alias.
    ///
    /// An **empty** path is refused and the old one kept: a `cd` to the root
    /// is `"/"`, and an empty path is not a directory anybody was in.
    pub fn set_folder(&mut self, alias: &str, path: &str) {
        let path = path.trim();
        if path.is_empty() {
            return;
        }
        self.folders.insert(alias.to_string(), path.to_string());
    }

    /// Whether the browser of `alias` runs through `sudo`: the host's own
    /// switch when it has one, else `default` (`sftp.use_sudo`).
    pub fn use_sudo(&self, alias: &str, default: bool) -> bool {
        self.sudo.get(alias).copied().unwrap_or(default)
    }

    /// Sets the host's switch.
    pub fn set_use_sudo(&mut self, alias: &str, on: bool) {
        self.sudo.insert(alias.to_string(), on);
    }

    /// The folders visited on an alias, newest first.
    pub fn history(&self, alias: &str) -> &[String] {
        self.history.get(alias).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Remembers that `path` was visited on `alias`, keeping at most `limit`
    /// folders.
    ///
    /// The newest is first and a folder is listed once (visiting it again moves
    /// it to the front). An empty path is not a folder. A `limit` of 0 turns the
    /// memory off and forgets what was kept.
    pub fn push_history(&mut self, alias: &str, path: &str, limit: usize) {
        if limit == 0 {
            self.history.remove(alias);
            return;
        }
        let path = path.trim();
        if path.is_empty() {
            return;
        }
        let list = self.history.entry(alias.to_string()).or_default();
        list.retain(|kept| kept != path);
        list.insert(0, path.to_string());
        list.truncate(limit);
    }

    /// Forget the folder of an alias — the pane goes back to its start.
    pub fn forget_folder(&mut self, alias: &str) {
        self.folders.remove(alias);
    }

    /// The arrangement of a pane kind, when there is one.
    pub fn pane(&self, kind: &str) -> Option<&PaneState> {
        self.panes.get(kind)
    }

    /// The arrangement of a pane kind, for writing to it.
    pub fn pane_mut(&mut self, kind: &str) -> &mut PaneState {
        self.panes.entry(kind.to_string()).or_default()
    }

    /// Whether the file holds anything at all.
    ///
    /// A write of an **empty** state is a write that says nothing, and the
    /// caller uses this to leave the file alone rather than to write a file
    /// with two empty tables in it.
    pub fn is_empty(&self) -> bool {
        self.folders.is_empty()
            && self.panes.is_empty()
            && self.history.is_empty()
            && self.sudo.is_empty()
            && self.page_split.is_none()
            && self.page_queue_lines.is_none()
            && self.sidebar_queue_rows.is_none()
    }
}

/// What went wrong with the state file.
#[derive(Debug)]
pub enum SftpStateError {
    /// The file could not be read or written.
    Io {
        /// What was being done.
        op: &'static str,
        /// The file it was being done to.
        path: PathBuf,
        /// What the system answered.
        source: io::Error,
    },
    /// The file does not parse — and it has been **set aside**.
    Parse {
        /// Where the file is now (the set-aside name).
        path: PathBuf,
        /// What the parser said.
        detail: String,
    },
    /// The file is of another schema — and it is **not** guessed at.
    Schema {
        /// The file.
        path: PathBuf,
        /// The schema it carries.
        found: u32,
    },
}

impl fmt::Display for SftpStateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SftpStateError::Io { op, path, source } => {
                write!(f, "{op} {}: {source}", path.display())
            }
            SftpStateError::Parse { path, detail } => write!(
                f,
                "the SFTP state file {} does not parse: {detail}",
                path.display()
            ),
            SftpStateError::Schema { path, found } => write!(
                f,
                "the SFTP state file {} has schema {found}, and this build reads schema {SCHEMA}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for SftpStateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SftpStateError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Reads the state file.
///
/// * a **missing** file is `Ok(None)` — there is no state, and that is not a
///   fault;
/// * a file that **does not parse** is **set aside**
///   (`sftp_state.toml.bad-<timestamp>`) and the error names the new name;
/// * a file of **another schema** is refused with its number and **left where
///   it is**.
pub fn load(path: &Path) -> Result<Option<SftpState>, SftpStateError> {
    if !path.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(path).map_err(|source| SftpStateError::Io {
        op: "cannot read the SFTP state file",
        path: path.to_path_buf(),
        source,
    })?;
    // The schema is read **before** the file is parsed, for the reason the
    // layout file gives: a file written by a newer build is of a shape this
    // build does not know, and a parse failure is a file that is set aside —
    // so a merely *newer* file must not be thrown away.
    match schema_of(&text) {
        Some(found) if found != SCHEMA => {
            return Err(SftpStateError::Schema {
                path: path.to_path_buf(),
                found,
            });
        }
        Some(_) => {}
        None => {
            let set_aside = set_aside(path)?;
            return Err(SftpStateError::Parse {
                path: set_aside,
                detail: "the file has no `schema` line".to_string(),
            });
        }
    }
    let mut state: SftpState = match toml::from_str(&text) {
        Ok(state) => state,
        Err(error) => {
            let set_aside = set_aside(path)?;
            return Err(SftpStateError::Parse {
                path: set_aside,
                detail: error.to_string(),
            });
        }
    };
    if state.schema != SCHEMA {
        return Err(SftpStateError::Schema {
            path: path.to_path_buf(),
            found: state.schema,
        });
    }
    state.schema = SCHEMA;
    Ok(Some(state))
}

/// Writes the state file — **atomically** and **`0600`**.
pub fn save(path: &Path, state: &SftpState) -> Result<(), SftpStateError> {
    let text = toml::to_string_pretty(state).map_err(|error| SftpStateError::Io {
        op: "cannot write the SFTP state file",
        path: path.to_path_buf(),
        source: io::Error::other(error.to_string()),
    })?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            std::fs::create_dir_all(parent).map_err(|source| SftpStateError::Io {
                op: "cannot create the directory of the SFTP state file",
                path: parent.to_path_buf(),
                source,
            })?;
        }
    }
    write_atomic_detailed(path, text.as_bytes()).map_err(|source| SftpStateError::Io {
        op: "cannot write the SFTP state file",
        path: path.to_path_buf(),
        source: source.into(),
    })
}

/// Renames a state file that cannot be used, and returns its **new** name.
///
/// The file is **renamed**, never deleted: the bytes may be the only copy of
/// a folder somebody looked at, and a program that destroys a file it cannot
/// read is a program that loses work.
pub fn set_aside(path: &Path) -> Result<PathBuf, SftpStateError> {
    let stamp = stamp_now();
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| FILE_NAME.to_string());
    let mut candidate = parent.join(format!("{name}.bad-{stamp}"));
    let mut counter = 1;
    while candidate.exists() {
        candidate = parent.join(format!("{name}.bad-{stamp}-{counter}"));
        counter += 1;
    }
    std::fs::rename(path, &candidate).map_err(|source| SftpStateError::Io {
        op: "cannot set the broken SFTP state file aside",
        path: path.to_path_buf(),
        source,
    })?;
    Ok(candidate)
}

/// The schema the file's **header** carries, read without parsing the file.
fn schema_of(text: &str) -> Option<u32> {
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            break;
        }
        let Some(rest) = line.strip_prefix("schema") else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(value) = rest.strip_prefix('=') else {
            continue;
        };
        return value.trim().parse::<u32>().ok();
    }
    None
}

/// The moment, as `YYYYMMDD-HHMMSS` in **UTC**.
///
/// **`pub(crate)`** and not private: the **tunnels file**
/// ([`crate::tunnels_file`]) sets a file it cannot read aside with the **same**
/// stamp, and a second implementation of the calendar would be two answers to
/// "what is this file's name" — the two files would be set aside under
/// different spellings.
pub(crate) fn stamp_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format_stamp(secs)
}

/// The moment, as `YYYYMMDD-HHMMSS` in UTC, from a count of seconds.
fn format_stamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// The calendar date of a count of days since 1970-01-01.
///
/// Howard Hinnant's algorithm (`civil_from_days`), which is exact for every
/// day and needs no table.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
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
    fn the_stamp_is_the_civil_date_of_the_day() {
        assert_eq!(format_stamp(1_582_934_400), "20200229-000000");
        assert_eq!(format_stamp(0), "19700101-000000");
    }

    #[test]
    fn a_folder_is_remembered_per_alias() {
        let mut state = SftpState::new();
        state.set_folder("web-1", "/srv/log");
        state.set_folder("db-1", "/var/lib");
        assert_eq!(state.folder("web-1"), Some("/srv/log"));
        assert_eq!(state.folder("db-1"), Some("/var/lib"));
        assert_eq!(state.folder("app-2"), None);
    }

    #[test]
    fn an_empty_path_is_refused_and_the_old_one_kept() {
        let mut state = SftpState::new();
        state.set_folder("web-1", "/srv/log");
        state.set_folder("web-1", "   ");
        assert_eq!(state.folder("web-1"), Some("/srv/log"));
    }

    #[test]
    fn the_history_is_newest_first_without_repeats_and_bounded() {
        let mut state = SftpState::new();
        for path in ["/a", "/b", "/c", "/a", "/d"] {
            state.push_history("web-1", path, 3);
        }
        assert_eq!(state.history("web-1"), ["/d", "/a", "/c"]);
        assert!(state.history("db-1").is_empty());
    }

    #[test]
    fn the_history_is_per_alias_and_a_limit_of_zero_forgets_it() {
        let mut state = SftpState::new();
        state.push_history("web-1", "/srv", 10);
        state.push_history("db-1", "/var", 10);
        assert_eq!(state.history("web-1"), ["/srv"]);
        state.push_history("web-1", "  ", 10);
        assert_eq!(
            state.history("web-1"),
            ["/srv"],
            "an empty path is no folder"
        );
        state.push_history("web-1", "/srv/log", 0);
        assert!(state.history("web-1").is_empty());
        assert_eq!(state.history("db-1"), ["/var"]);
    }

    #[test]
    fn the_history_and_the_columns_survive_a_round_trip() {
        let mut state = SftpState::new();
        state.push_history("web-1", "/srv", 10);
        state.pane_mut("sidebar").columns = Some(vec!["name".into(), "size".into()]);
        let text = toml::to_string_pretty(&state).unwrap();
        let back: SftpState = toml::from_str(&text).unwrap();
        assert_eq!(back, state);
        assert!(!SftpState::new().history.contains_key("web-1"));
        assert!(!state.is_empty());
    }
}
