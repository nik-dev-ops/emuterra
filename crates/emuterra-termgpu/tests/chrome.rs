//! A window around the grid: does the chrome actually draw, and does the grid
//! actually move?
//!
//! ## Why this file exists
//!
//! The renderer used to map the grid across the **whole** surface: the vertex
//! stage divided by `cell_width * cols`, which is the window size only while the
//! grid fills the window. Adding a sidebar, a menu bar and a status strip means
//! the grid is a fraction of it, and the old divisor would stretch the terminal
//! across everything else — a failure that is invisible in a unit test and
//! unmistakable on screen.
//!
//! So the two properties worth pinning are both asserted here, on **pixels read
//! back from a real render**:
//!
//!  1. a rectangle lands where it was asked to, and a label puts ink on screen;
//!  2. the grid moves when the chrome says it should, and does **not** move when
//!     the origin is zero — so a test that passed before the change still passes.
//!
//! Each has a mutation: make `build_chrome` return early and the first test
//! fails; make `origin` `(0.0, 0.0)` inside `render_chrome_damaged` and the second
//! fails. Neither can pass vacuously, because every assertion is about a
//! **difference** between two renderings rather than a brightness threshold —
//! the same argument `prove_drawn` makes, and for the same reason: the surface is
//! sRGB-encoded and the renderer's colours are linear, so an earlier
//! "brighter than the background" test counts every pixel.

use emuterra_termcore::{Grid, Snapshot};
use emuterra_termgpu::pipeline::{Chrome, Label, Renderer};
use emuterra_termgpu::pipeline::{FaceId, Faces};
use emuterra_termgpu::{atlas, RenderMetrics};

fn real_metrics() -> RenderMetrics {
    RenderMetrics::from_settings(&emuterra_session::Settings::default())
}

struct Target {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    texture: wgpu::Texture,
    width: u32,
    height: u32,
}

/// An offscreen target `w`×`h` **pixels** — the chrome addresses pixels, so the
/// target is sized in pixels rather than in cells, which is the first thing that
/// has to change for a window to exist.
fn a_target(w: u32, h: u32, metrics: &RenderMetrics) -> Target {
    a_target_with_faces(w, h, metrics, || Faces::single(test_face()))
}

/// The one face the tests above are written against.
fn test_face() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    atlas::load_font(&bytes).expect("the font loads")
}

/// As [`a_target`], with the caller's faces.
///
/// The chrome's **real** face rather than `mono-test.ttf`, because the test below
/// is about the chrome's own text and a face that is not the shipping one is not
/// the chrome. The terminal slots keep the test face: nothing in a label draws
/// through them.
fn a_target_with_faces(
    w: u32,
    h: u32,
    metrics: &RenderMetrics,
    faces: impl FnOnce() -> Faces,
) -> Target {
    let (_instance, _adapter, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a device (llvmpipe is enough)");
    let renderer = Renderer::new(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8Unorm,
        *metrics,
        faces(),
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
fn draw(target: &mut Target, grid: &Grid, chrome: &Chrome) -> Vec<u8> {
    let view = target
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    target
        .renderer
        .render_chrome(&view, &Snapshot::of(grid), chrome);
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
/// window background and to tell one row from another.
fn at(pixels: &[u8], row_bytes: u32, x: u32, y: u32) -> u8 {
    let off = (y * row_bytes + x * 4) as usize;
    pixels.get(off).copied().unwrap_or(0)
}

/// A grid with `text` on its first row, and the cursor parked on the **last**
/// row.
///
/// ## `move_to(row, col)` — the row comes first
///
/// That argument order is not a typo, it is `Grid`'s, and **getting it backwards
/// is not a compile error**. It parks the cursor at row 0, column 3 — a filled
/// cell at pixel (52, 0), which is exactly where a menu label goes.
///
/// Which is what happened the first time this file was written: the test
/// `a_label_puts_glyphs_on_the_screen` passed with `build_chrome` disabled,
/// because it was counting a **cursor**, not a label. Measured, not guessed:
///
/// ```text
/// PROBE y=  0 [... 15, 15, 217, 217, 217, 217, 217, 217, 217, 217]
/// ```
///
/// A test that counts the wrong pixels is worse than no test, because it passes.
/// Every assertion below is about a **difference** between two renderings for
/// exactly this reason.
fn a_grid(text: &str, cols: u16, rows: u16) -> Grid {
    let mut grid = Grid::new(cols, rows);
    grid.move_to(0, 0);
    for c in text.chars() {
        grid.print(c);
    }
    grid.move_to(rows - 1, 0);
    grid
}

const RED: [f32; 4] = [0.8, 0.0, 0.0, 1.0];
const DARK: [f32; 4] = [0.06, 0.06, 0.08, 1.0];

#[test]
fn a_rectangle_lands_where_the_chrome_asked_for_it() {
    let m = real_metrics();
    let (w, h) = (200u32, 120u32);
    let mut target = a_target(w, h, &m);
    let row_bytes = (w * 4).div_ceil(256) * 256;

    let chrome = Chrome {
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
    .rect(20.0, 30.0, 60.0, 25.0, RED);
    let pixels = draw(&mut target, &a_grid("", 10, 4), &chrome);

    // Inside the rectangle: the red channel is high.
    assert!(
        at(&pixels, row_bytes, 50, 42) > 120,
        "the rectangle did not draw: red at its centre is {}",
        at(&pixels, row_bytes, 50, 42)
    );
    // Outside it, but on the same row: the background.
    assert!(
        at(&pixels, row_bytes, 150, 42) < 60,
        "the rectangle spread outside its bounds: red at x=150 is {}",
        at(&pixels, row_bytes, 150, 42)
    );
    // Above it, same column: the background. Without this, a rectangle drawn at
    // (20, 0) instead of (20, 30) would pass the first assertion and fail only
    // this one — which is the point of having it.
    assert!(
        at(&pixels, row_bytes, 50, 10) < 60,
        "the rectangle is at the wrong y: red at y=10 is {}",
        at(&pixels, row_bytes, 50, 10)
    );
}

#[test]
fn a_label_puts_glyphs_on_the_screen() {
    let m = real_metrics();
    let (w, h) = (200u32, 120u32);
    let mut target = a_target(w, h, &m);
    let row_bytes = (w * 4).div_ceil(256) * 256;

    let without = Chrome {
        size: (w as f32, h as f32),
        background: DARK,
        origin: (0.0, 0.0),
        font_px: 12.0,
        rects: vec![],
        labels: vec![],
        images: vec![],
        icons: vec![],
        layer_starts: Vec::new(),
    };
    let with_label = without.clone().label(
        10.0,
        8.0,
        "Terminal",
        [0.9, 0.9, 0.9, 1.0],
        FaceId::UI,
        without.font_px,
    );

    // A **difference**, not a threshold. An earlier version of this test asserted
    // "more than 40 lit pixels in the band" and passed with the chrome switched
    // off, because the band contained the cursor (see `a_grid`). Measuring the
    // two renderings against each other cannot have that failure: whatever else
    // is in the band, it is in both.
    let bare = draw(&mut target, &a_grid("", 10, 4), &without);
    let pixels = draw(&mut target, &a_grid("", 10, 4), &with_label);

    let lit_in_band = |px: &[u8]| -> u32 {
        let mut n = 0;
        for y in 4..24u32 {
            for x in 4..120u32 {
                if at(px, row_bytes, x, y) > 100 {
                    n += 1;
                }
            }
        }
        n
    };
    let (bare_lit, labelled_lit) = (lit_in_band(&bare), lit_in_band(&pixels));

    assert_eq!(
        bare_lit, 0,
        "the band is not empty without a label ({bare_lit} lit pixels), so a count \
         there would not be measuring the label"
    );
    assert!(
        labelled_lit > 40,
        "the label added only {labelled_lit} lit pixels; a menu label is more than that"
    );
}

#[test]
fn the_grid_moves_with_the_chrome_origin_and_stays_put_without_it() {
    let m = real_metrics();
    let (w, h) = (240u32, 160u32);
    let row_bytes = (w * 4).div_ceil(256) * 256;
    let grid = a_grid("Hello", 12, 5);

    // Origin (0, 0): the grid starts at the top-left, as it always did.
    let mut target = a_target(w, h, &m);
    let at_origin = Chrome::plain(DARK, m.cell_width, m.cell_height, 12, 5);
    let plain = draw(&mut target, &grid, &at_origin);

    // Offset by two cells and two rows: the same grid, moved.
    let mut target2 = a_target(w, h, &m);
    let offset = Chrome {
        size: (w as f32, h as f32),
        background: DARK,
        origin: (m.cell_width * 2.0, m.cell_height * 2.0),
        font_px: 12.0,
        rects: vec![],
        labels: vec![],
        images: vec![],
        icons: vec![],
        layer_starts: Vec::new(),
    };
    let moved = draw(&mut target2, &grid, &offset);

    // The band is **the first row's cells**, taken from the metrics: a hand-written
    // pixel range is a sample of the wrong place, and a test that measures the
    // wrong place is worse than no test, because it passes.
    let row_w = (m.cell_width * 4.0) as u32;
    let row_h = m.cell_height as u32;
    let lit_in = |px: &[u8], x0: u32, x1: u32| -> u32 {
        (x0..x1)
            .flat_map(|x| (0..row_h).map(move |y| (x, y)))
            .filter(|(x, y)| at(px, row_bytes, *x, *y) > 100)
            .count() as u32
    };

    // "Hello" inked the top-left of the plain rendering...
    let ink_at_top_left = lit_in(&plain, 0, row_w);
    // ...and that same band is empty once the grid has moved two cells right and
    // two rows down.
    let ink_still_at_top_left = lit_in(&moved, 0, row_w);

    assert!(
        ink_at_top_left > 60,
        "the grid did not draw at the origin at all ({ink_at_top_left} lit pixels in \
         the first {} x {} band)",
        row_w,
        row_h
    );
    assert_eq!(
        ink_still_at_top_left, 0,
        "the grid stayed at the top-left when the origin moved it: {ink_still_at_top_left} \
         lit pixels remain where it used to be"
    );
}

#[test]
fn a_wider_window_stretches_the_grid_only_as_far_as_the_window_goes() {
    // The regression the NDC divisor was changed for. With a sidebar the grid is
    // narrower than the window, and dividing by `cell_width * cols` instead of the
    // window size would draw the grid across the **whole** window — which is
    // visible as the sidebar's colour being overdrawn by terminal text.
    let m = real_metrics();
    let (w, h) = (240u32, 160u32);
    let row_bytes = (w * 4).div_ceil(256) * 256;
    let mut target = a_target(w, h, &m);

    let sidebar = 60.0f32;
    let chrome = Chrome {
        size: (w as f32, h as f32),
        background: DARK,
        origin: (sidebar, 0.0),
        font_px: 12.0,
        rects: vec![],
        labels: vec![],
        images: vec![],
        icons: vec![],
        layer_starts: Vec::new(),
    }
    .rect(0.0, 0.0, sidebar, h as f32, RED);
    let pixels = draw(&mut target, &a_grid("Hi", 8, 5), &chrome);

    // The sidebar is still red halfway down: the grid did not spread over it.
    assert!(
        at(&pixels, row_bytes, 30, 120) > 120,
        "the grid spread over the sidebar: red at (30, 120) is {}",
        at(&pixels, row_bytes, 30, 120)
    );
    // And the grid did draw, in the band **to the right of the sidebar** — the
    // first row's cells, measured from the metrics rather than guessed.
    let row_h = m.cell_height as u32;
    let x0 = sidebar as u32;
    let x1 = x0 + (m.cell_width * 4.0) as u32;
    let ink_right = (x0..x1)
        .flat_map(|x| (0..row_h).map(move |y| (x, y)))
        .filter(|(x, y)| at(&pixels, row_bytes, *x, *y) > 100)
        .count();
    assert!(
        ink_right > 40,
        "the grid drew nothing to the right of the sidebar ({ink_right} lit pixels in \
         x {}..{}, y 0..{})",
        x0,
        x1,
        row_h
    );
}

/// The four faces the window really draws with, for the two chrome tests below.
///
/// Inter in the chrome's slots and the test face in the terminal's, because the
/// labels are chrome and nothing here draws terminal text. The **bundled** Inter
/// and not a system font: a test that answers differently on the author's machine
/// than on a build agent is a test about the machine.
fn shipping_faces() -> Faces {
    let inter = atlas::load_font(include_bytes!("../../../assets/fonts/Inter-Regular.ttf"))
        .expect("Inter loads");
    let inter_bold = atlas::load_font(include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"))
        .expect("Inter SemiBold loads");
    Faces {
        terminal: test_face(),
        terminal_bold: None,
        ui: inter,
        ui_strong: inter_bold,
        terminal_bytes: Vec::new(),
        terminal_bold_bytes: None,
        fallback: emuterra_termgpu::Fallback::none(),
    }
}

/// One chrome label, and nothing else, on a window of `w`×`h`.
fn one_label(w: u32, h: u32, labels: Vec<Label>) -> Chrome {
    Chrome {
        size: (w as f32, h as f32),
        background: DARK,
        origin: (0.0, 0.0),
        font_px: LABEL_PX,
        rects: vec![],
        labels,
        images: vec![],
        icons: vec![],
        layer_starts: Vec::new(),
    }
}

const LABEL_PX: f32 = 12.0;
const INK: u8 = 100;

/// Every pixel of `band` that is not background, as `(x, y, value)`.
fn ink_of(px: &[u8], row_bytes: u32, x0: u32, x1: u32, y0: u32, y1: u32) -> Vec<(u32, u32, u8)> {
    let mut out = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            let v = at(px, row_bytes, x, y);
            if v > INK {
                out.push((x, y, v));
            }
        }
    }
    out
}

/// A chrome label's picture must not depend on **what else is in the glyph cache**.
///
/// ## The property, and why it is the one worth pinning
///
/// The atlas packs glyphs **edge to edge**: two neighbours on a shelf are
/// adjacent texels, and there is nothing between them. A glyph quad therefore has
/// to read *exactly* its own texels and not one more, because a texel to the
/// left belongs to another letter.
///
/// The fragment shader samples with a linear filter, and a screen pixel centre
/// lands on the centre of a texel only when the quad's own top-left corner is a
/// whole pixel. A **fractional** pen — and every chrome label has one, because an
/// advance is a fraction of a pixel — puts the sample off the centre, the filter
/// reaches half a texel past the glyph's rectangle, and the glyph grows a stroke
/// out of its neighbour.
///
/// This test does not measure how far off the sample is. It asks the question
/// that has an unambiguous answer: **draw the same label twice, into two caches
/// packed differently, and require the same pixels.** Which glyphs happen to sit
/// above and below a given `O` is an implementation detail of the allocator; the
/// picture a reader sees must not be.
///
/// It fails with the packing-dependent sampling and passes once each quad sits on
/// whole pixels, because then the picture is a function of the bitmaps and the
/// pen alone.
#[test]
fn a_chrome_label_does_not_draw_its_neighbours_out_of_the_cache() {
    let m = real_metrics();
    let (w, h) = (200u32, 60u32);
    let row_bytes = (w * 4).div_ceil(256) * 256;

    let label = |text: &str, x: f32| Label {
        x,
        y: 8.0,
        text: text.to_string(),
        color: [0.92, 0.92, 0.92, 1.0],
        face: FaceId::UI,
        px: LABEL_PX,
    };

    // Cold: the cache holds only this label's own glyphs.
    let mut cold = a_target_with_faces(w, h, &m, shipping_faces);
    let cold_px = draw(
        &mut cold,
        &a_grid("", 10, 4),
        &one_label(w, h, vec![label("PROD (38)", 10.0)]),
    );

    // Warm: the same renderer, after a different label has filled the shelves
    // above and below, so every glyph of `PROD (38)` has **other glyphs** as its
    // immediate neighbours in the atlas.
    let mut warm = a_target_with_faces(w, h, &m, shipping_faces);
    let _ = draw(
        &mut warm,
        &a_grid("", 10, 4),
        &one_label(w, h, vec![label("MMMMMMMM", 10.0)]),
    );
    let warm_px = draw(
        &mut warm,
        &a_grid("", 10, 4),
        &one_label(w, h, vec![label("PROD (38)", 10.0)]),
    );

    let cold_ink = ink_of(&cold_px, row_bytes, 0, w, 0, 40);
    let warm_ink = ink_of(&warm_px, row_bytes, 0, w, 0, 40);
    assert!(
        !cold_ink.is_empty(),
        "the label drew nothing at all, so comparing two renderings would prove nothing"
    );

    let differs: Vec<(u32, u32, u8, u8)> = cold_ink
        .iter()
        .filter(|(x, y, _)| {
            let same = warm_ink
                .iter()
                .find(|(wx, wy, _)| wx == x && wy == y)
                .is_some_and(|(_, _, v)| *v == at(&cold_px, row_bytes, *x, *y));
            !same
        })
        .map(|(x, y, v)| (*x, *y, *v, at(&warm_px, row_bytes, *x, *y)))
        .collect();

    assert!(
        differs.is_empty(),
        "the same label drew differently depending on what else was in the glyph cache: \
         {} of its {} lit pixels changed (first: {:?}) — a quad that does not sit on whole \
         pixels samples its neighbours' texels too, and the neighbours are other letters",
        differs.len(),
        cold_ink.len(),
        differs.iter().take(8).collect::<Vec<_>>()
    );
}

/// The `O` of `PROD (38)` is the letter `O`, and not the letter `Q`.
///
/// ## What a person saw
///
/// Every Windows capture since the session tree grew folder rows shows the
/// sidebar's first row as **`PRQD (38)`**. An 8× enlargement has the `O` with a
/// tail at its bottom right and the `O` overlapping the `R`. `Inter` draws `O`
/// and `Q` with the **same advance and the same bitmap size** — they differ only
/// in the tail — so "an `O` that looks like a `Q`" is a very specific claim and
/// it deserves a test that says exactly that.
///
/// ## What is compared, and why the reference is a whole other word
///
/// The reference is **`RO` placed at the pen the `R` gets inside `PROD (38)`**,
/// so both letters land on exactly the same two pens. Then the band from the
/// `R` to the end of the `O` is compared pixel by pixel, and it must be the same
/// band.
///
/// * Why not the `O` alone: the `R`'s quad and the `O`'s quad are one pixel wide
///   of each other after snapping, and the `R`'s last column carries ink, so a
///   bare `O` is not what the word is expected to contain there.
/// * Why not the `O` alone at a **whole** pixel: that would be a clean `O` even
///   with the defect in place, and the test would pass for the wrong reason —
///   which is the failure mode this file's own module comment warns about. The
///   pens here keep their fractions, because **the fraction is the whole
///   subject**.
///
/// Before the fix the word's band carries ink that `RO` does not draw: the tail
/// under the `O`'s baseline is the shelf below the `O` in the atlas, which by
/// then holds `(`, `3` and `8`.
#[test]
fn the_third_letter_of_a_folder_label_is_an_o() {
    let m = real_metrics();
    let (w, h) = (200u32, 60u32);
    let row_bytes = (w * 4).div_ceil(256) * 256;

    let face = atlas::load_font(include_bytes!("../../../assets/fonts/Inter-Regular.ttf"))
        .expect("Inter loads");
    // The pens the label's layout gives `R` and `O`: the advances and the
    // kerning between them, which is what `build_chrome` accumulates. Written out
    // rather than asked for, because there is no public accessor for the pen and
    // a test that took the renderer's own answer for it would compare the
    // renderer with itself.
    let pen_after = |s: &str| -> f32 {
        let mut pen = LABEL_X;
        let mut prev = None;
        for c in s.chars() {
            if let Some(p) = prev {
                pen += face.horizontal_kern(p, c, LABEL_PX).unwrap_or(0.0);
            }
            pen += face.metrics(c, LABEL_PX).advance_width;
            prev = Some(c);
        }
        pen
    };
    let r_pen = pen_after("P");
    let o_pen = pen_after("PR");
    assert!(
        o_pen.fract() > 0.05,
        "the pen for the third letter is {o_pen}, a whole number; the test needs a pen with a \
         fractional part, because that is the only case it is about"
    );

    let label = |text: &str, x: f32| Label {
        x,
        y: LABEL_Y,
        text: text.to_string(),
        color: [0.92, 0.92, 0.92, 1.0],
        face: FaceId::UI,
        px: LABEL_PX,
    };

    let mut word = a_target_with_faces(w, h, &m, shipping_faces);
    let word_px = draw(
        &mut word,
        &a_grid("", 10, 4),
        &one_label(w, h, vec![label("PROD (38)", LABEL_X)]),
    );
    let mut pair = a_target_with_faces(w, h, &m, shipping_faces);
    let pair_px = draw(
        &mut pair,
        &a_grid("", 10, 4),
        &one_label(w, h, vec![label("RO", r_pen)]),
    );

    // From the `R`'s pen to the end of the `O`'s ink box. The `D` starts two
    // pixels to the right of where that ends, so nothing else in the word can
    // reach into the band and the comparison is about `R` and `O` alone.
    let x0 = r_pen.floor() as u32;
    let x1 = (o_pen + 9.0).ceil() as u32;
    let (y0, y1) = (LABEL_Y as u32, LABEL_Y as u32 + 14);

    let in_word = ink_of(&word_px, row_bytes, x0, x1, y0, y1);
    let in_pair = ink_of(&pair_px, row_bytes, x0, x1, y0, y1);
    assert!(
        !in_pair.is_empty(),
        "`RO` drew nothing in x {x0}..{x1}, so comparing it with the word would prove nothing"
    );

    let only_in_word: Vec<(u32, u32, u8, u8)> = in_word
        .iter()
        .filter(|(x, y, v)| {
            !in_pair
                .iter()
                .any(|(ax, ay, av)| ax == x && ay == y && av == v)
        })
        .map(|(x, y, v)| (*x, *y, *v, at(&pair_px, row_bytes, *x, *y)))
        .collect();

    assert!(
        only_in_word.is_empty(),
        "the third letter of `PROD (38)` is not the letter `O`: {} of the {} lit pixels in the \
         `R`/`O` band are ink that `RO` on its own does not draw (first: {:?}) — an `O` with a \
         stroke under its baseline is a `Q`, and the stroke is the quad sampling the texels of \
         whatever the allocator put next to the `O`",
        only_in_word.len(),
        in_word.len(),
        only_in_word.iter().take(8).collect::<Vec<_>>()
    );
}

const LABEL_X: f32 = 10.0;
const LABEL_Y: f32 = 8.0;
