//! **Dragging in the sessions tree** — the model half: what a pointer over a row
//! means as a drop, and what the window shows for it.
//!
//! ## What is here and what is not
//!
//! The *rules* of a move (a folder never goes into itself, a name that is taken
//! is refused, a reorder takes the neighbour's folder) are the session crate's
//! ([`emuterra_session::bookmarks::check_drop`]), the same code the shell's
//! `bookmark mv` and `folder mv` run. This module only turns a pointer position
//! over the tree's rows into a [`DropAt`] and into the marks the painter draws,
//! and it asks the rules whether that drop would be accepted.
//!
//! ## The zones of a row
//!
//! * a **folder** row is one zone: the pointer anywhere on it drops *into* the
//!   folder (the row is lit);
//! * a **bookmark** row has two: the upper half drops *before* it and the lower
//!   half *after* it (a line is drawn at that edge) — the reorder, and a drop
//!   into the bookmark's own folder;
//! * a **dragged folder** over a bookmark row is dropped into that bookmark's
//!   folder, so the folder row above it is the one that is lit;
//! * the empty space below the rows drops out of every folder.

use emuterra_session::bookmarks::{check_drop, Bookmark, Dragged, DropAt, DropRefusal, Folder};

/// How far the pointer travels before a press is a drag and not a click, in
/// pixels at 100 % scale. The window multiplies it by the interface scale.
///
/// It is a behaviour constant and not a setting: it is the platform's own
/// idea of a "drag" (Windows' `SM_CXDRAG` is 4 px) and a person has no reason
/// to want a different one in this one tree.
pub const DRAG_THRESHOLD_PX: f32 = 4.0;

/// How long the pointer rests on a closed folder before it opens, in
/// milliseconds — the 600 ms the platforms' own trees use.
pub const EXPAND_AFTER_MS: u64 = 600;

/// How long between two steps of the tree's own scroll while the pointer is in
/// the top or the bottom band of the tree, in milliseconds.
pub const SCROLL_STEP_MS: u64 = 80;

/// What a visible row of the tree is, for a drop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropRow {
    /// A folder. `path` is its full path, or `None` for the pseudo-folder that
    /// holds the bookmarks of no folder (dropping there is "out of every
    /// folder").
    Folder {
        /// The folder's full path.
        path: Option<String>,
        /// The row's depth.
        depth: u8,
        /// Whether the folder is closed.
        collapsed: bool,
    },
    /// A bookmark that the bookmark file holds.
    Bookmark {
        /// Its name.
        name: String,
        /// The row's depth.
        depth: u8,
    },
    /// A row that is not a bookmark or a folder of the file — a host of the SSH
    /// config, a local shell, a serial device.
    Other,
}

/// What the painter marks for a drop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropMark {
    /// Nothing: the drop is neutral (it would change nothing).
    None,
    /// The folder row is lit: the drop goes into it.
    Folder(usize),
    /// A line at the top (`below: false`) or the bottom of the row.
    Line {
        /// The row the line belongs to.
        row: usize,
        /// Whether the line is on the row's bottom edge.
        below: bool,
    },
    /// The empty space of the tree: the drop leaves every folder.
    Area,
}

/// What the pointer's place means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Where the drop would put the dragged things.
    pub at: DropAt,
    /// What the painter draws for it.
    pub mark: DropMark,
    /// Whether the rules accept it: `Ok(true)` changes something, `Ok(false)`
    /// changes nothing, `Err` is a refusal.
    pub verdict: Result<bool, DropRefusal>,
    /// The folder row that is **closed** and that the pointer is resting on —
    /// the one that opens when the pointer stays.
    pub opens: Option<usize>,
}

impl Plan {
    /// Whether the drop is **refused** — the pointer says *not allowed*.
    pub fn refused(&self) -> bool {
        matches!(
            self.verdict,
            Err(ref why) if !matches!(why, DropRefusal::OntoItself(_))
        )
    }

    /// Whether letting go here would write something.
    pub fn accepted(&self) -> bool {
        matches!(self.verdict, Ok(true))
    }
}

/// The nearest folder row above row `i` that is shallower than it.
fn parent_row(rows: &[DropRow], i: usize) -> Option<usize> {
    let depth = match rows.get(i)? {
        DropRow::Folder { depth, .. } | DropRow::Bookmark { depth, .. } => *depth,
        DropRow::Other => return None,
    };
    (0..i)
        .rev()
        .find(|&j| matches!(&rows[j], DropRow::Folder { depth: d, .. } if *d < depth))
}

/// The plan for the pointer at `frac` (0.0 = the row's top, 1.0 = its bottom)
/// of row `row`, or over the empty space when `row` is `None`.
///
/// `snapshot` is the bookmark file as it was when the drag began — the rules
/// are asked against it on every step, so the pointer's cursor can say *not
/// allowed* before the button comes up.
pub fn plan_for(
    rows: &[DropRow],
    row: Option<usize>,
    frac: f32,
    dragged: &[Dragged],
    snapshot: &(Vec<Bookmark>, Vec<Folder>),
) -> Plan {
    plan_for_order(rows, row, frac, dragged, snapshot, true)
}

/// The share of a folder row, at its top and at its bottom, that places a
/// dragged **folder** beside it instead of into it.
pub const FOLDER_EDGE: f32 = 0.25;

/// [`plan_for`], for a tree in the manual order (`manual`) or a sorted one.
///
/// In a sorted tree a place among siblings means nothing: a drop beside a
/// bookmark goes **into** that bookmark's folder, and a drop that would only
/// reorder is refused with [`DropRefusal::Sorted`], which the window says.
pub fn plan_for_order(
    rows: &[DropRow],
    row: Option<usize>,
    frac: f32,
    dragged: &[Dragged],
    snapshot: &(Vec<Bookmark>, Vec<Folder>),
    manual: bool,
) -> Plan {
    let folder_drag = dragged.iter().any(|d| matches!(d, Dragged::Folder(_)));
    let mut sorted_refusal = false;
    let (at, mark, opens) = match row.and_then(|i| rows.get(i).map(|r| (i, r))) {
        None => (DropAt::Into(None), DropMark::Area, None),
        Some((
            i,
            DropRow::Folder {
                path,
                collapsed,
                depth,
            },
        )) => {
            // A folder dragged to the top or bottom edge of another folder is
            // placed beside it. The bottom edge of an open folder with rows
            // under it stays "into": a line there would sit above its children.
            let has_children = rows.get(i + 1).is_some_and(|r| match r {
                DropRow::Folder { depth: d, .. } | DropRow::Bookmark { depth: d, .. } => d > depth,
                DropRow::Other => false,
            });
            let edge = match path {
                Some(p) if folder_drag && frac < FOLDER_EDGE => {
                    Some((DropAt::BeforeFolder(p.clone()), false))
                }
                Some(p)
                    if folder_drag && frac > 1.0 - FOLDER_EDGE && (*collapsed || !has_children) =>
                {
                    Some((DropAt::AfterFolder(p.clone()), true))
                }
                _ => None,
            };
            match edge {
                Some((at, below)) => {
                    sorted_refusal = !manual;
                    (at, DropMark::Line { row: i, below }, None)
                }
                None => (
                    DropAt::Into(path.clone()),
                    DropMark::Folder(i),
                    collapsed.then_some(i),
                ),
            }
        }
        Some((i, DropRow::Bookmark { name, .. })) if !manual && !folder_drag => {
            // Sorted: beside a bookmark is into its folder.
            let parent = parent_row(rows, i);
            let folder = parent.and_then(|j| match &rows[j] {
                DropRow::Folder { path, .. } => path.clone(),
                _ => None,
            });
            let group_of = |n: &str| {
                snapshot
                    .0
                    .iter()
                    .find(|b| b.name == n)
                    .and_then(|b| b.group.as_deref())
                    .map(emuterra_session::bookmarks::normalise_folder)
                    .filter(|g| !g.is_empty())
            };
            let here = group_of(name);
            sorted_refusal = dragged
                .iter()
                .all(|d| matches!(d, Dragged::Bookmark(n) if group_of(n) == here));
            (
                DropAt::Into(here.or(folder)),
                parent.map_or(DropMark::Area, DropMark::Folder),
                None,
            )
        }
        Some((i, DropRow::Bookmark { name, .. })) => {
            let below = frac >= 0.5;
            let at = if below {
                DropAt::After(name.clone())
            } else {
                DropAt::Before(name.clone())
            };
            // A folder is not placed among bookmarks: it goes into the
            // bookmark's folder, and that folder is the one that is lit.
            let mark = if folder_drag {
                parent_row(rows, i).map_or(DropMark::None, DropMark::Folder)
            } else {
                DropMark::Line { row: i, below }
            };
            (at, mark, None)
        }
        // A host of the SSH config is not a place in the file.
        Some((_, DropRow::Other)) => (DropAt::Into(Some(String::new())), DropMark::None, None),
    };
    let verdict = if matches!(row.and_then(|i| rows.get(i)), Some(DropRow::Other)) {
        Err(DropRefusal::NoSuchBookmark(String::new()))
    } else if sorted_refusal {
        match check_drop(&snapshot.0, &snapshot.1, dragged, &at) {
            Err(DropRefusal::OntoItself(n)) => Err(DropRefusal::OntoItself(n)),
            _ => Err(DropRefusal::Sorted),
        }
    } else {
        check_drop(&snapshot.0, &snapshot.1, dragged, &at)
    };
    // A neutral drop is not marked: lighting a row for a drop that does nothing
    // says something will happen.
    let mark = match verdict {
        Ok(false) | Err(DropRefusal::OntoItself(_)) => DropMark::None,
        _ => mark,
    };
    Plan {
        at,
        mark,
        verdict,
        opens,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bm(name: &str, group: &str) -> Bookmark {
        Bookmark {
            name: name.to_string(),
            hostname: "192.0.2.10".to_string(),
            group: (!group.is_empty()).then(|| group.to_string()),
            ..Bookmark::default()
        }
    }

    fn folder(path: &str, depth: u8, collapsed: bool) -> DropRow {
        DropRow::Folder {
            path: Some(path.to_string()),
            depth,
            collapsed,
        }
    }

    fn host(name: &str, depth: u8) -> DropRow {
        DropRow::Bookmark {
            name: name.to_string(),
            depth,
        }
    }

    /// PROD (web-1, web-2, db/ (db-1)), STAGING (lab-1, collapsed), loose.
    fn world() -> (Vec<DropRow>, (Vec<Bookmark>, Vec<Folder>)) {
        (
            vec![
                folder("PROD", 0, false),
                host("web-1", 1),
                host("web-2", 1),
                folder("PROD/db", 1, false),
                host("db-1", 2),
                folder("STAGING", 0, true),
                DropRow::Folder {
                    path: None,
                    depth: 0,
                    collapsed: false,
                },
                host("loose", 1),
                DropRow::Other,
            ],
            (
                vec![
                    bm("web-1", "PROD"),
                    bm("web-2", "PROD"),
                    bm("db-1", "PROD/db"),
                    bm("lab-1", "STAGING"),
                    bm("loose", ""),
                ],
                Vec::new(),
            ),
        )
    }

    fn drag(name: &str) -> Vec<Dragged> {
        vec![Dragged::Bookmark(name.to_string())]
    }

    #[test]
    fn a_folder_row_is_one_zone_and_it_is_lit() {
        let (rows, snap) = world();
        for frac in [0.0, 0.5, 0.99] {
            let p = plan_for(&rows, Some(0), frac, &drag("loose"), &snap);
            assert_eq!(p.at, DropAt::Into(Some("PROD".into())));
            assert_eq!(p.mark, DropMark::Folder(0));
            assert!(p.accepted());
        }
    }

    #[test]
    fn a_bookmark_row_has_an_upper_and_a_lower_half() {
        let (rows, snap) = world();
        let up = plan_for(&rows, Some(2), 0.2, &drag("loose"), &snap);
        assert_eq!(up.at, DropAt::Before("web-2".into()));
        assert_eq!(
            up.mark,
            DropMark::Line {
                row: 2,
                below: false
            }
        );
        let down = plan_for(&rows, Some(2), 0.8, &drag("loose"), &snap);
        assert_eq!(down.at, DropAt::After("web-2".into()));
        assert_eq!(
            down.mark,
            DropMark::Line {
                row: 2,
                below: true
            }
        );
    }

    fn fdrag(p: &str) -> Vec<Dragged> {
        vec![Dragged::Folder(p.to_string())]
    }

    #[test]
    fn a_folder_at_the_top_edge_of_a_folder_is_placed_before_it() {
        let (rows, snap) = world();
        let i = rows
            .iter()
            .position(|r| matches!(r, DropRow::Folder { path: Some(p), .. } if p == "STAGING"))
            .unwrap();
        let p = plan_for(&rows, Some(i), 0.1, &fdrag("PROD/db"), &snap);
        assert_eq!(p.at, DropAt::BeforeFolder("STAGING".into()));
        assert_eq!(
            p.mark,
            DropMark::Line {
                row: i,
                below: false
            }
        );
        assert!(p.accepted());
        // The middle is still "into".
        let p = plan_for(&rows, Some(i), 0.5, &drag("loose"), &snap);
        assert_eq!(p.at, DropAt::Into(Some("STAGING".into())));
    }

    #[test]
    fn a_sorted_tree_refuses_a_reorder_and_still_moves_into_a_folder() {
        let (rows, snap) = world();
        let i = rows
            .iter()
            .position(|r| matches!(r, DropRow::Folder { path: Some(p), .. } if p == "STAGING"))
            .unwrap();
        let p = plan_for_order(&rows, Some(i), 0.1, &fdrag("PROD"), &snap, false);
        assert_eq!(p.verdict, Err(DropRefusal::Sorted));
        assert!(p.refused());
        // web-1 beside web-2 (same folder) is only a reorder: refused.
        let p = plan_for_order(&rows, Some(2), 0.2, &drag("web-1"), &snap, false);
        assert_eq!(p.verdict, Err(DropRefusal::Sorted));
        // loose beside web-2 goes into PROD.
        let p = plan_for_order(&rows, Some(2), 0.2, &drag("loose"), &snap, false);
        assert_eq!(p.at, DropAt::Into(Some("PROD".into())));
        assert!(p.accepted());
    }

    #[test]
    fn the_empty_space_leaves_every_folder() {
        let (rows, snap) = world();
        let p = plan_for(&rows, None, 0.0, &drag("web-1"), &snap);
        assert_eq!(p.at, DropAt::Into(None));
        assert_eq!(p.mark, DropMark::Area);
        assert!(p.accepted());
    }

    #[test]
    fn the_pseudo_folder_of_no_folder_drops_out_of_every_folder() {
        let (rows, snap) = world();
        let p = plan_for(&rows, Some(6), 0.5, &drag("web-1"), &snap);
        assert_eq!(p.at, DropAt::Into(None));
    }

    #[test]
    fn a_closed_folder_under_the_pointer_is_the_one_that_opens() {
        let (rows, snap) = world();
        assert_eq!(
            plan_for(&rows, Some(5), 0.5, &drag("web-1"), &snap).opens,
            Some(5)
        );
        assert_eq!(
            plan_for(&rows, Some(0), 0.5, &drag("loose"), &snap).opens,
            None
        );
    }

    #[test]
    fn a_folder_over_itself_or_its_own_subfolder_is_refused() {
        let (rows, snap) = world();
        let d = vec![Dragged::Folder("PROD".into())];
        for row in [0, 3] {
            let p = plan_for(&rows, Some(row), 0.5, &d, &snap);
            assert!(p.refused(), "row {row}: {:?}", p.verdict);
            assert!(!p.accepted());
        }
        // Over a bookmark of its own sub-folder: the same refusal.
        assert!(plan_for(&rows, Some(4), 0.5, &d, &snap).refused());
    }

    #[test]
    fn a_folder_over_a_bookmark_lights_the_folder_it_would_go_into() {
        let (rows, snap) = world();
        let d = vec![Dragged::Folder("PROD/db".into())];
        // Over `loose`, whose pseudo-folder is row 6.
        let p = plan_for(&rows, Some(7), 0.5, &d, &snap);
        assert_eq!(p.mark, DropMark::Folder(6));
    }

    #[test]
    fn a_drop_that_changes_nothing_is_neutral_and_not_marked() {
        let (rows, snap) = world();
        // web-1 already sits before web-2.
        let p = plan_for(&rows, Some(2), 0.1, &drag("web-1"), &snap);
        assert_eq!(p.verdict, Ok(false));
        assert_eq!(p.mark, DropMark::None);
        assert!(!p.refused());
        // A bookmark over itself.
        let p = plan_for(&rows, Some(1), 0.1, &drag("web-1"), &snap);
        assert_eq!(p.mark, DropMark::None);
        assert!(!p.refused());
    }

    #[test]
    fn a_row_that_is_not_in_the_file_is_not_a_place() {
        let (rows, snap) = world();
        let p = plan_for(&rows, Some(8), 0.5, &drag("web-1"), &snap);
        assert!(p.refused());
        assert_eq!(p.mark, DropMark::None);
    }
}
