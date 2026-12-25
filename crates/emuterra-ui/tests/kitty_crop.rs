//! Kitty's source rectangle (`x,y,w,h`) and in-cell pixel offset (`X`,`Y`) are
//! **rendered**, not only parsed. A 4 x 2 PNG, left half red and right half blue: a crop of the
//! left half shows only red, and the same image without a crop shows both.

use emuterra_termcore::{Grid, Snapshot};
use emuterra_termgpu::device::{adapter_and_device, offscreen_target, PowerPreference};
use emuterra_termgpu::image::ImageLimits;
use emuterra_termgpu::pipeline::{ImageQuad, Renderer};
use emuterra_termgpu::{atlas, RenderMetrics};
use emuterra_ui::images::{ImageConfig, Outcome, TermImage};

/// A real 4 x 2 RGBA PNG: the left two columns `(200, 30, 30)`, the right two `(30, 30, 200)`.
const PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAACCAYAAAB/qH1jAAAAFklEQVR4nGM4ISf3H4Tl5E6AMQO6AAAJ5RAZh1gh9AAAAABJRU5ErkJggg==";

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
    crate::wait_for_map(&r.device, &slice, "mapping the kitty crop readback")
        .expect("the readback map completes within five seconds");
    let raw = slice.get_mapped_range().expect("mapped");
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let from = (y * rb) as usize;
        out.extend_from_slice(&raw[from..from + (w * 4) as usize]);
    }
    out
}

fn is_blue(p: [u8; 4]) -> bool {
    let (r, g, b) = (u32::from(p[0]), u32::from(p[1]), u32::from(p[2]));
    b > 60 && b > r * 3 && b > g * 3
}

/// Feeds a kitty sequence with `keys` and draws what `TermImage::geometry` says; answers the
/// surface, the geometry and the rig.
fn draw_kitty(keys: &str) -> (Vec<u8>, emuterra_ui::images::ImageGeometry, Rig) {
    let mut term = emuterra_termcore::Terminal::new(40, 12);
    term.advance(format!("\x1b_Gf=100,a=T,{keys};{PNG_B64}\x1b\\").as_bytes());
    let p = term.take_images().remove(0);
    let Outcome::Draw { payload, .. } = TermImage::decide(&p, &cfg(), false) else {
        panic!("a draw was expected");
    };
    let decoded =
        emuterra_termgpu::image::decode(&payload.expect("payload"), &limits()).expect("decodes");
    let m = RenderMetrics::from_settings(&settings());
    let g = TermImage::geometry(
        &p,
        &cfg(),
        (decoded.width, decoded.height),
        (m.cell_width, m.cell_height),
        40,
    );
    let mut rig = rig(40, 12);
    let id = rig.renderer.images_mut().put(&decoded).expect("uploaded");
    let mut grid = Grid::new(40, 12);
    grid.move_to(0, 0);
    let mut quad = ImageQuad::new(
        f32::from(g.col) + g.dx,
        f32::from(g.row) + g.dy,
        g.cols,
        g.rows,
        id,
    );
    quad.uv = g.uv;
    let chrome = rig.renderer.plain_chrome(40, 12).image(quad);
    let view = rig
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    rig.renderer
        .render_chrome(&view, &Snapshot::of(&grid), &chrome);
    let out = read_back(&rig);
    (out, g, rig)
}

/// Every pixel strictly inside the quad: its colours.
fn inside(out: &[u8], rig: &Rig, g: &emuterra_ui::images::ImageGeometry) -> (usize, usize) {
    let (x0, y0) = (
        (f32::from(g.col) + g.dx) * rig.cw,
        (f32::from(g.row) + g.dy) * rig.ch,
    );
    let (x1, y1) = (x0 + g.cols * rig.cw, y0 + g.rows * rig.ch);
    let (mut red, mut blue) = (0, 0);
    for y in (y0 as u32 + 2)..(y1 as u32).saturating_sub(2) {
        for x in (x0 as u32 + 2)..(x1 as u32).saturating_sub(2) {
            let p = px(out, rig.w, x, y);
            red += usize::from(is_red(p));
            blue += usize::from(is_blue(p));
        }
    }
    (red, blue)
}

#[test]
fn without_a_crop_both_colours_are_drawn() {
    let (out, g, rig) = draw_kitty("c=4,r=2");
    assert_eq!(g.uv, [0.0, 0.0, 1.0, 1.0]);
    let (red, blue) = inside(&out, &rig, &g);
    assert!(
        red > 0 && blue > 0,
        "the control shows red {red} blue {blue}"
    );
}

#[test]
fn a_crop_of_the_left_half_shows_only_red() {
    let (out, g, rig) = draw_kitty("c=4,r=2,x=0,y=0,w=2,h=2");
    assert_eq!(
        g.uv,
        [0.0, 0.0, 0.5, 1.0],
        "the crop is the left half of the texture"
    );
    let (red, blue) = inside(&out, &rig, &g);
    assert!(red > 0, "the cropped image is not on the surface");
    assert_eq!(
        blue, 0,
        "the crop still shows the blue half ({blue} pixels)"
    );
}

#[test]
fn a_crop_of_the_right_half_shows_only_blue() {
    let (out, g, rig) = draw_kitty("c=4,r=2,x=2,y=0,w=2,h=2");
    assert_eq!(g.uv, [0.5, 0.0, 1.0, 1.0]);
    let (red, blue) = inside(&out, &rig, &g);
    assert!(blue > 0, "the cropped image is not on the surface");
    assert_eq!(red, 0, "the crop still shows the red half ({red} pixels)");
}

#[test]
fn a_crop_past_the_edge_is_clamped_to_the_image() {
    let (_, g, _) = draw_kitty("c=4,r=2,x=3,y=1,w=50,h=50");
    assert_eq!(g.uv, [0.75, 0.5, 1.0, 1.0]);
}

#[test]
fn the_pixel_offset_moves_the_image_inside_its_first_cell() {
    let m = RenderMetrics::from_settings(&settings());
    let off = (m.cell_width / 2.0).floor() as u32;
    let (out, g, rig) = draw_kitty(&format!("c=4,r=2,X={off},Y=0"));
    assert!(
        (g.dx - off as f32 / m.cell_width).abs() < 1e-4 && g.dy == 0.0,
        "the offset is {} cells in x",
        g.dx
    );
    // The first `off` pixels of the first cell are not the image's.
    let y = (g.dy + 0.5) * rig.ch;
    let before = px(&out, rig.w, (off / 2).max(1), y as u32);
    assert!(
        !is_red(before),
        "the image starts at the cell's edge: {before:?}"
    );
    let after = px(&out, rig.w, off + 3, y as u32);
    assert!(
        is_red(after),
        "the image is not where the offset puts it: {after:?}"
    );
}
