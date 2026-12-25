//! The tree comparison and the sync plan.
//!
//! Two folders are compared with **one** function, and a sync is that
//! comparison plus a **direction**. The comparison is pure and lives in
//! `emuterra-transfer` because the window's folder diff (folder diff) and the
//! shell's `emt sync` must answer the same question — a diff a person
//! reads in the window and a plan a script runs have to be the same answer,
//! or the plan the person approved is not the plan that ran.
//!
//! Six rules are in here, and each one is a decision rather than an
//! arithmetic.
//!
//! * **The path is bytes.** A remote name is bytes, so a name that is not
//!   valid UTF-8 is a name the comparison can hold and name.
//! * **A modification time is compared in whole seconds.** SFTP v3 carries
//!   `mtime` as whole seconds, so a local nanosecond mtime is **truncated**
//!   before it is compared. This is not a tolerance anybody configures: it is
//!   the unit the protocol speaks, and a file whose two sides differ by 400
//!   ms is the same file.
//! * **A file and a directory of one name are a *kind difference*, not a
//!   copy.** The path exists on both sides, so it is not "only here" and not
//!   "only there"; it is one name with two different kinds, and turning a
//!   directory into a file is not a copy — it is a removal *and* a copy, and
//!   the removal needs the explicit delete flag. The plan therefore reports
//!   it and does not act on it.
//! * **A plan without the delete flag removes nothing.**
//! * **Directories are created before their files, and files are removed
//!   before their directories.** A plan that copies a file into a directory
//!   that does not exist yet fails, and a plan that removes a directory
//!   before the file inside it fails the same way.
//! * **A two-way sync is not built.** The direction is therefore always **one
//!   way** and is always named.

use std::collections::{BTreeMap, BTreeSet};

use crate::dircache::EntryKind;

/// One thing in a tree: a file, a directory, a link — and what is known about
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// What kind of thing it is.
    pub kind: EntryKind,
    /// The size in bytes. A directory's size is whatever the filesystem says.
    pub size: u64,
    /// The modification time in **whole seconds** since the epoch.
    pub mtime_secs: i64,
    /// The sub-second part of the modification time, in nanoseconds.
    ///
    /// It is kept beside the seconds and not folded into them, because the
    /// comparison **truncates** it (SFTP v3 has no room for it) and a
    /// comparison that folded it in would have to be told to lose it.
    pub mtime_nanos: u32,
    /// The content hash, when one has been computed.
    pub hash: Option<Vec<u8>>,
}

impl Node {
    /// A file of `size` bytes, modified at `mtime_secs`.
    pub fn file(size: u64, mtime_secs: i64) -> Self {
        Self {
            kind: EntryKind::File,
            size,
            mtime_secs,
            mtime_nanos: 0,
            hash: None,
        }
    }

    /// A file whose modification time has a sub-second part.
    pub fn file_at(size: u64, mtime_secs: i64, mtime_nanos: u32) -> Self {
        Self {
            mtime_nanos,
            ..Self::file(size, mtime_secs)
        }
    }

    /// A directory, modified at `mtime_secs`.
    pub fn directory(mtime_secs: i64) -> Self {
        Self {
            kind: EntryKind::Directory,
            size: 0,
            mtime_secs,
            mtime_nanos: 0,
            hash: None,
        }
    }

    /// The same node, with the content hash it was checked against.
    pub fn with_hash(mut self, hash: impl Into<Vec<u8>>) -> Self {
        self.hash = Some(hash.into());
        self
    }
}

/// A folder, flattened: the path of every thing in it and what is known about
/// each one.
///
/// The paths are **relative to the root of the tree** and are separated by
/// `/`, so two trees of two different folders can be compared with each other.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tree {
    nodes: BTreeMap<Vec<u8>, Node>,
}

impl Tree {
    /// An empty tree.
    pub fn new() -> Self {
        Self::default()
    }

    /// Puts `node` at `path`, and answers the node that was there.
    pub fn insert(&mut self, path: impl AsRef<[u8]>, node: Node) -> Option<Node> {
        self.nodes.insert(path.as_ref().to_vec(), node)
    }

    /// The node at `path`, if the tree holds one.
    pub fn get(&self, path: impl AsRef<[u8]>) -> Option<&Node> {
        self.nodes.get(path.as_ref())
    }

    /// How many things the tree holds.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether the tree holds nothing.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Every path and node, in path order.
    pub fn iter(&self) -> impl Iterator<Item = (&[u8], &Node)> {
        self.nodes
            .iter()
            .map(|(path, node)| (path.as_slice(), node))
    }

    /// Every path, in path order.
    pub fn paths(&self) -> impl Iterator<Item = &[u8]> {
        self.nodes.keys().map(|path| path.as_slice())
    }
}

/// What two trees are compared **by**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// The **size**. Two files of the same size are the same file, whatever
    /// their times say.
    Size,
    /// The **modification time**, in whole seconds.
    Time,
    /// The **content hash**, when **both** sides carry one.
    ///
    /// A side without a hash falls back to the size and then to the
    /// modification time: a comparison that said "different" for every file
    /// whose hash nobody computed would be a comparison of nothing.
    Hash,
}

/// What the comparison found for one path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Difference {
    /// The path is **only on the left**.
    OnlyLeft {
        /// The path, as bytes.
        path: Vec<u8>,
        /// What kind of thing it is on the left.
        kind: EntryKind,
    },
    /// The path is **only on the right**.
    OnlyRight {
        /// The path, as bytes.
        path: Vec<u8>,
        /// What kind of thing it is on the right.
        kind: EntryKind,
    },
    /// The path is on both sides and the two are **different kinds** — a file
    /// against a directory of the same name.
    KindDiffers {
        /// The path, as bytes.
        path: Vec<u8>,
        /// The kind on the left.
        left: EntryKind,
        /// The kind on the right.
        right: EntryKind,
    },
    /// The sizes differ.
    Size {
        /// The path, as bytes.
        path: Vec<u8>,
        /// The size on the left.
        left: u64,
        /// The size on the right.
        right: u64,
    },
    /// The modification times differ, in whole seconds.
    Mtime {
        /// The path, as bytes.
        path: Vec<u8>,
        /// The time on the left, in whole seconds.
        left: i64,
        /// The time on the right, in whole seconds.
        right: i64,
    },
    /// The content hashes differ.
    Hash {
        /// The path, as bytes.
        path: Vec<u8>,
        /// The hash on the left.
        left: Vec<u8>,
        /// The hash on the right.
        right: Vec<u8>,
    },
    /// The two sides are the same, by the criterion that was asked for.
    Same {
        /// The path, as bytes.
        path: Vec<u8>,
    },
}

impl Difference {
    /// The path this difference is about.
    pub fn path(&self) -> &[u8] {
        match self {
            Difference::OnlyLeft { path, .. }
            | Difference::OnlyRight { path, .. }
            | Difference::KindDiffers { path, .. }
            | Difference::Size { path, .. }
            | Difference::Mtime { path, .. }
            | Difference::Hash { path, .. }
            | Difference::Same { path } => path,
        }
    }

    /// Whether the two sides are the same.
    pub fn is_same(&self) -> bool {
        matches!(self, Difference::Same { .. })
    }
}

/// Compares two trees and answers what differs, path by path.
///
/// The answer is **in path order**, so the same two trees always produce the
/// same list — a plan a person reads and a plan a script runs have to be the
/// same plan.
///
/// The **kind** is checked before anything else, whatever the criterion is: a
/// file against a directory of one name is a kind difference, and comparing
/// the size of a file with the size of a directory says nothing.
pub fn compare(left: &Tree, right: &Tree, by: By) -> Vec<Difference> {
    let mut paths: BTreeSet<&[u8]> = BTreeSet::new();
    paths.extend(left.paths());
    paths.extend(right.paths());

    let mut differences = Vec::new();
    for path in paths {
        let difference = match (left.get(path), right.get(path)) {
            (Some(l), Some(r)) => compare_both(path, l, r, by),
            (Some(l), None) => Difference::OnlyLeft {
                path: path.to_vec(),
                kind: l.kind,
            },
            (None, Some(r)) => Difference::OnlyRight {
                path: path.to_vec(),
                kind: r.kind,
            },
            (None, None) => continue,
        };
        differences.push(difference);
    }
    differences
}

/// Compares one path that is on **both** sides.
fn compare_both(path: &[u8], left: &Node, right: &Node, by: By) -> Difference {
    if left.kind != right.kind {
        return Difference::KindDiffers {
            path: path.to_vec(),
            left: left.kind,
            right: right.kind,
        };
    }
    match by {
        By::Size => {
            if left.size != right.size {
                Difference::Size {
                    path: path.to_vec(),
                    left: left.size,
                    right: right.size,
                }
            } else {
                Difference::Same {
                    path: path.to_vec(),
                }
            }
        }
        By::Time => {
            let left_time = truncated_secs(left);
            let right_time = truncated_secs(right);
            if left_time != right_time {
                Difference::Mtime {
                    path: path.to_vec(),
                    left: left_time,
                    right: right_time,
                }
            } else {
                Difference::Same {
                    path: path.to_vec(),
                }
            }
        }
        By::Hash => match (&left.hash, &right.hash) {
            (Some(l), Some(r)) => {
                if l == r {
                    Difference::Same {
                        path: path.to_vec(),
                    }
                } else {
                    Difference::Hash {
                        path: path.to_vec(),
                        left: l.clone(),
                        right: r.clone(),
                    }
                }
            }
            // A hash one side does not have: the size and then the
            // modification time answer instead.
            _ => {
                if left.size != right.size {
                    Difference::Size {
                        path: path.to_vec(),
                        left: left.size,
                        right: right.size,
                    }
                } else if truncated_secs(left) != truncated_secs(right) {
                    Difference::Mtime {
                        path: path.to_vec(),
                        left: truncated_secs(left),
                        right: truncated_secs(right),
                    }
                } else {
                    Difference::Same {
                        path: path.to_vec(),
                    }
                }
            }
        },
    }
}

/// How one **name** of two folders' listings differs.
///
/// Only the two folders' own entries are looked at (no recursion): the page
/// compares what its two panes show, and the CLI answers the same question
/// with the same function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListingClass {
    /// The name is only in the left folder.
    OnlyLeft,
    /// The name is only in the right folder.
    OnlyRight,
    /// Both have it and the left one was modified later.
    LeftNewer,
    /// Both have it and the right one was modified later.
    RightNewer,
    /// Both have it and they differ some other way: a file against a folder,
    /// or the same time and different sizes.
    Different,
}

impl ListingClass {
    /// The word the CLI prints.
    pub fn word(self) -> &'static str {
        match self {
            ListingClass::OnlyLeft => "only-left",
            ListingClass::OnlyRight => "only-right",
            ListingClass::LeftNewer => "newer-left",
            ListingClass::RightNewer => "newer-right",
            ListingClass::Different => "different",
        }
    }
}

/// One name of a folder comparison and its class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListingDiff {
    /// The entry's name, as bytes.
    pub name: Vec<u8>,
    /// How it differs.
    pub class: ListingClass,
}

/// Compares two folders **by name, size and modified time**.
///
/// Folders of the same name are the same (their content is not looked at);
/// a file against a folder is *different*; two files are the same when the
/// size and the time (whole seconds) are the same, *newer* on the side that was
/// modified later when the times differ, and *different* when the time is the
/// same and the size is not. The answer is in name order. Names that are the
/// same are not in it.
pub fn compare_listings(left: &Tree, right: &Tree) -> Vec<ListingDiff> {
    let mut names: BTreeSet<&[u8]> = BTreeSet::new();
    names.extend(left.paths());
    names.extend(right.paths());
    let mut out = Vec::new();
    for name in names {
        let class = match (left.get(name), right.get(name)) {
            (Some(_), None) => ListingClass::OnlyLeft,
            (None, Some(_)) => ListingClass::OnlyRight,
            (Some(l), Some(r)) => {
                if l.kind != r.kind {
                    ListingClass::Different
                } else if l.kind == EntryKind::Directory {
                    continue;
                } else if truncated_secs(l) > truncated_secs(r) {
                    ListingClass::LeftNewer
                } else if truncated_secs(l) < truncated_secs(r) {
                    ListingClass::RightNewer
                } else if l.size != r.size {
                    ListingClass::Different
                } else {
                    continue;
                }
            }
            (None, None) => continue,
        };
        out.push(ListingDiff {
            name: name.to_vec(),
            class,
        });
    }
    out
}

/// The modification time of a node in **whole seconds**.
///
/// The nanoseconds are dropped, because SFTP v3 carries whole seconds and a
/// comparison that kept them would report a difference no protocol could
/// ever confirm.
fn truncated_secs(node: &Node) -> i64 {
    node.mtime_secs
}

/// Which side of a comparison a thing is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The left-hand tree.
    Left,
    /// The right-hand tree.
    Right,
}

/// Which way the sync goes.
///
/// A sync is **one way** and says which way it is: a direction named
/// `LeftToRight` says the left tree is the source and the right tree is the
/// destination, and the removals — the only destructive part — happen on the
/// **destination**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// The left tree is the source, the right tree is the destination.
    LeftToRight,
    /// The right tree is the source, the left tree is the destination.
    RightToLeft,
}

impl Direction {
    /// The side the files are **taken from**.
    pub fn source(&self) -> Side {
        match self {
            Direction::LeftToRight => Side::Left,
            Direction::RightToLeft => Side::Right,
        }
    }

    /// The side the files are **written to**.
    pub fn destination(&self) -> Side {
        match self {
            Direction::LeftToRight => Side::Right,
            Direction::RightToLeft => Side::Left,
        }
    }
}

/// One copy a plan will make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyAction {
    /// The path, relative to the root of the tree, as bytes.
    pub path: Vec<u8>,
    /// What kind of thing it is — a directory is **created**, a file is
    /// **copied**.
    pub kind: EntryKind,
    /// The side it is taken from.
    pub from: Side,
    /// The side it is written to.
    pub to: Side,
}

/// One removal a plan will make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovalAction {
    /// The path, relative to the root of the tree, as bytes.
    pub path: Vec<u8>,
    /// What kind of thing it is.
    pub kind: EntryKind,
    /// The side it is removed from — always the **destination**.
    pub side: Side,
}

/// The plan a sync will follow, **before** anything is written.
///
/// The plan is the comparison plus a direction, and it is **shown** (in the
/// window) or **printed** (`--dry-run`) before it runs. The removals are in
/// the plan only when the caller asked for them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncPlan {
    /// Which way the sync goes.
    pub direction: Direction,
    /// Whether the plan removes what is only on the destination.
    pub delete: bool,
    /// The copies, **directories before their files**.
    pub copies: Vec<CopyAction>,
    /// The removals, **files before their directories** — empty unless the
    /// plan was asked to delete.
    pub removals: Vec<RemovalAction>,
    /// The **kind differences**: the paths that are a file on one side and a
    /// directory on the other.
    ///
    /// They are reported and **not acted on**. Replacing a directory with a
    /// file is a removal *and* a copy, and the removal needs the explicit
    /// delete flag; a plan that did it silently would be a plan nobody
    /// approved.
    pub conflicts: Vec<Difference>,
}

impl SyncPlan {
    /// The plan that follows `differences` in `direction`.
    ///
    /// `delete` says whether the plan removes what is only on the
    /// **destination**. It is a parameter and not a setting, and a plan built
    /// with it **false** removes nothing at all.
    ///
    /// This is `SyncPlan::from(differences, Direction, delete)`; the
    /// trait method of the same name takes one argument and is not in the
    /// way.
    pub fn from(differences: &[Difference], direction: Direction, delete: bool) -> Self {
        let source = direction.source();
        let destination = direction.destination();

        let mut copies: Vec<CopyAction> = Vec::new();
        let mut removals: Vec<RemovalAction> = Vec::new();
        let mut conflicts: Vec<Difference> = Vec::new();

        for difference in differences {
            match difference {
                Difference::OnlyLeft { path, kind } => {
                    if source == Side::Left {
                        copies.push(CopyAction {
                            path: path.clone(),
                            kind: *kind,
                            from: Side::Left,
                            to: Side::Right,
                        });
                    } else if delete {
                        removals.push(RemovalAction {
                            path: path.clone(),
                            kind: *kind,
                            side: Side::Left,
                        });
                    }
                }
                Difference::OnlyRight { path, kind } => {
                    if source == Side::Right {
                        copies.push(CopyAction {
                            path: path.clone(),
                            kind: *kind,
                            from: Side::Right,
                            to: Side::Left,
                        });
                    } else if delete {
                        removals.push(RemovalAction {
                            path: path.clone(),
                            kind: *kind,
                            side: Side::Right,
                        });
                    }
                }
                Difference::Size { path, .. }
                | Difference::Mtime { path, .. }
                | Difference::Hash { path, .. } => {
                    copies.push(CopyAction {
                        path: path.clone(),
                        kind: EntryKind::File,
                        from: source,
                        to: destination,
                    });
                }
                Difference::KindDiffers { .. } => conflicts.push(difference.clone()),
                Difference::Same { .. } => {}
            }
        }

        copies.sort_by(copy_order);
        removals.sort_by(removal_order);

        Self {
            direction,
            delete,
            copies,
            removals,
            conflicts,
        }
    }

    /// Whether the plan does anything at all.
    pub fn is_empty(&self) -> bool {
        self.copies.is_empty() && self.removals.is_empty()
    }
}

/// The order two copies are done in: **directories before files**, and a
/// directory before the directories inside it.
fn copy_order(a: &CopyAction, b: &CopyAction) -> std::cmp::Ordering {
    let a_dir = is_directory(a.kind);
    let b_dir = is_directory(b.kind);
    // A directory (true) comes **before** a file (false), so the order is
    // the reverse of the boolean: directories first.
    b_dir
        .cmp(&a_dir)
        .then_with(|| depth_of(&a.path).cmp(&depth_of(&b.path)))
        .then_with(|| a.path.cmp(&b.path))
}

/// The order two removals are done in: **files before directories**, and the
/// deepest first — a file is removed before the directory that holds it.
fn removal_order(a: &RemovalAction, b: &RemovalAction) -> std::cmp::Ordering {
    let a_dir = is_directory(a.kind);
    let b_dir = is_directory(b.kind);
    a_dir
        .cmp(&b_dir)
        .then_with(|| depth_of(&b.path).cmp(&depth_of(&a.path)))
        .then_with(|| a.path.cmp(&b.path))
}

/// Whether a kind is a directory.
fn is_directory(kind: EntryKind) -> bool {
    kind == EntryKind::Directory
}

/// How deep a path is: the number of its separators.
///
/// The depth is what orders a directory before the directories inside it and
/// a file before the directory that holds it.
fn depth_of(path: &[u8]) -> usize {
    path.iter().filter(|byte| **byte == b'/').count()
}
