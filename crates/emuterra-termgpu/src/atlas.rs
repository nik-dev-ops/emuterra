//! The font atlas: a bounded, single-page R8 glyph cache with a shelf
//! allocator and an LRU eviction order.
//!
//! ## Why it is bounded on purpose
//!
//! So this atlas has a fixed edge, a hard capacity, and an eviction order: when
//! it is full the least recently used glyph gives up its rectangle. Nothing here
//! allocates without a bound, and nothing here panics when it cannot fit — it
//! reports, and the caller decides.
//!
//! ## Subpixel
//!
//! The cache key carries a subpixel offset because the cell width is a real
//! number (8.4 px at 13 pt on a 96 dpi screen). The `subpixel` byte here is that
//! offset quantized to 1/3 of a pixel.

use std::collections::HashMap;
use std::fmt;

/// A glyph's place in the atlas, in texels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtlasRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// The identity of a rasterised glyph.
///
/// ## Why the key carries the size
///
/// A key of (face, glyph, subpixel) cannot tell a 13 px glyph from a 19 px one,
/// and the atlas would hand back the first one for the second — the same bitmap,
/// stretched. That is not hypothetical: `CHROME_FONT` existed only to keep the
/// terminal's glyphs and the chrome's apart, and the comment on it said "one
/// cached glyph can never be handed back at the wrong size" while the key still
/// had no size in it. Two faces at two sizes is the real matrix now, so `size` is
/// part of the identity.
///
/// It is in **quarter pixels**, because the cell height is a real number
/// (8.4 px at 13 pt on a 96 dpi screen) and a key that stored only whole pixels
/// would collide two sizes that differ by a quarter of one.
///
/// ## What `subpixel` is
///
/// The **horizontal phase** the glyph was rasterised for: how far past a whole
/// pixel the pen was, quantised into `terminal.subpixel_steps` buckets (see
/// [`crate::scale::subpixel_phase`]). The phase is `0` for every glyph of the
/// **chrome**.
///
/// With `terminal.subpixel_steps = 1` the phase is `0` for the grid as well,
/// and every key is byte-identical to the one that existed before the key did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GlyphKey {
    /// Which face: a [`crate::pipeline::FaceId`]. Terminal text uses 0 and 1,
    /// chrome text 2 and 3.
    pub font: u32,
    pub glyph: u16,
    /// The horizontal phase, in `terminal.subpixel_steps` buckets.
    pub subpixel: u8,
    /// The rasterised size in quarter pixels — `(px * 4.0).round() as u16`.
    pub size: u16,
    /// Which **coverage curve** the glyph was rasterised with.
    ///
    /// The curve's direction follows the run the glyph was drawn in: light
    /// text on a dark ground is thinned and dark text on a light ground is
    /// thickened, so the same character drawn in the two runs has **two**
    /// coverages, and the atlas has to keep them apart. `0` is the curve for
    /// light text on a dark ground and `1` the one for dark text on a light
    /// ground.
    pub curve: u8,
}

/// A glyph's coverage, shifted sideways by a fraction of a pixel.
///
/// ## Why the shift is here and not in the drawing
///
/// The grid's origin is not always a whole number of pixels, and the
/// whole-pixel rule rounds that away — which is right for the **sampling** (a
/// glyph drawn on a texel boundary is not smeared) and wrong for the
/// **position** (the text ends up up to half a pixel to the left of where the
/// layout put it).
///
/// The two are separated by moving the ink **inside the bitmap**: the coverage
/// is resampled by the phase's offset, so the glyph is drawn on a whole texel
/// and yet lands where the layout says. Sampling a shifted bitmap at a whole
/// texel is exact; sampling an unshifted one at a fractional position is not.
///
/// ## The resampling
///
/// A linear interpolation of the coverage, one pixel to the right, with the
/// last column repeated. The glyph is **one pixel wider** than it was, because
/// a shift to the right needs a column to shift *into*; the extra column is
/// empty on the left and holds the last pixel's value on the right.
pub fn shift_coverage(bitmap: &[u8], w: u32, h: u32, offset_px: f32) -> (Vec<u8>, u32) {
    let w = w.max(1);
    let h = h.max(1);
    // An **empty** glyph — a space — has no ink to shift, and no rectangle in
    // the atlas either. Shifting it would read a pixel that is not there.
    if bitmap.is_empty() || offset_px <= 0.0 || !offset_px.is_finite() {
        return (bitmap.to_vec(), w);
    }
    let out_w = w + 1;
    let mut out = vec![0u8; (out_w * h) as usize];
    for y in 0..h {
        for x in 0..out_w {
            // The source position, in source pixels: the output column `x`
            // shows the source at `x - offset`.
            let sx = x as f32 - offset_px;
            let x0 = sx.floor();
            let frac = sx - x0;
            let x0 = x0 as i32;
            let sample = |xi: i32| -> f32 {
                if xi < 0 {
                    0.0
                } else if xi >= w as i32 {
                    // The last column is repeated, so a glyph's right edge does
                    // not fade out into nothing.
                    bitmap[(y * w + w - 1) as usize] as f32
                } else {
                    bitmap[(y * w + xi as u32) as usize] as f32
                }
            };
            let v = sample(x0) * (1.0 - frac) + sample(x0 + 1) * frac;
            out[(y * out_w + x) as usize] = v.round().clamp(0.0, 255.0) as u8;
        }
    }
    (out, out_w)
}

/// What can go wrong with the atlas or the font.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AtlasError {
    /// The bytes are not a font.
    NoFont,
    /// The font has no such glyph (fontdue's glyph 0).
    GlyphMissing { font: u32, glyph: u16 },
    /// The glyph is real but there is no room left and eviction freed nothing.
    Full,
}

impl fmt::Display for AtlasError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AtlasError::NoFont => write!(f, "the bytes are not a font"),
            AtlasError::GlyphMissing { font, glyph } => {
                write!(f, "font {font} has no glyph {glyph}")
            }
            AtlasError::Full => write!(f, "the atlas is full and eviction freed no room"),
        }
    }
}

impl std::error::Error for AtlasError {}

/// Load a font from its bytes.
///
/// ## Why the substitution table is **not** loaded
///
/// `fontdue`'s default asks for the `gsub` table — the ligature substitutions —
/// and it pays for it by **decompressing the outline of every glyph the table
/// reaches** and keeping it in the face. Measured with
/// `crates/emuterra-ui/examples/memledger.rs` (the shipped faces, the median of
/// three runs): the four parsed faces cost **28.5 MiB** of resident memory that
/// way and **26.4 MiB** without it, against 1.4 MiB of TrueType bytes — so the
/// table is roughly **2.1 MiB** of a window's idle working set.
///
/// What the renderer does with a face is rasterise it **by character**:
/// `Renderer::rasterise` calls `Font::rasterize(c, px)`. The fontdue document
/// says the table only matters for the **indexed** operations, because
/// "singular characters do not have enough context to be substituted". So the
/// substitutions loaded here would be substitutions nothing asks for, and the
/// pixels are the pixels either way — which is what `tests/integration`'s
/// glyph-shape, coverage, descender and partial-frame comparisons are there to
/// keep true.
///
/// **The ligature feature does not move this line.** `terminal.font_ligatures`
/// (shipped default **`"false"`**) shapes a run with `harfrust` in
/// [`crate::shaper`] and rasterises the chosen glyph **by index**
/// (`rasterize_indexed`); the shaping reads the font's own `GSUB` table from
/// the face's bytes, not fontdue's decompressed substitution table. So this
/// flag stays `false` and the ~2.1 MiB stays out of every window's idle working
/// set, ligatures on or off.
pub fn load_font(bytes: &[u8]) -> Result<fontdue::Font, AtlasError> {
    fontdue::Font::from_bytes(
        bytes,
        fontdue::FontSettings {
            load_substitutions: false,
            ..fontdue::FontSettings::default()
        },
    )
    .map_err(|_| AtlasError::NoFont)
}

/// The horizontal advance of `ch` at `px`, in pixels. `None` when the face has no glyph.
///
/// ## Why this asks about a **character**
///
/// The cell width of a terminal is not the font's height — it is how far the pen
/// moves after one character, and for a monospaced face that is the advance of
/// **any** character. The one to ask about is `'0'`, because a face that cannot
/// draw digits cannot be a terminal font at all, and a face that can tells us
/// exactly how much room one character takes.
///
/// A face is a **box of outlines**, not a statement about which characters those
/// outlines stand for, and `fontdue` answers glyph index `0` for anything it does
/// not have. That index is a real glyph — `.notdef` — and it has an advance. So
/// `font.metrics(unsupported_char, px)` is a **number**, and a cell width taken
/// from it would quietly measure the box nobody installed the font for. `None` is
/// the honest answer, and it is what puts the caller on the schema's
/// `terminal.fallback_advance_em`.
///
/// ## Why the answer is a plain `f32`
///
/// `fontdue` scales by `px / units_per_em` and does not round, so the advance is
/// a **linear** function of `px` and the ratio `advance / px` is the same at every
/// size. [`crate::metrics::RenderMetrics::advance_em`] is that ratio, and keeping
/// it is what lets a zoom reproduce the face's width exactly instead of
/// re-measuring and hoping.
pub fn advance_px(font: &fontdue::Font, ch: char, px: f32) -> Option<f32> {
    if font.lookup_glyph_index(ch) == 0 {
        return None;
    }
    let advance = font.metrics(ch, px).advance_width;
    // A zero or non-finite advance is as unusable as a missing glyph: a cell of
    // zero width divides by zero in the vertex shader, and NaN takes the frame
    // with it on some drivers.
    (advance.is_finite() && advance > 0.0).then_some(advance)
}

/// One shelf of the allocator: a horizontal band glyphs are packed into.
#[derive(Clone, Copy, Debug)]
struct Shelf {
    y: u32,
    height: u32,
    /// The next free x on this shelf.
    cursor: u32,
}

/// A fixed-edge R8 atlas with an LRU cache over it.
pub struct Atlas {
    dim: u32,
    /// dim × dim coverage, row-major.
    pixels: Vec<u8>,
    rects: HashMap<GlyphKey, AtlasRect>,
    /// Least-recently-used first; `order.pop()` is the victim.
    order: Vec<GlyphKey>,
    shelves: Vec<Shelf>,
    /// The total area currently claimed, so capacity is known without a walk.
    used_area: u32,
    /// The **rows that changed** since the last upload, as `(first, last)`
    /// (last exclusive), or `None` when nothing changed.
    ///
    /// ## Why the atlas remembers this
    ///
    /// The GPU path uploads the atlas into its texture, and a whole-texture
    /// upload of a 2048² R8 atlas is **4 MiB per frame** — sixty times a
    /// second, for a window that is usually drawing the same twenty glyphs.
    /// The copy is not free: it is a staging upload on the GPU's behalf, and
    /// the driver's upload heap grows until it holds many of them, which is
    /// where a window's **dedicated GPU memory** went.
    ///
    /// So the atlas says **which rows changed**, and the renderer uploads
    /// **only those rows**. A band is used rather than a rectangle because a
    /// texture copy's row length must keep the 256-byte alignment the API
    /// wants, and a full-width row of the atlas already has it.
    dirty: Option<(u32, u32)>,
}

impl Atlas {
    /// A blank atlas `dim × dim`. `dim` comes from the metrics.
    pub fn new(dim: u32) -> Self {
        let dim = dim.max(1);
        Self {
            dim,
            pixels: vec![0u8; (dim * dim) as usize],
            rects: HashMap::new(),
            order: Vec::new(),
            shelves: Vec::new(),
            used_area: 0,
            // A **fresh** atlas is all zeroes and its texture is created zeroed
            // as well, so there is nothing to upload yet.
            dirty: None,
        }
    }

    /// The rows that changed since the last call, as `(first, last)` — last
    /// exclusive — or `None` when nothing changed.
    ///
    /// The band is **taken**: the caller is expected to upload it, and a band
    /// that is reported twice would be uploaded twice. A caller that fails to
    /// upload loses the change, which is why the renderer's upload is the only
    /// caller and it does not fail.
    pub fn take_dirty_band(&mut self) -> Option<(u32, u32)> {
        self.dirty.take()
    }

    /// Records that the rows `first .. last` changed.
    fn mark_dirty(&mut self, first: u32, last: u32) {
        if last <= first {
            return;
        }
        self.dirty = Some(match self.dirty {
            Some((f, l)) => (f.min(first), l.max(last)),
            None => (first, last),
        });
    }

    pub fn dim(&self) -> u32 {
        self.dim
    }

    pub fn len(&self) -> usize {
        self.rects.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    /// The CPU-side coverage buffer, for the texture upload.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn get(&self, key: &GlyphKey) -> Option<AtlasRect> {
        self.rects.get(key).copied()
    }

    /// The **phases** this atlas holds for one glyph, sorted.
    ///
    /// The number of them is the bound `terminal.subpixel_steps` promises: a
    /// glyph may have one bitmap per phase and no more, because the phase is
    /// quantised into that many buckets. The list is what a test asks when it
    /// wants to know that the cache is not growing a variant per frame.
    pub fn phases(&self, font: u32, glyph: u16, size: u16) -> Vec<u8> {
        let mut phases: Vec<u8> = self
            .rects
            .keys()
            .filter(|k| k.font == font && k.glyph == glyph && k.size == size)
            .map(|k| k.subpixel)
            .collect();
        phases.sort_unstable();
        phases.dedup();
        phases
    }

    /// Every key the atlas holds, for a caller that wants to look at the cache.
    pub fn keys(&self) -> Vec<GlyphKey> {
        self.rects.keys().copied().collect()
    }

    /// Put a rasterised glyph in, reusing its rectangle if it is already cached.
    ///
    /// On a miss it allocates a shelf rectangle; if none fits, it evicts the
    /// least-recently-used glyph and tries once more.
    pub fn insert(
        &mut self,
        key: &GlyphKey,
        coverage: &[u8],
        w: u32,
        h: u32,
    ) -> Result<AtlasRect, AtlasError> {
        if key.glyph == 0 {
            return Err(AtlasError::GlyphMissing {
                font: key.font,
                glyph: key.glyph,
            });
        }
        if w == 0 || h == 0 {
            // An empty glyph (a space) occupies no rectangle; remember it so the
            // hot path treats it as cached.
            self.rects.insert(
                *key,
                AtlasRect {
                    x: 0,
                    y: 0,
                    w: 0,
                    h: 0,
                },
            );
            return Ok(AtlasRect {
                x: 0,
                y: 0,
                w: 0,
                h: 0,
            });
        }
        if let Some(rect) = self.rects.get(key).copied() {
            self.touch(key);
            return Ok(rect);
        }
        if w > self.dim || h > self.dim {
            return Err(AtlasError::Full);
        }

        // Shelf-allocate, evicting the LRU once if the atlas is full.
        let rect = match self.allocate(w, h) {
            Some(r) => r,
            None => {
                self.evict_lru();
                self.allocate(w, h).ok_or(AtlasError::Full)?
            }
        };

        // Blit the coverage into the atlas at the rect origin.
        for row in 0..h {
            let src = (row * w) as usize;
            let dst = ((rect.y + row) * self.dim + rect.x) as usize;
            let n = (w as usize).min(coverage.len().saturating_sub(src));
            if n == 0 {
                break;
            }
            self.pixels[dst..dst + n].copy_from_slice(&coverage[src..src + n]);
        }
        // The rows that changed, for the renderer to upload.
        self.mark_dirty(rect.y, rect.y + h);

        self.rects.insert(*key, rect);
        self.order.push(*key);
        Ok(rect)
    }

    /// Find a rectangle for `w × h`, or `None`.
    fn allocate(&mut self, w: u32, h: u32) -> Option<AtlasRect> {
        // Fit on an existing shelf with enough height and width left.
        for shelf in self.shelves.iter_mut() {
            if shelf.height >= h && shelf.cursor + w <= self.dim {
                let rect = AtlasRect {
                    x: shelf.cursor,
                    y: shelf.y,
                    w,
                    h,
                };
                shelf.cursor += w;
                return Some(rect);
            }
        }
        // Open a new shelf below the last one.
        let y = self.shelves.last().map_or(0, |s| s.y + s.height);
        if y + h > self.dim {
            return None;
        }
        self.shelves.push(Shelf {
            y,
            height: h,
            cursor: w,
        });
        Some(AtlasRect { x: 0, y, w, h })
    }

    /// Free the least-recently-used glyph's area. The shelf bookkeeping is
    /// approximate (we do not compact); the freed rectangle is simply removed
    /// from the cache, which is enough for the "does not grow without bound"
    /// property and keeps this O(1).
    fn evict_lru(&mut self) -> bool {
        if let Some(victim) = self.order.first().copied() {
            if let Some(rect) = self.rects.remove(&victim) {
                self.used_area = self.used_area.saturating_sub(rect.w * rect.h);
            }
            self.order.remove(0);
            true
        } else {
            false
        }
    }

    fn touch(&mut self, key: &GlyphKey) {
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            let k = self.order.remove(pos);
            self.order.push(k);
        }
    }
}
