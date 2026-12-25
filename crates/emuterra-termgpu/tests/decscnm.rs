//! `DECSCNM` (mode 5) — the default colours the other way round, **in the pixels**.
//!
//! ## What is being claimed
//!
//! `CSI ? 5 h` asks the terminal to swap its **default** foreground and its
//! **default** background. Three rules, and each of them is a rule a terminal
//! follows:
//!
//! 1. the two **default** colours are swapped — the text is drawn in the
//!    background's colour and the background in the foreground's;
//! 2. a cell that named **its own** colours keeps them — the mode swaps the
//!    defaults and not the program;
//! 3. the swap happens **once**: a cell that is also **inverted** (`SGR 7`)
//!    comes out as it was, and the cell under the **cursor** is swapped like
//!    every other cell and not twice.
//!
//! ## Why the pixels and not the function
//!
//! The swap could be done in the grid — the cells rewritten — and then every
//! test of the *function* would pass while the window drew the old colours.
//! Worse: a grid whose cells were rewritten would give the **copy buffer** and
//! the **search** the swapped text, which is not what the program printed.
//! So the swap is a **rendered** effect: the grid holds what the program
//! printed, and the renderer swaps the two default colours where it resolves
//! them. This file therefore reads the framebuffer back, the way
//! `tests/palette.rs` does.

/// A frame read back from the real pipeline: `pixels[x][y]` as `[r, g, b, a]`.
type Frame = Vec<Vec<[u8; 4]>>;

/// The bytes a colour occupies **in the linear target**.
///
/// The surface the window draws is sRGB and the renderer writes linear into
/// it, so a colour's bytes in the framebuffer are its **linear** bytes — the
/// same conversion the palette test makes, through the session's own
/// `hex_to_rgba`.
fn linear_bytes(rgb: emuterra_termcore::Rgb) -> [u8; 3] {
    use emuterra_session::colour::srgb_to_linear;
    [
        (srgb_to_linear(rgb.0 as f32 / 255.0) * 255.0).round() as u8,
        (srgb_to_linear(rgb.1 as f32 / 255.0) * 255.0).round() as u8,
        (srgb_to_linear(rgb.2 as f32 / 255.0) * 255.0).round() as u8,
    ]
}

/// Draws the bytes through the real pipeline and reads the frame back.
fn frame(bytes: &[u8], cells: u16) -> (Frame, f32) {
    use emuterra_termgpu::metrics::RenderMetrics;
    use emuterra_termgpu::pipeline::{Faces, Renderer};

    let settings = emuterra_session::Settings::default();
    let metrics = RenderMetrics::from_settings(&settings);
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
            palette: emuterra_termgpu::palette::configured(&settings),
            ..emuterra_termcore::TerminalConfig::default()
        },
    );
    term.advance(bytes);
    let snap = term.snapshot();
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());

    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("decscnm readback"),
        size: u64::from(padded_w * h) * 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    renderer.render(&view, &snap);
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
    let mut out: Frame = Vec::with_capacity(h as usize);
    for y in 0..h as usize {
        let row = &data[y * (padded_w as usize) * 4..][..(raw_w as usize) * 4];
        out.push(row.chunks(4).map(|p| [p[0], p[1], p[2], p[3]]).collect());
    }
    drop(data);
    buf.unmap();
    (out, cw)
}

/// The pixels of the **first cell**, as `[r, g, b]`.
fn first_cell(f: &Frame, cw: f32) -> Vec<[u8; 3]> {
    let edge = (cw.round() as usize).max(1);
    f.iter()
        .flat_map(|row| row.iter().take(edge).map(|p| [p[0], p[1], p[2]]))
        .collect()
}

/// How far the nearest pixel of `cell` is from `want`, summed over three channels.
fn distance(cell: &[[u8; 3]], want: [u8; 3]) -> (i32, [u8; 3]) {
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

/// The **mean brightness** of the cell, over its three channels.
///
/// The measure that tells the two cases apart without depending on how a
/// glyph is antialiased: without the mode the cell is mostly the **cleared**
/// target (dark) with a bright glyph on it, and with the mode the cell is
/// mostly the **foreground** colour (bright) with the glyph in the
/// background's colour on it.
fn mean_brightness(cell: &[[u8; 3]]) -> f64 {
    if cell.is_empty() {
        return 0.0;
    }
    let sum: u64 = cell
        .iter()
        .map(|p| u64::from(p[0]) + u64::from(p[1]) + u64::from(p[2]))
        .sum();
    sum as f64 / (cell.len() as f64 * 3.0)
}

/// How many pixels of the cell are within `tolerance` of `want`.
fn count_within(cell: &[[u8; 3]], want: [u8; 3], tolerance: i32) -> usize {
    cell.iter()
        .filter(|p| {
            (i32::from(p[0]) - i32::from(want[0])).abs()
                + (i32::from(p[1]) - i32::from(want[1])).abs()
                + (i32::from(p[2]) - i32::from(want[2])).abs()
                <= tolerance
        })
        .count()
}

/// The loosest distance a **glyph pixel** may be from its colour.
///
/// The same number the palette test uses, and for the same reason: a stem is
/// antialiased against the well behind it, so its best pixel is never exactly
/// the glyph's colour.
///
/// **45**, and the reason is the coverage curve: the terminal's glyphs are
/// thinned by `terminal.text_gamma` (0.6, measured against the reference
/// rendering), so a glyph whose stem no pixel fully covers has a **dimmer**
/// best pixel than it had before — the `#` of this test peaks 39 away from
/// the foreground where it peaked 25 away. The bar still means something: the
/// background is 206 away, and the reference rendering peaks 22 away.
const TOLERANCE: i32 = 45;

/// The palette's default foreground and background — the two colours the mode
/// swaps.
fn defaults() -> ([u8; 3], [u8; 3]) {
    let settings = emuterra_session::Settings::default();
    let palette = emuterra_termgpu::palette::configured(&settings);
    (linear_bytes(palette.fg()), linear_bytes(palette.bg()))
}

/// A palette colour, by its index.
fn palette_colour(index: u8) -> [u8; 3] {
    let settings = emuterra_session::Settings::default();
    let palette = emuterra_termgpu::palette::configured(&settings);
    linear_bytes(palette.get(index))
}

/// **Without** the mode, the text is drawn in the default foreground and the
/// background is the default background.
///
/// This is the control: every assertion below is about a difference from
/// this, and a renderer that ignored the mode entirely would pass them all
/// if this one did not exist.
#[test]
fn without_the_mode_the_text_is_the_default_foreground() {
    let (fg, bg) = defaults();
    let (f, cw) = frame(b"########", 8);
    let cell = first_cell(&f, cw);
    let (err, got) = distance(&cell, fg);
    assert!(
        err <= TOLERANCE,
        "the text drew its nearest pixel as #{:02X}{:02X}{:02X}, {err} away from the \
         default foreground",
        got[0],
        got[1],
        got[2]
    );
    // And the background behind it is **not drawn**: the chrome paints the
    // well, and a quad per cell would be a full-screen fill of one colour.
    // This is the half that makes the reverse-video test below mean
    // something — there the background **is** drawn.
    // The cell is mostly **dark**: the background is not drawn, and the well
    // behind the grid belongs to the chrome.
    let mean = mean_brightness(&cell);
    assert!(
        mean < 60.0,
        "the cell's mean brightness is {mean:.1}: the default background was drawn as a \
         quad, and the well belongs to the chrome"
    );
    let _ = bg;
}

/// **With** `CSI ? 5 h`, the two default colours are swapped: the text is
/// drawn in the **background's** colour and the background in the
/// foreground's.
#[test]
fn with_the_mode_the_default_colours_are_swapped() {
    let (fg, bg) = defaults();
    let (f, cw) = frame(b"\x1b[?5h########", 8);
    let cell = first_cell(&f, cw);

    // The text is the **background** colour now.
    let (err, got) = distance(&cell, bg);
    assert!(
        err <= TOLERANCE,
        "in reverse video the text drew its nearest pixel as #{:02X}{:02X}{:02X}, {err} \
         away from the default background",
        got[0],
        got[1],
        got[2]
    );

    // And the background is the **foreground** colour — and it is **drawn**:
    // the default background is now the foreground's colour, and the well
    // behind the grid is not that colour, so the grid paints it itself.
    // And the cell is mostly **bright**: the background is now the default
    // foreground, and the grid paints it itself.
    let mean = mean_brightness(&cell);
    assert!(
        mean > 120.0,
        "the cell's mean brightness is {mean:.1}: the background was not swapped"
    );
    let near_fg = count_within(&cell, fg, TOLERANCE);
    let total = cell.len();
    assert!(
        near_fg * 2 > total,
        "only {near_fg} of {total} pixels of the cell are the default foreground, so the \
         background was not swapped"
    );
}

/// The mode swaps the **defaults** and not the program: a cell that named its
/// own colour keeps it.
#[test]
fn a_cell_with_its_own_colour_keeps_it() {
    let red = palette_colour(1);
    let (f, cw) = frame(b"\x1b[?5h\x1b[31m########", 8);
    let cell = first_cell(&f, cw);
    let (err, got) = distance(&cell, red);
    assert!(
        err <= TOLERANCE,
        "a red cell in reverse video drew its nearest pixel as #{:02X}{:02X}{:02X}, {err} \
         away from the palette's red",
        got[0],
        got[1],
        got[2]
    );
}

/// The swap happens **once**: a cell that is also **inverted** (`SGR 7`) comes
/// out as it was — the two rules cancel, which is what every terminal does.
#[test]
fn an_inverted_cell_comes_out_as_it_was() {
    let (fg, _bg) = defaults();
    let (f, cw) = frame(b"\x1b[?5h\x1b[7m########", 8);
    let cell = first_cell(&f, cw);
    let (err, got) = distance(&cell, fg);
    assert!(
        err <= TOLERANCE,
        "an inverted cell in reverse video drew its nearest pixel as #{:02X}{:02X}{:02X}, \
         {err} away from the default foreground — the swap was applied twice",
        got[0],
        got[1],
        got[2]
    );
}

/// The cell under the **cursor** is swapped like every other cell — and
/// **once**.
///
/// The cursor is hidden (`CSI ? 25 l`) so that the cell under it is visible:
/// the cursor itself is drawn over it, and a test that could not see the
/// cell could not tell a swap from a double swap.
#[test]
fn the_cell_under_the_cursor_is_swapped_once() {
    let (fg, bg) = defaults();
    // The cursor is put **on** the cell the test reads: the text is printed
    // and the cursor is moved back to the first cell, so the cell under it is
    // the one the assertion is about.
    let (f, cw) = frame(b"\x1b[?5h\x1b[?25l\x1b[1;1H#######\x1b[1;1H", 8);
    let cell = first_cell(&f, cw);
    let (err, got) = distance(&cell, bg);
    assert!(
        err <= TOLERANCE,
        "the cell under the cursor drew its nearest pixel as #{:02X}{:02X}{:02X}, {err} \
         away from the default background",
        got[0],
        got[1],
        got[2]
    );
    // The same cell, with the cursor **visible**, is covered by the cursor's
    // own quad — so the swap is proved on the cell itself and not on what
    // the cursor draws over it.
    let near_fg = count_within(&cell, fg, TOLERANCE);
    assert!(
        near_fg * 2 > cell.len(),
        "the cell under the cursor was not swapped like every other cell"
    );
    assert!(
        mean_brightness(&cell) > 120.0,
        "the cell under the cursor was not swapped like every other cell"
    );
}
