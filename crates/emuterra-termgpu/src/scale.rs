//! The scales, and the one place they multiply.
//!
//! ## Why this module exists
//!
//! A window is drawn in **physical pixels**, and two numbers say how big
//! things are in them: the **surface's scale factor** (what the display server
//! says the window's pixels are worth — 2.0 on a HiDPI panel) and the person's
//! **`ui.ui_scale`** (what they asked for). Multiplying them in two places is
//! how a window ends up with a terminal at 1.0 and a menu bar at 2.0, and the
//! symptom looks like a layout fault rather than two numbers.
//!
//! So [`effective_scale`] is the **only** function that multiplies them, and
//! everything downstream — the cell size, the chrome's metrics, the icon raster
//! size — asks it.
//!
//! ## The asymmetry, and why a test has to carry it
//!
//! `surface × ui` is commutative, so a test that only ever uses one scale
//! cannot tell a multiplication from a swap of its arguments. The case that
//! tells them apart is `dpi_aware = false`, where the answer is the **person's**
//! scale alone: `effective_scale(1.25, 2.0, false)` is `2.0`, and a swapped
//! multiplication would answer `1.25`. That is the case
//! `tests/hidpi.rs::the_scales_are_multiplied_in_one_place` carries, and the
//! mutation it is checked against swaps the two arguments.

use emuterra_session::Settings;

/// A number a scale may be, or the number that means "no scaling".
///
/// ## Why a bad scale is **one** and not an error
///
/// A scale of `0` makes every cell zero pixels tall, and a cell of zero height
/// divides by zero in the vertex shader; a `NaN` takes the whole frame with it
/// on some drivers. A scale that is not a number at all is a broken settings
/// file, and a window that refuses to open over one is a worse failure than a
/// window that opens at the ordinary size. So the answer is `1.0` — and it is
/// the answer **here**, once, rather than in each of the callers.
fn sane(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

/// The scale everything is drawn at.
///
/// `surface_scale` is the window's own scale factor and `ui_scale` is the
/// person's `ui.ui_scale`. With `dpi_aware` **true** the two multiply — the
/// panel's pixels are worth what the panel says they are worth, and the person
/// may still want everything bigger. With `dpi_aware` **false** the surface's
/// factor is ignored, and the person's scale alone decides.
///
/// ## Why `false` is not "the same as 1.0"
///
/// A compositor that reports `1.5` on a panel the person has at 100 % would
/// otherwise draw the whole window at 150 % — including the text, which is
/// then soft, because the glyphs are rasterised for a size the panel is not
/// showing at. `false` is the way to say *draw it at the size the schema says*.
///
/// ## The multiplication is here and nowhere else
///
/// A caller that needs a scaled number asks for it here. A caller that
/// multiplies a scale by something else is a second place, and the two would
/// disagree the first time `dpi_aware` was turned off.
pub fn effective_scale(surface_scale: f32, ui_scale: f32, dpi_aware: bool) -> f32 {
    let surface = sane(surface_scale);
    let ui = sane(ui_scale);
    if dpi_aware {
        surface * ui
    } else {
        ui
    }
}

/// The effective scale, read out of the settings and the window's factor.
///
/// The two settings are read **here** and not by the caller, because the
/// caller's job is to know the surface's scale factor and this function's job
/// is to know what it means.
pub fn effective_scale_from_settings(s: &Settings, surface_scale: f32) -> f32 {
    effective_scale(
        surface_scale,
        s.num_or_default("ui.ui_scale"),
        s.bool_or_default("ui.dpi_aware"),
    )
}

/// One cell's edge, in **physical pixels**.
///
/// The base size is the face's own size in points turned into pixels; the scale
/// is the effective one. The result is **rounded**, because a cell's width is
/// multiplied by the column index in the vertex shader and a fractional width
/// puts every second column across a texel boundary.
pub fn cell_px(base_px: f32, scale: f32) -> f32 {
    (base_px * sane(scale)).round().max(1.0)
}

/// The **phase** of a horizontal position: how far past a whole pixel it is,
/// quantised into `steps`.
///
/// ## What a phase is for
///
/// The grid's origin is not always a whole number of pixels — a sidebar of
/// `243.5` px puts the grid's first column at `243.5` — and the whole-pixel
/// rule rounds that away. Rounding it away is *correct* for the sampling (the
/// glyph is drawn on a texel boundary, so it is not smeared), but it moves the
/// text by up to half a pixel, and the text is then a little to the left of
/// where the layout says it is.
///
/// The phase keeps the **remainder** in a bounded number of buckets: the
/// glyph's bitmap is shifted by `phase / steps` of a pixel when it is
/// rasterised, so the ink lands where the layout put it while the sampling
/// stays on whole texels. The number of buckets is the number of atlas
/// variants a glyph may have — the reason the atlas's key carries a phase at
/// all.
///
/// ## Why `steps = 1` is today's behaviour, exactly
///
/// With one step there is one phase, it is `0`, and the bitmap is not shifted:
/// the glyph keys are byte-identical to the ones before this existed.
pub fn subpixel_phase(position_px: f32, steps: u32) -> u8 {
    if steps <= 1 || !position_px.is_finite() {
        return 0;
    }
    let fraction = position_px - position_px.floor();
    // The fraction is in `[0, 1)`, so the product is in `[0, steps)`; the
    // `rem` is only there for the floating-point case where the product rounds
    // up to `steps` exactly.
    ((fraction * steps as f32).round() as u32 % steps) as u8
}

/// The shift a phase means, in pixels.
///
/// `phase / steps`, and `0` for the phase `0` — which is what makes one step
/// the behaviour that existed before this module.
pub fn phase_offset_px(phase: u8, steps: u32) -> f32 {
    if steps <= 1 {
        return 0.0;
    }
    f32::from(phase) / steps as f32
}

/// Which renderer the window uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RendererChoice {
    /// The GPU path, and the software path when the machine has no adapter.
    Auto,
    /// The GPU path, and a **refusal** when there is no adapter.
    Gpu,
    /// The software path, whatever the machine has.
    Cpu,
}

impl RendererChoice {
    /// The choice the settings ask for.
    ///
    /// A name the schema does not have is `Auto`, because a settings file that
    /// names a renderer this build does not know should not stop the window
    /// from opening.
    pub fn from_settings(s: &Settings) -> Self {
        match s.str_or_default("ui.renderer") {
            "gpu" => Self::Gpu,
            "cpu" => Self::Cpu,
            _ => Self::Auto,
        }
    }

    /// The name the settings file holds, for the sentence the status strip shows.
    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Gpu => "gpu",
            Self::Cpu => "cpu",
        }
    }

    /// Whether the software path is **required**, rather than a fallback.
    pub fn forces_cpu(self) -> bool {
        matches!(self, Self::Cpu)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scales_multiply_only_when_the_display_is_followed() {
        assert_eq!(effective_scale(2.0, 1.0, true), 2.0);
        assert_eq!(effective_scale(1.0, 1.5, true), 1.5);
        assert_eq!(effective_scale(1.25, 2.0, true), 2.5);
        // **The** case: with the display not followed, the answer is the
        // person's scale alone, and a swapped multiplication would answer
        // `1.25`. This is the case the mutation is checked against.
        assert_eq!(effective_scale(1.25, 2.0, false), 2.0);
        assert_eq!(effective_scale(2.0, 1.25, false), 1.25);
    }

    #[test]
    fn a_scale_that_is_not_a_number_is_one() {
        assert_eq!(effective_scale(f32::NAN, 1.0, true), 1.0);
        // A scale of `0` is not a number either: it is the one that would
        // make every cell zero pixels tall. The **other** scale still counts,
        // because a bad *person's* scale does not make the display's factor
        // disappear.
        assert_eq!(effective_scale(2.0, 0.0, true), 2.0);
        assert_eq!(effective_scale(-1.0, 1.0, true), 1.0);
        assert_eq!(effective_scale(f32::INFINITY, 1.0, true), 1.0);
        assert_eq!(effective_scale(2.0, f32::NAN, false), 1.0);
    }

    #[test]
    fn a_cell_is_a_whole_number_of_pixels() {
        assert_eq!(cell_px(8.0, 1.0), 8.0);
        assert_eq!(cell_px(8.0, 1.5), 12.0);
        assert_eq!(cell_px(8.0, 2.0), 16.0);
        // A cell of zero pixels is a division by zero in the vertex shader.
        assert_eq!(cell_px(8.0, 0.0), 8.0);
    }

    #[test]
    fn the_phase_of_a_whole_pixel_is_zero() {
        assert_eq!(subpixel_phase(10.0, 4), 0);
        assert_eq!(subpixel_phase(10.25, 4), 1);
        assert_eq!(subpixel_phase(10.5, 4), 2);
        assert_eq!(subpixel_phase(10.75, 4), 3);
        // One step is today's behaviour: one phase, and it is zero.
        assert_eq!(subpixel_phase(10.25, 1), 0);
        assert_eq!(subpixel_phase(10.25, 0), 0);
    }
}
