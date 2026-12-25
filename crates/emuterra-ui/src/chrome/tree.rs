use super::*;

pub use emuterra_viewmodel::tree::*;

/// The sidebar's right edge as a drag handle, or `None` when there is nothing to drag.
///
/// ## Why this is a function on the layout and not a field
///
/// The edge's position is [`Layout`]'s arithmetic and its bounds are [`ChromeConfig`]'s
/// settings, so a `Splitter` that the application built for itself would be a **second**
/// answer to "where is the edge" — exactly the duplication [`HitMap`] exists to prevent,
/// and the one that shows up as a window whose drag handle is 4 px from the line that is
/// drawn.
///
/// ## `None` is a state, not an error
///
/// A **collapsed** sidebar has no edge, and a window too narrow to hold one has none either
/// (`a_window_too_narrow_collapses_the_sidebar_instead_of_the_grid`). Both are drawable
/// states, and both mean the same thing to a drag: there is nothing here to move.
///
/// ## The coordinates
///
/// Everything is an **`x` in window pixels** — `Axis::Vertical` is a vertical line, and its
/// `min`/`max` are the edges a zero-width and a maximally-wide sidebar would have. The
/// caller turns the result back into a width by subtracting [`Layout::sidebar`]'s own `x`,
/// which is the strip of side tabs.
pub fn splitter_of(l: &Layout, cfg: &ChromeConfig) -> Option<crate::splitter::Splitter> {
    splitter_at(l, cfg, l.sidebar.w)
}

/// [`splitter_of`] with the sidebar at `width` rather than at the layout's own.
///
/// ## Why a drag needs this, and what it looks like without it
///
/// A drag is **relative to where it began**: [`crate::splitter::splitter_drag`] moves the
/// edge `at` by the pointer's own travel. So `at` has to be the edge as it was when the
/// button went down. Rebuilding the splitter from the **current** layout instead makes
/// every step re-add the previous step, and the edge runs away: with a pointer moving one
/// pixel per event the sidebar moves two, then three — an edge that slides out from under
/// the pointer and a drag a person cannot finish.
///
/// It is measured, not argued. `tests/splitter.rs::a_drag_that_crosses_no_cell_boundary_\
/// sends_no_resize` is the test that found it: three steps of a third of a cell were asked
/// for and three quarters of a cell arrived.
pub fn splitter_at(
    l: &Layout,
    cfg: &ChromeConfig,
    width: f32,
) -> Option<crate::splitter::Splitter> {
    if l.sidebar.is_empty() || l.splitter.is_empty() {
        return None;
    }
    let (min_w, max_w) = crate::splitter::sidebar_limits(
        l.window.w,
        cfg.sidebar_width_min,
        cfg.sidebar_width_max,
        cfg.sidebar_max_fraction,
    );
    Some(crate::splitter::Splitter {
        axis: crate::splitter::Axis::Vertical,
        at: l.sidebar.x + width,
        min: l.sidebar.x + min_w,
        max: l.sidebar.x + max_w,
        hit_px: cfg.splitter_hit_px,
    })
}

/// The greatest scroll that still shows something, in pixels.
///
/// Zero when everything fits, which is what makes the wheel handler do nothing in a
/// window whose tree fits — a scroll event that scrolls nothing is not an error, and
/// treating it as one is how a window ends up scrolling a tree that cannot scroll.
///
/// `pitch` is the distance between the rows' tops and `band` the height of one row
/// ([`ChromeConfig::tree_row_pitch`] and [`ChromeConfig::tree_row_height`]): the last
/// row's bottom is at `(rows - 1) * pitch + band`, and the scroll that brings it to
/// the sidebar's foot is that minus the height. They are two numbers because the
/// comfortable density leaves a gap between the bands; in the packed densities `pitch
/// == band` and the answer is what it always was.
pub fn max_tree_scroll(rows: usize, pitch: f32, band: f32, sidebar_height: f32) -> f32 {
    let extent = (rows as f32 - 1.0).max(0.0) * pitch + if rows == 0 { 0.0 } else { band };
    (extent - sidebar_height).max(0.0)
}

// ---------------------------------------------------------------------------
// L9: what one row of the session tree looks like (F8)
// ---------------------------------------------------------------------------

/// The marks of one tree row, placed in the sidebar: the twisty, the picture, the label.
///
/// ## The vocabulary measures; this function places
///
/// The sizes and the order come from [`crate::widgets::tree`] — the twisty's side (the
/// line on the grid, never taller than the row), the icon's box, the gap between them and
/// the label's start — and this function only moves them onto the row: the selection bar's
/// width (floored at one `ui.spacing_unit`) in from the sidebar's left edge,
/// `depth × ui.tree_indent` further for a nested row, and centred in the row's own band.
/// There is no second row metric: the painter, the hit map and the dot all ask here.
///
/// ## Why the margin is the selection bar's, with one unit as its floor
///
/// The selected row's bar is drawn at that edge, **beside** the row's plate
/// ([`row_look_colours`]), and a twisty painted over it would paint out the mark that
/// says the row is selected. The bar's width is [`selection_bar_px`] — `ui.focus_ring_px`
/// while the focus ring is on, and the design's line otherwise — so the margin is that
/// width, floored at one `ui.spacing_unit`: with `ui.focus_ring_px` at its 8 px maximum
/// the bar is two units wide, and a margin of one would put the triangle 4 px inside it.
///
/// ## Why the picture is clamped to the row
///
/// `ui.tree_icon_px` is 18 px and the dense tree's row is 12 (`ui.tree_row_height`
/// through the density's ladder). An 18 px picture centred in a 12 px row hangs 3 px over
/// the row above and 3 px over the row below, and pictures are drawn **after** every
/// rectangle, so neighbouring rows' pictures are drawn over each other. The picture is
/// therefore the smaller of the schema's icon and the row, centred in the reply's box:
/// a picture is never taller than the row it belongs to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreeMarks {
    /// The twisty — the triangle that says whether a folder is open.
    ///
    /// A **folder's** band and the folder row's hit: a person aims at the triangle. The
    /// band is the full `side × side` for **every** row; it is the painter and the hit map
    /// that skip it on a row that is not a folder, and it is the band being **reserved**
    /// that lines the pictures of a column up whether a triangle is drawn in it or not.
    pub twisty: Band,
    /// The row's **picture** — the kind's icon or the host's own, clamped to the row.
    pub icon: Band,
    /// Where the row's label starts, one spacing unit past the **box** the picture sits
    /// in, so the labels of a column line up in every density.
    pub label_x: f32,
}

/// Places one tree row's marks in the sidebar: `y` and `row_h` are the row's own band.
pub fn tree_marks(
    m: &Measurer,
    cfg: &ChromeConfig,
    l: &Layout,
    row: &TreeRow,
    y: f32,
    row_h: f32,
) -> TreeMarks {
    let marks = crate::widgets::tree(m, cfg, row_h);
    let inset = selection_bar_px(cfg).max(cfg.units(1.0));
    let x = l.sidebar.x + inset + f32::from(row.depth) * cfg.tree_indent;
    let twisty = centred(&marks.twisty, x, y, row_h);
    let boxed = centred(&marks.icon, x + marks.icon.x, y, row_h);
    // The picture inside its box, clamped to the row (see this type's own doc). Centred,
    // because the box is on the grid and the picture is never narrower than it.
    let side = boxed.w.min(row_h).max(0.0);
    TreeMarks {
        twisty,
        icon: Band::at(
            boxed.x + (boxed.w - side) * 0.5,
            boxed.y + (boxed.h - side) * 0.5,
            side,
            side,
        ),
        label_x: x + marks.label_x,
    }
}

/// `mark` moved to `x`, centred vertically in a `row_h` band at `y`.
pub(super) fn centred(mark: &Band, x: f32, y: f32, row_h: f32) -> Band {
    Band::at(x, y + (row_h - mark.h) * 0.5, mark.w, mark.h)
}

/// The side of a **badge** picture in a tree row: `ui.tree_icon_px`, clamped to the row.
///
/// ## The badges' metric, not the row's icon
///
/// The icon's box is the vocabulary's ([`crate::widgets::Tree::icon`]):
/// `on_grid(ui.tree_icon_px).min(row_h)` — the same clamp **with** the grid step — and
/// [`tree_marks`] draws the picture at that box. The two numbers are equal when
/// `ui.tree_icon_px` is already on the grid and part company where it is not — the
/// shipped `ui.spacing_unit` of 4 lifts the 18 px default to a 20 px box, while this
/// answers 18. The split is tested by
/// `tests/widgets.rs::a_tree_s_icon_is_never_taller_than_its_row`.
///
/// What it **is** is the edge [`tree_badges_width`] and [`tree_badge_bands`] lay a row's
/// badges out with: a badge is a picture in the row's trailing strip, it is not
/// grid-stepped, and it is clamped to the row for [the reason `tree_marks` gives](TreeMarks).
/// The **dot** is not this number either: [`tree_dot_band`] sizes itself and hangs on
/// [`tree_marks`]' picture.
pub fn tree_picture_side(cfg: &ChromeConfig, row_h: f32) -> f32 {
    cfg.tree_icon_px.min(row_h).max(0.0)
}

/// The **live dot** of a tree row: where it is drawn and where it is clicked.
///
/// ## Why one function and not two
///
/// Because the painter and the hit map must not disagree about where the dot
/// is — a dot drawn in one place and pressed in another is a control that
/// cannot be pressed, and it is the same defect [`HitMap`] exists to prevent.
/// The dot is the one control in the sidebar that is **inside** another one,
/// so it has to be said out loud that it is its own target.
///
/// ## It sits on the **picture**, not on the box
///
/// The picture is clamped to the row ([`TreeMarks`]), and a dot hung on the box's corner
/// would float one clamp away from the icon it belongs to — 2 px past it in the dense
/// row. So the dot's corner is the picture's.
///
/// ## `None` for a row that is not live
///
/// Because "no dot" is not "a dot of no size": a target for something that is
/// not drawn is a click that does nothing.
pub fn tree_dot_band(
    m: &Measurer,
    l: &Layout,
    cfg: &ChromeConfig,
    row: &TreeRow,
    y: f32,
    row_h: f32,
) -> Option<Band> {
    if !row.connected {
        return None;
    }
    let icon = tree_marks(m, cfg, l, row, y, row_h).icon;
    let d = TREE_DOT * 2.0;
    Some(Band::at(icon.x + icon.w - d, icon.y + icon.h - d, d, d))
}

/// The badges a tree row draws, and how many are summarised as `+N`.
///
/// ## Why the cap is applied here and not by the caller
///
/// Because the caller builds the list of a host's facts and the **window** decides
/// how much of it fits: `ui.tree_badges_max` is the window's setting, and a
/// caller that capped the list itself would have to know the setting to draw the
/// same picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreeBadges<'a> {
    /// The badges that are drawn, in the design's order.
    pub drawn: &'a [emuterra_session::hosts::Badge],
    /// How many are **not** drawn — the `+N`.
    pub hidden: usize,
}

/// The badges of a row, capped.
///
/// ## Why `ui.tree_badges = false` hides **everything**
///
/// Because a switch that hid some of them would be a switch nobody could predict.
pub fn tree_badges<'a>(cfg: &ChromeConfig, row: &'a TreeRow) -> TreeBadges<'a> {
    if !cfg.tree_badges {
        return TreeBadges {
            drawn: &[],
            hidden: 0,
        };
    }
    let max = cfg.tree_badges_max.min(row.badges.len());
    TreeBadges {
        drawn: &row.badges[..max],
        hidden: row.badges.len() - max,
    }
}

/// The room the badges take in a row — the icons and the `+N`.
///
/// ## Why the painter and the hit map ask the **same** function
///
/// Because the badges are drawn at the **right** of the row, and a badge drawn in
/// one place and pressed in another is a control that cannot be pressed — the
/// same defect [`HitMap`] exists to prevent. One function, two callers.
///
/// The badges are **pictures**, so their side is [`tree_picture_side`]'s: a dense row
/// draws 12 px badges, not 16 px ones that stand over their neighbours.
pub fn tree_badges_width(m: &Measurer, cfg: &ChromeConfig, row: &TreeRow, row_h: f32) -> f32 {
    let badges = tree_badges(cfg, row);
    if badges.drawn.is_empty() {
        return 0.0;
    }
    let edge = tree_picture_side(cfg, row_h);
    let gap = cfg.units(1.0);
    let mut w = badges.drawn.len() as f32 * (edge + gap) - gap;
    if badges.hidden > 0 {
        w += gap + m.width(&plus_n(badges.hidden));
    }
    w.max(0.0)
}

/// Where each badge of a row is drawn — and where it is pressed.
pub fn tree_badge_bands(
    m: &Measurer,
    l: &Layout,
    cfg: &ChromeConfig,
    row: &TreeRow,
    y: f32,
    row_h: f32,
) -> Vec<Band> {
    let badges = tree_badges(cfg, row);
    if badges.drawn.is_empty() {
        return Vec::new();
    }
    let edge = tree_picture_side(cfg, row_h);
    let right = l.sidebar.x + rows_width(l, cfg) - 6.0;
    let mut x = right - tree_badges_width(m, cfg, row, row_h);
    let mut out = Vec::with_capacity(badges.drawn.len());
    for _ in badges.drawn {
        out.push(Band::at(x, y + (row_h - edge) * 0.5, edge, edge));
        x += edge + cfg.units(1.0);
    }
    out
}

/// Width reserved for the muted tag chips, including their spacing.
pub fn tree_tags_width(m: &Measurer, cfg: &ChromeConfig, row: &TreeRow) -> f32 {
    let tags = tree_tags(row);
    let pad = cfg.units(1.0);
    let gap = cfg.units(1.0);
    let mut width = tags
        .drawn
        .iter()
        .map(|tag| m.width(tag) + pad * 2.0)
        .sum::<f32>();
    if !tags.drawn.is_empty() {
        width += gap * (tags.drawn.len().saturating_sub(1) as f32);
    }
    if tags.hidden > 0 {
        if !tags.drawn.is_empty() {
            width += gap;
        }
        width += m.width(&plus_n(tags.hidden)) + pad * 2.0;
    }
    width
}

/// Chip bands, right aligned immediately before the row's badges.
pub fn tree_tag_bands(
    m: &Measurer,
    l: &Layout,
    cfg: &ChromeConfig,
    row: &TreeRow,
    y: f32,
    row_h: f32,
) -> Vec<Band> {
    let tags = tree_tags(row);
    if tags.drawn.is_empty() && tags.hidden == 0 {
        return Vec::new();
    }
    let pad = cfg.units(1.0);
    let gap = cfg.units(1.0);
    let badge_width = tree_badges_width(m, cfg, row, row_h);
    let right = l.sidebar.x + rows_width(l, cfg) - 6.0 - badge_width - gap;
    let mut x = right - tree_tags_width(m, cfg, row);
    let h = (row_h - cfg.units(1.0)).max(0.0);
    let mut out = Vec::with_capacity(tags.drawn.len() + usize::from(tags.hidden > 0));
    for tag in tags.drawn {
        let w = m.width(tag) + pad * 2.0;
        out.push(Band::at(x, y + (row_h - h) * 0.5, w, h));
        x += w + gap;
    }
    if tags.hidden > 0 {
        let label = plus_n(tags.hidden);
        let w = m.width(&label) + pad * 2.0;
        out.push(Band::at(x, y + (row_h - h) * 0.5, w, h));
    }
    out
}

/// The width the tree's rows are drawn in — the sidebar less the scrollbar.
pub(super) fn rows_width(l: &Layout, cfg: &ChromeConfig) -> f32 {
    (l.sidebar.w - cfg.scrollbar_width).max(0.0)
}

#[cfg(test)]
mod tag_tests {
    use super::*;

    #[test]
    fn tree_tags_show_two_and_count_the_rest() {
        let row = TreeRow {
            depth: 0,
            label: "edge".into(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: vec!["prod".into(), "eu".into(), "ssh".into()],
        };
        let tags = tree_tags(&row);
        assert_eq!(tags.drawn, &["prod", "eu"]);
        assert_eq!(tags.hidden, 1);
        assert_eq!(plus_n(tags.hidden), "+1");
    }
}

/// What one tree row looks like right now.
///
/// Six states and not one `selected: bool`, and the reason is the same as
/// [`crate::look::Interaction`]'s: "the pointer is over it" and "it has been chosen" are
/// two different facts, and they are combined with a press. The selection **survives**
/// the other two — a selected row under the pointer is still selected — which is why
/// there are three selected states rather than one state that the others overwrite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowLook {
    /// Nothing is happening to it.
    Plain,
    /// The pointer is over it.
    Hovered,
    /// The left button is held down on it.
    Pressed,
    /// It is the selected row.
    Selected,
    /// Selected, with the pointer over it.
    SelectedHovered,
    /// Selected, with the left button held down on it.
    SelectedPressed,
}

/// Which look row `i` has, from the frame's own state.
///
/// **Pure and total**, like [`crate::look::interaction_of`], and for the same reason:
/// "what does row 3 look like" is a question a test must be able to ask without a
/// display server, and a `match` written inside the painter answers it only by drawing.
///
/// The hit is a **parameter** because the painter has it (`map.tree_rows`' `spot.hit`)
/// and the two answers have to come from the same source: a row hovered at `y` and drawn
/// as if it were hovered at `y + 4` is the class of defect this module exists to prevent.
pub fn row_look_for(hit: &Hit, state: &ChromeState<'_>, i: usize) -> RowLook {
    let selected = state.selected_row == Some(i);
    let hovered = state.hovered.as_ref() == Some(hit);
    let pressed = state.pressed.as_ref() == Some(hit);
    match (selected, hovered, pressed) {
        (true, false, false) => RowLook::Selected,
        (true, true, false) => RowLook::SelectedHovered,
        (true, _, true) => RowLook::SelectedPressed,
        (false, _, true) => RowLook::Pressed,
        (false, true, false) => RowLook::Hovered,
        (false, false, false) => RowLook::Plain,
    }
}

/// The plate and the bar at the row's left, of one tree row.
///
/// | look | plate | bar |
/// |---|---|---|
/// | `Plain` | — (`text_primary`) | — |
/// | `Hovered` | `row_hover_fill` (`label`) | — |
/// | `Pressed` | `sunken` + `border` (`text_primary`) | — |
/// | `Selected` | `btn2_fill` (`label`) | `accent` |
/// | `SelectedHovered` | `btn2_fill_hover` (`label`) | `accent` |
/// | `SelectedPressed` | `sunken` + `border` (`text_primary`) | `accent` |
///
/// ## Why a [`crate::look::Look`] and not three colours
///
/// Because the plate **is** one: [`plate`] takes it, and a triple of colours this
/// function returned would have to be rebuilt into one at the call site — which is how
/// the press lost its border the first time this was written. `Look` already carries
/// exactly the three things a plate is (fill, border, text) and it is what every other
/// painter in the window asks for.
///
/// ## Why the hover and press plates are `surface_for`'s own answers
///
/// They are reached **through** [`crate::look::surface_for`] rather than written here, so
/// a change to that table moves the rows too — including the `border` on the press, which
/// is what makes the press the only state with an edge.
///
/// ## Why the selection is **not** an accent plate any more
///
/// The look is [`crate::look::selected_row_look`]'s, so the tree and the side menu cannot
/// answer differently.
///
/// ## Why the bar's colour changes with the fill
///
/// Because the bar is drawn **on** the plate now.
///
/// ## Why the press keeps the bar
///
/// A press is the newest and shortest-lived fact about the row and a selection is the
/// durable one, so `SelectedPressed` keeps `surface_for(Interaction::Pressed, ..)` whole
/// and adds the bar. Losing the bar for the 80 ms a button is held down would make the
/// selection blink.
pub fn row_look_colours(
    look: RowLook,
    cfg: &ChromeConfig,
) -> (crate::look::Look, Option<[f32; 4]>) {
    let press = crate::look::surface_for(crate::look::Interaction::Pressed, cfg);
    let tokens = crate::look::FormTokens::from(cfg);
    match look {
        RowLook::Plain => (
            crate::look::surface_for(crate::look::Interaction::Rest, cfg),
            None,
        ),
        RowLook::Hovered => (crate::look::selected_row_look(false, true, &tokens), None),
        RowLook::Pressed => (press, None),
        RowLook::Selected => (
            crate::look::selected_row_look(true, false, &tokens),
            Some(cfg.accent),
        ),
        RowLook::SelectedHovered => (
            crate::look::selected_row_look(true, true, &tokens),
            Some(cfg.accent),
        ),
        RowLook::SelectedPressed => (press, Some(cfg.accent)),
    }
}

/// The width of a row's selection bar, in pixels.
pub fn selection_bar_px(cfg: &ChromeConfig) -> f32 {
    if cfg.focus_ring.enabled {
        cfg.focus_ring.width_px
    } else {
        emuterra_session::design::DEFAULT_WIDTH_PX
    }
}
