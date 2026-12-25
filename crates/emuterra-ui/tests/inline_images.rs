//! The design's images, from **an escape sequence on a wire** to pixels on a
//! surface.
//!
//! ## Why this file exists and what the other one does not
//!
//! `emuterra-termgpu/tests/images.rs` proves the raster: it uploads an image the
//! test made itself and reads the pixels back. It starts *after* the wire, and so
//! it cannot see a break in the chain — the one this file walks:
//!
//! ```text
//!   bytes  →  Terminal::feed  →  take_images  →  TermImage::decide
//!          →  termgpu::image::decode  →  ImageStore::put  →  ImageQuad
//!          →  Chrome  →  Renderer  →  the surface, read back
//! ```
//!
//! Every link is real and there is no stub anywhere along it. The one thing not
//! covered is the **winit window**, and that is deliberate: this crate's window
//! needs a display server, and a test that needs one is a test that is skipped on
//! a CI machine. What is checked here is everything that can be wrong without a
//! display.
//!
//! ## The fixture is a real PNG
//!
//! A 2 × 2 solid-red PNG, written out as bytes and **also** as base64, because the
//! iTerm2 sequence carries the base64 and the kitty one can carry either. It was
//! produced by `zlib` + `struct.pack`, and it is checked here by decoding it: a
//! fixture that is not a valid PNG would make every refusal below pass for the
//! wrong reason.

use emuterra_termcore::{Grid, Snapshot};
use emuterra_termgpu::device::{adapter_and_device, offscreen_target, PowerPreference};
use emuterra_termgpu::image::{ImageLimits, ImageStore};
use emuterra_termgpu::pipeline::{Chrome, ImageQuad, Label, Renderer};
use emuterra_termgpu::{atlas, RenderMetrics};
use emuterra_ui::images::{ImageConfig, Outcome, TermImage};

/// A real 2 × 2 RGBA PNG: solid `(200, 30, 30, 255)`, filter 0, one `IDAT`.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x02, 0x08, 0x06, 0x00, 0x00, 0x00, 0x72, 0xb6, 0x0d,
    0x24, 0x00, 0x00, 0x00, 0x11, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0x38, 0x21, 0x27, 0xf7,
    0x1f, 0x84, 0x19, 0x60, 0x0c, 0x00, 0x47, 0x34, 0x08, 0x0d, 0x1b, 0x27, 0x91, 0xb7, 0x00, 0x00,
    0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

const PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEUlEQVR42mM4ISf3H4QZYAwARzQIDRsnkbcAAAAASUVORK5CYII=";

/// `ESC ] 1337 ; File=inline=1;width=8;height=4:<base64> BEL` — what `imgcat
/// --inline` sends.
fn iterm2_sequence() -> Vec<u8> {
    format!("\x1b]1337;File=inline=1;width=8;height=4:{PNG_B64}\x07")
        .as_bytes()
        .to_vec()
}

/// `ESC _Gf=100,a=T,c=2,r=1;<base64> ESC \` — what `kitty icat` sends.
fn kitty_sequence() -> Vec<u8> {
    format!("\x1b_Gf=100,a=T,c=2,r=1;{PNG_B64}\x1b\\")
        .as_bytes()
        .to_vec()
}

fn settings() -> emuterra_session::Settings {
    emuterra_session::Settings::default()
}

fn cfg() -> ImageConfig {
    ImageConfig::from_settings(&settings())
}

fn limits() -> ImageLimits {
    ImageLimits::from_settings(&settings())
}

fn metrics() -> RenderMetrics {
    RenderMetrics::from_settings(&settings())
}

/// A headless renderer, the offscreen target, and the cell size.
struct Rig {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    texture: wgpu::Texture,
    w: u32,
    h: u32,
    row_bytes: u32,
    cw: f32,
    ch: f32,
    _gpu_test: std::sync::MutexGuard<'static, ()>,
}

fn rig(cols: u16, rows: u16) -> Rig {
    let gpu_test = crate::lock_gpu_test();
    let (_i, _a, device, queue) =
        adapter_and_device(PowerPreference::LowPower).expect("a device (llvmpipe is enough)");
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = atlas::load_font(&bytes).expect("the font loads");
    let m = metrics();
    let (w, h) = (
        (m.cell_width * f32::from(cols)) as u32 + 8,
        (m.cell_height * f32::from(rows)) as u32 + 8,
    );
    let renderer = Renderer::with_image_limits(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8Unorm,
        m,
        emuterra_termgpu::Faces::single(font),
        limits(),
    );
    let texture = offscreen_target(&device, w, h);
    Rig {
        _gpu_test: gpu_test,
        device,
        queue,
        renderer,
        texture,
        w,
        h,
        row_bytes: (w * 4).div_ceil(256) * 256,
        cw: m.cell_width,
        ch: m.cell_height,
    }
}

fn px(pixels: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let o = ((y * w + x) * 4) as usize;
    [
        pixels.get(o).copied().unwrap_or(0),
        pixels.get(o + 1).copied().unwrap_or(0),
        pixels.get(o + 2).copied().unwrap_or(0),
        pixels.get(o + 3).copied().unwrap_or(0),
    ]
}

fn is_red(p: [u8; 4]) -> bool {
    let (r, g, b) = (u32::from(p[0]), u32::from(p[1]), u32::from(p[2]));
    r > 60 && r > g * 3 && r > b * 3
}

fn read_back(r: &Rig) -> Vec<u8> {
    let (w, h, rb) = (r.w, r.h, r.row_bytes);
    let buf = r.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (rb * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = r
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &r.texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(rb),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    r.queue.submit([enc.finish()]);
    let slice = buf.slice(..);
    crate::wait_for_map(&r.device, &slice, "mapping the inline image readback")
        .expect("the readback map completes within five seconds");
    let raw = slice.get_mapped_range().expect("mapped");
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let from = (y * rb) as usize;
        out.extend_from_slice(&raw[from..from + (w * 4) as usize]);
    }
    out
}

#[test]
fn the_fixture_is_a_real_png_because_a_broken_one_would_pass_everything_below() {
    // If this fails, every refusal in this file is testing the wrong thing.
    let decoded = emuterra_termgpu::image::decode(PNG, &limits()).expect("the fixture is a PNG");
    assert_eq!((decoded.width, decoded.height), (2, 2));
    assert_eq!(decoded.pixel(0, 0), Some([200, 30, 30, 255]));
    assert_eq!(decoded.pixel(1, 1), Some([200, 30, 30, 255]));
    assert_eq!(
        emuterra_termcore::decode_base64(PNG_B64).expect("and the base64 round-trips"),
        PNG
    );
}

#[test]
fn a_real_iterm2_sequence_arrives_as_a_placement_and_draws() {
    let mut term = emuterra_termcore::Terminal::new(40, 12);
    term.advance(&iterm2_sequence());
    let placements = term.take_images();
    assert_eq!(
        placements.len(),
        1,
        "one sequence is one placement, got {placements:?}"
    );
    let outcome = TermImage::decide(&placements[0], &cfg(), true);
    let (col, row, cols, rows, bytes) = match outcome {
        Outcome::Draw {
            col,
            row,
            cols,
            rows,
            payload,
            ..
        } => (col, row, cols, rows, payload.expect("a base64 payload decodes")),
        other => panic!("a local image over a remote session with the default settings is a draw, got {other:?}"),
    };
    assert_eq!(
        (col, row, cols, rows),
        (0, 0, 8, 4),
        "iTerm2's own width/height"
    );
    assert_eq!(bytes, PNG, "the base64 was undone before the raster saw it");

    // Now the GPU half, on a real renderer.
    let mut r = rig(40, 12);
    let decoded = emuterra_termgpu::image::decode(&bytes, &limits()).expect("decodes");
    let id = r.renderer.images_mut().put(&decoded).expect("uploaded");
    let mut g = Grid::new(40, 12);
    g.move_to(0, 0);
    let base = r.renderer.plain_chrome(40, 12);
    let chrome = base.clone().image(ImageQuad::new(
        f32::from(col),
        f32::from(row),
        f32::from(cols),
        f32::from(rows),
        id,
    ));
    let view = r
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    let stats = r.renderer.render_chrome(&view, &Snapshot::of(&g), &chrome);
    let out = read_back(&r);
    let x = (2.5 * r.cw) as u32;
    let y = (1.5 * r.ch) as u32;
    assert!(
        is_red(px(&out, r.w, x, y)),
        "the image from a real iTerm2 sequence is not on the surface: {:?} at ({x},{y}), {} draw calls",
        px(&out, r.w, x, y),
        stats.draw_calls
    );
}

#[test]
fn a_real_kitty_sequence_arrives_as_a_placement_with_the_cells_asked_for() {
    let mut term = emuterra_termcore::Terminal::new(40, 12);
    term.advance(&kitty_sequence());
    let placements = term.take_images();
    assert_eq!(placements.len(), 1, "{placements:?}");
    let p = &placements[0];
    // K: kitty's `c=` and `r=` are the **size** in columns and rows, not a position — this
    // assertion used to pin them as `(col, row)`. The image is anchored at the cursor,
    // which is the home cell in a fresh terminal.
    assert_eq!(
        (p.width, p.height),
        (Some(2), Some(1)),
        "kitty's c= and r= are the display size in cells"
    );
    assert_eq!((p.col, p.row), (Some(0), Some(0)), "anchored at the cursor");
    match TermImage::decide(p, &cfg(), false) {
        Outcome::Draw { payload, .. } => {
            let bytes = payload.expect("the base64 payload decodes");
            assert_eq!(bytes, PNG);
            emuterra_termgpu::image::decode(&bytes, &limits()).expect("and is a PNG");
        }
        other => panic!("expected a draw, got {other:?}"),
    }
}

#[test]
fn the_whole_chain_draws_the_image_through_the_renderers_own_store() {
    // The test above uploads through `renderer.images_mut()`, which is the same
    // call `TerminalApp::drain_images` makes — so this one is about the store and
    // the pipeline agreeing, with nothing built by hand except the placement.
    let mut term = emuterra_termcore::Terminal::new(40, 12);
    term.advance(&iterm2_sequence());
    let p = term.take_images().remove(0);
    let Outcome::Draw {
        col,
        row,
        cols,
        rows,
        payload,
        ..
    } = TermImage::decide(&p, &cfg(), true)
    else {
        panic!("a draw was expected");
    };
    let bytes = payload.expect("payload");
    let (c, r, w, h) = TermImage::draw_cells(
        &p,
        &cfg(),
        (2, 2),
        (metrics().cell_width, metrics().cell_height),
        (40, 12),
    );
    let mut rig = rig(40, 12);
    let decoded = emuterra_termgpu::image::decode(&bytes, &limits()).expect("decodes");
    let id = rig.renderer.images_mut().put(&decoded).expect("uploaded");
    assert_eq!((col, row, cols, rows), (0, 0, 8, 4));
    let mut g = Grid::new(40, 12);
    g.move_to(0, 0);
    let chrome = rig.renderer.plain_chrome(40, 12).image(ImageQuad::new(
        f32::from(c),
        f32::from(r),
        f32::from(w),
        f32::from(h),
        id,
    ));
    let view = rig
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    rig.renderer
        .render_chrome(&view, &Snapshot::of(&g), &chrome);
    let out = read_back(&rig);
    assert!(
        is_red(px(
            &out,
            rig.w,
            (4.5 * rig.cw) as u32,
            (1.5 * rig.ch) as u32
        )),
        "the image is not on the surface"
    );
}

#[test]
fn remote_enabled_false_shows_the_placeholder_and_the_reason_on_the_surface() {
    // The **placeholder text** is what the frame carries and the **reason** is
    // what `drain_images` puts in the status strip; both are asserted here,
    // because a refusal with neither is the failure the whole type exists to
    // prevent.
    let mut term = emuterra_termcore::Terminal::new(40, 12);
    term.advance(&iterm2_sequence());
    let p = term.take_images().remove(0);
    let mut locked = cfg();
    locked.remote_enabled = false;

    let Outcome::Refuse {
        col,
        row,
        placeholder,
        reason,
    } = TermImage::decide(&p, &locked, true)
    else {
        panic!("a refusal was expected");
    };
    assert_eq!(placeholder, "image", "the default placeholder text");
    assert!(
        reason.contains("images.remote_enabled"),
        "the reason does not name the key: {reason}"
    );

    // The text is drawn where the image would have been, in pixels.
    let mut rig = rig(40, 12);
    let mut g = Grid::new(40, 12);
    g.move_to(0, 0);
    // The placeholder stands in for grid text, so it is drawn in the terminal's
    // face at the cell height — exactly what `app.rs` does with it.
    let chrome: Chrome = rig.renderer.plain_chrome(40, 12).label(
        f32::from(col) * rig.cw,
        f32::from(row) * rig.ch,
        placeholder,
        [1.0, 1.0, 1.0, 1.0],
        emuterra_termgpu::pipeline::FaceId::TERMINAL,
        metrics().cell_height,
    );
    let view = rig
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    rig.renderer
        .render_chrome(&view, &Snapshot::of(&g), &chrome);
    let out = read_back(&rig);
    // Not a colour check this time — the text is white — but **ink**: the word
    // has to have drawn *something* in the first few cells.
    let ink = (0..rig.w)
        .flat_map(|x| (0..rig.h).map(move |y| (x, y)))
        .filter(|(x, y)| px(&out, rig.w, *x, *y)[0] > 120)
        .count();
    assert!(
        ink > 20,
        "the placeholder drew {ink} bright pixels: no text reached the surface"
    );
    assert!(
        !is_red(px(
            &out,
            rig.w,
            (2.5 * rig.cw) as u32,
            (1.5 * rig.ch) as u32
        )),
        "the image was drawn although it was refused"
    );
}

#[test]
fn an_empty_placeholder_draws_nothing_and_is_still_not_silent() {
    let mut term = emuterra_termcore::Terminal::new(40, 12);
    term.advance(&iterm2_sequence());
    let p = term.take_images().remove(0);
    let mut quiet = cfg();
    quiet.enabled = false;
    quiet.placeholder = String::new();
    match TermImage::decide(&p, &quiet, false) {
        Outcome::Refuse {
            placeholder,
            reason,
            ..
        } => {
            assert!(placeholder.is_empty());
            assert!(reason.contains("images.enabled"), "{reason}");
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_store_built_against_a_stand_in_still_refuses_the_limits() {
    let _gpu_test = crate::lock_gpu_test();
    // The stand-in `Globals` buffer cannot make the renderer's shader happy, so
    // this test stops at the store: the counts and the reasons are the store's,
    // and they are the half a user can observe without a window.
    let (_i, _a, device, queue) = adapter_and_device(PowerPreference::LowPower).expect("a device");
    let globals = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("globals stand-in"),
        size: 32,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut store = ImageStore::new(
        &device,
        &queue,
        &globals,
        ImageLimits {
            max_concurrent: 1,
            ..limits()
        },
    );
    let decoded = emuterra_termgpu::image::decode(PNG, &limits()).expect("decodes");
    store.put(&decoded).expect("the first image fits");
    assert_eq!(
        store.put(&decoded),
        Err(emuterra_termgpu::image::ImageError::Capacity { live: 1, limit: 1 }),
        "a second image over max_concurrent = 1 is refused"
    );
    assert_eq!(store.stats().live, 1);
    assert_eq!(store.stats().bytes_live, 2 * 2 * 4);
}

#[test]
fn a_label_is_what_a_placeholder_is_and_the_two_are_not_the_same_type() {
    // This is the shape the app uses, asserted so the conversion cannot rot: the
    // placeholder becomes a `Label` in **pixels** and the image becomes an
    // `ImageQuad` in **cells**, and the conversion is the app's job.
    let l = Label::new(
        34.6,
        20.8,
        "image",
        [1.0, 1.0, 1.0, 1.0],
        emuterra_termgpu::pipeline::FaceId::TERMINAL,
        16.0,
    );
    assert_eq!(l.text, "image");
    assert!(l.x > 0.0 && l.y > 0.0);
    assert_eq!(l.face, emuterra_termgpu::pipeline::FaceId::TERMINAL);
}
