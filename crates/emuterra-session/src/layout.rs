//! The **layout file** — where a pane came from, and never a secret.
//!
//! ## What the file is
//!
//! `<data>/layout.toml` holds the shape of the windows: which tabs there are,
//! which pane is where, and **where each pane came from** — a local program or
//! a host. It is written after every structural change and read back at the
//! start, so a window that was killed comes back with its tabs and its split.
//!
//! ## What the file never holds
//!
//! **No secret, and no way to hold one.** [`PaneOrigin`] has exactly two
//! variants — a local program and a host (its alias and the overrides of the
//! connect) — and **no field of either can carry a password, a passphrase, a
//! host key, a working directory or a scrollback**. This is a property of the
//! type, not a rule the writer has to remember: a writer that had a secret to
//! write would have to add a field first, and the test that greps the bytes
//! for `password` would go red on the day that happened.
//!
//! The password of a host comes from the **store** (the keyring or the vault)
//! when the pane is opened, and a restored pane is **not** opened by itself —
//! so the file never needs to carry what the store already has.
//!
//! ## Why this crate
//!
//! The session crate has **no window type**: it cannot draw a pane and it
//! cannot hold a session. What it can hold is the **model** of the layout, and
//! the model is what the file is. The window converts [`LayoutAxis`] into its
//! own `SplitAxis` and builds the tree from [`NodeLayout`] — the conversion is
//! one function on each side, and the file itself is written by one crate, so
//! the window and the command line cannot disagree about what the file means.
//!
//! ## The rules
//!
//! * **A missing file is no layout**, not an error: a program that has never
//!   been run has no file, and that is not a fault.
//! * **A file that does not parse is set aside**, never deleted and never
//!   silently ignored: it is renamed `layout.toml.bad-<timestamp>` and the
//!   error names the new name, so the bytes are still there and the person
//!   can look at them.
//! * **A file of another schema is refused with its number**: a file written by
//!   a newer program is not guessed at.
//! * **A write is atomic and `0600`**, through `emuterra-fsutil`'s own writer —
//!   the same writer `settings.toml` and `bookmarks.toml` use, because a
//!   temporary file and a permission are a **contract about how a file is
//!   written**, not a decision each writer makes.
//! * **A ratio outside `0.0..=1.0` is clamped, and the clamp is noted**: a
//!   ratio of `1.5` is a file that was edited by hand, and the window must
//!   still open — with a note saying what was changed.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use emuterra_fsutil::write_atomic_detailed;

/// The name of the layout file — `<data>/layout.toml`.
pub const FILE_NAME: &str = "layout.toml";

/// The schema this build reads and writes.
///
/// A **protocol constant of the file**, not a setting: There is no predecessor
/// of schema 1, so there is no migration yet; a file of another number is
/// **refused with its number** rather than guessed at.
pub const SCHEMA: u32 = 1;

/// Which way a split is cut.
///
/// Its **own** enum and not the window's `SplitAxis`: this crate cannot depend
/// on the window, and a second copy of the window's enum would be two answers
/// to "which way is this cut". The window converts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LayoutAxis {
    /// Beside each other — the band is cut into **columns**.
    Vertical,
    /// One above the other — the band is cut into **rows**.
    Horizontal,
}

/// Where a pane came from — and **nothing else**.
///
/// The two variants are the two ways a pane can come into being: a **local
/// program** (the shell) and a **host** (an alias and the overrides of the
/// connect). There is no field for a password, a passphrase, a host key, a
/// working directory or a scrollback, and there cannot be one without adding a
/// field to this enum — which is what makes "the layout file holds no secret"
/// a property of the type rather than a promise.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PaneOrigin {
    /// A **local** pane: the program it runs, if it is not the platform's
    /// default shell.
    Local {
        /// The program — `None` means "the platform's default shell".
        program: Option<String>,
    },
    /// A **host** pane: the alias and the overrides.
    Host {
        /// The alias of the host in `~/.ssh/config` — never a password and
        /// never a key.
        name: String,
        /// The port, when it is not the protocol's default.
        port: Option<u16>,
        /// The user, when it is not the host's own.
        user: Option<String>,
    },
}

impl PaneOrigin {
    /// A host pane with **no** overrides.
    pub fn host(name: impl Into<String>) -> PaneOrigin {
        PaneOrigin::Host {
            name: name.into(),
            port: None,
            user: None,
        }
    }

    /// A local pane running `program`.
    pub fn local(program: impl Into<String>) -> PaneOrigin {
        PaneOrigin::Local {
            program: Some(program.into()),
        }
    }

    /// The alias of the host, when this is a host pane.
    pub fn host_name(&self) -> Option<&str> {
        match self {
            PaneOrigin::Host { name, .. } => Some(name.as_str()),
            PaneOrigin::Local { .. } => None,
        }
    }

    /// Whether this pane is a host pane.
    pub fn is_host(&self) -> bool {
        matches!(self, PaneOrigin::Host { .. })
    }
}

/// One node of the pane tree: a **leaf** (a pane) or a **split** (a cut).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeLayout {
    /// A pane: what it is called, and where it came from.
    Leaf {
        /// The title the tab shows.
        title: String,
        /// Where the pane came from.
        origin: PaneOrigin,
    },
    /// A cut: which way, how much of the band the first half takes, and the
    /// two halves.
    Split {
        /// Which way the band is cut.
        axis: LayoutAxis,
        /// The share of the band the first half takes — `0.0` to `1.0`.
        ratio: f64,
        /// The first half.
        a: Box<NodeLayout>,
        /// The second half.
        b: Box<NodeLayout>,
    },
}

impl NodeLayout {
    /// A leaf with a title and an origin.
    pub fn leaf(title: impl Into<String>, origin: PaneOrigin) -> NodeLayout {
        NodeLayout::Leaf {
            title: title.into(),
            origin,
        }
    }

    /// A cut.
    pub fn split(axis: LayoutAxis, ratio: f64, a: NodeLayout, b: NodeLayout) -> NodeLayout {
        NodeLayout::Split {
            axis,
            ratio,
            a: Box::new(a),
            b: Box::new(b),
        }
    }

    /// The **leaves** of this subtree, in reading order (the first half
    /// before the second).
    pub fn leaves(&self) -> Vec<&NodeLayout> {
        let mut out = Vec::new();
        self.collect_leaves(&mut out);
        out
    }

    fn collect_leaves<'a>(&'a self, out: &mut Vec<&'a NodeLayout>) {
        match self {
            NodeLayout::Leaf { .. } => out.push(self),
            NodeLayout::Split { a, b, .. } => {
                a.collect_leaves(out);
                b.collect_leaves(out);
            }
        }
    }

    /// The tree with **every** ratio clamped into `0.0..=1.0`, and a note for
    /// each clamp.
    ///
    /// A ratio outside the range is a file that was edited by hand (or written
    /// by a build that meant something else by it). The window must still open
    /// — a pane that cannot be laid out is worse than a pane that is laid out
    /// slightly differently — so the ratio is clamped and the clamp is
    /// **reported**, because a silent clamp is a layout that changes under the
    /// person.
    pub fn clamped(&self, notes: &mut Vec<String>) -> NodeLayout {
        match self {
            NodeLayout::Leaf { .. } => self.clone(),
            NodeLayout::Split { axis, ratio, a, b } => {
                let ratio = if ratio.is_finite() {
                    if *ratio < 0.0 {
                        notes.push(format!("a split's ratio was {ratio} and was clamped to 0"));
                        0.0
                    } else if *ratio > 1.0 {
                        notes.push(format!("a split's ratio was {ratio} and was clamped to 1"));
                        1.0
                    } else {
                        *ratio
                    }
                } else {
                    notes.push(format!(
                        "a split's ratio was {ratio} and was clamped to 0.5"
                    ));
                    0.5
                };
                NodeLayout::Split {
                    axis: *axis,
                    ratio,
                    a: Box::new(a.clamped(notes)),
                    b: Box::new(b.clamped(notes)),
                }
            }
        }
    }
}

/// One tab: the tree of panes and which of them has the focus.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabLayout {
    /// The index of the focused **pane** (a leaf of the tree), not of the tab.
    pub focused: usize,
    /// The tree of panes.
    pub tree: NodeLayout,
    /// A title chosen for the tab, kept separately from the destination name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_title: Option<String>,
    /// A named accent from the tab strip's fixed, theme-safe palette.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// One window: its tabs, in the order they are shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowLayout {
    /// The tabs of this window.
    pub tabs: Vec<TabLayout>,
}

/// The whole file: the schema and the windows.
///
/// The `notes` are **not** in the file: they are what the loader had to change
/// to make the file usable, and they belong to the run that read it, not to
/// the layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutFile {
    /// The schema of the file — [`SCHEMA`] for this build.
    pub schema: u32,
    /// The windows, in the order they were open.
    pub windows: Vec<WindowLayout>,
    /// What the loader had to change to read the file (a clamped ratio).
    #[serde(skip)]
    pub notes: Vec<String>,
}

impl Default for LayoutFile {
    fn default() -> LayoutFile {
        LayoutFile {
            schema: SCHEMA,
            windows: Vec::new(),
            notes: Vec::new(),
        }
    }
}

impl LayoutFile {
    /// A file of this build's schema, with the given windows.
    pub fn new(windows: Vec<WindowLayout>) -> LayoutFile {
        LayoutFile {
            schema: SCHEMA,
            windows,
            notes: Vec::new(),
        }
    }
}

/// What went wrong with a layout file.
#[derive(Debug)]
pub enum LayoutError {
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
    ///
    /// The `path` is the **new** name of the file: the bytes are in it, and
    /// the error names it so the person can find them.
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
    /// The layout could not be written.
    Write {
        /// The file it was to be written to.
        path: PathBuf,
        /// What the writer said.
        detail: String,
    },
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LayoutError::Io { op, path, source } => {
                write!(f, "{op} {}: {source}", path.display())
            }
            LayoutError::Parse { path, detail } => {
                write!(
                    f,
                    "the layout file {} does not parse: {detail}",
                    path.display()
                )
            }
            LayoutError::Schema { path, found } => write!(
                f,
                "the layout file {} has schema {found}, and this build reads schema {SCHEMA}",
                path.display()
            ),
            LayoutError::Write { path, detail } => {
                write!(
                    f,
                    "the layout file {} cannot be written: {detail}",
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for LayoutError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            LayoutError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Reads the layout file.
///
/// * a **missing** file is `Ok(None)` — there is no layout, and that is not a
///   fault;
/// * a file that **does not parse** is **set aside** (`layout.toml.bad-<timestamp>`)
///   and the error names the new name — the bytes are still there;
/// * a file of **another schema** is refused with its number;
/// * a **ratio outside `0.0..=1.0`** is clamped and the clamp is a **note** on
///   the returned file.
pub fn load(path: &Path) -> Result<Option<LayoutFile>, LayoutError> {
    if !path.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(path).map_err(|source| LayoutError::Io {
        op: "cannot read the layout file",
        path: path.to_path_buf(),
        source,
    })?;
    // The **schema is read before the file is parsed**, and this is the whole
    // order of the two checks: a file written by a *newer* build is of a
    // shape this build does not know, so parsing it would fail — and a parse
    // failure is a file that is **set aside**. A file that is merely *newer*
    // must not be thrown away, so the number is read first and the file is
    // refused with it, whole.
    match schema_of(&text) {
        Some(found) if found != SCHEMA => {
            return Err(LayoutError::Schema {
                path: path.to_path_buf(),
                found,
            });
        }
        Some(_) => {}
        None => {
            // No `schema` line at all: not a file of ours, and the bytes are
            // kept beside the ones that are.
            let set_aside = set_aside(path)?;
            return Err(LayoutError::Parse {
                path: set_aside,
                detail: "the file has no `schema` line".to_string(),
            });
        }
    }
    let mut file: LayoutFile = match toml::from_str(&text) {
        Ok(file) => file,
        Err(e) => {
            // The file is set aside **before** the error is made, so the error
            // can name where the bytes went. A rename that fails is the more
            // important fact and is reported instead.
            let set_aside = set_aside(path)?;
            return Err(LayoutError::Parse {
                path: set_aside,
                detail: e.to_string(),
            });
        }
    };
    if file.schema != SCHEMA {
        return Err(LayoutError::Schema {
            path: path.to_path_buf(),
            found: file.schema,
        });
    }
    let mut notes = Vec::new();
    for window in file.windows.iter_mut() {
        for tab in window.tabs.iter_mut() {
            tab.tree = tab.tree.clamped(&mut notes);
        }
    }
    file.notes = notes;
    Ok(Some(file))
}

/// The file's own text — what [`save`] writes and what `--dump-layout` prints.
///
/// **The one place** the file's spelling is made: a writer and a printer that
/// spelled the file differently would produce two files with one meaning, and
/// the proof script would compare a file against a print of another.
pub fn to_toml(file: &LayoutFile) -> Result<String, LayoutError> {
    toml::to_string_pretty(file).map_err(|e| LayoutError::Write {
        path: PathBuf::new(),
        detail: e.to_string(),
    })
}

/// Writes the layout file — **atomically** and **`0600`**.
///
/// The write goes through `emuterra-fsutil`'s own writer: a temporary file in
/// the same directory, `fsync`, a rename over the old one and a `fsync` of the
/// directory.
///
/// The parent directory is created if it is not there — the data directory of
/// a program that has never been run does not exist, and the first layout
/// write is the first thing that needs it.
pub fn save(path: &Path, file: &LayoutFile) -> Result<(), LayoutError> {
    let text = to_toml(file)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            std::fs::create_dir_all(parent).map_err(|source| LayoutError::Io {
                op: "cannot create the directory of the layout file",
                path: parent.to_path_buf(),
                source,
            })?;
        }
    }
    write_atomic_detailed(path, text.as_bytes()).map_err(|source| LayoutError::Io {
        op: "cannot write the layout file",
        path: path.to_path_buf(),
        source: source.into(),
    })
}

/// Renames a layout file that cannot be used, and returns its **new** name.
///
/// The name is `layout.toml.bad-<YYYYMMDD-HHMMSS>` — the file's own name and
/// the moment, so a person who finds several of them can tell which was
/// which. The file is **renamed**, never deleted: the bytes may be the only
/// copy of a layout nobody wrote down anywhere else, and a program that
/// destroys a file it cannot read is a program that loses work.
///
/// A name that is already taken gets a counter (`…bad-20261021-101112-1`), so
/// two broken files in the same second do not collide.
pub fn set_aside(path: &Path) -> Result<PathBuf, LayoutError> {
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
    std::fs::rename(path, &candidate).map_err(|source| LayoutError::Io {
        op: "cannot set the broken layout file aside",
        path: path.to_path_buf(),
        source,
    })?;
    Ok(candidate)
}

/// The schema the file's **header** carries, read without parsing the file.
///
/// Only the lines **before the first table** are looked at: the header of the
/// file is `schema = N` and then the tables, and a key named `schema` inside a
/// table is a table's own business and not the file's.
///
/// The scan is **hand-written** and not a TOML parse on purpose: the whole
/// point is to learn the number of a file that this build may not be able to
/// parse at all, and a parse that fails is a file that gets thrown aside.
fn schema_of(text: &str) -> Option<u32> {
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            // The first table header ends the header of the file.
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
/// The calendar is **computed** and not tabulated: the same arithmetic the
/// transfer journal uses (`crates/emuterra-transfer/src/journal.rs`), written
/// out here because this crate cannot depend on that one, and because a table
/// of a thousand days is a table that rots.
pub(crate) fn stamp_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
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
        // 1970-01-01T00:00:00Z is the day zero.
        assert_eq!(format_stamp(0), "19700101-000000");
        assert_eq!(format_stamp(1_792_586_096), "20261021-123456");
    }

    #[test]
    fn a_ratio_outside_the_range_is_clamped_and_noted() {
        let tree = NodeLayout::split(
            LayoutAxis::Vertical,
            1.5,
            NodeLayout::leaf("a", PaneOrigin::local("bash")),
            NodeLayout::leaf("b", PaneOrigin::host("web-1")),
        );
        let mut notes = Vec::new();
        let clamped = tree.clamped(&mut notes);
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("1.5"), "the note: {}", notes[0]);
        match clamped {
            NodeLayout::Split { ratio, .. } => assert_eq!(ratio, 1.0),
            other => panic!("the tree changed shape: {other:?}"),
        }
    }
}
