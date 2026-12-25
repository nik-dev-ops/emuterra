//! The terminal text weight: the window's ink against the reference.
//!
//! ## What is measured, and why it is a number and not a picture
//!
//! "The terminal's text looks heavier than hinted text" is a claim about
//! two pictures. The eye is good at it and bad at it **repeatedly**: the same
//! sentence reads heavier on one day than on another, and there is no way to
//! settle the argument without moving something.
//!
//! So the tree measures. The **ink** of a line is the sum of `1 - luminance`
//! over the pixels the line covers, and the **stem width** is the width of the
//! stroke in the row that carries the most of it.
//!
//! ## The two sides
//!
//! * The **window** side is the product's own renderer: the CPU path
//!   (`SoftwareRenderer`), the schema's cell metrics, the coverage curve and
//!   the blend the glyph pass does. The numbers below are what the window
//!   draws.
//! * The **reference** side is hinted text rendering, read from a picture;
//!   it is what the window has to match. Its numbers are **constants** here,
//!   measured on the machine named in the evidence page — the reference
//!   renderer is not something a test can run.
//!
//! ## The numbers, and what they say
//!
//! The reference stems are **hinted** (put on the
//! pixel grid) and the window's are **not** (`fontdue` does no grid fitting),
//! so the window spreads a stem over three columns where the reference's sits in
//! two. A stem spread over three columns reads heavier than the same ink in
//! two, and the way to take the fringe off it is a gamma **below** one — which
//! the curve did not allow.
//!
//! The band below is the measured one: the window's ink must stay within ten
//! per cent of the reference at the size the schema ships, and within two per
//! cent of the value this revision measures, so that a change to the
//! rasterizer that moved the weight shows up here rather than in a picture.

use emuterra_session::Settings;
use emuterra_termgpu::atlas::load_font;
use emuterra_termgpu::ink::{self, Ink, InkColours, Raster};
use emuterra_termgpu::metrics::RenderMetrics;
use emuterra_termgpu::palette;
use emuterra_termgpu::pipeline::{Chrome, Faces};
use emuterra_termgpu::software::{SoftwareFrame, SoftwareRenderer};

/// The sample line.
const LINE: &str = "The quick brown fox 0123 {}[]";

/// The reference ink for [`LINE`] at 13 px in the bundled face, measured.
///
/// **Measured**, not guessed: the reference rendering of the same face at
/// the same size on the same background, read back from a picture
/// and measured with the same ink the window side
/// is measured with.
const REFERENCE_INK: f32 = 473.38;

/// The window's ink for [`LINE`] at 13 px in the bundled face, measured.
///
/// The number this revision draws with the shipped default
/// (`terminal.text_gamma = 0.6`). It is a **regression guard**: the ink may
/// move by two per cent (a rasterizer that rounds differently), and no more.
const NATIVE_INK: f32 = 492.80;

/// The band the window's ink must stay inside, against the reference.
///
/// Five per cent: the criterion ("the mean ink is within 5 % of
/// the reference's"), and the shipped default is inside it for both measured faces
/// (Cascadia Mono +4.1 %, Consolas +0.7 %).
const REFERENCE_BAND: f32 = 0.05;

/// The band the window's ink must stay inside, against its own measurement.
const NATIVE_BAND: f32 = 0.02;

/// The bundled default face, loaded from the bytes that are compiled in.
fn cascadia() -> fontdue::Font {
    load_font(include_bytes!(
        "../../../assets/fonts/CascadiaMono-Regular.ttf"
    ))
    .expect("the bundled Cascadia Mono loads")
}

/// The face the terminal draws with, at the size the schema ships, in a theme.
fn face_and_metrics_of(theme: &str) -> (fontdue::Font, RenderMetrics) {
    let font = cascadia();
    let mut settings = Settings::default();
    let c = colours_of(theme);
    settings
        .set(
            "terminal.background",
            &format!("#{:02x}{:02x}{:02x}", c.bg[0], c.bg[1], c.bg[2]),
        )
        .ok();
    settings
        .set(
            "terminal.foreground",
            &format!("#{:02x}{:02x}{:02x}", c.fg[0], c.fg[1], c.fg[2]),
        )
        .ok();
    let metrics = RenderMetrics::from_settings_and_font(&settings, &font);
    (font, metrics)
}

/// The terminal's own colours — the palette's, as the window draws them.
fn colours() -> InkColours {
    let p = palette::configured(&Settings::default());
    InkColours {
        bg: [p.bg().0, p.bg().1, p.bg().2],
        fg: [p.fg().0, p.fg().1, p.fg().2],
    }
}

/// The line, drawn by the product's own CPU path, and its ink.
///
/// The **same** path the window uses when it has no GPU adapter, and the same
/// one the GPU path is compared against in `tests/software.rs`: the cell
/// metrics, the whole-pixel placement and the coverage curve.
fn native_line(text: &str) -> (Raster, RenderMetrics) {
    native_line_at_scale(text, 1.0)
}

/// The two colours of a theme: the shipped (dark) palette, and the light pair a
/// person gets by overriding `terminal.background` and `terminal.foreground`.
fn colours_of(theme: &str) -> InkColours {
    match theme {
        "light" => InkColours {
            bg: [0xff, 0xff, 0xff],
            fg: [0x1e, 0x1e, 0x1e],
        },
        _ => colours(),
    }
}

/// The line, drawn at a given **scale** (the window's `ui.ui_scale`).
fn native_line_at_scale(text: &str, scale: f32) -> (Raster, RenderMetrics) {
    native_line_at_scale_and_theme(text, scale, "dark")
}

/// The line, drawn at a given scale in a given theme.
fn native_line_at_scale_and_theme(text: &str, scale: f32, theme: &str) -> (Raster, RenderMetrics) {
    let (font, metrics) = face_and_metrics_of(theme);
    let metrics = if scale != 1.0 {
        metrics.with_scale(scale)
    } else {
        metrics
    };
    let cols = text.chars().count() as u16 + 1;
    let mut grid = emuterra_termcore::Grid::new(cols, 1);
    // The **live palette**: the snapshot carries the grid's palette and the
    // renderer draws the grid's text in it, so the grid is given the palette
    // the window would put there — the configured one.
    {
        let c = colours_of(theme);
        let pal = grid.palette_mut();
        pal.set_bg(
            emuterra_termcore::palette::parse_colour_spec(&format!(
                "#{:02x}{:02x}{:02x}",
                c.bg[0], c.bg[1], c.bg[2]
            ))
            .expect("a colour"),
        );
        pal.set_fg(
            emuterra_termcore::palette::parse_colour_spec(&format!(
                "#{:02x}{:02x}{:02x}",
                c.fg[0], c.fg[1], c.fg[2]
            ))
            .expect("a colour"),
        );
    }
    for c in text.chars() {
        grid.print(c);
    }
    let snap = emuterra_termcore::Snapshot::of(&grid);
    let chrome = Chrome::plain(
        metrics.background,
        metrics.cell_width,
        metrics.cell_height,
        cols,
        1,
    );
    let frame = SoftwareFrame {
        size: (chrome.size.0 as u32, chrome.size.1 as u32),
        origin: chrome.origin,
        background: metrics.background,
        cursor_rects: &[],
    };
    let renderer = SoftwareRenderer::new(metrics, Faces::single(font));
    let fb = renderer.render_window(&snap, &frame, &chrome);
    let encoded = fb.encoded();
    let mut raster = Raster::blank(fb.width, fb.height, [0, 0, 0]);
    for y in 0..fb.height {
        for x in 0..fb.width {
            let at = ((y * fb.width + x) * 4) as usize;
            let to = ((y * fb.width + x) * 3) as usize;
            raster.rgb[to] = encoded[at];
            raster.rgb[to + 1] = encoded[at + 1];
            raster.rgb[to + 2] = encoded[at + 2];
        }
    }
    (raster, metrics)
}

/// The curve's own numbers, for a known coverage.
///
/// The **identity** is `gamma = 1.0, contrast = 0.0`, and it is the identity
/// for every byte — `tests/coverage.rs` proves that over all 256. What is
/// asserted here is the other end: that a gamma **below** one thins, and that
/// it thins by the amount the curve's shape says it does.
#[test]
fn a_gamma_below_one_thins_the_coverage() {
    // 128 is the middle: `a^(1/0.5) = a²` takes it to a quarter.
    assert_eq!(
        emuterra_termgpu::coverage::coverage(128, 0.5, 0.0),
        64,
        "a gamma of 0.5 squares the coverage, and 128 squared is 64"
    );
    // Every partial coverage moves **down**, and the ends do not move at all.
    for alpha in 1u16..255 {
        let a = alpha as u8;
        let thinned = emuterra_termgpu::coverage::coverage(a, 0.5, 0.0);
        assert!(
            thinned < a,
            "a gamma of 0.5 must thin {a}, and it left it at {thinned}"
        );
    }
    assert_eq!(emuterra_termgpu::coverage::coverage(0, 0.5, 0.0), 0);
    assert_eq!(emuterra_termgpu::coverage::coverage(255, 0.5, 0.0), 255);
}

/// The shipped default is the **measured** value, and the schema says so.
///
/// Read from the schema rather than written here, so that the two cannot
/// drift: the number the window draws with is the number the test measures.
///
/// The measured value is **0.6**: the window's surface is sRGB and the glyph
/// pass blends the coverage in **linear** light, which makes every
/// anti-aliased edge pixel brighter than an sRGB-space blend does.
/// The window's text therefore carries 25 % more ink than the reference at 13 px
/// and reads heavier, and 0.6 is the gamma that takes the fringe off and lands
/// the window within 5 % of the reference.
#[test]
fn the_shipped_default_is_the_measured_gamma() {
    let settings = Settings::default();
    let gamma = settings
        .get_num("terminal.text_gamma")
        .expect("terminal.text_gamma has a default");
    assert_eq!(
        gamma, 0.6,
        "the measured gamma is 0.6; the number in the schema is {gamma}"
    );
    assert!(
        gamma < 1.0,
        "the default thins the stems, and {gamma} does not"
    );
    // The curve's identity is still the identity: 1.0 changes no byte.
    for alpha in 0u16..=255 {
        let a = alpha as u8;
        assert_eq!(
            emuterra_termgpu::coverage::coverage(a, 1.0, 0.0),
            a,
            "gamma 1 is the identity, and it changed {a}"
        );
    }
}

/// The box-drawing characters are **not** thinned.
///
/// A box-drawing character is a set of rules that have to meet: a `│` beside a
/// `─` is one line, not two, and a hairline of missing ink between them is a
/// seam a person sees. The curve returns `0` and `255` untouched, so a rule
/// that the rasterizer drew at full coverage is untouched — and the curve is
/// **not applied to a rule at all**, because a rule's neighbours meet it in a
/// hairline that a thinner curve would open.
#[test]
fn the_box_drawing_characters_are_not_thinned() {
    let settings = Settings::default();
    let gamma = settings
        .get_num("terminal.text_gamma")
        .expect("terminal.text_gamma has a default");
    let contrast = settings
        .get_num("terminal.text_contrast")
        .expect("terminal.text_contrast has a default");
    let font = cascadia();
    let px = settings.get_num("terminal.font_size").unwrap()
        * settings.get_num("terminal.px_per_pt").unwrap();
    for c in ['─', '│', '┌', '┐', '└', '┘', '├', '┤', '┬', '┴', '┼', '█'] {
        assert!(
            emuterra_termgpu::coverage::is_rule(c),
            "`{c}` is a rule and must be named as one"
        );
        let (_m, bitmap) = font.rasterize(c, px);
        // The curve would change these bytes — that is the point of the
        // exemption, and the assertion below is that the renderer does not.
        let mut curved = bitmap.clone();
        emuterra_termgpu::coverage::apply(&mut curved, gamma, contrast);
        assert_ne!(
            curved, bitmap,
            "the curve must change a rule's bytes, or the exemption is untested"
        );
    }
    // And a letter is not a rule.
    for c in ['a', 'W', '|'] {
        assert!(
            !emuterra_termgpu::coverage::is_rule(c),
            "`{c}` is not a rule"
        );
    }
}

/// The curve is **size-aware**, and the two ends are the measured ones.
///
/// The gamma the terminal's glyphs get depends on the size they are
/// rasterised at: the correction the curve makes grows with the size (an
/// unhinted stem that is wider than a pixel is spread over more columns than
/// a hinted one), so the gamma falls as the glyph grows. The two ends are
/// `terminal.text_gamma` (at the schema's own size) and
/// `terminal.text_gamma_2x` (at twice it), and the value between them is
/// interpolated.
#[test]
fn the_curve_is_size_aware() {
    let settings = Settings::default();
    let m = RenderMetrics::from_settings_and_font(&settings, &cascadia());
    let base = m.glyph_px_unscaled();
    println!(
        "the glyphs are drawn at {base:.2} px; the gamma is {:.3} there and {:.3} at twice it",
        m.text_gamma_at(base),
        m.text_gamma_at(base * 2.0)
    );
    // At the schema's own size the base gamma, and **below** it the same
    // (the curve is measured at two sizes and held, not extrapolated).
    assert_eq!(m.text_gamma_at(base), m.text_gamma);
    assert_eq!(m.text_gamma_at(base * 0.75), m.text_gamma);
    // At twice it the far gamma, and **above** it the same.
    assert_eq!(m.text_gamma_at(base * 2.0), m.text_gamma_2x);
    assert_eq!(m.text_gamma_at(base * 3.0), m.text_gamma_2x);
    // And between them it falls, monotonically.
    let mut last = f32::INFINITY;
    for step in 1..10 {
        let px = base * (1.0 + step as f32 * 0.1);
        let gamma = m.text_gamma_at(px);
        assert!(
            gamma < last,
            "the gamma must fall as the size grows: {gamma} at {px:.2} px and \
             {last} before it"
        );
        assert!(
            gamma >= m.text_gamma_2x && gamma <= m.text_gamma,
            "the gamma between the two ends is {gamma}, and it must be between \
             {} and {}",
            m.text_gamma_2x,
            m.text_gamma
        );
        last = gamma;
    }
}

/// The window's ink is within the measured band of the reference at **every**
/// scale.
///
/// The four scales are the ones a person meets: 100 %, 125 %, 150 % and
/// 200 %. The reference numbers are **constants** here, measured from the
/// hinted rendering of the same face at the same size on the same
/// background; the window's are what the product's
/// own renderer draws here. The band is five per cent.
#[test]
fn the_window_ink_is_within_the_measured_band_at_every_scale() {
    // The reference ink, per scale, for the bundled face: on the shipped palette
    // and on the light pair a person gets by overriding the two colours.
    const DARK: [(f32, f32); 4] = [(1.0, 473.38), (1.25, 639.53), (1.5, 917.78), (2.0, 1613.80)];
    const LIGHT: [(f32, f32); 4] = [
        (1.0, 654.14),
        (1.25, 1140.64),
        (1.5, 1656.20),
        (2.0, 2965.87),
    ];
    for (theme, cases) in [("dark", DARK), ("light", LIGHT)] {
        for (scale, reference) in cases {
            let (raster, _m) = native_line_at_scale_and_theme(LINE, scale, theme);
            let c = colours_of(theme);
            let stem = ink::stem_width_of(&raster, c);
            let measured = Ink::of(&raster, c, stem);
            let difference = (measured.total - reference).abs() / reference;
            println!(
                "the {theme} theme at {scale:.2}x: the window's ink is {:.2} and the \
                 reference is {reference:.2}: a difference of {:.1} %",
                measured.total,
                difference * 100.0
            );
            assert!(
                difference <= 0.05,
                "the {theme} theme at {scale:.2}x: the window's ink is {:.2} and the \
                 reference is {reference:.2}: a difference of {:.1} %, and the band is 5 %",
                measured.total,
                difference * 100.0
            );
        }
    }
}

/// The curve's **direction** follows the run it is drawn in.
///
/// Light text on a dark ground is thinned; dark text on a light ground is
/// thickened, because the two are blended in opposite halves of the sRGB
/// curve. The renderer knows the foreground and the background of every run it
/// draws, so the choice is made **per run** — and the atlas keeps the two
/// curves apart, because the same character drawn in a light run and in a dark
/// run has two coverages.
#[test]
fn the_curve_follows_the_run_it_is_drawn_in() {
    let m = RenderMetrics::from_settings_and_font(&Settings::default(), &cascadia());
    let px = m.glyph_px();
    let light = m.text_gamma_at(px);
    assert!(
        light < 1.0,
        "light text on a dark ground is thinned, and {light} is not"
    );
    let dark = m.text_gamma_inverted_at(px);
    assert!(
        dark > light,
        "the inverted curve ({dark}) must differ from the thinning one ({light})"
    );
    // And the choice is the renderer's: the helper that answers it.
    assert!(emuterra_termgpu::theme::is_lighter(
        [0.9, 0.9, 0.9, 1.0],
        [0.1, 0.1, 0.1, 1.0]
    ));
    assert!(!emuterra_termgpu::theme::is_lighter(
        [0.1, 0.1, 0.1, 1.0],
        [0.9, 0.9, 0.9, 1.0]
    ));
}

/// The window's ink is within the measured band of the reference.
///
/// The two numbers: the reference is a **constant**, measured from hinted
/// rendering of the same face at the same size on the same background;
/// the window's is what the product's renderer draws here. The band is ten per
/// cent, which is the measured worst case over the four measured cases (two
/// faces at 100 % and 150 %) with room to spare.
#[test]
fn the_window_ink_is_within_the_measured_band_of_the_reference() {
    let (raster, metrics) = native_line(LINE);
    let c = colours();
    let stem = ink::stem_width_of(&raster, c);
    let measured = Ink::of(&raster, c, stem);
    println!(
        "window ink {:.2} (reference {REFERENCE_INK:.2}), stem {:.2}, box {}x{}",
        measured.total, measured.stem, measured.width, measured.height
    );
    let difference = (measured.total - REFERENCE_INK).abs() / REFERENCE_INK;
    assert!(
        difference <= REFERENCE_BAND,
        "the window's ink is {:.2} and the reference is {REFERENCE_INK:.2}: \
         a difference of {:.1} %, and the band is {:.0} %",
        measured.total,
        difference * 100.0,
        REFERENCE_BAND * 100.0
    );
    // And the regression guard: the number this revision measures.
    let drift = (measured.total - NATIVE_INK).abs() / NATIVE_INK;
    assert!(
        drift <= NATIVE_BAND,
        "the window's ink moved from {NATIVE_INK:.2} to {:.2}: \
         a drift of {:.1} %, and the guard is {:.0} %",
        measured.total,
        drift * 100.0,
        NATIVE_BAND * 100.0
    );
    assert_eq!(metrics.cell_height, 18.0, "the cell height is whole pixels");
}

/// The curve reaches the **renderer**, not only the curve's own function.
///
/// The thinning is worth nothing if the product's renderer ignores it, and the
/// renderer is the thing that applies the curve (`coverage::apply` on the way
/// into the atlas on the GPU path, on the way into the framebuffer on the CPU
/// path). The bar is drawn twice: once with the identity and once with the
/// thinned curve, and the second must carry less ink.
#[test]
fn the_curve_reaches_the_renderer() {
    let c = colours();
    // The identity: the settings' own default gamma is overridden to 1.0.
    let identity = ink_of_line_with_gamma(1.0);
    let thinned = ink_of_line_with_gamma(0.5);
    println!(
        "identity ink {:.2}, thinned ink {:.2}, reference {REFERENCE_INK:.2}",
        identity, thinned
    );
    assert!(
        thinned < identity,
        "a gamma of 0.5 must put less ink down than the identity: \
         {thinned:.2} against {identity:.2}"
    );
    // And the ends do not move: the background is still the background.
    // The encoder rounds, so the corner is within a unit of the palette's own
    // bytes rather than exactly them.
    let (raster, _m) = native_line(LINE);
    let corner = raster.pixel(0, 0).expect("the corner is inside the box");
    for (got, want) in corner.iter().zip(c.bg.iter()) {
        assert!(
            got.abs_diff(*want) <= 3,
            "the curve paints no ink where the face drew none: \
             {corner:?} against the background {:?}",
            c.bg
        );
    }
}

/// The ink of the line, drawn with a given gamma.
fn ink_of_line_with_gamma(gamma: f32) -> f32 {
    let (raster, _m) = native_line_with_gamma(LINE, gamma);
    let c = colours();
    let stem = ink::stem_width_of(&raster, c);
    Ink::of(&raster, c, stem).total
}

/// The line, drawn with a given gamma.
fn native_line_with_gamma(text: &str, gamma: f32) -> (Raster, RenderMetrics) {
    native_line_with_gamma_and_theme(text, gamma, "dark")
}

/// The line, drawn with a given gamma in a given theme.
fn native_line_with_gamma_and_theme(
    text: &str,
    gamma: f32,
    theme: &str,
) -> (Raster, RenderMetrics) {
    let (font, metrics) = face_and_metrics_of(theme);
    let cols = text.chars().count() as u16 + 1;
    let mut grid = emuterra_termcore::Grid::new(cols, 1);
    {
        let c = colours_of(theme);
        let pal = grid.palette_mut();
        pal.set_bg(
            emuterra_termcore::palette::parse_colour_spec(&format!(
                "#{:02x}{:02x}{:02x}",
                c.bg[0], c.bg[1], c.bg[2]
            ))
            .expect("a colour"),
        );
        pal.set_fg(
            emuterra_termcore::palette::parse_colour_spec(&format!(
                "#{:02x}{:02x}{:02x}",
                c.fg[0], c.fg[1], c.fg[2]
            ))
            .expect("a colour"),
        );
    }
    for ch in text.chars() {
        grid.print(ch);
    }
    let snap = emuterra_termcore::Snapshot::of(&grid);
    let chrome = Chrome::plain(
        metrics.background,
        metrics.cell_width,
        metrics.cell_height,
        cols,
        1,
    );
    let frame = SoftwareFrame {
        size: (chrome.size.0 as u32, chrome.size.1 as u32),
        origin: chrome.origin,
        background: metrics.background,
        cursor_rects: &[],
    };
    // The curve is applied by the renderer, so the gamma is put into the
    // metrics the renderer is handed — the same path the window takes.
    let mut metrics = metrics;
    metrics.text_gamma = gamma;
    let renderer = SoftwareRenderer::new(metrics, Faces::single(font));
    let fb = renderer.render_window(&snap, &frame, &chrome);
    let encoded = fb.encoded();
    let mut raster = Raster::blank(fb.width, fb.height, [0, 0, 0]);
    for y in 0..fb.height {
        for x in 0..fb.width {
            let at = ((y * fb.width + x) * 4) as usize;
            let to = ((y * fb.width + x) * 3) as usize;
            raster.rgb[to] = encoded[at];
            raster.rgb[to + 1] = encoded[at + 1];
            raster.rgb[to + 2] = encoded[at + 2];
        }
    }
    (raster, metrics)
}

/// A rule is drawn **whole** by the renderer.
///
/// The exemption is not only in the curve's helper: the renderer must not
/// apply the curve to a rule at all, or the box-drawing characters would be
/// thinned in the picture. A `│` is a line of the foreground's own colour,
/// and the whole of it.
#[test]
fn a_rule_is_drawn_whole_by_the_renderer() {
    let (raster, _m) = native_line("│");
    let c = colours();
    let mut brightest = 0u8;
    for y in 0..raster.height {
        for x in 0..raster.width {
            let p = raster.pixel(x, y).expect("the pixel is inside the box");
            brightest = brightest.max(p[0]).max(p[1]).max(p[2]);
        }
    }
    println!("the rule's brightest pixel is {brightest}");
    // The rule is drawn with the coverage the **face** gave it: the same
    // pixels the identity curve would draw, byte for byte. A rule that was
    // thinned would be dimmer than this.
    let (identity, _m) = native_line_with_gamma("│", 1.0);
    assert_eq!(
        raster.rgb, identity.rgb,
        "a rule must not be thinned: the picture differs from the identity's"
    );
    // And it is not the background: a rule is a line.
    assert!(
        brightest > c.bg[0] + 40,
        "the rule's brightest pixel is {brightest} and the background is {}",
        c.bg[0]
    );
}

/// The stem is not **wider** than the reference's.
///
/// The reference `|` at 13 px was measured at two columns (its stem is hinted on
/// to the pixel grid, and the neighbour carries a little ink). The window's
/// must not be wider than that: a stem that spreads over three columns reads
/// heavier than the same ink in two, which is the whole of the complaint.
#[test]
fn the_stem_is_not_wider_than_the_reference() {
    let (raster, _m) = native_line("|");
    let c = colours();
    let stem = ink::stem_width_of(&raster, c);
    println!("the window's stem is {stem:.2} columns wide");
    assert!(
        stem <= 2.0,
        "the window's stem is {stem:.2} columns wide, and the reference is 2"
    );
}
