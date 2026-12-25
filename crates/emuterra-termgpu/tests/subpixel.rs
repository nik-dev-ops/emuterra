//! Subpixel positioning: the **phase** of a glyph, and the bound on how many
//! variants of a glyph the atlas may hold.
//!
//! ## What is being claimed
//!
//! The grid's origin is not always a whole number of pixels — a sidebar of
//! `243.5` px puts the first column at `243.5` — and the whole-pixel rule
//! rounds that away. The remainder is kept, quantised into
//! `terminal.subpixel_steps` buckets, and the glyph's ink is shifted **inside
//! the bitmap** by it, so the glyph is drawn on a whole texel and still lands
//! where the layout put it.
//!
//! Three claims, and each of them has a failure mode the happy path does not
//! show:
//!
//! 1. With **one** step the glyph keys are **byte-identical** to the ones that
//!    existed before the feature.
//! 2. with **four** steps the atlas holds **at most four** variants of a
//!    glyph, and the variants differ in nothing but the phase;
//! 3. the **chrome** stays on whole pixels, because a label's neighbours are
//!    other letters in the same atlas and a fractional quad there reads a texel
//!    of the neighbouring glyph.

use emuterra_session::Settings;
use emuterra_termgpu::atlas::{load_font, GlyphKey};
use emuterra_termgpu::metrics::RenderMetrics;
use emuterra_termgpu::pipeline::{Chrome, FaceId, Faces, Renderer};

/// The face the tests draw with.
fn face() -> fontdue::Font {
    load_font(include_bytes!(
        "../../../assets/fonts/CascadiaMono-Regular.ttf"
    ))
    .expect("the bundled Cascadia Mono loads")
}

/// A device for a test. `llvmpipe` (or any software adapter) is fine.
fn adapter_device() -> (wgpu::Instance, wgpu::Adapter, wgpu::Device, wgpu::Queue) {
    emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a device")
}

/// The metrics with a given number of phases.
fn metrics(steps: u32) -> RenderMetrics {
    let mut s = Settings::default();
    s.set("terminal.subpixel_steps", &steps.to_string())
        .expect("the key is a number");
    RenderMetrics::from_settings_and_font(&s, &face())
}

/// A grid with some text in it.
fn grid() -> emuterra_termcore::Grid {
    let mut grid = emuterra_termcore::Grid::new(20, 2);
    for c in "Hello".chars() {
        grid.print(c);
    }
    grid
}

/// A window of a plain grid, with the origin where the caller wants it.
fn chrome(m: &RenderMetrics, cols: u16, rows: u16, origin: (f32, f32)) -> Chrome {
    let mut c = Chrome::plain(m.background, m.cell_width, m.cell_height, cols, rows);
    c.origin = origin;
    c
}

/// The keys of one face, sorted so two runs can be compared.
fn keys_of(renderer: &Renderer, face: FaceId) -> Vec<GlyphKey> {
    let mut keys: Vec<GlyphKey> = renderer
        .atlas_keys()
        .into_iter()
        .filter(|k| k.font == face.0)
        .collect();
    keys.sort_by_key(|k| (k.glyph, k.size, k.subpixel));
    keys
}

/// **One step leaves every glyph key byte-identical.**
///
/// The keys are compared **as bytes** against the keys of the same grid drawn
/// with four steps at a whole-pixel origin: the two runs must agree exactly,
/// which is a stronger claim than "the phase is zero" (a key that carried
/// another field differently would fail this and pass that).
#[test]
fn one_step_leaves_every_glyph_key_byte_identical() {
    let (_i, _a, device, queue) = adapter_device();
    let snap = emuterra_termcore::Snapshot::of(&grid());

    let mut one = Renderer::new(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8Unorm,
        metrics(1),
        Faces::single(face()),
    );
    let target = emuterra_termgpu::device::offscreen_target(&device, 320, 64);
    one.render(
        &target.create_view(&wgpu::TextureViewDescriptor::default()),
        &snap,
    );

    let mut four = Renderer::new(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8Unorm,
        metrics(4),
        Faces::single(face()),
    );
    let target2 = emuterra_termgpu::device::offscreen_target(&device, 320, 64);
    four.render(
        &target2.create_view(&wgpu::TextureViewDescriptor::default()),
        &snap,
    );

    let a = keys_of(&one, FaceId::TERMINAL);
    let b = keys_of(&four, FaceId::TERMINAL);
    assert!(!a.is_empty(), "the grid drew no glyphs at all");
    assert_eq!(
        a, b,
        "one step and four steps at a whole-pixel origin must hold the same keys"
    );
    assert!(
        a.iter().all(|k| k.subpixel == 0),
        "and every one of them is at phase 0"
    );
}

/// A fractional origin gives the grid a **phase**, and the atlas holds **at
/// most** one variant per phase.
///
/// The bound is the point: the phase is quantised into `steps` buckets, so a
/// window that is resized a hundred times holds at most four copies of a
/// glyph, not a hundred.
#[test]
fn the_atlas_holds_at_most_one_variant_per_phase() {
    let (_i, _a, device, queue) = adapter_device();
    let snap = emuterra_termcore::Snapshot::of(&grid());
    let m = metrics(4);
    let mut renderer = Renderer::new(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8Unorm,
        m,
        Faces::single(face()),
    );
    let target = emuterra_termgpu::device::offscreen_target(&device, 320, 64);
    // **A quarter of a pixel**: the phase is `1` of four.
    let c = chrome(&m, snap.cols, snap.rows, (0.25, 0.0));
    renderer.render_chrome(
        &target.create_view(&wgpu::TextureViewDescriptor::default()),
        &snap,
        &c,
    );

    let keys = keys_of(&renderer, FaceId::TERMINAL);
    assert!(!keys.is_empty(), "the grid drew no glyphs at all");
    assert!(
        keys.iter().all(|k| k.subpixel == 1),
        "a quarter of a pixel is phase 1 of four, and the keys say so"
    );
    // At most one variant per (glyph, size, phase): no two keys may differ in
    // anything but the phase.
    let mut seen: Vec<(u16, u16, u8)> =
        keys.iter().map(|k| (k.glyph, k.size, k.subpixel)).collect();
    seen.sort_unstable();
    let before = seen.len();
    seen.dedup();
    assert_eq!(before, seen.len(), "two keys differ in more than the phase");
}

/// The **chrome** stays on whole pixels, whatever the grid's origin is.
///
/// This is the `PRQD` lesson: a chrome label's neighbours are other letters in
/// the same atlas, and a fractional quad reads a texel of the neighbouring
/// glyph — which is how `PROD` was drawn as `PRQD`.
#[test]
fn chrome_glyphs_stay_on_whole_pixels() {
    let (_i, _a, device, queue) = adapter_device();
    let snap = emuterra_termcore::Snapshot::of(&grid());
    let m = metrics(4);
    let mut renderer = Renderer::new(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8Unorm,
        m,
        Faces::single(face()),
    );
    let target = emuterra_termgpu::device::offscreen_target(&device, 320, 64);
    let mut c = chrome(&m, snap.cols, snap.rows, (0.25, 0.0));
    c = c.label(2.0, 2.0, "Menu", m.foreground, FaceId::UI, m.font_px());
    renderer.render_chrome(
        &target.create_view(&wgpu::TextureViewDescriptor::default()),
        &snap,
        &c,
    );

    let chrome_keys = keys_of(&renderer, FaceId::UI);
    assert!(!chrome_keys.is_empty(), "the chrome drew no label at all");
    assert!(
        chrome_keys.iter().all(|k| k.subpixel == 0),
        "a chrome label is on a whole pixel, whatever the grid's origin is"
    );
    // And the grid, in the very same frame, is at its phase: the two are not
    // the same rule.
    let grid_keys = keys_of(&renderer, FaceId::TERMINAL);
    assert!(
        grid_keys.iter().all(|k| k.subpixel == 1),
        "the grid keeps its phase in the same frame"
    );
}
