use super::*;

/// A small panel of text beside the pointer: the sidebar edge's hint.
///
/// **One sentence and one place**, because a tooltip is the only chrome that appears
/// without being clicked, and a window that can say two different things at once in
/// two different places is a window nobody can read.
#[derive(Debug, Clone, PartialEq)]
pub struct Tooltip {
    /// What it says.
    ///
    /// A **`String`**, and not a `&'static str`: the sentence is the
    /// catalogue's, and the catalogue is read at run time.
    pub text: String,
    /// Where the pointer is, in pixels — the panel is drawn beside it.
    pub at: (f32, f32),
    /// The **control** the tooltip is about, as `(x, y, w, h)` in pixels.
    ///
    /// When it is there the plate is placed **below** the control (above it
    /// when there is no room below) and never over it or over its
    /// neighbours in the same row; without it the plate is placed beside
    /// the pointer.
    pub anchor: Option<(f32, f32, f32, f32)>,
}

impl Tooltip {
    /// A tooltip beside the pointer, about no particular control.
    pub fn at_pointer(text: String, at: (f32, f32)) -> Self {
        Self {
            text,
            at,
            anchor: None,
        }
    }
}

/// Where the **notices** are drawn.
///
/// The **bottom-right corner**, above the status strip, and the stack grows
/// **upward**: the newest notice is the one nearest the corner — the one a
/// person is reading — and the older ones are above it.
///
/// The bands are **one function** for the painter **and** the hit map, so a
/// notice cannot be drawn in one place and clicked in another.
pub fn notice_bands(
    m: &Measurer,
    cfg: &ChromeConfig,
    l: &Layout,
    notices: &[crate::notice::Notice],
) -> Vec<Band> {
    if notices.is_empty() {
        return Vec::new();
    }
    let inset = cfg.units(1.0);
    let line = m.line_height();
    let right = l.terminal.x + l.terminal.w;
    let bottom = l.status_bar.y;
    // The **widest** a notice may be: three fifths of the terminal band and never past
    // its edges, so a long sentence cannot cover the window. A sentence wider than that
    // is **wrapped** and the plate grows taller.
    let max_w = (l.terminal.w * 0.6)
        .min(l.terminal.w - inset * 2.0)
        .max(line * 4.0);
    let mut bands: Vec<Band> = Vec::with_capacity(notices.len());
    // The stack is **newest first**, and the newest is the one nearest the
    // corner — the one a person is reading. So each band goes **above** the
    // one before it, and the band's index is the stack's index: the hit map's
    // `Hit::Notice(index)` and the notice it names are the same one.
    let mut y = bottom;
    for notice in notices.iter() {
        let lines = notice_lines(m, cfg, l, notice);
        let widest = lines.iter().map(|t| m.width(t)).fold(0.0f32, f32::max);
        let w = (widest + inset * 2.0).min(max_w + inset * 2.0);
        let h = line * lines.len() as f32 + inset * 0.5;
        let band = Band::at(right - w - inset, y - h, w, h);
        bands.push(band);
        // The next one is **above** this one.
        y = band.y - cfg.units(0.5);
    }
    bands
}

/// The lines a notice is drawn on: its text wrapped to the widest a notice may be.
pub fn notice_lines(
    m: &Measurer,
    cfg: &ChromeConfig,
    l: &Layout,
    notice: &crate::notice::Notice,
) -> Vec<String> {
    let inset = cfg.units(1.0);
    let line = m.line_height();
    let max_w = (l.terminal.w * 0.6)
        .min(l.terminal.w - inset * 2.0)
        .max(line * 4.0);
    wrap_row_text(m, &notice.text, max_w)
}

/// The **notices**' targets.
pub(super) fn notice_hits(
    m: &Measurer,
    cfg: &ChromeConfig,
    l: &Layout,
    notices: &[crate::notice::Notice],
) -> Vec<Spot> {
    notice_bands(m, cfg, l, notices)
        .into_iter()
        .enumerate()
        .map(|(index, band)| Spot {
            hit: Hit::Notice(index),
            band,
        })
        .collect()
}

/// Draws the **notices**.
///
/// The facts that are on the screen for a moment, in the corner above the
/// status strip. They are drawn over the terminal, and the terminal behind
/// them keeps running — a notice never covers the shell the way a panel did.
pub(super) fn paint_notices(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    l: &Layout,
    notices: &[crate::notice::Notice],
) {
    let inset = cfg.units(1.0);
    for (notice, band) in notices.iter().zip(notice_bands(m, cfg, l, notices)) {
        // The notice's own plate: the window's `surface_2`, the colour the
        // selection wears, so a fact and a choice are the same kind of thing
        // on the screen.
        fill(c, &band, cfg.surface_2);
        let top = Band::at(band.x, band.y, band.w, m.line_height() + inset * 0.5);
        for (n, text) in notice_lines(m, cfg, l, notice).into_iter().enumerate() {
            c.labels.push(Label {
                x: band.x + inset,
                y: text_y(&top, m) + n as f32 * m.line_height(),
                text,
                color: cfg.text_primary,
                face: FaceId::UI,
                px: m.px,
            });
        }
    }
}

/// The **counted** rows of the Help page's "more rows below" note — *one*,
/// *few* and *many*.
///
/// The count is counted the **catalogue's** way (`plural.rule`), so one row is
/// "1 more row below" and not "1 more rows below".
pub const MORE_ROWS_KEYS: [&str; 3] = [
    "help-page.more-rows-one",
    "help-page.more-rows-few",
    "help-page.more-rows-many",
];

/// The room the Help page's **"more rows"** note takes at the foot's right
/// end — zero when the table fits and the note is not drawn.
///
/// The **same** number the painter reserves and the hit map subtracts from the
/// About link's width, so the two cannot collide and cannot disagree.
pub(super) fn help_more_rows_note_w(
    m: &Measurer,
    cfg: &ChromeConfig,
    view: &HelpPageView<'_>,
) -> f32 {
    let layout = view.layout;
    let below = layout
        .total
        .saturating_sub(layout.scroll + layout.lines.len());
    if below == 0 {
        return 0.0;
    }
    let text = below.to_string();
    let note = emuterra_session::tr_counted!(MORE_ROWS_KEYS, below, "count" => &text);
    m.width(&note) + cfg.units(1.0)
}

/// The **About link**'s button band — the plate the *Back to the keyboard
/// shortcuts.* / *About emuterra* link is drawn in.
///
/// ## Why a **function** and not a field of the layout
///
/// Because the link's **label** depends on the page's state (the page shows
/// one or the other) and the layout is built before the painter knows which;
/// and because the **hit** must be the **painted** band — so the painter and
/// the hit map ask this one function and cannot answer differently.
pub fn help_about_band(
    m: &Measurer,
    cfg: &ChromeConfig,
    about_line: &Band,
    label: &str,
    note_w: f32,
) -> Band {
    let tokens = crate::look::FormTokens::from(cfg);
    let inset = cfg.units(1.0);
    // The **back chevron** and the words: the button is the chevron, the gap
    // and the label.
    let chevron = tokens.button_h * 0.6;
    let width = chevron + tokens.button_gap + m.width(label) + tokens.button_pad;
    Band::at(
        about_line.x + inset,
        about_line.y,
        width.min((about_line.w - note_w - inset).max(0.0)),
        tokens.button_h.min(about_line.h),
    )
}

/// A colour with its **alpha** scaled by the panel's fade.
///
/// ## What the fade is
///
/// The window's own animation progress: **1.0** is the colour as it is written
/// down and **0.0** is invisible. It is the *only* thing the fade changes —
/// the colour itself never moves, so a fading panel is the same panel, not a
/// different one.
///
/// ## Why the alpha and not the colour
///
/// Because the dim (`scrim`) and the panel's plate are **translucent** roles:
/// the dim is a veil over the window and the plate is over the grid. Mixing
/// the colour towards the background would make a fading panel *grey*, which
/// is a different thing from a panel that is not there yet.
///
/// ## Why it is clamped
///
/// The progress is an eased number between 0 and 1, and the clamp is the
/// answer to a number that is not: a fade of 1.2 would draw the panel with an
/// alpha of 1.2, which the renderer would clamp on its own — and a fade of
/// −0.1 would draw it with a **negative** alpha, which is not a colour at all.
pub fn faded(colour: [f32; 4], fade: f32) -> [f32; 4] {
    let fade = if fade.is_finite() {
        fade.clamp(0.0, 1.0)
    } else {
        1.0
    };
    [colour[0], colour[1], colour[2], colour[3] * fade]
}

/// Fades everything a **layer** drew, with one number.
///
/// ## Why the whole layer and not two rectangles
///
/// The panel is a **plate**, its **words** and its **icon** — and a panel
/// whose plate is still invisible while its words are at full strength is a
/// panel whose words float over the window. So the fade is applied to the
/// layer the panel was drawn in: the dim, the plate, the words and the icon
/// all come up together.
///
/// The **two values that change** are then the dim's alpha and the panel's
/// own — one number for the dim, one for everything the panel draws — and
/// everything else in the window stays exactly where it is.
///
/// ## Why a fade of 1.0 changes nothing at all
///
/// The early return is the reason the picture with the animation **off** is
/// **byte for byte** the picture of before the wiring: not "the same to within
/// a rounding error", but the same bytes.
pub(super) fn fade_layer(c: &mut Chrome, start: (usize, usize, usize), fade: f32) {
    if fade >= 1.0 {
        return;
    }
    for r in &mut c.rects[start.0..] {
        r.color = faded(r.color, fade);
        r.border_color = faded(r.border_color, fade);
    }
    for l in &mut c.labels[start.1..] {
        l.color = faded(l.color, fade);
    }
    for i in &mut c.icons[start.2..] {
        i.color = faded(i.color, fade);
    }
}

/// Fills a whole band with one colour — today's exact quad, no radius and no border.
///
/// ## Why this is `Rect::solid` and not a rounded plate
///
/// A band is the **whole** area behind something: the window, the menu bar, the
/// sidebar. Rounding one would expose the surface underneath at the corner, and the
/// surface underneath is the window's own background — the same colour — so the
/// radius would be invisible at the outside corners and visible at the inside ones
/// against whatever the neighbouring band drew. A control's plate is where a radius
/// belongs; a band is not a control.
pub(crate) fn fill(c: &mut Chrome, band: &Band, color: [f32; 4]) {
    if band.is_empty() {
        return;
    }
    c.rects
        .push(Rect::solid(band.x, band.y, band.w, band.h, color));
}

/// Draws a control's **edge** into the same `rects` list [`fill`] writes.
///
/// ## One drawing, so a groove and a sunken field cannot drift apart
///
/// The status strip's grooves, the tree's twisty row and the active tab all ask
/// for an edge, and a bevel written out per painter is a bevel that differs
/// between two controls the day somebody moves a line. So the drawing is here
/// once, and it is the *painter's* half of [`crate::look::Edge`]: the model says
/// **which** edge, this says what one looks like.
///
/// ## The two lines are derived from `fill`, never read from a role
///
/// A role cannot say "lighter than what I am on": `surface_3` is the lightest
/// plane in the dark themes and the darkest in the light one, so a highlight
/// borrowed from it would be raised in one theme and sunken in the other. The
/// caller passes the colour the control is drawn on — its own fill, or the band
/// under a control that has no fill at rest — and the two lines are
/// [`crate::look::EDGE_STEP`] away from it (see
/// [`emuterra_session::colour::highlight`]).
///
/// ## The width is the settings' border, not a literal pixel
///
/// `cfg.border_px` is `ui.border_units × ui.spacing_unit` — 4 px at the shipped
/// defaults, 8 px when a person sets two units — so the bevel scales with the
/// chrome's grid and with the interface scale. A literal `1` here would be the
/// one distance in the window that ignored both keys. The schema's minimum for
/// `ui.border_units` is one unit, so a zero-width edge cannot come from a
/// settings file; the guard below is for a [`ChromeConfig`] built in a test and
/// for a **band** thinner than the line, whose rects would otherwise fall
/// outside the control they belong to.
///
/// ## Four rectangles, and why not one bordered one
///
/// A `Rect` can carry a border, and one bordered rectangle would be fewer calls.
/// It would also be **rounded** when `cfg.corner_radius` is not zero, and a
/// rounded bevel is not what a classic control's edge is: the corner of a bevel
/// is square, and the radius of the plate under it is the plate's own. Separate
/// solid rects also let each side own one colour, which a single `border_color`
/// cannot.
///
/// The horizontal lines own the corners; the vertical ones start below the top
/// line and stop above the bottom one, so a corner is painted once and the two
/// colours never overlap by half a pixel.
///
/// ## The etched frame's gap
///
/// [`Edge::Etched`] is the same lines in the shadow colour — a group box's frame
/// — with the **top line cut where the legend stands**. The hole is not a fixed
/// width: `gap` is the band the legend occupies, which the caller measures from
/// the legend's own width and its breathing room, so a longer legend widens the
/// hole instead of being cut in two.
///
/// Only the gap's left edge and width are read: the hole is in the top line, so
/// its height is the line's. The band is clamped to the frame, so a legend that
/// hangs over a corner cannot draw a negative-width piece. `None` — and every
/// edge that is not etched — leaves the top line whole.
pub fn paint_edge(
    c: &mut Chrome,
    band: &Band,
    edge: crate::look::Edge,
    fill: [f32; 4],
    gap: Option<Band>,
    cfg: &ChromeConfig,
) {
    paint_edge_with(c, band, edge, fill, gap, false, cfg);
}

/// The same frame with its **top left open**: the frame continues above the
/// band, as a group box scrolled above the property page does.
///
/// No rule is drawn across the band's top edge, and the two side lines start at
/// that edge instead of below it, so the frame reads as one box that continues
/// out of view rather than as a new box starting at the clip. The **styles**
/// stay the four in [`crate::look::Edge`]: an open top is a **state of this
/// frame**, not a style, and every other caller of [`paint_edge`] is unchanged.
pub fn paint_edge_open_top(
    c: &mut Chrome,
    band: &Band,
    edge: crate::look::Edge,
    fill: [f32; 4],
    cfg: &ChromeConfig,
) {
    paint_edge_with(c, band, edge, fill, None, true, cfg);
}

/// The one frame painter: four lines, or three when [`paint_edge_open_top`]'s
/// frame continues above the band.
pub(super) fn paint_edge_with(
    c: &mut Chrome,
    band: &Band,
    edge: crate::look::Edge,
    fill: [f32; 4],
    gap: Option<Band>,
    open_top: bool,
    cfg: &ChromeConfig,
) {
    use crate::look::Edge;
    if band.is_empty() {
        return;
    }
    // The line is the settings' border and never more than the band can hold: a
    // line wider than the band would put the right line left of the band's own
    // left edge, which is a quad outside the control it belongs to. **Half** the band
    // and not the whole of it, because the status strip's groove is exactly one
    // `ui.spacing_unit` wide (`widgets::status_cell`) and a one-line-wide band is not a
    // band any more: at its full width the left line and the right line are the same
    // rectangle, the right one is pushed last and paints over the left one, and the
    // groove stops being two lines. Measured at the shipped settings — a 4 px groove and
    // a 4 px border — the four lines were two rectangles, one of each colour.
    let p = cfg.border_px.min(band.w * 0.5).min(band.h * 0.5);
    if p <= 0.0 {
        return;
    }
    // A band shorter than the two horizontal lines would give the verticals a
    // negative height; the clamp keeps the quad a rectangle rather than an
    // upside-down one. An open top has one line fewer, and its verticals start
    // at the band's top edge — the frame continues above it.
    let inner = (band.h - if open_top { p } else { 2.0 * p }).max(0.0);
    let (light, dark) = (
        emuterra_session::colour::highlight(fill, crate::look::EDGE_STEP),
        emuterra_session::colour::shadow(fill, crate::look::EDGE_STEP),
    );
    // The top and the left are one colour, the bottom and the right the other;
    // which is which is the whole difference between a raised and a sunken edge.
    let (top, bottom) = match edge {
        Edge::Raised => (light, dark),
        Edge::Sunken => (dark, light),
        // A frame is a **line**: the shadow colour reads on a light surface, but on
        // a dark one it is nearly black on near-black and the frame vanishes (the
        // dark-theme group boxes of the Settings page and the form pages were
        // faint). So the line is the *highlight* where the surface is dark.
        Edge::Etched => {
            if (fill[0] + fill[1] + fill[2]) / 3.0 < 0.5 {
                (light, light)
            } else {
                (dark, dark)
            }
        }
        Edge::None => return,
    };
    // The top line, as the pieces either side of the legend's hole. With no gap
    // the hole is empty and the second piece is the whole line.
    let (hole_start, hole_end) = match (edge, gap) {
        (Edge::Etched, Some(g)) => (
            g.x.clamp(band.x, band.x + band.w),
            (g.x + g.w).clamp(band.x, band.x + band.w),
        ),
        _ => (band.x, band.x),
    };
    if !open_top {
        if hole_start > band.x {
            c.rects
                .push(Rect::solid(band.x, band.y, hole_start - band.x, p, top));
        }
        if hole_end < band.x + band.w {
            c.rects.push(Rect::solid(
                hole_end,
                band.y,
                band.x + band.w - hole_end,
                p,
                top,
            ));
        }
    }
    c.rects
        .push(Rect::solid(band.x, band.y + band.h - p, band.w, p, bottom));
    let vertical_y = if open_top { band.y } else { band.y + p };
    c.rects.push(Rect::solid(band.x, vertical_y, p, inner, top));
    c.rects.push(Rect::solid(
        band.x + band.w - p,
        vertical_y,
        p,
        inner,
        bottom,
    ));
}

/// Fills a band with a **rounded, optionally bordered** plate — `cfg.corner_radius`
/// wide, and a one-hairline border if the look carries one.
///
/// The one place a chrome rect asks for a shape, and a function rather than a literal
/// at each of the eight call sites because the shape is a decision about the whole
/// window's look: a radius written out per button is a radius that will differ
/// between two buttons the day somebody types it twice.
pub(crate) fn plate(c: &mut Chrome, band: &Band, look: &crate::look::Look, cfg: &ChromeConfig) {
    plate_with_radius(c, band, look, cfg, cfg.corner_radius)
}

/// The same plate with **its own** corner radius.
///
/// ## Why a menu row asks for a **square** one
///
/// The rounded rectangle is the chrome's idiom for a **panel** and a
/// **button** — a shape that stands on its own. A menu row is a line in a
/// list: its highlight is a **rectangle**, and rounded corners show the panel
/// through them, so the plate reads as a button that is not there.
///
/// The radius is a **parameter** and not a second plate, so the two cannot
/// drift: the fill, the border and the "no fill means a border" rule are
/// [`plate`]'s, and only the shape of the corner is the caller's.
pub(crate) fn plate_with_radius(
    c: &mut Chrome,
    band: &Band,
    look: &crate::look::Look,
    cfg: &ChromeConfig,
    radius: f32,
) {
    let hairline = crate::look::FormTokens::from(cfg).hairline;
    plate_with_radius_and_width(c, band, look, cfg, radius, hairline)
}

/// The same plate with **its own** border width.
///
/// ## Why the width is a parameter
///
/// Because the forms polish's panel frame is **one pixel** and the window's
/// `border_px` is the **grid's** step — four pixels at the shipped settings.
/// A four-pixel frame around a panel is a picture frame, and a panel drawn with
/// one is a panel. The border's width is part of how the thing is composed, and
/// a caller that could not say so would be stuck with the grid's step.
pub(crate) fn plate_with_radius_and_width(
    c: &mut Chrome,
    band: &Band,
    look: &crate::look::Look,
    cfg: &ChromeConfig,
    radius: f32,
    border_px: f32,
) {
    if band.is_empty() {
        return;
    }
    // ## A look with **no fill** is drawn as its border, not skipped
    //
    // `Interaction::Focused` is exactly that — "no fill, an `accent` border" — and the
    // `return` that used to sit here dropped it. The Windows capture of `--show-dialog
    // host-key-unknown` measured the consequence: **zero** accent-coloured pixels
    // anywhere in the buttons row, so the dialog that says "the default is Cancel" drew
    // nothing that said which button `Enter` presses. Every other focused element went
    // through [`outline`], which is why only the **buttons** row of a modal was missing
    // its edge, and why the defect survived every unit test: each of them asked whether
    // the *decision* was Cancel (it was) rather than whether the *ring* was painted.
    //
    // So the fill is optional and the border is not, which is what the type has always
    // meant.
    let Some(fill) = look.fill else {
        if let Some(border) = look.border {
            outline(c, band, cfg, border);
        }
        return;
    };
    let mut rect = Rect::solid(band.x, band.y, band.w, band.h, fill).rounded(radius);
    if let Some(border) = look.border {
        rect = rect.bordered(border_px, border);
    }
    c.rects.push(rect);
}

/// Draws a band's **border only** — no fill — one hairline wide and
/// `cfg.corner_radius` round. A frame in the accent says where the keyboard or
/// the choice is, and takes the focus ring's width.
///
/// [`plate`] is the fill case and returns early when the look carries no fill, which is
/// exactly [`crate::look::Interaction::Focused`]'s answer: "no fill, an `accent` border".
/// Without this a focused row would have been drawn with `plate` and lost its only
/// edge.
pub(crate) fn outline(c: &mut Chrome, band: &Band, cfg: &ChromeConfig, color: [f32; 4]) {
    let tokens = crate::look::FormTokens::from(cfg);
    let width = if color == cfg.accent {
        tokens.focus_ring_w.max(tokens.hairline)
    } else {
        tokens.hairline
    };
    if band.is_empty() || width <= 0.0 {
        return;
    }
    c.rects.push(
        Rect::solid(band.x, band.y, band.w, band.h, [0.0; 4])
            .rounded(cfg.corner_radius)
            .bordered(width, color),
    );
}

/// A band's **one-pixel frame** in the token set's `divider` colour: the quiet
/// frame of a pane or an area. [`outline`] is the grid's step wide (four pixels
/// at the shipped settings), which on a pane is a picture frame.
pub(crate) fn outline_hairline(c: &mut Chrome, band: &Band, cfg: &ChromeConfig) {
    let tokens = crate::look::FormTokens::from(cfg);
    if band.is_empty() || tokens.hairline <= 0.0 {
        return;
    }
    c.rects.push(
        Rect::solid(band.x, band.y, band.w, band.h, [0.0; 4])
            .rounded(cfg.corner_radius)
            .bordered(tokens.hairline, tokens.divider),
    );
}

/// The **focus ring**: `ui.focus_ring_px` of `accent`, inside a band, with no fill.
///
/// ## Why not [`outline`]
///
/// Because `outline` is `cfg.border_px` — a hairline — and the ring is the
/// **focus** width the schema owns in `ui.focus_ring_px`. The quick-connect field
/// already draws its ring at that width; this is the same rule for a tab and a tree
/// row, and one function rather than two inscriptions of "2 px accent".
pub(crate) fn focus_ring(c: &mut Chrome, band: &Band, cfg: &ChromeConfig) {
    if band.is_empty() || !cfg.focus_ring.enabled || cfg.focus_ring.width_px <= 0.0 {
        return;
    }
    c.rects.push(
        Rect::solid(band.x, band.y, band.w, band.h, [0.0; 4])
            .rounded(cfg.corner_radius)
            .bordered(cfg.focus_ring.width_px, cfg.accent),
    );
}

/// The **focus ring** of a control: a 2 px `accent` ring **on the control's own
/// edge**.
///
/// ## Why on the edge and not outside it
///
/// A control sits 4 px from its neighbours and from the help line under it, so
/// the ring ran over the text of the row it belonged to. On the edge it
/// replaces the control's rim while the control has the keyboard (the way
/// Fluent's fields show focus): it says where the keyboard is and it never
/// covers anything outside the control.
///
/// The function keeps its name because eighteen painters call it; what it
/// draws is the one rule above.
pub(crate) fn focus_ring_outside(c: &mut Chrome, band: &Band, cfg: &ChromeConfig) {
    let tokens = crate::look::FormTokens::from(cfg);
    if band.is_empty() || !cfg.focus_ring.enabled || tokens.focus_ring_w <= 0.0 {
        return;
    }
    let ring = focus_ring_band(*band, cfg);
    c.rects.push(
        Rect::solid(ring.x, ring.y, ring.w, ring.h, [0.0; 4])
            .rounded(cfg.corner_radius)
            .bordered(tokens.focus_ring_w, tokens.focus),
    );
}

/// The rectangle the focus ring is drawn in: the control's **own** band.
///
/// One function, because the painter draws the ring here and a test reads it
/// here: a test that recomputed the ring's rectangle would be a second answer
/// to "where is the ring". The ring never reaches outside this band.
pub fn focus_ring_band(band: Band, _cfg: &ChromeConfig) -> Band {
    band
}

/// The **top of the line box** of one line of text, centred in a band.
///
/// ## Why the line box and not the em
///
/// A `Label`'s `y` is the top of its line box — `pipeline::build_chrome` puts every glyph
/// at `label.y + ascent`, from the face's own metrics. So the thing to centre in a band
/// is `Measurer::line_height()`, and centring `px` instead is wrong by
/// `(line − px) / 2` at **both** ends: 1.26 px of a 12 px line.
///
/// That is not a rounding argument. The Windows capture of this layout showed the
/// quick-connect hint with its **top under the field's own border**, and half of why was
/// this function. Every band in the window uses it, so the fix moves the menu bar, the
/// toolbar, the tree, the tabs and the bottom bar by that same fraction — all of them
/// **downwards**, because a line is taller than its em and the baseline used to sit low.
pub(super) fn text_y(band: &Band, m: &Measurer) -> f32 {
    band.y + (band.h - m.line_height()).max(0.0) * 0.5
}

/// The **caret's** band inside a text field: the bar that says "this text is edited
/// here".
///
/// ## The rule, and where it comes from
///
/// The **modal input's** rule, unchanged: `Band::at(x, text_y(..).round(), 2.0,
/// m.line_height())` — the caret is **on the text's own line**, it is as **tall** as
/// that line, and its top is **rounded** so the bar and the label it belongs to are
/// the same number of pixels.
///
/// ## Why the old arithmetic was wrong
///
/// The quick-connect caret and the search bar's caret used `y - m.px * 0.75`, as if
/// `text_y` were a **baseline**. It is the **top of the line box**: a label is drawn
/// at `label.y + ascent`, so `y` is already where the line begins. Subtracting
/// three quarters of an em from it puts the bar **above** the text it belongs to —
/// and, in the search bar, **outside the field**, because the field's own text box
/// is exactly one line tall and starts at the bar's inner edge.
///
/// The bar is also drawn with `m.px` (the em) as its height, while the text is
/// `m.line_height()` tall — the face's own line, which is **taller** than its em by
/// about a fifth. A caret of the em's height on the line's top is a caret that
/// does not reach the bottom of the text it marks.
///
/// ## Why one function and not two
///
/// The modal input, the quick-connect field and the search bar are **three** fields
/// that want the same bar. Three copies of the arithmetic are three answers, and the
/// two that were wrong were wrong **differently**. The painters call this; the tests
/// ask it.
pub fn field_caret_band(inner: Band, caret_x: f32, m: &Measurer) -> Band {
    let scale = (m.px / 13.0).max(1.0);
    let w = text_caret_w(scale);
    Band::at(
        text_caret_x(caret_x, w).max(inner.x),
        text_y(&inner, m).round(),
        w,
        m.line_height(),
    )
}

/// The text caret's width: **one** pixel per whole step of scale, the width
/// of the system's own caret. A 2 px bar at 100 % is wider than the gap
/// between two glyphs and always lands on one of them.
pub fn text_caret_w(scale: f32) -> f32 {
    scale.round().max(1.0)
}

/// Where a text caret of width `w` stands for the glyph boundary `boundary`:
/// in the pixel column the boundary falls in.
///
/// The interface face puts almost no bearing on a glyph's left and about a
/// pixel and a half on its right, so the next glyph's ink begins at the
/// boundary's own column and the previous glyph's ends a column or more before
/// it. Measured on the *New session* field at 100 %: a 2 px bar
/// rounded up covered the next digit and stood a gap after the last one, and a
/// bar one column further left touched the previous digit; the pixel column
/// the boundary falls **in** is the empty one between the two inks.
pub fn text_caret_x(boundary: f32, w: f32) -> f32 {
    let _ = w;
    boundary.floor().max(0.0)
}

/// Draws one icon of `edge` px at `(x, y)`, and reports whether the window could.
///
/// ## The rounding, and the `.max(1.0)`
///
/// Copied from `tool_button` for the reason it is written down there: the resolver's
/// cache key is a `u32`, so `20 × 1.275 = 25.5` would be **two** entries and two
/// rasterisations of one size, and a size of zero is the division `resvg` refuses.
///
/// ## `false` means "nothing is drawn", and that is right for these callers
///
/// A tree row, a tab and a side tab all have a **label beside the icon**, so an icon
/// that cannot be rasterised leaves a row that reads as text and not as a broken control.
/// The toolbar is the one place with no label to fall back on in the same way, so
/// `tool_button` keeps its own "the label's first letter on a plate".
pub(super) fn icon_quad(
    c: &mut Chrome,
    icons: crate::icons::IconResolver<'_>,
    id: crate::icons::IconId,
    x: f32,
    y: f32,
    edge: f32,
) -> bool {
    let px = edge.round().max(1.0) as u32;
    match icons(id, px) {
        Some(image) => {
            c.icons.push(emuterra_termgpu::pipeline::IconQuad::new(
                x, y, edge, edge, image,
            ));
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod frame_tests {
    use super::*;

    /// A panel, a button and an outline are framed by one hairline, not by the
    /// grid's step.
    #[test]
    fn a_frame_is_one_hairline_at_every_scale() {
        for theme in emuterra_session::themes::names() {
            for scale in [1.0f32, 1.5, 2.0] {
                let mut s = emuterra_session::Settings::default();
                s.set("ui.theme", theme).expect("a theme");
                let cfg = ChromeConfig::from_settings_with_scale(&s, scale);
                let hairline = crate::look::FormTokens::from(&cfg).hairline;
                let band = Band::at(0.0, 0.0, 200.0, 40.0);
                let look = crate::look::Look {
                    fill: Some(cfg.surface_2),
                    border: Some(cfg.border),
                    ..crate::look::surface_for(crate::look::Interaction::Rest, &cfg)
                };
                let mut c = Chrome::plain([0.0; 4], 1.0, 1.0, 1, 1);
                c.rects.clear();
                plate(&mut c, &band, &look, &cfg);
                plate_with_radius(&mut c, &band, &look, &cfg, 0.0);
                outline(&mut c, &band, &cfg, cfg.border);
                for rect in &c.rects {
                    assert_eq!(rect.border, hairline, "{theme} at {scale}");
                }
            }
        }
    }
}
