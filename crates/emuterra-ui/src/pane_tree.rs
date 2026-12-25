//! The pane tree — the shape of a tab's panes.
//!
//! ## Why this file exists
//!
//! `splits: Vec<Option<Split>>`, one entry per pane, and the rule "a pane is the
//! second half of every cut above it and the first half of its own". That model cannot
//! express a 2×2 grid, it has no focus cycle, no swap and no quad, and every rule
//! about "which half may be cut again" is a rule about a **list position** rather than
//! about a pane.
//!
//! ## Why it is a pure module
//!
//! Because every question the tree answers — where a pane is drawn, which pane is
//! next, what a close leaves behind, where a pointer landed — is arithmetic over a
//! shape, and arithmetic inside an event handler cannot be checked without a display
//! server. There is **no window, no session and no clock** here: the module takes a
//! [`Band`] and answers.
//!
//! ## The three rules that are not obvious
//!
//! 1. **Reading order is not tree order.** A person reads the *screen*, not the tree:
//!    top to bottom, left to right, by the rectangle. The two differ — a vertical cut
//!    whose right half is stacked puts the right-hand top pane *before* the left-hand
//!    bottom pane in the screen's order and *after* it in the tree's. The focus cycle
//!    and the swap both use the **reading** order, and the two are not the same list.
//! 2. **A cut's ratio belongs to the cut, not to a pane.** The existing pane keeps the
//!    **first** half, so the pane that asked for the split does not change size when
//!    the divider is dragged.
//! 3. **Either half may be cut again.** That is the chain's limit and it is what the
//!    tree buys: a cut inside the left half and a cut inside the right half are two
//!    cuts, and neither has to be "the second half of the cut above it".
//!
//! ## What is *not* here
//!
//! The window's own geometry (`split.rs::halves`, `drag_ratio`, `grid_band`) is
//! **reused**, not copied: this file asks `split.rs` for the two halves of a cut, so
//! a band that is split here and a band that is split by the old chain are the same
//! pixels. The **drag** is `split.rs`'s (`drag_ratio`), the **refusal** is
//! `split.rs`'s (`split_size`, `refusal`) and the divider's hit zone is the sidebar's
//! [`crate::splitter::Splitter`] — the same control the sidebar's edge uses.

use crate::chrome::Band;
use crate::split::{halves, Split, SplitAxis, HALF_RATIO};

/// How close a pointer has to be to a divider to count as **on** it.
///
/// A rounding tolerance and **not** a setting: the two halves of a cut are whole
/// pixels (the band is whole pixels and the ratio is rounded), so the seam sits up to
/// half a pixel away from the ratio's exact position. This is the width of that
/// rounding, and nothing else — the divider's **hit** zone, the one a person drags,
/// is `Splitter::hit_px` and belongs to the window.
pub const DIVIDER_TOLERANCE_PX: f32 = 0.5;

/// A pane's identity.
///
/// ## Why it is a number and not a pointer
///
/// Because the tree is **pure**: it holds no sessions, no grids and no windows, only
/// the shape of where panes are. The window keeps the pane itself in its own map and
/// asks the tree about the shape. A number is what lets the tree be compared, copied
/// and written into a layout file without dragging a session along with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PaneId(pub u64);

impl PaneId {
    /// The number behind the identity.
    pub fn get(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for PaneId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "pane #{}", self.0)
    }
}

/// The allocator of pane identities.
///
/// ## Why the ids are never reused
///
/// Because a stale reference to a pane must never name a **different** pane. The
/// window's tabs, the layout file and the focus all hold ids, and an id that is
/// handed out twice is an id that names two things at once — a selection, a match or
/// a focus that was taken for pane 3 and now points at whatever took pane 3's place.
/// The counter only ever goes up.
///
/// ## Why the counter is the **process's** and not the window's
///
/// Because a pane can **leave** one window and arrive in another: the detached pane
/// keeps its identity, and the window that receives it must not hand the same
/// identity out again. Two windows with a counter each would hand out pane 0 twice —
/// once here and once there — and the second window's tree would name two panes by
/// one id. So every window's allocator is **the same counter**, and the identity is
/// unique in the process, as the docs above say.
#[derive(Debug, Clone)]
pub struct PaneIds {
    next: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

/// The process's counter — the one every window's allocator is.
fn process_counter() -> std::sync::Arc<std::sync::atomic::AtomicU64> {
    static COUNTER: std::sync::OnceLock<std::sync::Arc<std::sync::atomic::AtomicU64>> =
        std::sync::OnceLock::new();
    COUNTER
        .get_or_init(|| std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)))
        .clone()
}

impl Default for PaneIds {
    fn default() -> Self {
        Self::new()
    }
}

impl PaneIds {
    /// The **process's** allocator — the same counter every window uses.
    pub fn new() -> Self {
        Self {
            next: process_counter(),
        }
    }

    /// The next identity, never one that was handed out before.
    pub fn allocate(&mut self) -> PaneId {
        use std::sync::atomic::Ordering;
        PaneId(self.next.fetch_add(1, Ordering::SeqCst))
    }

    /// How many identities have been handed out.
    pub fn issued(&self) -> u64 {
        use std::sync::atomic::Ordering;
        self.next.load(Ordering::SeqCst)
    }
}

/// Which half of a cut a step goes into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The **first** half — the left one of a side-by-side cut, the top one of a
    /// stacked cut.
    A,
    /// The **second** half.
    B,
}

/// Where a node sits in the tree: the steps from the root.
///
/// ## Why a path and not an index
///
/// Because the tree has **no** indices: a pane is found by its identity, and a
/// divider is found by **where it is**, so the divider of a cut inside the right
/// half of a cut inside the left half needs three steps to name. An index would be
/// a second numbering of the same tree, and two numberings drift.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PanePath {
    steps: Vec<Side>,
}

impl PanePath {
    /// The root — the tree itself.
    pub fn root() -> Self {
        Self { steps: Vec::new() }
    }

    /// Whether this is the root.
    pub fn is_root(&self) -> bool {
        self.steps.is_empty()
    }

    /// The steps, from the root down.
    pub fn steps(&self) -> &[Side] {
        &self.steps
    }

    /// The path of the child on `side`.
    pub fn child(&self, side: Side) -> PanePath {
        let mut steps = self.steps.clone();
        steps.push(side);
        PanePath { steps }
    }

    /// One step down.
    pub(crate) fn push(&mut self, side: Side) {
        self.steps.push(side);
    }

    /// One step back up.
    pub(crate) fn pop(&mut self) {
        self.steps.pop();
    }

    /// The path of this node's parent, and `None` for the root.
    pub fn parent(&self) -> Option<PanePath> {
        let mut steps = self.steps.clone();
        steps.pop();
        Some(PanePath { steps })
    }
}

/// One divider: the line between two halves.
///
/// The **path** is what names it, and it is what [`PaneNode::set_ratio`] takes, so
/// a divider found by the window is the divider that is changed.
#[derive(Debug, Clone, PartialEq)]
pub struct PaneDivider {
    /// Where the cut is in the tree.
    pub path: PanePath,
    /// Which way the cut goes.
    pub axis: SplitAxis,
    /// The rectangle the cut divides.
    pub parent: Band,
    /// The line's position along `axis`, in window pixels.
    pub at: f32,
}

impl PaneDivider {
    /// The zone that answers "is the pointer on this divider" — `hit_px` wide and
    /// centred on the line, exactly as the sidebar's own edge is.
    pub fn hit_band(&self, hit_px: f32) -> Band {
        let w = hit_px.max(0.0);
        match self.axis {
            SplitAxis::Vertical => Band::at(self.at - w * 0.5, self.parent.y, w, self.parent.h),
            SplitAxis::Horizontal => Band::at(self.parent.x, self.at - w * 0.5, self.parent.w, w),
        }
    }
}

/// The tree of one tab's panes.
///
/// ```text
/// PaneNode::Leaf(PaneId)
/// PaneNode::Split { axis, ratio, a, b }
/// ```
///
/// The existing pane keeps the **first** half of a cut (`a`), so a ratio describes
/// the cut and not the pane that asked for it.
#[derive(Debug, Clone, PartialEq)]
pub enum PaneNode {
    /// A pane.
    Leaf(PaneId),
    /// A cut: the first half `a` and the second half `b`, `ratio` of the way across.
    Split {
        axis: SplitAxis,
        ratio: f32,
        a: Box<PaneNode>,
        b: Box<PaneNode>,
    },
}

impl PaneNode {
    /// A tree of one pane.
    pub fn leaf(id: PaneId) -> Self {
        PaneNode::Leaf(id)
    }

    /// The tree of one pane, cut — the shape a window starts a **split tab** with.
    pub fn split_of(id: PaneId, axis: SplitAxis, new: PaneId) -> Self {
        PaneNode::Split {
            axis,
            ratio: HALF_RATIO,
            a: Box::new(PaneNode::Leaf(id)),
            b: Box::new(PaneNode::Leaf(new)),
        }
    }

    /// Every pane, in **tree** order.
    ///
    /// Tree order is *not* the reading order — see the module's header — and this is
    /// the list a **structural** answer is made of (what a close leaves behind). The
    /// screen's order is [`PaneNode::leaves_in_reading_order`].
    pub fn leaves(&self) -> Vec<PaneId> {
        let mut out = Vec::new();
        collect_leaves(self, &mut out);
        out
    }

    /// How many panes the tree holds.
    pub fn leaf_count(&self) -> usize {
        self.leaves().len()
    }

    /// Whether the tree holds the pane.
    pub fn contains(&self, id: PaneId) -> bool {
        match self {
            PaneNode::Leaf(leaf) => *leaf == id,
            PaneNode::Split { a, b, .. } => a.contains(id) || b.contains(id),
        }
    }

    /// How many **cuts** the tree holds.
    ///
    /// A tree with `L` leaves has `L - 1` cuts: every cut is an internal node with
    /// two children, and a binary tree of `L` leaves has `L - 1` internal nodes.
    /// Counted this way because the answer is a number about the **shape**, and the
    /// shape is what the window draws.
    pub fn cut_count(&self) -> usize {
        self.leaf_count().saturating_sub(1)
    }

    /// The pane that **owns** the cut at `path` — the first pane of its first half.
    ///
    /// ## Why the window needs it
    ///
    /// Because the window's hit map names a divider by a **pane**, and a tree's
    /// divider is named by its **path**. This is the one door between the two: the
    /// pane that owns a cut is the pane a click on the divider belongs to, so a drag
    /// that is given the pane finds the cut again.
    pub fn owner_of(&self, path: &PanePath) -> Option<PaneId> {
        match node_at(self, path.steps())? {
            PaneNode::Split { a, .. } => a.leaves().first().copied(),
            PaneNode::Leaf(_) => None,
        }
    }

    /// The **ratio** of the cut at `path`.
    ///
    /// The cut's own share, and not one derived from where the line was drawn: the
    /// two differ by the rounding of [`crate::split::halves`], and a drag that starts
    /// from a rounded position starts from a position the person did not aim at.
    pub fn ratio_at(&self, path: &PanePath) -> Option<f32> {
        match node_at(self, path.steps())? {
            PaneNode::Split { ratio, .. } => Some(*ratio),
            PaneNode::Leaf(_) => None,
        }
    }

    /// Where the pane sits in the tree, and `None` when the tree does not hold it.
    pub fn path_of(&self, id: PaneId) -> Option<PanePath> {
        fn walk(node: &PaneNode, id: PaneId, path: &mut PanePath) -> Option<PanePath> {
            match node {
                PaneNode::Leaf(leaf) => {
                    if *leaf == id {
                        Some(path.clone())
                    } else {
                        None
                    }
                }
                PaneNode::Split { a, b, .. } => {
                    path.push(Side::A);
                    let found = walk(a, id, path);
                    path.pop();
                    if found.is_some() {
                        return found;
                    }
                    path.push(Side::B);
                    let found = walk(b, id, path);
                    path.pop();
                    found
                }
            }
        }
        let mut path = PanePath::root();
        walk(self, id, &mut path)
    }

    /// Cut the pane `id` in two, with `new` in the **second** half.
    ///
    /// `false` when the tree does not hold `id`, or when `new` is already in it — a
    /// pane that is in the tree twice is a pane with two rectangles, and the tree
    /// does not answer that.
    ///
    /// **Either half may be cut again**; that is what the tree buys over the chain.
    pub fn split_leaf(&mut self, id: PaneId, axis: SplitAxis, new: PaneId) -> bool {
        if id == new || self.contains(new) {
            return false;
        }
        let Some(path) = self.path_of(id) else {
            return false;
        };
        let Some(node) = node_at_mut(self, path.steps()) else {
            return false;
        };
        *node = PaneNode::split_of(id, axis, new);
        true
    }

    /// Close the pane `id` and answer the pane that takes the focus.
    ///
    /// The **sibling** takes the parent's place: the space the closed pane had is the
    /// sibling's, and the cut that made it is gone with it. `None` when the tree does
    /// not hold the pane, and `None` when it holds **only** that pane — the last pane
    /// of a tab cannot be closed, because a tab never shows an empty pane.
    ///
    /// The answer is the sibling's **first pane in tree order**: without a band the
    /// reading order cannot be computed, and the tree's answer is the structural one.
    pub fn close_leaf(&mut self, id: PaneId) -> Option<PaneId> {
        let path = self.path_of(id)?;
        if path.is_root() {
            return None;
        }
        let parent_path = path.parent()?;
        let side = *path.steps().last()?;
        let sibling = {
            let parent = node_at(self, parent_path.steps())?;
            match parent {
                PaneNode::Split { a, b, .. } => match side {
                    Side::A => (**b).clone(),
                    Side::B => (**a).clone(),
                },
                PaneNode::Leaf(_) => return None,
            }
        };
        let focus = sibling.leaves().first().copied();
        let parent = node_at_mut(self, parent_path.steps())?;
        *parent = sibling;
        focus
    }

    /// Every pane's rectangle, in **tree** order.
    pub fn rects(&self, band: Band) -> Vec<(PaneId, Band)> {
        let mut out = Vec::new();
        collect_rects(self, band, &mut out);
        out
    }

    /// Every divider, in tree order.
    pub fn dividers(&self, band: Band) -> Vec<PaneDivider> {
        let mut out = Vec::new();
        let mut path = PanePath::root();
        collect_dividers(self, band, &mut path, &mut out);
        out
    }

    /// Every pane, in **reading** order: top to bottom, left to right, by the
    /// rectangle.
    ///
    /// The screen's order and not the tree's, because a person reads the screen.
    pub fn leaves_in_reading_order(&self, band: Band) -> Vec<PaneId> {
        let mut indexed: Vec<(usize, PaneId, Band)> = self
            .rects(band)
            .into_iter()
            .enumerate()
            .map(|(i, (id, rect))| (i, id, rect))
            .collect();
        indexed.sort_by(|a, b| {
            let key = |r: &Band| (r.y, r.x);
            key(&a.2)
                .partial_cmp(&key(&b.2))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.0.cmp(&b.0))
        });
        indexed.into_iter().map(|(_, id, _)| id).collect()
    }

    /// The pane **after** `id` in reading order, wrapping round.
    pub fn next(&self, id: PaneId, band: Band) -> Option<PaneId> {
        let order = self.leaves_in_reading_order(band);
        if order.is_empty() {
            return None;
        }
        let i = order.iter().position(|p| *p == id)?;
        Some(order[(i + 1) % order.len()])
    }

    /// The pane **before** `id` in reading order, wrapping round.
    pub fn prev(&self, id: PaneId, band: Band) -> Option<PaneId> {
        let order = self.leaves_in_reading_order(band);
        if order.is_empty() {
            return None;
        }
        let i = order.iter().position(|p| *p == id)?;
        Some(order[(i + order.len() - 1) % order.len()])
    }

    /// Exchange the pane `id` with its neighbour in reading order.
    ///
    /// `forward` is the **next** pane and `false` the **previous** one. The two
    /// panes trade **places**: the pane that was at `id` moves to the neighbour's
    /// rectangle, so the split's ratios do not move and the panes do.
    pub fn swap(&mut self, id: PaneId, forward: bool, band: Band) -> bool {
        let order = self.leaves_in_reading_order(band);
        if order.len() < 2 {
            return false;
        }
        let Some(i) = order.iter().position(|p| *p == id) else {
            return false;
        };
        let j = if forward {
            (i + 1) % order.len()
        } else {
            (i + order.len() - 1) % order.len()
        };
        if i == j {
            return false;
        }
        let (first, second) = (order[i], order[j]);
        let Some(first_path) = self.path_of(first) else {
            return false;
        };
        let Some(second_path) = self.path_of(second) else {
            return false;
        };
        if let Some(node) = node_at_mut(self, first_path.steps()) {
            *node = PaneNode::Leaf(second);
        }
        if let Some(node) = node_at_mut(self, second_path.steps()) {
            *node = PaneNode::Leaf(first);
        }
        true
    }

    /// Turn the pane `id` into **four** panes.
    ///
    /// The panes are `id` (top left), `new[0]` (top right), `new[1]` (bottom left)
    /// and `new[2]` (bottom right), and the two cuts are at the midpoint. `false`
    /// when the tree does not hold `id` or when one of the new panes is already in
    /// it.
    pub fn quad(&mut self, id: PaneId, new: [PaneId; 3]) -> bool {
        if new.contains(&id) || new.iter().any(|n| self.contains(*n)) {
            return false;
        }
        let Some(path) = self.path_of(id) else {
            return false;
        };
        let node = PaneNode::Split {
            axis: SplitAxis::Vertical,
            ratio: HALF_RATIO,
            a: Box::new(PaneNode::Split {
                axis: SplitAxis::Horizontal,
                ratio: HALF_RATIO,
                a: Box::new(PaneNode::Leaf(id)),
                b: Box::new(PaneNode::Leaf(new[1])),
            }),
            b: Box::new(PaneNode::Split {
                axis: SplitAxis::Horizontal,
                ratio: HALF_RATIO,
                a: Box::new(PaneNode::Leaf(new[0])),
                b: Box::new(PaneNode::Leaf(new[2])),
            }),
        };
        let Some(target) = node_at_mut(self, path.steps()) else {
            return false;
        };
        *target = node;
        true
    }

    /// The pane under a point, and `None` when the point is **on a divider**.
    ///
    /// A point on a divider belongs to no pane: it belongs to the cut, and a click
    /// there is a drag of the divider, not a click in a pane.
    pub fn leaf_at(&self, point: (f32, f32), band: Band) -> Option<PaneId> {
        let (x, y) = point;
        if !band_contains(band, x, y) {
            return None;
        }
        for divider in self.dividers(band) {
            if divider_holds(&divider, x, y, DIVIDER_TOLERANCE_PX) {
                return None;
            }
        }
        self.rects(band)
            .into_iter()
            .find(|(_, rect)| band_contains(*rect, x, y))
            .map(|(id, _)| id)
    }

    /// Move a divider to `ratio`, and answer whether there was one to move.
    ///
    /// The ratio is clamped into `0.0..=1.0` — a ratio outside that range is not a
    /// position — and a ratio that is not a number falls back to the midpoint.
    pub fn set_ratio(&mut self, divider: &PaneDivider, ratio: f32) -> bool {
        let Some(node) = node_at_mut(self, divider.path.steps()) else {
            return false;
        };
        match node {
            PaneNode::Split { ratio: r, .. } => {
                *r = if ratio.is_finite() {
                    ratio.clamp(0.0, 1.0)
                } else {
                    HALF_RATIO
                };
                true
            }
            PaneNode::Leaf(_) => false,
        }
    }
}

/// Every pane, in tree order.
fn collect_leaves(node: &PaneNode, out: &mut Vec<PaneId>) {
    match node {
        PaneNode::Leaf(id) => out.push(*id),
        PaneNode::Split { a, b, .. } => {
            collect_leaves(a, out);
            collect_leaves(b, out);
        }
    }
}

/// Every pane's rectangle, in tree order.
fn collect_rects(node: &PaneNode, band: Band, out: &mut Vec<(PaneId, Band)>) {
    match node {
        PaneNode::Leaf(id) => out.push((*id, band)),
        PaneNode::Split { axis, ratio, a, b } => {
            let (first, second) = halves(band, &Split::at_ratio(*axis, *ratio));
            collect_rects(a, first, out);
            collect_rects(b, second, out);
        }
    }
}

/// Every divider, in tree order.
fn collect_dividers(node: &PaneNode, band: Band, path: &mut PanePath, out: &mut Vec<PaneDivider>) {
    if let PaneNode::Split { axis, ratio, a, b } = node {
        let (first, second) = halves(band, &Split::at_ratio(*axis, *ratio));
        let at = match axis {
            SplitAxis::Vertical => first.x + first.w,
            SplitAxis::Horizontal => first.y + first.h,
        };
        out.push(PaneDivider {
            path: path.clone(),
            axis: *axis,
            parent: band,
            at,
        });
        path.push(Side::A);
        collect_dividers(a, first, path, out);
        path.pop();
        path.push(Side::B);
        collect_dividers(b, second, path, out);
        path.pop();
    }
}

/// The node at `path`, if there is one.
fn node_at<'a>(node: &'a PaneNode, path: &[Side]) -> Option<&'a PaneNode> {
    match path.split_first() {
        None => Some(node),
        Some((side, rest)) => match node {
            PaneNode::Leaf(_) => None,
            PaneNode::Split { a, b, .. } => {
                let child = match side {
                    Side::A => a.as_ref(),
                    Side::B => b.as_ref(),
                };
                node_at(child, rest)
            }
        },
    }
}

/// The node at `path`, mutably, if there is one.
fn node_at_mut<'a>(node: &'a mut PaneNode, path: &[Side]) -> Option<&'a mut PaneNode> {
    match path.split_first() {
        None => Some(node),
        Some((side, rest)) => match node {
            PaneNode::Leaf(_) => None,
            PaneNode::Split { a, b, .. } => {
                let child = match side {
                    Side::A => a.as_mut(),
                    Side::B => b.as_mut(),
                };
                node_at_mut(child, rest)
            }
        },
    }
}

/// Whether a point is inside a rectangle — the **upper** edge included and the
/// lower one excluded, so two rectangles that share an edge do not both answer.
fn band_contains(rect: Band, x: f32, y: f32) -> bool {
    x >= rect.x && x < rect.x + rect.w && y >= rect.y && y < rect.y + rect.h
}

/// Whether a point is on the divider's line, within `tolerance` pixels.
fn divider_holds(divider: &PaneDivider, x: f32, y: f32, tolerance: f32) -> bool {
    let tolerance = tolerance.max(0.0);
    match divider.axis {
        SplitAxis::Vertical => {
            (x - divider.at).abs() <= tolerance
                && y >= divider.parent.y
                && y < divider.parent.y + divider.parent.h
        }
        SplitAxis::Horizontal => {
            (y - divider.at).abs() <= tolerance
                && x >= divider.parent.x
                && x < divider.parent.x + divider.parent.w
        }
    }
}
