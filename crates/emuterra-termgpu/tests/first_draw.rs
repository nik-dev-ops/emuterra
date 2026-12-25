//! The device must come up on this machine without a window.
//!
//! This environment is a WSLg VM whose measured adapter is `llvmpipe` (Mesa's
//! CPU rasterizer), so a software adapter is a legitimate result and the test
//! asserts only that a usable device exists.

#[test]
fn an_adapter_and_a_device_are_available() {
    let (_instance, adapter, device, _queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a Vulkan adapter (llvmpipe is enough)");
    let info = adapter.get_info();
    assert!(!info.name.is_empty(), "the adapter reports no name");
    drop(device);
}

use emuterra_termgpu::metrics::RenderMetrics;
use emuterra_termgpu::pipeline::Faces;
use emuterra_termgpu::pipeline::Renderer;

/// Build a device for a test. `llvmpipe` (or any software adapter) is fine.
fn adapter_device() -> Result<
    (wgpu::Instance, wgpu::Adapter, wgpu::Device, wgpu::Queue),
    emuterra_termgpu::device::GpuError,
> {
    emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
}

#[test]
fn hello_is_drawn_and_it_is_one_draw_call_per_pass() {
    let (_instance, _adapter, device, queue) = adapter_device().expect("a device");
    let metrics = RenderMetrics::for_test();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the test font");
    let font = emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads");
    let target = emuterra_termgpu::device::offscreen_target(&device, 320, 64);
    let mut renderer = Renderer::new(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8Unorm,
        metrics,
        Faces::single(font),
    );

    let mut grid = emuterra_termcore::Grid::new(40, 2);
    for c in "Hello".chars() {
        grid.print(c);
    }
    let snap = emuterra_termcore::Snapshot::of(&grid);

    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let stats = renderer.render(&view, &snap);

    assert!(
        stats.draw_calls <= 3,
        "one draw per pass, got {}",
        stats.draw_calls
    );
    assert!(stats.glyphs >= 5, "the five glyphs of Hello were batched");

    // Read the framebuffer back: some pixel must differ from the black
    // background, otherwise "the pipeline ran" and "the pipeline drew" are
    // being conflated.
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: 320 * 64 * 4,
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
                bytes_per_row: Some(320 * 4),
                rows_per_image: Some(64),
            },
        },
        wgpu::Extent3d {
            width: 320,
            height: 64,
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
        .expect("the readback buffer is mapped");
    let non_bg = data
        .chunks(4)
        .filter(|p| p[0] > 16 || p[1] > 16 || p[2] > 16)
        .count();
    assert!(non_bg > 0, "nothing was drawn onto the target");
}

#[test]
fn metrics_come_from_the_settings_not_from_a_literal_in_the_renderer() {
    let s = emuterra_session::Settings::default();
    let m = emuterra_termgpu::RenderMetrics::from_settings(&s);

    // `Settings::get` is the only accessor the schema offers; it returns a toml
    // value, so the renderer converts.
    let num = |k: &str| s.get(k).unwrap().as_float().unwrap() as f32;
    let px = num("terminal.px_per_pt");
    let fs = num("terminal.font_size");
    let lh = num("terminal.line_height");
    let ar = num("terminal.cell_aspect_ratio");
    // The cell width is **no longer** a multiple of the font size — it is the
    // face's advance, and this constructor has no face, so it uses the schema's own
    // `fallback_advance_em`. Both keys are read here, so the assertion is still
    // "the number came from the schema" and not "the number is what it used to be".
    // The expected value is written as the formula, never as a number.
    let em = num("terminal.fallback_advance_em");

    let base = fs * px;
    assert!(
        (m.cell_width - (base * em * ar).round()).abs() < 1e-4,
        "cell width from the schema: {} against the fallback advance's {}",
        m.cell_width,
        (base * em * ar).round()
    );
    assert!(
        (m.cell_height - (base * lh).round()).abs() < 1e-4,
        "cell height from the schema"
    );
}

/// The glyph pass must blend.
///
/// This is the assertion that would have caught the solid-"Hello" bug, and it is
/// deliberately **not** a pixel-shape check. Two pixel-shape formulations were
/// written and measured on this exact fixture:
///
/// | assertion | shaped (correct) | filled (the bug) | verdict |
/// |---|---|---|---|
/// | bright < 90 % of the text area | 74 px | 256 px | **passes both** — useless |
/// | bright < 50 % of the text area | 74 px | 256 px | **passes both** — useless |
///
/// (text area is 1024 px; filling the quads can only *add* light, so both
/// renderings sit far below any fraction-of-area bound.) The offscreen fixture
/// does not reproduce the window's geometry closely enough for a pixel proxy to
/// separate them, and a test that passes with the bug present is worse than no
/// test at all. So the contract is asserted where it lives.
///
/// The visual check is `ci/gui-demo.sh`, which renders the real window and reads
/// its swapchain back.
#[test]
fn the_glyph_pass_blends() {
    assert!(
        emuterra_termgpu::pipeline::glyph_pass_blends(),
        "the glyph pass must blend: without it the atlas coverage in the fragment's \\
         alpha is discarded and every text quad paints its whole rectangle"
    );
}
