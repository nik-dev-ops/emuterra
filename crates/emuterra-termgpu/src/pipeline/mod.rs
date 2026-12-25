//! The renderer: instanced quads, one draw call per pass, and the batch builder
//! that turns a termcore `Snapshot` into instance data.
//!
//! ## The contract
//!
//! **1–3 draw calls per screen**, regardless of how many cells are on it. That
//! is the whole reason this uses instancing instead of one draw per cell.
//! [`RenderStats::draw_calls`] is returned so a test can *assert* the property:
//! a per-cell regression makes the draw count explode and fails, instead of
//! merely getting slower.
//!
//! ## The passes
//!
//! 0. background — solid quads for cells whose bg differs from the theme;
//! 1. text — quads from the glyph atlas;
//! 2. cursor — the rectangles the window hands over with
//!    [`Renderer::set_cursor_rects`]; one whole cell until it says otherwise.
//!
//! A cell whose background equals the theme background contributes no
//! background quad; that is why pass 0 is usually empty and the whole screen
//! still costs one clear.

use std::borrow::Cow;

use emuterra_termcore::syntax::Span;
use emuterra_termcore::{CellWidth, Snapshot};
use wgpu::util::DeviceExt;

use crate::atlas::{Atlas, GlyphKey};
use crate::image::{ImageId, ImageLimits, ImageStore};
use crate::metrics::RenderMetrics;
use crate::theme;

mod chrome;
mod grid;
mod render;
mod shaders;
pub use self::chrome::*;
pub use self::shaders::*;

/// What one frame cost. The numbers are the contract.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderStats {
    /// One per pass that had work. Bounded by 3 by construction.
    pub draw_calls: u32,
    /// How many glyph quads were submitted.
    pub glyphs: u32,
}

/// The uniform every draw shares.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    cell_width: f32,
    cell_height: f32,
    atlas_dim: f32,
    cols: f32,
    rows: f32,
    /// The window size in pixels, and the divisor for NDC.
    ///
    /// Previously the divisor was `cell_width * cols`, which is only the window
    /// size while the grid fills the window. With a sidebar it is not, and the
    /// terminal would be stretched across everything.
    view_w: f32,
    view_h: f32,
    /// How far a cell's top leans right for italic, in **cells**.
    ///
    /// **Last, and the order matters**: this struct and the WGSL `Globals` must have
    /// the same fields in the same order or the shader reads a different number from
    /// the one that was written.
    ///
    /// ## Eight `f32`s is 32 bytes and needs **no** padding
    ///
    /// It is **eight** floats: 32 bytes, already a multiple of the 16 a uniform struct
    /// is rounded to. Padding it would make the host 44 bytes and **introduce** a
    /// mismatch with the shader.
    ///
    /// `globals_is_32_bytes` holds the number, so that it is in a test rather than only in
    /// prose.
    ///
    /// A **ninth** float would need three more to reach 48. That is the case the
    /// padding field exists for, and it is added when there is a ninth — with the test
    /// changed in the same change, which is the only way the two stay together.
    italic_slant: f32,
}

/// One instance of a quad: position and size in **cells**, atlas UVs in 0..1,
/// colour linear RGBA, and a flags vector.
///
/// ## Why whole `vec4`s and never a `f32` plus padding
///
/// wgpu takes `Float32x4` attributes per instance and the stride is the size of the
/// struct, so any field count that is not a multiple of four `f32`s makes a stride
/// that is not a multiple of 16 — not the alignment a `vec4` attribute needs, and the
/// driver rejects it rather than padding for us. That is the whole constraint, and it
/// is why the rounded-corner work added **two** `vec4`s and not the two `f32`s it
/// wanted.
///
/// It is also why the flags got their own vector back in M1 with three free slots: a
/// spare whole vector is where the next attribute arrives without a second vertex
/// layout. Two of those three slots are now spoken for (`shape`, `border_color`) and
/// one is still free. `an_instance_is_96_bytes` is what holds the rule.
///
/// ## Why `Glyph` and `solid` instead of literals
///
/// Every field must be given at every construction site, and a literal that forgets
/// the flags draws a glyph that ignores them — silently, because it still looks like
/// a glyph. Two constructors mean the compiler finds every site, and a new flag is a
/// change to two functions rather than to a dozen literals.
///
/// ## The last two vectors are the **shape**, and only the chrome-rect path sets them
///
/// `shape` is `(radius_px, border_px, w_px, h_px)` and `border_color` is the border's
/// RGBA; both are zero on every glyph, every cell background and every image, which
/// is what the shader's `shape.x <= 0.0 && shape.y <= 0.0` early return tests. The
/// image pass shares this struct and this stride but its shader declares only
/// locations 0–2, so the two extra vectors are simply not read there.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Instance {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    flags: [f32; 4],
    /// `(radius, border, w_px, h_px)` — zero except on a chrome rect that asked for a
    /// rounded corner. `w_px`/`h_px` are in **physical pixels** because the rounding
    /// and the border are measured in pixels and the instance carries cells.
    shape: [f32; 4],
    /// The border's RGBA. Read only when `shape.y > 0.0`.
    border_color: [f32; 4],
}

impl Instance {
    /// A quad that samples the glyph atlas.
    const fn glyph(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        uv: [f32; 4],
        rgba: [f32; 4],
        flags: GlyphFlags,
    ) -> Self {
        Self::shaped(x, y, w, h, uv, rgba, flags, [0.0; 4], [0.0; 4])
    }

    /// A quad that draws a **solid** rectangle: no atlas, just the colour.
    ///
    /// Zero UVs are what the shader tests for, so this cannot be confused with a
    /// glyph that happens to be at the atlas origin — which is a real hazard, because
    /// `uv_rect.z == 0 && uv_rect.w == 0` is the test and a glyph's `u1`/`v1` are
    /// never both zero.
    const fn solid(x: f32, y: f32, w: f32, h: f32, rgba: [f32; 4]) -> Self {
        Self::glyph(x, y, w, h, [0.0; 4], rgba, GlyphFlags::NONE)
    }

    /// A solid quad with a **rounded corner** and a **border**.
    ///
    /// The only constructor that passes a non-zero `shape`, and the reason it is a
    /// function rather than a literal at the chrome-rect site is the same as the other
    /// two: a literal that forgot `shape` would draw a square and nothing would say so.
    ///
    /// Nine arguments, which is clippy's limit plus two. The alternative — a `Shape`
    /// struct — would put a two-field wrapper between the caller and two `f32`s it
    /// would have to build anyway, and the whole point of `shaped` is that the one
    /// caller that uses it says all of it on one line.
    #[allow(
        clippy::too_many_arguments,
        reason = "nine arguments is clippy's limit plus two, and a `Shape` struct would wrap two `f32`s the one caller builds anyway"
    )]
    const fn shaped(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        uv: [f32; 4],
        rgba: [f32; 4],
        flags: GlyphFlags,
        shape: [f32; 4],
        border_color: [f32; 4],
    ) -> Self {
        Self {
            x,
            y,
            w,
            h,
            u0: uv[0],
            v0: uv[1],
            u1: uv[2],
            v1: uv[3],
            r: rgba[0],
            g: rgba[1],
            b: rgba[2],
            a: rgba[3],
            flags: flags.bits(),
            shape,
            border_color,
        }
    }
}

/// What a glyph instance asks the vertex stage to do beyond drawing.
///
/// ## Bit 0 is the italic shear, and the others are **reserved**
///
/// Reserved rather than guessed: a bit nobody sets is free to be defined later, and a
/// bit defined now on a hunch is a bit the shader has to carry forever. Each is
/// checked against the shader's use of `flags` by a test, so a flag cannot be set
/// without the shader consuming it — which is exactly the class of defect this whole
/// slice is about.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct GlyphFlags(u32);

impl GlyphFlags {
    const NONE: GlyphFlags = GlyphFlags(0);
    /// Shear the quad: the top leans right, the bottom leans left.
    const ITALIC: GlyphFlags = GlyphFlags(1);

    const fn bits(self) -> [f32; 4] {
        [self.0 as f32, 0.0, 0.0, 0.0]
    }

    /// Whether the italic bit is set.
    ///
    /// The **encoding** is `flags.x >= 1.0` on the shader's side, so the question
    /// "is this flag's bit set" is answered the same way here rather than by comparing
    /// the float: `1.0` as an `f32` is exact, and the pair agreeing is what a test
    /// checks. It is used only by the test that pins the encoding, which is why it is
    /// `#[cfg(test)]` rather than dead code the linter has to be told about — a
    /// `#[allow(dead_code)]` on a public-shaped method would hide the day a second
    /// caller needs it.
    #[cfg(test)]
    const fn italic(self) -> bool {
        self.0 & Self::ITALIC.0 != 0
    }
}

/// Owns the GPU resources and turns snapshots into draw calls.
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    globals_buf: wgpu::Buffer,
    atlas: Atlas,
    atlas_texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    bg: Vec<Instance>,
    text: Vec<Instance>,
    cursor: Vec<Instance>,
    /// The **overlay layers** of the chrome, in the order they are drawn.
    ///
    /// Each layer is drawn completely — its rectangles, then its icons, then its
    /// labels — before the next one starts, and all of them after the base
    /// layer's batches. This is what makes a drop-down, a context menu, a panel
    /// or a tooltip cover the window it floats above **completely**: the base
    /// layer's labels are drawn before the first overlay's rectangles, so they
    /// cannot come back through the panel's plate.
    ///
    /// Empty for a chrome with no layers, which is every frame of a window with
    /// nothing floating above it.
    chrome_layers: Vec<LayerBatch>,
    /// What **this** frame carries — the grid's cells and the pixels it may
    /// write.
    ///
    /// `None` for an ordinary frame: the whole surface is cleared and the
    /// whole grid is drawn. A **partial** frame — the frame the caret's
    /// blink asks for — sets it, and the pass then writes inside its pixels
    /// and nowhere else.
    frame_clip: Option<FrameClip>,
    /// The rectangles the cursor pass draws **inside the cursor's cell**, in
    /// pixels relative to its top-left. Empty means the caret is in its off blink
    /// phase.
    ///
    /// Starts as one whole cell and not as "nothing", and the reason is the tests:
    /// `tests/chrome.rs`, `tests/attributes.rs`, `tests/glyph_shape.rs` and
    /// `tests/rounded.rs` all park the cursor out of the way with the note "the
    /// cursor is drawn as a filled cell", and a renderer whose default was *no*
    /// cursor would make every one of them measure a fixture it thinks it is not
    /// measuring. The window overwrites it on every frame with
    /// `emuterra_ui::cursor::cursor_rects`'s answer.
    cursor_rects: Vec<(f32, f32, f32, f32)>,
    metrics: RenderMetrics,
    /// The bind group layout, kept so a font-size change can build a **new** bind group
    /// against the same pipeline. Without it a zoom would have to rebuild the whole renderer,
    /// which means a new device and a new window — for a wheel notch.
    bind_group_layout: wgpu::BindGroupLayout,
    /// The atlas's texture view, for the same reason.
    atlas_view: wgpu::TextureView,
    /// The faces glyphs are rasterised from, indexed by [`FaceId`].
    ///
    /// A `Vec` rather than four named fields because the index **is** the key: the
    /// cache stores a `u32` and the draw path must be able to reach the face from
    /// a label or a cell without a match.
    faces: Vec<fontdue::Font>,
    /// Whether slot 1 is a **real** bold face rather than a copy of slot 0.
    ///
    /// The switch that decides between drawing a bold face and drawing the glyph
    /// twice a fraction of a pixel apart. Read it instead of comparing faces,
    /// because two clones compare equal and that would silently disable the
    /// synthetic weight.
    bold_face: bool,
    /// The per-glyph fallback chain for the terminal faces.
    fallback: crate::fallback::Fallback,
    /// The ligature shapers, present only when `terminal.font_ligatures` is on.
    ///
    /// `None` is the shipped default and the behaviour that existed before the
    /// feature: every cell is drawn per character. `Some` shapes each run of
    /// like-looking cells and draws the shaped glyphs by index.
    ligatures: Option<crate::shaper::Ligatures>,
    /// The terminal faces' bytes, kept so [`Self::set_ligatures_enabled`] can
    /// build the shapers when the setting turns on (and drop them when it turns
    /// off). The layout tables are parsed only then.
    ligature_bytes: (Vec<u8>, Option<Vec<u8>>),
    /// Where each glyph's ink sits relative to its origin: `(xmin, ymin, height)`.
    ///
    /// A cached glyph skips `rasterize`, so without this the placement would only
    /// be correct for the glyphs drawn on the frame they were first seen — and the
    /// rest of the screen would be placed differently.
    offsets: std::collections::HashMap<GlyphKey, Placement>,
    /// A **field of the renderer** and not of the caller because the textures,
    /// their bind groups and the pipeline that draws them have to agree, and
    /// three of those are already here.
    images: ImageStore,
    /// The image pass's pipeline, built from [`ImageStore::layout`].
    image_pipeline: wgpu::RenderPipeline,
    /// The chrome's icons. A **second** store, not a second list in [`Self::images`],
    /// and the reason is not tidiness:
    ///
    /// * Clearing it would take the icons with it, and the window would re-rasterise
    ///   thirteen SVGs on the next frame — which is the one cost per-frame work this
    ///   cache exists to avoid;
    /// * the two have different **lifetimes** (a session's image lives as long as its
    ///   pane; an icon lives as long as the theme) and different **limits**.
    ///
    /// They do share one bind-group layout and therefore one pipeline, which is the
    /// property that makes them two stores and not two draw paths.
    icon_store: ImageStore,
    /// The icon instances for the frame being built, each with the texture it samples.
    ///
    /// A field and not a local because the draw path runs after `build_chrome`, exactly
    /// like `bg`, `text` and `cursor`. The two halves are **one struct** and not two
    /// vectors: an instance with no `ImageId` cannot be drawn and an `ImageId` with no
    /// instance has nothing to draw, so keeping them apart would be a list that can
    /// disagree with itself.
    icons: Vec<IconDraw>,

    /// Syntax spans **for the frame being built**, one entry per grid in the
    /// frame's list. Empty means no highlighting.
    ///
    /// ## Why a field and not a parameter on every `render*`
    ///
    /// Because the alternative was measured against the call sites: The public
    /// entry points are [`Renderer::render_chrome_with_syntax`] and
    /// [`Renderer::render_chrome_two_grids_with_syntax`], which **set the field
    /// for the duration of one draw and clear it afterwards** — so the state
    /// cannot leak into the next frame and a renderer that was never given spans
    /// behaves exactly as before.
    syntax: Vec<Vec<Vec<Span>>>,

    /// **Cell overrides** for the frame being built, one list per grid in the
    /// frame's list.
    ///
    /// ## Why a field and not a parameter on every `render*`
    ///
    /// The same reason as [`Self::syntax`], and the same measurement: `render`,
    /// `render_chrome`, `render_damaged`, `render_chrome_damaged` and
    /// `render_chrome_two_grids` have **25 call sites**, and a parameter would
    /// have to be threaded through all five signatures for a feature the window
    /// does not read yet. The public entry points are
    /// [`Renderer::render_with_overlays`],
    /// [`Renderer::render_chrome_with_overlays`] and
    /// [`Renderer::render_chrome_two_grids_with_overrides`], which **set the
    /// field for the duration of one draw and clear it afterwards** — so a
    /// highlight cannot outlive its frame, and a renderer that was never given
    /// one behaves exactly as before.
    ///
    /// ## The list is sorted by the renderer
    ///
    /// The draw loop reads the overrides with a **forward cursor**, the way it
    /// reads the syntax spans: the rows are walked in order and the columns are
    /// walked in order, so the overrides of a row are a contiguous run of a
    /// list sorted by `(row, start)`. The public doors sort the list they are
    /// given, so a caller may pass the overrides in any order and cannot make
    /// the cursor read the wrong row.
    highlights: Vec<Vec<CellHighlight>>,
}

/// One icon, ready to draw: its instance in cells and the texture it samples.
struct IconDraw {
    instance: Instance,
    id: crate::image::ImageId,
}

/// One **overlay layer**'s three instance batches.
///
/// The base layer is not one of these: its rectangles go into the frame's
/// background batch and its labels into the frame's text batch, because the
/// grid's own cells live in those two batches and the terminal's well — a
/// chrome rectangle — has to be under the grid's glyphs. An overlay layer is
/// over the grid by definition, so it has batches of its own.
#[derive(Default)]
struct LayerBatch {
    bg: Vec<Instance>,
    text: Vec<Instance>,
    icons: Vec<IconDraw>,
}

/// A glyph and where its ink belongs.
struct Placed {
    /// Where it is in the atlas.
    rect: crate::atlas::AtlasRect,
    /// The left side bearing, in pixels from the pen position.
    xmin: i32,
    /// The bottom of the ink relative to the baseline; negative for a descender.
    ymin: i32,
    /// The height of the ink, in pixels.
    height: i32,
    /// How far the pen moves after this glyph, in pixels.
    ///
    /// The grid does not need it — a cell is a cell — but chrome text is drawn
    /// with a pen rather than on a grid, so it needs the advance. It is
    /// `fontdue`'s own per-glyph `advance_width`, cached with the rest of the
    /// placement metrics so a cached glyph is as usable as a fresh one.
    advance: f32,
}

/// One atlas entry, as a caller that is **checking** the cache rather than drawing with it
/// sees it.
///
/// ## Why this type exists
///
/// `Placement` is private on purpose — nothing outside this module draws with it — and a
/// check of "was this glyph rasterised at the size I am now drawing it" needs two of its four
/// numbers and one number that is not in it at all: the **size the entry was stored under**.
/// That is a [`GlyphKey`] field, and the only way to read it is to ask the cache what it
/// holds. So the two questions are answered by two accessors below, and this is what they
/// return.
///
/// The whole reason it is needed: `--zoom-verify` used to decide "were the glyphs
/// re-rasterised?" by counting **pixels**, and the count cannot answer it — a bitmap stretched
/// into a bigger cell covers *more* of it than one re-rasterised at the new size, so the
/// defect scored **higher** than the correct behaviour and the check passed it. The cache can
/// answer it exactly, with nothing fitted to a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtlasEntry {
    /// The size the entry was rasterised at, in **quarter pixels** — the same unit and the
    /// same rounding as `GlyphKey::size`, which is what makes it comparable.
    pub size_q: u16,
    /// The bitmap's height in whole pixels, as rasterised. This is the number that **grows**
    /// when the font is rasterised again at a bigger size, and the one that does not move at
    /// all when an old bitmap is handed back.
    pub height_px: i32,
}

/// Everything needed to put a glyph on the screen, cached per [`GlyphKey`].
///
/// One struct rather than a tuple because there are now four numbers and a
/// four-element tuple is read by counting commas.
#[derive(Clone, Copy)]
struct Placement {
    xmin: i32,
    ymin: i32,
    height: i32,
    advance: f32,
}

impl Renderer {
    /// Sets what **this** frame carries — the grid's cells and the pixels it
    /// may write.
    ///
    /// `None` for an ordinary frame, and the frame after a partial one is
    /// ordinary again: the clip is a property of the frame and not of the
    /// renderer, so it does not survive the frame that set it.
    pub fn set_frame_clip(&mut self, clip: Option<FrameClip>) {
        self.frame_clip = clip;
    }
    /// Build a renderer for one target `format` and one set of faces.
    ///
    /// [`Self::with_image_limits`] is the real constructor and this is the one
    /// call that picks the limits, so the numbers have exactly one source
    /// — `defaults.rs`, read through the schema, never transcribed here. A
    /// caller with its own `Settings` passes them.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        metrics: RenderMetrics,
        faces: Faces,
    ) -> Self {
        let limits = ImageLimits::from_settings(&emuterra_session::Settings::default());
        Self::with_image_limits(device, queue, format, metrics, faces, limits)
    }

    /// The renderer, with the caller's the design limits.
    pub fn with_image_limits(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        metrics: RenderMetrics,
        faces: Faces,
        image_limits: ImageLimits,
    ) -> Self {
        // The initial values are never used to draw: `render_chrome_damaged`
        // rewrites the whole struct before every frame. They still have to be
        // *sane*, because a uniform buffer holding a zero divisor produces NaN
        // NDC rather than nothing, and NaN on some drivers takes the whole frame
        // with it.
        let globals = Globals {
            cell_width: metrics.cell_width.max(1.0),
            cell_height: metrics.cell_height.max(1.0),
            atlas_dim: metrics.atlas_dim as f32,
            cols: 1.0,
            rows: 1.0,
            view_w: metrics.cell_width.max(1.0),
            view_h: metrics.cell_height.max(1.0),
            italic_slant: metrics.italic_slant.max(0.0),
        };
        let globals_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("globals"),
            contents: bytemuck::bytes_of(&globals),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let atlas = Atlas::new(metrics.atlas_dim);
        let atlas_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glyph atlas"),
            size: wgpu::Extent3d {
                width: metrics.atlas_dim,
                height: metrics.atlas_dim,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let atlas_view = atlas_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("atlas bind group"),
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

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("quad shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(SHADER)),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("quad layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("quad pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Instance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x4, // x, y, w, h
                        1 => Float32x4, // u0, v0, u1, v1
                        2 => Float32x4, // rgba
                        3 => Float32x4, // flags: bit 0 = italic
                        4 => Float32x4, // shape: radius, border, w_px, h_px
                        5 => Float32x4, // border rgba
                    ],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    // **Alpha blending is load-bearing, not decoration.** The
                    // glyph pass draws the atlas coverage in the fragment's alpha;
                    // without blending, alpha is discarded and every text quad
                    // paints its whole rectangle in the foreground colour. That
                    // is not a subtle bug: it renders "Hello" as a solid block.
                    // It was invisible to a pixel-count test (the count is the
                    // same, only the shape differs) and obvious the moment the
                    // window was actually looked at.
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("atlas bind group"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        // The store is created first because the **image pipeline's layout is
        // the store's**: the two have to agree on where the globals, the texture
        // and the sampler live, and a second hand-written layout here would be
        // one more place for them to disagree.
        let images = ImageStore::new(device, queue, &globals_buf, image_limits);
        // The chrome's icons: a second store over the **same** globals buffer and the
        // **same** bind-group layout, so the one image pipeline draws both.
        let icon_store = ImageStore::new(
            device,
            queue,
            &globals_buf,
            ImageLimits::for_icons(&emuterra_session::Settings::default()),
        );
        let image_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("image shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(IMAGE_SHADER)),
        });
        let image_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("image layout"),
                bind_group_layouts: &[Some(images.layout())],
                immediate_size: 0,
            });
        let image_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("image pipeline"),
            layout: Some(&image_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &image_shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Instance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x4, // x, y, w, h in cells
                        1 => Float32x4, // u0, v0, u1, v1
                        2 => Float32x4, // rgba
                    ],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &image_shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    // Alpha blending, for the same reason the glyph pass needs it
                    // and for one more: a PNG with transparency must show the text
                    // under it.
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let fallback = faces.fallback.clone();
        let (faces, bold_face, terminal_bytes, terminal_bold_bytes) = faces.into_parts();

        Self {
            device: device.clone(),
            queue: queue.clone(),
            format,
            pipeline,
            globals_buf,
            atlas,
            atlas_texture,
            atlas_view: atlas_view.clone(),
            bind_group,
            bind_group_layout,
            bg: Vec::new(),
            text: Vec::new(),
            cursor: Vec::new(),
            chrome_layers: Vec::new(),
            frame_clip: None,
            // One whole cell, and the reason is on the field.
            cursor_rects: vec![(0.0, 0.0, 1.0, 1.0)],
            metrics,
            faces,
            bold_face,
            fallback,
            ligatures: None,
            ligature_bytes: (terminal_bytes, terminal_bold_bytes),
            icons: Vec::new(),
            syntax: Vec::new(),
            highlights: Vec::new(),
            offsets: std::collections::HashMap::new(),
            images,
            icon_store,
            image_pipeline,
        }
    }

    /// Changes the font size at runtime.
    ///
    /// ## What has to be rebuilt, and why each piece
    ///
    /// * **the atlas** — it rasterises glyphs at the physical pixel size, so the old pixels are
    ///   the wrong shape for the new cell. Keeping it would draw every character **clipped**,
    ///   which looks like a rendering fault rather than a missed zoom.
    /// * **the atlas texture and bind group** — they hold the atlas's pixels, so a new atlas
    ///   needs both.
    /// * **the globals uniform** — it carries the cell size, which is what the vertex shader
    ///   divides by. A new cell with the old uniform is a window whose cells and glyphs
    ///   disagree by the zoom factor.
    ///
    /// The **pipeline** is *not* rebuilt: it has no font size in it, and rebuilding it would
    /// mean a new shader compile on every wheel notch.
    ///
    /// Returns whether anything changed, so a caller can skip the frame.
    pub fn set_font_size(&mut self, metrics: RenderMetrics) -> bool {
        if metrics.font_px() == self.metrics.font_px()
            && metrics.cell_width == self.metrics.cell_width
            && metrics.cell_height == self.metrics.cell_height
        {
            return false;
        }
        self.reset_atlas(metrics.atlas_dim);
        self.metrics = metrics;
        true
    }

    /// Takes new metrics **whatever** changed — a gamma, a slant, the atlas edge —
    /// and drops every cached glyph, so the next frame is rasterised with them.
    ///
    /// [`Self::set_font_size`] answers only a change of the cell, which is what a
    /// zoom is; a settings write may change a value that leaves the cell alone and
    /// still changes every glyph.
    pub fn replace_metrics(&mut self, metrics: RenderMetrics) {
        self.reset_atlas(metrics.atlas_dim);
        self.metrics = metrics;
    }

    /// Replaces **all** the faces (a new `terminal.font_family`), keeps the
    /// ligature switch where it was, and drops every cached glyph.
    pub fn set_faces(&mut self, faces: Faces) {
        self.fallback = faces.fallback.clone();
        let (faces, bold_face, terminal_bytes, terminal_bold_bytes) = faces.into_parts();
        self.faces = faces;
        self.bold_face = bold_face;
        self.ligature_bytes = (terminal_bytes, terminal_bold_bytes);
        if self.ligatures.is_some() {
            self.set_ligatures_enabled(true);
        }
        self.reset_atlas(self.metrics.atlas_dim);
    }

    /// Replaces the chrome's two faces (regular, strong) and rebuilds the glyph
    /// cache: every cached glyph of the old faces is dropped with a fresh atlas
    /// (the terminal's glyphs are re-rasterised on their next use too).
    pub fn set_ui_faces(&mut self, ui: fontdue::Font, ui_strong: fontdue::Font) {
        if self.faces.len() >= 4 {
            self.faces[2] = ui;
            self.faces[3] = ui_strong;
        }
        self.reset_atlas(self.metrics.atlas_dim);
    }

    /// A fresh atlas texture, bind group and offsets table of side `atlas_dim`.
    fn reset_atlas(&mut self, atlas_dim: u32) {
        let dim = atlas_dim.max(1);
        self.atlas = Atlas::new(dim);
        self.atlas_texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glyph atlas"),
            size: wgpu::Extent3d {
                width: dim,
                height: dim,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.atlas_view = self
            .atlas_texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("atlas bind group"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.globals_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&self.atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    // The same sampler as before: `Sampler` is not stored, so the **filtering
                    // and addressing** are spelled out again rather than read from a field
                    // that does not exist. One place, and it is here.
                    resource: wgpu::BindingResource::Sampler(&self.device.create_sampler(
                        &wgpu::SamplerDescriptor {
                            mag_filter: wgpu::FilterMode::Linear,
                            min_filter: wgpu::FilterMode::Linear,
                            ..Default::default()
                        },
                    )),
                },
            ],
        });
        // Every glyph offset is keyed by the size it was rasterised at, so they all have to
        // go — a stale entry would be looked up by a new size and miss, but a stale entry
        // with a *matching* key from an earlier zoom would be a glyph from two zooms ago.
        self.offsets.clear();
    }

    pub fn atlas(&self) -> &Atlas {
        &self.atlas
    }

    /// How many faces this renderer was built with — the terminal's regular and bold, then the
    /// chrome's regular and strong.
    ///
    /// A getter rather than a constant because the count is a property of the **faces this
    /// renderer has**: a third-party family with no bold keeps slot 1 pointed at slot 0, and a
    /// probe that walked four slots anyway would be walking faces this renderer does not have.
    pub fn faces_len(&self) -> u32 {
        self.faces.len() as u32
    }

    /// Every entry the cache holds for `c` in face `id`, **as stored**.
    ///
    /// ## Why a scan and not a lookup
    ///
    /// Because a lookup cannot answer the question. The question is *"does the cache hold this
    /// glyph at the size it was **stored** under?"*, and the cache is keyed by
    /// [`GlyphKey`] — so a lookup at the new size **hits** precisely in the case the check
    /// exists to catch: a key that cannot tell two sizes apart hands back an entry stored at
    /// the old one and the lookup says yes. The stored `size` is only visible by looking at
    /// the keys themselves.
    ///
    /// ## Why it is `Vec` and not one entry
    ///
    /// Because one atlas holds four faces and many sizes, so `c` legitimately has several
    /// entries at once and a caller that picked "the" one would be guessing. One allocation in
    /// a mode that runs once per CI job.
    pub fn atlas_entries_for(&self, id: FaceId, c: char) -> Vec<AtlasEntry> {
        let glyph = self.face(id).lookup_glyph_index(c);
        self.offsets
            .iter()
            // The **phase** is not part of this question: the entry is about the
            // size a glyph was rasterised at, and a glyph may have one entry per
            // phase. Filtering on the phase would make the answer empty on a
            // grid whose origin is not a whole pixel.
            .filter(|(k, _)| k.font == id.0 && k.glyph == glyph)
            .map(|(k, place)| AtlasEntry {
                size_q: k.size,
                height_px: place.height,
            })
            .collect()
    }

    /// The entry the renderer would use for `c` in face `id` at `px`, if it holds one.
    ///
    /// The same request the draw path makes, so a caller asking "what is on screen for this
    /// character?" gets the window's own answer rather than a re-derivation of it. `None`
    /// means the renderer would rasterise it now rather than read it back, and it is not an
    /// error.
    pub fn atlas_entry_at(&self, id: FaceId, c: char, px: f32) -> Option<AtlasEntry> {
        let glyph = self.face(id).lookup_glyph_index(c);
        let size = (px.max(0.0) * 4.0).round() as u16;
        // Any phase: the question is the **size**, and a glyph rasterised for a
        // fractional origin is held under a phase of its own.
        let (key, place) = self
            .offsets
            .iter()
            .find(|(k, _)| k.font == id.0 && k.glyph == glyph && k.size == size)?;
        Some(AtlasEntry {
            size_q: key.size,
            height_px: place.height,
        })
    }

    /// Every key the atlas holds, for a caller that wants to look at the cache.
    ///
    /// The **phase** is in the key, so this is also how a caller asks "how many
    /// variants of this glyph are there" — the question `terminal.subpixel_steps`
    /// bounds.
    pub fn atlas_keys(&self) -> Vec<crate::atlas::GlyphKey> {
        self.atlas.keys()
    }

    /// The metrics the window is drawing with.
    pub fn metrics(&self) -> RenderMetrics {
        self.metrics
    }

    /// The renderer at a different **scale**.
    ///
    /// ## What it does
    ///
    /// The cell is recomputed at the new scale, the atlas is emptied and the
    /// glyphs are rasterised again at the new cell height, and the uniform
    /// buffer is rewritten with the new cell size. That is the same work
    /// [`Self::set_font_size`] does, and it is the same call — a scale change
    /// **is** a size change as far as the renderer is concerned, and a second
    /// path would be a second answer to "what size are the glyphs".
    ///
    /// ## What it answers
    ///
    /// Whether anything changed. A scale that leaves the cell the same size
    /// (a 1.0 scale on a 1.0 display) changes nothing, and the atlas is left
    /// alone.
    pub fn set_scale(&mut self, scale: f32) -> bool {
        self.set_font_size(self.metrics.with_scale(scale))
    }

    /// The rectangles the cursor pass draws **inside the cursor's cell**, in
    /// pixels relative to that cell's top-left (`x, y, width, height`).
    ///
    /// ## Why the renderer does not know what a "shape" is
    ///
    /// `terminal.cursor_style` has four values, a blink phase and a hollow variant
    /// for an unfocused window, and all of it is decided in `emuterra_ui::cursor`.
    /// This crate cannot depend on that one.
    ///
    /// The alternative, an enum of shapes in this crate and a match in the cursor
    /// pass, would put the same four names in two crates and leave the blink
    /// phase — which is not a shape at all — with nowhere to live.
    ///
    /// An **empty** slice is the dark caret, and it is honoured: the pass pushes
    /// nothing rather than a quad in the background colour, so a blinking cursor
    /// costs one allocation and zero draws in its off phase.
    pub fn set_cursor_rects(&mut self, rects: &[(f32, f32, f32, f32)]) {
        self.cursor_rects.clear();
        self.cursor_rects.extend_from_slice(rects);
    }

    /// Turn ligature shaping on or off (`terminal.font_ligatures`).
    ///
    /// `Some` hands over the shapers built from the terminal faces' bytes; the
    /// draw path then shapes each run of like-looking cells. `None` is the
    /// shipped default: every cell is drawn per character, exactly as before.
    /// The shapers are built by the caller only when the setting is on, so the
    /// layout tables are parsed only then.
    pub fn set_ligatures(&mut self, ligatures: Option<crate::shaper::Ligatures>) {
        self.ligatures = ligatures;
    }

    /// Turn ligature shaping on or off from the `terminal.font_ligatures` value.
    ///
    /// On, the shapers are built from the terminal faces' bytes — this is where
    /// the `GSUB` tables are parsed, and it happens only when the setting is on.
    /// Off, they are dropped and every cell is drawn per character again.
    pub fn set_ligatures_enabled(&mut self, enabled: bool) {
        if !enabled {
            self.ligatures = None;
            return;
        }
        let (regular_bytes, bold_bytes) = &self.ligature_bytes;
        let Some(regular) = crate::shaper::LigShaper::new(regular_bytes.clone()) else {
            self.ligatures = None;
            return;
        };
        let bold = bold_bytes
            .as_ref()
            .and_then(|b| crate::shaper::LigShaper::new(b.clone()));
        self.ligatures = Some(crate::shaper::Ligatures { regular, bold });
    }

    /// What [`Renderer::set_cursor_rects`] was last given.
    pub fn cursor_rects(&self) -> &[(f32, f32, f32, f32)] {
        &self.cursor_rects
    }

    /// Uploads one icon into the **icon** store, or says why it was refused.
    ///
    /// ## Why this is a method and not `Renderer::images_mut()`
    ///
    /// A caller that reached the wrong one would put an icon in the store the session's
    /// inline images are cleared out of, and the symptom would be an icon that vanishes
    /// the moment a server sends a picture. One method with one name removes the choice.
    pub fn put_icon(
        &mut self,
        img: &crate::image::DecodedImage,
    ) -> Result<crate::image::ImageId, crate::image::ImageError> {
        self.icon_store.put(img)
    }

    /// Empties the icon store, releasing every texture and every handle in it.
    ///
    /// ## When this is called, and why it cannot be avoided
    ///
    /// On a **theme** change and on a **scale-factor** change. An icon's pixels carry the
    /// tint, so a new theme makes every cached texture wrong; and a scale change makes
    /// every cached texture the wrong size, which the window's `(use, px)` cache key
    /// cannot notice because a different `(use, px)` pair simply misses and rasterises
    /// again — into a store that already holds the old ones. Without this the store would
    /// fill to `max_concurrent` a few scale changes later and start **refusing** uploads,
    /// and a refused upload draws the label's initial on a plate for the rest of the
    /// session. That is a real failure and it is the reason this method exists rather
    /// than "the cache key is enough".
    pub fn clear_icons(&mut self) {
        self.icon_store.clear();
    }

    /// The icon store, for a caller that needs to ask about a handle.
    pub fn icons(&self) -> &crate::image::ImageStore {
        &self.icon_store
    }

    /// The atlas's edge in pixels — the texture is `dim × dim` R8.
    pub fn atlas_dim(&self) -> u32 {
        self.metrics.atlas_dim
    }

    /// The atlas texture's own size, in bytes: `dim²` for one R8 texture.
    pub fn atlas_texture_bytes(&self) -> u64 {
        let dim = u64::from(self.metrics.atlas_dim);
        dim * dim
    }

    /// Push the atlas coverage to the texture — **only the rows that changed**.
    ///
    /// ## Why this is not a whole-texture upload
    ///
    /// An earlier version uploaded the whole atlas **every frame**: 2048² R8 is
    /// 4 MiB, sixty times a second, for a window that is usually drawing the
    /// same twenty glyphs. Two things came out of that on a real GPU:
    ///
    /// * **232 MiB of dedicated GPU memory** — the driver's upload heap,
    ///   holding the staging copies of a hundred-odd frames' worth of atlas —
    ///   for a window whose whole surface is 2 MiB.
    /// * **a busy idle**: the copy is on the queue's thread, not the
    ///   renderer's, and it does not stop.
    ///
    /// So the atlas remembers the **band of rows** that changed
    /// ([`crate::atlas::Atlas::take_dirty_band`]) and only those rows are
    /// uploaded. A band is used rather than a rectangle because a texture
    /// copy's row length must keep the alignment the API wants, and a
    /// full-width row of the atlas already has it.
    ///
    /// **A frame that changed nothing uploads nothing**, which is the whole
    /// point: an idle window's atlas is unchanged and its upload is zero
    /// bytes.
    fn upload_atlas(&mut self) {
        let dim = self.metrics.atlas_dim.max(1);
        let Some((first, last)) = self.atlas.take_dirty_band() else {
            return;
        };
        let first = first.min(dim);
        let last = last.min(dim).max(first);
        if last <= first {
            return;
        }
        let row = dim as usize;
        let start = first as usize * row;
        let end = last as usize * row;
        let Some(pixels) = self.atlas.pixels().get(start..end) else {
            return;
        };
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.atlas_texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: first,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(dim),
                rows_per_image: Some(last - first),
            },
            wgpu::Extent3d {
                width: dim,
                height: last - first,
                depth_or_array_layers: 1,
            },
        );
    }

    /// Rasterise a glyph into the atlas if it is not there yet.
    ///
    /// Returns the atlas rectangle **and the offsets needed to place it**: the
    /// ink box is not the glyph. `fontdue` reports `xmin` (the left side bearing)
    /// and `ymin` (the bottom of the ink, relative to the baseline, negative for
    /// a descender), and without them every glyph has to be *guessed* into its
    /// cell — which is how a 7×3 hyphen came to fill a whole cell, and how a
    /// descender ends up sitting high.
    ///
    /// Cached on the key, because a cached glyph skips `rasterize` entirely and
    /// would otherwise have no metrics to place.
    fn glyph(&mut self, face: FaceId, key: &GlyphKey, c: char) -> Option<Placed> {
        self.glyph_sized(face, key, c, self.metrics.glyph_px())
    }

    /// [`Renderer::glyph`] at an explicit pixel size.
    ///
    /// ## Why the size cannot come from the metrics
    ///
    /// The terminal rasterises at `cell_height` because that is what a cell is.
    /// Chrome text — a menu label, a tab title, a row in the session tree — is
    /// smaller, and rasterising it at the cell height would draw it too large to
    /// fit the menu bar it belongs in. The size therefore has to be a parameter,
    /// **and the key has to carry it**: [`GlyphKey::size`] is in the key, so a
    /// glyph cached at one size can never be handed back for another.
    fn glyph_sized(&mut self, face: FaceId, key: &GlyphKey, c: char, px: f32) -> Option<Placed> {
        if let Some(placed) = self.cached_glyph(key) {
            return Some(placed);
        }
        if let Some(wide) = crate::fallback::split_braille_font(key.font) {
            let ascent = self
                .face(face)
                .horizontal_line_metrics(px)
                .map_or(px, |l| l.ascent);
            let (m, bitmap) = crate::fallback::braille(
                (key.glyph - 1) as u8,
                self.metrics.cell_width * if wide { 2.0 } else { 1.0 },
                self.metrics.cell_height,
                ascent,
            );
            return self.store_glyph(face, key, m, bitmap, true);
        }
        if let Some((fb, wide)) = crate::fallback::Fallback::split_key_font(key.font) {
            let (m, bitmap) =
                self.fallback
                    .rasterize(fb, key.glyph, px, self.metrics.cell_width, wide);
            return self.store_glyph(face, key, m, bitmap, false);
        }
        let (m, bitmap) = self.face(face).rasterize(c, px);
        self.store_glyph(face, key, m, bitmap, crate::coverage::is_rule(c))
    }

    /// [`Renderer::glyph_sized`] for a glyph already resolved **by index** — the
    /// ligature path, where shaping (not the character map) chose the glyph.
    ///
    /// The key carries the index itself, so a `.liga` part and the plain
    /// character it replaces can never share an atlas entry.
    fn glyph_indexed(&mut self, face: FaceId, gid: u16, px: f32, phase: u8) -> Option<Placed> {
        let key = GlyphKey {
            font: face.0,
            glyph: gid,
            subpixel: phase,
            size: (px.max(0.0) * 4.0).round() as u16,
            curve: 0,
        };
        if let Some(placed) = self.cached_glyph(&key) {
            return Some(placed);
        }
        let (m, bitmap) = self.face(face).rasterize_indexed(gid, px);
        // A ligature is a run of letters: it is never a rule, so the curve
        // reaches it exactly as it reaches the letters it is made of.
        self.store_glyph(face, &key, m, bitmap, false)
    }

    /// Place one rasterised glyph on the baseline and push its instance (and the
    /// synthetic-bold copy). Shared by the per-character and the ligature paths,
    /// so a `.liga` part is placed by the same rule as the character it replaces.
    ///
    /// The quad is the **glyph's own size**, positioned on the font's baseline —
    /// not the whole cell, and not centred. A `.liga` part whose ink reaches left
    /// over the previous cell does so through its own negative `xmin`, which this
    /// placement honours exactly.
    #[allow(
        clippy::too_many_arguments,
        reason = "the glyph, its cell origin, colour, attributes and the cell geometry are all needed to place one glyph; a struct would wrap values the one caller already has"
    )]
    fn push_text_glyph(
        &mut self,
        x: f32,
        y: f32,
        p: &Placed,
        fg: [f32; 4],
        attrs: emuterra_termcore::CellAttrs,
        cw: f32,
        chh: f32,
        ascent: Option<f32>,
    ) {
        if p.rect.w == 0 {
            return; // a space occupies no rectangle
        }
        let (left, top) = match ascent {
            // The font knows where its baseline is.
            Some(a) => (p.xmin as f32, a - (p.ymin + p.height) as f32),
            // No line metrics: centre the ink box rather than invent a baseline.
            None => ((cw - p.rect.w as f32) / 2.0, (chh - p.rect.h as f32) / 2.0),
        };
        // Snapped to a whole pixel (L2's origin rule): the glyph's own place
        // inside its cell, rounded so it is sampled on a texel, not smeared.
        let (left, top) = (left.round(), top.round());
        let metrics = self.metrics;
        let flags = if attrs.italic() && metrics.italic_slant > 0.0 {
            GlyphFlags::ITALIC
        } else {
            GlyphFlags::NONE
        };
        let dim = self.atlas.dim() as f32;
        let inst = Instance::glyph(
            x + left / cw,
            y + top / chh,
            p.rect.w as f32 / cw,
            p.rect.h as f32 / chh,
            [
                p.rect.x as f32 / dim,
                p.rect.y as f32 / dim,
                (p.rect.x + p.rect.w) as f32 / dim,
                (p.rect.y + p.rect.h) as f32 / dim,
            ],
            fg,
            flags,
        );
        self.text.push(inst);
        // **Synthetic bold**: the glyph a second time, a fraction of a pixel to
        // the right, in the same colour — only when there is no real bold face.
        if attrs.bold() && !self.bold_face && metrics.bold_offset > 0.0 {
            let mut bold = inst;
            bold.x += metrics.bold_offset / cw;
            self.text.push(bold);
        }
    }

    /// The ligature plan for one row: shape each run of like-looking cells and
    /// anchor every shaped glyph at its cluster's cell. `None` when shaping is
    /// off, so the row is drawn per character exactly as before.
    ///
    /// The run key uses the **resolved** colours — syntax and highlight overrides
    /// included — so a ligature never spans two cells that would be drawn
    /// differently, the same rule the per-cell colour pass applies. The caret's
    /// cell breaks a run, so a ligature never hides the caret.
    #[allow(
        clippy::too_many_arguments,
        reason = "the row, its syntax/highlight overrides and the resolved defaults are all needed to build the run keys; a struct would move the draw loop's own locals into a per-row wrapper"
    )]
    fn ligature_plan(
        &self,
        snap: &Snapshot,
        line: &emuterra_termcore::SnapshotLine,
        row: usize,
        row_spans: &[Span],
        highlights: &[CellHighlight],
        hl_at: usize,
        bg_default: [f32; 4],
        fg_default: [f32; 4],
        metrics: &RenderMetrics,
    ) -> Option<Vec<crate::ligature::CellShape>> {
        let ligs = self.ligatures.as_ref()?;
        let palette = &snap.palette;
        let mut lig_cells: Vec<crate::ligature::LigCell> = Vec::with_capacity(line.cells.len());
        let mut sp_at = 0usize;
        let mut h_next = hl_at;
        let mut h_active: Vec<usize> = Vec::new();
        for (col, cell) in line.cells.iter().enumerate() {
            let mut attrs = cell.attrs;
            while sp_at < row_spans.len() && row_spans[sp_at].end <= col {
                sp_at += 1;
            }
            let slot = row_spans
                .get(sp_at)
                .filter(|s| s.start <= col && col < s.end)
                .map(|s| s.slot);
            attrs = theme::syntax_attribute(attrs, slot);
            while h_next < highlights.len()
                && highlights[h_next].row == row as u16
                && highlights[h_next].start <= col as u16
            {
                h_active.push(h_next);
                h_next += 1;
            }
            if !h_active.is_empty() {
                h_active.retain(|&i| highlights[i].end > col as u16);
            }
            let hl = h_active.last().map(|&i| &highlights[i]);
            let mut bg = theme::resolve(cell.bg, bg_default, palette);
            let mut fg = theme::resolve(
                theme::bold_bright(
                    theme::syntax_colour(cell.fg, slot),
                    attrs.bold() && metrics.bold_is_bright,
                ),
                fg_default,
                palette,
            );
            if attrs.inverse() {
                std::mem::swap(&mut fg, &mut bg);
            }
            if let Some(h) = hl {
                bg = h.bg;
                if let Some(f) = h.fg {
                    fg = f;
                }
            }
            let face = if attrs.bold() && self.bold_face {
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

    /// A glyph already in the atlas, with the placement cached beside it.
    fn cached_glyph(&self, key: &GlyphKey) -> Option<Placed> {
        let r = self.atlas.get(key)?;
        let place = *self.offsets.get(key)?;
        Some(Placed {
            rect: r,
            xmin: place.xmin,
            ymin: place.ymin,
            height: place.height,
            advance: place.advance,
        })
    }

    /// The coverage curve, the subpixel shift and the atlas insert — everything
    /// after the rasterisation, shared by the character and the index paths.
    fn store_glyph(
        &mut self,
        face: FaceId,
        key: &GlyphKey,
        m: fontdue::Metrics,
        mut bitmap: Vec<u8>,
        rule: bool,
    ) -> Option<Placed> {
        // Everything downstream (the cache, the texture, the fragment shader) is
        // untouched, which is what makes the curve free at run time.
        //
        // By **face**: the terminal's glyphs take `terminal.text_gamma` and
        // `terminal.text_contrast`, the chrome's labels take `ui.text_gamma` with
        // **no** contrast. They are separate keys because they are different
        // pictures — large text on a busy background and small text on a flat one
        // — and one value cannot be right for both.
        let (gamma, contrast) = self.text_curve(face, key.size as f32 / 4.0, key.curve);
        // A **rule** is not curved: a box-drawing character meets its
        // neighbours in a hairline, and thinning the coverage of either side
        // of that hairline opens a seam in every corner of every box.
        if !rule {
            crate::coverage::apply(&mut bitmap, gamma, contrast);
        }
        let mut w = m.width as u32;
        let h = m.height as u32;
        // The **phase**: the grid's origin is not always a whole number of
        // pixels, and the whole-pixel rule rounds that away. The ink is shifted
        // **inside the bitmap** by the phase's offset, so the glyph is drawn on
        // a whole texel and still lands where the layout put it.
        //
        // The phase `0` is the no-shift case, and it is the case the chrome
        // always takes (a label's neighbours are other letters in the same
        // atlas) and the case `terminal.subpixel_steps = 1` always takes.
        let phase = key.subpixel;
        if phase != 0 && w > 0 && h > 0 {
            let offset = crate::scale::phase_offset_px(phase, self.metrics.subpixel_steps);
            let (shifted, new_w) = crate::atlas::shift_coverage(&bitmap, w, h, offset);
            bitmap = shifted;
            w = new_w;
        }
        let (rect, place) = match self.atlas.insert(key, &bitmap, w, h) {
            Ok(rect) => (
                rect,
                Placement {
                    xmin: m.xmin,
                    ymin: m.ymin,
                    height: m.height as i32,
                    advance: m.advance_width,
                },
            ),
            // **Only the last step exists.** The first two are the work of
            // bundling a font that covers the scripts in use, which is a licensing
            // and size decision rather than a rendering one. `GlyphMissing` means
            // the glyph looked up as index 0, so the bitmap just computed **is**
            // `.notdef` — file it under the reserved key instead of throwing it
            // away. No second rasterisation.
            Err(crate::atlas::AtlasError::GlyphMissing { .. }) => {
                let place = Placement {
                    xmin: m.xmin,
                    ymin: m.ymin,
                    height: m.height as i32,
                    advance: m.advance_width,
                };
                self.notdef(key, &bitmap, w, h, place)?
            }
            // `Full`: the atlas genuinely has no room. Skipping the cell is honest —
            // a blank is *missing*, a wrong glyph is a lie.
            Err(_) => return None,
        };
        self.offsets.insert(*key, place);
        Some(Placed {
            rect,
            xmin: place.xmin,
            ymin: place.ymin,
            height: place.height,
            advance: place.advance,
        })
    }

    /// `.notdef`, the last step of the design's chain.
    ///
    /// ## Why a reserved key
    ///
    /// `Atlas::insert` refuses glyph index **0** — deliberately, so that every
    /// character the font lacks cannot collapse onto one entry (see `atlas.rs`).
    /// That is exactly why a missing character used to draw **nothing**: a blank
    /// cell in a terminal is indistinguishable from a space the program meant.
    ///
    /// `.notdef` is what every terminal draws in that case — a hollow box, saying
    /// "there is a character here and I cannot show it". It is rasterised
    /// **explicitly, by index**, and stored under a key no real font can produce:
    /// `font` is `u32::MAX`, so it cannot collide with a second font that happens
    /// to have a glyph 0 of its own.
    ///
    /// `fontdue::rasterize` resolves the index from the `char`, and a missing
    /// `char` resolves to 0 — so the bitmap it returns for a character the font
    /// lacks is already `.notdef`, and all that is needed is to file it somewhere
    /// `insert` will accept.
    ///
    /// ## Why the reserved key carries the requested size
    ///
    /// The key is built from the request rather than being a `const`, because a
    /// `.notdef` rasterised at 32 px is not the right bitmap at 13 px. With one
    /// constant key the cache would hand a 13 px box the 32 px one's rectangle and
    /// the stretch would be drawn — the exact defect `GlyphKey::size` exists to
    /// stop, reintroduced through the one path that must never be wrong.
    fn notdef(
        &mut self,
        requested: &GlyphKey,
        bitmap: &[u8],
        w: u32,
        h: u32,
        place: Placement,
    ) -> Option<(crate::atlas::AtlasRect, Placement)> {
        let reserved = GlyphKey {
            font: u32::MAX,
            glyph: u16::MAX,
            subpixel: 0,
            size: requested.size,
            curve: requested.curve,
        };

        if let Some(rect) = self.atlas.get(&reserved) {
            let cached = *self.offsets.get(&reserved)?;
            return Some((rect, cached));
        }
        if w == 0 || h == 0 {
            // A font whose `.notdef` is empty would still show nothing. There is
            // nothing to draw and no honest way to draw it, so the caller is told.
            return None;
        }
        let rect = self.atlas.insert(&reserved, bitmap, w, h).ok()?;
        let height = h as i32;
        let place = Placement { height, ..place };
        self.offsets.insert(reserved, place);
        Some((rect, place))
    }

    /// One face of [`Self::faces`].
    fn face(&self, id: FaceId) -> &fontdue::Font {
        self.faces.get(id.0 as usize).unwrap_or(&self.faces[0])
    }

    /// The coverage curve `(gamma, contrast)` for a face's glyphs, at the size
    /// they are rasterised at.
    ///
    /// Terminal faces get `terminal.text_gamma` / `terminal.text_contrast`; the
    /// chrome's two get `ui.text_gamma` and a contrast of **zero**.
    ///
    /// The terminal's gamma is **size-aware**: `RenderMetrics::text_gamma_at`
    /// reads the value for the size the glyph is rasterised at, because the
    /// correction the curve makes grows with the size.
    ///
    /// ## Why the chrome has no contrast of its own
    ///
    /// Not an oversight, and not a key waiting to be added: a menu label is small
    /// text on a flat, known background, where lifting the middle of the curve
    /// thickens the hinting rather than the letter. The terminal is the opposite —
    /// large glyphs whose anti-aliased edge is what reads as washed out. One knob
    /// each, and `ui.text_gamma` is a **separate key** rather than the terminal's
    /// value reused, because a person who wants heavier chrome text should not have
    /// to make their terminal heavier too.
    fn text_curve(&self, face: FaceId, px: f32, curve: u8) -> (f32, f32) {
        match face {
            FaceId::UI | FaceId::UI_STRONG => (self.metrics.ui_text_gamma, 0.0),
            _ => (
                // The curve's **direction** follows the run the glyph is drawn
                // in: light text on a dark ground is thinned, dark text on a
                // light ground is thickened.
                if curve == 0 {
                    self.metrics.text_gamma_at(px)
                } else {
                    self.metrics.text_gamma_inverted_at(px)
                },
                self.metrics.text_contrast,
            ),
        }
    }

    /// The glyph-cache key for `c` in `id` at `px`.
    ///
    /// One function because the key has **three** fields that have to agree with
    /// the rasterisation that follows, and a key written at a call site is a place
    /// where one of the three can be forgotten. `size` is rounded to quarter
    /// pixels, so two sizes a twentieth of a pixel apart share an entry — which is
    /// the point of choosing that quantum, not an accident of it.
    fn glyph_key(
        &self,
        id: FaceId,
        c: char,
        px: f32,
        phase: u8,
        curve: u8,
        wide: bool,
    ) -> GlyphKey {
        let glyph = self.face(id).lookup_glyph_index(c);
        if glyph == 0 && matches!(id, FaceId::TERMINAL | FaceId::TERMINAL_BOLD) {
            if let Some(bits) = crate::fallback::braille_bits(c) {
                return GlyphKey {
                    font: crate::fallback::braille_key_font(wide),
                    glyph: u16::from(bits) + 1,
                    subpixel: phase,
                    size: (px.max(0.0) * 4.0).round() as u16,
                    curve,
                };
            }
        }
        // A terminal character the face lacks is looked up in the fallback chain
        // (the first lookup is what loads it). It is keyed by the fallback face
        // and its own glyph index, so it is cached like any other glyph.
        if glyph == 0 && matches!(id, FaceId::TERMINAL | FaceId::TERMINAL_BOLD) {
            if let Some((face, gid)) = self.fallback.find(c) {
                return GlyphKey {
                    font: crate::fallback::Fallback::key_font(face, wide),
                    glyph: gid,
                    subpixel: phase,
                    size: (px.max(0.0) * 4.0).round() as u16,
                    curve,
                };
            }
        }
        GlyphKey {
            font: id.0,
            glyph,
            subpixel: phase,
            size: (px.max(0.0) * 4.0).round() as u16,
            curve,
        }
    }
}

#[cfg(test)]
mod layout_tests {
    use super::{Globals, Instance};

    /// The uniform struct must be **32 bytes** and the WGSL one the same.
    ///
    /// Eight `f32`s is 32 bytes, already a multiple of the 16 a uniform struct is
    /// rounded to, so **no padding field is needed** — and adding one is worse than
    /// useless, because it makes the host layout 44 bytes and the shader's view 32.
    ///
    /// This test is the reason that is a fact rather than a belief. The comment above
    /// claimed nine floats padded to 48, three padding floats were added to match, and
    /// this test failed with `44`.
    #[test]
    fn globals_is_32_bytes_and_needs_no_padding() {
        assert_eq!(
            std::mem::size_of::<Globals>(),
            32,
            "the host Globals must be the same size as the WGSL one: 8 f32s, 32 bytes, \
             no padding. A ninth float would need three more to reach 48."
        );
    }

    /// One instance is **96 bytes**: six `Float32x4` attributes.
    ///
    /// | # | attribute | what it carries |
    /// |---|---|---|
    /// | 0 | `Float32x4` | `x, y, w, h` in cells |
    /// | 1 | `Float32x4` | the atlas UVs |
    /// | 2 | `Float32x4` | linear RGBA |
    /// | 3 | `Float32x4` | the glyph flags, bit 0 = italic |
    /// | 4 | `Float32x4` | `radius_px, border_px, w_px, h_px` |
    /// | 5 | `Float32x4` | the border's RGBA |
    ///
    /// **The stride must stay a multiple of 16**, and that is the whole constraint this
    /// test exists to hold. A stride that is not one is rejected outright by the
    /// driver, so a thirteenth `f32` is not an option, and the two new fields went in
    /// as two whole `vec4`s precisely because half of one would have been a 20-byte
    /// stride and a window that cannot be created.
    ///
    /// **The image pipeline shares the stride and reads only the first three.** Both
    /// passes are built from `size_of::<Instance>()`, so one stride governs the two of
    /// them, and `IMAGE_SHADER` declares locations 0-2 and simply never reads the
    /// flags, the shape or the border colour. That is why the extra 32 bytes cost an
    /// image-heavy frame nothing beyond the larger buffer: they are not addressed.
    #[test]
    fn an_instance_is_96_bytes() {
        let size = std::mem::size_of::<Instance>();
        assert_eq!(
            size, 96,
            "six Float32x4 attributes and a 16-byte-aligned stride"
        );
        assert_eq!(
            size % 16,
            0,
            "the stride is {size} bytes, which is not a multiple of 16; a driver rejects \
             that outright, so the seventh attribute has to be a whole `vec4` and not a \
             `f32` plus padding"
        );
    }

    /// A solid quad's UVs are all zero, which is what the shader tests for — and a
    /// glyph at the atlas origin would look the same.
    #[test]
    fn a_solid_quad_is_marked_by_zero_uvs() {
        let s = Instance::solid(0.0, 0.0, 1.0, 1.0, [1.0; 4]);
        assert_eq!((s.u0, s.v0, s.u1, s.v1), (0.0, 0.0, 0.0, 0.0));
        let g = Instance::glyph(
            0.0,
            0.0,
            1.0,
            1.0,
            [0.5, 0.5, 0.6, 0.6],
            [1.0; 4],
            super::GlyphFlags::NONE,
        );
        assert_ne!((g.u1, g.v1), (0.0, 0.0), "a glyph is never all-zero UVs");
    }

    /// The italic flag is **bit 0** and reaches the shader as `1.0`, because the
    /// shader's test is `flags.x >= 1.0`.
    ///
    /// So the encoding is pinned here and the shader's use of it is pinned by
    /// `italic_leans_to_the_right_at_the_top`.
    #[test]
    fn the_italic_flag_is_bit_zero_and_arrives_as_one() {
        let f = super::GlyphFlags::ITALIC.bits();
        assert_eq!(f[0], 1.0, "flags.x >= 1.0 is the shader's test");
        assert_eq!((f[1], f[2], f[3]), (0.0, 0.0, 0.0), "the rest are reserved");
        assert!(super::GlyphFlags::ITALIC.italic());
        assert!(!super::GlyphFlags::NONE.italic());
    }

    /// The shader **reads** `flags` and `italic_slant`.
    ///
    /// Asserting on the shader's text is normally a weak thing to do — and it is here
    /// too, because a test that greps a string cannot tell a working shear from a
    /// comment about one. It is here as the *cheap* half: the pixel test
    /// (`italic_leans_to_the_right_at_the_top`) is the half that can actually fail,
    /// and this one says which line in the shader has to change when a flag is added,
    /// so adding a flag without wiring it up is a **compile error in the shader**
    /// rather than a flag that does nothing.
    #[test]
    fn the_shader_declares_and_reads_both() {
        let s = super::SHADER;
        assert!(s.contains("italic_slant: f32"), "the uniform is declared");
        assert!(
            s.contains("@location(3) flags: vec4<f32>"),
            "the attribute is read"
        );
        assert!(
            s.contains("flags.x >= 1.0"),
            "and the italic bit is tested; adding a flag without a test here is a \\
             flag the shader ignores"
        );
    }
}
