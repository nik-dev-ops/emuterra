//! The SGR attributes are **drawn**, not parsed and dropped.
//!
//! ## What was broken
//!
//! `SnapshotCell::attrs` carried bold, italic, underline, strike, overline, inverse and
//! invisible — and `build_damaged` read `cell.fg`, `cell.bg`, `cell.width` and
//! `cell.text` and **never read the attributes at all**. `ls --color`, `grep
//! --color=bold`, `vim`'s syntax highlighting and a plain `ESC[1m` all rendered as
//! ordinary text, silently.
//!
//! This is the same class of defect as the one `glyph_shape.rs` was written for: the
//! data was right, the code that should have used it was not there, and every test that
//! rendered text passed.
//!
//! ## Why these tests read **pixels**
//!
//! Asserting on the instance list would prove that an instance was emitted with a
//! flag set. It would not prove that the shader reads the flag — and the whole failure
//! here was a producer that emitted something the consumer ignored. So these render
//! and read the swapchain back, with the **application's** metrics, exactly as
//! `glyph_shape.rs` does and for the same reason.

use emuterra_termcore::{CellAttrs, Color, Grid, Snapshot, Underline};
use emuterra_termgpu::pipeline::Faces;

/// Puts `attrs` on the grid's **pen**, so everything printed next carries them.
///
/// `Grid::set_style` and not a direct cell write, because the pen is what the parser
/// uses: setting a cell by hand would make the test a statement about a cell the
/// renderer is handed rather than about what a program can produce.
fn attrs_on(grid: &mut Grid, attrs: CellAttrs) {
    grid.set_style(attrs, Color::Default, Color::Default, Color::Default);
}
use emuterra_termgpu::{RenderMetrics, Renderer};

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

/// The application's own metrics — not `for_test()`, which is a different cell size.
fn real_metrics() -> RenderMetrics {
    RenderMetrics::from_settings(&pinned_settings())
}

struct Target {
    _device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    texture: wgpu::Texture,
    cw: f32,
    ch: f32,
}

fn a_target(cols: u16, rows: u16, metrics: &RenderMetrics) -> Target {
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
        (metrics.cell_width * cols as f32).ceil() as u32,
        (metrics.cell_height * rows as f32).ceil() as u32,
    );
    Target {
        _device: device,
        queue,
        renderer,
        texture,
        cw: metrics.cell_width,
        ch: metrics.cell_height,
    }
}

/// Draw `text` in row 0 with `attrs`, and return the lit-pixel count per cell column.
///
/// **Columns, not a total**: a total cannot tell "the whole glyph is bolder" from
/// "one part of the line moved", and the difference between a bug and a fix is often
/// exactly that.
fn lit_per_cell(t: &mut Target, text: &str, attrs: CellAttrs) -> Vec<usize> {
    let cols = text.chars().count().max(1) as u16;
    let mut grid = Grid::new(cols, 3);
    grid.move_to(0, 0);
    attrs_on(&mut grid, attrs);
    for c in text.chars() {
        grid.print(c);
    }
    grid.move_to(2, 0);

    let view = t
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    t.renderer.render(&view, &Snapshot::of(&grid));

    let (wpx, hpx, buf) = t.pixels();
    let mut out = vec![0usize; cols as usize];
    for row in 0..((t.ch * 1.5) as u32).min(hpx) {
        for px in 0..wpx {
            if lit(&buf, wpx, px, row) {
                let col = (px as f32 / t.cw) as usize;
                if col < out.len() {
                    out[col] += 1;
                }
            }
        }
    }
    out
}

impl Target {
    /// The last frame's pixels, row-major RGBA with the padding removed.
    ///
    /// Copied from `glyph_shape.rs` rather than shared with it: two test files in one
    /// crate cannot share a helper without a `mod`, and a `mod` under `tests/` that
    /// both `include!` is more machinery than the duplication of twenty lines. The
    /// load-bearing detail is the **256-byte row stride**: `bytes_per_row` is in bytes
    /// and must be a multiple of 256, so reading a row at `y * w * 4` is wrong for
    /// every row after the first.
    fn pixels(&self) -> (u32, u32, Vec<u8>) {
        let (w, h) = {
            let size = self.texture.size();
            (size.width, size.height)
        };
        let padded = (w * 4).div_ceil(256) * 256;
        let buf = self._device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (padded * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self
            ._device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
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
        self.queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |r| {
            r.expect("mapping the readback buffer");
        });
        let _ = self._device.poll(wgpu::PollType::wait_indefinitely());
        let slice = buf.slice(..);
        let mapped = slice.get_mapped_range().expect("mapped");
        let mut out = vec![0u8; (w * h * 4) as usize];
        for y in 0..h as usize {
            let src = y * padded as usize;
            let dst = y * (w as usize) * 4;
            let n = (w as usize) * 4;
            out[dst..dst + n].copy_from_slice(&mapped[src..src + n]);
        }
        let out = out.clone();
        drop(mapped);
        buf.unmap();
        (w, h, out)
    }
}

/// Whether the pixel at (x, y) has ink.
fn lit(buf: &[u8], w: u32, x: u32, y: u32) -> bool {
    let i = (y * w * 4 + x * 4) as usize;
    buf[i] > 40 || buf[i + 1] > 40 || buf[i + 2] > 40
}

// --- the properties -------------------------------------------------------

/// Bold draws **more ink** than not-bold, in the same cell.
///
/// Measured per column, so "the glyph is bolder" cannot be confused with "the glyph
/// moved". Before this change both counts were identical, and that is what the test
/// would have reported.
#[test]
fn bold_draws_more_ink_than_plain() {
    let m = real_metrics();
    let mut t = a_target(1, 3, &m);

    let plain = CellAttrs::NONE;
    let mut bold = CellAttrs::NONE;
    bold.set_bold(true);

    let plain_ink: usize = lit_per_cell(&mut t, "M", plain).iter().sum();
    let bold_ink: usize = lit_per_cell(&mut t, "M", bold).iter().sum();

    assert!(
        bold_ink > plain_ink,
        "bold M has {bold_ink} lit pixels and plain M has {plain_ink}: the attribute \\
         is parsed and then ignored, which is the defect this file exists for"
    );
}

/// A bold glyph is **wider**, by about the setting and no more.
///
/// The upper bound matters: "drawn twice" with a wildly wrong offset would also pass a
/// `>` check and would look like a smear.
#[test]
fn bold_is_wider_by_the_setting_and_not_more() {
    let m = real_metrics();
    // The offset turned up so the test is not a statement about 0.6 px.
    let mut wide = m;
    wide.bold_offset = 2.0;
    // **Three cells.** An earlier version of this used one, and one cell is about 17 px
    // wide with a 2 px offset inside it: the second pass lands in the same cell and the
    // "lit columns" count is 1 either way. The mutation it was written for — "bold
    // draws the glyph twice" — passes while the offset is a whole cell.
    let mut t = a_target(3, 3, &wide);

    let mut bold = CellAttrs::NONE;
    bold.set_bold(true);

    // The **rightmost** lit column of the glyph, which is what an offset moves.
    // The **rightmost lit pixel**, which is what an offset moves.
    //
    // "Lit columns" was the first measure and it cannot work: a 2 px offset inside a
    // 17 px cell lands in the same column, so the count was 1 with and without bold.
    // A pixel coordinate is the thing the offset is in.
    let plain_x = rightmost_lit_x(&mut t, CellAttrs::NONE);
    let bold_x = rightmost_lit_x(&mut t, bold);
    assert!(
        bold_x > plain_x,
        "bold M reaches x={bold_x} and plain M reaches x={plain_x}: the second pass is \
         missing"
    );
    assert!(
        (bold_x - plain_x - wide.bold_offset as i32).abs() <= 1,
        "bold M reaches x={bold_x}, plain x={plain_x}, a difference of {} for a \
         setting of {} px: the offset is not what the setting says",
        bold_x - plain_x,
        wide.bold_offset
    );
    assert_eq!(
        rightmost_lit_x(&mut t, bold),
        bold_x,
        "and the same render twice gives the same answer, or the measurement is noise"
    );
}

/// The x of the rightmost lit pixel in the first **cell** height of the target.
///
/// ## The grid is `cols` wide because the **texture** is
///
/// The renderer's `Globals::view_w` is `cell_width * snapshot.cols`, so a target three
/// cells wide rendered from a **one**-column grid is magnified three times: the glyph
/// lands at x 1..12 in NDC and at x 3..36 on a 52 px texture. Every measurement in this
/// function was then a statement about the magnification — a 2 px bold offset showed
/// up as 6, because everything was tripled.
///
/// The grid and the texture have to agree, and that is worth writing down: it is the
/// same "the divisor is the window, not the grid" rule the shader comment explains,
/// seen from the other side.
fn rightmost_lit_x(t: &mut Target, attrs: CellAttrs) -> i32 {
    let cols = 3u16;
    let mut grid = Grid::new(cols, 3);
    grid.move_to(0, 0);
    attrs_on(&mut grid, attrs);
    grid.print('M');
    grid.move_to(2, 0);
    let view = t
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    t.renderer.render(&view, &Snapshot::of(&grid));
    let (w, _, buf) = t.pixels();
    let rows = t.ch as u32;
    let mut right = -1i32;
    for y in 0..rows {
        for x in 0..w {
            if lit(&buf, w, x, y) {
                right = right.max(x as i32);
            }
        }
    }
    right
}

/// The horizontal centre of the lit pixels in the **top** and **bottom** halves of
/// cell 0, and how many pixels there were in all.
///
/// A **free function** rather than a closure over `&mut t`: a closure that both reads
/// and writes the same target is a borrow the compiler refuses, and the reason I gave
/// for inlining it a second time ("a helper would have to be shared") was the wrong
/// reason — this is the shared helper, and both tests call it.
fn lean_of(t: &mut Target, attrs: CellAttrs) -> (f32, f32, usize) {
    let mut grid = Grid::new(1, 3);
    grid.move_to(0, 0);
    attrs_on(&mut grid, attrs);
    grid.print('I');
    // Park the cursor on row 2: it is drawn as a filled cell whatever the damage, and
    // it would otherwise sit under the measurement.
    grid.move_to(2, 0);

    let view = t
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    t.renderer.render(&view, &Snapshot::of(&grid));

    let (w, _, buf) = t.pixels();
    // Only the **first** cell: rows below it are an empty row and the cursor, and
    // including them puts the centre anywhere.
    let rows = t.ch as u32;
    let mut top = (0f32, 0u32);
    let mut bot = (0f32, 0u32);
    for y in 0..rows {
        for x in 0..w {
            if lit(&buf, w, x, y) {
                if y < rows / 2 {
                    top.0 += x as f32;
                    top.1 += 1;
                } else {
                    bot.0 += x as f32;
                    bot.1 += 1;
                }
            }
        }
    }
    let centre = |(sum, n): (f32, u32)| {
        if n == 0 {
            f32::NAN
        } else {
            sum / n as f32
        }
    };
    (centre(top), centre(bot), (top.1 + bot.1) as usize)
}

/// Italic **leans**: the lit pixels in the top of the cell are further right than
/// those in the bottom.
///
/// This is the one attribute a **count** cannot check: a shear moves the same pixels,
/// so the total is identical and only the distribution differs. The property is that
/// the top's centre is to the right of the bottom's.
#[test]
fn italic_leans_to_the_right_at_the_top() {
    let m = real_metrics();
    let mut t = a_target(1, 3, &m);

    let mut italic = CellAttrs::NONE;
    italic.set_italic(true);

    let (pt, pb, pn) = lean_of(&mut t, CellAttrs::NONE);
    let (it, ib, in_) = lean_of(&mut t, italic);
    assert!(pn > 4, "the plain glyph drew almost nothing: {pn} pixels");
    assert!(
        in_ > 4,
        "the italic glyph drew almost nothing: {in_} pixels"
    );
    assert!(
        it > ib + 0.2,
        "italic I: top centre {it}, bottom centre {ib}. The top must be to the RIGHT \
         of the bottom — the attribute is set and the shader is ignoring it."
    );
    // And the plain one must **not** lean, or the test above could be measuring a
    // glyph that is naturally slanted rather than a shear.
    assert!(
        pt <= pb + 0.2,
        "the plain I leans (top {pt}, bottom {pb}), so a leaning glyph proves nothing"
    );
}

/// The italic **setting** is what does the leaning: at 0 it does not lean at all.
///
/// Without this, "the glyph leans" could be a shear with a hard-coded constant and
/// `terminal.italic_slant` would be a lie in `settings.toml`.
#[test]
fn italic_slant_of_zero_means_no_lean() {
    let mut m = real_metrics();
    m.italic_slant = 0.0;
    let mut t = a_target(1, 3, &m);
    let mut italic = CellAttrs::NONE;
    italic.set_italic(true);

    let (it, ib, n) = lean_of(&mut t, italic);
    assert!(n > 4, "the glyph drew almost nothing: {n} pixels");
    assert!(
        it <= ib + 0.2,
        "with terminal.italic_slant = 0 the glyph still leans (top {it}, bottom {ib}): \
         the setting is not what does the shearing"
    );
}

/// How many lit pixels each **row** of cell 0 has, for a single `I` drawn with `attrs`.
///
/// A free function for the same reason as `lean_of`: a closure over `&mut t` that also
/// reads `t.cw` is two borrows the compiler is right to refuse.
fn rows_lit_of(t: &mut Target, attrs: CellAttrs) -> Vec<usize> {
    let mut grid = Grid::new(1, 3);
    grid.move_to(0, 0);
    attrs_on(&mut grid, attrs);
    grid.print('I');
    grid.move_to(2, 0);
    let view = t
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    t.renderer.render(&view, &Snapshot::of(&grid));
    let (w, _, buf) = t.pixels();
    // **Two** cells, not one: a rule drawn a whole cell too low lands in the second
    // one, and a test that only measured the first would report "nothing was drawn"
    // instead of "it was drawn in the wrong place".
    let rows = (t.ch * 2.0) as u32;
    (0..rows)
        .map(|y| (0..w).filter(|x| lit(&buf, w, *x, y)).count())
        .collect()
}

/// The **background** colour of cell 0, drawn as a space.
///
/// The bottom-right pixel, because a space has no ink: whatever is there is whatever
/// the cell's background was painted with.
fn corner_of(t: &mut Target, attrs: CellAttrs) -> (u8, u8) {
    let mut grid = Grid::new(1, 3);
    grid.move_to(0, 0);
    attrs_on(&mut grid, attrs);
    grid.print(' ');
    grid.move_to(2, 0);
    let view = t
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    t.renderer.render(&view, &Snapshot::of(&grid));
    let (w, _, buf) = t.pixels();
    let x = w - 1;
    let y = t.ch as u32 - 1;
    let i = (y * w * 4 + x * 4) as usize;
    (buf[i], buf[i + 1])
}

/// How much a row may differ between two renders before it counts as a real change.
///
/// **One pixel**, and the value it had first was `1 + cell_width / 2` — about 9 px on a
/// 17 px cell. That was wide enough to swallow the overline itself: the rule adds
/// exactly the cell's lit width (9 px) to one row, and `9 > 9` is false, so the test
/// reported "the overline drew no row" for an overline that was drawn.
fn w_tolerance(_t: &Target) -> usize {
    1
}

/// An underline is a **row of ink under the glyph**, in the glyph's colour.
///
/// The rows compared are those of the **first two cells**: a rule drawn a whole cell
/// too low lands in the second one, and a test that measured only the first would say
/// "nothing was drawn" instead of "it was drawn in the wrong place" — which is what it
/// said when the rule really was one cell low.
#[test]
fn an_underline_is_drawn_under_the_glyph() {
    let m = real_metrics();
    let mut t = a_target(1, 3, &m);

    let mut under = CellAttrs::NONE;
    under.set_underline(Underline::Single);
    let plain = CellAttrs::NONE;

    let p = rows_lit_of(&mut t, plain);
    let u = rows_lit_of(&mut t, under);
    let extra: Vec<usize> = (0..p.len())
        .filter(|i| u[*i] > p[*i] + w_tolerance(&t))
        .collect();
    assert!(
        !extra.is_empty(),
        "the underline added no lit row anywhere in the cell.\nplain: {p:?}\nunder: {u:?}"
    );
    // And it is **low**: below the middle of the cell. A rule drawn through the middle
    // would be a strike-through and this test would pass for the wrong feature.
    let lowest = extra.iter().max().copied().unwrap_or(0);
    assert!(
        lowest > (t.ch as usize) / 2,
        "the rule is at row {lowest} of {} — an underline is below the middle, and \
         this is what distinguishes it from a strike-through",
        p.len()
    );
}

/// A strike-through is a row of ink **through** the middle, and an overline above.
#[test]
fn strike_and_overline_are_drawn_where_they_belong() {
    let m = real_metrics();
    let mut t = a_target(1, 3, &m);

    let plain = rows_lit_of(&mut t, CellAttrs::NONE);
    let mut strike = CellAttrs::NONE;
    strike.set_strike(true);
    let s = rows_lit_of(&mut t, strike);
    let strike_rows: Vec<usize> = (0..plain.len())
        .filter(|i| s[*i] > plain[*i] + w_tolerance(&t))
        .collect();
    assert!(
        !strike_rows.is_empty(),
        "the strike-through drew no row.\nplain: {plain:?}\nstrike: {s:?}"
    );

    let mut over = CellAttrs::NONE;
    over.set_overline(true);
    let o = rows_lit_of(&mut t, over);
    let over_rows: Vec<usize> = (0..plain.len())
        .filter(|i| o[*i] > plain[*i] + w_tolerance(&t))
        .collect();
    assert!(
        !over_rows.is_empty(),
        "the overline drew no row.\nplain: {plain:?}\nover: {o:?}"
    );
    assert!(
        *over_rows.iter().min().unwrap() < *strike_rows.iter().min().unwrap(),
        "the overline is at row {} and the strike at {} — the overline is ABOVE the \
         strike-through",
        over_rows.iter().min().unwrap(),
        strike_rows.iter().min().unwrap()
    );
}

/// Inverse swaps the two colours, so the cell's **background** becomes the glyph's.
#[test]
fn inverse_swaps_the_foreground_and_the_background() {
    let m = real_metrics();
    let mut t = a_target(1, 3, &m);
    let mut inv = CellAttrs::NONE;
    inv.set_inverse(true);

    // A **space**, drawn: it has no ink, so the bottom-right pixel of the cell is
    // whatever the background was painted with, and that is the colour under test.
    let (pr, pg) = corner_of(&mut t, CellAttrs::NONE);
    let (ir, ig) = corner_of(&mut t, inv);
    assert!(
        ir > pr + 20 || ig > pg + 20,
        "an inverse cell's background is ({ir},{ig}) and a plain one's is ({pr},{pg}): \
         inverse is not swapping the colours"
    );
}

/// Invisible draws **nothing at all**, and the glyph is still in the grid.
#[test]
fn invisible_draws_no_ink_but_keeps_the_text() {
    let m = real_metrics();
    let mut t = a_target(1, 3, &m);
    let mut invis = CellAttrs::NONE;
    invis.set_invisible(true);

    let ink = lit_per_cell(&mut t, "M", invis).iter().sum::<usize>();
    assert_eq!(ink, 0, "an invisible cell drew {ink} lit pixels");

    // And the character is still **there**: `cat` on a hidden file has to leave the
    // text in the scrollback, and a renderer that dropped the cell would break that.
    let mut grid = Grid::new(1, 3);
    grid.move_to(0, 0);
    attrs_on(&mut grid, invis);
    grid.print('M');
    grid.move_to(2, 0);
    assert_eq!(
        Snapshot::of(&grid).lines[0].text(),
        "M",
        "the character is gone from the grid, so nothing can scroll back to it"
    );
}

/// Blink is **not** drawn as blinking, and this says so.
///
/// A blinking attribute needs the frame's time in the vertex data or the fragment
/// stage, and the instance carries neither. Rather than draw a static glyph that claims
/// to be blinking, the attribute is ignored — and ignored **silently** would be the
/// defect this file is about, so the fact is asserted here and recorded.
#[test]
fn blink_is_not_drawn_and_the_reason_is_written_down() {
    let m = real_metrics();
    let mut t = a_target(1, 3, &m);
    let mut blink = CellAttrs::NONE;
    blink.set_blink(true);
    // It renders as plain text: no flicker, no special handling.
    let blink_ink = lit_per_cell(&mut t, "M", blink).iter().sum::<usize>();
    let plain_ink = lit_per_cell(&mut t, "M", CellAttrs::NONE)
        .iter()
        .sum::<usize>();
    assert_eq!(
        blink_ink, plain_ink,
        "blink is drawn as plain text; the difference between it and the SGR that is \\
         ignored is that this one is documented"
    );
    assert!(
        m.decor_thickness > 0.0,
        "and the decoration thickness is still a real number, so the rules drawn for \
         the other attributes are not zero-sized by accident"
    );
}
