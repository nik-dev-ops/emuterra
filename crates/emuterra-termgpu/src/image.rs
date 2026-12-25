//! The design's **raster** half: bytes in, pixels on the GPU.
//!
//! The decoding half lives in `emuterra-termcore` (`image.rs` there), because
//! parsing an escape sequence is that crate's job and a caller may want a
//! placement without a GPU. This file is the other half — the one that needs
//! `wgpu` — and it draws one hard line at the boundary: **a payload becomes
//! pixels here, or it becomes a reason.**
//!
//! ## Why a texture **array** and not one texture per image
//!
//! One bind group per image would make the image count the draw call count, so
//! all images live in one `Texture2dArray` and the **layer** travels in the
//! instance data: every image on screen is one more instance in one more draw
//! call. The cost is that a layer has one size for all images, which is what
//! [`ImageStore::layer_edge`] exists to decide.
//!
//! ## The three refusals, and why they are refusals and not errors
//!
//! An `ImageError` therefore carries a sentence a user can read
//! ([`ImageError::reason`]), because the caller draws `images.placeholder`
//! **and** the reason beside it — a refusal the user cannot see is a refusal
//! they will report as "images do not work".

use std::num::NonZeroU32;

use image::{ImageFormat, ImageReader};

/// The four settings of the design that bound what a decoder will do.
///
/// Read from the schema by [`ImageLimits::from_settings`].
///
/// `max_width_cols` is the one limit that is **not** enforced at decode time: a
/// width in cells means the cell size, which is a property of the window, so it
/// is applied where the image is placed ([`fits_in_cols`] and the caller). The
/// decoder cannot honour it and does not pretend to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageLimits {
    /// `images.max_decode_bytes` — the anti-DoS bound on the payload.
    pub max_decode_bytes: u64,
    /// `images.max_width_cols`; `0` means no limit, as the design writes
    /// it.
    pub max_width_cols: u32,
    /// `images.max_memory_mb` — a hard ceiling on the textures.
    pub max_memory_mb: u64,
    /// `images.max_concurrent` — how many images may be alive.
    pub max_concurrent: u32,
}

impl ImageLimits {
    /// The four keys, read from the settings schema.
    pub fn from_settings(s: &emuterra_session::Settings) -> Self {
        // `get_num`, not `get(..).as_integer()`: `as_integer` is `Option` for a
        // value that is not there and `0` for one that is, and a limit that
        // silently becomes 0 when a key is missing is a limit that is off.
        let num = |key: &str| s.get_num(key).unwrap_or(f32::NAN);
        let n = |key: &str| {
            let v = num(key);
            if v.is_finite() && v >= 0.0 {
                v as u64
            } else {
                // The schema's minimum for every one of these is 0 or more, so a
                // non-finite value can only be a caller without a `Settings`.
                u64::MAX
            }
        };
        let nnz = |key: &str| {
            let v = num(key);
            if v.is_finite() && v >= 1.0 {
                Some(v as u32)
            } else {
                None
            }
        };
        ImageLimits {
            max_decode_bytes: n("images.max_decode_bytes"),
            max_width_cols: n("images.max_width_cols") as u32,
            max_memory_mb: n("images.max_memory_mb"),
            max_concurrent: nnz("images.max_concurrent").unwrap_or(u32::MAX),
        }
    }

    /// The most pixels one image may decode to.
    ///
    /// **Derived, not a key of its own.** With the defaults that is 256 MiB / 4 B
    /// = 67 108 864 pixels.
    pub fn max_pixels(&self) -> u64 {
        self.max_memory_mb.saturating_mul(1024 * 1024) / 4
    }

    /// How many icons the chrome's store holds at once.
    ///
    /// **A count, and a named one.** Sixty-four is three uses per use at two sizes, with
    /// room for the scale factor to change once before `Renderer::clear_icons` runs.
    pub const ICON_CAPACITY: u32 = 64;

    /// The chrome's icon store's limits.
    ///
    /// ## Derived from the **largest of the icon edges**, and not a literal
    ///
    /// An icon's texture is `edge` × `edge` RGBA8, so an edge larger than the largest
    /// icon the window draws would be capacity nobody can reach; one smaller would be a
    /// **refusal** for a perfectly ordinary icon. The window draws four sizes —
    /// `ui.toolbar_icon_px`, `ui.small_icon_px`, `ui.side_tab_icon_px` and the session
    /// tree's own `ui.tree_icon_px` — and **which one is largest is a fact about the
    /// settings, not about the table**: since the toolbar's icon became 16 px the shipped
    /// defaults' largest is the **side tabs' and the tree's 18**, so a ceiling read from
    /// the toolbar's key alone would be 16 and the strip's own icons would sit outside
    /// their own store's ceiling. `ui.ui_scale` multiplies the answer for the reason
    /// `ChromeConfig::font_px` multiplies it.
    ///
    /// ## What reads this today
    ///
    /// `ImageStore::put` enforces `max_concurrent` and `max_memory_mb` and **not**
    /// `max_width_cols` or `max_decode_bytes`. So the ceiling is a promise the first
    /// enforcement will keep: it has to be right now, which is what
    /// `the_icon_store_s_ceiling_fits_the_largest_icon_the_window_draws` says.
    ///
    /// ## Not `images.max_concurrent`
    ///
    /// That key exists because a **server** may send a hostile number of pictures. Icons
    /// come from a manifest that is inside the binary, so their count is bounded by the
    /// binary and there is nothing to defend against — and a person who sets
    /// `images.max_concurrent = 4` to blunt a hostile server must not arrive to a toolbar
    /// whose icons are letters on plates.
    pub fn for_icons(s: &emuterra_session::Settings) -> Self {
        // Both filters stay — a `ui.ui_scale` of `0` or a `NaN` is refused, not used — and
        // the value a refused reading falls back to is now **the schema's own default for
        // the same key**, rather than the `DEFAULT_UI_SCALE` and `DEFAULT_TOOLBAR_ICON_PX`
        // constants that repeated it. A person who writes `ui.ui_scale = 0` gets what an
        // absent key gets, which is the claim; before, that was `1.0` written down beside
        // the read.
        let ui_scale = s.num_or_default("ui.ui_scale");
        let scale = if ui_scale.is_finite() && ui_scale > 0.0 {
            ui_scale
        } else {
            emuterra_session::defaults::default_f64("ui.ui_scale") as f32
        };
        // Every icon edge the window draws, each with the same refusal: a value that is
        // not a finite number of at least one pixel falls back to **that key's** schema
        // default. The list is the chrome's four icon sizes (`ChromeConfig`'s
        // `toolbar_icon_px`, `small_icon_px`, `side_tab_icon_px`, `tree_icon_px`); this
        // crate sits below `emuterra-ui`, so the names are read here and the sizes are
        // not.
        let edge_of = |key: &str| -> f32 {
            let px = s.num_or_default(key);
            if px.is_finite() && px >= 1.0 {
                px
            } else {
                emuterra_session::defaults::default_f64(key) as f32
            }
        };
        let largest = [
            "ui.toolbar_icon_px",
            "ui.small_icon_px",
            "ui.side_tab_icon_px",
            "ui.tree_icon_px",
        ]
        .into_iter()
        .map(edge_of)
        .fold(0.0f32, f32::max);
        // `ceil`, because a 20.4 px icon at scale 1.275 must fit in the store or the
        // upload is refused rather than scaled down.
        let edge = (largest * scale).ceil() as u64;
        let edge = edge.max(1);
        let bytes = edge.saturating_mul(edge).saturating_mul(4);
        ImageLimits {
            // One icon. `put` does not read this, so it is set honestly rather than
            // generously.
            max_decode_bytes: bytes.max(1),
            max_width_cols: edge.min(u64::from(u32::MAX)) as u32,
            // Enough for every slot at the largest size, rounded **up**: a store that is
            // one kilobyte short of its own capacity refuses the last icon.
            max_memory_mb: bytes
                .saturating_mul(u64::from(Self::ICON_CAPACITY))
                .div_ceil(1024 * 1024)
                .max(1),
            max_concurrent: Self::ICON_CAPACITY,
        }
    }
}

/// A decoded image in the one layout a GPU texture accepts: RGBA8, rows
/// top to bottom, **not** premultiplied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl DecodedImage {
    /// A solid-colour image of `w` × `h`, for tests and for the placeholder's
    /// own path. Rows are contiguous and top to bottom, which is what
    /// `write_texture` wants.
    pub fn solid(w: u32, h: u32, rgba: [u8; 4]) -> Self {
        let mut buf = Vec::with_capacity(w as usize * h as usize * 4);
        for _ in 0..w * h {
            buf.extend_from_slice(&rgba);
        }
        DecodedImage {
            width: w,
            height: h,
            rgba: buf,
        }
    }

    /// The pixel at `(x, y)` as `[r, g, b, a]`, or `None` out of range.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = ((y as usize * self.width as usize) + x as usize) * 4;
        Some([
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ])
    }
}

/// Every way a payload does not become pixels, each carrying **why**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageError {
    /// No bytes at all. A different thing from an unsupported format, and a
    /// user reading the reason needs to see which it was.
    Empty,
    /// Over `images.max_decode_bytes`.
    Bytes { len: usize, limit: u64 },
    /// The header claims more pixels than `max_memory_mb` allows.
    Pixels { width: u32, height: u32, limit: u64 },
    /// A format this build does not carry. The build has `png` and `jpeg`;
    /// everything else is refused by name rather than by a decode error three
    /// frames later.
    Format(ImageFormat),
    /// The format is one of ours and the bytes are broken.
    Decode(String),
    // Over `images.max_memory_mb` — the **GPU** ceiling, which is a different
    // thing from the per-image pixel ceiling above: several small images can add
    // up to more than one image ever would.
    Memory {
        need_bytes: u64,
        live_bytes: u64,
        limit_mb: u64,
    },
    /// The payload is more rows or columns than the caller can draw.
    WidthCols { cols: u32, limit: u32 },
    /// `images.max_concurrent` live images already.
    Capacity { live: u32, limit: u32 },
}

impl ImageError {
    /// One sentence for the status strip.
    pub fn reason(&self) -> String {
        match self {
            ImageError::Empty => "empty image payload".to_string(),
            ImageError::Bytes { len, limit } => format!(
                "image payload {len} B is over images.max_decode_bytes ({limit} B)"
            ),
            ImageError::Pixels {
                width,
                height,
                limit,
            } => format!(
                "image is {width}x{height} = {} pixels, over the {} pixel ceiling of images.max_memory_mb",
                u64::from(*width) * u64::from(*height),
                limit
            ),
            ImageError::Format(f) => {
                format!("{f:?} images are not supported (png, jpeg)")
            }
            ImageError::Decode(m) => format!("image could not be decoded: {m}"),
            ImageError::Memory {
                need_bytes,
                live_bytes,
                limit_mb,
            } => format!(
                "{} MiB of images are already on the GPU and {} MiB is images.max_memory_mb; \
                 this one needs {} MiB",
                live_bytes.div_ceil(1024 * 1024),
                limit_mb,
                need_bytes.div_ceil(1024 * 1024)
            ),
            ImageError::WidthCols { cols, limit } => format!(
                "image is {cols} columns wide, over images.max_width_cols ({limit})"
            ),
            ImageError::Capacity { live, limit } => format!(
                "{live} images are already alive and images.max_concurrent is {limit}"
            ),
        }
    }
}

impl std::fmt::Display for ImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason())
    }
}

impl std::error::Error for ImageError {}

/// Decode a payload to RGBA8, or say why not.
///
/// The order of the three checks is the order of what costs something: the
/// length is free, the header is a few bytes, and the full decode is the one
/// that allocates — so a 200 MB payload is refused after 200 bytes are read.
///
/// The format is decided from the **bytes**, not from a name the caller passes
/// in: the payload arrives from a server and nothing in the protocol says what
/// it is beyond its own header.
pub fn decode(bytes: &[u8], limits: &ImageLimits) -> Result<DecodedImage, ImageError> {
    if bytes.is_empty() {
        return Err(ImageError::Empty);
    }
    if bytes.len() as u64 > limits.max_decode_bytes {
        return Err(ImageError::Bytes {
            len: bytes.len(),
            limit: limits.max_decode_bytes,
        });
    }
    let format = image::guess_format(bytes).map_err(|_| ImageError::Format(ImageFormat::Png))?;
    // The build carries `png` and `jpeg` only, so this is the whole list. It is
    // written out rather than asked of `ImageFormat::can_read` because that
    // answers about *decoders registered in the crate*, and this build
    // registered two by feature flag — a question whose answer silently changes
    // with a Cargo feature is not a check.
    match format {
        ImageFormat::Png | ImageFormat::Jpeg => {}
        other => return Err(ImageError::Format(other)),
    }
    let mut reader = ImageReader::with_format(std::io::Cursor::new(bytes), format);
    // `max_alloc` is the decoder's own bound, and it is the *second* line of
    // defence: `into_dimensions` below refuses a header that claims too much,
    // and this refuses a file whose compressed size is honest but whose
    // expansion is not. `image::Limits` is `#[non_exhaustive]`, so it is built
    // by mutating a `Default` rather than by a struct expression.
    let mut l = image::Limits::default();
    l.max_alloc = Some(limits.max_pixels().saturating_mul(4));
    reader.limits(l);
    // A **second** reader over the same bytes, for the header. `into_dimensions`
    // consumes the reader it is called on, and the reader is needed again for
    // the decode — so the probe gets its own. `Cursor<&[u8]>` is `Copy`, so
    // this costs a struct and not a copy of the payload.
    let (width, height) = ImageReader::with_format(std::io::Cursor::new(bytes), format)
        .into_dimensions()
        .map_err(|e| ImageError::Decode(e.to_string()))?;
    if width == 0 || height == 0 {
        return Err(ImageError::Decode(format!(
            "{width}x{height} is not an image"
        )));
    }
    let pixels = u64::from(width) * u64::from(height);
    if pixels > limits.max_pixels() {
        return Err(ImageError::Pixels {
            width,
            height,
            limit: limits.max_pixels(),
        });
    }
    let img = reader
        .decode()
        .map_err(|e| ImageError::Decode(e.to_string()))?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Ok(DecodedImage {
        width: w,
        height: h,
        rgba: rgba.into_raw(),
    })
}

/// The size an image is drawn at, in **cells**, given the cell and the limit.
///
/// An image that fits keeps its pixel aspect ratio scaled to whole cells; one
/// that is too wide is scaled down by the **same** factor on both axes, because
/// an image squeezed into cells without scaling its height is the single
/// ugliest thing a terminal can draw.
///
/// At least one cell in each direction, always: an image scaled to 0 rows is
/// invisible, and a server that sends one must not be able to make an image
/// that cannot be seen *and* still occupies a placement.
pub fn fits_in_cols(
    width_px: u32,
    height_px: u32,
    cell_w: f32,
    cell_h: f32,
    max_width_cols: u32,
) -> (u32, u32) {
    let cw = f64::from(cell_w.max(1.0));
    let ch = f64::from(cell_h.max(1.0));
    let aspect = f64::from(height_px) / f64::from(width_px.max(1));
    // The width in cells it *wants*, which is not an integer and must not be
    // rounded yet: rounding first and then limiting would give an image of 200
    // columns 101 cells when the ceiling is 100.
    let want = f64::from(width_px) / cw;
    let cols = if max_width_cols > 0 && want > f64::from(max_width_cols) {
        f64::from(max_width_cols)
    } else {
        want
    };
    let rows = (cols * aspect * ch / cw).ceil().max(1.0);
    (cols.ceil().max(1.0) as u32, rows as u32)
}

/// Bytes one RGBA8 layer of `edge` × `edge` takes, and the edge the settings
/// allow for `layers` of them.
///
/// It is rounded **down** to a multiple of 8 — the round-up would exceed the
/// ceiling it was derived from, and the ceiling is the part that is a promise.
pub fn layer_edge(max_memory_mb: u64, max_concurrent: u32) -> u32 {
    let layers = u64::from(max_concurrent.max(1));
    // Bytes for one layer, then four bytes per pixel, then **the square root** —
    // the edge of a square of that many pixels. The root was missing in an earlier
    // version of this function, and the test caught it with the schema's own
    // defaults: 256 MiB over 64 layers is 4 Mi per layer, 1 048 576 pixels per
    // layer, and `1_048_576` came out as the edge instead of `1024`. A layer
    // that size is 4 TiB of texture and no adapter has it, so the store would
    // have failed to create itself on the first image.
    let bytes = max_memory_mb.saturating_mul(1024 * 1024) / layers;
    let pixels = bytes / 4;
    // `isqrt`, and not a rounding of the division: the number above is the
    // **pixels** a layer may hold, and the edge that holds them is its square
    // root. 256 MiB / 64 layers / 4 B = 1 048 576 px, whose edge is 1024.
    //
    // Capped at 2048, the **edge** the glyph atlas uses: a terminal cell is
    // never a hundred pixels wide, and an adapter's own
    // `max_texture_dimension_2d` is the real ceiling anyway.
    let edge = pixels.isqrt().clamp(64, 2048);
    ((edge / 8) * 8) as u32
}

/// The size an image is **uploaded** at: fitted into a layer, aspect preserved,
/// never scaled up.
///
/// Never up, because a 4 × 4 image in a 1024² layer scaled to the cell size is
/// a 4 × 4 image blown up to 300 × 300 with four blocks of colour; the terminal
/// sampler does the rest. Bounded below by 1 so a zero-sized layer cannot be
/// written to.
pub fn upload_size(width: u32, height: u32, edge: u32) -> (u32, u32) {
    let edge = edge.max(1);
    if width <= edge && height <= edge {
        return (width.max(1), height.max(1));
    }
    let scale = f64::from(edge) / f64::from(width.max(height).max(1));
    (
        ((f64::from(width) * scale).ceil() as u32).clamp(1, edge),
        ((f64::from(height) * scale).ceil() as u32).clamp(1, edge),
    )
}

/// A handle to a live image.
///
/// `NonZeroU32` and not a plain `u32` because layer 0 is the first slot handed
/// out, and a handle of 0 from a caller that has no image would name a **valid**
/// slot: a `Chrome` built before any image arrived would draw whatever the last
/// image released into slot 0 was. There is no `Default` for this type for the
/// same reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ImageId(NonZeroU32);

impl ImageId {
    /// A slot index as a handle, or `None` for the one index that cannot be one.
    ///
    /// `u32::MAX` slots would be 4 billion live images, so this cannot happen in
    /// a running program — but `slot + 1` on it **panics in debug**, and a
    /// function that panics on a value it declares unreachable is a function
    /// whose claim is untested. `checked_add` is one line.
    ///
    /// ## Why it is public
    ///
    /// The only invariant this type carries is "non-zero", and it is enforced
    /// structurally by `NonZeroU32`. A handle for a slot **nobody filled** is
    /// therefore constructible on purpose, and it is harmless: `Renderer` filters
    /// every `ImageQuad` through `ImageStore::bind_group(..)`, so a fabricated id
    /// draws **nothing** rather than the wrong pixels. That is what makes it safe
    /// for a test in another crate to make an identifier — a test that had to
    /// open a GPU device to obtain one would be testing the driver instead of
    /// the decision, and would be skipped on every machine without a GPU.
    pub fn from_slot(slot: u32) -> Option<ImageId> {
        slot.checked_add(1).and_then(NonZeroU32::new).map(ImageId)
    }

    /// The slot index, for the store's own tables. Zero-based, unlike the handle.
    pub fn slot(self) -> usize {
        (self.0.get() - 1) as usize
    }
}

/// One image on the GPU: its texture, its view, and the bind group that draws
/// it.
///
/// The `texture` and `view` fields are never read by the draw path — wgpu drops
/// a texture when its **last** handle goes, so holding them here is what keeps
/// the bytes alive for as long as the slot is occupied. They are exposed by
/// [`ImageStore::texture`] and [`ImageStore::view`] rather than prefixed with an
/// underscore so that the linter cannot report them as dead and a reader cannot
/// "clean them up" and lose the image.
struct Slot {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
    width: u32,
    height: u32,
    /// What the caller asked for, before any scaling — a hover tooltip shows the
    /// real dimensions, not the uploaded ones.
    source_width: u32,
    source_height: u32,
}

/// What the store knows about the GPU side, for `emt diagnostics` and for a
/// test that asks where the bytes went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StoreStats {
    pub live: u32,
    pub bytes_live: u64,
    pub peak_bytes: u64,
}

/// The images, on the GPU.
///
/// ## One texture per image
///
/// An image pass costs one draw call per image because each image has its own
/// texture.
///
/// The alternative — one `Texture2dArray` with a layer per image — makes the
/// whole batch one draw call, and it was written first. It is worse here for
/// two measured reasons, and the reasons are the design:
///
/// 1. A per-image texture costs what the image costs: a 100 × 50 logo is 20 kB.
/// 2. **The array is allocated whole.** wgpu has no partial array allocation, so
///    the first image pays the full 256 MiB. Per-image textures grow by exactly
///    the image.
///
/// What is given up: with 16 images on one screen the frame is 16 draws instead
/// of 4.
///
/// ## The two bounds
///
/// The byte bound is checked before the texture is created, because a texture
/// that is refused after creation has already been paid for.
pub struct ImageStore {
    device: wgpu::Device,
    queue: wgpu::Queue,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// The renderer's `Globals` uniform, cloned as a **handle**.
    ///
    /// A `wgpu::Buffer` is a reference-counted handle, so this does not allocate
    /// a second buffer and cannot go stale: the renderer writes the contents
    /// with a queue write and every bind group — the glyph passes' and each
    /// image's — sees the same bytes. Cloning it is what lets `put` build a bind
    /// group without the caller threading the buffer through every call.
    globals: wgpu::Buffer,
    slots: Vec<Option<Slot>>,
    free: Vec<u32>,
    limits: ImageLimits,
    stats: StoreStats,
}

impl ImageStore {
    /// The format every image texture uses.
    ///
    /// ## `Rgba8UnormSrgb`, because the bytes **are** sRGB
    ///
    /// An **icon** is sRGB (`resvg` renders into sRGB and `icons::tint_of` hands
    /// over an sRGB triple), and that is the case this format was chosen for and
    /// the one that was measured: `tests/icon_colour.rs` draws an icon through
    /// this store and reads its byte back.
    ///
    /// An **inline image** is **not** claimed here. The
    /// format says the bytes are sRGB, but [`decode`] writes `img.to_rgba8()`,
    /// which applies neither a PNG's `gAMA` nor its `iCCP` chunk — so a PNG
    /// whose chunks say something other than "these bytes are sRGB" would be
    /// read as sRGB. No test in the tree measures an inline image's colour, so
    /// the claim stops at the icon.
    ///
    /// The **window's** surface is an sRGB one, and it encodes whatever the
    /// shader writes as it stores it.
    /// So an `Rgba8Unorm` texture — the format this was — is a texture the
    /// sampler reads as **linear** bytes that the surface then encodes: the
    /// transfer function is applied twice and every mid-tone is brightened.
    ///
    /// That was measured, not argued, before this line changed
    /// (`tests/icon_colour.rs`): an icon of `[182, 108, 44]` drawn into an
    /// `Rgba8UnormSrgb` target read back as `[220, 174, 115]`. With the texture
    /// sRGB-tagged the sampler decodes the byte to linear and the surface encodes
    /// it back, and the pixel is the icon's own byte again.
    ///
    /// The **mathematical** round trip is exact at all 256 bytes:
    /// `emuterra_session::colour`'s own test pins `linear_to_srgb(srgb_to_linear(b))
    /// == b` for every byte. The adapter's hardware conversion is not that `f32`
    /// function, and this is not claimed here: the measured icon read back
    /// byte-for-byte, while the adapter's *decode* into the linear target was one
    /// unit from the function's answer at `182` (`120` against `119`), which is
    /// why that test's bound is 1.
    ///
    /// ## The linear offscreen target is not an argument against it
    ///
    /// `device::offscreen_target` is `Rgba8Unorm`, and that is the right target
    /// for a **comparison** with the CPU path's linear framebuffer: an sRGB
    /// texture sampled into it holds the icon's linear value, and the CPU path
    /// converts the same bytes with the same transfer function. The target is a
    /// test's choice; the bytes' colour space is not.
    pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

    /// `globals` is the renderer's uniform buffer, which this crate's
    /// `Renderer` creates before the store. See the field for why the handle is
    /// cloned rather than the bytes copied.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        globals: &wgpu::Buffer,
        limits: ImageLimits,
    ) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("image bind group"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("image sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        ImageStore {
            device: device.clone(),
            queue: queue.clone(),
            globals: globals.clone(),
            layout,
            sampler,
            slots: Vec::new(),
            free: Vec::new(),
            limits,
            stats: StoreStats::default(),
        }
    }

    /// Upload a decoded image, or say why it was refused.
    pub fn put(&mut self, img: &DecodedImage) -> Result<ImageId, ImageError> {
        if self.stats.live >= self.limits.max_concurrent {
            return Err(ImageError::Capacity {
                live: self.stats.live,
                limit: self.limits.max_concurrent,
            });
        }
        // An image larger than the whole budget is refused here, and the texture
        // is **not** created first: `create_texture` allocates, and an allocation
        // that is then refused has already been paid for.
        let bytes = u64::from(img.width) * u64::from(img.height) * 4;
        let budget = self.limits.max_memory_mb.saturating_mul(1024 * 1024);
        if self.stats.bytes_live.saturating_add(bytes) > budget {
            // `div_ceil`, not `/ (1024 * 1024) + 1`: that arithmetic reports **5** MiB
            // for an image that is exactly 4 MiB, and a message that overstates the
            // size of the thing the user is being asked about is worse than no
            // message. It was written the wrong way first and the test caught it.
            return Err(ImageError::Memory {
                need_bytes: bytes,
                live_bytes: self.stats.bytes_live,
                limit_mb: self.limits.max_memory_mb,
            });
        }
        let slot = match self.free.pop() {
            Some(s) => s,
            None => {
                let s = self.slots.len() as u32;
                self.slots.push(None);
                s
            }
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("inline image"),
            size: wgpu::Extent3d {
                width: img.width,
                height: img.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: Self::FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &img.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(img.width * 4),
                rows_per_image: Some(img.height),
            },
            wgpu::Extent3d {
                width: img.width,
                height: img.height,
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("image bind group"),
            layout: &self.layout,
            entries: &[
                // The **same** buffer the glyph passes bind, so one write of
                // `Globals` per frame reaches every image as well.
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.globals.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        self.slots[slot as usize] = Some(Slot {
            texture,
            view,
            bind_group,
            width: img.width,
            height: img.height,
            source_width: img.width,
            source_height: img.height,
        });
        self.stats.live += 1;
        self.stats.bytes_live += bytes;
        self.stats.peak_bytes = self.stats.peak_bytes.max(self.stats.bytes_live);
        Ok(ImageId::from_slot(slot).expect("a slot index plus one is never zero"))
    }

    /// Drop an image. The slot is reused, so a later `put` gets the same number.
    ///
    /// Unknown and already-released handles are **ignored**, not fatal: a
    /// release arrives from a `Drop` or from a resize that already dropped
    /// everything, and a panic there would take the window down over a stale
    /// number.
    pub fn release(&mut self, id: ImageId) {
        let slot = id.slot();
        if let Some(Some(s)) = self.slots.get_mut(slot) {
            let bytes = u64::from(s.width) * u64::from(s.height) * 4;
            self.stats.bytes_live = self.stats.bytes_live.saturating_sub(bytes);
            self.stats.live = self.stats.live.saturating_sub(1);
            self.slots[slot] = None;
            self.free.push(slot as u32);
        }
    }

    /// Every live image, dropped.
    pub fn clear(&mut self) {
        let live: Vec<u32> = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.as_ref().map(|_| i as u32))
            .collect();
        for s in live {
            if let Some(id) = ImageId::from_slot(s) {
                self.release(id);
            }
        }
        self.free.clear();
        self.slots.clear();
    }

    /// The bind group for one image, for the renderer's image pass.
    pub fn bind_group(&self, id: ImageId) -> Option<&wgpu::BindGroup> {
        self.slots
            .get(id.slot())
            .and_then(|s| s.as_ref())
            .map(|s| &s.bind_group)
    }

    /// The texture, for the design's "Copy PNG" and "Save as…".
    ///
    /// Reading it back is a `copy_texture_to_buffer`, so what this returns is
    /// the GPU's copy — RGBA8, the format of [`Self::FORMAT`], not the PNG the
    /// server sent. An action that writes a `.png` must encode it itself; this is
    /// not a `Vec<u8>` of the original payload and pretending otherwise would
    /// write a 32-bit-per-pixel file with a JPEG's bytes and no header.
    pub fn texture(&self, id: ImageId) -> Option<&wgpu::Texture> {
        self.slots
            .get(id.slot())
            .and_then(|s| s.as_ref())
            .map(|s| &s.texture)
    }

    /// The texture view, for the same two actions and for a screenshot.
    pub fn view(&self, id: ImageId) -> Option<&wgpu::TextureView> {
        self.slots
            .get(id.slot())
            .and_then(|s| s.as_ref())
            .map(|s| &s.view)
    }

    /// The dimensions as they were decoded — what a tooltip shows.
    pub fn source_size(&self, id: ImageId) -> Option<(u32, u32)> {
        self.slots
            .get(id.slot())
            .and_then(|s| s.as_ref())
            .map(|s| (s.source_width, s.source_height))
    }

    pub fn stats(&self) -> StoreStats {
        self.stats
    }

    pub fn limits(&self) -> &ImageLimits {
        &self.limits
    }

    /// The bind group layout, for the renderer building the image pipeline.
    pub fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// The limits as the design's three image settings read them, for a
    /// message.
    pub fn memory_ceiling(&self) -> u64 {
        self.limits.max_memory_mb.saturating_mul(1024 * 1024)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The limits the schema's defaults produce — read through the schema, not
    /// written out, so a change to the defaults is a change here too.
    fn defaults() -> ImageLimits {
        ImageLimits::from_settings(&emuterra_session::Settings::default())
    }

    fn png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba(rgba));
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut out, ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn the_limits_come_from_the_schema_and_its_defaults() {
        let l = defaults();
        assert_eq!(l.max_decode_bytes, 16_777_216, "max_decode_bytes");
        assert_eq!(l.max_width_cols, 200, "max_width_cols");
        assert_eq!(l.max_memory_mb, 256, "max_memory_mb");
        assert_eq!(l.max_concurrent, 64, "max_concurrent");
        assert_eq!(l.max_pixels(), 67_108_864, "256 MiB / 4 B per pixel");
    }

    /// **The icon store's ceiling is the largest icon the window draws.**
    ///
    /// The edges come from `ui.toolbar_icon_px`, `ui.small_icon_px`, `ui.side_tab_icon_px`
    /// and `ui.tree_icon_px`, and which one is largest is a fact about the settings: since
    /// the toolbar's icon became 16 px the shipped defaults' largest is the **side tabs'
    /// and the tree's 18**, so a ceiling read from the toolbar's key alone would be 16 —
    /// and would refuse the strip's own icons the day `ImageStore::put` starts reading
    /// `max_width_cols`.
    ///
    /// The claim is the doc's, stated over the **settings** rather than over the function's
    /// arithmetic: for every icon size the window draws, the store's ceiling is at least
    /// that size and its byte limit at least that texture — at the shipped defaults and at
    /// a scale above 1.
    #[test]
    fn the_icon_store_s_ceiling_fits_the_largest_icon_the_window_draws() {
        for (scale, name) in [
            (None, "the shipped defaults"),
            (Some("1.5"), "ui.ui_scale = 1.5"),
            (Some("1.275"), "ui.ui_scale = 1.275"),
        ] {
            let mut s = emuterra_session::Settings::default();
            if let Some(scale) = scale {
                s.set("ui.ui_scale", scale)
                    .expect("ui.ui_scale accepts a scale");
            }
            let limits = ImageLimits::for_icons(&s);
            let ui_scale = s.get_num("ui.ui_scale").expect("ui.ui_scale is a number");
            for key in [
                "ui.toolbar_icon_px",
                "ui.small_icon_px",
                "ui.side_tab_icon_px",
                "ui.tree_icon_px",
            ] {
                let edge = (s.get_num(key).expect("an icon size is a number") * ui_scale).ceil();
                let edge = edge as u64;
                let bytes = edge * edge * 4;
                assert!(
                    u64::from(limits.max_width_cols) >= edge,
                    "{name}: `{key}` is drawn at {edge} px and the store's ceiling is {} px \
                     — an icon inside its own window would be refused",
                    limits.max_width_cols
                );
                assert!(
                    limits.max_decode_bytes >= bytes,
                    "{name}: `{key}`'s {edge} × {edge} texture is {bytes} B and \
                     `max_decode_bytes` is {} B",
                    limits.max_decode_bytes
                );
                assert!(
                    limits.max_memory_mb * 1024 * 1024
                        >= bytes * u64::from(ImageLimits::ICON_CAPACITY),
                    "{name}: {bytes} B per icon at {} slots is more than `max_memory_mb` = \
                     {} MiB",
                    ImageLimits::ICON_CAPACITY,
                    limits.max_memory_mb
                );
            }
        }
    }

    #[test]
    fn a_caller_without_settings_gets_no_limit_rather_than_no_limit_at_all() {
        // `ImageLimits` has no `Default`, on purpose: a default of 0 would make
        // every image illegal and one of "unlimited" would make the limits
        // optional. A caller with no settings has to write the absence out, and
        // `RenderMetrics::for_test` is the precedent for that shape in this
        // crate.
        let l = ImageLimits {
            max_decode_bytes: u64::MAX,
            max_width_cols: 0,
            max_memory_mb: u64::MAX,
            max_concurrent: u32::MAX,
        };
        assert_eq!(
            decode(&[], &l),
            Err(ImageError::Empty),
            "not even empty is allowed"
        );
        assert!(l.max_pixels() > u64::from(u32::MAX));
    }

    #[test]
    fn a_png_decodes_to_the_pixels_it_was_made_of() {
        let bytes = png(3, 2, [10, 20, 30, 255]);
        let got = decode(&bytes, &defaults()).unwrap();
        assert_eq!((got.width, got.height), (3, 2));
        assert_eq!(got.rgba.len(), 3 * 2 * 4);
        assert_eq!(got.pixel(0, 0), Some([10, 20, 30, 255]));
        assert_eq!(got.pixel(2, 1), Some([10, 20, 30, 255]));
        assert_eq!(got.pixel(3, 1), None, "x is out of range");
    }

    #[test]
    fn an_empty_payload_is_not_an_unsupported_format() {
        // The two send the user somewhere else: "the server sent nothing" and
        // "this build cannot read that format" are different sentences.
        assert_eq!(decode(&[], &defaults()), Err(ImageError::Empty));
        assert_ne!(
            ImageError::Empty.reason(),
            ImageError::Format(ImageFormat::Tiff).reason()
        );
    }

    #[test]
    fn a_payload_over_the_byte_limit_is_refused_before_anything_is_parsed() {
        let bytes = png(8, 8, [1, 2, 3, 4]);
        let l = ImageLimits {
            max_decode_bytes: (bytes.len() - 1) as u64,
            ..defaults()
        };
        assert_eq!(
            decode(&bytes, &l),
            Err(ImageError::Bytes {
                len: bytes.len(),
                limit: (bytes.len() - 1) as u64
            })
        );
        assert!(ImageError::Bytes {
            len: 100,
            limit: 10
        }
        .reason()
        .contains("100"));
    }

    #[test]
    fn the_pixel_ceiling_is_refused_by_the_header_alone_and_it_has_an_edge() {
        // The check has to be **before** the decode, or the decode is the thing
        // that runs out of memory. `max_memory_mb = 1` is 262 144 pixels, so
        // 512x512 sits exactly on the ceiling and 512x513 is one row over it.
        let l = ImageLimits {
            max_memory_mb: 1,
            ..defaults()
        };
        assert_eq!(l.max_pixels(), 512 * 512);
        assert_eq!(
            decode(&png(512, 512, [1, 1, 1, 255]), &l).map(|i| (i.width, i.height)),
            Ok((512, 512)),
            "the ceiling itself must be inside it"
        );
        assert_eq!(
            decode(&png(512, 513, [1, 1, 1, 255]), &l),
            Err(ImageError::Pixels {
                width: 512,
                height: 513,
                limit: 512 * 512
            })
        );
    }

    #[test]
    fn the_pixel_ceiling_is_the_memory_ceiling_over_four() {
        // Stated as its own test because the reasoning is the whole anti-DoS
        // story: with `max_memory_mb = 1` a single image may not exceed 262 144
        // pixels, and that number came from a key the user can write.
        let l = ImageLimits {
            max_memory_mb: 1,
            ..defaults()
        };
        assert_eq!(l.max_pixels(), 262_144);
        assert_eq!(
            ImageLimits {
                max_memory_mb: 256,
                ..defaults()
            }
            .max_pixels(),
            256 * 1024 * 1024 / 4
        );
    }

    #[test]
    fn a_format_this_build_does_not_carry_is_named_in_the_reason() {
        // A GIF's header, without a valid body: it must be refused as a
        // **format**, not as a decode failure, so the reason can name the
        // format.
        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&[4, 0, 4, 0, 0, 0, 0]);
        assert_eq!(
            decode(&gif, &defaults()),
            Err(ImageError::Format(ImageFormat::Gif))
        );
        assert!(ImageError::Format(ImageFormat::Gif)
            .reason()
            .contains("Gif"));
    }

    #[test]
    fn bytes_that_claim_to_be_a_png_and_are_not_are_a_decode_error() {
        // The signature and nothing else. `guess_format` says Png — so the
        // refusal has to come from the header read, and it must be a **decode**
        // error with the format named separately: "this build cannot read Png"
        // would be a lie and send the user looking for a setting.
        let mut broken = b"\x89PNG\r\n\x1a\n".to_vec();
        broken.extend_from_slice(&[0x5a; 12]);
        match decode(&broken, &defaults()) {
            Err(ImageError::Decode(m)) => assert!(!m.is_empty(), "a reason with no text"),
            other => panic!("expected a decode error, got {other:?}"),
        }
    }

    #[test]
    fn jpeg_decodes_too() {
        let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 10, 10, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut out, ImageFormat::Jpeg)
            .unwrap();
        let got = decode(&out.into_inner(), &defaults()).unwrap();
        assert_eq!((got.width, got.height), (4, 4));
        // JPEG is lossy, so the exact value is not asserted — the *shape* is.
        let p = got.pixel(1, 1).unwrap();
        assert!(p[0] > 150 && p[0] > p[1], "red stayed red-ish: {p:?}");
    }

    #[test]
    fn the_draw_size_keeps_the_aspect_ratio_and_never_becomes_zero() {
        // A 100x50 image in 10x20 cells: five columns, and half as many rows as
        // the aspect at a cell twice as tall as wide implies.
        assert_eq!(fits_in_cols(100, 50, 10.0, 20.0, 0), (10, 10));
        // A square image is as many rows as columns whatever the cell.
        assert_eq!(fits_in_cols(80, 80, 10.0, 10.0, 0), (8, 8));
        assert_eq!(fits_in_cols(80, 80, 10.0, 10.0, 0), (8, 8));
        // Over the limit: both axes come down by the same factor.
        assert_eq!(fits_in_cols(800, 400, 10.0, 10.0, 40), (40, 20));
        // Degenerate inputs do not divide by zero or vanish.
        assert_eq!(fits_in_cols(1, 1, 0.0, 0.0, 0), (1, 1));
        assert_eq!(fits_in_cols(0, 0, 10.0, 10.0, 0), (1, 1));
    }

    #[test]
    fn the_layer_edge_is_derived_from_the_two_limits_that_bound_it() {
        // The defaults: 256 MiB over 64 layers is 4 Mi per layer, 4 bytes per
        // pixel is 1 048 576 pixels per layer, and the edge of that square is
        // **1024**. An earlier version of this function forgot the square root
        // and returned 1 048 576 — a 4 TiB texture that no adapter can create,
        // so the store would have failed on the first image. That is what this
        // assertion is for, and it is written with the schema's own defaults so
        // it cannot drift away from them.
        assert_eq!(layer_edge(256, 64), 1024);
        // Halving the budget quarters the pixels per layer and halves the edge:
        // 64 MiB / 64 layers = 1 Mi = 262 144 px = 512². Rounded **down** to a
        // multiple of 8 it stays 512 (712 would exceed the ceiling it came from).
        assert_eq!(layer_edge(64, 64), 512);
        // One image gets the whole budget, which would be an 8192² layer — past
        // the 2048 the glyph atlas uses, so the edge is capped rather than
        // allowed to ask an adapter for a texture it will refuse.
        assert_eq!(layer_edge(256, 1), 2048);
        // Pathological pairs still yield a layer a pixel fits in.
        assert_eq!(layer_edge(0, u32::MAX), 64, "the floor");
        assert_eq!(layer_edge(u64::MAX, 1), 2048, "the cap");
        assert_eq!(layer_edge(256, 64) % 8, 0, "the edge is a multiple of 8");
    }

    #[test]
    fn an_uploaded_layer_is_fitted_and_never_enlarged() {
        assert_eq!(
            upload_size(10, 5, 1024),
            (10, 5),
            "small images keep their size"
        );
        assert_eq!(upload_size(4096, 2048, 1024), (1024, 512), "aspect kept");
        assert_eq!(
            upload_size(2048, 4096, 1024),
            (512, 1024),
            "the other way up"
        );
        assert_eq!(
            upload_size(100, 1, 64),
            (64, 1),
            "rounded up, never to zero"
        );
        assert_eq!(upload_size(0, 0, 1024), (1, 1));
    }

    #[test]
    fn an_image_id_is_never_slot_zero_when_it_is_not_there() {
        // `ImageId` is `NonZeroU32` on purpose: a `Default` of 0 would name a
        // valid slot, and a `Chrome` full of slot 0 would draw whatever the last
        // released image put there.
        assert_eq!(ImageId::from_slot(0).unwrap().slot(), 0);
        assert_eq!(ImageId::from_slot(1).unwrap().slot(), 1);
        assert_eq!(
            ImageId::from_slot(u32::MAX - 1).unwrap().slot(),
            u32::MAX as usize - 1
        );
        assert!(
            ImageId::from_slot(u32::MAX).is_none(),
            "the last slot would wrap the handle to zero, which is the invalid one"
        );
        assert!(ImageId::from_slot(1).unwrap() > ImageId::from_slot(0).unwrap());
    }

    #[test]
    fn every_reason_is_a_sentence_and_names_the_key_it_came_from() {
        let all = [
            ImageError::Empty,
            ImageError::Bytes { len: 5, limit: 4 },
            ImageError::Pixels {
                width: 2,
                height: 3,
                limit: 4,
            },
            ImageError::Format(ImageFormat::Png),
            ImageError::Decode("boom".into()),
            ImageError::WidthCols { cols: 9, limit: 8 },
            ImageError::Capacity { live: 2, limit: 2 },
        ];
        for e in &all {
            let r = e.reason();
            assert!(!r.is_empty(), "{e:?} has an empty reason");
            assert_eq!(r, e.to_string(), "Display and reason() disagree");
        }
        // Two of the seven name the setting a user can change, and naming it is
        // the difference between "it did not work" and "change this".
        assert!(all[1].reason().contains("images.max_decode_bytes"));
        assert!(all[5].reason().contains("images.max_width_cols"));
        assert!(all[6].reason().contains("images.max_concurrent"));
    }
}
