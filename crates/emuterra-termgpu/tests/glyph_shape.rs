//! A glyph is its own size. Regression test for the bug that every other glyph
//! test was blind to.
//!
//! ## What happened
//!
//! A real session rendered `-`, `.`, `:` and `|` as **filled cell-sized blocks**.
//! The vertex stage maps a glyph's UV rectangle across whatever span its instance
//! carries, and every text instance was emitted as one *full cell*, so a 7×3
//! hyphen was stretched over the whole 17×21 cell and painted solid.
//!
//! Every other glyph test passed, because they render `Hello` — wide letters,
//! where a stretch reads as "slightly wide" — and assert only that *something*
//! was drawn. This file asserts the thing that actually broke: **the shape**.
//!
//! ## Why a real render and not a mock
//!
//! The fault was in the geometry between the instance, the vertex stage and the
//! atlas rectangle. Asserting on any one of those in isolation would have passed
//! while the pixels were wrong — which is exactly what happened for three
//! separate investigations (the font, the atlas keys, and the allocator) before
//! the cause was found. So this renders and reads the pixels back, with the
//! **real** metrics: `RenderMetrics::for_test()` is cell 8×16 on a 64² atlas,
//! which is not what the application draws with, and a test written against it
//! cannot see this class of fault at all.

use emuterra_termcore::{Grid, Snapshot};
use emuterra_termgpu::pipeline::Faces;
use emuterra_termgpu::{RenderMetrics, Renderer};

/// The application's own metrics — not `for_test()`, which is a different size.
fn real_metrics() -> RenderMetrics {
    RenderMetrics::from_settings(&emuterra_session::Settings::default())
}

struct Target {
    _device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    texture: wgpu::Texture,
}

fn a_target(cells_w: u16, cells_h: u16, metrics: &RenderMetrics) -> Target {
    let (_instance, _adapter, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a device (llvmpipe is enough)");
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads");
    let renderer = Renderer::new(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8Unorm,
        *metrics,
        Faces::single(font),
    );
    let texture = emuterra_termgpu::device::offscreen_target(
        &device,
        (metrics.cell_width * cells_w as f32).ceil() as u32,
        (metrics.cell_height * cells_h as f32).ceil() as u32,
    );
    Target {
        _device: device,
        queue,
        renderer,
        texture,
    }
}

/// Draw `text` on the first row and return the target's pixels.
fn draw(target: &mut Target, text: &str) -> Vec<u8> {
    let cells_w = text.chars().count() as u16;
    let mut grid = Grid::new(cells_w.max(1), 2);
    grid.move_to(0, 0);
    for c in text.chars() {
        grid.print(c);
    }
    // Park the cursor on the row below. It is drawn as a filled cell in the
    // foreground colour regardless of damage (deliberately — see `build_damaged`),
    // and after the last character it would sit **on** the last glyph and make it
    // look like a filled cell. The cursor is a real feature; this is about not
    // measuring it by accident.
    grid.move_to(1, 0);

    let view = target
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    target.renderer.render(&view, &Snapshot::of(&grid));

    let (w, h) = {
        let size = target.texture.size();
        (size.width, size.height)
    };
    // `bytes_per_row` is in **bytes** and must be a multiple of 256, so the row
    // stride is `w * 4` rounded up — four bytes per pixel, not four fewer.
    let padded = (w * 4).div_ceil(256) * 256;
    let buf = target._device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (padded * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = target
        ._device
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
    let _ = target._device.poll(wgpu::PollType::wait_indefinitely());
    buf.slice(..).get_mapped_range().expect("mapped").to_vec()
}

/// How much of cell `col` on row 0 is inked, as a percentage.
fn cell_ink(pixels: &[u8], row_bytes: u32, metrics: &RenderMetrics, col: u16) -> u32 {
    let cw = metrics.cell_width as u32;
    let ch = metrics.cell_height as u32;
    let x0 = col as u32 * cw;
    let mut lit = 0u32;
    let mut total = 0u32;
    for y in 0..ch {
        for x in x0..(x0 + cw) {
            let i = ((y * row_bytes) + x * 4) as usize;
            if i + 3 >= pixels.len() {
                continue;
            }
            total += 1;
            if pixels[i] > 40 || pixels[i + 1] > 40 || pixels[i + 2] > 40 {
                lit += 1;
            }
        }
    }
    if total == 0 {
        // No pixels were sampled, which means a zero-width cell: a mistake in the
        // measurement, not a percentage to report.
        return 0;
    }
    lit.saturating_mul(100) / total
}

#[test]
fn a_hyphen_is_a_thin_dash_and_not_a_filled_cell() {
    // The regression itself. A dash covers a few percent of its cell; a filled
    // cell covers nearly all of it, and that is what the bug produced.
    let metrics = real_metrics();
    let text = "----------";
    let mut target = a_target(text.chars().count() as u16, 2, &metrics);
    let pixels = draw(&mut target, text);
    let row_bytes = (target.texture.size().width * 4).div_ceil(256) * 256;

    for col in 0..text.chars().count() as u16 {
        let ink = cell_ink(&pixels, row_bytes, &metrics, col);
        assert!(
            ink > 0,
            "hyphen {col} drew nothing at all: {ink}% of the cell is inked"
        );
        assert!(
            ink < 40,
            "hyphen {col} fills {ink}% of its cell. A glyph must be its own size: \
             the instance carries the span the vertex stage maps the UV \
             rectangle across, so a full-cell instance stretches a 7x3 dash over \
             the whole 17x21 cell."
        );
    }
}

#[test]
fn the_other_narrow_characters_are_not_filled_cells_either() {
    // `.`, `:` and `|` are the other three that broke. All are far narrower than
    // their cell, so all must stay well below the fill threshold.
    let metrics = real_metrics();
    let text = ".:|.:|";
    let mut target = a_target(text.chars().count() as u16, 2, &metrics);
    let pixels = draw(&mut target, text);
    let row_bytes = (target.texture.size().width * 4).div_ceil(256) * 256;

    for col in 0..text.chars().count() as u16 {
        let c = text.chars().nth(col as usize).expect("a character");
        let ink = cell_ink(&pixels, row_bytes, &metrics, col);
        assert!(
            ink > 0,
            "{c:?} at column {col} drew nothing at all ({ink}%)"
        );
        assert!(
            ink < 45,
            "{c:?} at column {col} fills {ink}% of its cell; it must be its own size"
        );
    }
}

#[test]
fn a_wide_letter_is_still_drawn_after_the_geometry_change() {
    // The guard against over-correcting: making a glyph its own size must not stop
    // it being drawn at all.
    let metrics = real_metrics();
    let text = "Hello";
    let mut target = a_target(text.chars().count() as u16, 2, &metrics);
    let pixels = draw(&mut target, text);
    let row_bytes = (target.texture.size().width * 4).div_ceil(256) * 256;

    for (col, c) in text.chars().enumerate() {
        let ink = cell_ink(&pixels, row_bytes, &metrics, col as u16);
        assert!(ink > 0, "{c:?} drew nothing after the geometry change");
    }
}

#[test]
fn a_character_the_font_lacks_draws_a_visible_placeholder_not_a_blank() {
    // `.notdef`, the hollow box. Before this, a character the font lacked drew
    // **nothing** — and a blank cell in a terminal is indistinguishable from a
    // space the program meant.
    //
    // The bundled font has no glyph for U+65E5, so that character is the real
    // case, not a contrived one.
    let metrics = real_metrics();
    let text = "A\u{65e5}B";
    let mut target = a_target(text.chars().count() as u16, 2, &metrics);
    let pixels = draw(&mut target, text);
    let row_bytes = (target.texture.size().width * 4).div_ceil(256) * 256;

    // Cell 1 is the CJK character between two ASCII ones.
    let placeholder = cell_ink(&pixels, row_bytes, &metrics, 1);
    let letter = cell_ink(&pixels, row_bytes, &metrics, 0);

    assert!(
        placeholder > 0,
        "a character the font lacks drew nothing: a blank cell is indistinguishable \
         from a space, which is the failure this replaces"
    );
    assert!(
        placeholder < letter,
        "the placeholder fills {placeholder}% of its cell while the letter beside \
         it fills {letter}%: .notdef must be its own size, like every other glyph"
    );
}

#[test]
fn a_missing_character_and_a_space_look_different() {
    // The property that matters to a person reading the screen. A space must stay
    // empty, or the placeholder would be worse than the blank it replaced.
    let metrics = real_metrics();
    let mut target = a_target(3, 2, &metrics);
    let pixels = draw(&mut target, "A\u{65e5} ");
    let row_bytes = (target.texture.size().width * 4).div_ceil(256) * 256;

    let missing = cell_ink(&pixels, row_bytes, &metrics, 1);
    let space = cell_ink(&pixels, row_bytes, &metrics, 2);
    assert!(
        missing > space,
        "a missing glyph ({missing}%) must not look like a space ({space}%)"
    );
}
