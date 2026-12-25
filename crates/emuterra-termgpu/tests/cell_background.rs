//! A cell's **own background** is drawn over the terminal's well.
//!
//! ## The defect this file exists for
//!
//! The window's base layer carries the terminal's **well** — a rectangle the
//! size of the terminal band — and it was drawn **after** the grid's cell
//! backgrounds, on both the GPU and the CPU path. Every background a program
//! asked for was painted over: htop's header row (black on green), its
//! `[Main] [I/O]` tabs and the coloured text of its meters came out as black
//! text on the well, which is to say **not at all**. The grid held the right
//! cells (the shell example's `--dump-grid` printed `PID USER …`); the picture
//! did not.
//!
//! ## Why the CPU path
//!
//! A claim about pixels needs pixels, and the CPU renderer needs no GPU. The
//! GPU path's order is the same fix in `pipeline.rs::build_chrome` (the base
//! layer's rects are put **before** the grid's in the background batch), and
//! `tests/software.rs` holds the two paths together.
//!
//! ## The mutation
//!
//! Draw the base layer's rects after the grid's backgrounds again, and
//! `a_cell_background_is_drawn_over_the_well` goes red: the cell is the well's
//! colour.

use emuterra_session::Settings;
use emuterra_termgpu::atlas::load_font;
use emuterra_termgpu::metrics::{cell_origin, RenderMetrics};
use emuterra_termgpu::pipeline::{Chrome, Faces, Rect};
use emuterra_termgpu::software::{Framebuffer, SoftwareFrame, SoftwareRenderer};

fn face() -> fontdue::Font {
    load_font(include_bytes!(
        "../../../assets/fonts/CascadiaMono-Regular.ttf"
    ))
    .expect("the bundled Cascadia Mono loads")
}

fn metrics() -> RenderMetrics {
    RenderMetrics::from_settings_and_font(&Settings::default(), &face())
}

const W: u32 = 320;
const H: u32 = 96;

/// The well: a colour nothing else in the frame uses.
const WELL: [f32; 4] = [0.20, 0.05, 0.30, 1.0];

/// Renders `bytes` into a 20x2 grid over a chrome whose base layer is a well
/// covering the whole window, and answers the pixel at the centre of cell
/// `(col, row)`.
fn cell_pixel(bytes: &[u8], col: u16, row: u16) -> ([u8; 4], RenderMetrics) {
    let m = metrics();
    let mut c = Chrome::plain(m.background, m.cell_width, m.cell_height, 20, 2);
    c.size = (W as f32, H as f32);
    c.origin = (0.0, 0.0);
    c.font_px = m.cell_height;
    c.rects
        .push(Rect::solid(0.0, 0.0, W as f32, H as f32, WELL));
    let mut t = emuterra_termcore::Terminal::new(20, 2);
    t.advance(bytes);
    let snap = t.snapshot();
    let renderer = SoftwareRenderer::new(m, Faces::single(face()));
    let frame = SoftwareFrame {
        size: (W, H),
        origin: c.origin,
        background: m.background,
        cursor_rects: &[],
    };
    let fb = renderer.render_window(&snap, &frame, &c);
    let (x, y) = cell_origin(col, row, &m, c.origin);
    // A corner of the cell, not its centre: the centre may hold a glyph's ink.
    let px = fb
        .pixel((x + 1.0) as u32, (y + 1.0) as u32)
        .expect("inside the framebuffer");
    (px, m)
}

/// A cell with a background colour of its own shows that colour, not the well.
#[test]
fn a_cell_background_is_drawn_over_the_well() {
    // SGR 42: a green background, behind a space.
    let (px, _) = cell_pixel(b"\x1b[42m \x1b[0m", 0, 0);
    let well = Framebuffer::bytes_of(WELL);
    assert_ne!(
        px, well,
        "a cell with its own background was painted over by the terminal's well"
    );
    // And it is green: the green channel dominates.
    assert!(
        px[1] > px[0] && px[1] > px[2],
        "the cell's background is not the green the program asked for: {px:?}"
    );
}

/// The control: a cell with the **default** background shows the well.
#[test]
fn a_default_cell_shows_the_well() {
    let (px, _) = cell_pixel(b"\x1b[42m \x1b[0m", 5, 1);
    assert_eq!(
        px,
        Framebuffer::bytes_of(WELL),
        "a cell with no background of its own must show the well under it"
    );
}
