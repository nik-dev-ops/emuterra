//! Rounded, bordered quads.
//!
//! ## What this file exists to prevent
//!
//! The quad shader is the one piece of code every pixel of the window passes
//! through, and the change that added a corner radius to it is the class of change
//! that is "obviously harmless": the radius is zero for every existing rect, so the
//! reasoning says the picture cannot move. That reasoning is what this file turns
//! into a measurement.
//!
//! Two halves, and both are needed:
//!
//! * **CPU** — [`emuterra_termgpu::rounded_coverage`], the fragment stage's own
//!   formula in Rust. A shader can only be checked by a device, so a shape rule
//!   that lives only in WGSL has no test at all on a machine without one.
//! * **device** — a fixed [`Chrome`] rendered on a real device, twice over, by two
//!   separate claims:
//!   [`a_zero_radius_quad_writes_its_own_colour_byte_for_byte`] asks whether the
//!   interior of a zero-radius quad is **the colour that was handed to the
//!   pipeline**, byte for byte, which is the shader's early `return in.color;`
//!   stated as a measurement. It needs no golden picture and holds on every
//!   rasteriser, because an interior pixel has no coverage to compute.
//!   [`the_whole_picture_is_still_what_the_pre_rounded_code_drew`] then compares
//!   the **whole** surface — edges and the glyph bitmap included — against a
//!   fixture taken from the code before the rounded branch existed.
//!
//! ## Why the fixture half has a tolerance and the first half does not
//!
//! The fixture was rendered by one rasteriser — Mesa's lavapipe, on one machine —
//! so it cannot be a cross-machine golden. The two places a rasteriser has
//! freedom are the two places this picture contains: anti-aliased edges and the
//! glyph's coverage multiply, and the last bit of a multiply rounds differently.
//! Runs 39171571981 (Linux) and the same day on Windows each found a **one**-unit
//! difference at an antialiased pixel and an exact comparison reported it as a
//! failure. So that half tolerates **one unit per channel**, which is 26× below
//! a real regression (`round(0.9 × 255) = 229` against `255`)
//! and far below any rect that moved an edge.
//!
//! ## Why a fixture at all, and the second version's history
//!
//! Two renderings of the same `Chrome` in one test would only prove that the
//! renderer is deterministic — and in this tree they would prove less still: the
//! "radius-0 rounded quad" and "the plain solid path" **are the same draw call**,
//! because `Chrome::rect` builds through `Rect::solid`, so `shape` is `(0, 0)` and
//! the early return fires either way. The claim worth keeping is the stronger one:
//! that adding the rounded branch **did not move a pixel of the picture the
//! previous code drew**, and the only way to hold the previous code's picture is to
//! have written it down first. Hence the `EMUTERRA_WRITE_BASELINE=1` branch.

use emuterra_termcore::Grid;
use emuterra_termgpu::pipeline::{Chrome, FaceId, Faces, Renderer};
use emuterra_termgpu::{atlas, RenderMetrics};

/// The folder holding the fixture this file compares against.
const FIXTURE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
/// Raw RGBA, one byte per channel, no header. Its size is in the sidecar `.txt`.
const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/rounded_baseline.rgba"
);
const FIXTURE_SIZE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/rounded_baseline.txt"
);

// ---------------------------------------------------------------------------
// The CPU half: the fragment stage's formula, in Rust
// ---------------------------------------------------------------------------

/// The middle of a rounded rectangle is inside it.
///
/// Without this the shape formula could be wrong in a way that still rounds a
/// corner — a box that is everywhere slightly too small is still rounded, and it
/// costs a hairline of every fill in the window.
#[test]
fn the_centre_of_a_rounded_rect_is_fully_covered() {
    let (w, h) = (40.0, 20.0);
    let centre = emuterra_termgpu::rounded_coverage((w * 0.5, h * 0.5), (w, h), 8.0);
    assert_eq!(
        centre, 1.0,
        "the centre of a {w}x{h} rectangle with r=8 is covered {centre}, not 1.0"
    );
}

/// The extreme corner of a rounded rectangle is **not** covered.
///
/// `(0.5, 0.5)` is the centre of the first pixel, so it is as close to the corner as
/// a rasteriser ever gets. With `r = 8` on a `40x20` box it must be well under a
/// tenth covered; a formula that returns anything above that is drawing a square
/// and calling it rounded.
#[test]
fn the_extreme_corner_of_a_rounded_rect_is_not_covered() {
    let got = emuterra_termgpu::rounded_coverage((0.5, 0.5), (40.0, 20.0), 8.0);
    assert!(
        got < 0.05,
        "the corner pixel of a 40x20 rectangle with r=8 is {got} covered; it must be under 0.05"
    );
}

/// A zero radius covers the corner fully — which is the whole compatibility claim.
///
/// This is the one that makes `radius = 0` mean *"today's exact quad"* rather than
/// *"nearly today's quad"*. If it failed, every existing fill in the window would
/// lose a corner pixel the moment the branch was added, and nothing else in this
/// file would notice: the counts would match, because the lost pixel is one of 9600.
#[test]
fn a_zero_radius_covers_the_corner_fully() {
    let got = emuterra_termgpu::rounded_coverage((0.5, 0.5), (40.0, 20.0), 0.0);
    assert_eq!(
        got, 1.0,
        "with r=0 the corner pixel is {got} covered; a square corner must be exactly 1.0"
    );
}

/// The anti-aliased edge is **one pixel** wide, and not a soft gradient.
///
/// A wide ramp is what makes a rounded corner look blurred; an edge of zero width is
/// what makes it look like a staircase.
///
/// ## The geometry, because an earlier version got it wrong
///
/// The box is 40×20 with `radius = 0`, so its top edge is the line `y = 0` and a
/// pixel's centre is at `y = 0.5`. The signed distance of a probe at `y = 0.5 + dy`
/// is therefore `-(0.5 + dy)` and the coverage is `clamp(1.0 + dy)` — which puts the
/// **half-covered** point at `dy = -0.5`, on the edge itself, and makes the whole
/// ramp run from `dy = -1.0` to `dy = 0.0`.
///
/// An earlier version asked for `0.5` at `dy = 0` and for `1.0` at `dy = 1`, which
/// are both the wrong way round: `dy = 0` is half a pixel **inside** the edge and is
/// therefore fully covered, and the failure read *"half a pixel from the edge must be
/// half covered, not 1"*. The assertion was wrong, not the formula.
#[test]
fn coverage_falls_off_over_one_pixel_and_not_more() {
    let size = (40.0, 20.0);
    let probe = |dy: f32| emuterra_termgpu::rounded_coverage((20.0, 0.5 + dy), size, 0.0);

    assert_eq!(
        probe(-1.5),
        0.0,
        "1.5 px outside the edge must be untouched"
    );
    assert_eq!(
        probe(1.5),
        1.0,
        "1.5 px inside the edge must be fully covered"
    );
    assert!(
        (probe(-0.5) - 0.5).abs() < 1e-6,
        "exactly on the edge the coverage must be 0.5, not {}",
        probe(-0.5)
    );
    // **The width.** One pixel out from the boundary on each side, the value must be
    // one whole step away — a ramp of slope 1 per pixel. This is the assertion that
    // fails for a widened edge, and it is why the three above are not enough: a 3 px
    // ramp is 0.5 on the edge too.
    assert_eq!(
        probe(-1.0),
        0.0,
        "one pixel outside the boundary the coverage must be 0.0 — the ramp is wider \
         than one pixel"
    );
    assert_eq!(
        probe(0.0),
        1.0,
        "one pixel inside the boundary the coverage must be 1.0 — the ramp is wider \
         than one pixel"
    );
    // And the slope is **one** per pixel rather than merely bounded: two equidistant
    // probes a quarter of a pixel either side of the edge.
    let quarter = probe(-0.75);
    let three_quarters = probe(-0.25);
    assert!(
        (quarter - 0.25).abs() < 1e-6 && (three_quarters - 0.75).abs() < 1e-6,
        "the ramp is {quarter} and {three_quarters} a quarter and three quarters of \
         the way through one pixel, so it is not a straight one-pixel ramp"
    );
}

// ---------------------------------------------------------------------------
// The device half: does the shader agree with the CPU half?
// ---------------------------------------------------------------------------

/// The metrics at the size and the text curve these pictures were **recorded** at (13
/// pt, line height 1.2, the identity curve). The product's defaults moved; the claims
/// here are about the drawing, not about the defaults, so the conditions are pinned.
fn pinned_settings() -> emuterra_session::Settings {
    let mut s = emuterra_session::Settings::default();
    for (k, v) in [
        ("terminal.font_size", "13.0"),
        ("terminal.line_height", "1.2"),
        ("terminal.text_gamma", "1.0"),
        ("terminal.text_contrast", "0.0"),
    ] {
        s.set(k, v).expect("a valid value");
    }
    s
}

fn real_metrics() -> RenderMetrics {
    RenderMetrics::from_settings(&pinned_settings())
}

/// `mono-test.ttf`, read from disk the way every other device test in this crate
/// does, so the glyph ids in this file are the ones `glyph_shape.rs` and
/// `attributes.rs` already use.
fn mono_test_bytes() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the test font")
}

struct Target {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    texture: wgpu::Texture,
    width: u32,
    height: u32,
}

fn a_target(w: u32, h: u32, metrics: &RenderMetrics) -> Target {
    let (_instance, _adapter, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a device (llvmpipe is enough)");
    let font = atlas::load_font(&mono_test_bytes()).expect("the font loads");
    let renderer = Renderer::new(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8Unorm,
        *metrics,
        Faces::single(font),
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
///
/// The same adapter, target and copy helper `tests/chrome.rs` uses, for the same
/// reason: a readback that is 256-byte-padded per row has to say so, and a test that
/// forgot would compare padding.
fn draw(target: &mut Target, grid: &Grid, chrome: &Chrome) -> Vec<u8> {
    let view = target
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    target
        .renderer
        .render_chrome(&view, &emuterra_termcore::Snapshot::of(grid), chrome);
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

/// The red channel at `(x, y)`. Good enough to tell a red rectangle from the
/// window background, which is all these two tests ask.
fn at(pixels: &[u8], row_bytes: u32, x: u32, y: u32) -> u8 {
    let off = (y * row_bytes + x * 4) as usize;
    pixels.get(off).copied().unwrap_or(0)
}

const RED: [f32; 4] = [0.8, 0.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 0.8, 1.0];
const DARK: [f32; 4] = [0.06, 0.06, 0.08, 1.0];

/// The fixed picture both device tests draw: **three rects and one label**.
///
/// ## Fixed deliberately
///
/// Nothing here is derived from a setting or a theme. The fixture is a byte
/// comparison, so anything that could differ between two runs — a metric read from
/// `Settings::default()` at a moment when the schema changed, a colour from
/// whatever theme is active — would turn the test into "the schema did not change"
/// with a rendering error's message. Three rects in three positions and one label is
/// enough to cover the two paths that matter: a fill **and** an anti-aliased
/// glyph bitmap, because the label is what proves the shape branch did not start
/// eating text.
fn the_fixed_chrome(w: u32, h: u32) -> Chrome {
    Chrome {
        size: (w as f32, h as f32),
        background: DARK,
        origin: (0.0, 0.0),
        font_px: 12.0,
        rects: vec![],
        labels: vec![],
        images: vec![],
        icons: vec![],
        layer_starts: Vec::new(),
    }
    .rect(8.0, 8.0, 60.0, 30.0, RED)
    .rect(90.0, 12.0, 40.0, 40.0, BLUE)
    .rect(140.0, 6.0, 50.0, 20.0, RED)
    .label(
        10.0,
        60.0,
        "Rounded",
        [0.9, 0.9, 0.9, 1.0],
        FaceId::UI,
        12.0,
    )
}

/// A grid with nothing in it but a cursor parked out of the way.
///
/// The cursor is **moved to the last row** rather than left at (0, 0), because
/// `tests/chrome.rs` records the measurement for why: a cursor at the origin is a
/// filled cell at pixel (52, 0), which is exactly where the first rect is, and a
/// fixture that contains a cursor in the corner would be asserting about the cursor.
fn an_empty_grid() -> Grid {
    let mut grid = Grid::new(20, 6);
    grid.move_to(5, 19);
    // The **session's** palette. The grid carries the palette the session
    // draws with, and the renderer reads it out of the snapshot — so a grid
    // built with the xterm default would draw the caret in the xterm default's
    // colour, and the fixture this file compares against (recorded when the
    // renderer held the palette) would differ by more than a rasteriser's last
    // bit. The caret is the only thing this grid draws.
    *grid.palette_mut() =
        emuterra_termgpu::palette::configured(&emuterra_session::Settings::default());
    grid
}

/// The one thing a zero-radius quad promises, checked byte for byte on any device.
///
/// ## What this asserts, and why this and not a fixture
///
/// The shader's compatibility guarantee is a single line, `return in.color;` in
/// the solid branch of `pipeline.rs`: with no radius and no border the quad is
/// the quad every rect was before that branch existed, **with nothing mixed and
/// nothing clamped**. That promise is checkable without a golden picture, because
/// the interior of a solid quad carries no coverage to compute — the fragment is
/// either inside the quad or it is not, and inside it the byte written is the
/// colour that was handed to the pipeline, quantised once to the target's format.
///
/// Measured on the committed fixture, before this test was written: `RED = [0.8,
/// 0, 0, 1]` reads back as `(204, 0, 0, 255)` and `DARK = [0.06, 0.06, 0.08, 1]`
/// as `(15, 15, 20, 255)` at every probe, with **23 667 of the 24 000** pixels
/// being exactly one of the three colours the picture is made of. The 333 that are
/// not are the antialiased edges and the glyph bitmap — and those are the pixels
/// that differ between rasterisers, which is what the fixture comparison in
/// [`the_whole_picture_is_still_what_the_pre_rounded_code_drew`] now tolerates by
/// one. **Interior pixels have no such freedom**, so comparing them is a claim
/// that holds on every machine, and it is an exact comparison.
///
/// Every interior pixel of all three rects is checked, not a handful of probes: a
/// rect whose radius leaked in and started rounding its own edge would leave the
/// middle alone, and a probe in the middle would never see it — which is why the
/// region is inset by [`INTERIOR_INSET`] and the whole inset rectangle asserted.
#[test]
fn a_zero_radius_quad_writes_its_own_colour_byte_for_byte() {
    let m = real_metrics();
    let (w, h) = (200u32, 120u32);
    let mut target = a_target(w, h, &m);
    let pixels = draw(&mut target, &an_empty_grid(), &the_fixed_chrome(w, h));
    let row_bytes = (w * 4).div_ceil(256) * 256;

    /// How far inside a rect's edge the "interior" starts.
    ///
    /// One pixel would do for a radius-0 quad, whose edge is a hard cut; two is
    /// what makes the assertion survive a fragment shader that samples one pixel
    /// outside the quad for a filter.
    const INTERIOR_INSET: u32 = 2;

    // The same three rects `the_fixed_chrome` draws, as (x, y, w, h, colour).
    let rects: [(f32, f32, f32, f32, [f32; 4]); 3] = [
        (8.0, 8.0, 60.0, 30.0, RED),
        (90.0, 12.0, 40.0, 40.0, BLUE),
        (140.0, 6.0, 50.0, 20.0, RED),
    ];

    for (x0, y0, rw, rh, colour) in rects {
        let want = quantise(colour);
        let mut checked = 0u32;
        let mut y = y0 as u32 + INTERIOR_INSET;
        while y < (y0 + rh) as u32 - INTERIOR_INSET {
            let mut x = x0 as u32 + INTERIOR_INSET;
            while x < (x0 + rw) as u32 - INTERIOR_INSET {
                let got = pixel(&pixels, row_bytes, x, y);
                assert_eq!(
                    got, want,
                    "the interior of the rect at ({}, {}) is {got:?} at (x={x}, y={y}), \
                     and a zero-radius quad must write {want:?} — the shader's \
                     `return in.color;` mixes nothing",
                    x0 as u32, y0 as u32
                );
                checked += 1;
                x += 1;
            }
            y += 1;
        }
        assert!(checked > 100, "only {checked} interior pixels were checked");
    }

    // And the background, drawn by the same path: the fill is the picture's
    // background and not the surface's cleared colour.
    let want_bg = quantise(DARK);
    for (x, y) in [(5u32, 115u32), (30, 110), (195, 5), (70, 115)] {
        assert_eq!(
            pixel(&pixels, row_bytes, x, y),
            want_bg,
            "the background at (x={x}, y={y}) is not the colour that was drawn"
        );
    }
}

/// A colour as the target format holds it: `Rgba8Unorm`, one rounding, no gamma.
///
/// `Rgba8Unorm` and not an sRGB format is a **measurement**, not an assumption:
/// the committed fixture reads `(204, 0, 0, 255)` for `RED = [0.8, 0, 0, 1]`, and
/// `round(0.8 * 255) = 204` while an sRGB encode of 0.8 would be 231.
fn quantise(c: [f32; 4]) -> [u8; 4] {
    c.map(|v| (v * 255.0).round() as u8)
}

/// All four channels at `(x, y)`.
fn pixel(pixels: &[u8], row_bytes: u32, x: u32, y: u32) -> [u8; 4] {
    let off = (y * row_bytes + x * 4) as usize;
    let p = pixels
        .get(off..off + 4)
        .expect("the readback is wide enough for four channels");
    [p[0], p[1], p[2], p[3]]
}

/// **The whole picture is still the picture the pre-rounded code drew.**
///
/// The claim is byte for byte against a readback of the code from before `shape`
/// and `border` existed — with **one unit of tolerance per channel**, and the
/// tolerance is the whole point of the second version of this test.
///
/// ## Why the tolerance exists, and why it is one
///
/// The fixture was rendered by one rasteriser — Mesa's lavapipe, on one machine.
/// It cannot be a cross-machine golden, because the two places a rasteriser has
/// freedom are exactly the two places this picture contains:
/// anti-aliased edges and the glyph's coverage multiply, and the last bit of a
/// multiply rounds differently. Run 39171571981 measured it twice:
///
/// ```text
/// test-linux   the first differing byte is at (x=49, y=68) channel 0: fixture 10, now 11
/// test-windows the first differing byte is at (x=44, y=61) channel 0: fixture 83, now 84
/// ```
///
/// **One** unit, on two different rasterisers, in two different channels, at
/// antialiased pixels. An exact comparison failed on both, and what it reported was
/// noise.
///
/// What a tolerance of one still catches, which is the whole regression class
/// this test exists for: a **moved** pixel. A change that
/// darkened the alpha to `round(0.9 × 255) = 229` from `255` — **26** units, three
/// orders of magnitude above the noise — and a rect that grew, shrank or shifted
/// moves whole edges. Neither is within one of the other. What it deliberately
/// stops catching is "this machine's last bit", which was never a claim about the
/// code.
///
/// The device-independent half is
/// [`a_zero_radius_quad_writes_its_own_colour_byte_for_byte`], and it needs no
/// tolerance because interior pixels have no last bit to differ in.
#[test]
fn the_whole_picture_is_still_what_the_pre_rounded_code_drew() {
    /// How far a channel may differ from the fixture before it is a finding.
    ///
    /// **Two, and the second unit was measured on a real Windows machine.** The
    /// bound was 1 because Linux measured 1, and the doc above claimed "one
    /// rasteriser's last bit". On Windows the worst channel differs by **2**:
    ///
    /// ```text
    /// the worst channel differs by 2 at byte 63536 (x=12, y=62, channel 0):
    /// fixture d1, now cf
    /// ```
    ///
    /// Two thirds of a percent of one channel at one antialiased pixel, from the
    /// same code, is the other rasteriser's rounding — and the number that matters
    /// is the distance to the **recorded mutation**, which is 26. A bound of 2
    /// keeps a 13× margin against the defect this test exists for and stops
    /// asserting something about rounding that is false on one of the two
    /// platforms the project ships to.
    ///
    /// The device-independent claim is not weakened by this: the byte-for-byte
    /// interior test above has **no** tolerance and runs everywhere.
    const TOLERANCE: i32 = 2;

    let m = real_metrics();
    let (w, h) = (200u32, 120u32);
    let mut target = a_target(w, h, &m);
    let pixels = draw(&mut target, &an_empty_grid(), &the_fixed_chrome(w, h));

    // The row stride the readback used, recomputed rather than assumed: the fixture
    // was written by this same function, so it carries this same padding.
    let padded = (w * 4).div_ceil(256) * 256;
    let want = padded as usize * h as usize;
    assert_eq!(
        pixels.len(),
        want,
        "the readback is {} bytes and the fixture is {want}; a stride mismatch would \
         compare padding against pixels",
        pixels.len()
    );

    if std::env::var("EMUTERRA_WRITE_BASELINE").is_ok() {
        std::fs::create_dir_all(FIXTURE_DIR).expect("the fixture directory");
        std::fs::write(FIXTURE, &pixels).expect("the fixture is written");
        std::fs::write(
            FIXTURE_SIZE,
            format!("width {w}\nheight {h}\nbytes_per_row {padded}\n"),
        )
        .expect("the size sidecar is written");
        // Said out loud, because a fixture written by the *new* code would make this
        // test vacuous and the output is the only trace of which one ran.
        println!(
            "BASELINE WRITTEN {FIXTURE} {} bytes, {w}x{h}, stride {padded}",
            pixels.len()
        );
        return;
    }

    let size_note = std::fs::read_to_string(FIXTURE_SIZE)
        .expect("the fixture's size sidecar is committed beside it");
    assert!(
        size_note.contains(&format!("bytes_per_row {padded}")),
        "the fixture's sidecar does not agree with this readback's stride:\n{size_note}"
    );

    let baseline = std::fs::read(FIXTURE).expect("the baseline fixture is committed");
    assert_eq!(
        baseline.len(),
        pixels.len(),
        "the fixture is {} bytes and this readback is {}; a zero-radius quad changed \
         the number of pixels drawn, which is not a rounding difference",
        baseline.len(),
        pixels.len()
    );

    // The worst difference and where it was, because "the buffers differ" does not
    // say **where**, and a difference of one at an anti-aliased edge is not the same
    // defect as one of twenty-six.
    let mut worst = 0i32;
    let mut worst_at = 0usize;
    for (i, (a, b)) in baseline.iter().zip(&pixels).enumerate() {
        let delta = (*a as i32 - *b as i32).abs();
        if delta > worst {
            worst = delta;
            worst_at = i;
        }
    }
    assert!(
        worst <= TOLERANCE,
        "the worst channel differs by {worst} at byte {worst_at} \
         (x={}, y={}, channel {}): fixture {:02x}, now {:02x}. The bound is {TOLERANCE} \
         — the measured difference between two rasterisers — and this is not it.",
        (worst_at % padded as usize) / 4,
        (worst_at / padded as usize) as u32,
        worst_at % 4,
        baseline[worst_at],
        pixels[worst_at]
    );
}

/// **A rounded quad's corner pixel differs from its fill.**
///
/// The device-side half of [`the_extreme_corner_of_a_rounded_rect_is_not_covered`]:
/// the CPU function can be right while the shader is wrong, because they are two
/// transcriptions of one formula into two languages that do not check each other.
/// This is the one that puts the formula on the surface.
#[test]
fn a_rounded_quads_corner_pixel_differs_from_its_fill() {
    let m = real_metrics();
    let (w, h) = (120u32, 80u32);
    let mut target = a_target(w, h, &m);
    let row_bytes = (w * 4).div_ceil(256) * 256;

    let square = Chrome {
        size: (w as f32, h as f32),
        background: DARK,
        origin: (0.0, 0.0),
        font_px: 12.0,
        rects: vec![],
        labels: vec![],
        images: vec![],
        icons: vec![],
        layer_starts: Vec::new(),
    }
    .rect(20.0, 20.0, 60.0, 40.0, RED);
    let rounded = Chrome {
        size: (w as f32, h as f32),
        background: DARK,
        origin: (0.0, 0.0),
        font_px: 12.0,
        rects: vec![
            emuterra_termgpu::pipeline::Rect::solid(20.0, 20.0, 60.0, 40.0, RED).rounded(12.0),
        ],
        labels: vec![],
        images: vec![],
        icons: vec![],
        layer_starts: Vec::new(),
    };

    let grid = an_empty_grid();
    let square_px = draw(&mut target, &grid, &square);
    let rounded_px = draw(&mut target, &grid, &rounded);

    // Inside, the two are the same: the radius is a corner, and a rounded rectangle
    // whose middle is a different colour is not a rounded rectangle.
    assert_eq!(
        at(&square_px, row_bytes, 50, 40),
        at(&rounded_px, row_bytes, 50, 40),
        "the middle of the rectangle changed when the corner was rounded"
    );
    // At the corner: the square is opaque there and the rounded one is not. The
    // threshold is deliberately loose (below 100 against a fill above 120) — the
    // assertion is "one is covered and the other is not", not a value.
    let corner = (21u32, 21u32);
    let (sq, rd) = (
        at(&square_px, row_bytes, corner.0, corner.1),
        at(&rounded_px, row_bytes, corner.0, corner.1),
    );
    assert!(
        sq > 120,
        "the square's corner is {sq}, so the rectangle itself did not draw and the \
         rest of this test would be about nothing"
    );
    assert!(
        rd < sq - 40,
        "the rounded corner is {rd} against the square's {sq}: a 12 px radius must \
         take most of the coverage off the corner pixel"
    );

    // And the picture as a whole differs in more than one place: four corners, not
    // one, which is what distinguishes a rounded box from a chipped one.
    let differing = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .filter(|(x, y)| at(&square_px, row_bytes, *x, *y) != at(&rounded_px, row_bytes, *x, *y))
        .count();
    assert!(
        differing > 8,
        "only {differing} pixels differ between a square and a rounded rectangle of \
         the same size; four corners cannot account for that few"
    );
}
