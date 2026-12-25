//! **How wide a cell is**, and **where its origin lands**.
//!
//! ## What was wrong, in one sentence
//!
//! A cell used to be `font_pt × px_per_pt × cell_aspect_ratio` wide — as wide as
//! the font's *height*, which is not what a monospace face advances by. A
//! `Cascadia Mono` at 13 pt on a 96 dpi screen advances **10.15 px** per character
//! and is **17.33 px** tall, so every cell carried 7 px of nothing on the right
//! and the text read as loose and grey.
//!
//! ## The three rules under test
//!
//! 1. the cell is as wide as the face's **advance** of `'0'`, and
//! 2. the aspect ratio **multiplies** that advance — `1.0` is not "as wide as it
//!    was", it is "exactly the glyph", and
//! 3. the result is a **whole number of pixels**, because a fractional cell width
//!    puts every other cell on a sub-pixel offset and the `Linear` sampler smears
//!    it over two columns.
//!
//! Every number here is read from the schema or measured from the face. There is
//! no cell size written as a literal in an assertion except where the assertion
//! *is* the size rule.

use emuterra_session::Settings;
use emuterra_termgpu::atlas::{advance_px, load_font};
use emuterra_termgpu::metrics::{cell_origin, cell_width_from_advance, RenderMetrics};

/// The face the window ships with, from the bytes compiled into the test.
fn cascadia() -> fontdue::Font {
    load_font(include_bytes!(
        "../../../assets/fonts/CascadiaMono-Regular.ttf"
    ))
    .expect("the bundled Cascadia Mono loads")
}

/// The schema's own defaults, which is what every one of these numbers starts from.
fn schema() -> Settings {
    Settings::default()
}

/// A cell is as wide as the glyph's advance, and much narrower than it is tall.
///
/// **Below 0.7**, for the default face at 13 pt. A cell of `17.33` against
/// `20.8` — a ratio of 0.83 — would be 7 px wider than the character in it.
#[test]
fn a_cell_is_as_wide_as_the_faces_advance_and_not_as_its_height() {
    let font = cascadia();
    let m = RenderMetrics::from_settings_and_font(&schema(), &font);
    let advance = advance_px(&font, '0', m.font_px()).expect("Cascadia Mono has a zero");

    assert_eq!(
        m.cell_width,
        advance.round().max(1.0),
        "the cell is the face's own advance of `0` ({} px) at the default aspect, not a multiple of it",
        advance
    );
    assert!(
        m.cell_width < 0.7 * m.cell_height,
        "cell_width {} against cell_height {} is a ratio of {:.2}; it must be below 0.7",
        m.cell_width,
        m.cell_height,
        m.cell_width / m.cell_height
    );
}

/// The aspect ratio multiplies the advance — `1.0` means "no room beside it".
///
/// The key kept its name and its range when the cell stopped being a multiple of
/// the font size, so its **meaning** changed: it used to be the whole cell width
/// and is now a multiplier on the glyph. `0.3 ..= 4.0` is a range that only makes
/// sense as a multiplier — at 4.0 a cell would be four times the character in it.
#[test]
fn the_aspect_ratio_multiplies_the_advance_so_one_means_no_spacing() {
    let font = cascadia();
    let base = schema();
    let one = RenderMetrics::from_settings_and_font(&base, &font);
    let advance = advance_px(&font, '0', one.font_px()).expect("Cascadia Mono has a zero");

    let mut wide = base.clone();
    wide.set("terminal.cell_aspect_ratio", "1.5")
        .expect("the key is a number");
    let wide = RenderMetrics::from_settings_and_font(&wide, &font);

    assert_eq!(
        one.cell_width,
        advance.round().max(1.0),
        "aspect 1.0 is the advance and nothing else — there is no space between two glyphs"
    );
    assert_eq!(
        wide.cell_width,
        (advance * 1.5).round().max(1.0),
        "the ratio multiplies the advance; it does not replace it"
    );
    assert_eq!(
        wide.cell_height, one.cell_height,
        "and it is a multiplier on the width alone — the row height is a different key"
    );
}

/// A face the renderer cannot measure falls back to the schema, and says so.
///
/// ## What "says so" covers here, and what it does not
///
/// Two assertions, both reachable:
///
/// * [`advance_px`] **declines** — `None`, not a guessed advance — for a character
///   the face does not have. That is the measurement saying it cannot answer.
/// * the width then equals, exactly, what a renderer built with **no face at all**
///   produces. One rule, one answer, two ways in.
///
/// Not covered: the `tracing::warn!` that `from_settings_and_font` writes when it
/// takes the fallback. No face in this repository lacks a `'0'` (Cascadia Mono,
/// Cascadia Mono Bold, Inter and the old `mono-test.ttf` all have one, checked),
/// and a font without a digit is not something `assets/fonts/` ships, so there is
/// no honest way to reach that line from a test.
#[test]
fn a_face_without_a_zero_falls_back_to_the_schema_width_and_says_so() {
    let font = cascadia();
    let s = schema();
    let base = s.get_num("terminal.font_size").expect("the key exists")
        * s.get_num("terminal.px_per_pt").expect("the key exists");
    let fallback_em = s
        .get_num("terminal.fallback_advance_em")
        .expect("terminal.fallback_advance_em exists");

    // A private-use code point: no font in the world has a glyph for it.
    assert!(
        advance_px(&font, '\u{e0001}', base).is_none(),
        "the measurement declines rather than guessing an advance"
    );

    let (advance_em, cell_width) = cell_width_from_advance(None, base, 1.0, fallback_em);
    assert_eq!(
        advance_em, fallback_em,
        "and the advance ratio is the schema's own factor"
    );
    assert_eq!(
        cell_width,
        RenderMetrics::from_settings(&s).cell_width,
        "the width is exactly what a renderer built with no face produces — one rule, not two"
    );
}

/// Both cell dimensions are whole numbers of pixels, at every size.
///
/// A fractional cell width is not a rounding detail: the renderer multiplies a
/// cell's index by it, so a width of `9.6` puts cell 1 on `9.6`, cell 2 on `19.2`,
/// and every column off the texel grid — which the `Linear` sampler then blurs
/// across two columns. L2's whole-pixel origin rule only means anything if the
/// cell size it multiplies is itself whole.
#[test]
fn the_cell_width_is_a_whole_number_of_pixels() {
    let font = cascadia();
    for pt in ["8.0", "9.5", "13.0", "16.75", "21.0", "47.5"] {
        let mut s = schema();
        s.set("terminal.font_size", pt)
            .expect("the key is a number");
        let m = RenderMetrics::from_settings_and_font(&s, &font);
        assert_eq!(
            m.cell_width,
            m.cell_width.round(),
            "cell_width at {pt} pt is {} px",
            m.cell_width
        );
        assert_eq!(
            m.cell_height,
            m.cell_height.round(),
            "cell_height at {pt} pt is {} px",
            m.cell_height
        );
        assert!(
            m.cell_width >= 1.0 && m.cell_height >= 1.0,
            "and neither is below one pixel, which divides by zero in the shader"
        );
    }
}

/// Every cell origin lands on a whole pixel, for every cell of a large grid.
///
/// ## What this is really about
///
/// The glyph pass samples the atlas through a **`Linear`** filter, and a filter
/// reproduces a bitmap only when the texels it reads sit on texel centres. A glyph
/// drawn at `x.33` is sampled across a texel boundary and comes out blended with
/// its neighbour across two columns — the soft, slightly out-of-focus look that a
/// person reads as "the font is bad" rather than "the origin is fractional".
///
/// The offset that matters is the one **in the pipeline**, so this calls the same
/// public function the renderer calls, at an origin that is deliberately **not**
/// whole: a grid in a window with a sidebar and `terminal.padding_px` begins at a
/// pixel the layout computed, and that pixel is where the snapping has to happen.
///
/// Whole cells only up to `u16` in each direction, which is the largest grid
/// `Snapshot::cols` is: the terminal would need 65 536 columns to break this, and
/// `cell_origin` takes `u16` because the renderer indexes the grid with them.
#[test]
fn every_cell_origin_is_on_a_whole_pixel() {
    let font = cascadia();
    let m = RenderMetrics::from_settings_and_font(&schema(), &font);

    for origin in [(0.0, 0.0), (326.0, 118.0), (41.0, 7.0), (326.5, 118.5)] {
        for row in 0..60u16 {
            for col in 0..120u16 {
                let (x, y) = cell_origin(col, row, &m, origin);
                assert_eq!(
                    x,
                    x.round(),
                    "cell ({col}, {row}) at origin {origin:?} begins at {x} px"
                );
                assert_eq!(
                    y,
                    y.round(),
                    "cell ({col}, {row}) at {origin:?} begins at {y} px"
                );
            }
        }
    }

    // …and it is the **snapping** that does it, not a cell size that happens to be
    // whole: a fractional origin with a whole cell width is exactly the case that
    // used to drift, and the assertion above covers it (the last origin is `0.5`).
    //
    // The cells themselves stay the right distance apart, because rounding a
    // position must not change the spacing: consecutive origins differ by the cell
    // size, which is a whole number of pixels by
    // `the_cell_width_is_a_whole_number_of_pixels`.
    for row in 0..10u16 {
        let a = cell_origin(7, row, &m, (326.5, 118.5));
        let b = cell_origin(7, row + 1, &m, (326.5, 118.5));
        assert_eq!(
            b.1 - a.1,
            m.cell_height,
            "and row {row} to {} is one cell of {} px apart",
            row + 1,
            m.cell_height
        );
    }
}
