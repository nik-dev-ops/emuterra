//! The cell override — a selection and a search match, in the pixels.
//!
//!
//! ## Why the comparison is over the **whole frame**
//!
//! The method of `tests/palette.rs` and of `crates/emuterra-ui/tests/syntax_pixels.rs`,
//! and the reason is a fact about the **test font**: `mono-test.ttf`'s `#` does
//! not sit inside its 10-px cell, so ten ink groups appear across an 80-px row
//! that holds eight cells. "The pixels of cell 3" is therefore not a question
//! this framebuffer can answer, and an earlier version of the syntax test failed
//! on exactly that. What the frame *can* answer is "did these two frames
//! change, and where" — and that is what the claims below ask.
//!
//! ## What is **not** claimed here
//!
//! That the window draws a selection: the window does not read the overrides yet. What
//! is claimed is that the renderer **can** draw them, that it draws them **only** over
//! the cells they cover, and that an override does not outlive its frame.

use emuterra_session::Settings;
use emuterra_termgpu::pipeline::CellHighlight;

/// A frame read back from the real pipeline: `pixels[x][y]` as `[r, g, b, a]`.
type Frame = Vec<Vec<[u8; 4]>>;

/// The selection colour, as the renderer receives it: **linear** RGBA.
///
/// The hex is `terminal.selection_color`'s default and the conversion is the
/// one every colour in this repository goes through
/// (`emuterra_session::colour::hex_to_rgba`), because the renderer writes
/// linear values into the target.
fn linear(hex: &str) -> [f32; 4] {
    emuterra_session::colour::hex_to_rgba(hex).expect("a colour this file can read")
}

/// The bytes a colour occupies **in the linear target**.
///
/// The target is `Rgba8Unorm` and it holds **linear** bytes, so a `#FF0000`
/// glyph lands in the texture as `(1.0, 0.0, 0.0)` — the byte `0x00` for the
/// green and the blue, not `0x80`. An earlier version of the helper in
/// `tests/palette.rs` round-tripped through `linear_to_srgb` and failed on a
/// build that was **correct**.
fn linear_bytes(hex: &str) -> [u8; 3] {
    let c = linear(hex);
    [
        (c[0] * 255.0).round() as u8,
        (c[1] * 255.0).round() as u8,
        (c[2] * 255.0).round() as u8,
    ]
}

/// The loosest distance a **glyph pixel** may be from its colour.
///
/// The same 30 over three channels that `tests/palette.rs` derives from a
/// measured stem pixel: a little under 90 % coverage of a stem antialiased
/// against the well behind it, and **half** the 50 that separates the palette's
/// two reds — so the number is loose enough for a stem that never quite lands
/// on a whole pixel and tight enough that "some red reached the texture" is
/// not what it accepts.
const TOLERANCE: i32 = 30;

/// The selection's colour, and the terminal's own background — the two the
/// draws are made of.
const SELECTION: &str = "#3a5fcd";
const WELL: &str = "#1E1E1E";

/// How far the nearest pixel of `frame` is from `want`, and which pixel it was.
fn closest(f: &Frame, want: [u8; 3]) -> (i32, [u8; 3]) {
    f.iter()
        .flatten()
        .map(|p| [p[0], p[1], p[2]])
        .map(|p| {
            let d = (i32::from(p[0]) - i32::from(want[0])).abs()
                + (i32::from(p[1]) - i32::from(want[1])).abs()
                + (i32::from(p[2]) - i32::from(want[2])).abs();
            (d, p)
        })
        .min_by_key(|(d, _)| *d)
        .expect("the frame has pixels")
}

/// The distance of the nearest pixel of the frame to the colour.
fn distance(f: &Frame, hex: &str) -> (i32, [u8; 3]) {
    closest(f, linear_bytes(hex))
}

/// The pixel positions where two frames differ.
fn differing(a: &Frame, b: &Frame) -> Vec<(usize, usize)> {
    let mut at = Vec::new();
    for (y, (ra, rb)) in a.iter().zip(b.iter()).enumerate() {
        for (x, (pa, pb)) in ra.iter().zip(rb.iter()).enumerate() {
            if pa != pb {
                at.push((x, y));
            }
        }
    }
    at
}

/// Draw the same grid several times through **one** `Renderer`, optionally with
/// an override each time, and read every frame back.
///
/// ## Why one renderer and not one per frame
///
/// Because the only question that needs two frames is a question about **state
/// that survives a frame** — "does the override leak into the next draw?" — and
/// a renderer built fresh for each frame cannot answer it: a fresh renderer has
/// no previous frame to leak *from*.
///
/// `per_frame[i]` is the overrides for frame `i`, or `None` for "draw it the
/// way the window always has".
fn render_frames(
    bytes: &[u8],
    cells: u16,
    settings: &Settings,
    per_frame: &[Option<Vec<CellHighlight>>],
) -> Vec<Frame> {
    use emuterra_termgpu::metrics::RenderMetrics;
    use emuterra_termgpu::pipeline::{Faces, Renderer};

    let metrics = RenderMetrics::from_settings(settings);
    let cw = metrics.cell_width;
    let ch = metrics.cell_height;
    let raw_w = (cw * cells as f32).ceil() as u32;
    let padded_w = raw_w.div_ceil(64) * 64;
    let h = ch.ceil() as u32;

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
    let target = emuterra_termgpu::device::offscreen_target(&device, padded_w, h);
    let mut renderer = Renderer::new(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8Unorm,
        metrics,
        Faces::single(font),
    );

    let mut term = emuterra_termcore::Terminal::with_config(
        cells,
        1,
        emuterra_termcore::TerminalConfig {
            palette: emuterra_termgpu::palette::configured(settings),
            ..emuterra_termcore::TerminalConfig::default()
        },
    );
    term.advance(bytes);
    let snap = term.snapshot();
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());

    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("highlight readback"),
        size: u64::from(padded_w * h) * 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut frames = Vec::with_capacity(per_frame.len());
    for highlights in per_frame {
        match highlights {
            Some(list) => {
                renderer.render_with_overlays(&view, &snap, &[], list);
            }
            None => {
                renderer.render(&view, &snap);
            }
        };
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
                    bytes_per_row: Some(padded_w * 4),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: padded_w,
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
            .expect("the readback buffer is mapped");

        let mut out = Vec::with_capacity(h as usize);
        for y in 0..h as usize {
            let row = &data[y * (padded_w as usize) * 4..][..(raw_w as usize) * 4];
            out.push(row.chunks(4).map(|p| [p[0], p[1], p[2], p[3]]).collect());
        }
        // **Unmapped before the next frame**: the buffer is reused, and a copy
        // into a mapped buffer is a validation error, not a wrong colour.
        drop(data);
        buf.unmap();
        frames.push(out);
    }
    frames
}

/// The frame the window draws today: no overrides at all.
fn plain(bytes: &[u8], cells: u16, settings: &Settings) -> Frame {
    render_frames(bytes, cells, settings, &[None])
        .pop()
        .expect("one frame was asked for")
}

/// **An override changes the pixels of the cells it covers and nothing else.**
///
/// Three claims, and the middle one is the one that is hard:
///
/// 1. the overridden frame reaches the **selection's** colour and the plain one
///    does not — the override happened, and it used the colour it was given;
/// 2. an override over **part** of a row changes a **strict subset** of what an
///    override over all of it changes, and every pixel it changed is one the
///    wider override also changed — "only the cells it covers", asked in the
///    only way this framebuffer can be asked;
/// 3. the cells outside the override are **untouched** — which is claim 2 read
///    the other way round, and is the half that catches an implementation that
///    tints the whole row.
#[test]
fn a_highlight_changes_only_the_pixels_of_its_cells() {
    let s = Settings::default();
    let all = vec![CellHighlight::background(0, 0, 8, linear(SELECTION))];
    let half = vec![CellHighlight::background(0, 0, 4, linear(SELECTION))];

    let over_all = render_frames(b"########", 8, &s, &[Some(all)])
        .pop()
        .expect("a frame");
    let over_half = render_frames(b"########", 8, &s, &[Some(half)])
        .pop()
        .expect("a frame");
    let plain_frame = plain(b"########", 8, &s);

    // 1: the colour is there, and it is not there without the override.
    let (err, got) = distance(&over_all, SELECTION);
    assert!(
        err <= TOLERANCE,
        "with the override the nearest pixel to the selection's {SELECTION} was \
         #{:02X}{:02X}{:02X}, {err} away",
        got[0],
        got[1],
        got[2]
    );
    let (err, _) = distance(&plain_frame, SELECTION);
    assert!(
        err > TOLERANCE,
        "the **plain** frame came within {err} of {SELECTION}, so the assertion above \
         could pass without the override doing anything"
    );

    // 2: the narrower override changes fewer pixels, and the same ones.
    let changed_all = differing(&plain_frame, &over_all);
    let changed_half = differing(&plain_frame, &over_half);
    assert!(
        !changed_all.is_empty(),
        "the override changed 0 pixels, so the renderer is not drawing it"
    );
    assert!(
        !changed_half.is_empty() && changed_half.len() < changed_all.len(),
        "half a row changed {} pixels and all of it changed {} — the override's extent \
         does not reach the drawing",
        changed_half.len(),
        changed_all.len()
    );
    for at in &changed_half {
        assert!(
            changed_all.contains(at),
            "pixel {at:?} changed under the half-row override but not under the \
             whole-row one, so the override repainted something outside its own cells"
        );
    }
}

/// **No override changes no pixel.**
///
/// The state the product is in until the window reads the overrides: the
/// renderer is handed an empty list, and an empty list must be the same as no
/// list at all. A test that only checked the overridden path could not see a
/// default that had quietly become an override of everything.
#[test]
fn no_highlight_changes_no_pixel() {
    let s = Settings::default();
    let none = plain(b"########", 8, &s);
    let empty = render_frames(b"########", 8, &s, &[Some(Vec::new())])
        .pop()
        .expect("one frame");
    let changed = differing(&empty, &none);
    assert!(
        changed.is_empty(),
        "an empty override list changed {} pixels; `None` and `Some(vec![])` must agree",
        changed.len()
    );
}

/// **An override does not outlive its frame.**
///
/// Both frames go through **one** renderer, which is the only way to ask it: a
/// fresh renderer has no previous frame to leak *from*. Three frames, because a
/// "fix" that simply cleared the override and left it cleared would pass a
/// two-frame test and fail this one.
#[test]
fn a_highlight_does_not_outlive_its_frame() {
    let s = Settings::default();
    let list = vec![CellHighlight::background(0, 0, 8, linear(SELECTION))];
    let mut out =
        render_frames(b"########", 8, &s, &[Some(list.clone()), None, Some(list)]).into_iter();
    let first = out.next().expect("the first overridden frame");
    let second = out.next().expect("the plain frame");
    let third = out.next().expect("the second overridden frame");

    let leaked = differing(&second, &first);
    assert!(
        !leaked.is_empty(),
        "the plain frame drew through the previous frame's override — the override is \
         per-frame state and must be cleared when the draw returns"
    );
    let missing = differing(&third, &first);
    assert!(
        missing.is_empty(),
        "the third frame did not get the override the first one did ({} pixels differ), \
         so the override is not being applied per draw",
        missing.len()
    );
}

/// **The foreground override is drawn when it is given.**
///
/// The foreground is **optional**: a selection keeps the text's own colour,
/// and a search match — whose colour is light — carries the terminal's own
/// background as the text colour. This is the half that says the optional part
/// works: the glyphs are drawn in the colour that was handed over.
///
/// The background of the cell is the **well's** colour, so the only thing that
/// changes in this frame is the text: a frame where the background changed
/// would not prove that the *foreground* was drawn.
#[test]
fn the_foreground_override_is_drawn_when_given() {
    let s = Settings::default();
    const MATCH: &str = "#FF0000";
    let list = vec![CellHighlight::with_foreground(
        0,
        0,
        8,
        linear(WELL),
        linear(MATCH),
    )];

    let overridden = render_frames(b"########", 8, &s, &[Some(list)])
        .pop()
        .expect("one frame");
    let plain_frame = plain(b"########", 8, &s);

    let (err, got) = distance(&overridden, MATCH);
    assert!(
        err <= TOLERANCE,
        "with the foreground override the nearest pixel to {MATCH} was \
         #{:02X}{:02X}{:02X}, {err} away",
        got[0],
        got[1],
        got[2]
    );
    let (err, _) = distance(&plain_frame, MATCH);
    assert!(
        err > TOLERANCE,
        "the **plain** frame came within {err} of {MATCH}, so the assertion above could \
         pass without the override doing anything"
    );
}
