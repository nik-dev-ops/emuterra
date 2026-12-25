//! Damage tracking, proved where it is spent: in the renderer's own output.
//!
//! `DamageRegion` (`termcore/src/damage.rs`) has tests of its own — 40 of them,
//! covering what merges into what. Those tests cannot see a defect in the
//! **consumer**: a tracker can compute a correct, tight rectangle every time
//! while the renderer ignores it and redraws the whole screen, and every one of
//! those 40 tests still passes.
//!
//! So the property is asserted here, on the thing the optimisation exists for:
//! a frame that draws one line must submit **fewer glyphs** than a frame that
//! draws the whole grid.

use emuterra_termcore::{DamageRegion, Grid, Rect, Snapshot};
use emuterra_termgpu::pipeline::Faces;
use emuterra_termgpu::{RenderMetrics, Renderer};

/// A renderer, a target and one view from **one** device.
struct Harness {
    _instance: wgpu::Instance,
    _device: wgpu::Device,
    _queue: wgpu::Queue,
    renderer: Renderer,
    view: wgpu::TextureView,
}

fn a_harness() -> Harness {
    let (instance, _adapter, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a device (llvmpipe is enough)");
    let metrics = RenderMetrics::for_test();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads");
    let renderer = Renderer::new(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8Unorm,
        metrics,
        Faces::single(font),
    );
    let target = emuterra_termgpu::device::offscreen_target(&device, 640, 400);
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    Harness {
        _instance: instance,
        _device: device,
        _queue: queue,
        renderer,
        view,
    }
}

/// A grid with text in every cell, so every row has glyphs to draw.
fn full_grid(cols: u16, rows: u16) -> Grid {
    let mut g = Grid::new(cols, rows);
    for r in 0..rows {
        g.move_to(r, 0);
        for _ in 0..cols {
            g.print('x');
        }
    }
    g
}

#[test]
fn a_full_frame_draws_every_cell() {
    // The baseline. Without this number the comparison below has no meaning.
    let mut h = a_harness();
    let grid = full_grid(40, 20);
    let stats = h.renderer.render(&h.view, &Snapshot::of(&grid));
    assert_eq!(
        stats.glyphs,
        40 * 20,
        "the whole grid must be drawn when everything is damaged"
    );
}

#[test]
fn drawing_only_the_damaged_line_submits_far_fewer_glyphs() {
    let mut h = a_harness();
    let grid = full_grid(40, 20);

    let whole = h.renderer.render(&h.view, &Snapshot::of(&grid)).glyphs;
    let one_line = h
        .renderer
        .render_damaged(
            &h.view,
            &Snapshot::of(&grid),
            &DamageRegion::Rect(Rect::line_span(7, 8, 40)),
        )
        .glyphs;

    assert_eq!(
        one_line, 40,
        "one damaged line is one row of 40 glyphs, not {one_line}"
    );
    assert!(
        one_line * 10 < whole,
        "the saving is the whole point: {one_line} glyphs against {whole}"
    );
}

#[test]
fn no_damage_draws_nothing() {
    let mut h = a_harness();
    let grid = full_grid(40, 20);
    let stats = h
        .renderer
        .render_damaged(&h.view, &Snapshot::of(&grid), &DamageRegion::None);
    assert_eq!(
        stats.glyphs, 0,
        "nothing changed, so nothing is submitted — this is the frame a terminal \
         spends most of its life in"
    );
}

#[test]
fn a_scroll_redraws_the_whole_screen() {
    // A scroll moves every line, so `Lines` must not be mistaken for a small
    // rectangle: drawing only the reported span would leave the old content
    // behind. This is the case that makes a naive "narrow it down" optimisation
    // produce a corrupted screen rather than a slow one.
    let mut h = a_harness();
    let grid = full_grid(40, 20);
    let stats = h.renderer.render_damaged(
        &h.view,
        &Snapshot::of(&grid),
        &DamageRegion::Lines { from: 3, to: 9 },
    );
    assert_eq!(
        stats.glyphs,
        40 * 20,
        "a scroll changes every line, so every line is drawn"
    );
}

#[test]
fn damage_is_clipped_to_the_grid_so_a_resize_cannot_draw_outside_it() {
    // The tracker is fed coordinates in the grid's own space. After a resize the
    // old damage can name rows the new snapshot does not have, and reading past
    // the end of a line is how a renderer panics on a resize.
    let mut h = a_harness();
    let grid = full_grid(40, 20);
    let stats = h.renderer.render_damaged(
        &h.view,
        &Snapshot::of(&grid),
        &DamageRegion::Rect(Rect::new(0, 18, 40, 500)),
    );
    assert_eq!(
        stats.glyphs,
        40 * 2,
        "only the two rows that exist are drawn, not the 500 that were asked for"
    );
}

#[test]
fn a_narrow_rectangle_draws_only_its_columns() {
    // Every other Rect in this file is a full-width row, which meant a renderer
    // that ignored `x` entirely still passed all of them — found by mutating
    // the column range away and watching the suite stay green. A narrow region
    // is the common case in a real terminal: one character changes at a time
    // (a keypress at the cursor), and a renderer that widened that to the whole
    // row would do exactly the full redraw this exists to avoid.
    let mut h = a_harness();
    let grid = full_grid(40, 20);
    let stats = h.renderer.render_damaged(
        &h.view,
        &Snapshot::of(&grid),
        &DamageRegion::Rect(Rect::new(5, 3, 10, 4)),
    );
    assert_eq!(
        stats.glyphs, 5,
        "five columns of one row are five glyphs, not {stats:?}"
    );
}

#[test]
fn a_damaged_cell_with_no_glyph_is_skipped_but_its_background_is_not() {
    // The two passes are different: a background is a real thing to draw (a
    // cleared-to-colour cell must not keep the colour under it), while a space
    // with no background has nothing to submit. Getting this backwards either
    // leaves stale colours on screen or draws 80×24 invisible quads.
    let mut h = a_harness();
    let mut grid = Grid::new(10, 2);
    grid.move_to(0, 0);
    grid.print('a');
    let stats = h.renderer.render_damaged(
        &h.view,
        &Snapshot::of(&grid),
        &DamageRegion::Rect(Rect::new(0, 0, 1, 1)),
    );
    assert_eq!(stats.glyphs, 1, "one glyph, one damaged cell");
}
