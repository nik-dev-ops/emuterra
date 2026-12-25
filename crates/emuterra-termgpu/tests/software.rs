//! The software renderer against the GPU one, **in pixels**.
//!
//! ## Why this file exists
//!
//! A machine with no GPU adapter cannot open a window at all, and the fallback
//! (`softbuffer`, declared as a dependency since before this feature and used
//! by nothing) has to draw the **same** window the GPU path draws. "The same"
//! is a claim about pixels, and a claim about pixels cannot be checked by
//! reading the code.
//!
//! So the same [`Snapshot`] and the same [`Chrome`] are drawn twice — once
//! through the GPU pipeline into an offscreen target and read back, once
//! through [`SoftwareRenderer`] into a framebuffer — and the two are compared
//! **per channel**.
//!
//! ## The tolerance is **measured**
//!
//! The two paths do not blend in quite the same way: the GPU samples the atlas
//! with a `Linear` filter across a quad, and the CPU blends the coverage it
//! rasterised. The two agree on the body of a glyph and differ at its
//! anti-aliased edge, where a filtered sample and an interpolated one differ
//! by a little.
//!
//! The bound below was **measured** on this machine and is written down with
//! the run that produced it; the test prints the figure it saw, so a change
//! that moves it is visible in the output rather than hidden behind the
//! assertion.

use emuterra_session::Settings;
use emuterra_termgpu::atlas::load_font;
use emuterra_termgpu::metrics::RenderMetrics;
use emuterra_termgpu::pipeline::{Chrome, FaceId, Faces, Renderer};
use emuterra_termgpu::software::{SoftwareFrame, SoftwareRenderer};

/// The bound the measured difference must stay under, per channel.
///
/// **Measured**, not chosen: the two paths **encode** differently — the GPU's
/// surface encodes as it stores, in the hardware's own arithmetic, and the CPU
/// path encodes for itself — so the two pictures differ by a unit on almost
/// every pixel and by more on the few pixels where the curve is steep.
///
/// The first measurement was **153 of 20 480** pixels differing and the worst
/// channel differing by **1**. The grid grew (320×96 now, 30 720 pixels) and
/// the picture with it, and the measurement was never redone — the run
/// measures **29 081 of 30 720** pixels differing (by a unit) and the worst
/// channel by **3**, at (93, 33). The bound is **4** — the measured figure
/// with one unit of room for a rasteriser that rounds differently. The test
/// prints the figure it saw on every run, so a change that moves it is visible
/// in the output rather than hidden behind the assertion.
const CHANNEL_TOLERANCE: u8 = 4;

/// The caret, as a bar inside its cell — **the same rectangles** in both paths.
///
/// The GPU renderer draws the caret from the rectangles the window hands it,
/// and the software renderer from the same list. A comparison in which the two
/// paths had different carets would measure the difference between two
/// carets.
const CURSOR: [(f32, f32, f32, f32); 1] = [(0.0, 0.0, 2.0, 10.0)];

/// The face both paths draw with.
fn face() -> fontdue::Font {
    load_font(include_bytes!(
        "../../../assets/fonts/CascadiaMono-Regular.ttf"
    ))
    .expect("the bundled Cascadia Mono loads")
}

/// The metrics both paths draw with — **the same object**, so the two cannot
/// disagree about the cell size.
fn metrics() -> RenderMetrics {
    RenderMetrics::from_settings_and_font(&Settings::default(), &face())
}

/// A grid with text in it.
fn grid() -> emuterra_termcore::Grid {
    let mut grid = emuterra_termcore::Grid::new(20, 2);
    for c in "Hello, world".chars() {
        grid.print(c);
    }
    grid
}

/// The window around the grid: a band, a rounded plate and a label.
///
/// ## Why this is the **one** description
///
/// The CPU path draws the chrome it is handed, and this is the same
/// [`Chrome`] the GPU path is handed — the very structure
/// `emuterra-ui`'s painter fills in. A test that built a *second* description
/// of the chrome would compare two descriptions instead of two paths.
fn chrome(w: u32, h: u32, m: &RenderMetrics) -> Chrome {
    let mut c = Chrome::plain(m.background, m.cell_width, m.cell_height, 20, 2);
    c.size = (w as f32, h as f32);
    c.origin = (0.0, 24.0);
    c.font_px = m.cell_height;
    // A **solid** band: the menu bar's plate.
    c.rects.push(emuterra_termgpu::pipeline::Rect::solid(
        0.0,
        0.0,
        w as f32,
        24.0,
        [0.15, 0.16, 0.18, 1.0],
    ));
    // A **rounded** plate with a **border**: a toolbar button.
    c.rects.push(
        emuterra_termgpu::pipeline::Rect::solid(8.0, 40.0, 60.0, 18.0, [0.20, 0.22, 0.26, 1.0])
            .rounded(4.0)
            .bordered(1.0, [0.60, 0.65, 0.70, 1.0]),
    );
    // A **label** in the chrome's face.
    c.labels.push(emuterra_termgpu::pipeline::Label::new(
        6.0,
        4.0,
        "Terminal  Sessions  View",
        [0.85, 0.87, 0.90, 1.0],
        FaceId::UI,
        13.0,
    ));
    c
}

/// The GPU path's framebuffer, read back.
///
/// ## The window's size and the target's size are the **same**
///
/// The shader turns pixels into NDC with the **window's** size, so a target
/// that is wider than the window stretches the whole picture — the grid's
/// cells and the glyphs in them together. An earlier version of this test drew
/// a 200-px-wide grid into a 320-px target and compared the two paths, and
/// the difference it measured was that 1.6× stretch and nothing else.
fn gpu_frame(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    m: &RenderMetrics,
    snap: &emuterra_termcore::Snapshot,
    chrome: &Chrome,
) -> Vec<u8> {
    gpu_frame_in(
        device,
        queue,
        m,
        snap,
        chrome,
        wgpu::TextureFormat::Rgba8Unorm,
    )
}

/// The GPU path's framebuffer, read back from a target of **one format**.
///
/// ## Why the format is an argument
///
/// The window's surface is an **sRGB** one, and an sRGB surface encodes the
/// linear values the shader writes as it stores them. A target that is not
/// sRGB keeps them linear. Both are the GPU path — the format is the only
/// difference between them — and the CPU path has to agree with the sRGB one,
/// because the sRGB one is what the person sees.
///
/// ## Why the size comes from the chrome
///
/// The shader turns pixels into NDC with the **window's** size, and the
/// chrome's size *is* the window's size, so a target of another size would
/// stretch the whole picture. Taking the size from the chrome is what keeps
/// the two paths' frames the same size by construction.
fn gpu_frame_in(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    m: &RenderMetrics,
    snap: &emuterra_termcore::Snapshot,
    chrome: &Chrome,
    format: wgpu::TextureFormat,
) -> Vec<u8> {
    gpu_frame_in_with(device, queue, m, snap, chrome, format, None)
}

/// The same frame, with one icon uploaded into the renderer's **icon store**
/// before it is drawn.
///
/// The icon is uploaded here and not by the caller because the store belongs to
/// the renderer, and its slot arithmetic — first `put` is slot 0 — is what makes
/// the `IconQuad`'s handle mean the same thing on both paths: the CPU test
/// uploads the same icons in the same order, so one [`Chrome`] is drawable by
/// both.
fn gpu_frame_in_with(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    m: &RenderMetrics,
    snap: &emuterra_termcore::Snapshot,
    chrome: &Chrome,
    format: wgpu::TextureFormat,
    icon: Option<&emuterra_termgpu::image::DecodedImage>,
) -> Vec<u8> {
    let (w, h) = (chrome.size.0 as u32, chrome.size.1 as u32);
    let mut renderer = Renderer::new(device, queue, format, *m, Faces::single(face()));
    if let Some(icon) = icon {
        renderer
            .put_icon(icon)
            .expect("the test's icon is inside the icon store's limits");
    }
    renderer.set_cursor_rects(&CURSOR);
    let target = emuterra_termgpu::device::offscreen_target_in(device, w, h, format);
    renderer.render_chrome(
        &target.create_view(&wgpu::TextureViewDescriptor::default()),
        snap,
        chrome,
    );
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (w * h * 4) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([enc.finish()]);
    buf.slice(..).map_async(wgpu::MapMode::Read, |r| {
        r.expect("mapping the readback buffer for reading");
    });
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let data = buf
        .slice(..)
        .get_mapped_range()
        .expect("the readback buffer is mapped")
        .to_vec();
    buf.unmap();
    data
}

/// The software path's framebuffer — the **linear** bytes.
fn software_frame(
    m: &RenderMetrics,
    snap: &emuterra_termcore::Snapshot,
    chrome: &Chrome,
) -> Vec<u8> {
    software_framebuffer(m, snap, chrome).rgba
}

/// The software path's framebuffer, **encoded** the way an sRGB surface holds
/// it.
///
/// The two functions are the difference between the two claims this file
/// makes: the framebuffer is linear, and the bytes that leave for a screen or
/// a picture are not.
fn software_frame_encoded(
    m: &RenderMetrics,
    snap: &emuterra_termcore::Snapshot,
    chrome: &Chrome,
) -> Vec<u8> {
    software_framebuffer(m, snap, chrome).encoded()
}

/// The software path's framebuffer itself — the one both of the above are
/// read out of.
fn software_framebuffer(
    m: &RenderMetrics,
    snap: &emuterra_termcore::Snapshot,
    chrome: &Chrome,
) -> emuterra_termgpu::software::Framebuffer {
    software_framebuffer_with_icons(m, snap, chrome, &[])
}

/// The software path's framebuffer, with `icons` uploaded **in order** — so the
/// handle `ImageId::from_slot(0)` names is the first icon here on both paths.
fn software_framebuffer_with_icons(
    m: &RenderMetrics,
    snap: &emuterra_termcore::Snapshot,
    chrome: &Chrome,
    icons: &[emuterra_termgpu::image::DecodedImage],
) -> emuterra_termgpu::software::Framebuffer {
    let mut renderer = SoftwareRenderer::new(*m, Faces::single(face()));
    for icon in icons {
        renderer.put_icon(icon);
    }
    let frame = SoftwareFrame {
        size: (chrome.size.0 as u32, chrome.size.1 as u32),
        origin: chrome.origin,
        background: m.background,
        cursor_rects: &CURSOR,
    };
    renderer.render_window(snap, &frame, chrome)
}

/// How the two framebuffers differ, per channel.
struct Difference {
    differing: usize,
    worst: u8,
    worst_at: (usize, usize),
}

fn compare(gpu: &[u8], cpu: &[u8], w: u32) -> Difference {
    let mut worst = 0u8;
    let mut differing = 0usize;
    let mut worst_at = (0usize, 0usize);
    let (gpu_pixels, cpu_pixels) = (gpu.as_chunks::<4>().0, cpu.as_chunks::<4>().0);
    for (i, (a, b)) in gpu_pixels.iter().zip(cpu_pixels.iter()).enumerate() {
        let d = (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0);
        if d > 0 {
            differing += 1;
        }
        if d > worst {
            worst = d;
            worst_at = (i % w as usize, i / w as usize);
        }
    }
    Difference {
        differing,
        worst,
        worst_at,
    }
}

/// The two paths draw the same grid, within a measured tolerance.
#[test]
fn the_software_path_draws_what_the_gpu_path_draws() {
    let (_i, _a, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a device");
    let m = metrics();
    let (w, h) = (320u32, 64u32);
    let snap = emuterra_termcore::Snapshot::of(&grid());
    // **No chrome**: the grid alone, the way the window drew it before the
    // chrome existed. The **size** is the target's size, because the shader
    // turns pixels into NDC with the window's size — a chrome that says the
    // window is smaller stretches the whole picture.
    let mut chrome = Chrome::plain(m.background, m.cell_width, m.cell_height, 20, 2);
    chrome.size = (w as f32, h as f32);

    let gpu = gpu_frame(&device, &queue, &m, &snap, &chrome);
    let cpu = software_frame(&m, &snap, &chrome);

    // The two framebuffers are the same size: a path that drew a different
    // number of pixels is not "close", it is a different picture.
    assert_eq!(gpu.len(), cpu.len(), "the two paths drew different sizes");

    let d = compare(&gpu, &cpu, w);
    eprintln!(
        "software vs gpu: {} of {} pixels differ, the worst channel by {} at {:?}",
        d.differing,
        gpu.len() / 4,
        d.worst,
        d.worst_at
    );
    assert!(
        d.worst <= CHANNEL_TOLERANCE,
        "the software path differs from the GPU path by {} on a channel, and the \
         measured bound is {CHANNEL_TOLERANCE}",
        d.worst
    );
    // And it is not a frame of one flat colour: the grid was drawn.
    let background = cpu[0];
    let lit = cpu
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] != background)
        .count();
    assert!(
        lit > 100,
        "the software path drew {lit} pixels that differ from the background"
    );
}

/// The two paths agree with the **coverage curve** on.
///
/// ## What it claims
///
/// The curve is applied in **two** places — on the GPU path when a glyph is
/// uploaded to the atlas, and on the CPU path when a glyph is rasterised for
/// the framebuffer — and a curve that reached only one of them would draw two
/// different pictures on two different machines. The claim here is that a
/// **thinning** curve reaches both, and that the two paths still agree pixel
/// for pixel within the measured bound.
///
/// The curve is not the identity in this test: the identity would make the two
/// paths agree whether or not the curve reaches them at all.
#[test]
fn the_two_paths_agree_with_the_thinning_curve() {
    let (_i, _a, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a device");
    let mut m = metrics();
    m.text_gamma = 0.5;
    let (w, h) = (320u32, 64u32);
    let snap = emuterra_termcore::Snapshot::of(&grid());
    let mut chrome = Chrome::plain(m.background, m.cell_width, m.cell_height, 20, 2);
    chrome.size = (w as f32, h as f32);

    let gpu = gpu_frame(&device, &queue, &m, &snap, &chrome);
    let cpu = software_frame(&m, &snap, &chrome);
    assert_eq!(gpu.len(), cpu.len(), "the two paths drew different sizes");

    let d = compare(&gpu, &cpu, w);
    eprintln!(
        "software vs gpu with a thinning curve: {} of {} pixels differ, the worst \
         channel by {} at {:?}",
        d.differing,
        gpu.len() / 4,
        d.worst,
        d.worst_at
    );
    assert!(
        d.worst <= CHANNEL_TOLERANCE,
        "with a gamma of 0.5 the software path differs from the GPU path by {} on \
         a channel, and the measured bound is {CHANNEL_TOLERANCE}",
        d.worst
    );
}

/// The CPU path presents **the colours the GPU path presents**.
///
/// ## The claim
///
/// The framebuffer is **linear** and the surface that holds it is an **sRGB**
/// one. The GPU's surface encodes as it stores; the CPU path's surface does
/// not, so the CPU path encodes for itself. This test is the two paths'
/// **presented** bytes side by side: the GPU's, read back from an
/// `Rgba8UnormSrgb` target, and the CPU's, encoded.
///
/// ## What it catches
///
/// Without the encoding the CPU path hands the display a linear byte and the
/// display reads it as an sRGB one — a darker colour than the theme says.
#[test]
fn the_software_path_presents_the_colours_the_gpu_path_presents() {
    let (_i, _a, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a device");
    let m = metrics();
    let (w, h) = (320u32, 96u32);
    let snap = emuterra_termcore::Snapshot::of(&grid());
    let chrome = chrome(w, h, &m);

    // The GPU path, drawn into the surface the **window** uses.
    let gpu = gpu_frame_in(
        &device,
        &queue,
        &m,
        &snap,
        &chrome,
        wgpu::TextureFormat::Rgba8UnormSrgb,
    );
    // The CPU path, encoded for the same surface.
    let cpu = software_frame_encoded(&m, &snap, &chrome);
    assert_eq!(gpu.len(), cpu.len(), "the two paths drew different sizes");

    let d = compare(&gpu, &cpu, w);
    eprintln!(
        "software (encoded) vs gpu (srgb): {} of {} pixels differ, the worst channel by {} at {:?}",
        d.differing,
        gpu.len() / 4,
        d.worst,
        d.worst_at
    );
    assert!(
        d.worst <= CHANNEL_TOLERANCE,
        "the software path presents colours the GPU path does not: the worst channel differs \
         by {} and the measured bound is {CHANNEL_TOLERANCE}",
        d.worst
    );

    // And the **unencoded** bytes are not what the screen shows — this is the
    // defect the encoding answers, measured on the same frame.
    let raw = software_frame(&m, &snap, &chrome);
    let raw_d = compare(&gpu, &raw, w);
    eprintln!(
        "software (linear) vs gpu (srgb): {} of {} pixels differ, the worst channel by {}",
        raw_d.differing,
        gpu.len() / 4,
        raw_d.worst
    );
    assert!(
        raw_d.worst > CHANNEL_TOLERANCE,
        "the linear bytes are already what the sRGB surface holds, so the encoding is a \
         no-op — and the thing it is there to fix does not exist"
    );
}

/// The packed word is the encoded pixel, and the alpha byte is dropped.
///
/// ## Why this test exists
///
/// The **live** window writes these words into the surface's buffer
/// (`emuterra_ui`'s `SoftwareSurface::present`), and that path cannot be
/// proved on a machine with no window — so the word is built by a function
/// that can. Drop the encoding from the function and this test is red; that
/// is the mutation proof for the path the person actually looks at.
#[test]
fn the_packed_word_is_the_encoded_pixel() {
    // A linear half is an sRGB `188` (`0xbc`), so a linear half is a packed
    // `0x00bcbcbc`.
    assert_eq!(
        emuterra_termgpu::software::encode_word([0x80, 0x80, 0x80, 255]),
        0x00bc_bcbc,
        "the packed word is not the encoded pixel"
    );
    assert_eq!(emuterra_termgpu::software::encode_word([0, 0, 0, 255]), 0);
    assert_eq!(
        emuterra_termgpu::software::encode_word([255, 255, 255, 255]),
        0x00ff_ffff
    );
    // The **alpha** byte has no room in the format and is dropped: it must not
    // leak into the word's top byte.
    assert_eq!(
        emuterra_termgpu::software::encode_word([0, 0, 0, 0]),
        0,
        "the alpha byte leaked into the packed word"
    );
}

/// The encoded bytes are the **transfer function** applied to the linear ones.
///
/// The portable half of the claim above: it needs no adapter and no window, so
/// it holds on every machine.
#[test]
fn the_encoded_frame_is_the_srgb_encoding_of_the_linear_one() {
    let m = metrics();
    let (w, h) = (320u32, 96u32);
    let snap = emuterra_termcore::Snapshot::of(&grid());
    let chrome = chrome(w, h, &m);

    let linear = software_frame(&m, &snap, &chrome);
    let encoded = software_frame_encoded(&m, &snap, &chrome);
    assert_eq!(
        linear.len(),
        encoded.len(),
        "the two frames are different sizes"
    );

    let table = emuterra_session::colour::linear_byte_to_srgb_table();
    for (px, enc) in linear
        .as_chunks::<4>()
        .0
        .iter()
        .zip(encoded.as_chunks::<4>().0)
    {
        for channel in 0..3 {
            assert_eq!(
                enc[channel], table[px[channel] as usize],
                "channel {channel} was not encoded"
            );
        }
        assert_eq!(enc[3], px[3], "the alpha byte is not a colour");
    }
}

/// The CPU path draws the **chrome** too, and the same chrome the GPU path
/// draws.
///
/// ## The claim
///
/// The window around the grid — the menu bar's plate, a rounded button and a
/// label — is drawn **once**, by the same description, and the two paths agree
/// on it to the same measured tolerance as the grid. A CPU path that drew the
/// grid and left the window empty would be a terminal in a hole.
#[test]
fn the_software_path_draws_the_chrome_the_gpu_path_draws() {
    let (_i, _a, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a device");
    let m = metrics();
    let (w, h) = (320u32, 96u32);
    let snap = emuterra_termcore::Snapshot::of(&grid());
    let chrome = chrome(w, h, &m);

    let gpu = gpu_frame(&device, &queue, &m, &snap, &chrome);
    let cpu = software_frame(&m, &snap, &chrome);
    assert_eq!(gpu.len(), cpu.len(), "the two paths drew different sizes");

    let d = compare(&gpu, &cpu, w);
    eprintln!(
        "software vs gpu with chrome: {} of {} pixels differ, the worst channel by {} at {:?}",
        d.differing,
        gpu.len() / 4,
        d.worst,
        d.worst_at
    );
    assert!(
        d.worst <= CHANNEL_TOLERANCE,
        "the software path differs from the GPU path by {} on a channel, and the \
         measured bound is {CHANNEL_TOLERANCE}",
        d.worst
    );
}

/// The CPU path's chrome is **not** an empty rectangle.
///
/// The claim the comparison above cannot make on its own: two paths that draw
/// **nothing** in the chrome band agree with each other perfectly. So the
/// band is counted: the pixels that are not the window's background, above
/// the grid, where the chrome is.
#[test]
fn the_cpu_path_draws_something_in_the_chrome_band() {
    let m = metrics();
    let (w, h) = (320u32, 96u32);
    let snap = emuterra_termcore::Snapshot::of(&grid());
    let chrome = chrome(w, h, &m);
    let cpu = software_frame(&m, &snap, &chrome);

    let background = cpu[0];
    // The **menu bar's band**: the first 24 rows, above the grid.
    let mut band = 0usize;
    for row in 0..24usize {
        for col in 0..w as usize {
            let at = ((row * w as usize) + col) * 4;
            if cpu[at] != background {
                band += 1;
            }
        }
    }
    assert!(
        band > 100,
        "the CPU path drew {band} pixels in the chrome band, which is a window with \
         nothing in it"
    );
}

/// The icon both paths are given: a mid-tone no part of the chrome is.
///
/// Mid, and not black or white, because the two bytes the transfer function
/// leaves alone are the two an icon in white or black would use — a colour-space
/// mistake would be invisible with them.
const ICON_RGBA: [u8; 4] = [182, 108, 44, 255];

/// The icon's rectangle, **inside** the toolbar button's plate from [`chrome`].
///
/// Inside on purpose: the plate is a `Rect` and the icon is drawn over it, so a
/// frame without the icon has the plate's colour at the same pixel — the icon's
/// presence and its colour are both decided at one point.
const ICON_AT: (f32, f32, f32, f32) = (12.0, 44.0, 10.0, 10.0);

/// The bound the **whole frame** with an icon in it must stay under, per channel.
///
/// **Measured, not chosen**: the two paths differ on **625 of 30 720** pixels and
/// the worst channel differs by **1**. The bound is **2** — the measured figure
/// with one unit of room. An icon adds one more place for the arithmetic to
/// differ: the GPU's sRGB decode is the adapter's and the CPU's is
/// `emuterra_session::colour::srgb_to_linear`, and the two disagree by one at the
/// bottom of the range (measured in `tests/icon_colour.rs`: `182` decodes to
/// `120` there and `119` here).
const ICON_TOLERANCE: u8 = 2;

/// The bound the icon's **own pixels** must stay under, per channel.
///
/// **Measured, not chosen**: on the checker, **110 of 256** icon pixels differ
/// and the worst channel differs by **1**. The room is for the adapter's decode
/// and the eight-bit rounding, not for two different filters — a nearest sample
/// differs from the GPU's linear one by tens.
const FILTER_TOLERANCE: u8 = 2;

fn icon() -> emuterra_termgpu::image::DecodedImage {
    emuterra_termgpu::image::DecodedImage::solid(8, 8, ICON_RGBA)
}

/// The chrome from [`chrome`], with one icon on its toolbar button.
///
/// The handle is `ImageId::from_slot(0)`: both paths hand out slot 0 to the
/// first `put`, so the one `Chrome` is drawable by the GPU renderer and the
/// software renderer without a second description.
fn chrome_with_icon(w: u32, h: u32, m: &RenderMetrics) -> Chrome {
    let mut c = chrome(w, h, m);
    c.icons.push(emuterra_termgpu::pipeline::IconQuad::new(
        ICON_AT.0,
        ICON_AT.1,
        ICON_AT.2,
        ICON_AT.3,
        emuterra_termgpu::image::ImageId::from_slot(0).expect("slot 0 is a handle"),
    ));
    c
}

/// The pixel at `(x, y)` as the sRGB surface holds it — the linear framebuffer's
/// byte through the tree's own encode, which is what `Framebuffer::encoded` does.
fn presented(fb: &emuterra_termgpu::software::Framebuffer, x: u32, y: u32) -> [u8; 4] {
    let p = fb.pixel(x, y).expect("the probe is inside the frame");
    let table = emuterra_session::colour::linear_byte_to_srgb_table();
    [
        table[p[0] as usize],
        table[p[1] as usize],
        table[p[2] as usize],
        p[3],
    ]
}

/// The CPU path's picture **has the icons in it**, at the icon's colour.
///
/// ## Why the pixel and not only a count
///
/// A count of lit pixels in the chrome band is already non-zero without any
/// icon (the plate is there), so it cannot say the icon was drawn. The two
/// frames below differ in **one quad**, so the count inside that quad is a
/// difference of exactly the icon: every pixel of the 10 × 10 rectangle must
/// change, and the encoded colour at its centre must be the icon's.
///
/// ## The two units of slack
///
/// The framebuffer is **linear and eight bits**, so a dark sRGB byte is not
/// representable exactly on the way through: the icon's `44` is linear `6`,
/// which encodes back as `42`. The claim is therefore "within two units per
/// channel", and the measured pixel is printed so a change in the quantisation
/// is visible rather than hidden.
#[test]
fn the_cpu_path_draws_the_chrome_icon() {
    let m = metrics();
    let (w, h) = (320u32, 96u32);
    let snap = emuterra_termcore::Snapshot::of(&grid());
    let chrome = chrome_with_icon(w, h, &m);

    let with = software_framebuffer_with_icons(&m, &snap, &chrome, &[icon()]);
    // The same chrome and the same renderer with an **empty** store: a handle
    // nobody filled must draw nothing, the way the GPU path skips it.
    let without = software_framebuffer(&m, &snap, &chrome);

    let (x0, y0, iw, ih) = (
        ICON_AT.0 as u32,
        ICON_AT.1 as u32,
        ICON_AT.2 as u32,
        ICON_AT.3 as u32,
    );
    let mut changed = 0usize;
    for y in y0..y0 + ih {
        for x in x0..x0 + iw {
            if with.pixel(x, y) != without.pixel(x, y) {
                changed += 1;
            }
        }
    }
    assert_eq!(
        changed,
        (iw * ih) as usize,
        "{changed} of the icon's {} pixels changed: the icon quad was not drawn, or it is \
         smaller than the rectangle it was given",
        iw * ih
    );

    let centre = (x0 + iw / 2, y0 + ih / 2);
    let seen = presented(&with, centre.0, centre.1);
    eprintln!("the CPU path's icon at {centre:?} is {seen:?}");
    for (channel, (got, want)) in seen.iter().zip(ICON_RGBA.iter()).enumerate() {
        assert!(
            got.abs_diff(*want) <= 2,
            "channel {channel} of the icon is {got} and the icon's bytes say {want}: the \
             CPU path blits the icon's sRGB bytes into a linear framebuffer and the \
             surface encodes them back, so it must be the icon's own colour (the whole \
             probe is {pixel:?})",
            pixel = &seen[..3]
        );
    }
}

/// The CPU path's icon is the **GPU path's** icon, within a measured bound.
///
/// ## What is compared
///
/// Both frames are **linear**: the GPU one is drawn into `Rgba8Unorm`, and the
/// CPU one is the framebuffer before its boundary encoding. The icon is drawn
/// at 10 px from an 8 px texture — a scale of 1.25, the shape a real icon has
/// (`32 × 1.275 = 40.8` rasterised at 41) — so the filter is exercised and not
/// bypassed.
///
/// The measurement is printed on every run: the bound was set from it, and a
/// change that moves it should be visible in the output rather than only in a
/// failure.
#[test]
fn the_cpu_path_draws_the_icon_the_gpu_path_draws() {
    let (_i, _a, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a device");
    let m = metrics();
    let (w, h) = (320u32, 96u32);
    let snap = emuterra_termcore::Snapshot::of(&grid());
    let chrome = chrome_with_icon(w, h, &m);
    let icon = icon();

    let gpu = gpu_frame_in_with(
        &device,
        &queue,
        &m,
        &snap,
        &chrome,
        wgpu::TextureFormat::Rgba8Unorm,
        Some(&icon),
    );
    let cpu = software_framebuffer_with_icons(&m, &snap, &chrome, std::slice::from_ref(&icon)).rgba;
    assert_eq!(gpu.len(), cpu.len(), "the two paths drew different sizes");

    // The whole frame, so a regression anywhere is seen — including the glyphs
    // and the plate the icon sits on.
    let d = compare(&gpu, &cpu, w);
    eprintln!(
        "software vs gpu with an icon: {} of {} pixels differ, the worst channel by {} at {:?}",
        d.differing,
        gpu.len() / 4,
        d.worst,
        d.worst_at
    );
    assert!(
        d.worst <= ICON_TOLERANCE,
        "the software path differs from the GPU path by {} on a channel with an icon in \
         the frame, and the measured bound is {ICON_TOLERANCE}",
        d.worst
    );
}

/// The CPU path's **filter** is the GPU's linear filter, on structured pixels.
///
/// ## Why a checker and not a solid colour
///
/// A solid icon has one value per channel, so every filter — nearest, linear,
/// anything — returns it, and the comparison above would pass for a blit that
/// did not filter at all. A 4 × 4 checker drawn at 16 px (a scale of 4, so the
/// filter's phase is a whole texel inside each block) puts a different value on
/// each side of every texel boundary: a nearest sample takes the block's own
/// colour and a linear one takes the boundary's mix, and the GPU takes the mix.
///
/// The measurement is printed: it is the difference the two filters produce on
/// this frame, measured, not asserted from a reading of the shader.
#[test]
fn the_cpu_path_filters_the_icon_the_way_the_gpu_path_does() {
    let (_i, _a, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a device");
    let m = metrics();
    let (w, h) = (320u32, 96u32);
    let snap = emuterra_termcore::Snapshot::of(&grid());

    // A 4 × 4 checker of two greys — no alpha, so the blend cannot hide a
    // filtering difference.
    let mut checker = emuterra_termgpu::image::DecodedImage::solid(4, 4, [40, 40, 40, 255]);
    for y in 0..4u32 {
        for x in 0..4u32 {
            if (x + y) % 2 == 1 {
                let i = ((y * 4 + x) * 4) as usize;
                checker.rgba[i..i + 4].copy_from_slice(&[220, 220, 220, 255]);
            }
        }
    }
    let mut chrome = chrome(w, h, &m);
    // 16 px at (12, 44) — still inside the toolbar plate.
    chrome.icons.push(emuterra_termgpu::pipeline::IconQuad::new(
        12.0,
        44.0,
        16.0,
        16.0,
        emuterra_termgpu::image::ImageId::from_slot(0).expect("slot 0 is a handle"),
    ));

    let gpu = gpu_frame_in_with(
        &device,
        &queue,
        &m,
        &snap,
        &chrome,
        wgpu::TextureFormat::Rgba8Unorm,
        Some(&checker),
    );
    let cpu = software_framebuffer_with_icons(&m, &snap, &chrome, &[checker]).rgba;
    assert_eq!(gpu.len(), cpu.len(), "the two paths drew different sizes");

    // Only the icon's own rectangle is asked about: the rest of the frame is the
    // claim the comparison above already makes, and a glyph's anti-aliased edge
    // beside the icon is not the filter being tested.
    let d = compare(&gpu, &cpu, w);
    let mut worst = 0u8;
    let mut differing = 0usize;
    for y in 44..60u32 {
        for x in 12..28u32 {
            let a = px(&gpu, w, x, y);
            let b = px(&cpu, w, x, y);
            let here = (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0);
            if here > 0 {
                differing += 1;
            }
            worst = worst.max(here);
        }
    }
    eprintln!(
        "icon filter, software vs gpu: {differing} of {} icon pixels differ, the worst \
         channel by {worst}; the whole frame's worst is {} at {:?}",
        (16 * 16),
        d.worst,
        d.worst_at
    );
    assert!(
        worst <= FILTER_TOLERANCE,
        "the software renderer's icon filter differs from the GPU's by {worst} on a \
         channel, and the measured bound is {FILTER_TOLERANCE}"
    );
    // And it **does** filter: the icon's interior is not only the two colours the
    // checker was made of. A nearest sample would leave the frame with nothing
    // between them, so this is what says the test above is about a filter.
    let mid = (12..28u32)
        .flat_map(|x| (44..60u32).map(move |y| (x, y)))
        .filter(|&(x, y)| {
            let p = px(&cpu, w, x, y);
            p[0] > 40 && p[0] < 220
        })
        .count();
    eprintln!("icon filter: {mid} of 256 icon pixels are between the checker's two greys");
    assert!(
        mid > 50,
        "only {mid} of 256 icon pixels are between the checker's two greys: the blit \
         sampled the nearest texel, or drew one flat colour"
    );
}

/// The blit multiplies the icon by **its quad's tint**.
///
/// ## Why every other test misses this
///
/// `IconQuad::new` is white and opaque, which makes the tint arithmetic a no-op:
/// a blit that dropped `quad.color` entirely would pass every test above. The
/// GPU's image shader returns `texel.rgb × tint.rgb × tint.a` with alpha
/// `texel.a × tint.a`, and the CPU blit has to do the same or a caller that fades
/// an icon — the one reason the field exists — gets two different pictures.
///
/// A **white** icon on a **black** window is used so the arithmetic is the whole
/// pixel: a linear channel of `t` is the byte `round(t × 255)`, and a theme's
/// tint is a `0..=1` float, not an sRGB byte.
#[test]
fn a_tinted_icon_is_drawn_with_its_tint() {
    let m = metrics();
    let snap = emuterra_termcore::Snapshot::of(&emuterra_termcore::Grid::new(8, 8));
    let white = emuterra_termgpu::image::DecodedImage::solid(8, 8, [255, 255, 255, 255]);
    let handle = emuterra_termgpu::image::ImageId::from_slot(0).expect("slot 0 is a handle");
    let plain = {
        let mut c = Chrome::plain([0.0, 0.0, 0.0, 1.0], m.cell_width, m.cell_height, 8, 8);
        c.size = (64.0, 64.0);
        c.icons.push(emuterra_termgpu::pipeline::IconQuad::new(
            16.0, 16.0, 16.0, 16.0, handle,
        ));
        c
    };
    // The centre of the quad: 16 px from 16, sampled 8 px in.
    let centre = (23u32, 23u32);

    let untinted = software_framebuffer_with_icons(&m, &snap, &plain, std::slice::from_ref(&white));
    assert_eq!(
        untinted.pixel(centre.0, centre.1),
        Some([255, 255, 255, 255]),
        "a white icon with a white tint is not white"
    );

    // The three channels are different on purpose: a tint applied to one channel
    // and not the others cannot pass.
    let mut tinted = plain.clone();
    tinted.icons[0].color = [0.5, 0.25, 0.75, 1.0];
    let got = software_framebuffer_with_icons(&m, &snap, &tinted, std::slice::from_ref(&white))
        .pixel(centre.0, centre.1)
        .expect("the centre is inside the frame");
    let expect = [
        (0.5f32 * 255.0).round() as u8,
        (0.25f32 * 255.0).round() as u8,
        (0.75f32 * 255.0).round() as u8,
        255,
    ];
    assert_eq!(
        got, expect,
        "the icon's tint did not reach the framebuffer: a white texel times \
         [0.5, 0.25, 0.75] is {expect:?} in linear bytes, and the frame has {got:?}"
    );

    // The tint's **alpha** multiplies the fragment's alpha as well as its colour
    // (the shader premultiplies by `color.a`), so a half-transparent white tint
    // over black is a quarter: `1 × 1 × 0.5 × 0.5`.
    let mut faded = plain.clone();
    faded.icons[0].color = [1.0, 1.0, 1.0, 0.5];
    let got = software_framebuffer_with_icons(&m, &snap, &faded, std::slice::from_ref(&white))
        .pixel(centre.0, centre.1)
        .expect("the centre is inside the frame");
    assert_eq!(
        got,
        [64, 64, 64, 255],
        "the tint's alpha did not dim the icon: half a white icon over black is linear \
         0.25, byte 64"
    );
}

fn px(pixels: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let o = ((y * w + x) * 4) as usize;
    [pixels[o], pixels[o + 1], pixels[o + 2], pixels[o + 3]]
}

/// The CPU store hands out distinct handles and empties completely.
///
/// ## Why this is a test of the store and not of a picture
///
/// A slot reused after a clear gets the **same number** back — the GPU store does
/// the same, and a picture cannot tell the difference between "the icon was
/// rasterised again into slot 0" and "the stale slot 0 was drawn". What the
/// window's cache needs from this store is the other two properties: a `clear`
/// that really empties it, and handles that a second `put` does not overwrite.
#[test]
fn the_cpu_icon_store_hands_out_distinct_handles_and_empties() {
    let mut renderer = SoftwareRenderer::new(metrics(), Faces::single(face()));
    assert_eq!(renderer.icon_count(), 0, "a new renderer starts empty");
    let first = renderer.put_icon(&icon());
    let second = renderer.put_icon(&icon());
    assert_ne!(first, second, "two icons were given one handle");
    assert_eq!(renderer.icon_count(), 2);
    renderer.clear_icons();
    assert_eq!(
        renderer.icon_count(),
        0,
        "`clear_icons` left pixels behind: a theme change would grow the store until \
         every upload is refused"
    );
}

/// A truncated icon draws **nothing** and does not panic the frame.
///
/// `DecodedImage`'s size and bytes can disagree — its fields are public — and the
/// CPU path samples the bytes directly where the GPU path would have been stopped
/// by `write_texture`'s validation. The frame has to come out as if the bad icon
/// were not there, because a panic here is a window that dies between two
/// keystrokes.
#[test]
fn a_truncated_icon_is_not_sampled_past_its_bytes() {
    let m = metrics();
    let (w, h) = (320u32, 96u32);
    let snap = emuterra_termcore::Snapshot::of(&grid());
    let mut chrome = chrome(w, h, &m);
    chrome.icons.push(emuterra_termgpu::pipeline::IconQuad::new(
        ICON_AT.0,
        ICON_AT.1,
        ICON_AT.2,
        ICON_AT.3,
        emuterra_termgpu::image::ImageId::from_slot(0).expect("slot 0 is a handle"),
    ));
    let truncated = emuterra_termgpu::image::DecodedImage {
        width: 4,
        height: 4,
        // One pixel's worth of bytes for a 4 x 4 image.
        rgba: ICON_RGBA.to_vec(),
    };
    let with = software_framebuffer_with_icons(&m, &snap, &chrome, &[truncated]);
    let without = software_framebuffer(&m, &snap, &chrome);
    assert_eq!(
        with, without,
        "a truncated icon changed the frame: it was sampled past its bytes"
    );
}
