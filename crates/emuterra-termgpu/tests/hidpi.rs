//! HiDPI: the scales, the cell they produce, and the grid that follows.
//!
//! ## What this file is for
//!
//! The window is drawn in **physical pixels**, and two numbers say how big
//! things are in them: the **surface's scale factor** (what the display server
//! says the window's pixels are worth) and the person's **`ui.ui_scale`**. The
//! plan's rule is that they are multiplied in **one** place, and this file is
//! what holds that rule.
//!
//! ## The asymmetry, and why it is here
//!
//! A multiplication is commutative, so a test that only ever multiplies two
//! scales cannot tell a multiplication from a swap of its arguments. The case
//! that tells them apart is `ui.dpi_aware = false`, where the answer is the
//! **person's** scale alone: `effective_scale(1.25, 2.0, false)` is `2.0`, and
//! a swapped multiplication would answer `1.25`.
//!
//! That is the mutation this file is checked against: swapping `ui_scale` and
//! `surface_scale` inside `effective_scale` has to make
//! `the_scales_are_multiplied_in_one_place` red.

use emuterra_session::Settings;
use emuterra_termgpu::atlas::load_font;
use emuterra_termgpu::metrics::RenderMetrics;
use emuterra_termgpu::scale::effective_scale;

/// The face the window ships with.
fn cascadia() -> fontdue::Font {
    load_font(include_bytes!(
        "../../../assets/fonts/CascadiaMono-Regular.ttf"
    ))
    .expect("the bundled Cascadia Mono loads")
}

/// The schema's own defaults.
fn schema() -> Settings {
    Settings::default()
}

/// The scales are multiplied in **one** place, and the product is the answer.
///
/// The four cases are chosen so that a **swap** of the two arguments changes
/// at least one of them: `1.25 × 2.0` and `2.0 × 1.25` are the same product,
/// but the `dpi_aware = false` cases are not — the person's scale alone is the
/// answer there, and the surface's factor is not part of it.
#[test]
fn the_scales_are_multiplied_in_one_place() {
    assert_eq!(
        effective_scale(2.0, 1.0, true),
        2.0,
        "a 2× display with the person's own scale of 1"
    );
    assert_eq!(effective_scale(1.0, 1.5, true), 1.5);
    assert_eq!(effective_scale(1.25, 2.0, true), 2.5);
    // **The** case: the display is not followed, so the person's scale alone
    // decides — and a swapped multiplication would answer `1.25`.
    assert_eq!(
        effective_scale(1.25, 2.0, false),
        2.0,
        "with `ui.dpi_aware = false` the surface's factor is not part of the answer"
    );
    assert_eq!(effective_scale(2.0, 1.25, false), 1.25);
}

/// The cell is a **whole number of pixels** at every scale, and it is the
/// base multiplied by the scale.
///
/// A fractional cell width puts every second column across a texel
/// boundary, so the rounding is the rule and not a detail.
#[test]
fn the_cell_is_a_whole_number_of_pixels_at_every_scale() {
    let font = cascadia();
    let base = RenderMetrics::from_settings_and_font(&schema(), &font);
    // The **unscaled** base: the face's own size in pixels. The rule is
    // `round(base × scale)` and not `round(round(base) × scale)` — the two
    // differ at 1.5×, and the first is the right one.
    let base_px = base.font_pt * base.px_per_pt;
    let base_width = base_px * base.advance_em * base.cell_aspect;
    let base_height = base_px * base.line_height;
    for scale in [1.0f32, 1.5, 2.0] {
        let scaled = base.with_scale(scale);
        assert_eq!(
            scaled.cell_width,
            (base_width * scale).round(),
            "the cell width at {scale}×"
        );
        // The glyphs keep the size they always had, and the cell is the face's
        // **whole line** at that size, rounded up.
        let glyph = (base_height * scale).round();
        assert_eq!(scaled.glyph_px(), glyph, "the glyph size at {scale}×");
        assert_eq!(
            scaled.cell_height,
            (glyph * base.line_em - 1e-3).ceil(),
            "the cell height at {scale}×"
        );
        assert!(scaled.cell_height >= glyph, "the cell holds the glyph");
        assert_eq!(
            scaled.cell_width.fract(),
            0.0,
            "a cell width is a whole number of pixels"
        );
    }
}

/// The **grid** follows the cell: a bigger cell is fewer columns.
///
/// The window's size is in pixels and does not change when the display's scale
/// does — so the number of columns is what changes, and it is what a person
/// sees when a window moves to another display.
#[test]
fn the_grid_follows_the_cell() {
    let font = cascadia();
    let base = RenderMetrics::from_settings_and_font(&schema(), &font);
    let width = 800.0f32;
    let columns = |m: &RenderMetrics| (width / m.cell_width).floor() as u32;
    let at_1 = columns(&base);
    let at_2 = columns(&base.with_scale(2.0));
    assert!(
        at_2 < at_1,
        "twice the cell is fewer columns: {at_1} at 1× and {at_2} at 2×"
    );
    // **The cell is the invariant; the column count is a floor of a division.**
    // The cell is a whole number of pixels (the metrics round it), and the base
    // cell can be a half pixel: 7.5 px rounds to 8 px at 1× and to 15 px at 2×,
    // so an 800 px window holds 100 columns and 53 — not 100 and 50. The
    // rounding is counted once in the cell and twice in the columns, so the
    // bound is on the cell: twice the base cell, to the pixel.
    let cell_1 = base.cell_width;
    let cell_2 = base.with_scale(2.0).cell_width;
    assert!(
        (cell_2 - 2.0 * cell_1).abs() <= 1.0,
        "twice the cell is about twice the cell: {cell_1} at 1× and {cell_2} at 2×"
    );
}

/// The metrics carry the scale, and applying it twice is the same as once.
///
/// The second half matters because a scale change arrives **after** a zoom:
/// `with_scale` recomputes the cell from the *inputs* (`font_pt`,
/// `px_per_pt`, `advance_em`) and not from the current cell size, so a zoom is
/// not undone by the scale that follows it.
#[test]
fn the_scale_is_carried_and_is_idempotent() {
    let font = cascadia();
    let base = RenderMetrics::from_settings_and_font(&schema(), &font);
    let twice = base.with_scale(2.0).with_scale(2.0);
    let once = base.with_scale(2.0);
    assert_eq!(twice.cell_width, once.cell_width);
    assert_eq!(twice.cell_height, once.cell_height);
    assert_eq!(twice.scale, 2.0);
}

/// A zoom keeps the scale.
///
/// The zoom changes the **font size**; the scale changes the **display**. A
/// zoom that dropped the scale would draw the text at half the size of the
/// cell it is in, on a HiDPI display — which is the defect the scale was added
/// to fix.
#[test]
fn a_zoom_keeps_the_scale() {
    let font = cascadia();
    let base = RenderMetrics::from_settings_and_font(&schema(), &font);
    let scaled = base.with_scale(2.0);
    let zoomed = scaled.with_font_pt(scaled.font_pt);
    assert_eq!(zoomed.scale, 2.0, "the zoom kept the scale");
    assert_eq!(zoomed.cell_width, scaled.cell_width);
    assert_eq!(zoomed.cell_height, scaled.cell_height);
}

/// `ui.dpi_aware = false` ignores the surface's factor — **in the window's
/// own numbers**, not only in the arithmetic.
#[test]
fn the_setting_reaches_the_arithmetic() {
    let mut s = schema();
    s.set("ui.dpi_aware", "false").expect("the key is a bool");
    s.set("ui.ui_scale", "1.5").expect("the key is a number");
    let effective = emuterra_termgpu::scale::effective_scale_from_settings(&s, 2.0);
    assert_eq!(
        effective, 1.5,
        "the surface's 2.0 is not part of the answer"
    );
    s.set("ui.dpi_aware", "true").expect("the key is a bool");
    assert_eq!(
        emuterra_termgpu::scale::effective_scale_from_settings(&s, 2.0),
        3.0
    );
}
