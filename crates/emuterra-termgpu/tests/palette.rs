//! The terminal's palette and the bold rule, as the renderer sees them.
//!
//! ## Why this file exists and what it is not
//!
//! `themes.rs` owns the hexes and audits them; this file answers the only question
//! that table cannot: **does the drawing path use them?** A palette that passes its
//! own audit while the renderer still resolves SGR 31 through a hard-coded f32
//! table is the same defect class as the five theme names that named a file which
//! did not exist — a table nobody reads.
//!
//! So every assertion here goes through `RenderMetrics::from_settings`, the same
//! constructor `main.rs` calls, and then through `theme::resolve`, the function the
//! pipeline calls once per cell.

use emuterra_session::colour::linear_to_srgb;
use emuterra_termcore::Color;
use emuterra_termgpu::theme;

/// The sRGB hex a cell would be drawn in, from the same path the pipeline uses.
fn drawn(settings: &emuterra_session::Settings, colour: Color, bold: bool) -> String {
    let m = emuterra_termgpu::metrics::RenderMetrics::from_settings(settings);
    // The **session's** palette — the one the terminal is built with and the one
    // a program may change. The renderer has no table of its own any more, so
    // this is the only palette there is.
    let palette = emuterra_termgpu::palette::configured(settings);
    let bright = bold && m.bold_is_bright;
    let fg = theme::resolve(theme::bold_bright(colour, bright), m.foreground, &palette);
    format!(
        "#{:02X}{:02X}{:02X}",
        linear_to_srgb(fg[0]),
        linear_to_srgb(fg[1]),
        linear_to_srgb(fg[2])
    )
}

/// **SGR 1 on red is the usual bright red.** The whole point of
/// `terminal.bold_is_bright`.
#[test]
fn bold_is_bright_maps_sgr_1_plus_red_to_ff8080() {
    let s = emuterra_session::Settings::default();
    assert_eq!(drawn(&s, Color::Indexed(1), true), "#FF8080");
    assert_eq!(drawn(&s, Color::Indexed(1), false), "#FF6060");
}

/// Turning the key off keeps the **normal** red — the second half of the claim, and
/// the half that a renderer which ignored the key entirely would also pass. It is
/// written as its own test so that passing it cannot come from the default being on.
#[test]
fn turning_the_key_off_keeps_ff6060() {
    let mut s = emuterra_session::Settings::default();
    s.set("terminal.bold_is_bright", "false")
        .expect("a schema key takes a value");
    assert_eq!(drawn(&s, Color::Indexed(1), true), "#FF6060");
}

/// The default is **on**, because the usual "Show bold font as brighter color" is checked, and
/// a default that silently disagreed with that expectation would surprise the user.
#[test]
fn bold_is_bright_is_on_by_default() {
    let s = emuterra_session::Settings::default();
    assert!(
        s.bool_or_default("terminal.bold_is_bright"),
        "the box is checked; a default that disagreed would defeat it"
    );
}

/// All sixteen of the usual colours reach the pixels, in the xterm order.
///
/// Sixteen assertions rather than one, because "the palette is wired in" is a claim
/// that a single spot check cannot make: a `match` that handled index 1 and
/// defaulted the rest would pass any single-colour test.
#[test]
fn all_sixteen_of_the_palettes_colours_reach_the_pixels() {
    let s = emuterra_session::Settings::default();
    let p = emuterra_session::themes::resolve_palette("classic-dark").palette;
    for i in 0..16u8 {
        assert_eq!(
            drawn(&s, Color::Indexed(i), false),
            p.hex_at(i),
            "SGR 3{i} drew the wrong colour"
        );
    }
}

/// An unknown palette name is **refused at the setting**, and the palette that is
/// drawn is the fallback.
///
/// Written as the refusal rather than as a fallback drawing because that is what
/// actually happens: `Settings::set` validates against the schema's enum, so a
/// `settings.toml` naming a palette nothing defines is caught at `emt config
/// set` and never reaches a window. `themes::resolve_palette` still answers for an
/// unknown name — `tests/theme_contrast.rs` asks it — because a name can also
/// arrive from a `themes.toml` or from a future source, and a caller that guessed
/// at that point would be drawing colours it did not choose.
#[test]
fn an_unknown_palette_name_is_refused_and_the_fallback_is_drawn() {
    let mut s = emuterra_session::Settings::default();
    let refused = s.set("terminal.palette", "no-such-palette");
    assert!(
        refused.is_err(),
        "the schema accepted a palette nothing defines"
    );
    assert_eq!(
        s.str_or_default("terminal.palette"),
        "classic-dark",
        "a refused value must not have been written"
    );
    assert_eq!(
        drawn(&s, Color::Indexed(1), false),
        "#FF6060",
        "so the window draws the default palette rather than a table of constants"
    );
}

/// The default text colour, the background and the cursor come from the palette.
///
/// These three keys used to hold their own defaults. They are **overrides** now, empty by
/// default, so a second palette would change all three.
#[test]
fn the_text_background_and_cursor_come_from_the_palette() {
    let s = emuterra_session::Settings::default();
    for key in [
        "terminal.foreground",
        "terminal.background",
        "terminal.cursor_color",
    ] {
        assert_eq!(
            s.str_or_default(key),
            "",
            "`{key}` must be empty by default, or it is a second copy of a palette value \
             and a second palette could never change it"
        );
    }
    let m = emuterra_termgpu::metrics::RenderMetrics::from_settings(&s);
    let p = emuterra_session::themes::resolve_palette("classic-dark").palette;
    assert_eq!(linear_to_srgb(m.foreground[0]), 0xEC);
    assert_eq!(linear_to_srgb(m.background[0]), 0x1E);
    assert_eq!(linear_to_srgb(m.cursor_color[0]), 0xB4);
    assert_eq!(
        m.background[0],
        emuterra_session::colour::hex_to_rgba(p.bg).unwrap()[0]
    );
}

/// An **explicit** override still wins, or the three keys would be dead the moment
/// they existed.
#[test]
fn an_explicit_override_beats_the_palette() {
    let mut s = emuterra_session::Settings::default();
    s.set("terminal.foreground", "#ff8800").unwrap();
    let m = emuterra_termgpu::metrics::RenderMetrics::from_settings(&s);
    assert_eq!(linear_to_srgb(m.foreground[0]), 0xFF);
    assert_eq!(linear_to_srgb(m.foreground[1]), 0x88);
    assert_eq!(linear_to_srgb(m.foreground[2]), 0x00);
}

/// Bold moves the **foreground** only, and only inside the 0..=7 column.
///
/// * `Indexed(9)` is already bright; bolding it must not walk off the end of the
///   table into the xterm cube.
/// * `Color::Default` and `Color::Rgb` are **not** ANSI indices and must pass
///   through untouched — bolding a truecolour cell into index 9 would repaint a
///   program's own colour.
#[test]
fn bold_touches_only_the_normal_column_of_indexed_colours() {
    assert_eq!(
        theme::bold_bright(Color::Indexed(1), true),
        Color::Indexed(9)
    );
    assert_eq!(
        theme::bold_bright(Color::Indexed(9), true),
        Color::Indexed(9)
    );
    assert_eq!(
        theme::bold_bright(Color::Indexed(1), false),
        Color::Indexed(1)
    );
    assert_eq!(theme::bold_bright(Color::Default, true), Color::Default);
    assert_eq!(
        theme::bold_bright(Color::Rgb(1, 2, 3), true),
        Color::Rgb(1, 2, 3)
    );
}

/// The rule is not "bold makes a colour lighter": a cell that is **not** bold keeps
/// its index whatever the key says, and the key alone changes nothing.
#[test]
fn the_key_alone_changes_no_pixels() {
    let on = emuterra_session::Settings::default();
    let mut off = emuterra_session::Settings::default();
    off.set("terminal.bold_is_bright", "false").unwrap();
    for i in 0..16u8 {
        assert_eq!(
            drawn(&on, Color::Indexed(i), false),
            drawn(&off, Color::Indexed(i), false),
            "the key changed an unbold cell at index {i}"
        );
    }
}

// ── the pixels ───────────────────────────────────────────────────────────────────

/// A frame read back from the real pipeline: `pixels[x][y]` as `[r, g, b, a]`.
type Frame = Vec<Vec<[u8; 4]>>;

/// The colour a cell is **actually drawn in**, read back from the real pipeline.
///
/// ## Why this exists and what it caught
///
/// Every test above calls `theme::resolve` itself. That proves the palette table
/// and the resolution function agree, and it proves **nothing** about
/// `pipeline.rs` — and this file was mutation-checked, which is how the hole was
/// found: replacing `&metrics.colors` in the pipeline's own call with
/// `&Colors::default()` left **all nine tests green**. The palette was in the
/// schema, in the table, in the metrics and in a function nobody called.
///
/// So this goes the whole way: bytes → `Terminal` → `Snapshot` → `Renderer` →
/// framebuffer → the bytes a person would see. `llvmpipe` is a software adapter
/// and that is enough: the question is which colour reaches the texture, not how
/// fast it gets there.
///
/// ## Two details that are not incidental
///
/// * `Rgba8Unorm` and not an sRGB format. The renderer writes **linear** values
///   (see `emuterra_session::colour`), so the readback is compared against the
///   palette's channels converted linear → byte and the swapchain's own encode is
///   not in the way.
/// * The target is **widened to a multiple of 64 px**. `COPY_BYTES_PER_ROW_ALIGNMENT`
///   is 256 bytes and the copy fails the validation layer otherwise — which is a
///   wgpu error, not a wrong colour, and an earlier version of this helper hit it.
fn frame(bytes: &[u8], cells: u16, settings: &emuterra_session::Settings) -> (Frame, usize, f32) {
    render_frames(bytes, cells, settings, &[None])
        .pop()
        .expect("one frame was asked for")
}

/// Draw the **same** grid several times through **one** `Renderer`, optionally
/// with different syntax spans each time, and read every frame back.
///
/// ## Why one renderer and not one per frame
///
/// Because the only question that needs two frames is a question about **state
/// that survives a frame** — "do the spans leak into the next draw?" — and a
/// renderer built fresh for each frame cannot answer it: a fresh renderer has no
/// previous frame to leak *from*. That is the whole claim, and it is why
/// [`frame`] delegates here rather than keeping its own body: one copy of the
/// readback arithmetic, with the multi-frame case as its generalisation.
///
/// `per_frame[i]` is the spans for frame `i`, or `None` for "draw it the way the
/// window always has".
#[allow(clippy::type_complexity)]
fn render_frames(
    bytes: &[u8],
    cells: u16,
    settings: &emuterra_session::Settings,
    per_frame: &[Option<Vec<Vec<emuterra_termcore::syntax::Span>>>],
) -> Vec<(Frame, usize, f32)> {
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
        label: Some("palette readback"),
        size: u64::from(padded_w * h) * 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut frames = Vec::with_capacity(per_frame.len());
    for syntax in per_frame {
        match syntax {
            Some(spans) => renderer.render_with_syntax(&view, &snap, spans),
            None => renderer.render(&view, &snap),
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
        frames.push((out, raw_w as usize, cw));
    }
    frames
}

/// The bytes `#rrggbb` occupies **in the linear target**.
///
/// **Linear, not sRGB, and that is the whole subtlety.** The surface the window
/// draws is sRGB and the renderer writes linear into it, so a `#FF8080` glyph
/// lands in the texture as `(1.0, 0.2158, 0.2158)` — the byte **`0x37`**, not
/// `0x80`. An earlier version of this helper round-tripped through
/// `linear_to_srgb` and asserted against `#FF8080`, and it failed on a build that
/// was **correct**: the nearest pixel came back as `#FE3737`, which is `#FF8080`
/// with the red channel one unit of blending short. The failure message is what
/// said so; a bare number would not have.
fn linear_bytes(hex: &str) -> [u8; 3] {
    let c = emuterra_session::colour::hex_to_rgba(hex).expect("the palette's own hex");
    [
        (c[0] * 255.0).round() as u8,
        (c[1] * 255.0).round() as u8,
        (c[2] * 255.0).round() as u8,
    ]
}

/// The pixels of **one cell**, the first column of the grid.
fn first_cell(f: &Frame, cw: f32) -> Vec<[u8; 3]> {
    let edge = (cw.round() as usize).max(1);
    f.iter()
        .flat_map(|row| row.iter().take(edge).map(|p| [p[0], p[1], p[2]]))
        .collect()
}

/// How far the nearest pixel of `cell` is from `want`, summed over three channels,
/// and which pixel that was.
///
/// Anti-aliasing means no pixel of a stem is ever exactly the glyph's colour, so
/// "is this colour present" is the wrong question and "which pixel came closest,
/// and how close" is the one with an answer. The tolerance below is loose enough
/// for a covered pixel and **far tighter than the 32/255** between the two reds,
/// which is what makes the second assertion below mean anything.
fn closest(cell: &[[u8; 3]], want: [u8; 3]) -> (i32, [u8; 3]) {
    cell.iter()
        .map(|p| {
            let d = (i32::from(p[0]) - i32::from(want[0])).abs()
                + (i32::from(p[1]) - i32::from(want[1])).abs()
                + (i32::from(p[2]) - i32::from(want[2])).abs();
            (d, *p)
        })
        .min_by_key(|(d, _)| *d)
        .expect("the cell has pixels")
}

/// How close a cell came to a colour, as `(distance, the pixel that got there)`.
///
/// The second half is for the message: a failure that prints only a number sends
/// the next person to the maths, and one that prints the pixel they actually got
/// sends them to the capture.
fn distance(cell: &[[u8; 3]], hex: &str) -> (i32, [u8; 3]) {
    closest(cell, linear_bytes(hex))
}

/// **SGR 1 on red is drawn in `#FF8080`, in the pixels.**
///
/// A block of `#` so a stem has a flat interior at 13 pt, and `mono-test.ttf`
/// through `Faces::single`, which means the glyph is drawn **twice** with
/// `terminal.bold_offset_px` rather than from a bold face — the colour is the same
/// either way, and using one face keeps the test about colour and not about which
/// weight file was bundled.
///
/// Mutation-checked: `&metrics.colors` → `&Colors::default()` in `pipeline.rs`
/// makes this fail, and it is the only test in this file that does.
#[test]
fn the_pipeline_draws_a_bold_red_cell_in_the_brights_red() {
    /// The loosest distance a **glyph pixel** may be from its colour.
    ///
    /// Not a guess. A stem's best pixel is antialiased against the well behind it:
    /// for the unbold red the measured nearest pixel is `#F41D1D` against a wanted
    /// `#FF1E1E`, which is **13** over three channels, and the red channel being
    /// 11 short is `30 + a·225 = 244` — the background `#1E1E1E` (linear 30) mixed
    /// at **a ≈ 0.95**. So 30 is a little under 90 % coverage: loose enough for a
    /// stem that never quite lands on a whole pixel, and **half** the distance
    /// between the two reds, which is 50 (green and blue 25 apart, red equal).
    const TOLERANCE: i32 = 30;

    let s = emuterra_session::Settings::default();

    let (f, _w, cw) = frame(b"\x1b[1;31m########", 8, &s);
    let bold = first_cell(&f, cw);
    let (err, got) = distance(&bold, "#FF8080");
    assert!(
        err <= TOLERANCE,
        "a bold red cell drew its nearest pixel as #{:02X}{:02X}{:02X}, {err} away from \
         the palette's #FF8080 (a tolerance of {TOLERANCE} over three channels)",
        got[0],
        got[1],
        got[2]
    );

    let (f, _w, cw) = frame(b"\x1b[0;31m########", 8, &s);
    let plain = first_cell(&f, cw);
    let (err, got) = distance(&plain, "#FF6060");
    assert!(
        err <= TOLERANCE,
        "an **unbold** red cell drew its nearest pixel as #{:02X}{:02X}{:02X}, {err} away \
         from #FF6060",
        got[0],
        got[1],
        got[2]
    );

    // And the two are genuinely far apart, so the two assertions above are not
    // both passing on "some red reached the texture".
    let (bold_err, _) = distance(&plain, "#FF8080");
    assert!(
        bold_err > TOLERANCE,
        "an unbold red cell came within {bold_err} of the **bold** red, so the bright \
         column would satisfy both assertions with the rule switched off"
    );
}

// ## Where the palette's **background** reaches the screen, and why it is not here
//
// The renderer draws **no** background fill: a cell whose background is the
// default is never pushed as a quad (`pipeline.rs`: `if bg != bg_default`), so the
// framebuffer is whatever the target was cleared to. The well a person sees is
// `chrome.rs`'s `fill(&mut c, &l.terminal, cfg.terminal_background)` — the chrome
// paints it and the grid is drawn on top. That is why `terminal_background` had to
// move off the theme's `sunken` at the same moment the key became an override: the
// palette's `#1E1E1E` is drawn by a **different crate** from the palette's red, and
// a test that only asked the renderer would have passed while the window showed
// `#0c0c0c`.
//
// The assertion for it lives where the drawing is — `crates/emuterra-ui/tests/look.rs`
// (`the_terminal_band_is_filled_with_the_schemas_own_background`) — and the Windows
// capture is the pixels: `#1E1E1E` is the single most common colour in the frame, at
// 200 743 of 816x639. An earlier version of this file tried to prove it here, and
// failed for exactly the reason above.

/// The red a `Red` slot resolves to, from the same table the pipeline reads.
const SLOT_RED: &str = "#FF6060";

/// Every pixel of a frame, flattened — for a comparison that is about **colours
/// anywhere in the frame** rather than about a particular cell.
fn flat(f: &Frame) -> Vec<[u8; 3]> {
    f.iter().flatten().map(|p| [p[0], p[1], p[2]]).collect()
}

/// How much redder than grey a pixel is: `r - g`.
///
/// The default foreground `#ECECEC` is grey and the palette's red `#FF6060` is
/// not, so `r - g` is what separates them. It is **not** "redness" in general —
/// the palette's green would read negative.
fn redness(p: [u8; 4]) -> i32 {
    i32::from(p[0]) - i32::from(p[1])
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

/// One row, one slot, one run.
fn span(start: usize, end: usize) -> Vec<Vec<emuterra_termcore::syntax::Span>> {
    vec![vec![emuterra_termcore::syntax::Span {
        start,
        end,
        slot: emuterra_termcore::syntax::Slot::Red,
    }]]
}

/// **A span turns the row into the palette's red, and nothing else does.** Read
/// back from the framebuffer, in the same way
/// [`the_pipeline_draws_a_bold_red_cell_in_the_brights_red`] is.
///
/// ## Why the comparison is over the **whole frame**, and not per cell
///
/// An earlier version of this test indexed the framebuffer by cell and asserted
/// "the cell outside the span is drawn as before". It failed, and the reason is a
/// fact about the **test font** rather than about the syntax code: `mono-test.ttf`'s
/// `#` does not sit inside its cell. Ten ink groups appear across an 80-px row
/// that holds eight 10-px cells, and a span on cell 3 changed pixels at
/// x = 48..66 — so "the pixel range of cell 3" is not a question this framebuffer
/// can answer.
///
/// The claims that **can** be answered without cell geometry, and they are the
/// ones that matter:
///
/// 1. the highlighted frame reaches the palette's red and the unhighlighted one
///    does not — the override happened, and it used the palette;
/// 2. **every** pixel that changed became **redder**, so nothing else was
///    repainted: an implementation that tinted the background, moved the glyphs
///    or brightened the well fails here;
/// 3. a span over **part** of a row changes a **strict subset** of what a span
///    over all of it changes, which is "only the cells it covers" asked in the
///    only way this framebuffer can be asked.
#[test]
fn a_span_repaints_with_the_palettes_colour_and_changes_nothing_else() {
    /// The tolerance [`the_pipeline_draws_a_bold_red_cell_in_the_brights_red`]
    /// derives from a measured stem pixel: 30 over three channels, a little under
    /// 90 % coverage, and **half** the 50 that separates the two reds.
    const TOLERANCE: i32 = 30;

    let s = emuterra_session::Settings::default();
    let (highlighted, _, _) = render_frames(b"########", 8, &s, &[Some(span(0, 8))])
        .pop()
        .expect("one frame");
    let (plain, _, _) = frame(b"########", 8, &s);

    let (err, got) = distance(&flat(&highlighted), SLOT_RED);
    assert!(
        err <= TOLERANCE,
        "with the span the nearest pixel to the palette's red was #{:02X}{:02X}{:02X}, \
         {err} away",
        got[0],
        got[1],
        got[2]
    );

    let (err, _) = distance(&flat(&plain), SLOT_RED);
    assert!(
        err > TOLERANCE,
        "the **unhighlighted** frame came within {err} of {SLOT_RED}, so the assertion \
         above could pass without the span doing anything"
    );

    let changed = differing(&plain, &highlighted);
    assert!(
        changed.len() > 100,
        "the span changed {} pixels",
        changed.len()
    );

    // **No** changed pixel got *less* red. That is the half that catches an
    // implementation which also touched something it should not have — a
    // background tint, a glyph moved off its cell, the well brightened.
    //
    // The tolerance is **4**, not 0: an antialiased edge pixel on a dark well
    // rounds differently when the glyph it is next to changes colour, and an
    // earlier version of this assertion (`after > before + 30`, for *every*
    // changed pixel) failed on `pixel (12, 5) changed but not towards red:
    // r-g 0 -> 1`. One unit is rounding, not a repaint.
    for (x, y) in &changed {
        let before = redness(plain[*y][*x]);
        let after = redness(highlighted[*y][*x]);
        assert!(
            after >= before - 4,
            "pixel ({x}, {y}) changed and became **less** red: r-g {before} -> {after}"
        );
    }
    // …and a large number became much redder, which is the span actually doing
    // its work rather than one stray pixel.
    let strong = changed
        .iter()
        .filter(|(x, y)| redness(highlighted[*y][*x]) > redness(plain[*y][*x]) + 30)
        .count();
    assert!(
        strong > 100,
        "only {strong} of {} changed pixels moved towards the red; the span did \
         almost nothing",
        changed.len()
    );
}

/// **A span over part of a row changes a strict subset of what a span over the
/// whole row changes** — "only the cells it covers", asked in the only way this
/// framebuffer can be asked.
#[test]
fn a_span_over_part_of_a_row_changes_less_than_a_span_over_all_of_it() {
    let s = emuterra_session::Settings::default();
    let (all, _, _) = render_frames(b"########", 8, &s, &[Some(span(0, 8))])
        .pop()
        .expect("one frame");
    let (half, _, _) = render_frames(b"########", 8, &s, &[Some(span(0, 4))])
        .pop()
        .expect("one frame");
    let (plain, _, _) = frame(b"########", 8, &s);

    let changed_all = differing(&plain, &all);
    let changed_half = differing(&plain, &half);
    assert!(
        !changed_half.is_empty() && changed_half.len() < changed_all.len(),
        "half a row changed {} pixels and all of it changed {} — the span's extent \
         does not reach the drawing",
        changed_half.len(),
        changed_all.len()
    );
    for at in &changed_half {
        assert!(
            changed_all.contains(at),
            "pixel {at:?} changed under the half-row span but not under the whole-row \
             span, so the span repainted something outside its own cells"
        );
    }
}

/// **A span list that is empty is the same as no span list at all.**
///
/// A test that only checked the highlighted path could not see a default that
/// had quietly become a highlight of everything — and the window holds
/// `Option<Highlighter>`, so "no spans" is a state the product is actually in.
#[test]
fn an_empty_span_list_draws_exactly_what_no_spans_draw() {
    let s = emuterra_session::Settings::default();
    let (none, _, _) = frame(b"########", 8, &s);
    let (empty, _, _) = render_frames(b"########", 8, &s, &[Some(Vec::new())])
        .pop()
        .expect("one frame");
    assert_eq!(
        empty, none,
        "an empty span list changed pixels; `None` and `Some(vec![])` must agree"
    );
}

/// The spans do not survive the frame. A renderer that kept them would colour the
/// **next** draw from a screen that is no longer on it.
///
/// Both frames go through **one** renderer, which is the only way to ask it: a
/// fresh renderer has no previous frame to leak *from*.
#[test]
fn spans_do_not_leak_into_the_next_frame() {
    let s = emuterra_session::Settings::default();
    // **Three** frames through one renderer: highlighted, plain, highlighted
    // again. The middle one is the question — did the first frame's spans survive
    // it? — and the third one is the other half: a "fix" that simply cleared the
    // override and left it cleared would pass a two-frame test and fail this one.
    let mut out = render_frames(
        b"########",
        8,
        &s,
        &[Some(span(0, 8)), None, Some(span(0, 8))],
    )
    .into_iter();
    let (first, _, _) = out.next().expect("the first highlighted frame");
    let (second, _, _) = out.next().expect("the plain frame");
    let (third, _, _) = out.next().expect("the second highlighted frame");

    assert_ne!(
        second, first,
        "the plain frame drew through the previous frame's spans — the syntax override \
         is per-frame state and must be cleared when the draw returns"
    );
    assert_eq!(
        third, first,
        "the third frame did not get the spans the first one did, so the override is \
         not being applied per draw"
    );
}

/// **Every colour slot is the palette's ANSI index, and nothing else changes the
/// cell's colour.** Checked through [`theme::syntax_colour`] — the function the
/// pipeline calls, which is what makes the framebuffer tests above tests of
/// *this* rule and not of a rule that lives somewhere else.
#[test]
fn a_colour_slot_is_the_palettes_own_index_and_an_attribute_slot_is_not_a_colour() {
    use emuterra_termcore::syntax::Slot;

    for (slot, index) in [
        (Slot::Red, 1u8),
        (Slot::Green, 2),
        (Slot::Yellow, 3),
        (Slot::Blue, 4),
        (Slot::Magenta, 5),
        (Slot::Cyan, 6),
    ] {
        assert_eq!(
            theme::syntax_colour(Color::Default, Some(slot)),
            Color::Indexed(index),
            "{} is palette index {index}",
            slot.name()
        );
    }

    // Underline and Blinking are attributes. They must leave the colour **exactly**
    // as it was.
    for slot in [Slot::Underline, Slot::Blinking] {
        assert_eq!(
            theme::syntax_colour(Color::Rgb(1, 2, 3), Some(slot)),
            Color::Rgb(1, 2, 3),
            "{} changes no colour",
            slot.name()
        );
    }
    assert_eq!(
        theme::syntax_colour(Color::Rgb(1, 2, 3), None),
        Color::Rgb(1, 2, 3),
        "no slot changes no colour"
    );
}

/// The attribute slots **add** an underline and never take one away.
#[test]
fn an_attribute_slot_adds_an_underline_and_removes_nothing() {
    use emuterra_termcore::syntax::Slot;
    use emuterra_termcore::Underline;

    let plain = emuterra_termcore::CellAttrs::default();
    assert_eq!(
        theme::syntax_attribute(plain, Some(Slot::Underline)).underline(),
        Underline::Single
    );
    assert_eq!(
        theme::syntax_attribute(plain, Some(Slot::Blinking)).underline(),
        Underline::Single,
        "Blinking underlines because this renderer draws no blink at all — see the \
         function's doc; a span that changed nothing would be indistinguishable \
         from a definition that did not load"
    );
    assert_eq!(
        theme::syntax_attribute(plain, None).underline(),
        Underline::None,
        "no slot adds nothing"
    );

    let mut doubled = emuterra_termcore::CellAttrs::default();
    doubled.set_underline(Underline::Double);
    assert_eq!(
        theme::syntax_attribute(doubled, Some(Slot::Underline)).underline(),
        Underline::Double,
        "the program's own underline survives"
    );
}

/// **`OSC 4` reaches the indexed cells and nothing else.**
///
/// The whole claim of the task, read back from the **framebuffer**: bytes →
/// `Terminal` → `Snapshot` → `Renderer` → the bytes a person would see.
///
/// ## Why it is four frames and not one
///
/// Because a framebuffer cannot be indexed by cell — the test face's `#` does
/// not sit inside its 10-px cell — so "the cell that changed" is not a
/// question this frame can answer. What it *can* answer is "did these two
/// frames change, and how", and that is what each of the four claims below
/// asks:
///
/// 1. the row of **indexed** cells is drawn in the new colour;
/// 2. the same row without the change is not;
/// 3. a **truecolour** row is byte for byte the same with and without the
///    change — a program's own colour is not the palette's to change;
/// 4. the **default** row is byte for byte the same — `OSC 4` changes an
///    index, not the terminal's own text colour.
#[test]
fn an_osc4_change_reaches_indexed_cells_and_nothing_else() {
    /// The loosest distance a **glyph pixel** may be from its colour.
    ///
    /// The same 30 the bold-red test above derives from a measured stem pixel:
    /// a little under 90 % coverage, and half the distance between the two
    /// reds.
    const TOLERANCE: i32 = 30;

    let s = emuterra_session::Settings::default();
    const CHANGE: &[u8] = b"\x1b]4;1;rgb:00/00/ff\x07";

    // 1 and 2: the indexed row.
    let (plain, _, _) = frame(b"\x1b[31m########", 8, &s);
    let mut changed_bytes = b"\x1b[31m########".to_vec();
    changed_bytes.extend_from_slice(CHANGE);
    let (changed, _, _) = frame(&changed_bytes, 8, &s);

    let (err, got) = distance(&flat(&changed), "#0000FF");
    assert!(
        err <= TOLERANCE,
        "after `OSC 4;1` the nearest pixel to the new colour was \
         #{:02X}{:02X}{:02X}, {err} away",
        got[0],
        got[1],
        got[2]
    );
    let (err, _) = distance(&flat(&plain), "#0000FF");
    assert!(
        err > TOLERANCE,
        "the **unchanged** frame came within {err} of the new colour, so the assertion \
         above could pass without the change doing anything"
    );
    // And the plain frame really is the palette's red — so the two frames are
    // not both "some red reached the texture".
    let (err, _) = distance(&flat(&plain), "#FF6060");
    assert!(
        err <= TOLERANCE,
        "the unchanged frame is not the palette's red either ({err} away)"
    );

    // 3: a truecolour row is not repainted.
    let mut true_bytes = b"\x1b[38;2;18;52;86m########".to_vec();
    true_bytes.extend_from_slice(CHANGE);
    let (truecolour, _, _) = frame(&true_bytes, 8, &s);
    let (plain_truecolour, _, _) = frame(b"\x1b[38;2;18;52;86m########", 8, &s);
    assert_eq!(
        truecolour, plain_truecolour,
        "a program's own truecolour changed when the palette did"
    );

    // 4: the default text colour did not change either.
    let mut default_bytes = b"########".to_vec();
    default_bytes.extend_from_slice(CHANGE);
    let (defaulted, _, _) = frame(&default_bytes, 8, &s);
    let (plain_defaulted, _, _) = frame(b"########", 8, &s);
    assert_eq!(
        defaulted, plain_defaulted,
        "the default text colour changed when an index did"
    );
}

/// The renderer's **own** table is gone.
///
/// The deletion is the task's point, and a deletion nobody checks is a
/// deletion that comes back. This reads the two files the table lived in and
/// refuses the **definitions** — the prose that remembers the old names is
/// allowed, because a file that says what it used to hold is worth more than
/// a file that pretends it never did.
///
/// The other half of the proof is the **compiler**: this test file resolves
/// every colour through the session's palette, so anything in the crate that
/// still reached the old table would not build. The text of `file`, or — for a
/// file that became a directory of parts — of `<name>/mod.rs` and every part
/// beside it.
fn source_text(src: &std::path::Path, file: &str) -> String {
    let single = src.join(file);
    if single.is_file() {
        return std::fs::read_to_string(&single)
            .unwrap_or_else(|e| panic!("{file} must exist: {e}"));
    }
    let dir = src.join(file.trim_end_matches(".rs"));
    let mut text = String::new();
    for entry in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{file} must exist: {e}")) {
        let path = entry.expect("a directory entry").path();
        text.push_str(&std::fs::read_to_string(&path).expect("a part is readable"));
    }
    text
}

#[test]
fn the_renderers_own_table_is_gone() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for file in ["theme.rs", "metrics.rs", "pipeline.rs"] {
        let text = source_text(&src, file);
        for needle in [
            "pub const ANSI_16_DEFAULT",
            "pub fn xterm256_cube",
            "pub struct Colors",
            "fn palette_linear",
        ] {
            assert!(
                !text.contains(needle),
                "{file} still defines `{needle}`; the palette is data now and the \
                 renderer's own table is gone"
            );
        }
    }
}
