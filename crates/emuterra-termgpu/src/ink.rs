//! **Ink**: the number that says how heavy a line of text reads.
//!
//! ## Why a number and not a picture
//!
//! "The terminal's text looks heavier than hinted text" is a claim about
//! two pictures that sit side by side, and the eye is good at it. The eye is
//! bad at it **repeatedly**: the same sentence can be read as heavier on a
//! Tuesday and as lighter on a Wednesday, and there is no way to settle the
//! argument without moving something.
//!
//! So the tree measures instead. The **ink** of a line is the sum of
//! `1 - luminance` over the pixels the line covers: how much darker (or, on a
//! light theme, how much lighter) the text made the box it sits in. Two lines
//! with the same ink, drawn with the same face at the same size, are the same
//! weight to within the measurement.
//!
//! ## What is measured, and against what
//!
//! * The **rasterizer** side is this crate's own rasterizer: `fontdue` rasterises
//!   the glyph, [`crate::coverage`] applies the curve, and the coverage is
//!   blended against the background the way the glyph pass blends it — in the
//!   surface's own (sRGB) bytes, with a linear alpha. Nothing here
//!   approximates the window: these are the same bytes the atlas holds.
//! * The **reference** side is a picture: hinted text rendering, read
//!   back from a PNG, which the terminal has to match.
//!
//! The two are measured over the **same box** — the same pixels, the same
//! background, the same text — so the two numbers are comparable.
//!
//! ## Why the box is the same size on both sides
//!
//! The mean of a box depends on the box. A line with wide spacing has less ink
//! per pixel than the same line tightly packed, and a box that is taller than
//! the glyphs dilutes both sides equally — which is harmless — but a box that
//! is a different *shape* on the two sides does not cancel. So the box is
//! fixed by the **cell**: the face's advance and the face's line height at the
//! size in question, and both renderers draw the line into it.
//!
//! ## The stem
//!
//! The ink answers "how much". The eye also asks "how wide", so the **stem
//! width** is measured too: the number of columns in which the glyph's ink
//! reaches at least half the foreground's distance from the background. A curve
//! that thins the stems but keeps the ink (by lifting the core) looks bolder
//! and lighter at the same time, and only the two numbers together say which
//! happened.

use crate::coverage;

/// The background and the foreground of one measurement, in sRGB bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InkColours {
    /// The background the text is drawn on.
    pub bg: [u8; 3],
    /// The text's own colour.
    pub fg: [u8; 3],
}

impl InkColours {
    /// A pair of colours, from two `#rrggbb` strings.
    ///
    /// The hex is read here rather than by the caller so that a measurement
    /// and its evidence cannot disagree about what colour was measured.
    pub fn from_hex(bg: &str, fg: &str) -> Option<Self> {
        Some(Self {
            bg: hex_to_rgb(bg)?,
            fg: hex_to_rgb(fg)?,
        })
    }
}

/// One `#rrggbb`, or `None` when the string is not one.
fn hex_to_rgb(hex: &str) -> Option<[u8; 3]> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([(v >> 16) as u8, ((v >> 8) & 0xff) as u8, (v & 0xff) as u8])
}

/// The relative luminance of an sRGB byte triple, in `0.0 ..= 1.0`.
///
/// The **sRGB** luminance coefficients, not a flat average: the eye is not
/// equally sensitive to the three channels, and a green-heavy colour has to
/// count as more ink than a blue-heavy one of the same average.
pub fn luminance(rgb: [u8; 3]) -> f32 {
    let f = |c: u8| {
        let c = f32::from(c) / 255.0;
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(rgb[0]) + 0.7152 * f(rgb[1]) + 0.0722 * f(rgb[2])
}

/// A rasterised line: the pixels the text made, in sRGB bytes.
#[derive(Debug, Clone)]
pub struct Raster {
    /// The box's width, in pixels.
    pub width: u32,
    /// The box's height, in pixels.
    pub height: u32,
    /// The box's pixels, three bytes each, row by row.
    pub rgb: Vec<u8>,
}

impl Raster {
    /// The pixel at `(x, y)`, or `None` outside the box.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 3]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let at = ((y * self.width + x) * 3) as usize;
        Some([self.rgb[at], self.rgb[at + 1], self.rgb[at + 2]])
    }

    /// A box of one colour — the background, before anything is drawn on it.
    pub fn blank(width: u32, height: u32, colour: [u8; 3]) -> Self {
        let mut rgb = Vec::with_capacity((width * height * 3) as usize);
        for _ in 0..(width * height) {
            rgb.extend_from_slice(&colour);
        }
        Self { width, height, rgb }
    }
}

/// What a line of text measured.
#[derive(Debug, Clone, Copy)]
pub struct Ink {
    /// The **total** ink: the sum of `1 - luminance` over the box.
    ///
    /// The sum, not the mean: the two renderers are measured over the same box,
    /// so the sum is the number that answers "how much ink did this line put
    /// down", and the mean is only that divided by a constant.
    pub total: f32,
    /// The total ink per pixel of the box.
    pub mean: f32,
    /// The **stem width** of the measured character, in pixels.
    ///
    /// The number of columns in which the ink reaches at least half the way
    /// from the background to the foreground.
    pub stem: f32,
    /// The box the measurement was taken over.
    pub width: u32,
    /// The box's height, in pixels.
    pub height: u32,
}

impl Ink {
    /// The measurement of an already-rasterised box.
    pub fn of(raster: &Raster, colours: InkColours, stem: f32) -> Self {
        let bg = luminance(colours.bg);
        let mut total = 0.0f32;
        for px in raster.rgb.as_chunks::<3>().0 {
            let l = luminance([px[0], px[1], px[2]]);
            // The distance from the background, so that the sign of the
            // difference does not matter: light text on a dark ground and dark
            // text on a light ground both count as ink.
            total += (l - bg).abs();
        }
        let pixels = raster.width as f32 * raster.height as f32;
        Self {
            total,
            mean: if pixels > 0.0 { total / pixels } else { 0.0 },
            stem,
            width: raster.width,
            height: raster.height,
        }
    }
}

/// The face's advance and line height at `px` — the **cell** the measurement
/// is drawn in.
///
/// The advance is the face's own, and the line height is the face's ascent
/// plus its descent plus its line gap: the same numbers the renderer reads
/// when it measures a face (`metrics.rs`).
pub fn cell_of(font: &fontdue::Font, px: f32) -> (f32, f32) {
    let (ascent, descent, gap) = line_metrics(font, px);
    let advance = font.metrics('M', px).advance_width.max(1.0);
    (advance, (ascent - descent + gap).max(1.0))
}

/// The face's ascent, descent and line gap at `px`.
///
/// A face without line metrics (a bitmap face, a broken `hhea`) falls back to
/// the usual four-fifths ascent, which is what the renderer falls back to as
/// well — a measurement that placed the baseline differently from the window
/// would compare two different pictures.
pub fn line_metrics(font: &fontdue::Font, px: f32) -> (f32, f32, f32) {
    match font.horizontal_line_metrics(px) {
        Some(l) => (l.ascent, l.descent, l.line_gap),
        None => (px * 0.8, px * 0.2, 0.0),
    }
}

/// Rasterise `text` into a box of `width` × `height` pixels, the way the
/// window's glyph pass draws it.
///
/// * `gamma` and `contrast` are the curve's own two numbers, applied exactly
///   as the atlas applies them (`coverage::apply`).
/// * The glyphs are placed on the face's **baseline**, at whole pixels, the
///   way `pipeline.rs` places them: the glyph's own `xmin` to the left of the
///   cell's origin and its ink box's top at `ascent - (ymin + height)`.
/// * The coverage is blended against the background **in the surface's own
///   bytes**, with a linear alpha — the same blend the fragment shader does.
#[allow(
    clippy::too_many_arguments,
    reason = "the face, the line, the size, the curve, the colours and the box are all needed to draw it, and a struct would wrap values the one caller already has"
)]
pub fn rasterise_line(
    font: &fontdue::Font,
    text: &str,
    px: f32,
    gamma: f32,
    contrast: f32,
    colours: InkColours,
    width: u32,
    height: u32,
) -> Raster {
    let mut raster = Raster::blank(width, height, colours.bg);
    let (ascent, _descent, _gap) = line_metrics(font, px);
    let advance = font.metrics('M', px).advance_width.max(1.0);
    // The line's **top**: the highest a glyph's ink reaches above the box's
    // top edge. A face whose ascent is smaller than its own line (Consolas at
    // 13 px, whose ascent is 9.7 px and whose line is 15.2 px) would put its
    // ascenders above the box and lose them, and a measurement that loses the
    // ascenders measures a different line than the one the window draws. The
    // whole line is therefore shifted down by as much as it needs.
    let mut top = 0f32;
    for c in text.chars() {
        if c == ' ' {
            continue;
        }
        let (m, _) = font.rasterize(c, px);
        if m.width == 0 || m.height == 0 {
            continue;
        }
        top = top.min(ascent - (m.ymin as f32 + m.height as f32));
    }
    let shift = -top;
    for (i, c) in text.chars().enumerate() {
        if c == ' ' {
            continue;
        }
        let (m, mut bitmap) = font.rasterize(c, px);
        coverage::apply(&mut bitmap, gamma, contrast);
        if m.width == 0 || m.height == 0 {
            continue;
        }
        let cell_x = (i as f32 * advance).round() as i64;
        let left = cell_x + m.xmin as i64;
        let glyph_top = (ascent - (m.ymin as f32 + m.height as f32)).round() as i64;
        let top = glyph_top + shift as i64;
        for gy in 0..m.height {
            for gx in 0..m.width {
                let a = bitmap[gy * m.width + gx];
                if a == 0 {
                    continue;
                }
                let px_x = left + gx as i64;
                let px_y = top + gy as i64;
                if px_x < 0 || px_y < 0 || px_x >= i64::from(width) || px_y >= i64::from(height) {
                    continue;
                }
                blend(&mut raster, px_x as u32, px_y as u32, a, colours);
            }
        }
    }
    raster
}

/// One pixel of coverage, blended over what is already there.
///
/// ## The blend is in **linear** light
///
/// The window's surface is sRGB and the glyph pass writes **linear** values,
/// which the surface encodes as it stores them. The CPU path does the same:
/// it blends in linear light and encodes for itself. So the blend here is
/// linear too, and the result is encoded back to sRGB bytes — the same two
/// steps, in the same order, as the product's.
///
/// Blending the sRGB bytes directly would be a *different* picture, and not a
/// slightly different one: the sRGB curve is steep in the midtones, so the
/// same coverage lands in a different byte.
fn blend(raster: &mut Raster, x: u32, y: u32, alpha: u8, colours: InkColours) {
    let a = f32::from(alpha) / 255.0;
    let at = ((y * raster.width + x) * 3) as usize;
    for c in 0..3 {
        let bg = srgb_to_linear(f32::from(colours.bg[c]) / 255.0);
        let fg = srgb_to_linear(f32::from(colours.fg[c]) / 255.0);
        let out = (bg + (fg - bg) * a).clamp(0.0, 1.0);
        raster.rgb[at + c] = (linear_to_srgb(out) * 255.0).round() as u8;
    }
}

/// One sRGB channel from its bytes to linear light.
fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// One linear channel back to sRGB.
fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// The **stem width** of a box, in pixels.
///
/// The width of the glyph's stem, measured the way the eye reads it: the
/// **row with the most ink** in the box is the stem's core row, and the stem
/// is the run of columns in that row whose ink reaches at least half the way
/// from the background to the foreground.
///
/// The row, rather than the whole glyph, because a glyph's *other* parts
/// (the bar of a `T`, the dot of an `i`) are wide and would be counted as
/// stem; and the peak row, because that is where the stem is.
pub fn stem_width_of(raster: &Raster, colours: InkColours) -> f32 {
    let bg = luminance(colours.bg);
    let fg = luminance(colours.fg);
    let distance = (fg - bg).abs();
    if distance < f32::EPSILON || raster.width == 0 || raster.height == 0 {
        return 0.0;
    }
    // The row with the most ink.
    let mut best_row = 0usize;
    let mut best = -1.0f32;
    for y in 0..raster.height {
        let mut row = 0.0f32;
        for x in 0..raster.width {
            let p = raster.pixel(x, y).expect("the pixel is inside the box");
            row += (luminance(p) - bg).abs();
        }
        if row > best {
            best = row;
            best_row = y as usize;
        }
    }
    // The columns of that row that carry the stem.
    let mut columns = 0f32;
    for x in 0..raster.width {
        let p = raster
            .pixel(x, best_row as u32)
            .expect("the pixel is inside the box");
        if (luminance(p) - bg).abs() >= distance * 0.5 {
            columns += 1.0;
        }
    }
    columns
}
