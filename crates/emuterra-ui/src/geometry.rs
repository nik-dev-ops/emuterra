//! The **window's own last state** — the size and the place it was left at.
//!
//! ## What the file is
//!
//! `<data>/window.toml` holds one [`WindowGeometry`]: the inner size, the
//! optional position of the top-left corner and whether the window was
//! maximised. It is read before the window is created and written when it
//! closes, so a program opened a second time comes back where the person left
//! it.
//!
//! ## Why this crate
//!
//! Because the fact is the **window's**, not the program's: it is not a setting
//! of the schema, the command line has no window to ask, and a schema key would
//! be a setting by another name. The window owns its file the way `layout.toml`
//! belongs to the app and `sftp_state.toml` to the browser — one file per
//! owner in the data directory.
//!
//! ## The rules
//!
//! * **A missing file is no geometry**, not an error: a program that has never
//!   been run has no file, and the window opens at the OS's default size. A
//!   file that is there and **cannot be read** is reported as an error and not
//!   answered as "no file": the window logs the error and opens at the default,
//!   and the file is replaced only if the window **can** write it.
//! * **A size of zero is no geometry**: a window closed while minimised stores
//!   zeroes, and a zero-sized window is not restored.
//! * **The position is optional; the size is not**: a Wayland client may not
//!   ask where its window is, so the geometry stores **no** position there —
//!   and the size is still remembered. The placement then clamps the size to
//!   the primary display and leaves the place to the OS, which is the answer
//!   the platform can honour.
//! * **A file that does not parse is set aside**, never deleted and never
//!   silently ignored: it is renamed `window.toml.bad-<timestamp>` and the
//!   error names the new name, so the bytes are still there and the person can
//!   look at them. A broken geometry file must not stop the window from
//!   opening.
//! * **A write is atomic and `0600`**, through `emuterra-fsutil`'s own writer —
//!   the same writer `settings.toml` and `bookmarks.toml` use, because a
//!   temporary file and a permission are a **contract about how a file is
//!   written**, not a decision each writer makes.
//!
//! The rule that keeps a window findable is [`placement`], and it is **pure**:
//! it takes the displays as an argument, so it is tested against a display that
//! is not on this machine.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use emuterra_fsutil::write_atomic_detailed;

use crate::clock;

/// What the window's own last state is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowGeometry {
    /// The window's inner width, in pixels.
    pub width: u32,
    /// The window's inner height, in pixels.
    pub height: u32,
    /// Where the window's top-left corner was, **when the platform can say**.
    /// `None` on Wayland, where a client may not ask.
    pub position: Option<Position>,
    /// Whether the window was maximised.
    pub maximised: bool,
}

/// A place on the virtual desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    /// The window's left edge, in pixels.
    pub x: i32,
    /// The window's top edge, in pixels.
    pub y: i32,
}

/// One display, as the placement rule needs it: where it is and how big it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Display {
    /// The display's left edge, in the virtual desktop's coordinates.
    pub x: i32,
    /// The display's top edge.
    pub y: i32,
    /// The display's width.
    pub width: u32,
    /// The display's height.
    pub height: u32,
    /// Whether this is the **primary** display — the one the window falls back
    /// to.
    pub primary: bool,
}

/// Where the window opens: the size and, when known, the position to ask the
/// platform for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    /// The window's inner width, in pixels.
    pub width: u32,
    /// The window's inner height, in pixels.
    pub height: u32,
    /// The window's left edge in the virtual desktop's coordinates — or `None`
    /// when the stored geometry had no position and the OS is left to place the
    /// window.
    pub position: Option<Position>,
}

/// The window's size and place, from the stored geometry and the displays that
/// exist now — or `None` when the stored geometry says nothing.
///
/// This is the **whole** rule that keeps a window findable:
///
/// * **no geometry** — no file, or a stored size of zero (a window closed while
///   minimised) — gives `None`: the window opens with the **OS's default
///   size**, and the OS centres it;
/// * **a stored position**:
///   * **the size is clamped** to the display the window lands on, and is never
///     zero;
///   * **the position is kept** when the window's top-left corner is **inside**
///     a display;
///   * **the position is moved** to the primary display's origin when the
///     corner is **nowhere** — the display the window was on was unplugged;
/// * **no stored position** (a platform that cannot report one, such as
///   Wayland): **the size is clamped to the primary display** — the one the
///   window is most likely to open on — and the **position is left to the
///   OS**, because there is no place to restore and the platform will place the
///   window itself. That is "placement answers *size only*";
/// * the **primary display** is the one that answers when several could.
///
/// The rule is **corner-based**, and this is its contract: only the top-left
/// corner has to be inside a display, so a corner one pixel inside the right
/// edge of a 1280-wide display keeps its `x` and the window then extends past
/// that edge, clamped to the display's size. That is deliberate — a window
/// whose title bar can be grabbed is findable, and moving it would be the rule
/// guessing that the person wanted the whole window on screen. Nothing here
/// promises the window is fully visible.
///
/// The displays are an argument and not a question asked of the platform: a
/// rule that needs a real screen to test is a rule that is never tested.
pub fn placement(geometry: &WindowGeometry, displays: &[Display]) -> Option<Placement> {
    if geometry.width == 0 || geometry.height == 0 {
        return None;
    }
    // The display the corner is on; when it is on none, the primary one. A list
    // with no primary still answers with its first display rather than with
    // nowhere: a window that was on a display must open on one.
    let primary = displays
        .iter()
        .find(|display| display.primary)
        .or_else(|| displays.first())?;
    let (display, position) = match geometry.position {
        Some(position) => match displays
            .iter()
            .find(|display| contains(display, position.x, position.y))
        {
            Some(display) => (*display, Some(position)),
            // Nowhere: the display it was on is gone, so the primary display
            // takes the window — at its origin, which is a place the person
            // can find.
            None => (
                *primary,
                Some(Position {
                    x: primary.x,
                    y: primary.y,
                }),
            ),
        },
        // The platform cannot say where the window is: keep the size on the
        // primary display and let the OS choose the place.
        None => (*primary, None),
    };
    Some(Placement {
        width: geometry.width.min(display.width).max(1),
        height: geometry.height.min(display.height).max(1),
        position,
    })
}

/// Whether `(x, y)` is inside `display` — the display's left and top edges
/// included, its right and bottom edges excluded, as a window rectangle is.
fn contains(display: &Display, x: i32, y: i32) -> bool {
    let right = i64::from(display.x) + i64::from(display.width);
    let bottom = i64::from(display.y) + i64::from(display.height);
    i64::from(x) >= i64::from(display.x)
        && i64::from(x) < right
        && i64::from(y) >= i64::from(display.y)
        && i64::from(y) < bottom
}

/// What went wrong with the window geometry file.
#[derive(Debug)]
pub enum GeometryError {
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
    /// The `path` is the **new** name of the file: the bytes are in it, and the
    /// error names it so a person can find them.
    Parse {
        /// Where the file is now (the set-aside name).
        path: PathBuf,
        /// What the parser said.
        detail: String,
    },
    /// The geometry could not be turned into the file's text, so nothing was
    /// written. A failure of the **write** itself is [`GeometryError::Io`].
    Serialize {
        /// The file it was to be written to.
        path: PathBuf,
        /// What the serialiser said.
        detail: String,
    },
}

impl fmt::Display for GeometryError {
    // Prints the failing operation and path, or the parse or serialize detail.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GeometryError::Io { op, path, source } => {
                write!(f, "{op} {}: {source}", path.display())
            }
            GeometryError::Parse { path, detail } => {
                write!(
                    f,
                    "the window geometry file {} does not parse: {detail}",
                    path.display()
                )
            }
            GeometryError::Serialize { path, detail } => {
                write!(
                    f,
                    "the window geometry file {} cannot be serialised: {detail}",
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for GeometryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            GeometryError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Reads the window geometry file.
///
/// * a **missing** file is `Ok(None)` — there is no geometry, and that is not a
///   fault;
/// * a file that is there and **cannot be looked at** is an **error**, not
///   "no file": reporting a permission failure as the first run would discard
///   the stored geometry at the next write;
/// * a file that **does not parse** is **set aside**
///   (`window.toml.bad-<timestamp>`) and the error names the new name — the
///   bytes are still there;
/// * a file that **parses** is returned whole, maximised flag included.
// Reads the saved window geometry; a missing file is the first run, not an error.
pub fn read(path: &Path) -> Result<Option<WindowGeometry>, GeometryError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        // **Not found** is the first run, and it is not a fault. Any **other**
        // error is a file that is there and cannot be looked at — a permission
        // failure on the directory, say — and reporting that as "no file" would
        // silently drop the stored geometry at the next write.
        Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(GeometryError::Io {
                op: "cannot read the window geometry file",
                path: path.to_path_buf(),
                source,
            })
        }
    };
    match toml::from_str(&text) {
        Ok(geometry) => Ok(Some(geometry)),
        Err(error) => {
            // The file is set aside **before** the error is made, so the error
            // can name where the bytes went. A rename that fails is the more
            // important fact and is reported instead.
            let set_aside = set_aside(path)?;
            Err(GeometryError::Parse {
                path: set_aside,
                detail: error.to_string(),
            })
        }
    }
}

/// Writes the window geometry file — **atomically** and **`0600`**.
///
/// The write goes through `emuterra-fsutil`'s own writer: a temporary file in
/// the same directory, `fsync`, a rename over the old one and a `fsync` of the
/// directory. An interruption at any moment leaves the **old** geometry
/// intact, so a window that is killed during the write comes back where it was
/// before the write rather than at a half-written one.
///
/// The parent directory is created if it is not there — the data directory of a
/// program that has never been run does not exist, and the first geometry write
/// is the first thing that needs it.
// Writes the geometry as pretty TOML, creating the parent directory if needed.
pub fn write(path: &Path, geometry: &WindowGeometry) -> Result<(), GeometryError> {
    let text = toml::to_string_pretty(geometry).map_err(|error| GeometryError::Serialize {
        path: path.to_path_buf(),
        detail: error.to_string(),
    })?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            std::fs::create_dir_all(parent).map_err(|source| GeometryError::Io {
                op: "cannot create the directory of the window geometry file",
                path: parent.to_path_buf(),
                source,
            })?;
        }
    }
    write_atomic_detailed(path, text.as_bytes()).map_err(|source| GeometryError::Io {
        op: "cannot write the window geometry file",
        path: path.to_path_buf(),
        source: source.into(),
    })
}

/// Renames a window geometry file that cannot be used, and returns its **new**
/// name.
///
/// The name is `window.toml.bad-<YYYYMMDD-HHMMSS>` — the file's own name and
/// the moment, so a person who finds several of them can tell which was which.
/// The file is **renamed**, never deleted: a program that destroys a file it
/// cannot read is a program that loses work.
///
/// A name that is already taken gets a counter (`…bad-20261021-101112-1`), so
/// two broken files in the same second do not collide.
// Renames a broken geometry file to a timestamped name and returns the new path.
pub fn set_aside(path: &Path) -> Result<PathBuf, GeometryError> {
    let stamp = stamp_now();
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "window.toml".to_string());
    let mut candidate = parent.join(format!("{name}.bad-{stamp}"));
    let mut counter = 1;
    while candidate.exists() {
        candidate = parent.join(format!("{name}.bad-{stamp}-{counter}"));
        counter += 1;
    }
    std::fs::rename(path, &candidate).map_err(|source| GeometryError::Io {
        op: "cannot set the broken window geometry file aside",
        path: path.to_path_buf(),
        source,
    })?;
    Ok(candidate)
}

/// The moment, as `YYYYMMDD-HHMMSS` in **UTC**.
///
/// The calendar is this crate's own [`clock::civil_from_days`], reached through
/// [`clock::from_unix_with`]; what this file owns is the **shape** of the name,
/// because that is the name a person finds in the data directory.
fn stamp_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format_stamp(secs)
}

/// The moment, as `YYYYMMDD-HHMMSS` in UTC, from a count of seconds.
fn format_stamp(secs: u64) -> String {
    let moment = clock::from_unix_with(
        secs as i64,
        clock::ZoneOffset {
            seconds: 0,
            known: true,
        },
    );
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        moment.year, moment.month, moment.day, moment.hour, moment.minute, moment.seconds
    )
}

/// Decides **when the window's geometry is written while the window runs**.
///
/// The file used to be written only by a clean close, so a window that was killed, crashed or
/// ended by the session manager came back at the default size — while the layout file, which
/// is debounced, survived. The watch is fed the geometry once per frame; it answers `true`
/// once the geometry has been **still for [`GeometryWatch::QUIET`]** and differs from what was
/// last written, so a drag of the window's edge is one write and not hundreds.
#[derive(Debug, Default)]
pub struct GeometryWatch {
    seen: Option<WindowGeometry>,
    since: Option<std::time::Instant>,
    written: Option<WindowGeometry>,
}

impl GeometryWatch {
    /// How long the geometry must stand still before it is written.
    pub const QUIET: std::time::Duration = std::time::Duration::from_millis(800);

    /// Tells the watch the geometry `now`; `true` when it should be written (and is then
    /// recorded as written — a failed write is retried only by the next change).
    pub fn observe(&mut self, now: std::time::Instant, geometry: WindowGeometry) -> bool {
        if self.seen != Some(geometry) {
            self.seen = Some(geometry);
            self.since = Some(now);
            return false;
        }
        let quiet = self
            .since
            .is_some_and(|since| now.duration_since(since) >= Self::QUIET);
        if quiet && self.written != Some(geometry) {
            self.written = Some(geometry);
            return true;
        }
        false
    }

    /// The geometry the file is known to hold (the one read at the start), so an unchanged
    /// window never rewrites it.
    pub fn assume_written(&mut self, geometry: WindowGeometry) {
        self.written = Some(geometry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stamp_is_a_sortable_name() {
        // The calendar belongs to `clock` and is tested there. What is asserted
        // here is the name this file makes: fixed width, date then time, so the
        // set-aside files of two moments sort in the order they happened.
        assert_eq!(format_stamp(0), "19700101-000000");
        // One **non-epoch** sample, with every field distinct: a swap of the
        // month and the day, or of the hour and the minute, in the format
        // arguments would produce a different name here and would not be caught
        // by the epoch case, whose fields are all zero but the year.
        assert_eq!(format_stamp(1_793_108_707), "20261027-134507");
        assert_eq!(format_stamp(1_792_586_096).len(), 15);
    }
}

#[cfg(test)]
mod watch_tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn g(width: u32) -> WindowGeometry {
        WindowGeometry {
            width,
            height: 600,
            position: None,
            maximised: false,
        }
    }

    #[test]
    fn a_geometry_is_written_once_it_has_been_still_and_only_once() {
        let t0 = Instant::now();
        let mut w = GeometryWatch::default();
        assert!(!w.observe(t0, g(800)), "the first sight is not yet still");
        assert!(!w.observe(t0 + Duration::from_millis(100), g(800)));
        assert!(
            w.observe(t0 + GeometryWatch::QUIET, g(800)),
            "still long enough"
        );
        assert!(
            !w.observe(t0 + GeometryWatch::QUIET * 2, g(800)),
            "written already"
        );
    }

    #[test]
    fn a_drag_is_one_write_after_it_stops() {
        let t0 = Instant::now();
        let mut w = GeometryWatch::default();
        let mut writes = 0;
        for i in 0..50u32 {
            let now = t0 + Duration::from_millis(u64::from(i) * 10);
            writes += usize::from(w.observe(now, g(800 + i)));
        }
        assert_eq!(writes, 0, "writing while the edge moves");
        let end = t0 + Duration::from_millis(500) + GeometryWatch::QUIET;
        assert!(w.observe(end, g(849)));
    }

    #[test]
    fn the_geometry_read_at_the_start_is_not_rewritten() {
        let t0 = Instant::now();
        let mut w = GeometryWatch::default();
        w.assume_written(g(1000));
        assert!(!w.observe(t0, g(1000)));
        assert!(!w.observe(t0 + GeometryWatch::QUIET * 3, g(1000)));
    }
}
