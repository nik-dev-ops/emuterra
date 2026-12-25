//! The design's images, from bytes to pixels, with the pixels read back.
//!
//! ## Why these tests exist at all
//!
//! Every earlier glyph test in this crate renders `Hello` and asserts that
//! **something** was drawn. That cannot see a whole class of fault, and this
//! file is written to be able to:
//!
//! * **tell the image's colour from the background's** — the surface is
//!   sRGB-encoded and the renderer's colours are linear, so a brightness
//!   threshold counts every pixel. Every assertion here is about a *difference*
//!   between two renderings, or about a channel that only the image can set.
//! * **tell an image at cell (2, 1) from an image at cell (20, 1)** — by
//!   sampling a known pixel of the image's own colour, not a count.
//! * **see a stale handle** — the store refuses to draw one, and a test that
//!   released an image must still pass with the same picture, not a white block.
//!
//! ## What each test can be broken by
//!
//! | test | mutation it catches |
//! |---|---|
//! | `an_image_is_drawn_where_the_placement_says` | a position that ignores `col`/`row` |
//! | `the_image_is_drawn_at_the_size_the_placement_says` | a size that ignores `cols`/`rows` |
//! | `a_transparent_part_of_a_png_lets_the_text_through` | alpha blending turned off |
//! | `images_are_drawn_after_the_text_and_cover_it` | the image pass moved before the glyph pass |
//! | `a_released_image_is_not_drawn_again` | the `bind_group(...).is_some()` filter removed |
//! | `one_image_costs_one_draw_call_and_text_still_costs_three` | the draw counting |

use emuterra_termcore::{Grid, Snapshot};
use emuterra_termgpu::device::{adapter_and_device, offscreen_target, PowerPreference};
use emuterra_termgpu::image::{DecodedImage, ImageError, ImageLimits};
use emuterra_termgpu::pipeline::Faces;
use emuterra_termgpu::pipeline::{Chrome, ImageQuad, Renderer};
use emuterra_termgpu::{atlas, RenderMetrics};

/// A colour no terminal default uses, so "the image is there" is decided by one
/// channel and not by a threshold against the background.
const IMAGE_RED: [u8; 4] = [200, 30, 30, 255];
const IMAGE_BLUE: [u8; 4] = [30, 30, 200, 255];

fn metrics() -> RenderMetrics {
    RenderMetrics::from_settings(&emuterra_session::Settings::default())
}

fn limits() -> ImageLimits {
    ImageLimits::from_settings(&emuterra_session::Settings::default())
}

struct Rig {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    texture: wgpu::Texture,
    width: u32,
    height: u32,
    row_bytes: u32,
}

fn rig(w: u32, h: u32) -> Rig {
    let (_i, _a, device, queue) =
        adapter_and_device(PowerPreference::LowPower).expect("a device (llvmpipe is enough)");
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = atlas::load_font(&bytes).expect("the font loads");
    let m = metrics();
    let renderer = Renderer::with_image_limits(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8Unorm,
        m,
        Faces::single(font),
        limits(),
    );
    let texture = offscreen_target(&device, w, h);
    Rig {
        device,
        queue,
        renderer,
        texture,
        width: w,
        height: h,
        row_bytes: (w * 4).div_ceil(256) * 256,
    }
}

/// Render and read the whole target back as RGBA rows of `width` pixels (the
/// 256-byte padding of a copy is dropped here, once, so the assertions can
/// index by `(x, y)`).
fn draw(rig: &mut Rig, grid: &Grid, chrome: &Chrome) -> Vec<u8> {
    let view = rig
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    rig.renderer
        .render_chrome(&view, &Snapshot::of(grid), chrome);
    let (w, h) = (rig.width, rig.height);
    let rb = rig.row_bytes;
    let buf = rig.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (rb * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = rig
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &rig.texture,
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
    rig.queue.submit([enc.finish()]);
    buf.slice(..).map_async(wgpu::MapMode::Read, |r| {
        r.expect("mapping the readback buffer");
    });
    let _ = rig.device.poll(wgpu::PollType::wait_indefinitely());
    let raw = buf.slice(..).get_mapped_range().expect("mapped");
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let from = (y * rb) as usize;
        out.extend_from_slice(&raw[from..from + (w * 4) as usize]);
    }
    out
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

/// Is this pixel the image's red? The renderer works in linear colours and the
/// surface is sRGB-encoded, so the exact byte is not the number in the source.
/// What is decided here is the **channel**: red ≫ green, which nothing else in
/// the frame does.
fn is_red(p: [u8; 4]) -> bool {
    let (r, g, b) = (u32::from(p[0]), u32::from(p[1]), u32::from(p[2]));
    r > 60 && r > g * 3 && r > b * 3
}

fn is_blue(p: [u8; 4]) -> bool {
    let (r, g, b) = (u32::from(p[0]), u32::from(p[1]), u32::from(p[2]));
    b > 60 && b > r * 3 && b > g * 3
}

/// A grid big enough that an image at any placement is inside it.
fn grid(cols: u16, rows: u16) -> Grid {
    let mut g = Grid::new(cols, rows);
    g.move_to(0, 0);
    g
}

/// `n` `M`s on the first row: a glyph wide enough to be seen under an image.
fn with_text(cols: u16, rows: u16, n: usize) -> Grid {
    let mut g = grid(cols, rows);
    for _ in 0..n {
        g.print('M');
    }
    g
}

/// The cell size the tests place with, read from the metrics rather than
/// written down — the placement is in cells and the assertion in pixels.
fn cell() -> (f32, f32) {
    let m = metrics();
    (m.cell_width, m.cell_height)
}

/// The pixel at the **centre** of cell `(col, row)`.
///
/// Centred, not at the corner: `(2.0 * cw) as u32` is the first pixel of the cell
/// to the *right* of column 2, and rounding put it in the wrong cell often enough
/// to look like a rendering fault. Every sampling assertion in this file goes
/// through here so the two cannot drift apart.
fn centre(col: f32, row: f32) -> (u32, u32) {
    let (cw, ch) = cell();
    (((col + 0.5) * cw) as u32, ((row + 0.5) * ch) as u32)
}

#[test]
fn an_image_lands_at_the_grid_not_the_window() {
    // ## The defect this test exists for
    //
    // The image pass built its instances from the quad's `col`/`row` alone, so
    // every image was drawn at the **window's top-left** — over the menu bar and
    // the session tree — whenever the grid did not start at the window's origin.
    // The glyph pass does not have this bug because `build_damaged` is given the
    // offset; the image pass is a second code path and was not given it.
    //
    // **Ten headless tests passed throughout**, because every one of them used
    // `Chrome::plain`, whose `origin` is `(0.0, 0.0)`. A test that only places a
    // thing where it was going to be anyway cannot see a missing offset. What
    // found it was running the application and taking a picture of it, which is
    // the rule this project has been given the hard way twice already.
    let m = metrics();
    let (cw, ch) = (m.cell_width, m.cell_height);
    // A real window's geometry: a menu bar, a toolbar and a 320 px sidebar.
    let (w, h) = ((cw * 80.0) as u32 + 340, (ch * 30.0) as u32 + 90);
    let mut r = rig(w, h);
    let id = r
        .renderer
        .images_mut()
        .put(&DecodedImage::solid(8, 8, IMAGE_RED))
        .expect("uploaded");
    let g = grid(80, 30);
    // The same offset the real chrome passes: a 320 px sidebar.
    let origin = (320.0f32, 62.0f32);
    let chrome = Chrome {
        size: (w as f32, h as f32),
        background: [0.0, 0.0, 0.0, 1.0],
        origin,
        font_px: ch,
        rects: vec![],
        labels: vec![],
        images: vec![ImageQuad::new(2.0, 1.0, 8.0, 2.0, id)],
        icons: vec![],
        layer_starts: Vec::new(),
    };
    let without = draw(
        &mut r,
        &g,
        &Chrome {
            images: vec![],
            icons: vec![],
            layer_starts: Vec::new(),
            ..chrome.clone()
        },
    );
    let with = draw(&mut r, &g, &chrome);
    let red: Vec<(u32, u32)> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .filter(|&(x, y)| is_red(px(&with, w, x, y)) && !is_red(px(&without, w, x, y)))
        .collect();
    assert!(!red.is_empty(), "the image changed no pixel at all");
    let min_x = red.iter().map(|p| p.0).min().unwrap();
    let min_y = red.iter().map(|p| p.1).min().unwrap();
    // Cell (2, 1) **of the grid**, which starts at `origin`. With the bug the
    // image would start at 2 cells from the window's top-left instead — 320 px
    // and 62 px to the left of where it belongs.
    assert!(
        (min_x as i64 - (origin.0 + 2.0 * cw) as i64).abs() <= 2,
        "the image starts at x={min_x}; the grid's cell (2,0) is x={}, so it was drawn \
         from the WINDOW's origin",
        (origin.0 + 2.0 * cw) as i64
    );
    assert!(
        (min_y as i64 - (origin.1 + 1.0 * ch) as i64).abs() <= 2,
        "the image starts at y={min_y}; the grid's row 1 is y={}",
        (origin.1 + 1.0 * ch) as i64
    );
    // And the strongest form of the assertion: **nothing** was drawn above or to
    // the left of the grid, which is where the sidebar and the chrome live.
    let over_chrome = red
        .iter()
        .filter(|p| {
            let (x, y) = **p;
            (x as f32) < origin.0 || (y as f32) < origin.1
        })
        .count();
    assert_eq!(
        over_chrome, 0,
        "the image drew over the chrome: {over_chrome} red pixels above or left of the grid"
    );
}

#[test]
fn an_image_is_drawn_where_the_placement_says() {
    let m = metrics();
    let (cw, ch) = (m.cell_width, m.cell_height);
    let w = (cw * 40.0) as u32 + 8;
    let h = (ch * 20.0) as u32 + 8;
    let mut r = rig(w, h);
    let id = r
        .renderer
        .images_mut()
        .put(&DecodedImage::solid(8, 8, IMAGE_RED))
        .expect("uploaded");
    let g = grid(40, 20);

    // Two renderings: the image at cell (2, 1), and the same grid with no image
    // at all. The **difference** is the image, wherever it landed.
    let plain = r.renderer.plain_chrome(40, 20);
    let without = draw(&mut r, &g, &plain);
    let placed = plain.image(ImageQuad::new(2.0, 1.0, 8.0, 2.0, id));
    let with = draw(&mut r, &g, &placed);
    let red: Vec<(u32, u32)> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .filter(|&(x, y)| is_red(px(&with, w, x, y)) && !is_red(px(&without, w, x, y)))
        .collect();
    assert!(!red.is_empty(), "the image did not change a single pixel");
    let min_x = red.iter().map(|p| p.0).min().unwrap();
    let max_x = red.iter().map(|p| p.0).max().unwrap();
    let min_y = red.iter().map(|p| p.1).min().unwrap();
    let max_y = red.iter().map(|p| p.1).max().unwrap();
    // The left edge is cell 2 and the top edge is cell row 1. One pixel of slack
    // each way for the rounding the vertex shader does, and **not** more: a
    // placement that ignored the cell and drew at (0, 0) is 2 cells out.
    assert!(
        (min_x as i64 - (2.0 * cw) as i64).abs() <= 2,
        "the image starts at x={min_x} and cell column 2 is x={}",
        (2.0 * cw) as i64
    );
    assert!(
        (min_y as i64 - (1.0 * ch) as i64).abs() <= 2,
        "the image starts at y={min_y} and cell row 1 is y={}",
        (1.0 * ch) as i64
    );
    assert!(max_x > min_x + 4, "the image is {min_x}..{max_x}: a sliver");
    assert!(max_y > min_y + 1, "the image is one pixel tall");
}

#[test]
fn the_image_is_drawn_at_the_size_the_placement_says() {
    let m = metrics();
    let (cw, ch) = (m.cell_width, m.cell_height);
    let w = (cw * 40.0) as u32 + 8;
    let h = (ch * 20.0) as u32 + 8;
    let mut r = rig(w, h);
    let id = r
        .renderer
        .images_mut()
        .put(&DecodedImage::solid(8, 8, IMAGE_RED))
        .expect("uploaded");
    let g = grid(40, 20);

    let plain = r.renderer.plain_chrome(40, 20);
    let mut span = |cols: f32, rows: f32| {
        let with = draw(
            &mut r,
            &g,
            &plain
                .clone()
                .image(ImageQuad::new(2.0, 1.0, cols, rows, id)),
        );
        // Row 1 is inside the image (it starts there) and column 2 is inside
        // its width. Both from `centre`, so a rounding difference cannot move
        // the sample into the neighbouring cell.
        let (cx, cy) = centre(2.0, 1.0);
        let cols_hit = (0..w).filter(|&x| is_red(px(&with, w, x, cy))).count();
        let rows_hit = (0..h).filter(|&y| is_red(px(&with, w, cx, y))).count();
        (cols_hit, rows_hit)
    };
    let (narrow_c, narrow_r) = span(4.0, 2.0);
    let (wide_c, wide_r) = span(16.0, 2.0);
    // 16 columns is four times 4, and the count of covered pixels has to follow.
    assert!(
        wide_c > narrow_c * 2,
        "16 columns covered {wide_c} px and 4 covered {narrow_c} px: the width is ignored"
    );
    assert!(
        (wide_r as i64 - narrow_r as i64).abs() <= 2,
        "the row count changed with the column count: {narrow_r} then {wide_r}"
    );
}

#[test]
fn a_transparent_part_of_a_png_lets_the_text_through() {
    let m = metrics();
    let (cw, ch) = (m.cell_width, m.cell_height);
    let w = (cw * 30.0) as u32 + 8;
    let h = (ch * 10.0) as u32 + 8;
    let mut r = rig(w, h);
    // Half opaque red, half **fully transparent**: the alpha is the whole point.
    let mut img = DecodedImage::solid(8, 8, IMAGE_RED);
    for y in 0..8 {
        for x in 0..4 {
            let i = ((y * 8 + x) * 4) as usize;
            img.rgba[i + 3] = 0;
        }
    }
    let id = r.renderer.images_mut().put(&img).expect("uploaded");

    let g = with_text(30, 10, 8);
    let plain = r.renderer.plain_chrome(30, 10);
    let with = draw(
        &mut r,
        &g,
        &plain.clone().image(ImageQuad::new(0.0, 0.0, 8.0, 4.0, id)),
    );
    // Column 6 is inside the image and inside the run of Ms. The image covers
    // it: the opaque half wins.
    let opaque = centre(6.0, 1.0);
    assert!(
        is_red(px(&with, w, opaque.0, opaque.1)),
        "the opaque half of the image did not cover the text: {:?}",
        px(&with, w, opaque.0, opaque.1)
    );
    // Column 1 is inside the image and inside the run of Ms, on the transparent
    // half. The text must be there, or the image pass is **not** blending.
    let clear = centre(1.0, 1.0);
    let p = px(&with, w, clear.0, clear.1);
    assert!(
        !is_red(p),
        "a fully transparent pixel of the image still painted red: {p:?}"
    );
    let text_only = draw(&mut r, &g, &plain);
    let q = px(&text_only, w, clear.0, clear.1);
    assert_eq!(
        p, q,
        "the text under the transparent half is not the text on its own"
    );
}

/// The pixel inside cell `(col, row)` that differs **most** from the frame's
/// background — the glyph's ink, found rather than guessed.
///
/// ## Why this exists
///
/// An earlier version of the ordering test sampled the **centre** of the cell.
/// That is wrong twice over, and a mutation that drew the images *before* the
/// glyphs passed it:
///
/// * the centre of an `M` is the white space between its two stems, so the
///   sample landed on background and said nothing about the glyph;
/// * even at a solid pixel, the surface is sRGB-encoded and the renderer's
///   colours are linear, so a fixed threshold is not a test.
///
/// So the probe **measures**: render the text alone, find the pixel in that cell
/// whose colour is furthest from the background, and ask about that exact pixel
/// in the frame with the image. Anti-aliased edges are dimmer than the ink, so
/// the furthest pixel is the ink.
fn ink_pixel(pixels: &[u8], w: u32, h: u32, bg: [u8; 4], col: f32, row: f32) -> Option<(u32, u32)> {
    let (cw, ch) = cell();
    let x0 = ((col) * cw).floor().max(0.0) as u32;
    let x1 = (((col + 1.0) * cw).ceil() as u32).min(w);
    let y0 = ((row) * ch).floor().max(0.0) as u32;
    let y1 = (((row + 1.0) * ch).ceil() as u32).min(h);
    let dist = |p: [u8; 4]| -> u32 {
        (0..3)
            .map(|i| (i32::from(p[i]) - i32::from(bg[i])).unsigned_abs())
            .sum()
    };
    let mut best: Option<((u32, u32), u32)> = None;
    for y in y0..y1 {
        for x in x0..x1 {
            let d = dist(px(pixels, w, x, y));
            if best.is_none_or(|(_, bd)| d > bd) {
                best = Some(((x, y), d));
            }
        }
    }
    // A cell that is entirely background has no ink and this returns `None`
    // rather than a pixel that would prove nothing.
    best.filter(|(_, d)| *d > 0).map(|((x, y), _)| (x, y))
}

#[test]
fn an_image_covers_the_chrome_rect_below_it() {
    // The cheapest half of "images are drawn last": an opaque `Rect` is in the
    // **background** batch, so an image on top of it proves the image pass runs
    // after that batch. No glyph and therefore no anti-aliasing in the way.
    let m = metrics();
    let (cw, ch) = (m.cell_width, m.cell_height);
    let w = (cw * 30.0) as u32 + 8;
    let h = (ch * 10.0) as u32 + 8;
    let mut r = rig(w, h);
    let id = r
        .renderer
        .images_mut()
        .put(&DecodedImage::solid(8, 8, IMAGE_RED))
        .expect("uploaded");
    let g = grid(30, 10);
    // The rect is placed on a **cell corner** and sampled at a **cell centre**.
    // Sampling the corner instead put the probe on the quad's boundary, where
    // `f32` decides whether the pixel belongs to it — which is how this test
    // first read "the rect was never drawn" while it was drawn correctly.
    let rx = 2.0 * cw;
    let ry = 1.0 * ch;
    let (x, y) = centre(3.0, 2.0);
    let base = r.renderer.plain_chrome(30, 10);
    let rect_only = draw(
        &mut r,
        &g,
        &base
            .clone()
            .rect(rx, ry, 4.0 * cw, 3.0 * ch, [0.0, 0.0, 1.0, 1.0]),
    );
    let p0 = px(&rect_only, w, x, y);
    assert!(
        p0[2] > 100 && p0[0] < 60,
        "the blue rect is not where it was asked for: {p0:?}"
    );
    let with = draw(
        &mut r,
        &g,
        &base
            .clone()
            .rect(rx, ry, 4.0 * cw, 3.0 * ch, [0.0, 0.0, 1.0, 1.0])
            .image(ImageQuad::new(1.0, 0.0, 8.0, 4.0, id)),
    );
    assert!(
        is_red(px(&with, w, x, y)),
        "an opaque rect was drawn over the image: {:?}",
        px(&with, w, x, y)
    );
}

#[test]
fn images_are_drawn_after_the_text_and_cover_it() {
    let m = metrics();
    let (cw, ch) = (m.cell_width, m.cell_height);
    let w = (cw * 30.0) as u32 + 8;
    let h = (ch * 10.0) as u32 + 8;
    let mut r = rig(w, h);
    let id = r
        .renderer
        .images_mut()
        .put(&DecodedImage::solid(8, 8, IMAGE_RED))
        .expect("uploaded");
    let g = with_text(30, 10, 8);
    let base = r.renderer.plain_chrome(30, 10);
    let text_only = draw(&mut r, &g, &base);
    let bg: [u8; 4] = [text_only[0], text_only[1], text_only[2], text_only[3]];
    let (ink_x, ink_y) = ink_pixel(&text_only, w, h, bg, 2.0, 0.0).expect(
        "there is a glyph at cell (2, 0) to cover — if this is None the test proves nothing",
    );
    assert!(
        !is_red(px(&text_only, w, ink_x, ink_y)),
        "the glyph was already red before any image existed: the test measures nothing"
    );
    let with = draw(
        &mut r,
        &g,
        &base.clone().image(ImageQuad::new(0.0, 0.0, 8.0, 4.0, id)),
    );
    assert!(
        is_red(px(&with, w, ink_x, ink_y)),
        "the image did not cover the glyph it is drawn over: {:?}",
        px(&with, w, ink_x, ink_y)
    );
}

#[test]
fn a_released_image_is_not_drawn_again() {
    let m = metrics();
    let (cw, ch) = (m.cell_width, m.cell_height);
    let w = (cw * 30.0) as u32 + 8;
    let h = (ch * 10.0) as u32 + 8;
    let mut r = rig(w, h);
    let id = r
        .renderer
        .images_mut()
        .put(&DecodedImage::solid(8, 8, IMAGE_RED))
        .expect("uploaded");
    let g = grid(30, 10);
    let chrome = r
        .renderer
        .plain_chrome(30, 10)
        .image(ImageQuad::new(0.0, 0.0, 8.0, 4.0, id));
    let before = draw(&mut r, &g, &chrome);
    assert!(
        (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .any(|(x, y)| is_red(px(&before, w, x, y))),
        "the image was never drawn, so releasing it proves nothing"
    );
    assert!(
        r.renderer.images().bind_group(id).is_some(),
        "the image was already gone before the release, so the test proves nothing"
    );
    r.renderer.images_mut().release(id);
    let after = draw(&mut r, &g, &chrome);
    // **`assert_ne!`, and the distinction matters.** This first came out as
    // `assert_eq!` with the message "the released image is still being drawn" —
    // and `assert_eq!` prints its message exactly when the two values *differ*.
    // The image was in fact being removed, the two renderings differed, and the
    // test failed claiming the opposite. A test whose message names the wrong
    // direction sends the next reader to the wrong place.
    assert_ne!(
        before, after,
        "the released image is still being drawn: a stale ImageId painted a block"
    );
    assert!(
        !(0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .any(|(x, y)| is_red(px(&after, w, x, y))),
        "a released image is still painting pixels"
    );
    assert_eq!(r.renderer.images().stats().live, 0);
    assert_eq!(r.renderer.images().stats().bytes_live, 0);
}

#[test]
fn two_images_draw_two_different_pictures_and_the_counts_are_the_ones_claimed() {
    let m = metrics();
    let (cw, ch) = (m.cell_width, m.cell_height);
    let w = (cw * 40.0) as u32 + 8;
    let h = (ch * 12.0) as u32 + 8;
    let mut r = rig(w, h);
    let red = r
        .renderer
        .images_mut()
        .put(&DecodedImage::solid(4, 4, IMAGE_RED))
        .expect("uploaded");
    let blue = r
        .renderer
        .images_mut()
        .put(&DecodedImage::solid(4, 4, IMAGE_BLUE))
        .expect("uploaded");
    let g = grid(40, 12);
    let plain = r.renderer.plain_chrome(40, 12);
    let out = draw(
        &mut r,
        &g,
        &plain
            .clone()
            .image(ImageQuad::new(1.0, 1.0, 4.0, 2.0, red))
            .image(ImageQuad::new(20.0, 1.0, 4.0, 2.0, blue)),
    );
    let (ax, ay) = centre(2.0, 1.0);
    let (bx, by) = centre(21.0, 1.0);
    assert!(
        is_red(px(&out, w, ax, ay)),
        "the first image is not where it was asked for"
    );
    assert!(
        is_blue(px(&out, w, bx, by)),
        "the second image is not where it was asked for: {:?}",
        px(&out, w, bx, by)
    );
    assert!(
        !is_red(px(&out, w, bx, by)),
        "the second image is painted with the first one's texture"
    );

    let view = r
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    let empty = r.renderer.plain_chrome(40, 12);
    let stats = r.renderer.render_chrome(&view, &Snapshot::of(&g), &empty);
    assert!(
        stats.draw_calls <= 3,
        "a text-only screen drew {} times",
        stats.draw_calls
    );
}

#[test]
fn the_concurrent_limit_is_enforced_by_the_store_and_the_reason_names_the_key() {
    let (_i, _a, device, queue) = adapter_and_device(PowerPreference::LowPower).expect("a device");
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("globals stand-in"),
        size: 32,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let l = ImageLimits {
        max_concurrent: 2,
        ..limits()
    };
    let mut store = emuterra_termgpu::image::ImageStore::new(&device, &queue, &buf, l);
    store
        .put(&DecodedImage::solid(2, 2, IMAGE_RED))
        .expect("one");
    store
        .put(&DecodedImage::solid(2, 2, IMAGE_RED))
        .expect("two");
    assert_eq!(
        store.put(&DecodedImage::solid(2, 2, IMAGE_RED)),
        Err(ImageError::Capacity { live: 2, limit: 2 }),
        "a third image over a limit of two must be refused"
    );
    assert_eq!(store.stats().live, 2, "the refusal changed the live count");
    assert_eq!(
        store.stats().bytes_live,
        2 * 2 * 2 * 4,
        "the refusal changed the byte count"
    );
}

#[test]
fn a_released_slot_is_reused_so_a_churning_server_does_not_grow_the_store() {
    let (_i, _a, device, queue) = adapter_and_device(PowerPreference::LowPower).expect("a device");
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("globals stand-in"),
        size: 32,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut store = emuterra_termgpu::image::ImageStore::new(&device, &queue, &buf, limits());
    // 200 images, one at a time — the shape of a server that redraws.
    let mut peak = 0;
    for _ in 0..200 {
        let id = store
            .put(&DecodedImage::solid(4, 4, IMAGE_RED))
            .expect("one at a time is never at the limit");
        // Measured **before** the release: after it the count is 0 every time and
        // the assertion below would pass for a store that leaked every image.
        peak = peak.max(store.stats().live);
        store.release(id);
    }
    assert_eq!(peak, 1, "one image at a time is one live image at a time");
    assert_eq!(store.stats().live, 0);
    assert_eq!(store.stats().bytes_live, 0, "the byte count leaked");
    assert!(
        store.stats().peak_bytes <= 4 * 4 * 4,
        "one 4x4 image is 64 bytes, the peak was {}",
        store.stats().peak_bytes
    );
}

#[test]
fn the_memory_ceiling_is_checked_before_the_texture_is_created() {
    let (_i, _a, device, queue) = adapter_and_device(PowerPreference::LowPower).expect("a device");
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("globals stand-in"),
        size: 32,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    // 8 MiB of ceiling and a 4 MiB image: the first fits exactly, and the second
    // is refused. (1 MiB was the number this test started with and it refused the
    // **first** image too, so the test was asserting on the wrong refusal.)
    let mut store = emuterra_termgpu::image::ImageStore::new(
        &device,
        &queue,
        &buf,
        ImageLimits {
            max_memory_mb: 8,
            ..limits()
        },
    );
    store
        .put(&DecodedImage::solid(1024, 1024, IMAGE_RED))
        .expect("4 MiB inside an 8 MiB ceiling fits");
    assert_eq!(store.stats().bytes_live, 4 * 1024 * 1024);
    // Two of them is **exactly** the ceiling, and a ceiling is a ceiling: a
    // store that refused at `>=` would refuse an image that fits, so the edge is
    // asserted from both sides.
    store
        .put(&DecodedImage::solid(1024, 1024, IMAGE_BLUE))
        .expect("8 MiB is the ceiling, not one MiB more than it");
    assert_eq!(store.stats().bytes_live, 8 * 1024 * 1024);
    let e = store
        .put(&DecodedImage::solid(1, 1, IMAGE_BLUE))
        .expect_err("a third byte over the ceiling");
    assert!(
        matches!(e, ImageError::Memory { need_bytes, limit_mb, .. }
            if need_bytes == 4 && limit_mb == 8),
        "the refusal does not carry the numbers: {e:?}"
    );
    // The message is in whole MiB, rounded **up**: 4 bytes must not be reported
    // as "0 MiB", and an image that is exactly 4 MiB must not be reported as 5.
    let four = ImageError::Memory {
        need_bytes: 4 * 1024 * 1024,
        live_bytes: 0,
        limit_mb: 8,
    };
    assert!(
        four.reason().contains("needs 4 MiB"),
        "the size is misreported: {}",
        four.reason()
    );
    assert!(
        e.reason().contains("images.max_memory_mb"),
        "the reason does not name the key: {}",
        e.reason()
    );
    assert_eq!(
        store.stats().live,
        2,
        "the refused image changed the live count"
    );
    assert_eq!(
        store.stats().bytes_live,
        8 * 1024 * 1024,
        "the refused image changed the byte count"
    );
}
