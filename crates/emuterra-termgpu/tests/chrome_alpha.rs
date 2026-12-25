//! **The probe**: does a chrome rectangle's alpha reach the blend?
//!
//! ## Why this file exists
//!
//! > If the chrome rectangle's alpha reaches `BlendState::ALPHA_BLENDING`, `scrim`
//! > is a translucent colour and the sidebar stays readable underneath; if it does
//! > not, `scrim` is opaque and equal to each theme's `sunken`.
//!
//! The answer cannot be read off the source: the pipeline's blend state says
//! `ALPHA_BLENDING`, but whether the **fragment stage's** alpha survives the
//! vertex stage's solid-quad early return is a question about the shader, and a
//! question about a shader is answered by pixels.
//!
//! So this file draws one half-alpha rectangle over a known colour through the
//! **real** `Renderer` and reads the framebuffer back — the method of
//! `tests/palette.rs`.
//!
//! ## What is measured
//!
//! * the **background** where nothing was drawn,
//! * the same place under an **opaque** rectangle,
//! * the same place under a **half-alpha** rectangle.
//!
//! If the half-alpha pixel is the *blend* of the two — and not the opaque one —
//! then the alpha reaches the blend and the dim can be translucent. The
//! assertion is a **difference** between two renderings, not a brightness
//! threshold, for the reason `tests/chrome.rs` writes down: the surface is
//! sRGB-encoded and the renderer's colours are linear, so a naive "brighter
//! than the background" test counts every pixel.

use emuterra_termcore::{Grid, Snapshot};
use emuterra_termgpu::pipeline::{Chrome, Faces, Renderer};
use emuterra_termgpu::RenderMetrics;

/// The window's clear colour: a known, dark, **linear** value.
const BACKDROP: [f32; 4] = [0.06, 0.06, 0.08, 1.0];
/// The rectangle's colour: white, so the blend is arithmetic a reader can do.
const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
/// The rectangle's alpha: half.
const HALF: f32 = 0.5;

struct Target {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    texture: wgpu::Texture,
    width: u32,
    height: u32,
}

fn test_face() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn a_target(w: u32, h: u32, metrics: &RenderMetrics) -> Target {
    let (_instance, _adapter, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a device (llvmpipe is enough)");
    let renderer = Renderer::new(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8Unorm,
        *metrics,
        Faces::single(test_face()),
    );
    let texture = emuterra_termgpu::device::offscreen_target(&device, w, h);
    Target {
        device,
        queue,
        renderer,
        texture,
        width: w,
        height: h,
    }
}

/// Draw `grid` with `chrome` and read the pixels back.
fn draw(target: &mut Target, grid: &Grid, chrome: &Chrome) -> Vec<u8> {
    let view = target
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    target
        .renderer
        .render_chrome(&view, &Snapshot::of(grid), chrome);
    let (w, h) = (target.width, target.height);
    let padded = (w * 4).div_ceil(256) * 256;
    let buf = target.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (padded * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = target
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target.texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    target.queue.submit([enc.finish()]);
    buf.slice(..).map_async(wgpu::MapMode::Read, |r| {
        r.expect("mapping the readback buffer");
    });
    let _ = target.device.poll(wgpu::PollType::wait_indefinitely());
    buf.slice(..).get_mapped_range().expect("mapped").to_vec()
}

/// The red channel at `(x, y)`.
fn at(pixels: &[u8], row_bytes: u32, x: u32, y: u32) -> u8 {
    let off = (y * row_bytes + x * 4) as usize;
    pixels.get(off).copied().unwrap_or(0)
}

/// A grid with nothing in it, parked so that its cursor is out of the way.
///
/// The rectangle below is placed **outside** the grid's cells, so the colour
/// under it is the window's own clear colour and not a cell's background — the
/// probe is about the blend, and a backdrop nobody chose is a backdrop nobody
/// can do the arithmetic with.
fn an_empty_grid() -> Grid {
    Grid::new(4, 2)
}

/// The chrome the probe draws: the window, and one rectangle over the
/// **right-hand** side, where no cell is.
fn chrome_with(rect: Option<[f32; 4]>) -> Chrome {
    let mut c = Chrome {
        size: (200.0, 120.0),
        background: BACKDROP,
        origin: (0.0, 0.0),
        font_px: 12.0,
        rects: vec![],
        labels: vec![],
        images: vec![],
        icons: vec![],
        layer_starts: Vec::new(),
    };
    if let Some(colour) = rect {
        c = c.rect(120.0, 20.0, 60.0, 40.0, colour);
    }
    c
}

/// **The probe.** A half-alpha chrome rectangle blends with what is under it.
///
/// The measurement, in the linear target the renderer writes:
///
/// | pixel | value |
/// |---|---|
/// | the backdrop | `0.06` → byte `15` |
/// | under an **opaque** white rectangle | `1.0` → byte `255` |
/// | under a **half-alpha** white rectangle | `0.5 × 1.0 + 0.5 × 0.06 = 0.53` → byte `135` |
///
/// If the alpha did **not** reach the blend, the third row would read `255` like
/// the second — which is the answer that would make the dim opaque.
#[test]
fn a_half_alpha_chrome_rectangle_blends_with_what_is_under_it() {
    let metrics = RenderMetrics::from_settings(&emuterra_session::Settings::default());
    let (w, h) = (200u32, 120u32);
    let row_bytes = (w * 4).div_ceil(256) * 256;
    let mut target = a_target(w, h, &metrics);
    let grid = an_empty_grid();

    let bare = draw(&mut target, &grid, &chrome_with(None));
    let opaque = draw(
        &mut target,
        &grid,
        &chrome_with(Some([WHITE[0], WHITE[1], WHITE[2], 1.0])),
    );
    let half = draw(
        &mut target,
        &grid,
        &chrome_with(Some([WHITE[0], WHITE[1], WHITE[2], HALF])),
    );

    let (x, y) = (150u32, 40u32);
    let backdrop = at(&bare, row_bytes, x, y);
    let opaque_pixel = at(&opaque, row_bytes, x, y);
    let half_pixel = at(&half, row_bytes, x, y);

    // The backdrop is where nothing was drawn, and the opaque rectangle is
    // where everything was drawn: both are the premises of the arithmetic, and
    // a probe that cannot measure them measures nothing.
    assert!(
        opaque_pixel > backdrop + 100,
        "the opaque rectangle did not draw: backdrop {backdrop}, under the rectangle {opaque_pixel}"
    );
    assert!(
        half_pixel > backdrop + 50 && half_pixel < opaque_pixel - 50,
        "a half-alpha rectangle did not blend: backdrop {backdrop}, opaque {opaque_pixel}, \
         half {half_pixel}. The expectation is a value between the two — the blend — and \
         nothing else. If this fails, the dim cannot be translucent and the scrim role \
         has to be opaque."
    );

    let expected = (HALF + (1.0 - HALF) * BACKDROP[0]) * 255.0;
    assert!(
        (f32::from(half_pixel) - expected).abs() <= 2.0,
        "the blended pixel is {half_pixel} and the arithmetic says {expected:.1} \
         (±2 for the 8-bit target)"
    );
    println!(
        "PROBE chrome alpha: backdrop {backdrop}, opaque {opaque_pixel}, half {half_pixel}, \
         expected {expected:.1}"
    );
}

/// The same probe, read the other way round: the alpha is **not** silently
/// dropped, and a fully transparent rectangle draws **nothing**.
///
/// A rectangle with an alpha of zero is the case a dim could get wrong in the
/// other direction: if the alpha were multiplied into the colour's *alpha*
/// channel and the pipeline wrote that alpha into the target, the rectangle
/// would be invisible. So the pixel under it must be the backdrop's.
#[test]
fn a_fully_transparent_chrome_rectangle_draws_nothing() {
    let metrics = RenderMetrics::from_settings(&emuterra_session::Settings::default());
    let (w, h) = (200u32, 120u32);
    let row_bytes = (w * 4).div_ceil(256) * 256;
    let mut target = a_target(w, h, &metrics);
    let grid = an_empty_grid();

    let bare = draw(&mut target, &grid, &chrome_with(None));
    let clear = draw(
        &mut target,
        &grid,
        &chrome_with(Some([WHITE[0], WHITE[1], WHITE[2], 0.0])),
    );

    let (x, y) = (150u32, 40u32);
    let backdrop = at(&bare, row_bytes, x, y);
    let transparent = at(&clear, row_bytes, x, y);
    assert_eq!(
        backdrop, transparent,
        "a fully transparent rectangle changed the pixel under it: {backdrop} became \
         {transparent}"
    );
}
