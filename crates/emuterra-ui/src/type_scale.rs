//! The three levels of the window's type, and the height of a row.
//!
//! ## Why this is its own module
//!
//! Both answers are read by more than one painter, so they are written **once**, here, and every
//! caller asks this module instead of doing the arithmetic itself.
//!
//! ## Everything is derived, and there is no second default
//!
//! The three sizes are the existing [`TYPE_SCALE`](emuterra_session::design::TYPE_SCALE) (or
//! `ui.type_scale`) — 11, 13 and 15 pt — converted to pixels with the chrome's own
//! `terminal.px_per_pt` and multiplied by the chrome's own `scale`. There is **no new settings
//! key** and no copy of a default in this file.
//!
//! The row height is the measured line plus `2 x` the density's padding, rounded **up**
//! to the `ui.spacing_unit` grid. The two inputs are the face the painter draws with and
//! the same [`ChromeConfig`], so a row cannot be one height in the painter and the same
//! row's band another height in the hit map.
//!
//! ## What this is **not**
//!
//! A new level is therefore a number and a weight, never a new face or a new pipeline.

use emuterra_termgpu::pipeline::FaceId;

use crate::chrome::{ChromeConfig, Measurer};

/// Which of the three levels a piece of chrome text is.
///
/// Named rather than numbered for the reason
/// [`TypeStep`](emuterra_session::design::TypeStep) is: "the panel's own title" and
/// "the same words as a hint" are two intents, and a `0` does not say which.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Level {
    /// The largest: a modal's title bar, a section heading.
    Title,
    /// The default: a setting's name, a value, a menu row.
    Body,
    /// The smallest: a description, a `Default: …` line, a hint column.
    Help,
}

/// Built by [`TypeScale::from_chrome`] and never written out by hand: a painter that
/// carried `17.33` would be the second copy of a type scale the schema already owns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypeScale {
    /// `TYPE_SCALE[2]` — 15 pt — in pixels.
    pub title_px: f32,
    /// `TYPE_SCALE[1]` — 13 pt — in pixels.
    pub body_px: f32,
    /// `TYPE_SCALE[0]` — 11 pt — in pixels.
    pub help_px: f32,
}

impl TypeScale {
    /// The three sizes at the chrome's own scale.
    ///
    /// ## The two multipliers, and why they are the chrome's
    ///
    /// * `terminal.px_per_pt` is the points-to-pixels conversion the whole window uses,
    ///   so a type scale in points means the same size as the terminal's font in points.
    /// * [`ChromeConfig::scale`] is the interface's **own** scale — `ui.ui_scale` times
    ///   the window's factor and the runtime zoom — so a zoom that enlarges every band
    ///   enlarges the type inside it by the same number. A type scale read at an
    ///   unscaled size would be text that shrinks inside a window that grew.
    ///
    /// Both already live in the [`ChromeConfig`], which is why this function takes the
    /// config and not a `Settings`: a painter never reads the schema.
    pub fn from_chrome(cfg: &ChromeConfig) -> Self {
        let px = |step: usize| cfg.type_scale_pt[step] * cfg.px_per_pt * cfg.scale;
        Self {
            title_px: px(2),
            body_px: px(1),
            help_px: px(0),
        }
    }

    /// The size of one level, in physical pixels.
    pub fn px(&self, level: Level) -> f32 {
        match level {
            Level::Title => self.title_px,
            Level::Body => self.body_px,
            Level::Help => self.help_px,
        }
    }
}

/// The height of **one content row** — a panel's — in pixels.
///
/// A drop-down's row is not this one: a classic menu is a packed list whose
/// other side of padding is the panel's, and its height is
/// [`crate::widgets::menu_row_height`]. Both numbers live in the vocabulary so
/// neither the menu nor a panel invents its own.
///
/// ## The rule, and where each part comes from
///
/// ```text
/// ceil(line_height) + 2 * density.pad_px(spacing_unit), rounded up to spacing_unit
/// ```
///
/// * the **line** is the face's own box, not the em — [`Measurer::line_height`] explains
///   why centring `px` instead of the line is wrong by `(line - px) / 2` at both ends;
/// * the **padding** is [`ChromeConfig::density`]'s, so `ui.density` moves the air around
///   the text as it moves every other band's padding, and `ui.spacing_unit` sizes it;
/// * the **rounding up** is what keeps the row on the window's grid. A row of 23 px at a
///   4 px unit would put every alternate row half a pixel off the rhythm the bands around
///   it are drawn on.
///
/// ## Why `ceil` on the line
///
/// A line box is not a whole number of pixels — Inter at 12 px asks for 14.52 — and half a
/// pixel of padding above and below is a row whose text sits one pixel lower in one frame
/// than the next. The ceiling is taken on the **line** before the padding is added so the
/// number of pixels the text occupies is one a rectangle can have; the final rounding is
/// the grid's.
///
/// A menu row used to be `density.pad_px(2.0).max(12.0)` — **12 px** at the shipped
/// `ui.spacing_unit = 4`, while the text line is 14.52 px tall. A row shorter than its own
/// text is a row that clips: the caps of one item touch the descenders of the next. This
/// function cannot return less than the line, because the padding is added and the result
/// is rounded up.
pub fn row_height(m: &Measurer<'_>, cfg: &ChromeConfig) -> f32 {
    let pad = 2.0 * cfg.density.pad_px(cfg.spacing_unit);
    on_grid(m.line_height().ceil() + pad, cfg)
}

/// `value` rounded **up** to the `ui.spacing_unit` grid.
///
/// `spacing_unit` is the schema's **unscaled** grid (see [`ChromeConfig::spacing_unit`]),
/// and that is deliberate: a row measured at a zoomed line height still lands on the same
/// rhythm as the bands around it, because those are laid out on the same unit.
///
/// A grid of zero or less cannot divide anything, and the answer is then the value that
/// was asked for — the same fallback [`Density::pad_px`](emuterra_session::design::Density::pad_px)
/// takes for a misconfigured unit.
///
/// ## Why this is `pub`
///
/// Making the rounding `pub` for them is also what lets [`crate::widgets`] use **this** conversion
/// rather than a second `ceil`: a measured distance is not on the grid — Inter at 12 px sets a line
/// of 14.52 px — and two spellings of where the grid is would be one too many.
pub fn on_grid(value: f32, cfg: &ChromeConfig) -> f32 {
    let unit = cfg.spacing_unit;
    if unit <= 0.0 || !unit.is_finite() {
        return value;
    }
    (value / unit).ceil() * unit
}

/// The face a level is drawn with.
///
/// The title is the **strong** face and everything else is the regular one: that is the
/// whole reason the renderer carries two UI weights (`ui.font_weights`), and a title in
/// the regular face at 15 pt would be a larger body line rather than a heading.
pub fn face_for(level: Level) -> FaceId {
    match level {
        Level::Title => FaceId::UI_STRONG,
        Level::Body | Level::Help => FaceId::UI,
    }
}

/// The type scale of a panel, a dialog window and a page, in **physical
/// pixels**: body 14/20, help 12/16, title 20/28 semibold, section 14 semibold.
///
/// These are pixels at scale 1 and are multiplied by [`ChromeConfig::scale`] only.
/// They do not go through `terminal.px_per_pt`: the chrome's own `ui.type_scale`
/// (11/13/15 pt) belongs to the terminal chrome, and the schema default lives
/// outside this crate's lane, so the panels read the design table instead.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DialogType {
    /// Body and control text.
    pub body_px: f32,
    /// The body's line height.
    pub body_line: f32,
    /// Help and caption text.
    pub help_px: f32,
    /// The help text's line height.
    pub help_line: f32,
    /// A panel's title (semibold).
    pub title_px: f32,
    /// The title's line height.
    pub title_line: f32,
    /// A section header (semibold).
    pub section_px: f32,
}

impl DialogType {
    /// The sizes at the chrome's own scale.
    pub fn from_chrome(cfg: &ChromeConfig) -> Self {
        let t = crate::design::tokens(cfg).type_size;
        Self {
            body_px: t.body,
            body_line: t.body_line,
            help_px: t.secondary,
            help_line: t.secondary_line,
            title_px: t.dialog_title,
            title_line: t.dialog_title_line,
            section_px: t.section,
        }
    }
}
