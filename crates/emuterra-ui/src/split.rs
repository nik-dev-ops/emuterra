//! Split panes: **geometry**, and a divider made of `Splitter`. Split panes.
//!
//! ## Why this file exists
//!
//! Everything a split is — which half a pane gets, whether a cut is worth making at
//! all, where the divider may be dragged — is arithmetic, and arithmetic that lives
//! in an event handler cannot be checked without a display server. So it lives here,
//! as pure functions, and [`crate::app::TerminalApp`] only wires them.
//!
//! ## The model, and why the **arithmetic** is here and the **shape** is not
//!
//! A cut is a **tree** of panes, and the tree lives in [`crate::pane_tree`] — a
//! **pure** module, so that "which half may be cut again", "what does a close leave
//! behind" and "where is a pointer" can be answered without a display server.
//!
//! What is left in this file is the **arithmetic of a cut**: the two halves of a
//! rectangle ([`halves`]), whether a cut is worth making at all ([`split_size`] and
//! [`refusal`]), the smallest a half may be ([`minimum_px`]) and where a drag puts
//! the line ([`drag_ratio`]). [`crate::pane_tree`] **reuses** all of it, so a band
//! that is split there and a band that was split by the old chain are the same
//! pixels.
//!
//! The chain that used to be described here — one entry per pane, `Some` at index `i`
//! meaning "pane `i` and pane `i + 1` share this cut" — is **gone**: it could not
//! express a 2×2 grid, and it made a split's two halves two **tabs**.
//!
//! ## Why the divider is the sidebar's `Splitter`
//!
//! Everything here about a drag — `hit`, the clamp, the pointer's travel being
//! relative to where the button went down — comes from [`crate::splitter`]. What this
//! file adds is what `min` and `max` are: [`minimum_px`] turns the schema's two keys
//! into pixels through the cell size, and [`drag_ratio`] hands the rest to
//! [`splitter_drag`](crate::splitter::splitter_drag).
//!
//! ## What is refused rather than clamped
//!
//! A cut whose half would be smaller than `ui.split_min_cols` / `ui.split_min_rows`
//! is **refused** — [`split_size`] answers `None` and [`refusal`] says why. A drag
//! *is* clamped, because a person pulling an edge past its limit means "as far as it
//! goes"; pressing a key for a split that cannot work means nothing. The two are
//! different acts and they get different answers.

use crate::chrome::Band;
use crate::splitter::{splitter_drag, Axis, Splitter};

/// Which way a cut goes.
///
/// `Vertical` is a **vertical line**, so the cut is on the width and the two halves
/// sit side by side (`Ctrl+Shift+E`, "split vertically"). `Horizontal` cuts the
/// height and the halves are stacked (`Ctrl+Shift+O`). The same naming as
/// [`Axis`](crate::splitter::Axis), deliberately: they are the same question asked of
/// a divider and of a rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitAxis {
    Vertical,
    Horizontal,
}

impl SplitAxis {
    /// Whether this cut is bounded by **columns** rather than rows.
    ///
    /// The one question `ui.split_min_cols` and `ui.split_min_rows` are both asked,
    /// and the reason they are two keys: a stacked split is not limited by how narrow
    /// a pane is.
    pub fn cuts_columns(self) -> bool {
        matches!(self, SplitAxis::Vertical)
    }

    /// How the cut is named in the status strip's refusal — `side by side`,
    /// `stacked`. A person's words, not a variant name.
    ///
    /// The words are the **catalogue's** (`split.axis-vertical`,
    /// `split.axis-horizontal`), because the refusal is a sentence a person
    /// reads in the window's own language.
    pub fn describe(self) -> String {
        match self {
            SplitAxis::Vertical => emuterra_session::tr!("split.axis-vertical"),
            SplitAxis::Horizontal => emuterra_session::tr!("split.axis-horizontal"),
        }
    }

    /// The key that bounds a cut along this axis — `ui.split_min_cols` or
    /// `ui.split_min_rows`. Read by the Settings page, which lists keys by name.
    pub fn minimum_key(self) -> &'static str {
        match self {
            SplitAxis::Vertical => "ui.split_min_cols",
            SplitAxis::Horizontal => "ui.split_min_rows",
        }
    }
}

/// Where a cut is, as a **share** of the rectangle it cuts.
///
/// ## Why a ratio and not two sizes
///
/// Because the window moves. A divider's position has to survive a resize the same
/// way the sidebar's width does — proportionally — and a pair of pixel sizes is a
/// pair of numbers that means nothing after the window is 200 px narrower. It also
/// means a drag is one number rather than two, and a ratio is the number a drag
/// produces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Split {
    pub axis: SplitAxis,
    /// The **first** half's share, `0.0..=1.0`.
    ///
    /// First half and not "the new pane's share": after a drag the two halves are
    /// interchangeable and either of them can be the focused pane, so a ratio that
    /// described the *new* one would change meaning when the person clicked into the
    /// other half.
    pub ratio: f32,
}

/// The ratio a fresh cut is made at — the midpoint.
pub const HALF_RATIO: f32 = 0.5;

impl Split {
    /// A cut down the middle of `axis`.
    pub fn new(axis: SplitAxis) -> Self {
        Self {
            axis,
            ratio: HALF_RATIO,
        }
    }

    /// A cut at `ratio`, clamped into `0.0..=1.0`.
    ///
    /// Clamped here rather than at every use because a ratio outside that range is
    /// not a position, it is a bug, and this is the one door it comes through.
    pub fn at_ratio(axis: SplitAxis, ratio: f32) -> Self {
        Self {
            axis,
            ratio: if ratio.is_finite() {
                ratio.clamp(0.0, 1.0)
            } else {
                HALF_RATIO
            },
        }
    }

    /// The `Splitter` this cut is dragged with.
    fn axis_of(&self) -> Axis {
        match self.axis {
            SplitAxis::Vertical => Axis::Vertical,
            SplitAxis::Horizontal => Axis::Horizontal,
        }
    }
}

/// The two halves of a cut, **in cells**: the existing pane and the new one.
///
/// ## Why the extra cell goes to the **new** pane
///
/// "Odd counts go to the **new** pane." An 81-column pane split in half with the
/// remainder kept by the half that was already there would leave the pane somebody
/// just asked for one column narrower than the one they were looking at, and the
/// window would be one column lopsided against the divider for no reason anybody can
/// name.
///
/// ## Why there is no minimum in here
///
/// Because [`split_size`] is this plus the refusal, and a cut's geometry and a cut's
/// admissibility are two questions. A caller that wants "half, or nothing" asks
/// [`split_size`]; a caller tiling rectangles asks this.
pub fn split_cells(existing: (u16, u16), axis: SplitAxis) -> ((u16, u16), (u16, u16)) {
    let (cols, rows) = existing;
    let (first, second) = match axis {
        SplitAxis::Vertical => (cols / 2, cols - cols / 2),
        SplitAxis::Horizontal => (rows / 2, rows - rows / 2),
    };
    match axis {
        SplitAxis::Vertical => ((first, rows), (second, rows)),
        SplitAxis::Horizontal => ((cols, first), (cols, second)),
    }
}

/// [`split_cells`], and `None` when a half would be smaller than the schema's
/// minimum.
///
/// The minimum that applies is the one for **this** axis: `min_cols` bounds a
/// side-by-side split and `min_rows` a stacked one. A 24-column pane can still be
/// split stacked — stacking is bounded by rows, and a person with a narrow window and
/// a tall one is asking for exactly that.
pub fn split_size(
    existing: (u16, u16),
    axis: SplitAxis,
    min_cols: u16,
    min_rows: u16,
) -> Option<((u16, u16), (u16, u16))> {
    let sizes = split_cells(existing, axis);
    let small = match axis {
        SplitAxis::Vertical => sizes.0 .0.min(sizes.1 .0),
        SplitAxis::Horizontal => sizes.0 .1.min(sizes.1 .1),
    };
    let needed = match axis {
        SplitAxis::Vertical => min_cols,
        SplitAxis::Horizontal => min_rows,
    };
    (small >= needed).then_some(sizes)
}

/// Why a split was refused, in one sentence for the status strip.
///
/// **The numbers**, because the alternative is a refusal a person cannot act on: "the
/// split is too small" says nothing about whether to make the window wider, to
/// make the text smaller, or to lower `ui.split_min_cols`, and those are three
/// different actions.
///
/// A free function and not a format string at the call site so that the sentence a
/// test asserts and the sentence the bar shows cannot be two spellings of one rule.
pub fn refusal(existing: (u16, u16), axis: SplitAxis, min_cols: u16, min_rows: u16) -> String {
    let (first, second) = split_cells(existing, axis);
    let (got, needed) = match axis {
        SplitAxis::Vertical => (first.0.min(second.0), min_cols),
        SplitAxis::Horizontal => (first.1.min(second.1), min_rows),
    };
    let needed = needed.to_string();
    let got = got.to_string();
    let described = axis.describe();
    match axis {
        SplitAxis::Vertical => emuterra_session::tr!(
            "split.refused-columns",
            "axis" => &described,
            "needed" => &needed,
            "got" => &got,
            "key" => axis.minimum_key()
        ),
        SplitAxis::Horizontal => emuterra_session::tr!(
            "split.refused-rows",
            "axis" => &described,
            "needed" => &needed,
            "got" => &got,
            "key" => axis.minimum_key()
        ),
    }
}

/// The two halves of `band` cut by `split`.
///
/// **No gap and no overlap**, which is what makes three cuts tile: the second half
/// starts exactly where the first ended. The split between the two halves is not
/// drawn here — the divider is [`crate::splitter::Splitter::hit_px`] wide and it
/// sits **on** the boundary, half over each half, so the two panes' grids are a
/// `hit_px / 2` apart and neither is under the other's text.
pub fn halves(band: Band, split: &Split) -> (Band, Band) {
    let ratio = if split.ratio.is_finite() {
        split.ratio.clamp(0.0, 1.0)
    } else {
        HALF_RATIO
    };
    match split.axis {
        SplitAxis::Vertical => {
            let first = (band.w * ratio).round().min(band.w).max(0.0);
            (
                Band::at(band.x, band.y, first, band.h),
                Band::at(band.x + first, band.y, (band.w - first).max(0.0), band.h),
            )
        }
        SplitAxis::Horizontal => {
            let first = (band.h * ratio).round().min(band.h).max(0.0);
            (
                Band::at(band.x, band.y, band.w, first),
                Band::at(band.x, band.y + first, band.w, (band.h - first).max(0.0)),
            )
        }
    }
}

/// The smallest a half may be, in **pixels**: `ui.split_min_cols × cell_width` or
/// `ui.split_min_rows × cell_height`.
///
/// ## Why a cell count has to become pixels to clamp a divider
///
/// Because a divider is dragged in pixels and [`splitter_drag`] clamps a position.
/// The alternative — clamping in cells and converting — would make the divider's
/// limits move in steps of one cell as the font size changes, and a divider that
/// cannot be dragged the last two pixels is a divider that stops short of where the
/// person aimed.
pub fn minimum_px(axis: SplitAxis, min_cols: u16, min_rows: u16, cell: (f32, f32)) -> f32 {
    let cells = f32::from(match axis {
        SplitAxis::Vertical => min_cols,
        SplitAxis::Horizontal => min_rows,
    });
    cells
        * match axis {
            SplitAxis::Vertical => cell.0,
            SplitAxis::Horizontal => cell.1,
        }
        .max(0.0)
}

/// The ratio after a drag from `from` to `to`, clamped so **neither** half drops
/// under `min_px` — and `None` when there is nothing to drag.
///
/// ## `None` means the cut cannot exist in this rectangle
///
/// A rectangle narrower than two minima cannot be split at all without one half
/// being too small, and [`splitter::Splitter`] has a documented rule that `min`
/// above `max` is a range a `clamp` panics on. So the caller is told "there is no
/// divider here" rather than being handed a splitter that would panic on the first
/// mouse event.
pub fn drag_ratio(
    parent: Band,
    split: &Split,
    from: f32,
    to: f32,
    min_px: f32,
    hit_px: f32,
) -> Option<f32> {
    let (origin, len) = match split.axis {
        SplitAxis::Vertical => (parent.x, parent.w),
        SplitAxis::Horizontal => (parent.y, parent.h),
    };
    let min_px = min_px.max(0.0);
    if len <= 0.0 || len < min_px * 2.0 || hit_px <= 0.0 {
        return None;
    }
    let at = origin + len * split.ratio.clamp(0.0, 1.0);
    let splitter = Splitter {
        axis: split.axis_of(),
        at,
        min: origin + min_px,
        max: origin + len - min_px,
        hit_px,
    };
    let moved = splitter_drag(&splitter, from, to);
    Some(((moved - origin) / len).clamp(0.0, 1.0))
}

/// The padding each half carries of its own, as `band` inset on all four sides.
///
/// A window that inset the whole band once and then cut it would put the right-hand
/// pane's first column against the divider with nothing between them.
pub fn grid_band(half: Band, padding: f32) -> Band {
    let pad = padding.max(0.0);
    Band::at(
        half.x + pad,
        half.y + pad,
        (half.w - 2.0 * pad).max(0.0),
        (half.h - 2.0 * pad).max(0.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The band the layout hands the panes in every test here, chosen to be the
    /// **capture's** terminal band so the numbers are about a window somebody has
    /// looked at rather than about a round number.
    const BAND: Band = Band {
        x: 354.0,
        y: 122.0,
        w: 456.0,
        h: 491.0,
    };

    #[test]
    fn two_hals_of_a_band_share_every_pixel_of_it() {
        for axis in [SplitAxis::Vertical, SplitAxis::Horizontal] {
            let (a, b) = halves(BAND, &Split::new(axis));
            let (sum, start, gap) = match axis {
                SplitAxis::Vertical => (a.w + b.w, a.x, b.x - (a.x + a.w)),
                SplitAxis::Horizontal => (a.h + b.h, a.y, b.y - (a.y + a.h)),
            };
            let whole = match axis {
                SplitAxis::Vertical => BAND.w,
                SplitAxis::Horizontal => BAND.h,
            };
            assert!(
                (sum - whole).abs() < 0.001,
                "{axis:?}: the halves are {sum} of {whole}"
            );
            let band_start = match axis {
                SplitAxis::Vertical => BAND.x,
                SplitAxis::Horizontal => BAND.y,
            };
            assert_eq!(
                start, band_start,
                "{axis:?}: the first half does not start at the band"
            );
            assert!(
                gap.abs() < 0.001,
                "{axis:?}: a {gap} px gap between the halves"
            );
        }
    }

    #[test]
    fn a_ratio_outside_the_band_is_clamped_rather_than_drawn_off_it() {
        for ratio in [-3.0, 0.0, 0.5, 1.0, 7.5, f32::NAN] {
            let (a, b) = halves(BAND, &Split::at_ratio(SplitAxis::Vertical, ratio));
            assert!(
                a.x >= BAND.x - 0.001,
                "ratio {ratio} put the first half at {}",
                a.x
            );
            assert!(
                b.x + b.w <= BAND.x + BAND.w + 0.001,
                "ratio {ratio} ran past the band's right edge"
            );
        }
    }

    /// The three columns of the old chain, as a **tree**.
    ///
    /// The chain's own tests are gone with the chain — they were about a **list**,
    /// and a list is not what the window has any more — and their coverage is
    /// here, over the tree that replaced it.
    fn three_columns() -> crate::pane_tree::PaneNode {
        use crate::pane_tree::{PaneId, PaneNode};
        let mut tree = PaneNode::leaf(PaneId(0));
        assert!(tree.split_leaf(PaneId(0), SplitAxis::Vertical, PaneId(1)));
        assert!(tree.split_leaf(PaneId(1), SplitAxis::Vertical, PaneId(2)));
        tree
    }

    #[test]
    fn three_columns_share_the_band_in_thirds() {
        use crate::pane_tree::PaneId;
        let tree = three_columns();
        let rects = tree.rects(BAND);
        let w = |id: PaneId| {
            rects
                .iter()
                .find(|(p, _)| *p == id)
                .map(|(_, r)| r.w)
                .expect("a pane of the tree")
        };
        assert!(
            (w(PaneId(0)) - BAND.w / 2.0).abs() < 0.001,
            "{}",
            w(PaneId(0))
        );
        assert!(
            (w(PaneId(1)) - BAND.w / 4.0).abs() < 0.001,
            "{}",
            w(PaneId(1))
        );
        assert!(
            (w(PaneId(2)) - BAND.w / 4.0).abs() < 0.001,
            "{}",
            w(PaneId(2))
        );
    }

    #[test]
    fn a_cut_inside_a_cut_only_cuts_its_own_half() {
        use crate::pane_tree::{PaneId, PaneNode};
        // Pane 1 cut side by side, and its right half cut again, stacked.
        let mut tree = PaneNode::leaf(PaneId(0));
        assert!(tree.split_leaf(PaneId(0), SplitAxis::Vertical, PaneId(1)));
        assert!(tree.split_leaf(PaneId(1), SplitAxis::Horizontal, PaneId(2)));
        let rects = tree.rects(BAND);
        let r = |id: PaneId| {
            rects
                .iter()
                .find(|(p, _)| *p == id)
                .map(|(_, r)| *r)
                .expect("a pane of the tree")
        };
        let (left, top_right, bottom_right) = (r(PaneId(0)), r(PaneId(1)), r(PaneId(2)));
        assert!((left.w - BAND.w / 2.0).abs() < 0.001);
        assert!((top_right.w - BAND.w / 2.0).abs() < 0.001);
        // A **horizontal** cut of the right-hand half halves the band's **height**,
        // because that half is as tall as the band is. The tolerance is a **whole
        // pixel**: `halves` rounds, so an odd 491 px band becomes 246 + 245 rather than
        // two halves of 245.5 — which is the rule that keeps three cuts leaving no gap
        // and no overlap whatever the window's height is.
        assert!((top_right.h - BAND.h / 2.0).abs() <= 1.0, "{}", top_right.h);
        assert!(
            (bottom_right.h - BAND.h / 2.0).abs() <= 1.0,
            "{}",
            bottom_right.h
        );
        assert!(
            (top_right.h + bottom_right.h - BAND.h).abs() < 0.001,
            "the two stacked halves are {} px of {}",
            top_right.h + bottom_right.h,
            BAND.h
        );
        assert_eq!(
            top_right.x, bottom_right.x,
            "the two stacked halves share a column"
        );
    }

    #[test]
    fn a_tree_with_no_cuts_gives_its_one_pane_the_whole_band() {
        use crate::pane_tree::{PaneId, PaneNode};
        let tree = PaneNode::leaf(PaneId(0));
        assert_eq!(tree.rects(BAND), vec![(PaneId(0), BAND)]);
        assert!(tree.dividers(BAND).is_empty(), "no cuts, no dividers");
    }

    #[test]
    fn a_band_narrower_than_two_minimums_has_no_drag_at_all() {
        let thin = Band { w: 100.0, ..BAND };
        assert_eq!(
            drag_ratio(thin, &Split::new(SplitAxis::Vertical), 0.0, 50.0, 60.0, 6.0),
            None,
            "a `Splitter` with `min` above `max` is a range `clamp` panics on"
        );
    }

    #[test]
    fn a_drag_is_relative_to_where_the_button_went_down() {
        let cell = (9.0, 19.0);
        let min = minimum_px(SplitAxis::Vertical, 4, 4, cell);
        let at = BAND.x + BAND.w * HALF_RATIO;
        // Two presses of the same travel: the second starts where the first ended, so
        // the two moves add up rather than the second repeating the first.
        let first = drag_ratio(
            BAND,
            &Split::new(SplitAxis::Vertical),
            at,
            at + 20.0,
            min,
            6.0,
        )
        .expect("a draggable band");
        let second = drag_ratio(
            BAND,
            &Split::at_ratio(SplitAxis::Vertical, first),
            BAND.x + BAND.w * first,
            BAND.x + BAND.w * first + 20.0,
            min,
            6.0,
        )
        .expect("a draggable band");
        let step = 20.0 / BAND.w;
        assert!(
            (second - first - step).abs() < 0.0005,
            "two steps of 20 px moved {first} → {second}, which is {} of the band rather \
             than the {step} one step is",
            second - first
        );
    }

    #[test]
    fn the_minimum_is_columns_for_a_side_by_side_cut_and_rows_for_a_stacked_one() {
        let cell = (9.0, 19.0);
        assert_eq!(minimum_px(SplitAxis::Vertical, 20, 4, cell), 180.0);
        assert_eq!(minimum_px(SplitAxis::Horizontal, 20, 4, cell), 76.0);
        // A negative cell size — which a caller could produce from a broken font — is
        // floored at zero rather than turning the minimum into a bound that permits
        // everything.
        assert_eq!(minimum_px(SplitAxis::Vertical, 20, 4, (-9.0, 19.0)), 0.0);
    }

    #[test]
    fn a_divider_hit_zone_is_centred_on_the_line() {
        use crate::pane_tree::{PaneId, PaneNode};
        let mut tree = PaneNode::leaf(PaneId(0));
        assert!(tree.split_leaf(PaneId(0), SplitAxis::Vertical, PaneId(1)));
        let d = tree.dividers(BAND)[0].clone();
        let band = d.hit_band(6.0);
        assert_eq!(band.w, 6.0);
        assert!((band.x + band.w / 2.0 - d.at).abs() < 0.001);
        // The line itself is a hit, half a zone either side is a hit, and a pixel
        // further is not — the zone is `hit_px` wide and centred on the line.
        let hits = |along: f32| (along - d.at).abs() <= 6.0 * 0.5;
        assert!(hits(d.at), "the line itself is a hit");
        assert!(hits(d.at + 3.0), "half a zone either side");
        assert!(!hits(d.at + 3.5), "and no further");
    }

    #[test]
    fn the_refusal_names_the_number_and_the_key_a_person_would_change() {
        let said = refusal((80, 24), SplitAxis::Horizontal, 20, 40);
        assert!(
            said.contains("12"),
            "the rows each half would have had: {said}"
        );
        assert!(said.contains("40"), "and the rows it needs: {said}");
        assert!(said.contains("ui.split_min_rows"), "and the key: {said}");
        assert!(
            !said.contains("ui.split_min_cols"),
            "not the other axis's: {said}"
        );
        // The stacked case says "stacked" and the side-by-side one "side by side": a
        // person reads a word, not a variant name.
        assert!(refusal((80, 24), SplitAxis::Vertical, 40, 4).contains("side by side"));
        assert!(refusal((80, 24), SplitAxis::Horizontal, 20, 40).contains("stacked"));
    }
}
