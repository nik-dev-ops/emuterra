//! Damage tracking: which part of the screen changed since the last frame.
//!
//! ## What this is for
//!
//! After every `Terminal::advance()` the renderer has to draw the screen again. Drawn **whole**, a
//! full-screen repaint of a 4 KiB screen at 60 Hz is the one thing a terminal emulator must not do:
//! the cost grows with the screen and not with the output. So the grid says *what changed* and the
//! renderer draws only that. The renderer is **not** in this crate — it has no idea what a window
//! is; everything here is a value.
//!
//! ## The four shapes and why there are exactly four
//!
//! | Shape | The real situation |
//! |-------|--------------------|
//! | `None` | nothing was written; there is no frame to draw |
//! | `Rect` | one or more writes/erases — one scissor rectangle is enough |
//! | `Lines` | a scroll: **whole lines moved**, so the renderer changes one uniform instead of redrawing |
//! | `Full` | the screen was replaced wholesale (`RIS`, a resize, `ED 2`, the alternate screen) — or two shapes could not be combined |
//!
//! There is deliberately **no list of rectangles**. A list would be the most
//! precise answer and the most expensive one: a shell printing a progress bar
//! produces hundreds of rectangles per frame, and the union bounding box of a
//! screen-wide write and a single-cell write is the whole screen anyway.
//!
//! ## The rule that decides "combine" or "`Full`"
//!
//! Two rectangles combine into their bounding box. A line span and a rectangle
//! combine **only** when the rectangle lies on the spanned rows — whole lines
//! already cover everything between their left and right edge. Otherwise the two
//! shapes cannot be expressed as one, and the answer is `Full`.
//!
//! That direction of imprecision is deliberate and is the whole safety argument:
//! a region that is **too large** costs a few wasted draw calls, a region that
//! is **too small** leaves a stale cell on the screen forever. So every merge
//! here may over-report and never under-report. `tests/damage.rs` asserts this
//! property case by case, including the one that turns a scroll plus a distant
//! write into `Full`.
//!
//! ## Coordinates
//!
//! `Rect` is `[x0,y0)-(x1,y1)` in cells — `x1`/`y1` **exclusive**, so a full
//! screen of `cols` x `rows` is `Rect { x0: 0, y0: 0, x1: cols, y1: rows }` and
//! two rectangles that only touch (`x1 == o.x0`) do **not** intersect. Row 0 is
//! the top row, exactly as in `Grid` and in `Snapshot`; this crate has no row 0
//! at the bottom anywhere.
//!
//! A precondition of the "rectangle inside a span" rule: a `Rect` lives inside
//! the window (`x1 <= cols`). `Grid` clamps every rectangle it records, so this
//! holds for every value that comes out of the grid.

/// A rectangle of cells, `[x0,y0)-(x1,y1)` — `x1`/`y1` exclusive.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub struct Rect {
    pub x0: u16,
    pub y0: u16,
    /// Exclusive: the first column **after** the rectangle.
    pub x1: u16,
    /// Exclusive: the first row **after** the rectangle.
    pub y1: u16,
}

impl Rect {
    /// A rectangle from two opposite corners, the far one exclusive.
    pub fn new(x0: u16, y0: u16, x1: u16, y1: u16) -> Self {
        Rect { x0, y0, x1, y1 }
    }

    /// The whole screen of `cols` x `rows` cells.
    pub fn full(cols: u16, rows: u16) -> Self {
        Rect {
            x0: 0,
            y0: 0,
            x1: cols,
            y1: rows,
        }
    }

    /// The whole of rows `y0..y1` at a width of `cols` cells — a line span
    /// written as a rectangle, for a caller that wants to clip rather than to
    /// scroll.
    pub fn line_span(y0: u16, y1: u16, cols: u16) -> Self {
        Rect {
            x0: 0,
            y0,
            x1: cols,
            y1,
        }
    }

    /// No cells at all — an empty span, or a zero-width rectangle.
    pub fn is_empty(&self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }

    /// Whether the two rectangles share at least one cell.
    pub fn intersects(&self, o: &Rect) -> bool {
        self.x0 < o.x1 && o.x0 < self.x1 && self.y0 < o.y1 && o.y0 < self.y1
    }

    /// The smallest rectangle containing both.
    pub fn union(&self, o: &Rect) -> Rect {
        Rect {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }

    /// Whether every row of the rectangle is inside the line span `from..to`.
    ///
    /// The half-open comparison matters: a rectangle on rows `from..to` is
    /// covered by whole lines `from..to`, and one that starts at row `to` is
    /// not.
    fn rows_within(&self, from: usize, to: usize) -> bool {
        self.y0 as usize >= from && (self.y1 as usize) <= to
    }
}

/// What changed since the region was last taken.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DamageRegion {
    /// Nothing changed.
    #[default]
    None,
    /// A rectangle of cells, `[x0,y0)-(x1,y1)`.
    Rect(Rect),
    /// Whole rows `from..to` moved — a scroll.
    Lines { from: usize, to: usize },
    /// Whole rows `from..to` changed in place, without scrolling the grid.
    Rows { from: usize, to: usize },
    /// The whole screen has to be drawn again.
    Full,
}

impl DamageRegion {
    /// Whether there is nothing to draw.
    pub fn is_empty(&self) -> bool {
        match self {
            DamageRegion::None => true,
            DamageRegion::Rect(r) => r.is_empty(),
            DamageRegion::Lines { from, to } => to <= from,
            DamageRegion::Rows { from, to } => to <= from,
            DamageRegion::Full => false,
        }
    }

    /// Adds `other` to the region, keeping one region.
    ///
    /// The result always **contains** what was there and what was added: it may
    /// be larger (a bounding box, or `Full` when the shapes do not combine),
    /// never smaller. An empty `other` — an empty rectangle, an empty span —
    /// changes nothing, so an operation that touched no cell cannot widen the
    /// region.
    pub fn merge(&mut self, other: &DamageRegion) {
        if other.is_empty() {
            return;
        }
        match self {
            DamageRegion::Full => {}
            DamageRegion::None => *self = *other,
            DamageRegion::Rect(mine) => match other {
                DamageRegion::Full => *self = DamageRegion::Full,
                DamageRegion::None => {}
                DamageRegion::Rect(theirs) => *mine = mine.union(theirs),
                DamageRegion::Lines { from, to } => {
                    *self = if mine.rows_within(*from, *to) {
                        DamageRegion::Lines {
                            from: *from,
                            to: *to,
                        }
                    } else {
                        DamageRegion::Full
                    };
                }
                DamageRegion::Rows { from, to } => {
                    *self = if mine.rows_within(*from, *to) {
                        DamageRegion::Rows {
                            from: *from,
                            to: *to,
                        }
                    } else {
                        DamageRegion::Full
                    };
                }
            },
            DamageRegion::Lines {
                from: my_from,
                to: my_to,
            } => match other {
                DamageRegion::Full => *self = DamageRegion::Full,
                DamageRegion::None => {}
                DamageRegion::Rows { .. } => *self = DamageRegion::Full,
                DamageRegion::Rect(theirs) => {
                    *self = if theirs.rows_within(*my_from, *my_to) {
                        DamageRegion::Lines {
                            from: *my_from,
                            to: *my_to,
                        }
                    } else {
                        DamageRegion::Full
                    };
                }
                // A scroll resets the damage to the span it moved: the rows
                // below a second scroll widen that span rather than starting a
                // new region.
                DamageRegion::Lines { from, to } => {
                    *my_from = (*my_from).min(*from);
                    *my_to = (*my_to).max(*to);
                }
            },
            DamageRegion::Rows {
                from: my_from,
                to: my_to,
            } => match other {
                DamageRegion::Full | DamageRegion::Lines { .. } => *self = DamageRegion::Full,
                DamageRegion::None => {}
                DamageRegion::Rect(theirs) => {
                    *self = if theirs.rows_within(*my_from, *my_to) {
                        DamageRegion::Rows {
                            from: *my_from,
                            to: *my_to,
                        }
                    } else {
                        DamageRegion::Full
                    };
                }
                DamageRegion::Rows { from, to } => {
                    *my_from = (*my_from).min(*from);
                    *my_to = (*my_to).max(*to);
                }
            },
        }
    }
}

/// The accumulator behind `Grid::damage`, usable on its own.
///
/// `Grid` holds a `DamageRegion` directly (it is one grid and one frame at a
/// time), so this type is for a caller that accumulates damage **without** a
/// grid in hand: a parser feeding cells in bulk, a renderer coalescing several
/// frames, a test. It is the same rule as `DamageRegion::merge`, in a value.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct DamageTracker {
    region: DamageRegion,
}

impl DamageTracker {
    /// A tracker that has recorded nothing.
    pub fn new() -> Self {
        DamageTracker {
            region: DamageRegion::None,
        }
    }

    /// Everything has to be drawn again.
    pub fn mark_full(&mut self) {
        self.region = DamageRegion::Full;
    }

    /// A rectangle of cells changed.
    pub fn mark_rect(&mut self, r: Rect) {
        self.region.merge(&DamageRegion::Rect(r));
    }

    /// The whole rows `from..to` moved — a scroll.
    pub fn mark_lines(&mut self, from: usize, to: usize) {
        self.region.merge(&DamageRegion::Lines { from, to });
    }

    /// Whole rows `from..to` changed without moving; unlike `mark_lines`, this
    /// can be rendered incrementally because no row's previous contents moved.
    pub fn mark_changed_rows(&mut self, from: usize, to: usize) {
        self.region.merge(&DamageRegion::Rows { from, to });
    }

    /// What has changed so far, and resets the tracker to `None`.
    ///
    /// Taking is the only way the region leaves the tracker: a renderer that
    /// reads it without taking it would draw the same frame on every refresh.
    pub fn take(&mut self) -> DamageRegion {
        std::mem::take(&mut self.region)
    }
}
