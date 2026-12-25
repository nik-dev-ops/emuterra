//! The **partial frame** on the CPU: a frame that carries a clip writes the
//! pixels inside it and nothing else.
//!
//! ## Why this file exists
//!
//! The caret's blink changes **one cell** and nothing else, and a frame that
//! redraws the whole surface for it costs the whole surface — measured on
//! this tree, the chrome's rectangles alone were **10.26 ms** of an **11.3
//! ms** frame. So a frame may carry a **clip**: the regions it may write, and
//! every pixel outside them must keep what it had.
//!
//! A clip is a promise about **where the writes land**, and a promise like
//! that cannot be checked by reading the code: the framebuffer is a flat
//! array of bytes, and a renderer that ignored its clip would still draw a
//! picture that looks right — on the screen it was drawn for. So the claims
//! here are made **in pixels**: the full frame is drawn, the partial frame is
//! drawn into a copy of it, and the two are compared byte for byte.
//!
//! ## What is proved
//!
//! 1. a partial frame writes **only** its clip;
//! 2. the clip is honoured by the **chrome's** rectangles;
//! 3. an **empty** clip is "no clip";
//! 4. a cell's clip rectangle is **the cell's own rectangle**.
//!
//! ## Why the CPU path
//!
//! The GPU path carries the same clip as a **scissor** on the pass, and a
//! scissor cannot be read back from a picture: a frame drawn with the wrong
//! scissor looks exactly like a frame drawn with the right one. The CPU
//! path's framebuffer is a `Vec<u8>`, so every claim here is a comparison
//! of bytes — and it needs no adapter, so it holds on every machine.

use emuterra_session::Settings;
use emuterra_termcore::Snapshot;
use emuterra_termgpu::atlas::load_font;
use emuterra_termgpu::metrics::{cell_origin, RenderMetrics};
use emuterra_termgpu::pipeline::{Chrome, ClipRect, Faces, Rect};
use emuterra_termgpu::software::{Framebuffer, SoftwareFrame, SoftwareRenderer};

/// The face both paths draw with — the same face `tests/software.rs` uses.
fn face() -> fontdue::Font {
    load_font(include_bytes!(
        "../../../assets/fonts/CascadiaMono-Regular.ttf"
    ))
    .expect("the bundled Cascadia Mono loads")
}

/// The metrics both paths draw with — **the same object**, so the two cannot
/// disagree about the cell size.
fn metrics() -> RenderMetrics {
    RenderMetrics::from_settings_and_font(&Settings::default(), &face())
}

/// The window's size, in physical pixels.
const W: u32 = 320;
const H: u32 = 128;

/// The menu bar's height.
///
/// The grid starts **below** it, so the chrome's band and the grid's cells
/// never share a row: a clip pointed at a cell cannot reach the chrome's
/// rectangles by accident, and the second test can say "this clip does not
/// touch that rectangle" without computing it twice.
const BAND: f32 = 24.0;

/// The menu bar's plate — a **solid** band, so nothing in the first test can
/// be confused with the rounded plate the second one adds.
const BAND_COLOUR: [f32; 4] = [0.15, 0.16, 0.18, 1.0];

/// The cell the partial frames clip to: row 1, column 10.
///
/// Below the menu bar and to the right of the text, so nothing else in the
/// frame shares its pixels.
const CLIP_COL: u16 = 10;
const CLIP_ROW: u16 = 1;

/// The rounded plate the second test clips away from.
///
/// Below the grid (`BAND` + two rows of cells) and to its right, so the
/// clip — which is a cell in the grid — cannot touch it.
const PLATE: (f32, f32, f32, f32) = (200.0, 70.0, 60.0, 18.0);
/// The plate's fill.
const PLATE_FILL: [f32; 4] = [0.20, 0.22, 0.26, 1.0];
/// The plate's border.
const PLATE_BORDER: [f32; 4] = [0.60, 0.65, 0.70, 1.0];

/// The caret, as a bar inside its cell — the same rectangles both paths draw.
const CURSOR: [(f32, f32, f32, f32); 1] = [(0.0, 0.0, 2.0, 10.0)];

/// A colour nothing in the frame uses, for the **poisoned** framebuffer.
///
/// It has to be a colour that is not in the picture, or the poison would
/// prove nothing: a poisoned pixel that already held the frame's colour
/// would look exactly like a pixel the partial frame wrote correctly.
const POISON: [u8; 4] = [17, 34, 51, 255];

/// The window around the grid: a band at the top and the grid below it.
///
/// The **same** [`Chrome`] the GPU path is handed — one description of the
/// window, drawn by both paths — for the reason `tests/software.rs` gives: a
/// test that built a second description of the chrome would compare two
/// descriptions instead of two paths.
fn chrome(m: &RenderMetrics) -> Chrome {
    let mut c = Chrome::plain(m.background, m.cell_width, m.cell_height, 20, 2);
    c.size = (W as f32, H as f32);
    c.origin = (0.0, BAND);
    c.font_px = m.cell_height;
    // The menu bar's plate.
    c.rects
        .push(Rect::solid(0.0, 0.0, W as f32, BAND, BAND_COLOUR));
    c
}

/// The grid: a line of text, and one cell with a background of its own.
///
/// ## Why the coloured cell matters
///
/// The cell the partial frame clips to is drawn **opaquely**: a cell with a
/// background of its own is *filled*, and a fill **replaces** the pixels
/// under it. That is what makes "the pixels inside the clip are the same as
/// the full frame's" a statement about the **clip** and not about blending.
///
/// A glyph is *blended* over what is already there, and blending is not
/// idempotent: a partial frame that redraws a glyph over the glyph that is
/// already there darkens it, by `a × (1 − a) × (src − dst)` on the pixel. That
/// is a property of **blending**, not of the clip — the same on the GPU path,
/// which loads the surface instead of clearing it — and the first test would
/// be measuring it instead of the clip if the clipped cell held a glyph.
fn snapshot() -> Snapshot {
    let mut t = emuterra_termcore::Terminal::new(20, 2);
    t.advance(b"Hello, world");
    // The cell the clip covers: row 1, column 10, with a background of its own.
    t.advance(b"\x1b[2;11H\x1b[42m \x1b[0m");
    // The caret back at the top-left, away from the clipped cell.
    t.advance(b"\x1b[1;1H");
    t.snapshot()
}

/// The frame the CPU path draws: the window's size and the grid's place in it.
fn frame(chrome: &Chrome, m: &RenderMetrics) -> SoftwareFrame<'static> {
    SoftwareFrame {
        size: (W, H),
        origin: chrome.origin,
        background: m.background,
        cursor_rects: &CURSOR,
    }
}

/// Whether the pixel is **inside** the clip.
///
/// The same rule the framebuffer's own `is_clipped_out` uses: the left and
/// the top edges belong to the clip, the right and the bottom do not.
fn inside(clip: &ClipRect, x: i64, y: i64) -> bool {
    x >= clip.x0 && x < clip.x1 && y >= clip.y0 && y < clip.y1
}

/// The framebuffer's bytes, **poisoned**: every pixel replaced with [`POISON`].
///
/// The poison is what turns "the pixels outside the clip are unchanged" into
/// "the partial frame wrote **nothing** outside its clip". With the full
/// frame's own bytes there, a renderer that wrote outside its clip could
/// still have written the same bytes back and the comparison would pass.
fn poison(fb: &mut Framebuffer) {
    for px in fb.rgba.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&POISON);
    }
}

#[test]
fn dim_bold_setting_controls_whether_bold_cells_are_dimmed() {
    let mut settings = Settings::default();
    settings
        .set("terminal.dim_bold", "false")
        .expect("valid setting");
    assert!(!RenderMetrics::from_settings(&settings).dim_bold);
    settings
        .set("terminal.dim_bold", "true")
        .expect("valid setting");
    assert!(RenderMetrics::from_settings(&settings).dim_bold);
}

#[test]
fn a_dim_cell_renders_with_a_dimmer_foreground() {
    let mut terminal = emuterra_termcore::Terminal::new(2, 1);
    terminal.advance(b"MM");
    let mut snapshot = terminal.snapshot();
    snapshot.lines[0].cells[1].attrs.set_dim(true);

    let metrics = metrics();
    let renderer = SoftwareRenderer::new(metrics, Faces::single(face()));
    let framebuffer = renderer.render(
        &snapshot,
        &SoftwareFrame {
            size: (64, 32),
            origin: (0.0, 0.0),
            background: metrics.background,
            cursor_rects: &[],
        },
    );
    let peak = |start: u32| {
        (0..32)
            .flat_map(|y| (start..start + metrics.cell_width as u32).map(move |x| (x, y)))
            .map(|(x, y)| {
                framebuffer
                    .pixel(x, y)
                    .expect("pixel is inside the framebuffer")[0]
            })
            .max()
            .expect("glyph cell has pixels")
    };
    assert!(peak(0) > peak(metrics.cell_width as u32));
}

/// A partial frame writes **only** its clip.
///
/// ## The claim
///
/// A frame that carries a clip changes the pixels **inside** it and leaves
/// every other pixel exactly as it was. This matters because the clip is what
/// makes a partial frame cheap: the caret's blink redraws one cell, and a
/// renderer that wrote the whole surface anyway would cost the whole surface
/// for it.
///
/// ## How it is shown
///
/// Three ways, and each of them can go red on its own:
///
/// * the partial frame, drawn into a **copy** of the full frame, leaves every
///   pixel **outside** the clip byte-identical to the full frame's;
/// * the same partial frame leaves every pixel **inside** the clip identical
///   to the full frame's — the clip changes nothing about *what* is drawn,
///   only about *where*;
/// * the same partial frame, drawn into a **poisoned** copy, writes **inside**
///   its clip (the poison is gone there and the full frame's picture is back)
///   and writes **nothing** outside it (the poison is still there).
///
/// The third is the one with teeth: the first two compare against a frame
/// that already holds the right bytes, so a renderer that wrote outside its
/// clip and wrote the same bytes back would pass them.
#[test]
fn a_partial_frame_writes_only_its_clip() {
    let m = metrics();
    let chrome = chrome(&m);
    let snap = snapshot();
    let renderer = SoftwareRenderer::new(m, Faces::single(face()));
    let frame = frame(&chrome, &m);

    // The full frame, drawn the ordinary way.
    let full = renderer.render_window(&snap, &frame, &chrome);

    // The clip: the **one cell** the partial frame may write.
    let clip = ClipRect::of_cell(CLIP_COL, CLIP_ROW, &m, chrome.origin);

    // The partial frame, drawn into a **copy** of the full frame.
    let mut partial = full.clone();
    renderer.draw_window(&mut partial, &snap, &frame, &chrome, &[clip]);

    // Outside the clip: byte for byte what the full frame left there.
    let mut outside = 0usize;
    for y in 0..H as i64 {
        for x in 0..W as i64 {
            if inside(&clip, x, y) {
                continue;
            }
            outside += 1;
            assert_eq!(
                partial.pixel(x as u32, y as u32),
                full.pixel(x as u32, y as u32),
                "the partial frame changed the pixel at ({x}, {y}), which is outside its \
                 clip {clip:?}: a partial frame must write only the pixels it carries"
            );
        }
    }
    assert!(
        outside > 1000,
        "only {outside} pixels were outside the clip, so the comparison is about nothing"
    );

    // Inside the clip: the same picture the full frame drew.
    let mut within = 0usize;
    for y in 0..H as i64 {
        for x in 0..W as i64 {
            if !inside(&clip, x, y) {
                continue;
            }
            within += 1;
            assert_eq!(
                partial.pixel(x as u32, y as u32),
                full.pixel(x as u32, y as u32),
                "the pixel at ({x}, {y}) is inside the clip {clip:?}, and the partial \
                 frame drew something different there than the full frame did: the clip \
                 must change where the frame writes, not what it writes"
            );
        }
    }
    assert!(within > 10, "only {within} pixels were inside the clip");

    // The **poisoned** copy: the proof that the partial frame wrote inside its
    // clip and nowhere else.
    let mut poisoned = full.clone();
    poison(&mut poisoned);
    renderer.draw_window(&mut poisoned, &snap, &frame, &chrome, &[clip]);

    for y in 0..H as i64 {
        for x in 0..W as i64 {
            let got = poisoned.pixel(x as u32, y as u32);
            if inside(&clip, x, y) {
                assert_eq!(
                    got,
                    full.pixel(x as u32, y as u32),
                    "the pixel at ({x}, {y}) is inside the clip {clip:?}, and the partial \
                     frame did not draw the full frame's picture there: it left the poison \
                     (or something else) in a cell it was asked to redraw"
                );
            } else {
                assert_eq!(
                    got,
                    Some(POISON),
                    "the partial frame wrote the pixel at ({x}, {y}), which is outside its \
                     clip {clip:?}: a partial frame must write only the pixels it carries"
                );
            }
        }
    }

    // And the poison was a poison: it was not the frame's own colour, or the
    // check above would have passed for a frame that wrote nothing at all.
    let mut poisoned_pixels = 0usize;
    for y in 0..H as i64 {
        for x in 0..W as i64 {
            if !inside(&clip, x, y) && full.pixel(x as u32, y as u32) != Some(POISON) {
                poisoned_pixels += 1;
            }
        }
    }
    assert!(
        poisoned_pixels > 1000,
        "only {poisoned_pixels} pixels outside the clip differ from the poison, so the \
         poison is not a poison"
    );
}

/// The clip is honoured by the **chrome's** rectangles.
///
/// ## The claim
///
/// A partial frame redraws the chrome **inside** its clip and leaves the
/// chrome outside it alone. It matters because the chrome is where the time
/// goes: the chrome's rectangles were **10.26 ms** of an **11.3 ms** frame,
/// and a caret's blink that redraws the whole menu bar and the whole toolbar
/// to change one cell in the terminal is the frame the clip was made for.
///
/// ## Why the rectangle is **rounded**
///
/// Because a **solid** rectangle is drawn with an opaque colour, and an
/// opaque draw **replaces** the pixels under it: redrawing it would leave
/// them exactly as they were, so the comparison below would pass even if the
/// clip were ignored. A rounded rectangle has an **anti-aliased edge**, and
/// an anti-aliased edge is drawn with a fractional alpha — so redrawing it
/// over its own pixels changes them, and the comparison has teeth. The
/// control at the end of the test shows exactly that.
///
/// ## The control
///
/// The same redraw with **no clip** does move the rectangle's pixels, and the
/// test says so. Without it, "the rectangle's pixels are unchanged" could be
/// a statement about a rectangle that was never drawn.
#[test]
fn the_clip_is_honoured_by_the_chromes_rectangles() {
    let m = metrics();
    let mut chrome = chrome(&m);
    // The rounded, bordered plate — a toolbar button.
    chrome.rects.push(
        Rect::solid(PLATE.0, PLATE.1, PLATE.2, PLATE.3, PLATE_FILL)
            .rounded(4.0)
            .bordered(1.0, PLATE_BORDER),
    );
    let snap = snapshot();
    let renderer = SoftwareRenderer::new(m, Faces::single(face()));
    let frame = frame(&chrome, &m);

    let full = renderer.render_window(&snap, &frame, &chrome);

    // The plate is in the picture, so the comparison below is about something.
    let (px, py, pw, ph) = PLATE;
    let centre = ((px + pw / 2.0) as u32, (py + ph / 2.0) as u32);
    assert_eq!(
        full.pixel(centre.0, centre.1),
        Some(Framebuffer::bytes_of(PLATE_FILL)),
        "the rounded plate is not in the frame, so the rest of this test would be about \
         nothing"
    );

    // The clip: a cell in the grid, far from the plate.
    let clip = ClipRect::of_cell(CLIP_COL, CLIP_ROW, &m, chrome.origin);
    assert!(
        clip.x1 <= px as i64 && clip.y1 <= py as i64,
        "the clip {clip:?} touches the plate at {px},{py}: this test is about a clip that \
         does not reach the rectangle"
    );

    let mut partial = full.clone();
    renderer.draw_window(&mut partial, &snap, &frame, &chrome, &[clip]);

    // Every pixel of the plate is exactly what the full frame left there.
    let mut checked = 0usize;
    for y in (py as i64)..(py + ph) as i64 {
        for x in (px as i64)..(px + pw) as i64 {
            checked += 1;
            assert_eq!(
                partial.pixel(x as u32, y as u32),
                full.pixel(x as u32, y as u32),
                "the partial frame changed the pixel at ({x}, {y}), which is inside the \
                 rounded plate and outside the clip {clip:?}: the clip must be honoured by \
                 the chrome's rectangles too"
            );
        }
    }
    assert!(
        checked > 100,
        "only {checked} pixels of the plate were checked"
    );

    // The control: the same redraw with **no** clip moves the plate's
    // anti-aliased edge, so the assertion above is not vacuous.
    let mut unclipped = full.clone();
    renderer.draw_window(&mut unclipped, &snap, &frame, &chrome, &[]);
    let mut moved = 0usize;
    let mut worst = 0u8;
    for y in (py as i64)..(py + ph) as i64 {
        for x in (px as i64)..(px + pw) as i64 {
            let a = full
                .pixel(x as u32, y as u32)
                .expect("the pixel is in the frame");
            let b = unclipped
                .pixel(x as u32, y as u32)
                .expect("the pixel is in the frame");
            if a != b {
                moved += 1;
                for channel in 0..4 {
                    worst = worst.max(a[channel].abs_diff(b[channel]));
                }
            }
        }
    }
    eprintln!(
        "the unclipped redraw moved {moved} of the plate's {checked} pixels, the worst \
         channel by {worst}"
    );
    assert!(
        moved > 0,
        "the unclipped redraw left the rounded plate's {checked} pixels untouched, so \
         redrawing it does not change it and the assertion above cannot go red: the \
         plate's edge is not anti-aliased, or it is not drawn at all"
    );
}

/// An **empty** clip is "no clip".
///
/// ## The claim
///
/// A framebuffer with no clip is written **everywhere**. It matters because
/// the empty clip is the **ordinary** frame — the frame every caller drew
/// before the clip existed — and an empty list that meant "nothing may be
/// written" would make every ordinary frame draw nothing at all: a window
/// with no grid, no chrome and no caret.
///
/// The last part of the test is the **control**: a framebuffer that *does*
/// carry a clip answers differently, so the empty case is not a function that
/// says "no" to everything.
#[test]
fn an_empty_clip_is_no_clip() {
    let fb = Framebuffer::filled(8, 6, [0.1, 0.2, 0.3, 1.0]);
    assert!(
        fb.clip.is_empty(),
        "a fresh framebuffer carries a clip, so an ordinary frame would be a partial one"
    );

    // Every pixel: not clipped out.
    for y in 0..6i64 {
        for x in 0..8i64 {
            assert!(
                !fb.is_clipped_out(x, y),
                "the pixel at ({x}, {y}) is clipped out of a framebuffer with no clip: an \
                 empty clip means no clip"
            );
        }
    }

    // Every rectangle: not clipped away.
    for (x0, y0, x1, y1) in [
        (0i64, 0i64, 8i64, 6i64), // the whole framebuffer
        (3, 3, 4, 4),             // one pixel in the middle
        (0, 0, 1, 1),             // one pixel in the corner
        (-5, -5, -1, -1),         // entirely outside, to the left
        (100, 100, 200, 200),     // entirely outside, to the right
        (8, 0, 12, 6),            // straddling the right edge
    ] {
        assert!(
            !fb.is_clipped_away(x0, y0, x1, y1),
            "the rectangle ({x0}, {y0})..({x1}, {y1}) is clipped away from a framebuffer \
             with no clip: an empty clip means no clip"
        );
    }

    // The control: a framebuffer that **does** carry a clip answers
    // differently, so the assertions above are about the empty clip and not
    // about a function that says "no" to everything.
    let mut clipped = fb.clone();
    clipped.clip = vec![ClipRect::of_band(2.0, 2.0, 2.0, 2.0)];
    assert!(
        clipped.is_clipped_out(0, 0),
        "the pixel at (0, 0) is inside a clip of (2, 2)..(4, 4), so it must not be \
         clipped out"
    );
    assert!(
        !clipped.is_clipped_out(2, 2),
        "the pixel at (2, 2) is the clip's own first pixel, so it must not be clipped out"
    );
    assert!(
        clipped.is_clipped_away(0, 0, 2, 2),
        "the rectangle (0, 0)..(2, 2) does not overlap the clip (2, 2)..(4, 4), so it must \
         be clipped away"
    );
    assert!(
        !clipped.is_clipped_away(2, 2, 4, 4),
        "the rectangle (2, 2)..(4, 4) is the clip itself, so it must not be clipped away"
    );
}

/// A cell's clip rectangle is **the cell's own rectangle**.
///
/// ## The claim
///
/// `ClipRect::of_cell(col, row, …)` is the rectangle the renderer draws that
/// cell in: it starts at the cell's origin and it is one cell wide and one
/// cell tall. It matters because the clip and the drawing have to agree
/// about where the cell is — a clip that were one pixel to the left would
/// leave the cell's first column of pixels stale, and a clip that were
/// narrower than the cell would cut the glyph in half.
///
/// The test asks the **renderer's own** [`cell_origin`] where the cell is,
/// rather than repeating the rule: a second implementation of the rule
/// would agree with itself and prove nothing.
///
/// ## The fractional cell
///
/// The last part of the test uses a cell width of **8.4 px**, which the
/// metrics do not have. The rule is the same for both, and it is the rule
/// that matters: the clip is the cell's rectangle **rounded out to whole
/// pixels**, so it never loses a pixel of the cell — the renderer draws the
/// cell with `round`, and the clip covers `floor`..`ceil`.
#[test]
fn the_clip_rect_of_a_cell_is_the_cells_own_rectangle() {
    let m = metrics();
    // A grid that does not start on a whole pixel, so the snapping is tested
    // and not assumed.
    let at = (37.4, 11.6);
    let (col, row) = (3u16, 2u16);

    let (x, y) = cell_origin(col, row, &m, at);
    let clip = ClipRect::of_cell(col, row, &m, at);

    assert_eq!(
        clip.x0,
        x.floor() as i64,
        "the clip {clip:?} does not start at the cell's own origin x={x}"
    );
    assert_eq!(
        clip.y0,
        y.floor() as i64,
        "the clip {clip:?} does not start at the cell's own origin y={y}"
    );
    assert_eq!(
        clip.x1,
        (x + m.cell_width).ceil() as i64,
        "the clip {clip:?} does not end at the cell's own right edge"
    );
    assert_eq!(
        clip.y1,
        (y + m.cell_height).ceil() as i64,
        "the clip {clip:?} does not end at the cell's own bottom edge"
    );

    // One cell wide and one cell tall — the cell's pixels, rounded out.
    assert_eq!(
        clip.x1 - clip.x0,
        m.cell_width.ceil() as i64,
        "the clip {clip:?} is {} px wide and the cell is {} px: a clip must be the cell's \
         own rectangle",
        clip.x1 - clip.x0,
        m.cell_width
    );
    assert_eq!(
        clip.y1 - clip.y0,
        m.cell_height.ceil() as i64,
        "the clip {clip:?} is {} px tall and the cell is {} px: a clip must be the cell's \
         own rectangle",
        clip.y1 - clip.y0,
        m.cell_height
    );

    // The origin is **inside** the clip, and the clip **covers** what the
    // renderer draws for that cell: the renderer fills the cell from
    // `round(x)` to `round(x + cell_width)`, and the clip must not lose a
    // pixel of it.
    let drawn_x0 = x.round() as i64;
    let drawn_x1 = (x + m.cell_width).round() as i64;
    let drawn_y0 = y.round() as i64;
    let drawn_y1 = (y + m.cell_height).round() as i64;
    assert!(
        clip.x0 <= drawn_x0 && drawn_x1 <= clip.x1,
        "the clip {clip:?} does not cover the cell's own pixels ({drawn_x0}, {drawn_y0})..\
         ({drawn_x1}, {drawn_y1}): a clip that loses a pixel leaves a hole in the frame"
    );
    assert!(
        clip.y0 <= drawn_y0 && drawn_y1 <= clip.y1,
        "the clip {clip:?} does not cover the cell's own pixels ({drawn_x0}, {drawn_y0})..\
         ({drawn_x1}, {drawn_y1}): a clip that loses a pixel leaves a hole in the frame"
    );

    // The same, with a cell width that is **not** a whole number of pixels.
    let mut fractional = m;
    fractional.cell_width = 8.4;
    let (x, y) = cell_origin(col, row, &fractional, at);
    let clip = ClipRect::of_cell(col, row, &fractional, at);
    assert_eq!(
        clip.x1 - clip.x0,
        fractional.cell_width.ceil() as i64,
        "the clip {clip:?} of a {:.1} px cell is not the cell's own rectangle: it must be \
         the cell rounded out to whole pixels",
        fractional.cell_width
    );
    assert!(
        clip.x0 <= x.round() as i64 && (x + fractional.cell_width).round() as i64 <= clip.x1,
        "the clip {clip:?} does not cover the {:.1} px cell the renderer draws at x={x}",
        fractional.cell_width
    );
    assert!(
        clip.y0 <= y.round() as i64 && (y + fractional.cell_height).round() as i64 <= clip.y1,
        "the clip {clip:?} does not cover the {:.1} px cell the renderer draws at y={y}",
        fractional.cell_height
    );
}

/// A small deterministic generator, so a failure names its seed.
fn next(state: &mut u64) -> u64 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *state >> 33
}

/// The pixel rectangle of whole rows `from..to` of the grid.
fn rows_clip(m: &RenderMetrics, chrome: &Chrome, from: u16, to: u16) -> ClipRect {
    let cell = ClipRect::of_cell(0, from, m, chrome.origin);
    let last = ClipRect::of_cell(0, to - 1, m, chrome.origin);
    // A glyph's ink can cross the edge of its cell (descenders under the
    // last row, accents over the first), so the rows are widened by half a
    // cell in pixels, and the clip stays inside the surface.
    let margin = (m.cell_height / 2.0).ceil() as i64;
    ClipRect {
        x0: 0,
        y0: (cell.y0 - margin).max(0),
        x1: i64::from(W),
        y1: (last.y1 + margin).min(i64::from(H)),
    }
}

/// **The key property of the persistent framebuffer:** N partial updates
/// applied one after the other produce exactly the bytes a full redraw of
/// the final state does.
///
/// Each step rewrites the text of one or two rows (a terminal-only change,
/// including shorter text over longer, which must not leave the old glyphs
/// behind) and redraws only those rows into the persistent framebuffer. In
/// the middle of the run the chrome changes (the band's colour), which is a
/// **whole** frame by the rule that chrome damage is not tracked per element.
#[test]
fn incremental_partial_frames_equal_a_full_redraw() {
    let m = metrics();
    let mut chrome = chrome(&m);
    // Four rows: a clip of one or two rows is then smaller than the grid.
    let renderer = SoftwareRenderer::new(m, Faces::single(face()));
    let (cols, rows) = (20u16, 4u16);
    for seed in 1..=8u64 {
        let mut state = seed;
        let mut term = emuterra_termcore::Terminal::new(cols, rows);
        term.advance(b"seed text on both rows");
        let mut fb = {
            let snap = term.snapshot();
            renderer.render_window(&snap, &frame(&chrome, &m), &chrome)
        };
        for step in 0..12 {
            if step == 6 {
                // A chrome change: a whole frame, then partial ones again.
                chrome.rects[0].color = [0.3, 0.1, 0.1, 1.0];
                let snap = term.snapshot();
                fb = renderer.render_window(&snap, &frame(&chrome, &m), &chrome);
                continue;
            }
            let row = (next(&mut state) % u64::from(rows)) as u16;
            let len = 1 + (next(&mut state) % 14) as usize;
            let letter = b'a' + (next(&mut state) % 26) as u8;
            let mut line = vec![letter; len];
            line.extend(std::iter::repeat_n(b' ', usize::from(cols) - len));
            let mut bytes = format!("\x1b[{};1H", row + 1).into_bytes();
            bytes.extend(line);
            let old_caret = term.snapshot().cursor.row;
            term.advance(&bytes);
            let snap = term.snapshot();
            // The damage: the rewritten row and the caret's old and new rows
            // (the caret is drawn over a cell that did not change), as whole rows
            // (`rows_clip` adds the pixel margin for ink that crosses a cell edge).
            let lo = row.min(old_caret).min(snap.cursor.row);
            let hi = row.max(old_caret).max(snap.cursor.row);
            let clip = [rows_clip(&m, &chrome, lo, hi + 1)];
            renderer.draw_window(&mut fb, &snap, &frame(&chrome, &m), &chrome, &clip);
        }
        let snap = term.snapshot();
        let full = renderer.render_window(&snap, &frame(&chrome, &m), &chrome);
        let bad: Vec<usize> = (0..fb.rgba.len() / 4)
            .filter(|i| fb.rgba[i * 4..i * 4 + 4] != full.rgba[i * 4..i * 4 + 4])
            .collect();
        if let Some(&i) = bad.first() {
            eprintln!(
                "ys {}..{} xs {}..{} inc {:?} full {:?} cell {}x{} clip {:?}",
                bad.iter().map(|i| i / W as usize).min().unwrap(),
                bad.iter().map(|i| i / W as usize).max().unwrap(),
                bad.iter().map(|i| i % W as usize).min().unwrap(),
                bad.iter().map(|i| i % W as usize).max().unwrap(),
                &fb.rgba[i * 4..i * 4 + 4],
                &full.rgba[i * 4..i * 4 + 4],
                m.cell_width,
                m.cell_height,
                rows_clip(&m, &chrome, 0, 2)
            );
        }
        assert!(
            bad.is_empty(),
            "seed {seed}: {} pixels differ from a full redraw, first at ({}, {})",
            bad.len(),
            bad.first().map_or(0, |i| i % W as usize),
            bad.first().map_or(0, |i| i / W as usize)
        );
    }
}

/// A row's **descenders** overhang the row below it, so a clip that starts at the
/// row below must still redraw the row above.
///
/// The clip is the three rows around the caret; the glyph pass used to test each
/// cell's own box against it, skipped the row above the clip, and the clip's
/// background clear then wiped the overhang. The caret frame's partial redraw must
/// be byte-identical to a full one.
#[test]
fn a_clip_redraws_the_row_whose_descenders_reach_into_it() {
    let m = metrics();
    let chrome = chrome(&m);
    let mut t = emuterra_termcore::Terminal::new(20, 4);
    t.advance(b"gjpqy gjpqy\r\nHANDOVER.md git\r\n$ gjpqy");
    let snap = t.snapshot();
    let renderer = SoftwareRenderer::new(m, Faces::single(face()));
    let frame = frame(&chrome, &m);
    let full = renderer.render_window(&snap, &frame, &chrome);

    let (col, row) = (snap.cursor.col, snap.cursor.row);
    let first = ClipRect::of_cell(col - 1, row - 1, &m, chrome.origin);
    let last = ClipRect::of_cell(col + 1, row + 1, &m, chrome.origin);
    let clip = ClipRect {
        x0: first.x0,
        y0: first.y0,
        x1: last.x1,
        y1: last.y1,
    };
    let mut partial = full.clone();
    renderer.draw_window(&mut partial, &snap, &frame, &chrome, &[clip]);
    let bad: Vec<(u32, u32)> = (0..H)
        .flat_map(|y| (0..W).map(move |x| (x, y)))
        .filter(|&(x, y)| partial.pixel(x, y) != full.pixel(x, y))
        .take(20)
        .collect();
    assert!(bad.is_empty(), "pixels differ from a full redraw: {bad:?}");
}
