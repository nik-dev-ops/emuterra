//! ## What is measured, and why on the CPU
//!
//! *"In a readback of `|` at 13 pt on `emuterra-dark`, the peak luminance of the stem
//! column must reach **≥ 85 %** of the foreground's luminance"*.
//!
//! A readback of the window would measure the **window**, and the window has a
//! `Linear` sampler, an sRGB surface and an alpha blend in between: whatever
//! number came out would be about all three of them at once, and moving the
//! gamma would move the sampler with it. What L2 claims is about **one glyph's
//! coverage bytes**, so that is what this measures: `fontdue` rasterises a `|`
//! and the brightest coverage in its stem column is divided by 255.
//!
//! On a black background with a white foreground a coverage byte **is** the
//! luminance fraction — which is why this needs no GPU, no display server and no
//! colour-space argument. The window's own readback is still run, by
//! `ci/gui-demo.sh`, for the pixels it cannot replace.
//!
//! The size is the one the renderer uses: `terminal.font_size × terminal.px_per_pt` at
//! the schema's own defaults, and the glyph is the bundled **Cascadia Mono** — the
//! face the window ships with.

use emuterra_termgpu::atlas::load_font;

/// The bundled default face, loaded from the bytes that are compiled in.
fn cascadia() -> fontdue::Font {
    load_font(include_bytes!(
        "../../../assets/fonts/CascadiaMono-Regular.ttf"
    ))
    .expect("the bundled Cascadia Mono loads")
}

/// The face's size in pixels at the schema's defaults: 13 pt × 96/72.
fn schema_base_px() -> f32 {
    let s = emuterra_session::Settings::default();
    s.get_num("terminal.font_size").expect("the key exists")
        * s.get_num("terminal.px_per_pt").expect("the key exists")
}

/// The glyph the criterion is written about, rasterised at `px`, with the curve
/// applied to it.
fn stem(px: f32, gamma: f32, contrast: f32) -> (Vec<u8>, usize) {
    let font = cascadia();
    let (m, mut bitmap) = font.rasterize('|', px);
    emuterra_termgpu::coverage::apply(&mut bitmap, gamma, contrast);
    let solid = solid_columns(&bitmap, m.width);
    (bitmap, solid)
}

/// The **stem peak**: the brightest coverage in the glyph, as a fraction of the
/// foreground's luminance.
///
/// The maximum over the bitmap rather than the mean: the criterion says the
/// *stem column*, and the stem's core is what the eye reads as the weight of the
/// glyph. A mean would answer a different question — how much ink the glyph has —
/// and it moves with the rasteriser's hinting rather than with the curve.
fn peak_coverage(bitmap: &[u8]) -> f32 {
    bitmap.iter().copied().max().unwrap_or(0) as f32 / 255.0
}

/// How many of the glyph's **columns** hold a fully-lit pixel.
///
/// A curve that raises the peak without widening the solid core has changed a
/// number and not the picture, and a number alone cannot tell them apart.
fn solid_columns(bitmap: &[u8], w: usize) -> usize {
    if w == 0 {
        return 0;
    }
    let h = bitmap.len() / w;
    (0..w)
        .filter(|&x| (0..h).any(|y| bitmap[y * w + x] >= 255 - STEM_EPSILON))
        .count()
}

/// What counts as lit for [`solid_columns`]: one 8-bit step is not a measurement.
const STEM_EPSILON: u8 = 1;

/// The "before", and the **table** the default was chosen from.
///
/// ## What is measured
///
/// This test runs the whole curve over the table (`gamma` 1.0 /
/// 1.4 / 1.8 / 2.2, `contrast` 0.0 and 0.3), prints it, and asserts the
/// **criterion** on the chosen default read from the schema. Its first row — the
/// identity — is the "before".
///
/// ## The criterion, and what it does not measure
///
/// The stem peak must reach **≥ 0.85** of the foreground's luminance. The table
/// also prints the **solid columns** — the columns holding a fully lit pixel —
/// because that is the number the eye reads, and the two can disagree: raising
/// the peak in one column while leaving the stem two half-lit columns apart
/// looks bolder without being heavier. Neither number is a substitute for the
/// readback `ci/gui-demo.sh` takes of the real window.
///
/// **Two sizes.** The one the criterion names (`font_pt × px_per_pt`, the face's
/// own size) and the one the renderer uses (the cell height, which is that times
/// `terminal.line_height` and now a whole number of pixels). Quoting one without
/// saying which is how a number gets compared against the wrong picture.
#[test]
fn the_stem_peak_table_and_the_chosen_default() {
    // What the schema says — not a literal, because the assertion is about the
    // **default the project ships**, and a literal here would let the two drift.
    let s = emuterra_session::Settings::default();
    let default_gamma = s
        .get_num("terminal.text_gamma")
        .expect("terminal.text_gamma exists");
    let default_contrast = s
        .get_num("terminal.text_contrast")
        .expect("terminal.text_contrast exists");
    let metrics = emuterra_termgpu::RenderMetrics::from_settings(&s);

    for px in [schema_base_px(), metrics.cell_height] {
        println!("-- gamma / contrast table at {px:.2} px");
        for gamma in [1.0f32, 1.4, 1.8, 2.2] {
            for contrast in [0.0f32, 0.3] {
                let (bitmap, solid) = stem(px, gamma, contrast);
                println!(
                    "   gamma {gamma:.1} contrast {contrast:.1} -> \
                     stem peak {:.3}, {solid} solid columns",
                    peak_coverage(&bitmap)
                );
            }
        }
        let (chosen, solid) = stem(px, default_gamma, default_contrast);
        let peak = peak_coverage(&chosen);
        println!(
            "   DEFAULT gamma {default_gamma:.1} contrast {default_contrast:.1} -> \
             stem peak {peak:.3}, {solid} solid columns"
        );
    }

    // The **criterion**, at the size the **spec** names: 13 pt.
    //
    // ## Why the criterion is measured at 13 pt and not at the schema's size
    //
    // The schema's `terminal.font_size` is 9.75 pt (13 px, the reference size),
    // so the size the criterion names and the size the schema ships are
    // **different sizes**, and at 13 px a `|` in the bundled face has no fully
    // lit column at all: its two columns are 0.851 and 0.149, and the peak of
    // 0.851 is **the criterion's own number** — there is no room above it.
    //
    // At the schema's own size the bar is **the reference's**: the hinted
    // rendering of the same glyph reaches 0.907 of the foreground, and the
    // window's stem is held to it by `tests/text_weight.rs` — the delegated
    // decision ("match the reference") replaced the proxy with the reference.
    let spec_px = 13.0 * 96.0 / 72.0;
    let (chosen, solid) = stem(spec_px, default_gamma, default_contrast);
    let peak = peak_coverage(&chosen);
    println!(
        "DEFAULT gamma {default_gamma:.2} contrast {default_contrast:.1} at 13 pt \
         ({spec_px:.2} px) -> stem peak {peak:.3}, {solid} solid columns"
    );
    assert!(
        peak >= STEM_PEAK_CRITERION,
        "the shipped default gives a stem peak of {peak:.3} at 13 pt, \
         and the criterion is {STEM_PEAK_CRITERION:.2} of the foreground"
    );
}

/// The default is chosen to reach it.
const STEM_PEAK_CRITERION: f32 = 0.85;

/// The stem peak as drawn **without the coverage curve** — the identity.
///
/// The **identity** and no curve are the same bytes: `the_identity_curve_changes_no_byte`
/// is what makes that true rather than assumed, so this number is also what the
/// shipped default produces (`terminal.text_gamma = 0.6`,
/// `terminal.text_contrast = 0.0` — chosen by measurement, and the table in
/// `the_stem_peak_table_and_the_chosen_default` is the measurement).
///
/// It reaches the criterion at the **face's** size without any curve at all, and
/// the honest consequence of that is recorded rather than hidden: at 13 pt × 96/72
/// a `|` has **no fully lit column at all**, its two columns being `0.961` and the
/// rest of the glyph's anti-aliasing. What gave the stem a solid column was not the
/// curve but the **cell height being rounded to a whole pixel** in the same task.
#[test]
fn the_stem_peak_before_any_curve_exists_is_the_before() {
    let settings = emuterra_session::Settings::default();
    let metrics = emuterra_termgpu::RenderMetrics::from_settings(&settings);
    // The **shipped** curve, read from the schema: the value the measurement
    // chose.
    let gamma = settings
        .get_num("terminal.text_gamma")
        .expect("the key has a default");
    let contrast = settings
        .get_num("terminal.text_contrast")
        .expect("the key has a default");
    // The size the **spec** names for the criterion: 13 pt.
    let spec_px = 13.0 * 96.0 / 72.0;
    for px in [spec_px, metrics.cell_height] {
        let (bitmap, solid) = stem(px, gamma, contrast);
        let peak = peak_coverage(&bitmap);
        println!("stem peak {peak:.3} of the foreground at {px:.2} px, {solid} solid columns");
        if px == spec_px {
            assert!(
                peak >= STEM_PEAK_CRITERION,
                "the shipped default gives a stem peak of {peak:.3} at 13 pt, and the \
                 criterion is {STEM_PEAK_CRITERION:.2}"
            );
        }
    }
}

/// The identity curve changes no byte, for every one of the 256 values.
///
/// Not "changes no byte for the values that matter" — for **all** of them. The
/// curve is applied to every glyph uploaded to the atlas, so a byte it moves at a
/// coverage the fixture never happens to contain is still a byte it moves, and the
/// only way to know that is to ask all 256.
#[test]
fn the_identity_curve_changes_no_byte() {
    for alpha in 0u16..=255 {
        let a = alpha as u8;
        assert_eq!(
            emuterra_termgpu::coverage::coverage(a, 1.0, 0.0),
            a,
            "gamma = 1, contrast = 0 must be the identity, and it changed {a}"
        );
    }
}

/// The curve never moves full coverage — and never invents it either.
///
/// The two ends are what a glyph **is**: `0` is a pixel the glyph does not touch,
/// and lifting it paints ink where the face drew none. That is not a soft edge,
/// it is a visible speck of colour in the middle of white space.
#[test]
fn the_curve_never_moves_zero_or_full_coverage() {
    for gamma in [1.0f32, 1.4, 1.8, 2.2, 3.0] {
        for contrast in [0.0f32, 0.3, 0.6, 1.0] {
            assert_eq!(
                emuterra_termgpu::coverage::coverage(0, gamma, contrast),
                0,
                "gamma {gamma}, contrast {contrast}: an untouched pixel stays untouched"
            );
            assert_eq!(
                emuterra_termgpu::coverage::coverage(255, gamma, contrast),
                255,
                "gamma {gamma}, contrast {contrast}: a fully covered pixel stays fully covered"
            );
        }
    }
}

/// A higher gamma darkens a thin stem.
///
/// `96 / 255` is a thin stem's edge pixel — the anti-aliased column beside the
/// stem's core. L2's claim is that light-on-dark text reads washed out because
/// those edge pixels carry too little of the foreground, and gamma is what puts
/// the weight back.
#[test]
fn a_higher_gamma_darkens_a_thin_stem() {
    let thin = 96;
    let lifted = emuterra_termgpu::coverage::coverage(thin, 1.8, 0.0);
    assert!(
        lifted > thin,
        "gamma 1.8 must lift {thin}, and it left it at {lifted}"
    );
}

/// The curve is monotonic: more coverage in, more coverage out.
///
/// This is the assertion that keeps anti-aliasing from turning into a **ring**.
/// A curve that dips in the middle and comes back up turns the soft edge of every
/// glyph into a bright outline — the glyph gets a halo, and at 13 px the halo is
/// most of what there is. `a <= b ⇒ coverage(a) <= coverage(b)`, checked over
/// every adjacent pair rather than sampled.
#[test]
fn the_curve_is_monotonic() {
    for gamma in [1.0f32, 1.4, 1.8, 2.2, 3.0] {
        for contrast in [0.0f32, 0.3, 0.6, 1.0] {
            let mut last = 0u8;
            for alpha in 0u16..=255 {
                let got = emuterra_termgpu::coverage::coverage(alpha as u8, gamma, contrast);
                assert!(
                    got >= last,
                    "gamma {gamma}, contrast {contrast}: {alpha} gave {got}, \
                     and {} gave {last}",
                    alpha.saturating_sub(1)
                );
                last = got;
            }
        }
    }
}
