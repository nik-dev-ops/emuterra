//! The **software** renderer: the same grid, drawn on the CPU.
//!
//! ## Why it exists
//!
//! A machine with no GPU adapter cannot draw a window at all — the surface
//! cannot be configured and there is nothing to present. `softbuffer` was
//! declared as a dependency for exactly this case and had **no `use`
//! anywhere**, so the fallback was a plan and not a program.
//!
//! This module is the drawing half: it turns a [`Snapshot`] into a framebuffer
//! on the CPU, through the **same layout** as the GPU path — the same cell
//! origin rule ([`crate::metrics::cell_origin`]), the same palette, the same
//! coverage curve and the same baseline arithmetic. The presentation half (a
//! `softbuffer` surface on a window) is in `emuterra-ui`, because the window
//! lives there.
//!
//! ## The colour space, and why it is the GPU path's
//!
//! The GPU path's target is `Rgba8Unorm`, and a uniform format is **linear**:
//! a `#FF8080` glyph is stored as `#FF3737`. So this module's framebuffer
//! holds **linear** bytes too, and the two paths can be compared byte for byte
//! — which is what `tests/software.rs` does, with a tolerance that was
//! **measured** and not chosen.
//!
//! ## What it draws, and what it does not
//!
//! The chrome is drawn from the **one description of it** — the
//! [`crate::pipeline::Chrome`] that `emuterra-ui`'s painter fills in — so the
//! two paths cannot disagree about what the window looks like. There is no
//! second painter here and no second description: the CPU path draws the
//! rectangles and the text runs it is handed, in the same order and with the
//! same arithmetic as the GPU path draws them.
//!
//! ## The icons, and the one thing still missing
//!
//! The chrome's icons are `ImageId`s, and on the GPU path they name textures in
//! the renderer's image store. The CPU path cannot use that store — it is a
//! `wgpu` texture, and the whole reason this renderer exists is that there is
//! no device — so it keeps its **own** store, [`IconStore`], of the same
//! handles over the icon's pixels. The blit between the two colour spaces is
//! the one the module above describes: the icon's bytes are sRGB, the
//! framebuffer is linear, and `emuterra_session::colour::srgb_to_linear` is the
//! tree's one transfer function.
//!
//! The **inline images** are still not drawn here, and that is a deliberate
//! limit rather than an unfinished one: a server's picture can be any size and
//! arrives while the window is running, so it needs the same bounded,
//! replaceable store the GPU path has; the icons are a fixed set from a
//! manifest inside the binary. `docs/guide/configuration.md` says so, and the
//! painter draws the placeholder and the reason where a picture would be.

use crate::image::{DecodedImage, ImageId};
use crate::metrics::{cell_origin, RenderMetrics};
use crate::pipeline::ClipRect;
use crate::pipeline::{Chrome, ChromeLayer, FaceId, Faces, GridDraw, IconQuad, Label, Rect};
use crate::theme;
use emuterra_termcore::syntax::Span;
use emuterra_termcore::Snapshot;
use std::sync::Arc;

/// A framebuffer on the CPU: **linear** RGBA bytes, row-major, top-left first.
///
/// The same convention the GPU path's `Rgba8Unorm` target uses, so the two can
/// be compared without a conversion in between — and a conversion in between
/// is exactly where a "the two paths differ" claim goes wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Framebuffer {
    pub width: u32,
    pub height: u32,
    /// `width × height × 4` bytes: red, green, blue, alpha.
    pub rgba: Vec<u8>,
    /// The regions a **partial** frame may write, in physical pixels.
    ///
    /// ## What it is for
    ///
    /// The caret's blink changes **one cell** and nothing else, and a frame
    /// that redraws the whole surface for it is a frame that costs the whole
    /// surface. So a frame may carry a **clip**: the regions it may write,
    /// and the pixels outside them keep what they had.
    ///
    /// ## Why a **list** and not one rectangle
    ///
    /// Because a frame can have two regions that are far apart — the caret's
    /// cell in the terminal and the clock's cell in the status strip — and a
    /// rectangle around both would be most of the window, which is the thing
    /// the clip is here to avoid.
    ///
    /// ## Why **empty** means "no clip"
    ///
    /// Because a frame with no clip is the ordinary frame, and the ordinary
    /// frame is the one every caller before the clip existed drew. An empty
    /// list that meant "nothing may be written" would make the ordinary frame
    /// draw nothing.
    pub clip: Vec<ClipRect>,
}

impl Framebuffer {
    /// A framebuffer of one colour.
    pub fn filled(width: u32, height: u32, colour: [f32; 4]) -> Self {
        let mut rgba = Vec::with_capacity((width as usize) * (height as usize) * 4);
        for _ in 0..(width as usize) * (height as usize) {
            rgba.extend_from_slice(&to_bytes(colour));
        }
        Self {
            width,
            height,
            rgba,
            clip: Vec::new(),
        }
    }

    /// Clears the framebuffer to a colour, **in place**.
    ///
    /// ## Why it exists
    ///
    /// Because a frame that draws into the **same** framebuffer does not build
    /// a new one every time, and a framebuffer of eight megabytes is eight
    /// megabytes of **fresh pages** every frame: the allocator cannot hand back
    /// a block that is still alive, so the frame faults them in again and
    /// throws them out again.
    ///
    /// The bytes are the ones [`Self::filled`] writes, so a cleared
    /// framebuffer and a new one are the same picture.
    pub fn clear(&mut self, colour: [f32; 4]) {
        let bytes = to_bytes(colour);
        for pixel in self.rgba.as_chunks_mut::<4>().0 {
            pixel.copy_from_slice(&bytes);
        }
    }

    /// Clears **only the clip's pixels** to a colour, in place.
    ///
    /// A partial frame draws over the pixels of the last frame, and glyphs
    /// and translucent rectangles are *blended*: drawn over the glyph that
    /// is already there they darken it, and a shorter text drawn over a
    /// longer one leaves the old tail. So a partial frame starts by putting
    /// the window's background back inside its clip — exactly what the
    /// ordinary frame's [`Self::clear`] does for the whole surface — and the
    /// layers then draw on the same ground a whole frame draws on.
    ///
    /// An empty clip is "no clip" and clears nothing here (the whole frame's
    /// clear is the caller's).
    pub fn clear_clip(&mut self, colour: [f32; 4]) {
        let bytes = to_bytes(colour);
        let (w, h) = (i64::from(self.width), i64::from(self.height));
        let stride = self.width as usize;
        for r in &self.clip {
            let (x0, x1) = (r.x0.clamp(0, w) as usize, r.x1.clamp(0, w) as usize);
            for y in r.y0.clamp(0, h)..r.y1.clamp(0, h) {
                let row = y as usize * stride;
                if x1 > x0 {
                    for px in self.rgba[(row + x0) * 4..(row + x1) * 4]
                        .as_chunks_mut::<4>()
                        .0
                    {
                        px.copy_from_slice(&bytes);
                    }
                }
            }
        }
    }

    /// Whether the rectangle is **entirely outside** the clip.
    ///
    /// The answer a draw loop asks before it walks a cell, a label or an
    /// icon: a thing that is entirely outside the clip contributes nothing,
    /// and walking it is the cost a partial frame is here to avoid.
    pub fn is_clipped_away(&self, x0: i64, y0: i64, x1: i64, y1: i64) -> bool {
        if self.clip.is_empty() {
            return false;
        }
        !self
            .clip
            .iter()
            .any(|r| x0 < r.x1 && x1 > r.x0 && y0 < r.y1 && y1 > r.y0)
    }

    /// Whether the pixel is **outside** the framebuffer's clip.
    ///
    /// The answer is `false` for an **empty** clip: an empty list is "no
    /// clip", and a frame with no clip writes every pixel.
    pub fn is_clipped_out(&self, px: i64, py: i64) -> bool {
        if self.clip.is_empty() {
            return false;
        }
        !self
            .clip
            .iter()
            .any(|r| px >= r.x0 && py >= r.y0 && px < r.x1 && py < r.y1)
    }

    /// The framebuffer's bytes, **encoded** the way an sRGB surface holds them.
    ///
    /// ## Why the framebuffer stays linear and the encoding is here
    ///
    /// The framebuffer is linear so that it can be compared with the GPU
    /// path's linear offscreen target without a conversion in between — and a
    /// conversion in between is exactly where a "the two paths differ" claim
    /// goes wrong. The surface that holds the bytes is an **sRGB** one, and
    /// there the encoding is part of the surface's contract: the GPU's
    /// surface does it in hardware, and the CPU path's surface does not, so
    /// the CPU path has to do it for itself or every colour is shown — and
    /// photographed — darker than the theme says.
    ///
    /// The alpha byte is **kept** as it is: alpha is not a colour, and a
    /// half-transparent pixel must not come out more transparent than it went
    /// in.
    pub fn encoded(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.rgba.len());
        for px in self.rgba.as_chunks::<4>().0 {
            out.push(encode_byte(px[0]));
            out.push(encode_byte(px[1]));
            out.push(encode_byte(px[2]));
            out.push(px[3]);
        }
        out
    }

    /// The four bytes a colour is stored as — the **same** conversion the
    /// framebuffer's own fill uses.
    ///
    /// It is public because the proof asks "how many pixels are not the
    /// window's background", and the background is a colour and not a pixel
    /// that can be read back: with a chrome in the frame, the pixel at the
    /// origin is the menu bar's band and not the window's background.
    pub fn bytes_of(colour: [f32; 4]) -> [u8; 4] {
        to_bytes(colour)
    }

    /// The byte at `(x, y)`, or `None` outside the framebuffer.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let at = ((y as usize) * (self.width as usize) + x as usize) * 4;
        Some([
            self.rgba[at],
            self.rgba[at + 1],
            self.rgba[at + 2],
            self.rgba[at + 3],
        ])
    }

    /// The number of pixels that are **not** the background colour.
    ///
    /// The software path's own "something was drawn" measure, and the one the
    /// proof script reads: a framebuffer that is one flat colour has nothing in
    /// it, whatever the code that produced it says.
    pub fn lit_pixels(&self, background: [u8; 4]) -> usize {
        self.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| *p != &background)
            .count()
    }
}

/// A linear colour as the four bytes the framebuffer holds.
fn to_bytes(colour: [f32; 4]) -> [u8; 4] {
    [
        (colour[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (colour[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (colour[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        (colour[3].clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

/// The sRGB byte of a **linear** byte.
///
/// ## One home for the conversion
///
/// [`emuterra_session::colour::linear_byte_to_srgb_table`] holds the table and
/// [`emuterra_session::colour::linear_to_srgb`] holds the function it is
/// built from; this is the lookup. The tree's other copy of the transfer
/// function is the contrast ratio's own WCAG formula
/// (`emuterra_session::themes::channel_luminance`), which is the standard's
/// text and is about something else.
///
/// ## Why the framebuffer's bytes need it
///
/// The framebuffer is linear and the surface is an **sRGB** one. The GPU's
/// surface encodes in hardware, and the CPU path's surface does not — so
/// without this the whole window is presented, and photographed, darker than
/// the theme says.
#[inline]
pub fn encode_byte(byte: u8) -> u8 {
    emuterra_session::colour::linear_byte_to_srgb_table()[byte as usize]
}

/// One pixel, encoded and packed as the `0x00RRGGBB` word a surface's buffer
/// holds.
///
/// ## Why it is a function and not a loop in the caller
///
/// This is the boundary the person actually sees — the **live** window — and a
/// function can be pinned **without a display**: the test in
/// `crates/emuterra-termgpu/tests/software.rs` holds the word against the
/// transfer function's own answer, and the frame comparison in the same file
/// holds the encoded frame against the GPU path's sRGB surface. A loop in the
/// caller could only be proved on a machine with a window.
///
/// ## The table is **hoisted**
///
/// The three channels are looked up in one table, fetched once: a
/// [`LazyLock`](std::sync::LazyLock) dereference per channel per pixel is
/// three million of them on a 1200×800 frame, and the fallback is the path
/// that can least afford them.
///
/// ## The alpha byte
///
/// It is dropped: the format has no room for it, and the window is opaque.
#[inline]
pub fn encode_word(pixel: [u8; 4]) -> u32 {
    let table = emuterra_session::colour::linear_byte_to_srgb_table();
    (u32::from(table[pixel[0] as usize]) << 16)
        | (u32::from(table[pixel[1] as usize]) << 8)
        | u32::from(table[pixel[2] as usize])
}

/// One glyph's ink: its coverage and its size.
struct Ink {
    coverage: Vec<u8>,
    width: u32,
    height: u32,
    /// The left side bearing, in pixels from the pen position.
    xmin: i32,
    /// The bottom of the ink relative to the baseline.
    ymin: i32,
    /// How far the pen moves after this glyph, in pixels.
    ///
    /// The face's own advance and not a measurement of the ink: a label's
    /// width is the sum of its advances, and a glyph whose ink is narrower
    /// than its advance still takes the whole advance.
    advance: f32,
}

/// The CPU path's icon store: an [`ImageId`] and the pixels behind it.
///
/// ## Why a store and not a list beside the quads
///
/// The GPU path's `Chrome::icons` are handles into the renderer's icon store,
/// because a texture cannot travel in a frame description. The CPU path draws
/// the **same** [`Chrome`], so it needs an answer to the same handles or the
/// painter would have to build a second description of the frame for it. This
/// is that answer: the same [`ImageId`] type over the same slot arithmetic, so
/// a handle means the same thing on both paths.
///
/// ## The bytes are converted **once**, at the door
///
/// The GPU's sRGB texture format converts as it samples; the CPU path has no
/// sampler, and converting per texel per frame would be a `powf` for every
/// filter tap on the one path that can least afford it. So [`IconStore::put`]
/// linearises the icon with
/// [`emuterra_session::colour::srgb_to_linear`] — the tree's one transfer
/// function — and the store holds **linear** bytes from then on. Filtering has
/// to happen in linear space to match the GPU's linear sampler, and this is what
/// lets it.
#[derive(Default)]
struct IconStore {
    slots: Vec<Option<Icon>>,
}

/// One icon on the CPU: **linear** RGBA8, straight alpha, rows top to bottom.
struct Icon {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl IconStore {
    /// Store one icon, and answer the handle that draws it.
    ///
    /// ## No free list, because nothing is released one at a time
    ///
    /// The GPU's `ImageStore` recycles a released slot; this store has no
    /// `release` because the only thing that ever removes an icon is
    /// [`IconStore::clear`] — the theme change and the scale change, which empty
    /// the whole store and drop the window's cache with it. A free list here
    /// would be a list nothing ever pushes to. The handle is
    /// [`ImageId::from_slot`]'s, so it is non-zero and a handle to an empty slot
    /// draws nothing — the same property the GPU path relies on.
    fn put(&mut self, img: &DecodedImage) -> ImageId {
        let expected = (img.width as usize) * (img.height as usize) * 4;
        let icon = if img.width == 0 || img.height == 0 || img.rgba.len() < expected {
            // `DecodedImage`'s fields are public, so a caller can hand over a
            // size that its bytes do not fill. Storing that as an empty icon
            // draws nothing; sampling it would index past the buffer **in the
            // middle of a frame**, which is the one place this path must not
            // panic.
            Icon {
                width: 0,
                height: 0,
                rgba: Vec::new(),
            }
        } else {
            let mut rgba = Vec::with_capacity(expected);
            for px in img.rgba[..expected].as_chunks::<4>().0 {
                for channel in &px[..3] {
                    // `round`, not a cast: the linear byte the framebuffer holds
                    // is the nearest one, and truncation would take half a step
                    // off every channel of every icon.
                    let linear =
                        emuterra_session::colour::srgb_to_linear(f32::from(*channel) / 255.0);
                    rgba.push((linear.clamp(0.0, 1.0) * 255.0).round() as u8);
                }
                // Alpha is not a colour and has no transfer function: it is kept.
                rgba.push(px[3]);
            }
            Icon {
                width: img.width,
                height: img.height,
                rgba,
            }
        };
        self.slots.push(Some(icon));
        ImageId::from_slot((self.slots.len() - 1) as u32)
            .expect("a slot index plus one is never zero")
    }

    /// Drop every icon. The slots go with them, so a cleared store is an empty
    /// one and not a store with holes.
    fn clear(&mut self) {
        self.slots.clear();
    }

    /// The number of live icons — the CPU path's `StoreStats::live`.
    fn live(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }

    /// The pixels behind one handle, or `None` for a handle nobody filled.
    ///
    /// A stale handle is **skipped**, never drawn as a block: the GPU path
    /// filters its quads through `ImageStore::bind_group(..)` for the same
    /// reason, and an icon that was released must leave the plate under it and
    /// not a rectangle where it used to be.
    fn get(&self, id: ImageId) -> Option<&Icon> {
        self.slots.get(id.slot()).and_then(|s| s.as_ref())
    }
}

impl Icon {
    /// The linear RGBA at `(u, v)` in the icon's own `0..=1` square, **bilinearly
    /// filtered** with clamp-to-edge.
    ///
    /// ## Why bilinear, and why in linear space
    ///
    /// The GPU path's image sampler is a `Linear` filter, and an icon is
    /// rasterised at `round(edge)` px but drawn at `edge`, which is a fraction
    /// (`32 × 1.275 = 40.8`): the scale is almost never exactly 1, so the
    /// filter is not decoration. A nearest sample would put every icon's edge
    /// on a texel boundary and make the two paths' pictures differ by the whole
    /// distance between adjacent texels at the anti-aliased rim — which is where
    /// an icon's shape lives. The filter runs on the store's **linear** bytes
    /// because that is what the GPU's sampler does: an sRGB texture is decoded
    /// to linear before the filter, and filtering in sRGB space darkens every
    /// edge.
    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let (w, h) = (self.width as f32, self.height as f32);
        // A texel's centre is at `(i + 0.5) / n`, so the continuous coordinate
        // of a sample is `u × n − 0.5` and the integer part is the texel to the
        // left (or above) it.
        let tx = u * w - 0.5;
        let ty = v * h - 0.5;
        let (x0, y0) = (tx.floor(), ty.floor());
        let (fx, fy) = (tx - x0, ty - y0);
        let at = |x: i64, y: i64| -> [f32; 4] {
            // Clamp-to-edge, the sampler's own address mode: an icon's border
            // texel is its border, not a transparent margin.
            let x = x.clamp(0, self.width as i64 - 1) as usize;
            let y = y.clamp(0, self.height as i64 - 1) as usize;
            let i = ((y * self.width as usize) + x) * 4;
            [
                f32::from(self.rgba[i]) / 255.0,
                f32::from(self.rgba[i + 1]) / 255.0,
                f32::from(self.rgba[i + 2]) / 255.0,
                f32::from(self.rgba[i + 3]) / 255.0,
            ]
        };
        let (x0, y0) = (x0 as i64, y0 as i64);
        let (p00, p10, p01, p11) = (
            at(x0, y0),
            at(x0 + 1, y0),
            at(x0, y0 + 1),
            at(x0 + 1, y0 + 1),
        );
        let mut out = [0.0f32; 4];
        for (channel, slot) in out.iter_mut().enumerate() {
            let top = p00[channel] * (1.0 - fx) + p10[channel] * fx;
            let bottom = p01[channel] * (1.0 - fx) + p11[channel] * fx;
            *slot = top * (1.0 - fy) + bottom * fy;
        }
        out
    }
}

/// Where the grid is and how big the window is.
///
/// The same two numbers the GPU path's [`crate::pipeline::Chrome`] carries, and
/// for the same reason: the grid is **part** of the window, and a renderer that
/// does not know where the window ends cannot draw the parts that are not the
/// grid.
#[derive(Clone, Copy, Debug)]
pub struct SoftwareFrame<'a> {
    /// The window's size, in physical pixels.
    pub size: (u32, u32),
    /// Where the grid's cell (0, 0) is, in physical pixels.
    pub origin: (f32, f32),
    /// What the whole window is cleared to — the **configured** palette's
    /// background, the same number the GPU path's `Chrome::background` carries.
    ///
    /// It is not the session's palette's background: a program may change the
    /// cells' background with `OSC 11` and the well behind them keeps the
    /// colour the person chose.
    pub background: [f32; 4],
    /// The caret's rectangles, in pixels relative to the cell it is in.
    pub cursor_rects: &'a [(f32, f32, f32, f32)],
}

/// The renderer's four faces, the real-bold fact and the terminal faces' bytes,
/// behind one [`Arc`]: cloning it copies nothing. A dialog window's renderer and
/// the environment it was opened with hold the same copy.
#[derive(Clone)]
pub struct SharedFaces {
    inner: Arc<SharedFacesInner>,
}

#[derive(Clone)]
struct SharedFacesInner {
    /// Indexed by [`FaceId`].
    fonts: Vec<fontdue::Font>,
    bold_face: bool,
    terminal_bytes: Vec<u8>,
    terminal_bold_bytes: Option<Vec<u8>>,
    fallback: crate::fallback::Fallback,
}

impl SharedFacesInner {
    /// The font of a slot. A panels-only set holds two fonts (UI, UI strong).
    fn font(&self, id: FaceId) -> &fontdue::Font {
        if self.fonts.len() == 2 {
            return match id {
                FaceId::UI_STRONG => &self.fonts[1],
                _ => &self.fonts[0],
            };
        }
        self.fonts.get(id.0 as usize).unwrap_or(&self.fonts[0])
    }
}

impl From<Faces> for SharedFaces {
    fn from(faces: Faces) -> Self {
        let fallback = faces.fallback.clone();
        let (fonts, bold_face, terminal_bytes, terminal_bold_bytes) = faces.into_parts();
        SharedFaces {
            inner: Arc::new(SharedFacesInner {
                fonts,
                bold_face,
                terminal_bytes,
                terminal_bold_bytes,
                fallback,
            }),
        }
    }
}

impl SharedFaces {
    /// The chrome's regular face.
    pub fn ui(&self) -> &fontdue::Font {
        self.inner.font(FaceId::UI)
    }

    /// The chrome's strong face.
    pub fn ui_strong(&self) -> &fontdue::Font {
        self.inner.font(FaceId::UI_STRONG)
    }

    /// Only the chrome's two faces, for a window that draws a panel and no
    /// terminal grid (a dialog window). The terminal slots answer with the
    /// regular UI face, so nothing is copied for them.
    pub fn for_panels(faces: &Faces) -> Self {
        SharedFaces {
            inner: Arc::new(SharedFacesInner {
                fonts: vec![faces.ui.clone(), faces.ui_strong.clone()],
                bold_face: false,
                terminal_bytes: Vec::new(),
                terminal_bold_bytes: None,
                fallback: crate::fallback::Fallback::none(),
            }),
        }
    }

    /// True when both handles point at the same copy.
    pub fn ptr_eq(&self, other: &SharedFaces) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }

    /// How many handles share this copy.
    pub fn handles(&self) -> usize {
        Arc::strong_count(&self.inner)
    }

    /// A weak handle, for a cache that must not keep the copy alive.
    pub fn downgrade(&self) -> WeakSharedFaces {
        WeakSharedFaces(Arc::downgrade(&self.inner))
    }

    /// A key that changes when any of the four faces does.
    pub fn key(faces: &Faces) -> [usize; 4] {
        [
            faces.terminal.file_hash(),
            faces.terminal_bold.as_ref().map_or(0, |f| f.file_hash()),
            faces.ui.file_hash(),
            faces.ui_strong.file_hash(),
        ]
    }
}

/// A [`SharedFaces`] that does not keep the copy alive.
#[derive(Clone)]
pub struct WeakSharedFaces(std::sync::Weak<SharedFacesInner>);

impl WeakSharedFaces {
    /// The copy, while any dialog still holds it.
    pub fn upgrade(&self) -> Option<SharedFaces> {
        self.0.upgrade().map(|inner| SharedFaces { inner })
    }
}

/// The CPU renderer.
///
/// ## What it holds
///
/// The metrics (the cell size, the palette's defaults, the curve) and the
/// faces. Both are the **same** values the GPU renderer is given, which is
/// what makes the two comparable: a software renderer that measured its own
/// cell would be a second answer to "how big is a cell".
pub struct SoftwareRenderer {
    metrics: RenderMetrics,
    /// The faces, the real-bold fact and the terminal faces' bytes, **shared**:
    /// a dialog window's renderer and its owner's environment hold one copy.
    faces: SharedFaces,
    /// The ligature shapers, present only when `terminal.font_ligatures` is on —
    /// the same switch the GPU path reads. `None` draws every cell per character.
    ligatures: Option<crate::shaper::Ligatures>,
    /// The chrome's icons — this path's answer to the GPU's icon `ImageStore`.
    /// See [`IconStore`] for why it holds pixels and not textures.
    icons: IconStore,
}

impl SoftwareRenderer {
    /// The renderer, with the metrics and the faces the GPU path uses.
    pub fn new(metrics: RenderMetrics, faces: Faces) -> Self {
        Self::with_shared_faces(metrics, SharedFaces::from(faces))
    }

    /// The renderer over faces it **shares** with others (a dialog window's
    /// renderer and its owner's environment): no face is copied.
    pub fn with_shared_faces(metrics: RenderMetrics, faces: SharedFaces) -> Self {
        Self {
            metrics,
            faces,
            ligatures: None,
            icons: IconStore::default(),
        }
    }

    /// The faces this renderer draws with (a cheap handle to the shared copy).
    pub fn shared_faces(&self) -> &SharedFaces {
        &self.faces
    }

    /// Turn ligature shaping on or off (`terminal.font_ligatures`), the same
    /// switch the GPU path reads. `None` is the shipped default: per character.
    pub fn set_ligatures(&mut self, ligatures: Option<crate::shaper::Ligatures>) {
        self.ligatures = ligatures;
    }

    /// Turn ligature shaping on or off from the `terminal.font_ligatures` value.
    /// On, the shapers are built from the terminal faces' bytes (the `GSUB`
    /// tables are parsed only then); off, they are dropped.
    pub fn set_ligatures_enabled(&mut self, enabled: bool) {
        if !enabled {
            self.ligatures = None;
            return;
        }
        let (regular_bytes, bold_bytes) = (
            &self.faces.inner.terminal_bytes,
            &self.faces.inner.terminal_bold_bytes,
        );
        let Some(regular) = crate::shaper::LigShaper::new(regular_bytes.clone()) else {
            self.ligatures = None;
            return;
        };
        let bold = bold_bytes
            .as_ref()
            .and_then(|b| crate::shaper::LigShaper::new(b.clone()));
        self.ligatures = Some(crate::shaper::Ligatures { regular, bold });
    }

    /// Replaces **all** the faces (a new `terminal.font_family`) and keeps the
    /// ligature switch where it was — the GPU path's `set_faces`.
    pub fn set_faces(&mut self, faces: Faces) {
        self.faces = SharedFaces::from(faces);
        if self.ligatures.is_some() {
            self.set_ligatures_enabled(true);
        }
    }

    /// Replaces the chrome's two faces (regular, strong). This path keeps no
    /// glyph cache, so the next frame draws with them.
    pub fn set_ui_faces(&mut self, ui: fontdue::Font, ui_strong: fontdue::Font) {
        // Copy on write: a renderer whose faces are shared with others gets its
        // own copy only here, the one place that changes them.
        let inner = Arc::make_mut(&mut self.faces.inner);
        match inner.fonts.len() {
            n if n >= 4 => {
                inner.fonts[2] = ui;
                inner.fonts[3] = ui_strong;
            }
            2 => {
                inner.fonts[0] = ui;
                inner.fonts[1] = ui_strong;
            }
            _ => {}
        }
    }

    /// Stores one icon, and answers the handle the painter puts in `Chrome::icons`.
    ///
    /// The mirror of [`crate::pipeline::Renderer::put_icon`], and infallible for
    /// the reason the GPU's is fallible: the icon store is bounded by a manifest
    /// inside the binary, and there is no device that can refuse a texture. An
    /// empty or malformed image still gets a handle, and draws nothing: a
    /// caller that stored nothing asked for nothing.
    pub fn put_icon(&mut self, img: &DecodedImage) -> ImageId {
        self.icons.put(img)
    }

    /// Empties the icon store — a theme change or a scale-factor change, the two
    /// moments the window's `(use, px)` cache cannot notice for the GPU store
    /// either (see `Renderer::clear_icons`).
    pub fn clear_icons(&mut self) {
        self.icons.clear();
    }

    /// How many icons the store holds, for a proof that a cleared store is empty.
    pub fn icon_count(&self) -> usize {
        self.icons.live()
    }

    /// The metrics it draws with.
    pub fn metrics(&self) -> RenderMetrics {
        self.metrics
    }

    /// Changes the metrics — a zoom, or a font size.
    ///
    /// ## Whether anything changed
    ///
    /// The **cell size** is the answer, and not "are the metrics different": a
    /// zoom that changes the cell size re-lays the grid and re-rasterises the
    /// glyphs, and a change that leaves the cell alone changes neither.
    pub fn set_metrics(&mut self, metrics: RenderMetrics) -> bool {
        let changed = self.metrics.cell_width != metrics.cell_width
            || self.metrics.cell_height != metrics.cell_height;
        self.metrics = metrics;
        changed
    }

    /// Draws the grid into a framebuffer.
    ///
    /// The window is cleared to the palette's background and the grid is drawn
    /// into it, in the same order the GPU path draws it: the cell's own
    /// background first, then its glyph, then the rules, and the caret last.
    ///
    /// ## The chrome is **not** drawn here
    ///
    /// [`SoftwareRenderer::render_window`] draws the window around the grid as
    /// well. This method is the grid alone, and it is what the proof that
    /// compares the two paths cell by cell uses.
    pub fn render(&self, snap: &Snapshot, frame: &SoftwareFrame<'_>) -> Framebuffer {
        let mut fb = Framebuffer::filled(frame.size.0, frame.size.1, frame.background);
        self.draw_grid_backgrounds(&mut fb, snap, frame.origin, None);
        self.draw_grid_glyphs(&mut fb, snap, frame.origin, None);
        self.draw_caret(&mut fb, snap, frame.origin, frame.cursor_rects);
        fb
    }

    /// Draws the **whole window**: the grid and the chrome around it.
    ///
    /// ## The order is the GPU path's order
    ///
    /// The GPU path draws four batches — the backgrounds, the icons, the text
    /// and the caret — and the chrome's rectangles go into the **background**
    /// batch, the chrome's icons into the **icon** batch and the chrome's
    /// labels into the **text** batch. So the CPU path draws, in this order:
    ///
    /// 1. the grid's own cell backgrounds,
    /// 2. the chrome's rectangles,
    /// 3. the chrome's **icons**,
    /// 4. the grid's glyphs and rules,
    /// 5. the chrome's labels,
    /// 6. the caret,
    /// 7. the chrome's **overlay layers**, each one completely.
    ///
    /// The order matters in two places. The terminal's **well** is a chrome
    /// rectangle over the grid's cells, and drawn in the GPU order it is under
    /// the text; drawn the other way round it would cover it. And a toolbar
    /// button's **hover plate** is a rectangle under its icon: an icon drawn
    /// before the plate would be painted over by the very plate that is supposed
    /// to be under it.
    ///
    /// ## The **layers** are the last step, and they are the point
    ///
    /// A layer is a floating thing — a drop-down, a context menu, a panel, a
    /// tooltip — and it is drawn **over** the window it floats above and over it
    /// **completely**: its rectangles, then its labels, before the next layer
    /// starts. The GPU path draws the same order, and the two paths cannot
    /// disagree about what is on top.
    ///
    /// `chrome` is the **one description of the chrome** — the same
    /// [`Chrome`] the GPU path is handed — so the two paths cannot disagree
    /// about what the window looks like.
    pub fn render_window(
        &self,
        snap: &Snapshot,
        frame: &SoftwareFrame<'_>,
        chrome: &Chrome,
    ) -> Framebuffer {
        let mut fb = Framebuffer::filled(frame.size.0, frame.size.1, chrome.background);
        self.draw_window(&mut fb, snap, frame, chrome, &[]);
        fb
    }

    /// Draws the window into an **existing** framebuffer, with a **clip**.
    ///
    /// ## Why the framebuffer is handed in
    ///
    /// Because a **partial** frame — the frame the caret's blink asks for —
    /// must leave everything outside its clip as it was, and a framebuffer
    /// that is built from scratch cannot: its background is the whole
    /// surface's. So the window keeps the last frame's framebuffer and the
    /// partial frame draws into it.
    pub fn draw_window(
        &self,
        fb: &mut Framebuffer,
        snap: &Snapshot,
        frame: &SoftwareFrame<'_>,
        chrome: &Chrome,
        clip: &[ClipRect],
    ) {
        fb.clip = clip.to_vec();
        fb.clear_clip(chrome.background);
        let layers = chrome.layers();
        let base = chrome.base_layer();
        let base_rects: &[Rect] = &chrome.rects[base.rects.clone()];
        let base_labels: &[Label] = &chrome.labels[base.labels.clone()];
        self.draw_chrome_rects(fb, base_rects);
        self.draw_grid_backgrounds(fb, snap, frame.origin, None);
        self.draw_chrome_icons(fb, &chrome.icons[base.icons.clone()]);
        self.draw_grid_glyphs(fb, snap, frame.origin, None);
        self.draw_chrome_labels(fb, chrome, base_labels);
        self.draw_caret(fb, snap, frame.origin, frame.cursor_rects);
        self.draw_overlay_layers(fb, chrome, &layers);
        fb.clip.clear();
    }

    /// Draws the whole window **with the syntax highlighting**.
    ///
    /// The spans are the highlighter's own — the same ones the GPU path is
    /// handed — and they are applied as an **override**: the cell in the grid
    /// is not written to, so the copy buffer and the search still read what
    /// the program printed.
    pub fn render_window_with_syntax(
        &self,
        snap: &Snapshot,
        frame: &SoftwareFrame<'_>,
        chrome: &Chrome,
        syntax: &[Vec<Span>],
    ) -> Framebuffer {
        let mut fb = Framebuffer::filled(frame.size.0, frame.size.1, chrome.background);
        self.draw_window_with_syntax(&mut fb, snap, frame, chrome, syntax, &[]);
        fb
    }

    /// [`Self::draw_window`] with the syntax spans, and a **clip**.
    pub fn draw_window_with_syntax(
        &self,
        fb: &mut Framebuffer,
        snap: &Snapshot,
        frame: &SoftwareFrame<'_>,
        chrome: &Chrome,
        syntax: &[Vec<Span>],
        clip: &[ClipRect],
    ) {
        fb.clip = clip.to_vec();
        fb.clear_clip(chrome.background);
        let layers = chrome.layers();
        let base = chrome.base_layer();
        let base_rects: &[Rect] = &chrome.rects[base.rects.clone()];
        let base_labels: &[Label] = &chrome.labels[base.labels.clone()];
        self.draw_chrome_rects(fb, base_rects);
        self.draw_grid_backgrounds(fb, snap, frame.origin, Some(syntax));
        self.draw_chrome_icons(fb, &chrome.icons[base.icons.clone()]);
        self.draw_grid_glyphs(fb, snap, frame.origin, Some(syntax));
        self.draw_chrome_labels(fb, chrome, base_labels);
        self.draw_caret(fb, snap, frame.origin, frame.cursor_rects);
        self.draw_overlay_layers(fb, chrome, &layers);
        fb.clip.clear();
    }

    /// Draws the whole window with **two grids** in it — a split's two panes.
    ///
    /// The same order as [`Self::render_window`] — the two grids' backgrounds,
    /// then the chrome's rectangles, then the two grids' glyphs, then the
    /// chrome's labels, then the caret — because the GPU path draws two grids
    /// in one frame too and the two must not disagree about what is on top.
    ///
    /// The **caret** belongs to the first grid: it is the active pane's, and
    /// the active pane is the one the window hands over first.
    ///
    /// The **syntax spans** are each grid's own: they travel **beside** the
    /// snapshot they belong to, in a [`GridDraw`], exactly as they do on the
    /// GPU path — so the two grids' spans cannot be transposed.
    pub fn render_window_two_grids(
        &self,
        first: GridDraw<'_>,
        second: GridDraw<'_>,
        frame: &SoftwareFrame<'_>,
        chrome: &Chrome,
    ) -> Framebuffer {
        self.render_window_grids(&[first, second], frame, chrome)
    }

    /// Draws the whole window with **any number of grids** in it — the quad and
    /// every later split shape.
    ///
    /// The same order as [`Self::render_window`] and
    /// [`Self::render_window_two_grids`], extended by one loop: every grid's
    /// backgrounds, then the chrome's rectangles, then every grid's glyphs, then
    /// the chrome's labels, then the caret. One list rather than another
    /// two-grid door because the panes are a tree, and a window with four of
    /// them used to fall back to the one-grid renderer and show one pane.
    ///
    /// The **caret** belongs to the first grid, as the two-grid path's does: the
    /// window hands the active pane over first, and a caret is the active
    /// session's.
    pub fn render_window_grids(
        &self,
        grids: &[GridDraw<'_>],
        frame: &SoftwareFrame<'_>,
        chrome: &Chrome,
    ) -> Framebuffer {
        let mut fb = Framebuffer::filled(frame.size.0, frame.size.1, chrome.background);
        self.draw_window_grids(&mut fb, grids, frame, chrome, &[]);
        fb
    }

    /// [`Self::draw_window`] with **any number of grids** in it, and a **clip**.
    pub fn draw_window_grids(
        &self,
        fb: &mut Framebuffer,
        grids: &[GridDraw<'_>],
        frame: &SoftwareFrame<'_>,
        chrome: &Chrome,
        clip: &[ClipRect],
    ) {
        fb.clip = clip.to_vec();
        fb.clear_clip(chrome.background);
        let layers = chrome.layers();
        let base = chrome.base_layer();
        let base_rects: &[Rect] = &chrome.rects[base.rects.clone()];
        let base_labels: &[Label] = &chrome.labels[base.labels.clone()];
        self.draw_chrome_rects(fb, base_rects);
        for grid in grids {
            self.draw_grid_backgrounds(fb, grid.snapshot, grid.at, Some(grid.syntax));
        }
        self.draw_chrome_icons(fb, &chrome.icons[base.icons.clone()]);
        for grid in grids {
            self.draw_grid_glyphs(fb, grid.snapshot, grid.at, Some(grid.syntax));
        }
        self.draw_chrome_labels(fb, chrome, base_labels);
        if let Some(first) = grids.first() {
            self.draw_caret(fb, first.snapshot, first.at, frame.cursor_rects);
        }
        self.draw_overlay_layers(fb, chrome, &layers);
        fb.clip.clear();
    }

    /// The grid's **cell backgrounds**.
    ///
    /// The first of the GPU path's four batches. A cell whose background is
    /// the palette's own is not drawn at all — the window was already cleared
    /// to that colour, and filling it again is a rectangle nobody asked for.
    fn draw_grid_backgrounds(
        &self,
        fb: &mut Framebuffer,
        snap: &Snapshot,
        origin: (f32, f32),
        syntax: Option<&[Vec<Span>]>,
    ) {
        let metrics = self.metrics;
        let cw = metrics.cell_width;
        let chh = metrics.cell_height;
        if cw <= 0.0 || chh <= 0.0 {
            return;
        }
        let (bg_default, _fg_default) = self.defaults(snap);
        let palette = &snap.palette;
        for (row, line) in snap.lines.iter().enumerate() {
            for (col, cell) in line.cells.iter().enumerate() {
                let (ox, oy) = cell_origin(
                    u16::try_from(col).unwrap_or(u16::MAX),
                    u16::try_from(row).unwrap_or(u16::MAX),
                    &metrics,
                    origin,
                );
                // The **clip**: a cell outside it contributes nothing, and
                // walking it is the cost a partial frame is here to avoid.
                if fb.is_clipped_away(
                    ox.floor() as i64,
                    oy.floor() as i64,
                    (ox + cw).ceil() as i64,
                    (oy + chh).ceil() as i64,
                ) {
                    continue;
                }
                let attrs = cell.attrs;
                let mut bg = theme::resolve(cell.bg, bg_default, palette);
                let mut fg = theme::resolve(
                    theme::bold_bright(
                        theme::syntax_colour(cell.fg, None),
                        attrs.bold() && metrics.bold_is_bright,
                    ),
                    _fg_default,
                    palette,
                );
                if attrs.inverse() {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if bg != bg_default {
                    let wide = if cell.width == emuterra_termcore::CellWidth::Wide {
                        2.0
                    } else {
                        1.0
                    };
                    self.fill(fb, ox, oy, cw * wide, chh, bg);
                }
            }
        }
        let _ = syntax;
    }

    /// The grid's **glyphs and rules**.
    ///
    /// The third of the GPU path's four batches — the text, after the
    /// chrome's rectangles and before the chrome's labels.
    fn draw_grid_glyphs(
        &self,
        fb: &mut Framebuffer,
        snap: &Snapshot,
        origin: (f32, f32),
        syntax: Option<&[Vec<Span>]>,
    ) {
        let metrics = self.metrics;
        let cw = metrics.cell_width;
        let chh = metrics.cell_height;
        let glyph_px = metrics.glyph_px();
        if cw <= 0.0 || chh <= 0.0 {
            return;
        }
        let (bg_default, fg_default) = self.defaults(snap);
        let palette = &snap.palette;
        let ascent_regular = self
            .face(FaceId::TERMINAL)
            .horizontal_line_metrics(glyph_px)
            .map(|m| m.ascent);
        let ascent_bold = if self.faces.inner.bold_face {
            self.face(FaceId::TERMINAL_BOLD)
                .horizontal_line_metrics(glyph_px)
                .map(|m| m.ascent)
        } else {
            ascent_regular
        };

        for (row, line) in snap.lines.iter().enumerate() {
            let row_spans: &[Span] = match syntax {
                Some(all) => all.get(row).map(Vec::as_slice).unwrap_or(&[]),
                None => &[],
            };
            let mut span_at = 0usize;
            // The ligature plan for this row — `None` when shaping is off.
            let row_ligatures =
                self.ligature_plan(snap, line, row, row_spans, bg_default, fg_default, &metrics);
            for (col, cell) in line.cells.iter().enumerate() {
                let (ox, oy) = cell_origin(
                    u16::try_from(col).unwrap_or(u16::MAX),
                    u16::try_from(row).unwrap_or(u16::MAX),
                    &metrics,
                    origin,
                );
                // The **clip**: a cell outside it contributes nothing, and
                // walking it is the cost a partial frame is here to avoid.
                // The glyph's **ink** is not bound to its cell: descenders
                // overhang the row below and a slanted or wide glyph the next
                // column, and the clip's background clear wipes that overhang
                // whether or not its owner is redrawn. So the cell is tested a
                // cell's size wider on every side (per pixel, `is_clipped_out`
                // still keeps the writes inside the clip).
                if fb.is_clipped_away(
                    (ox - cw).floor() as i64,
                    (oy - chh).floor() as i64,
                    (ox + 2.0 * cw).ceil() as i64,
                    (oy + 2.0 * chh).ceil() as i64,
                ) {
                    continue;
                }
                let attrs = cell.attrs;
                let mut bg = theme::resolve(cell.bg, bg_default, palette);
                let mut fg = theme::resolve(
                    theme::bold_bright(
                        theme::syntax_colour(cell.fg, None),
                        attrs.bold() && metrics.bold_is_bright,
                    ),
                    fg_default,
                    palette,
                );
                if attrs.inverse() {
                    std::mem::swap(&mut fg, &mut bg);
                }
                // The **syntax override**: the span's slot colours the cell,
                // and the cell in the grid is not written to. The cursor
                // walks the row's spans forward, the same way the GPU path's
                // does, so the two agree on which span a column is in.
                let mut slot = None;
                while span_at < row_spans.len() && row_spans[span_at].end <= col {
                    span_at += 1;
                }
                if let Some(span) = row_spans.get(span_at) {
                    if col >= span.start && col < span.end {
                        slot = Some(span.slot);
                        fg = theme::resolve(
                            theme::syntax_colour(cell.fg, Some(span.slot)),
                            fg_default,
                            palette,
                        );
                        if attrs.inverse() {
                            std::mem::swap(&mut fg, &mut bg);
                        }
                    }
                }
                let attrs = match slot {
                    Some(s) => theme::syntax_attribute(attrs, Some(s)),
                    None => attrs,
                };
                fg = theme::dim_foreground(
                    fg,
                    bg,
                    attrs.dim() && (!attrs.bold() || metrics.dim_bold),
                );
                // The coverage curve's **direction** for this run: light text
                // on a dark ground is thinned, dark text on a light ground is
                // thickened. The renderer knows both colours of the run it is
                // about to draw.
                let lighter = theme::is_lighter(fg, bg);
                if cell.width == emuterra_termcore::CellWidth::Continuation || attrs.invisible() {
                    continue;
                }
                let face = if attrs.bold() && self.faces.inner.bold_face {
                    FaceId::TERMINAL_BOLD
                } else {
                    FaceId::TERMINAL
                };
                let ascent = if face == FaceId::TERMINAL_BOLD {
                    ascent_bold
                } else {
                    ascent_regular
                };
                // The ligature path draws the shaped glyphs anchored at this
                // cell; otherwise the cell is drawn per character, as before.
                let shaped = row_ligatures
                    .as_ref()
                    .filter(|plan| plan[col].shaped)
                    .map(|plan| &plan[col].glyphs);
                if let Some(glyphs) = shaped {
                    for sg in glyphs {
                        let ink = self.rasterise_indexed(face, sg.gid, glyph_px, lighter);
                        self.blend_text_glyph(fb, ox, oy, &ink, fg, cw, chh, ascent);
                    }
                } else {
                    for c in cell.text.chars() {
                        let ink = self.rasterise(
                            face,
                            c,
                            glyph_px,
                            lighter,
                            cell.width == emuterra_termcore::CellWidth::Wide,
                        );
                        self.blend_text_glyph(fb, ox, oy, &ink, fg, cw, chh, ascent);
                    }
                }
                // The rules: underline, strike and overline, in the foreground.
                let thickness = metrics.decor_thickness;
                let rule = |fy: f32, lines: usize, fb: &mut Framebuffer| {
                    for n in 0..lines {
                        let top = fy + n as f32 * (metrics.decor_thickness + 1.0);
                        self.fill(fb, ox, oy + top, cw, thickness, fg);
                    }
                };
                let under_top = chh - (metrics.underline_offset + metrics.decor_thickness);
                match attrs.underline() {
                    emuterra_termcore::Underline::None => {}
                    emuterra_termcore::Underline::Single | emuterra_termcore::Underline::Curly => {
                        rule(under_top, 1, fb);
                    }
                    emuterra_termcore::Underline::Double => rule(under_top, 2, fb),
                }
                if attrs.strike() {
                    rule(chh * 0.5 - thickness * 0.5, 1, fb);
                }
                if attrs.overline() {
                    rule(chh * 0.25, 1, fb);
                }
            }
        }
    }

    /// The **caret**, last, in the palette's colour — the same order and the same
    /// colour the GPU path uses.
    fn draw_caret(
        &self,
        fb: &mut Framebuffer,
        snap: &Snapshot,
        origin: (f32, f32),
        cursor_rects: &[(f32, f32, f32, f32)],
    ) {
        let metrics = self.metrics;
        if snap.cursor.visible && (snap.cursor.row as usize) < snap.lines.len() {
            let at = cell_origin(snap.cursor.col, snap.cursor.row, &metrics, origin);
            let colour = crate::palette::linear(snap.palette.cursor());
            for (rx, ry, rw, rh) in cursor_rects {
                self.fill(fb, at.0 + rx, at.1 + ry, *rw, *rh, colour);
            }
        }
    }

    /// The palette's two default colours — the **background** first — with
    /// **`DECSCNM`** (mode 5) applied.
    ///
    /// The swap is of the **defaults** and not of the cells: a cell that named
    /// its own colour keeps it, which is what the mode means. It is the GPU
    /// path's rule (`build_grid`), and the two paths must not disagree about
    /// which way round a terminal is.
    fn defaults(&self, snap: &Snapshot) -> ([f32; 4], [f32; 4]) {
        let palette = &snap.palette;
        let fg = crate::palette::linear(palette.fg());
        let bg = crate::palette::linear(palette.bg());
        if snap.reverse_video {
            (fg, bg)
        } else {
            (bg, fg)
        }
    }

    /// The chrome's **rectangles** — the bands, the plates and the wells.
    ///
    /// The second of the GPU path's four batches, and the one the chrome's
    /// **rounded corners** and **borders** live in. The arithmetic is the
    /// shader's, transcribed: the same signed distance, the same one-pixel
    /// ramp, and the same border-inside-the-rect rule.
    fn draw_chrome_rects(&self, fb: &mut Framebuffer, rects: &[Rect]) {
        for r in rects {
            if r.w <= 0.0 || r.h <= 0.0 {
                continue;
            }
            self.fill_rect(fb, r);
        }
    }

    /// The chrome's **overlay layers**, each one drawn completely.
    ///
    /// ## Why this is a separate pass
    ///
    /// A layer is a floating thing, and it has to be drawn **over** the window
    /// it floats above: its rectangles first (the panel's plate, the scrim), then
    /// its labels (the panel's words). The base layer's labels were drawn long
    /// before, so the toolbar's and the sidebar's words cannot come back through
    /// the panel's plate.
    ///
    /// The GPU path draws the same order — one batch of rectangles, one of
    /// icons and one of labels, per layer — and the two paths cannot disagree
    /// about what is on top.
    fn draw_overlay_layers(&self, fb: &mut Framebuffer, chrome: &Chrome, layers: &[ChromeLayer]) {
        for layer in layers.iter().skip(1) {
            self.draw_chrome_rects(fb, &chrome.rects[layer.rects.clone()]);
            self.draw_chrome_icons(fb, &chrome.icons[layer.icons.clone()]);
            self.draw_chrome_labels(fb, chrome, &chrome.labels[layer.labels.clone()]);
        }
    }

    /// The chrome's **icons** — the GPU path's icon batch, between the rects
    /// and the labels.
    ///
    /// A quad whose handle the store does not know is **skipped**, exactly as
    /// the GPU path skips one whose bind group is missing: a released icon must
    /// leave whatever is under it, never a filled rectangle where it used to be.
    fn draw_chrome_icons(&self, fb: &mut Framebuffer, icons: &[IconQuad]) {
        for quad in icons {
            if quad.w <= 0.0 || quad.h <= 0.0 {
                continue;
            }
            // The **clip**: an icon outside it contributes nothing.
            if fb.is_clipped_away(
                quad.x.floor() as i64,
                quad.y.floor() as i64,
                (quad.x + quad.w).ceil() as i64,
                (quad.y + quad.h).ceil() as i64,
            ) {
                continue;
            }
            let Some(icon) = self.icons.get(quad.id) else {
                continue;
            };
            self.blit_icon(fb, quad, icon);
        }
    }

    /// Draws one icon into the framebuffer, with the image shader's arithmetic.
    ///
    /// ## The three things that have to match the GPU path
    ///
    /// 1. **Which pixels the quad covers.** The rasteriser draws a pixel when its
    ///    centre is inside the quad, so the loop asks the same question of
    ///    `(px + 0.5, py + 0.5)` and not of the pixel's corner.
    /// 2. **The filter.** [`Icon::sample`] is the linear filter the GPU's sampler
    ///    uses, on the same linear bytes.
    /// 3. **The blend.** The shader's fragment is
    ///    `(texel.rgb × tint.rgb × tint.a, texel.a × tint.a)`, and
    ///    `ALPHA_BLENDING` multiplies the colour by that fragment's alpha once
    ///    more, so the destination pixel is
    ///    `out = texel.rgb × tint.rgb × tint.a × tint.a × texel.a + dst × (1 − texel.a × tint.a)`.
    ///    `tint.a` therefore enters **twice**, and the blit below does the same
    ///    with `quad.color[3]`: a half-transparent tint dims an icon to a
    ///    quarter, and a comment that squared nothing would describe a picture
    ///    neither path draws. A white opaque tint — what every icon has — makes
    ///    the fragment the texel itself, which is why the tint is written out
    ///    here and not dropped: it is a field, and the one caller that fades an
    ///    icon out has to get the same picture on both paths.
    fn blit_icon(&self, fb: &mut Framebuffer, quad: &IconQuad, icon: &Icon) {
        if icon.width == 0 || icon.height == 0 {
            return;
        }
        let x0 = (quad.x.floor() as i64).max(0);
        let x1 = ((quad.x + quad.w).ceil() as i64).min(fb.width as i64);
        let y0 = (quad.y.floor() as i64).max(0);
        let y1 = ((quad.y + quad.h).ceil() as i64).min(fb.height as i64);
        for py in y0..y1 {
            let local_y = py as f32 + 0.5 - quad.y;
            if local_y < 0.0 || local_y >= quad.h {
                continue;
            }
            let v = local_y / quad.h;
            for px in x0..x1 {
                let local_x = px as f32 + 0.5 - quad.x;
                if local_x < 0.0 || local_x >= quad.w {
                    continue;
                }
                let texel = icon.sample(local_x / quad.w, v);
                let alpha = texel[3] * quad.color[3];
                let colour = [
                    texel[0] * quad.color[0] * quad.color[3],
                    texel[1] * quad.color[1] * quad.color[3],
                    texel[2] * quad.color[2] * quad.color[3],
                    0.0,
                ];
                self.blend_pixel(fb, px, py, colour, alpha);
            }
        }
    }

    /// One rectangle, with its radius and its border.
    ///
    /// ## The two paths, exactly as the shader has them
    ///
    /// A rectangle with **no radius and no border** takes the shader's early
    /// return: the colour is written as it is, with no distance computed and
    /// nothing mixed, and the edge is the rasteriser's. A rectangle with a
    /// radius or a border takes the rounded-box branch: the signed distance
    /// `d` gives the one-pixel ramp (`0.5 − d`), and the same distance moved
    /// inward by the border's width gives the fill.
    ///
    /// The distance is [`crate::pipeline::rounded_distance`] — the **one**
    /// formula, which the shader's own CPU transcription
    /// ([`crate::pipeline::rounded_coverage`]) is built on.
    fn fill_rect(&self, fb: &mut Framebuffer, r: &Rect) {
        let solid = r.radius <= 0.0 && r.border <= 0.0;
        let x0 = r.x.floor() as i64;
        let x1 = (r.x + r.w).ceil() as i64;
        let y0 = r.y.floor() as i64;
        let y1 = (r.y + r.h).ceil() as i64;
        // The **clip** decides which parts of the rectangle are walked at all.
        //
        // ## Why the loop is clipped and not only the writes
        //
        // Because the walk is the cost: a chrome rectangle is thousands of
        // pixels, and the signed distance every one of them costs is what made
        // the caret's blink expensive. Clipping only the writes would leave
        // the walk — and the arithmetic — in place.
        //
        // ## Why the pixels are the same
        //
        // Because the distance is a function of the pixel's **place**, not of
        // the loop it was found in: a pixel inside the clip gets the same
        // colour it would have got from the whole rectangle.
        let regions: Vec<(i64, i64, i64, i64)> = if fb.clip.is_empty() {
            vec![(x0, y0, x1, y1)]
        } else {
            fb.clip
                .iter()
                .map(|c| (x0.max(c.x0), y0.max(c.y0), x1.min(c.x1), y1.min(c.y1)))
                .filter(|(a, b, c2, d)| a < c2 && b < d)
                .collect()
        };
        // The **opaque** colour's bytes, once for the whole rectangle.
        //
        // ## Why the bytes and not the colour
        //
        // Because a pixel the rectangle covers **opaquely** does not need a
        // blend at all: the blend of an alpha of one is the source colour,
        // and the source colour's bytes are the same for every pixel of the
        // rectangle. The blend would read four bytes, multiply them by zero
        // and write the four bytes back.
        //
        // ## Why the bytes are the same
        //
        // Because the blend computes `(colour * 255).round()` and
        // [`to_bytes`] computes exactly that, and the alpha of an opaque
        // blend is 255 — which is what `to_bytes` gives for an alpha of one.
        let opaque = r.color[3] >= 1.0;
        let bytes = to_bytes(r.color);
        for (rx0, ry0, rx1, ry1) in regions {
            for py in ry0.max(0)..ry1.min(fb.height as i64) {
                for px in rx0.max(0)..rx1.min(fb.width as i64) {
                    // The fragment's **centre**, in the rectangle's own pixels.
                    let local = (px as f32 + 0.5 - r.x, py as f32 + 0.5 - r.y);
                    if solid {
                        // The early return: the pixel is in the quad or it is not,
                        // and the colour is the rectangle's own.
                        if local.0 < 0.0 || local.0 > r.w || local.1 < 0.0 || local.1 > r.h {
                            continue;
                        }
                        if opaque {
                            self.write_opaque(fb, px, py, bytes);
                        } else {
                            self.blend_pixel(fb, px, py, r.color, r.color[3]);
                        }
                        continue;
                    }
                    let d = crate::pipeline::rounded_distance(local, (r.w, r.h), r.radius);
                    let outer = (0.5 - d).clamp(0.0, 1.0);
                    if outer <= 0.0 {
                        continue;
                    }
                    let t = if r.border > 0.0 {
                        (0.5 - (d + r.border)).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    // The **covered** interior: the pixel is inside the shape
                    // and the border is behind it, so the colour is the
                    // rectangle's own and it is **opaque**.
                    if opaque && outer >= 1.0 && t >= 1.0 {
                        self.write_opaque(fb, px, py, bytes);
                        continue;
                    }
                    let colour = [
                        r.border_color[0] + (r.color[0] - r.border_color[0]) * t,
                        r.border_color[1] + (r.color[1] - r.border_color[1]) * t,
                        r.border_color[2] + (r.color[2] - r.border_color[2]) * t,
                        0.0,
                    ];
                    let alpha = (r.border_color[3] + (r.color[3] - r.border_color[3]) * t) * outer;
                    self.blend_pixel(fb, px, py, colour, alpha);
                }
            }
        }
    }

    /// Writes an **opaque** colour over a pixel.
    ///
    /// ## Why it is not a blend
    ///
    /// Because a blend of an alpha of one is the source colour, and the
    /// source colour's bytes are already known: four bytes are written and
    /// four bytes are not read. The chrome's rectangles cover most of the
    /// window, and this is the difference between a frame that costs the
    /// window and a frame that costs the chrome.
    ///
    /// ## Why the bytes are the same
    ///
    /// Because [`blend_pixel`] with an alpha of one computes
    /// `(colour * 255).round()` for each channel and writes 255 for the
    /// alpha, and [`to_bytes`] computes exactly that.
    #[inline]
    fn write_opaque(&self, fb: &mut Framebuffer, px: i64, py: i64, bytes: [u8; 4]) {
        let at = ((py as usize) * (fb.width as usize) + px as usize) * 4;
        fb.rgba[at..at + 4].copy_from_slice(&bytes);
    }

    /// The chrome's **labels** — the text runs of the menu bar, the sidebar and
    /// the status strip.
    ///
    /// The fourth of the GPU path's four batches, and the arithmetic is the GPU
    /// path's: the face's own **kerning** between two characters, the face's
    /// **ascent** for the line, and the glyph's **left and top rounded to whole
    /// pixels**.
    fn draw_chrome_labels(&self, fb: &mut Framebuffer, chrome: &Chrome, labels: &[Label]) {
        for label in labels {
            let px = if label.px > 0.0 {
                label.px
            } else {
                chrome.font_px
            };
            // The **clip**: a run whose **band** is outside it contributes
            // nothing. The band is the run's own height, and a run that
            // straddles the clip is still drawn — the pixel check inside
            // `blend_glyph` keeps the part outside it.
            if fb.is_clipped_away(
                i64::MIN,
                label.y.floor() as i64,
                i64::MAX,
                (label.y + px).ceil() as i64,
            ) {
                continue;
            }
            let ascent = self
                .face(label.face)
                .horizontal_line_metrics(px)
                .map_or(px * 0.8, |m| m.ascent);
            let mut pen = label.x;
            let mut prev: Option<char> = None;
            for c in label.text.chars() {
                let kern = prev.map_or(0.0, |p| {
                    self.face(label.face)
                        .horizontal_kern(p, c, px)
                        .unwrap_or(0.0)
                });
                prev = Some(c);
                // A chrome label is drawn in the chrome face, whose curve is the
                // chrome own; the flag does not reach it.
                let ink = self.rasterise(label.face, c, px, true, false);
                if ink.width != 0 && ink.height != 0 {
                    let (left, top) = (
                        (pen + ink.xmin as f32).round(),
                        (label.y + ascent - (ink.ymin + ink.height as i32) as f32).round(),
                    );
                    self.blend_glyph(fb, (left, top), &ink, label.color);
                }
                pen += kern + ink.advance;
            }
        }
    }

    /// Mixes one pixel: the source over what is already there.
    ///
    /// The GPU path's blend — `out = src × a + dst × (1 − a)`, in **linear**
    /// space, with the alpha mixed the same way — because the framebuffer
    /// holds linear bytes and a blend in the wrong space is a blend nobody
    /// asked for.
    fn blend_pixel(&self, fb: &mut Framebuffer, px: i64, py: i64, colour: [f32; 4], alpha: f32) {
        let a = alpha.clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        if fb.is_clipped_out(px, py) {
            return;
        }
        let at = ((py as usize) * (fb.width as usize) + px as usize) * 4;
        for (channel, src) in colour.iter().enumerate().take(3) {
            let dst = f32::from(fb.rgba[at + channel]) / 255.0;
            let out = src * a + dst * (1.0 - a);
            fb.rgba[at + channel] = (out.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
        let dst_a = f32::from(fb.rgba[at + 3]) / 255.0;
        fb.rgba[at + 3] = ((a + dst_a * (1.0 - a)).clamp(0.0, 1.0) * 255.0).round() as u8;
    }

    /// One face.
    fn face(&self, id: FaceId) -> &fontdue::Font {
        self.faces.inner.font(id)
    }

    /// The glyph's coverage, with the curve applied — the same two steps the
    /// GPU path takes before the bitmap goes into the atlas.
    #[allow(clippy::type_complexity)]
    fn rasterise(&self, face: FaceId, c: char, px: f32, lighter: bool, wide: bool) -> Ink {
        if matches!(face, FaceId::TERMINAL | FaceId::TERMINAL_BOLD)
            && self.face(face).lookup_glyph_index(c) == 0
        {
            if let Some(bits) = crate::fallback::braille_bits(c) {
                let ascent = self
                    .face(face)
                    .horizontal_line_metrics(px)
                    .map_or(px, |l| l.ascent);
                let room = self.metrics.cell_width * if wide { 2.0 } else { 1.0 };
                let (m, coverage) =
                    crate::fallback::braille(bits, room, self.metrics.cell_height, ascent);
                return self.ink(face, m, coverage, true, px, lighter);
            }
        }
        // A terminal character the face lacks is drawn from the fallback chain.
        if matches!(face, FaceId::TERMINAL | FaceId::TERMINAL_BOLD)
            && self.face(face).lookup_glyph_index(c) == 0
        {
            if let Some((fb, gid)) = self.faces.inner.fallback.find(c) {
                let (m, coverage) =
                    self.faces
                        .inner
                        .fallback
                        .rasterize(fb, gid, px, self.metrics.cell_width, wide);
                return self.ink(face, m, coverage, false, px, lighter);
            }
        }
        let (m, coverage) = self.face(face).rasterize(c, px);
        // A **rule** is not curved: a box-drawing character meets its
        // neighbours in a hairline, and thinning the coverage of either side
        // of that hairline opens a seam in every corner of every box. The
        // GPU path makes the same exception (`pipeline.rs`).
        self.ink(face, m, coverage, crate::coverage::is_rule(c), px, lighter)
    }

    /// [`Self::rasterise`] for a glyph already resolved **by index** — the
    /// ligature path, where shaping (not the character map) chose the glyph.
    fn rasterise_indexed(&self, face: FaceId, gid: u16, px: f32, lighter: bool) -> Ink {
        let (m, coverage) = self.face(face).rasterize_indexed(gid, px);
        // A ligature is a run of letters: it is never a rule.
        self.ink(face, m, coverage, false, px, lighter)
    }

    /// The coverage curve and the ink box — shared by the character and the
    /// index paths, the same two steps the GPU path takes before the atlas.
    fn ink(
        &self,
        face: FaceId,
        m: fontdue::Metrics,
        mut coverage: Vec<u8>,
        rule: bool,
        px: f32,
        lighter: bool,
    ) -> Ink {
        let (gamma, contrast) = match face {
            FaceId::TERMINAL | FaceId::TERMINAL_BOLD => (
                // The curve's **direction** follows the run: light text on a
                // dark ground is thinned, dark text on a light ground is
                // thickened, and the renderer knows which it is drawing.
                if lighter {
                    self.metrics.text_gamma_at(px)
                } else {
                    self.metrics.text_gamma_inverted_at(px)
                },
                self.metrics.text_contrast,
            ),
            _ => (self.metrics.ui_text_gamma, 0.0),
        };
        if !rule {
            crate::coverage::apply(&mut coverage, gamma, contrast);
        }
        Ink {
            coverage,
            width: m.width as u32,
            height: m.height as u32,
            xmin: m.xmin,
            ymin: m.ymin,
            advance: m.advance_width,
        }
    }

    /// The ligature plan for one row — the CPU path's answer to the GPU's
    /// [`crate::pipeline::Renderer`]'s plan. The run key uses the resolved
    /// colours (syntax override included, the same rule the draw loop applies),
    /// and the caret's cell breaks a run. `None` when shaping is off.
    #[allow(
        clippy::too_many_arguments,
        reason = "the row, its syntax override and the resolved defaults are all needed to build the run keys; a struct would move the draw loop's own locals into a per-row wrapper"
    )]
    fn ligature_plan(
        &self,
        snap: &Snapshot,
        line: &emuterra_termcore::SnapshotLine,
        row: usize,
        row_spans: &[Span],
        bg_default: [f32; 4],
        fg_default: [f32; 4],
        metrics: &RenderMetrics,
    ) -> Option<Vec<crate::ligature::CellShape>> {
        let ligs = self.ligatures.as_ref()?;
        let palette = &snap.palette;
        let mut lig_cells: Vec<crate::ligature::LigCell> = Vec::with_capacity(line.cells.len());
        let mut sp_at = 0usize;
        for (col, cell) in line.cells.iter().enumerate() {
            let attrs = cell.attrs;
            let mut bg = theme::resolve(cell.bg, bg_default, palette);
            let mut fg = theme::resolve(
                theme::bold_bright(
                    theme::syntax_colour(cell.fg, None),
                    attrs.bold() && metrics.bold_is_bright,
                ),
                fg_default,
                palette,
            );
            if attrs.inverse() {
                std::mem::swap(&mut fg, &mut bg);
            }
            while sp_at < row_spans.len() && row_spans[sp_at].end <= col {
                sp_at += 1;
            }
            let mut slot = None;
            if let Some(span) = row_spans.get(sp_at) {
                if col >= span.start && col < span.end {
                    slot = Some(span.slot);
                    fg = theme::resolve(
                        theme::syntax_colour(cell.fg, Some(span.slot)),
                        fg_default,
                        palette,
                    );
                    if attrs.inverse() {
                        std::mem::swap(&mut fg, &mut bg);
                    }
                }
            }
            let attrs = match slot {
                Some(s) => theme::syntax_attribute(attrs, Some(s)),
                None => attrs,
            };
            let face = if attrs.bold() && self.faces.inner.bold_face {
                1u32
            } else {
                0u32
            };
            lig_cells.push(crate::ligature::LigCell {
                text: &cell.text,
                key: crate::ligature::RunKey {
                    fg,
                    bg,
                    attrs: attrs.bits(),
                    face,
                },
            });
        }
        let cursor = if snap.cursor.visible && snap.cursor.row as usize == row {
            Some(snap.cursor.col as usize)
        } else {
            None
        };
        Some(crate::ligature::shaped_row(
            &lig_cells,
            cursor,
            |text, face| ligs.for_face(face).shape(text),
        ))
    }

    /// Place one rasterised glyph on the baseline and blend it — shared by the
    /// per-character and the ligature paths, so a `.liga` part is placed by the
    /// same rule as the character it replaces (its own negative `xmin` reaches
    /// over the previous cell).
    #[allow(
        clippy::too_many_arguments,
        reason = "the ink, its cell origin, colour and the cell geometry are all needed to blend one glyph; a struct would wrap values the one caller already has"
    )]
    fn blend_text_glyph(
        &self,
        fb: &mut Framebuffer,
        ox: f32,
        oy: f32,
        ink: &Ink,
        fg: [f32; 4],
        cw: f32,
        chh: f32,
        ascent: Option<f32>,
    ) {
        if ink.width == 0 || ink.height == 0 {
            return;
        }
        let (left, top) = match ascent {
            Some(a) => (ink.xmin as f32, a - (ink.ymin + ink.height as i32) as f32),
            None => (
                (cw - ink.width as f32) / 2.0,
                (chh - ink.height as f32) / 2.0,
            ),
        };
        let (left, top) = (left.round(), top.round());
        self.blend_glyph(fb, (ox + left, oy + top), ink, fg);
    }

    /// Fills a rectangle with one colour.
    fn fill(&self, fb: &mut Framebuffer, x: f32, y: f32, w: f32, h: f32, colour: [f32; 4]) {
        let bytes = to_bytes(colour);
        let x0 = x.round() as i64;
        let y0 = y.round() as i64;
        let x1 = (x + w).round() as i64;
        let y1 = (y + h).round() as i64;
        for py in y0.max(0)..y1.min(fb.height as i64) {
            for px in x0.max(0)..x1.min(fb.width as i64) {
                if fb.is_clipped_out(px, py) {
                    continue;
                }
                let at = ((py as usize) * (fb.width as usize) + px as usize) * 4;
                fb.rgba[at..at + 4].copy_from_slice(&bytes);
            }
        }
    }

    /// Composites a glyph's coverage over what is already in the framebuffer.
    ///
    /// The blend is the GPU path's: `out = bg × (1 − a) + fg × a`, in **linear**
    /// space, with `a` the coverage the atlas holds.
    fn blend_glyph(&self, fb: &mut Framebuffer, at: (f32, f32), ink: &Ink, colour: [f32; 4]) {
        let (x, y) = at;
        let (bitmap, w, h) = (ink.coverage.as_slice(), ink.width, ink.height);
        let x0 = x.round() as i64;
        let y0 = y.round() as i64;
        for row in 0..h {
            let py = y0 + row as i64;
            if py < 0 || py >= fb.height as i64 {
                continue;
            }
            for col in 0..w {
                let px = x0 + col as i64;
                if px < 0 || px >= fb.width as i64 {
                    continue;
                }
                if fb.is_clipped_out(px, py) {
                    continue;
                }
                let a = f32::from(bitmap[(row * w + col) as usize]) / 255.0;
                if a <= 0.0 {
                    continue;
                }
                let at = ((py as usize) * (fb.width as usize) + px as usize) * 4;
                for (channel, fg) in colour.iter().enumerate().take(3) {
                    let bg = f32::from(fb.rgba[at + channel]) / 255.0;
                    let out = bg * (1.0 - a) + fg * a;
                    fb.rgba[at + channel] = (out.clamp(0.0, 1.0) * 255.0).round() as u8;
                }
            }
        }
    }
}
