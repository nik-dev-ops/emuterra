//! The per-glyph fallback chain for the terminal face.
//!
//! The configured terminal face (Consolas by default) does not have every
//! character a program prints: Docker's tick (U+2714) and its braille spinner
//! (U+2800..U+28FF) are the everyday examples. A character the face lacks used
//! to be drawn with the face's own `.notdef` box. This module holds the **other
//! faces** such a character is looked up in.
//!
//! ## Lazy by construction
//!
//! The chain is built from a *loader* — a closure that returns the faces' bytes.
//! The loader runs **the first time a character is found missing** and never
//! before: starting a window reads no fallback file (`docs/budgets.md`, start-up).
//! `emuterra-ui` supplies the loader (bundled JetBrains Mono, then the platform
//! list from `terminal.font_fallback`); this crate only knows "a list of faces".
//!
//! ## Placement
//!
//! A fallback face has its own advance, so its glyph is **scaled to the cell**
//! and **centred in it**: the em is scaled by `cell / advance` (kept within a
//! sane band), shrunk further when the ink would still overflow, and the ink box
//! is centred. The cell is one column wide, or two when the cell holds a wide
//! character, and never wider otherwise.

use std::sync::{Arc, OnceLock};

/// The first glyph-cache face number a fallback face uses.
///
/// The cache key's `font` is `0..=3` for the four real faces and `u32::MAX` for
/// the reserved `.notdef` entry; a fallback face `i` drawn in a one-column cell
/// is `FALLBACK_BASE + 2 * i`, and in a two-column cell `FALLBACK_BASE + 2 * i + 1`.
/// The cell width is in the key because the same glyph is a different picture in
/// a different cell.
pub const FALLBACK_BASE: u32 = 0x1000;

/// The glyph-cache face number of a procedurally drawn braille cell (one column,
/// then two). Below [`FALLBACK_BASE`], so it never reads as a fallback face.
pub const BRAILLE_BASE: u32 = 0x0F00;

/// The dot pattern of a braille character (`U+2800..=U+28FF`), one bit per dot.
pub fn braille_bits(c: char) -> Option<u8> {
    let v = c as u32;
    (0x2800..=0x28FF).contains(&v).then(|| (v - 0x2800) as u8)
}

/// The cache face number for a braille cell.
pub fn braille_key_font(wide: bool) -> u32 {
    BRAILLE_BASE + u32::from(wide)
}

/// Whether a cache face number is a braille cell: `Some(wide)`.
pub fn split_braille_font(font: u32) -> Option<bool> {
    (BRAILLE_BASE..BRAILLE_BASE + 2)
        .contains(&font)
        .then_some(font == BRAILLE_BASE + 1)
}

/// Draws braille pattern `bits` as eight dots, two columns by four rows, filling
/// a cell of `cell_w x cell_h` whose baseline is `ascent` px below its top.
///
/// Drawn like box drawing is: no face has to carry it, and the dots meet the
/// cell edges the same on every machine. The glyph index in the cache is
/// `bits + 1`, so the blank pattern is a real (empty) entry and not `.notdef`.
pub fn braille(bits: u8, cell_w: f32, cell_h: f32, ascent: f32) -> (fontdue::Metrics, Vec<u8>) {
    let w = cell_w.round().max(1.0) as usize;
    let h = cell_h.round().max(1.0) as usize;
    let mut bitmap = vec![0u8; w * h];
    if bits != 0 {
        // Dot n: column 0/1, row 0..3; bits 0,1,2 are the left column rows 0..2,
        // 3,4,5 the right column rows 0..2, 6 and 7 the bottom row.
        const DOTS: [(usize, usize); 8] = [
            (0, 0),
            (0, 1),
            (0, 2),
            (1, 0),
            (1, 1),
            (1, 2),
            (0, 3),
            (1, 3),
        ];
        let r = 0.8 * (w as f32 / 4.0).min(h as f32 / 8.0);
        for (n, (col, row)) in DOTS.iter().enumerate() {
            if bits & (1 << n) == 0 {
                continue;
            }
            let cx = w as f32 * (0.25 + 0.5 * *col as f32);
            let cy = h as f32 * (0.125 + 0.25 * *row as f32);
            let x0 = ((cx - r - 1.0).floor().max(0.0)) as usize;
            let x1 = ((cx + r + 1.0).ceil() as usize).min(w);
            let y0 = ((cy - r - 1.0).floor().max(0.0)) as usize;
            let y1 = ((cy + r + 1.0).ceil() as usize).min(h);
            for y in y0..y1 {
                for x in x0..x1 {
                    let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                    let cov = (r + 0.5 - d).clamp(0.0, 1.0);
                    let p = &mut bitmap[y * w + x];
                    *p = (*p).max((cov * 255.0) as u8);
                }
            }
        }
    }
    // The bitmap's top is the cell's top.
    let m = fontdue::Metrics {
        width: w,
        height: h,
        xmin: 0,
        ymin: (ascent - h as f32).round() as i32,
        advance_width: cell_w,
        ..fontdue::Metrics::default()
    };
    (m, bitmap)
}

/// The faces to try, in order, when the terminal face has no glyph.
///
/// Cloning shares the faces and their one-time load.
#[derive(Clone, Default)]
pub struct Fallback {
    inner: Option<Arc<Inner>>,
}

struct Inner {
    loader: Box<dyn Fn() -> Vec<Vec<u8>> + Send + Sync>,
    fonts: OnceLock<Vec<fontdue::Font>>,
}

impl Fallback {
    /// No fallback: a missing glyph is the face's `.notdef`.
    pub fn none() -> Self {
        Self::default()
    }

    /// A chain whose faces are fetched by `loader` the first time a glyph is
    /// missing. A face the loader returns that cannot be parsed is skipped.
    pub fn lazy(loader: impl Fn() -> Vec<Vec<u8>> + Send + Sync + 'static) -> Self {
        Self {
            inner: Some(Arc::new(Inner {
                loader: Box::new(loader),
                fonts: OnceLock::new(),
            })),
        }
    }

    /// A chain over faces that are already in memory (tests).
    pub fn from_fonts(fonts: Vec<fontdue::Font>) -> Self {
        let cell = OnceLock::new();
        let _ = cell.set(fonts);
        Self {
            inner: Some(Arc::new(Inner {
                loader: Box::new(Vec::new),
                fonts: cell,
            })),
        }
    }

    /// Whether the faces have been fetched (they are not until a glyph is missing).
    pub fn is_loaded(&self) -> bool {
        self.inner.as_ref().is_some_and(|i| i.fonts.get().is_some())
    }

    fn fonts(&self) -> &[fontdue::Font] {
        let Some(inner) = &self.inner else {
            return &[];
        };
        inner.fonts.get_or_init(|| {
            (inner.loader)()
                .iter()
                .filter_map(|bytes| crate::atlas::load_font(bytes).ok())
                .collect()
        })
    }

    /// The first fallback face that has `c`, as `(face number, glyph index)`.
    ///
    /// This is the call that loads the chain, so it is made only for a character
    /// the terminal face lacks. Control characters and whitespace never ask.
    pub fn find(&self, c: char) -> Option<(u32, u16)> {
        self.inner.as_ref()?;
        if c.is_control() || c.is_whitespace() {
            return None;
        }
        self.fonts()
            .iter()
            .enumerate()
            .find_map(|(i, f)| match f.lookup_glyph_index(c) {
                0 => None,
                g => Some((i as u32, g)),
            })
    }

    /// The glyph cache's face number for fallback face `face` in a cell `wide` or not.
    pub fn key_font(face: u32, wide: bool) -> u32 {
        FALLBACK_BASE + face * 2 + u32::from(wide)
    }

    /// Splits a cache face number made by [`Self::key_font`]: `(face, wide)`, or
    /// `None` for one of the four real faces and the reserved `.notdef` number.
    pub fn split_key_font(font: u32) -> Option<(u32, bool)> {
        (FALLBACK_BASE..u32::MAX)
            .contains(&font)
            .then(|| ((font - FALLBACK_BASE) / 2, (font - FALLBACK_BASE) % 2 == 1))
    }

    /// Rasterises glyph `gid` of fallback face `face` for a cell.
    ///
    /// `px` is the terminal's glyph size and `cell_px` the width of **one**
    /// column. The returned metrics are already centred in the cell.
    pub fn rasterize(
        &self,
        face: u32,
        gid: u16,
        px: f32,
        cell_px: f32,
        wide: bool,
    ) -> (fontdue::Metrics, Vec<u8>) {
        let fonts = self.fonts();
        let font = &fonts[(face as usize).min(fonts.len().saturating_sub(1))];
        let room = cell_px * if wide { 2.0 } else { 1.0 };
        let advance = font.metrics_indexed(gid, px).advance_width;
        let mut scaled = px;
        if advance > 0.0 && room > 0.0 {
            // A monospaced face scales to the cell exactly; a proportional one
            // is kept within a band so a narrow mark is not blown up.
            scaled = px * (room / advance).clamp(0.6, 1.25);
        }
        let m = font.metrics_indexed(gid, scaled);
        if m.width as f32 > room && room > 0.0 {
            scaled *= room / m.width as f32;
        }
        let (mut metrics, bitmap) = font.rasterize_indexed(gid, scaled);
        // Centre the ink in the cell.
        metrics.xmin = ((room - metrics.width as f32) / 2.0).floor() as i32;
        metrics.advance_width = room;
        (metrics, bitmap)
    }
}
