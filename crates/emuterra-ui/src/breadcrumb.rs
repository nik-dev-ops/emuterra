//! The **breadcrumb** path control of the file browsers (Files redesign, part 4).
//!
//! The sidebar's browser and each pane of the Files page show their folder as
//! clickable **segments** (`srv › data › logs`) instead of one line of text:
//! a click on a segment goes there, a click on the blank space after the last
//! segment edits the path (as does `Ctrl+L`), and the path never carries the
//! host alias in its text, so what is copied is a path that can be pasted.
//!
//! This module is **data and geometry only**. The painter and the hit map read
//! [`layout`], so a segment drawn at one place is the segment pressed there.

use crate::chrome::{Band, Measurer};

/// The separator drawn between two segments.
pub const SEPARATOR: &str = "›";
/// The mark that stands for the segments that do not fit.
pub const OVERFLOW: &str = "…";

/// One clickable segment: what it says and where it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crumb {
    /// The segment's word.
    pub label: String,
    /// The folder the segment goes to.
    pub path: String,
}

/// The segments of `path`.
///
/// Understands `/unix/paths`, `~` and `~/home` paths, relative paths, and the
/// Windows shapes `C:\dir` and `C:/dir`. The first segment is the root (`/`,
/// `~` or the drive); every later one is a folder below it.
pub fn crumbs(path: &str) -> Vec<Crumb> {
    let path = path.trim();
    if path.is_empty() {
        return Vec::new();
    }
    let sep = if path.contains('\\') && !path.contains('/') {
        '\\'
    } else {
        '/'
    };
    let mut out = Vec::new();
    let mut rest = path;
    let mut so_far = String::new();
    // The root.
    if let Some(stripped) = rest.strip_prefix(sep) {
        so_far.push(sep);
        out.push(Crumb {
            label: sep.to_string(),
            path: so_far.clone(),
        });
        rest = stripped;
    } else if rest.len() >= 2 && rest.as_bytes()[1] == b':' {
        let drive: String = rest.chars().take(2).collect();
        so_far = format!("{drive}{sep}");
        out.push(Crumb {
            label: format!("{drive}{sep}"),
            path: so_far.clone(),
        });
        rest = rest[2..].trim_start_matches(['/', '\\']);
    }
    for part in rest.split(['/', '\\']).filter(|part| !part.is_empty()) {
        if !so_far.is_empty() && !so_far.ends_with(['/', '\\']) {
            so_far.push(sep);
        }
        so_far.push_str(part);
        out.push(Crumb {
            label: part.to_string(),
            path: so_far.clone(),
        });
    }
    out
}

/// The full path of `name` inside the folder `folder`, in the folder's own
/// separator style: what a tooltip shows and what *Copy path* copies.
pub fn join(folder: &str, name: &str) -> String {
    let folder = folder.trim_end_matches(['/', '\\']);
    if folder.is_empty() {
        return format!("/{name}");
    }
    let sep = if folder.contains('\\') && !folder.contains('/') {
        '\\'
    } else {
        '/'
    };
    format!("{folder}{sep}{name}")
}

/// Which segment of the laid out breadcrumb `x` is over: the index into the
/// crumbs, or the `…` button's target. `None` for the blank space or a gap.
pub fn crumb_at(laid: &CrumbLayout, x: f32) -> Option<usize> {
    if let Some((band, index)) = laid.overflow {
        if x >= band.x && x < band.x + band.w {
            return Some(index);
        }
    }
    laid.shown
        .iter()
        .find(|(_, band)| x >= band.x && x < band.x + band.w)
        .map(|(index, _)| *index)
}

/// Where the segments go in a band.
#[derive(Debug, Clone, PartialEq)]
pub struct CrumbLayout {
    /// The segments that fit, left to right: the index into the crumbs and the
    /// segment's own band.
    pub shown: Vec<(usize, Band)>,
    /// The separators' x positions, one before each shown segment but the first.
    pub separators: Vec<f32>,
    /// The `…` button standing for the segments cut at the front, and the index
    /// of the last cut segment (the folder the button goes to).
    pub overflow: Option<(Band, usize)>,
    /// The blank space after the last segment: a click here edits the path.
    pub blank: Band,
}

/// Lays `crumbs` out in `area`. The **last** segments are kept (they say where
/// you are); the front is replaced by the `…` button when the path is too long.
pub fn layout(m: &Measurer<'_>, area: Band, crumbs: &[Crumb], pad: f32) -> CrumbLayout {
    let sep_w = m.width(SEPARATOR) + pad;
    let widths: Vec<f32> = crumbs
        .iter()
        .map(|crumb| m.width(&crumb.label) + pad)
        .collect();
    let overflow_w = m.width(OVERFLOW) + pad;
    // The most trailing segments that fit; a blank is always kept for the click
    // that edits, unless nothing else fits.
    let blank_min = (pad * 2.0).min(area.w * 0.25);
    let room = (area.w - blank_min).max(0.0);
    let mut first = crumbs.len();
    let mut used = 0.0f32;
    while first > 0 {
        let extra = widths[first - 1] + if first < crumbs.len() { sep_w } else { 0.0 };
        let reserve = if first - 1 > 0 {
            overflow_w + sep_w
        } else {
            0.0
        };
        if used + extra + reserve > room && first < crumbs.len() {
            break;
        }
        used += extra;
        first -= 1;
        if used > room {
            break;
        }
    }
    let mut x = area.x;
    let mut overflow = None;
    if first > 0 {
        let band = Band::at(x, area.y, overflow_w, area.h);
        overflow = Some((band, first - 1));
        x += overflow_w;
    }
    let mut shown = Vec::new();
    let mut separators = Vec::new();
    for (index, width) in widths.iter().enumerate().skip(first) {
        if index > first || overflow.is_some() {
            separators.push(x);
            x += sep_w;
        }
        // The last shown segment may not run past the area.
        let w = width.min((area.x + area.w - x).max(0.0));
        shown.push((index, Band::at(x, area.y, w, area.h)));
        x += w;
    }
    let blank = Band::at(x, area.y, (area.x + area.w - x).max(0.0), area.h);
    CrumbLayout {
        shown,
        separators,
        overflow,
        blank,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(path: &str) -> Vec<String> {
        crumbs(path).into_iter().map(|c| c.label).collect()
    }

    #[test]
    fn a_unix_path_is_root_then_folders_each_with_its_own_target() {
        assert_eq!(labels("/srv/data/logs"), ["/", "srv", "data", "logs"]);
        let c = crumbs("/srv/data/logs");
        assert_eq!(c[0].path, "/");
        assert_eq!(c[1].path, "/srv");
        assert_eq!(c[3].path, "/srv/data/logs");
    }

    #[test]
    fn home_and_relative_paths_start_at_their_first_word() {
        assert_eq!(labels("~/projects"), ["~", "projects"]);
        assert_eq!(crumbs("~/projects")[1].path, "~/projects");
        assert_eq!(labels("incoming"), ["incoming"]);
        assert_eq!(labels("/"), ["/"]);
        assert!(crumbs("  ").is_empty());
    }

    #[test]
    fn a_windows_path_keeps_its_drive_and_separator() {
        assert_eq!(labels("C:\\Users\\demo"), ["C:\\", "Users", "demo"]);
        let c = crumbs("C:\\Users\\demo");
        assert_eq!(c[1].path, "C:\\Users");
        assert_eq!(c[2].path, "C:\\Users\\demo");
        assert_eq!(labels("C:/work/x"), ["C:/", "work", "x"]);
        assert_eq!(crumbs("C:/work/x")[2].path, "C:/work/x");
    }

    #[test]
    fn join_keeps_the_folders_separator() {
        assert_eq!(join("/srv", "a.txt"), "/srv/a.txt");
        assert_eq!(join("/", "a.txt"), "/a.txt");
        assert_eq!(join("C:\\Users", "a.txt"), "C:\\Users\\a.txt");
    }

    #[test]
    fn the_blank_after_the_last_segment_is_not_a_segment() {
        let laid = CrumbLayout {
            shown: vec![(0, Band::at(0.0, 0.0, 10.0, 10.0))],
            separators: vec![],
            overflow: Some((Band::at(0.0, 0.0, 5.0, 10.0), 0)),
            blank: Band::at(10.0, 0.0, 20.0, 10.0),
        };
        assert_eq!(crumb_at(&laid, 2.0), Some(0));
        assert_eq!(crumb_at(&laid, 15.0), None);
    }

    #[test]
    fn the_alias_is_never_part_of_the_path() {
        // The path is the server's own; a `host:` prefix is not a segment.
        assert!(!labels("/srv/data").iter().any(|l| l.contains(':')));
    }
}
