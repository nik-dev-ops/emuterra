//! The classic vocabulary — the seven widgets, measured from the grid.
//!
//! ## Why one module
//!
//! Every painter used to compute its own geometry, so a row in the tree, a row in a panel
//! and a row in a status cell were **three different heights**, and a control's padding
//! depended on which file happened to draw it.
//!
//! ## It measures; it does not paint
//!
//! Every function here answers **where** something goes and **which edge** it wears
//! ([`Edge::Raised`], [`Edge::Sunken`] or [`Edge::Etched`]). The drawing is
//! [`crate::chrome::paint_edge`]'s and the colours are [`crate::look::control_for`]'s, so
//! a groove and a sunken field cannot drift apart, and nothing here depends on a
//! [`Chrome`](emuterra_termgpu::pipeline::Chrome) or on a colour at all.
//!
//! ## Every distance is a whole number of `ui.spacing_unit`
//!
//! Measured text is **not** on the grid — Inter at 12 px sets a line of 14.52 px — so a
//! measured line or text width is rounded to the grid ([`crate::type_scale::on_grid`])
//! before it becomes a band. That is what lets a panel built out of these widgets land on
//! the same rhythm as the bands around it.
//!
//! A length the **caller** supplies is snapped to the grid too, and the direction is the
//! one that cannot break the widget: a **band** it is drawn in — a row's height, the status
//! strip's height, a row's width — rounds **down**, so the widget never sticks out of the
//! band it was given; a **request for room** ([`field`]'s width) rounds **up**, so the value
//! the field holds is never clipped by the grid.
//!
//! ## The rows: a **content** row and a **drop-down's** row
//!
//! Two answers, each named, both here:
//!
//! * [`row_height`] is the **content** row — a panel's row, a list view's row,
//!   the row a widget is drawn in. The density's padding is on **both** sides,
//!   because the row carries the widget's own edges and stands between the
//!   bands of a panel. The arithmetic is `ceil(line) + 2 × the density's
//!   padding`, rounded up to `ui.spacing_unit`, and
//!   [`crate::type_scale::row_height`] is its **one home**. At the shipped
//!   defaults it is **32 / 24 / 24** px for comfortable, compact and dense, and
//!   the **text room** — the row minus the padding on both sides — is **16 px in
//!   all three**: a denser row has less air around the same text.
//! * [`menu_row_height`] is a **drop-down's** row — one line of text in a packed
//!   list — and the density's padding is on **one** side: the menu's own panel
//!   padding supplies the other, so the panel is not padded twice. At the shipped
//!   defaults it is **24 / 20 / 20** px.
//!
//! They are **two facts and not one**. Measured: a drop-down drawn at the content
//! row's 32 px hides **four** of the terminal menu's twenty-one rows in an
//! 800×600 window — the size `ci/button-sweep.sh` uses, where its mouse-only
//! proof clicks those rows — so a classic menu is a packed list, not a panel.
//! What the two must not be is two spellings of one number in two files: the
//! menu's arithmetic lives here, and `MenuMetrics::for_chrome` asks for it.
//!
//! The density's own ladder (`Density::row_px`, 5 / 4 / 3 units) is a **different fact**:
//! it scales the schema's row *heights* — the tree's `ui.tree_row_height` → 20 / 16 / 12,
//! the status strip's `ui.status_bar_height` → 20 — and a band is not a content row. That is
//! why [`tree`] and [`status_cell`] are given the height they are drawn in.
//!
//! A prototype band starts at the origin: these functions answer the size and the order of
//! a widget's parts, and the caller places the widget in its row. [`group_box`] takes a
//! band because its frame *is* the area it was given, and the two widgets whose height is
//! the schema's take it because a content row is not their row.

use crate::chrome::{Band, ChromeConfig, Measurer};
use crate::look::Edge;
use crate::type_scale::on_grid;

/// The height of **one content row** of the classic vocabulary, in pixels.
///
/// ## The panels' rule, in one place
///
/// [`crate::type_scale::row_height`] is the whole arithmetic — `ceil(line) + 2 × the
/// density's padding`, rounded up to `ui.spacing_unit` — and this function is that call and
/// nothing else. The panels draw their rows with the same function (`modal_title_h`, the
/// modal's rows), so a widget row and a panel row are **one** height and a row can never be
/// shorter than its own text. At the shipped defaults (12 px of Inter, a 14.52 px line) it
/// is **32 / 24 / 24** px for comfortable, compact and dense, and the **text room** — the
/// row minus the padding on both sides — is **16 px in all three**: a denser row is a row
/// with less air around the same text.
///
/// Both sides are the row's because a content row **is** the whole band a widget is drawn
/// in: a field, a combo or a list view puts its own edge inside it and stands between the
/// bands of its panel, so nothing outside the row supplies an inside edge.
///
/// ## What it is not
///
/// **Not the density's ladder.** `Density::row_px` (5 / 4 / 3 units) scales the *schema's*
/// row **heights** — the tree's `ui.tree_row_height` → 20 / 16 / 12 — and a band is not a
/// content row; [`tree`] and [`status_cell`] therefore take the height they are drawn in.
///
/// **Not a drop-down's row.** A menu's rows are [`menu_row_height`]'s: one line of text in
/// a packed list, padded on **one** side because the panel's own padding supplies the
/// other. A menu drawn at this row loses rows to the window's cap (measured: four of the
/// terminal menu's twenty-one in an 800×600 window).
pub fn row_height(m: &Measurer<'_>, cfg: &ChromeConfig) -> f32 {
    crate::type_scale::row_height(m, cfg)
}

/// The height of **one row of a drop-down**, in pixels.
///
/// ## The menu's rule, in one place
///
/// ```text
/// ceil(line_height) + density.pad_px(spacing_unit), rounded up to spacing_unit
/// ```
///
/// * the **line** is the face's own box, not the em — [`Measurer::line_height`]
///   explains why centring `px` instead of the line is wrong by
///   `(line - px) / 2` at both ends;
/// * the **padding** is the density's, on **one** side only: a drop-down row is
///   one line of text in a packed list, and the menu's own panel padding
///   (`MenuMetrics::pad`, two spacing units) is the other side, so the panel is
///   not padded twice;
/// * the **rounding up** is [`crate::type_scale::on_grid`]'s, so a menu row lands
///   on the same rhythm as the bands around it.
///
/// At the shipped defaults (12 px of Inter, a 14.52 px line) it is
/// **24 / 20 / 20** px for comfortable, compact and dense. The row is never
/// shorter than its line: the line is the first term — its ceiling, which is
/// never below it — and the grid rounds up.
///
/// ## Why a menu row is not a [`row_height`]
///
/// Because a classic drop-down is a **packed list and not a panel**, and the two
/// rows have different owners of their padding: a content row carries both sides
/// itself, a drop-down's other side is the panel's. This is not a matter of
/// taste, it is measured: at the content row's 32 px the terminal menu's
/// twenty-one rows hide **four** of themselves in an 800×600 window — the size
/// `ci/button-sweep.sh` uses — and the sweep's clicks on the rows below the cap
/// land nowhere, which is the proof that the mouse reaches every row.
///
/// Both answers live here so that neither the menu nor a panel invents its own:
/// what was wrong before was not that the numbers differed, it was that the
/// menu's arithmetic had no home in the vocabulary.
pub fn menu_row_height(m: &Measurer<'_>, cfg: &ChromeConfig) -> f32 {
    on_grid(
        m.line_height().ceil() + cfg.density.pad_px(cfg.spacing_unit),
        cfg,
    )
}

/// The numbers the widgets of one row share, measured once.
struct Metrics {
    /// [`row_height`], the content row.
    row: f32,
    /// The density's padding on one edge.
    pad: f32,
    /// One `ui.spacing_unit`: the gap between a mark and the label it belongs to.
    gap: f32,
    /// The side of a square mark — the face's line, on the grid.
    mark: f32,
}

fn measure(m: &Measurer<'_>, cfg: &ChromeConfig) -> Metrics {
    Metrics {
        row: row_height(m, cfg),
        pad: cfg.density.pad_px(cfg.spacing_unit),
        gap: cfg.units(1.0),
        mark: on_grid(m.line_height(), cfg),
    }
}

/// `band` inset by `pad` on every side, and never negative.
fn inset(band: &Band, pad: f32) -> Band {
    Band::at(
        band.x + pad,
        band.y + pad,
        (band.w - 2.0 * pad).max(0.0),
        (band.h - 2.0 * pad).max(0.0),
    )
}

/// `value` rounded **down** to the grid: the most of a band a widget may use.
///
/// The counterpart of [`crate::type_scale::on_grid`], which rounds a *measured* distance up.
/// A **band** the caller supplies rounds down, so the widget never sticks out of it; a
/// **request** for room ([`field`]'s width) rounds up, so the value is never clipped by the
/// grid. A grid of zero or less cannot divide anything and gives the value back — the same
/// fallback `on_grid` takes.
fn snap_down(value: f32, unit: f32) -> f32 {
    if unit <= 0.0 || !unit.is_finite() {
        return value.max(0.0);
    }
    ((value / unit).floor() * unit).max(0.0)
}

/// The square well of a checkbox, and where its label starts.
///
/// The box is a **square** whose side is the text's line on the grid, so it is as tall as
/// the label beside it in every density and type size. Its edge is [`Edge::Sunken`]: a box
/// you tick is pressed into the row, not raised off it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Checkbox {
    /// The box itself, at the widget's origin.
    pub box_band: Band,
    /// Where the label starts — the box's right edge and one spacing unit.
    ///
    /// The label's **width** is not here: it is the caller's text, and a band invented for
    /// it would be a width nobody measured.
    pub label_x: f32,
    /// Whether the box carries its tick.
    pub checked: bool,
    /// The box's edge, which the chrome draws.
    pub edge: Edge,
}

/// Measures a checkbox — the box's band and the label's place.
pub fn checkbox(m: &Measurer<'_>, cfg: &ChromeConfig, state: bool) -> Checkbox {
    let metrics = measure(m, cfg);
    let box_band = Band::at(0.0, 0.0, metrics.mark, metrics.mark);
    Checkbox {
        box_band,
        label_x: box_band.x + box_band.w + metrics.gap,
        checked: state,
        edge: Edge::Sunken,
    }
}

/// A **sunken** field: the well, and the text's place inside it.
///
/// The well is one row tall and as wide as the caller asked, rounded up to the grid. The
/// text is inset by the density's padding, so a field's text lines up with every other
/// text in the same column and the row's height is the only thing `ui.density` has left to
/// move.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Field {
    /// The sunken well.
    pub well: Band,
    /// The text's place inside it, inset on every side by the density's padding.
    pub text: Band,
    /// The well's edge, which the chrome draws.
    pub edge: Edge,
}

/// Measures a sunken field `width` pixels wide — the well and the text's place inside it.
///
/// A `width` off the grid is rounded **up**, so the field's border is on the grid whatever
/// the caller measured.
pub fn field(m: &Measurer<'_>, cfg: &ChromeConfig, width: f32) -> Field {
    let metrics = measure(m, cfg);
    let well = Band::at(0.0, 0.0, on_grid(width, cfg).max(0.0), metrics.row);
    Field {
        well,
        text: inset(&well, metrics.pad),
        edge: Edge::Sunken,
    }
}

/// A combo box: the **sunken** well, the arrow at its right end, the label's place, and
/// where the list opens.
///
/// The well is as wide as its own label plus the arrow and the padding, because a combo is
/// sized to what it shows and a constant width would either clip a long encoding or leave a
/// short one in a field three times its size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Combo {
    /// The sunken well that holds the label and the arrow.
    pub well: Band,
    /// The label's place: inside the well, after the padding, as wide as its own text.
    pub label: Band,
    /// The arrow's square, at the well's right end.
    pub arrow: Band,
    /// Where the drop-down opens: below the well, as many rows as the caller's `items`.
    ///
    /// Empty for a combo with nothing to open, which is the honest answer and a rectangle
    /// the painter can skip.
    pub list: Band,
    /// The well's edge, which the chrome draws.
    pub edge: Edge,
}

/// Measures a combo box showing `label` and offering `items` choices.
///
/// `items` is the one thing about a combo the label cannot measure: it is how tall the list
/// that the arrow opens is, in rows.
pub fn combo(m: &Measurer<'_>, cfg: &ChromeConfig, label: &str, items: usize) -> Combo {
    let metrics = measure(m, cfg);
    // The label's box is the well's inside: one row less the padding at each end. The arrow
    // is a **mark**, the same square as a checkbox's box, so it does not grow in a density
    // whose row is taller than its padding accounts for.
    let inner = (metrics.row - 2.0 * metrics.pad).max(0.0);
    let label_w = on_grid(m.width(label), cfg);
    let well = Band::at(
        0.0,
        0.0,
        metrics.pad + label_w + metrics.gap + metrics.mark + metrics.pad,
        metrics.row,
    );
    let label = Band::at(well.x + metrics.pad, well.y + metrics.pad, label_w, inner);
    let arrow = Band::at(
        well.x + well.w - metrics.pad - metrics.mark,
        well.y + metrics.pad,
        metrics.mark,
        metrics.mark,
    );
    let list = Band::at(well.x, well.y + well.h, well.w, metrics.row * items as f32);
    Combo {
        well,
        label,
        arrow,
        list,
        edge: Edge::Sunken,
    }
}

/// An **etched** group box: the frame, the legend's place, and the gap in the top edge.
///
/// The frame is the body the caller gave — a group box does not invent an area, it marks
/// one — and the legend stands on its top edge, indented by two spacing units as every
/// classic group box indents its caption.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroupBox {
    /// The etched frame: the body the caller gave, unchanged.
    pub frame: Band,
    /// The legend's place, its line box on the frame's top edge.
    pub legend: Band,
    /// The **gap** in the frame's top edge, one spacing unit wider than the legend on each
    /// side.
    ///
    /// This is the band [`crate::chrome::paint_edge`] cuts its top line around: only its
    /// left edge and width are read, because the hole is in the top line and its height is
    /// the line's. The width is the legend's own, measured, so a longer legend widens the
    /// hole instead of being cut in two.
    pub gap: Band,
    /// The frame's edge, which the chrome draws.
    pub edge: Edge,
}

/// Measures a group box around `body` with `legend` standing on its top edge.
pub fn group_box(m: &Measurer<'_>, cfg: &ChromeConfig, legend: &str, body: &Band) -> GroupBox {
    let metrics = measure(m, cfg);
    let legend_w = on_grid(m.width(legend), cfg);
    let legend = Band::at(body.x + cfg.units(2.0), body.y, legend_w, metrics.mark);
    let gap = Band::at(
        legend.x - metrics.gap,
        body.y,
        legend.w + 2.0 * metrics.gap,
        cfg.border_px,
    );
    GroupBox {
        frame: *body,
        legend,
        gap,
        edge: Edge::Etched,
    }
}

/// One column of a [`ListView`]: its heading and every cell it holds.
///
/// Both are borrowed, because a list view is measured when it is drawn and the strings
/// belong to the caller's model — there is no table of its own here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column<'a> {
    /// The column's heading.
    ///
    /// A [`Cow`](std::borrow::Cow) and not a `&str`, because a heading that
    /// comes from the **catalogue** is a `String` the caller owns: a `&str`
    /// would have to be a `'static` one, and the catalogue's words are read
    /// per frame.
    pub header: std::borrow::Cow<'a, str>,
    /// Every cell's text in this column. The widest one is the column's width.
    ///
    /// A `Vec` of [`Cow`](std::borrow::Cow)s and not a slice of `&str`s: the
    /// cells are borrowed from the caller's model, and a slice of them would
    /// have to live somewhere — and the place would be the caller, which
    /// would make every table carry its own list of columns.
    pub cells: Vec<std::borrow::Cow<'a, str>>,
}

/// A list view: a header row, one band per column, and rows that are selected whole.
///
/// A list view has no width of its own — the panel it is drawn in has — so the header's band
/// answers the columns' **total** width and [`ListView::row`] takes the width a row is
/// drawn at.
#[derive(Debug, Clone, PartialEq)]
pub struct ListView {
    /// The header row: one row tall, as wide as all the columns together.
    ///
    /// A panel wider than the columns draws the header's background across
    /// [`ListView::row`]'s width and keeps the cells on `columns`.
    pub header: Band,
    /// One band per column — the column's **first cell**, which is the header's — tiling
    /// the header from the left with no gap.
    ///
    /// A body cell is that column's `x` and `w` in [`ListView::row`]'s band.
    pub columns: Vec<Band>,
    /// The height of one row — the header included.
    pub row_h: f32,
    /// The `ui.spacing_unit` the list was measured with, so a row drawn at a width the
    /// caller supplies is snapped to the same grid.
    grid: f32,
}

/// Measures a list view over `columns`.
///
/// ## The column rule, and why it is one rule for every column
///
/// A column is as wide as **the widest thing it holds** — its heading or any of its cells,
/// whichever is wider — plus the density's padding on each side, rounded up to the grid.
/// One rule and not "the first column is wider" or "the last fills the rest": a column's
/// width is a statement about its **content**, and a rule that treated one column
/// differently would be a second rule that a rename or a new column silently breaks. A
/// caller that wants a column to fill the panel stretches the whole list, not one column.
///
/// Measuring every cell is what makes the rule true of the picture: a table does not clip
/// its longest host name into an ellipsis while it has room to have been measured.
pub fn list_view(m: &Measurer<'_>, cfg: &ChromeConfig, columns: &[Column<'_>]) -> ListView {
    let metrics = measure(m, cfg);
    let mut bands = Vec::with_capacity(columns.len());
    let mut x = 0.0;
    for column in columns {
        let widest = column
            .cells
            .iter()
            .map(|cell| m.width(cell.as_ref()))
            .fold(m.width(column.header.as_ref()), f32::max);
        let w = on_grid(widest, cfg) + 2.0 * metrics.pad;
        bands.push(Band::at(x, 0.0, w, metrics.row));
        x += w;
    }
    ListView {
        header: Band::at(0.0, 0.0, x, metrics.row),
        columns: bands,
        row_h: metrics.row,
        grid: cfg.spacing_unit,
    }
}

impl ListView {
    /// The band of body row `index`, below the header, `width` pixels wide.
    ///
    /// A width off the grid is snapped **down** to it: the row is a band the caller draws
    /// in, and a highlight that ends between two grid steps is a highlight outside the
    /// panel it belongs to.
    pub fn row(&self, index: usize, width: f32) -> Band {
        Band::at(
            0.0,
            self.header.y + self.header.h + self.row_h * index as f32,
            snap_down(width, self.grid),
            self.row_h,
        )
    }

    /// The band of the **selection** on body row `index`, `width` pixels wide.
    ///
    /// The whole row and not the cell that was clicked: that is what "full-row selection"
    /// means, and it is why this answers with [`ListView::row`] rather than taking a column.
    pub fn selection(&self, index: usize, width: f32) -> Band {
        self.row(index, width)
    }
}

/// A tree row's marks: the twisty, the icon, where the label starts, and the row's height.
///
/// The row's width is the sidebar's, so it is not here: [`Tree::row`] and
/// [`Tree::selection`] take it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tree {
    /// The twisty — the triangle that says whether a folder is open.
    ///
    /// Its side is the **smaller** of the text's line on the grid and the row, so it is the
    /// same square as a checkbox's box in a row at least a line tall, and the **row** where
    /// it is not: the dense tree's rows are 12 px and its line is 16, so the dense triangle
    /// is the 12 px row. It is the folder's **hit** target: a person aims at the triangle.
    ///
    /// The band is the **hit target**, not the drawing: the mark drawn in it is smaller
    /// ([`crate::chrome::twisty_side`] — half the icon edge), so the whole column stays
    /// clickable while the mark stays a quiet one.
    pub twisty: Band,
    /// The row's own icon, one spacing unit past the twisty.
    ///
    /// **Clamped to the row**, like the twisty: `ui.tree_icon_px` is 18 px and the dense
    /// row is 12, so in the dense density the box is the 12 px row and not the schema's
    /// icon. One rule with [`Tree::twisty`] — the smaller of the schema's side and the row.
    /// The painter's helper `chrome::tree_picture_side` applies that clamp **without** the
    /// grid step, so the two answer the same side while `ui.tree_icon_px` is already on
    /// the grid; off that grid this box is the next grid step up, and the tree painter
    /// draws the picture at this box.
    pub icon: Band,
    /// Where the label starts, one spacing unit past the icon.
    pub label_x: f32,
    /// The height of one row of the tree — the caller's, snapped to the grid.
    pub row_h: f32,
    /// The `ui.spacing_unit` the row was measured with, so [`Tree::row`]'s width is
    /// snapped to the same grid.
    grid: f32,
}

/// Measures one row of the session tree, `row_h` pixels tall.
///
/// ## The height is the caller's
///
/// The tree's rows are the schema's own — `ui.tree_row_height` run through the density's
/// ladder, 20 / 16 / 12 px at the shipped defaults — and they are **bands**, not the
/// vocabulary's content row ([`row_height`] is 32 / 24 / 24). A row off the grid (the
/// interface's zoom multiplies it) is snapped **down**. The twisty's side is the **smaller**
/// of the measured line and the row, both on the grid, so the triangle never stands taller
/// than the row it belongs to.
///
/// The icon's box is `ui.tree_icon_px` on the grid **and clamped to the row as well** — the
/// same rule, for the same reason: an icon bigger than the row it is drawn in is a picture
/// taller than its row, and pictures are drawn after every rectangle, so it would be painted over
/// its neighbours. The tree painter draws the picture at this box (`chrome::tree_marks`
/// clamps it to the row again, which changes nothing), and the vocabulary is what the later
/// screens measure from, so it reports the box.
///
/// The **grid step is the vocabulary's own**: `chrome::tree_picture_side` — the helper the
/// badges read — is the same clamp without it, so the two numbers agree while
/// `ui.tree_icon_px` is already on the grid and part company where it is not (the shipped
/// `ui.spacing_unit` of 4 lifts the 18 px default to a 20 px box, which is the row's own
/// height in the comfortable density). The clamp is the rule either way; only the step is
/// this function's.
///
/// The row's **nesting indent** is the caller's too: `depth × ui.tree_indent` shifts all
/// three marks right together, and the vocabulary has no depth of its own.
pub fn tree(m: &Measurer<'_>, cfg: &ChromeConfig, row_h: f32) -> Tree {
    let metrics = measure(m, cfg);
    let row_h = snap_down(row_h, cfg.spacing_unit);
    let side = metrics.mark.min(row_h);
    let twisty = Band::at(0.0, 0.0, side, side);
    // The icon is a **picture**, so its box is the schema's own edge on the grid, clamped to
    // the row it is drawn in: `ui.tree_icon_px` is 18 px and the dense row is 12, and a
    // picture taller than its row is painted over its neighbours.
    let icon_side = on_grid(cfg.tree_icon_px, cfg).min(row_h);
    let icon = Band::at(twisty.x + twisty.w + metrics.gap, 0.0, icon_side, icon_side);
    Tree {
        twisty,
        icon,
        label_x: icon.x + icon.w + metrics.gap,
        row_h,
        grid: cfg.spacing_unit,
    }
}

impl Tree {
    /// The band of one tree row, `width` pixels wide.
    ///
    /// A width off the grid is snapped **down** to it — a 323.5 px sidebar's row is 320 px
    /// of band rather than a rectangle that ends between two pixels of the grid.
    pub fn row(&self, width: f32) -> Band {
        Band::at(0.0, 0.0, snap_down(width, self.grid), self.row_h)
    }

    /// The band of the **selected** tree row, `width` pixels wide.
    ///
    /// The row and nothing narrower: the selection is drawn in the accent colour across the
    /// whole row, which is what makes a host easy to find in a list of forty.
    pub fn selection(&self, width: f32) -> Band {
        self.row(width)
    }
}

/// A status strip cell: its band, the text's place, and the **sunken** groove that
/// separates it from the next cell.
///
/// The cell's **height is the caller's**: the strip is `ui.status_bar_height` — 20 px at
/// the shipped defaults, shorter than the content row — and a 32 px cell cannot be drawn
/// inside it. Only the horizontal metrics are the vocabulary's.
///
/// The groove is the cell's **trailing** edge — the strip is a run of cells and the groove
/// is the line between two of them — so the strip's last cell draws no groove: the unit of
/// room it would have taken is the strip's own right-hand padding.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatusCell {
    /// The cell: `height` tall, its text and the density's padding plus its groove.
    pub band: Band,
    /// The text's place: the cell's full height, after the density's padding on the left.
    ///
    /// The painter centres the measured line in this box. It is not inset by the padding
    /// vertically: a 20 px strip is shorter than the padding on both sides of a 14.52 px
    /// line, and an inset there would be less room than the text already needs.
    pub text: Band,
    /// The groove at the cell's right end — one `ui.spacing_unit` wide, the cell's height.
    pub groove: Band,
    /// The groove's edge, which the chrome draws.
    pub edge: Edge,
}

/// Measures a status cell holding `text`, `height` pixels tall.
///
/// A height off the grid is snapped **down** to it, so the cell stays inside the strip:
/// `ui.status_bar_height` is a person's number and the interface's zoom multiplies it, so
/// 26.6 px is a height a caller really has.
pub fn status_cell(m: &Measurer<'_>, cfg: &ChromeConfig, text: &str, height: f32) -> StatusCell {
    let metrics = measure(m, cfg);
    let text_w = on_grid(m.width(text), cfg);
    let band = Band::at(
        0.0,
        0.0,
        metrics.pad + text_w + metrics.pad + metrics.gap,
        snap_down(height, cfg.spacing_unit),
    );
    let text = Band::at(band.x + metrics.pad, band.y, text_w, band.h);
    let groove = Band::at(band.x + band.w - metrics.gap, band.y, metrics.gap, band.h);
    StatusCell {
        band,
        text,
        groove,
        edge: Edge::Sunken,
    }
}
