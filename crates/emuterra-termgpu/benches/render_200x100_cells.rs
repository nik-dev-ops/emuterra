//! **A 200 × 100 grid drawn in under 2 ms**.
//!
//! ## What it measures
//!
//! The **CPU half** of a frame: the instances the grid is made of — the
//! background quads, the glyph quads and the cursor — and not the GPU pass
//! that draws them. The reason is the budget's own subject: the row is about
//! how long the **window's** thread is busy, and the GPU pass is the
//! display's time, not the program's.
//!
//! It is measured through [`Renderer::build_damaged`], which is the public
//! door to that work. The row was `-` — unmeasured — because the only way
//! into it was a private method, and this benchmark is the reason it is
//! public now.
//!
//! ## What it is not
//!
//! It does not measure the **whole frame**: the chrome, the clear and the
//! three draw calls are not in it. And it does not measure a **presentation**:
//! nothing is presented, because the row is about the work of building a
//! frame, not about the display's refresh.

use criterion::{criterion_group, criterion_main, Criterion, Throughput};
use emuterra_termgpu::metrics::RenderMetrics;
use emuterra_termgpu::pipeline::{Faces, Renderer};

/// The grid the row names: 200 columns by 100 rows.
const COLS: u16 = 200;
const ROWS: u16 = 100;

/// A terminal whose grid holds text in every row.
///
/// An empty grid would be the **easy** case: every cell is a blank, and a
/// blank is one byte of flags and no glyph at all. A row of text is what a
/// person is looking at, and the row's bound is about that.
fn terminal() -> emuterra_termcore::Terminal {
    let mut term = emuterra_termcore::Terminal::new(COLS, ROWS);
    let mut input: Vec<u8> = Vec::new();
    for row in 0..ROWS {
        input.extend_from_slice(format!("row {row:>3}  ").as_bytes());
        input.extend_from_slice(b"the quick brown fox jumps over the lazy dog  ");
        input.extend_from_slice(b"\r\n");
    }
    term.advance(&input);
    term
}

fn render_200x100_cells(c: &mut Criterion) {
    let settings = emuterra_session::Settings::default();
    let metrics = RenderMetrics::from_settings(&settings);
    let (_i, _a, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a Vulkan adapter (llvmpipe is enough)");
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the test font");
    let font = emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads");
    let mut renderer = Renderer::new(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8Unorm,
        metrics,
        Faces::single(font),
    );
    let term = terminal();
    let snapshot = term.snapshot();

    // The assertion that makes this benchmark real: the frame must have
    // built something. A `build_damaged` that returned under 2 ms while
    // building nothing would pass every bound there is.
    let built = renderer.build_damaged(&snapshot);
    assert!(
        built.glyphs > 1000,
        "the frame built {} glyphs: the grid is empty, and the row is about a grid \
         with text in it",
        built.glyphs
    );
    assert_eq!(built.cells, COLS as usize * ROWS as usize);

    let mut group = c.benchmark_group("render_200x100_cells");
    group.throughput(Throughput::Elements(built.cells as u64));
    group.bench_function("render_200x100_cells", |b| {
        b.iter(|| {
            let built = renderer.build_damaged(&snapshot);
            std::hint::black_box(built);
        });
    });
    group.finish();
}

criterion_group!(benches, render_200x100_cells);
criterion_main!(benches);
